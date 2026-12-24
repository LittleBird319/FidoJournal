//! Recording from the microphone and playing recordings, with Windows' own sound system (MCI),
//! and turning speech into words with whisper.cpp.
//!
//! Recordings are 16,000 samples a second, mono: what the speech engine wants, and small.

use std::{
    cell::Cell,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::Instant,
};

use fido_core::{speech_text, storage::AppSettings};

thread_local! {
    static RECORDING_SINCE: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[cfg(windows)]
fn mci(command: &str) -> Result<String, String> {
    use windows_sys::Win32::Media::Multimedia::{mciGetErrorStringW, mciSendStringW};
    let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
    let mut answer = [0u16; 256];
    // SAFETY: null-terminated command; the answer buffer's length is passed with it.
    let r = unsafe { mciSendStringW(wide.as_ptr(), answer.as_mut_ptr(), answer.len() as u32, std::ptr::null_mut()) };
    if r == 0 {
        let len = answer.iter().position(|&c| c == 0).unwrap_or(0);
        return Ok(String::from_utf16_lossy(&answer[..len]));
    }
    let mut text = [0u16; 256];
    // SAFETY: as above.
    let ok = unsafe { mciGetErrorStringW(r, text.as_mut_ptr(), text.len() as u32) } != 0;
    let len = text.iter().position(|&c| c == 0).unwrap_or(0);
    Err(if ok && len > 0 { String::from_utf16_lossy(&text[..len]) } else { format!("Windows sound error {r}") })
}

#[cfg(not(windows))]
fn mci(_command: &str) -> Result<String, String> {
    Err("Recording needs Windows.".into())
}

pub fn recording() -> bool {
    RECORDING_SINCE.with(Cell::get).is_some()
}

pub fn start_recording() -> Result<(), String> {
    if recording() {
        return Ok(());
    }
    let _ = mci("close fidorec");
    mci("open new type waveaudio alias fidorec")?;
    // The speech format; if this microphone won't take it, the normal format is used and converted later.
    let _ = mci("set fidorec bitspersample 16 samplespersec 16000 channels 1 bytespersec 32000 alignment 2");
    if let Err(e) = mci("record fidorec") {
        let _ = mci("close fidorec");
        return Err(e);
    }
    RECORDING_SINCE.with(|r| r.set(Some(Instant::now())));
    Ok(())
}

/// Stops and saves the recording to a temporary WAV file. Returns it and how long it was, in seconds.
pub fn stop_recording() -> Result<Option<(PathBuf, f64)>, String> {
    let Some(since) = RECORDING_SINCE.with(|r| r.take()) else { return Ok(None) };
    let seconds = since.elapsed().as_secs_f64();
    // MCI can't save to some long or unusual paths, so it saves to a short temporary name first.
    let temp = std::env::temp_dir().join(format!("fido{}.wav", &fido_core::serde_util::new_id()[..8]));
    let saved = mci("stop fidorec").and_then(|_| mci(&format!("save fidorec \"{}\"", temp.display())));
    let _ = mci("close fidorec");
    saved?;
    Ok(Some((temp, seconds)))
}

pub fn cancel_recording() {
    if RECORDING_SINCE.with(|r| r.take()).is_some() {
        let _ = mci("stop fidorec");
        let _ = mci("close fidorec");
    }
}

pub fn play(file: &Path) -> Result<(), String> {
    stop_playing();
    mci(&format!("open \"{}\" type mpegvideo alias fidoplay", file.display()))?;
    mci("play fidoplay").map(|_| ())
}

pub fn playing() -> bool {
    mci("status fidoplay mode").is_ok_and(|m| m == "playing")
}

pub fn stop_playing() {
    let _ = mci("stop fidoplay");
    let _ = mci("close fidoplay");
}

// ---- speech to text ----

pub fn engine_folder() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default().join("speech")
}

/// The speech models, shared with the C# Fido: %LOCALAPPDATA%\Fido\Speech.
pub fn model_path(id: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
    base.join("Fido").join("Speech").join(format!("ggml-{id}.bin"))
}

/// The model file is there and looks right (it starts with the model format's mark).
pub fn has_model(id: &str) -> bool {
    use std::io::Read;
    let path = model_path(id);
    if std::fs::metadata(&path).map_or(true, |m| m.len() < 10_000_000) {
        return false;
    }
    let mut head = [0u8; 4];
    std::fs::File::open(&path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && u32::from_le_bytes(head) == 0x6767_6d6c
}

/// Messages from the speech engine, while it works.
pub enum Heard {
    Progress(u32),
    Done(Result<String, String>),
}

/// Turns an audio file into words on another thread, sending progress and the result. Setting
/// `cancel` stops it.
pub fn transcribe(audio: PathBuf, settings: &AppSettings, tell: Sender<Heard>, cancel: Arc<AtomicBool>) {
    let model = settings.speech_model.clone().unwrap_or_else(|| "base.en".into());
    let (keep_fillers, fillers) = (settings.keep_fillers, settings.filler_words.clone());
    std::thread::spawn(move || {
        let result = run_engine(&audio, &model, &tell, &cancel).map(|text| {
            let text = speech_text::tidy(&text);
            if keep_fillers { text } else { speech_text::remove_fillers(&text, &fillers) }
        });
        if !cancel.load(Ordering::Relaxed) {
            let _ = tell.send(Heard::Done(result));
        }
    });
}

fn run_engine(audio: &Path, model: &str, tell: &Sender<Heard>, cancel: &AtomicBool) -> Result<String, String> {
    let engine = engine_folder().join("whisper-cli.exe");
    if !engine.exists() {
        return Err("Fido's speech engine is missing. Installing Fido again puts it back.".into());
    }
    if !has_model(model) {
        return Err("The speech model isn't downloaded yet. For now, download it in the other Fido's Settings, on the Recording tab.".into());
    }
    let out_base = std::env::temp_dir().join(format!("fido{}", &fido_core::serde_util::new_id()[..8]));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 8));
    let mut command = Command::new(&engine);
    command
        .args(["-m", &model_path(model).to_string_lossy(), "-f", &audio.to_string_lossy(), "-l", "en", "-nt", "-pp", "-otxt", "-of"])
        .arg(&out_base)
        .args(["-t", &threads.to_string()])
        .current_dir(engine_folder())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| format!("Fido's speech engine couldn't start: {e}"))?;
    let mut errors = String::new();
    if let Some(err) = child.stderr.take() {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                break;
            }
            if let Some(p) = line.split("progress =").nth(1).and_then(|r| r.trim().trim_end_matches('%').trim().parse::<u32>().ok()) {
                let _ = tell.send(Heard::Progress(p));
            } else if line.contains("error") {
                errors.push_str(&line);
                errors.push(' ');
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let txt = out_base.with_extension("txt");
    let result = if cancel.load(Ordering::Relaxed) {
        Err(String::new())
    } else if status.code() == Some(0xC000_0135_u32 as i32) {
        Err("Fido's speech engine needs the Microsoft Visual C++ Redistributable, which isn't installed on this computer.".into())
    } else if !status.success() || !txt.exists() {
        Err(format!("Fido couldn't understand that audio. {}", errors.trim()).trim().to_owned())
    } else {
        std::fs::read_to_string(&txt).map_err(|e| e.to_string())
    };
    let _ = std::fs::remove_file(&txt);
    result
}
