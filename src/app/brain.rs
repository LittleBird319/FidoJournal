//! Fido's brain: a small AI (llama.cpp's llama-server, with a Qwen model) that runs on this
//! computer, so the journal is never sent anywhere. It's the same brain the C# Fido downloads, in
//! the same folder, so it doesn't have to be downloaded again.
//!
//! The brain runs as its own program only while it's needed: it's started for a thought, and
//! stopped after a while without use, so its memory goes back to Windows. It belongs to a Windows
//! job, so it closes with Fido even if Fido closes unexpectedly.

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use fido_core::thoughts::Message;

pub const ENGINE_VERSION: &str = "b13520";
const ENGINE_SHA: &str = "b6725c483c63f6250de49a08eda64c672fdc040c9f6fbbb1bd6cfff0c9a8448a";
const ENGINE_SIZE: u64 = 27_719_208;

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub size: u64,
}

pub const QUICKER: Model = Model {
    id: "qwen2.5-3b",
    name: "Quicker",
    file: "Qwen2.5-3B-Instruct-Q4_K_M.gguf",
    url: "https://huggingface.co/bartowski/Qwen2.5-3B-Instruct-GGUF/resolve/main/Qwen2.5-3B-Instruct-Q4_K_M.gguf",
    size: 1_930_000_000,
};
pub const SMARTER: Model = Model {
    id: "qwen2.5-7b",
    name: "Smarter",
    file: "Qwen2.5-7B-Instruct-Q4_K_M.gguf",
    url: "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/main/Qwen2.5-7B-Instruct-Q4_K_M.gguf",
    size: 4_680_000_000,
};
/// The careful brain: a newer small one that sticks much more closely to what's written. Used for
/// writing day summaries and reading the journal, where the Quicker one mixed up facts.
pub const CAREFUL: Model = Model {
    id: "qwen3-4b",
    name: "Careful",
    file: "Qwen_Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    url: "https://huggingface.co/bartowski/Qwen_Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen_Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    size: 2_500_000_000,
};
/// The picture brain: looks at pictures. It has a second file, the part that sees.
pub const EYES: Model = Model {
    id: "eyes",
    name: "Picture",
    file: "Qwen2-VL-2B-Instruct-Q4_K_M.gguf",
    url: "https://huggingface.co/ggml-org/Qwen2-VL-2B-Instruct-GGUF/resolve/main/Qwen2-VL-2B-Instruct-Q4_K_M.gguf",
    size: 986_046_944,
};
const EYES_PART: &str = "mmproj-Qwen2-VL-2B-Instruct-Q8_0.gguf";
const EYES_PART_URL: &str = "https://huggingface.co/ggml-org/Qwen2-VL-2B-Instruct-GGUF/resolve/main/mmproj-Qwen2-VL-2B-Instruct-Q8_0.gguf";
const EYES_PART_SIZE: u64 = 709_883_360;
pub const AUTO: &str = "auto";

pub const LOOK_RULES: &str = "Describe this picture for someone who is blind, in two or three plain sentences: who or what is in it, what they are doing, the colors and the place. If there is writing in it, say what it says. Don't guess anyone's name, and don't say anything you can't see.";

pub fn model(id: &str) -> &'static Model {
    if id == EYES.id {
        &EYES
    } else if id == QUICKER.id {
        &QUICKER
    } else if id == CAREFUL.id {
        &CAREFUL
    } else {
        &SMARTER
    }
}

fn eyes_part() -> PathBuf {
    folder().join(EYES_PART)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Job {
    Reply,
    Thought,
    LookUp,
    Reading,
}

/// Which brain does a job. With Automatic: Quicker for replies and thoughts on short entries;
/// Smarter for long entries and for being asked what to do. One that isn't downloaded is never
/// picked while the other one is.
pub fn pick(setting: &str, job: Job, words: &str) -> &'static str {
    // Summaries and reading the journal: the Careful brain whenever it's here, whatever the setting.
    if job == Job::Reading && has_model(CAREFUL.id) {
        return CAREFUL.id;
    }
    if setting != AUTO {
        return model(setting).id;
    }
    static BIG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::RegexBuilder::new(r"what do you think|should i|your opinion|help me (decide|figure)|why do i|have i ever|what have i")
            .case_insensitive(true)
            .build()
            .expect("valid")
    });
    let big = job == Job::Reading || (job != Job::LookUp && BIG.is_match(words)) || (job == Job::Thought && words.chars().count() > 600);
    let (first, second) = if big { (SMARTER.id, QUICKER.id) } else { (QUICKER.id, SMARTER.id) };
    if has_model(first) || !has_model(second) { first } else { second }
}

pub fn folder() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let f = base.join("Fido").join("Brain");
    let _ = std::fs::create_dir_all(&f);
    f
}

fn engine_folder() -> PathBuf {
    folder().join(format!("engine-{ENGINE_VERSION}"))
}

fn server_exe() -> PathBuf {
    engine_folder().join("llama-server.exe")
}

pub fn has_engine() -> bool {
    server_exe().exists() && engine_folder().join("llama-server-impl.dll").exists()
}

fn model_path(id: &str) -> PathBuf {
    folder().join(model(id).file)
}

fn is_model_file(p: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(p) else { return false };
    if meta.len() < 100_000_000 {
        return false;
    }
    let mut head = [0u8; 4];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"GGUF"
}

pub fn has_model(id: &str) -> bool {
    if id == AUTO {
        return has_model(QUICKER.id) || has_model(SMARTER.id);
    }
    if id == EYES.id && !is_model_file(&eyes_part()) {
        return false;
    }
    is_model_file(&model_path(id))
}

pub fn ready(id: &str) -> bool {
    has_engine() && has_model(id)
}

// ---- downloading ----

#[cfg(windows)]
fn hidden(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
fn hidden(cmd: &mut Command) -> &mut Command {
    cmd
}

fn system_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join(name)
}

/// Downloads with Windows' own curl, saying how far along it is (0 to 100). The file arrives
/// whole or not at all.
pub fn download(url: &str, target: &Path, expected: u64, progress: &dyn Fn(u32), cancel: &AtomicBool) -> Result<(), String> {
    let part = target.with_extension("download");
    let _ = std::fs::remove_file(&part);
    let mut child = hidden(Command::new(system_tool("curl.exe")).args(["-L", "-f", "-s", "-S", "--retry", "3", "-o"]).arg(&part).arg(url))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Windows' download tool (curl) couldn't start: {e}"))?;
    let mut last = u32::MAX;
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&part);
            return Err("cancelled".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        let done = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let pct = (done.saturating_mul(100) / expected.max(1)).min(99) as u32;
        if pct != last {
            last = pct;
            progress(pct);
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    if !status.success() {
        let mut why = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut why);
        }
        let _ = std::fs::remove_file(&part);
        let why = why.trim().trim_start_matches("curl: ").to_owned();
        return Err(if why.is_empty() { "The download didn't finish. Please try again.".into() } else { format!("The download didn't finish ({why}). Please try again.") });
    }
    progress(100);
    let _ = std::fs::remove_file(target);
    std::fs::rename(&part, target).map_err(|e| e.to_string())
}

fn sha256_of(p: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 17];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads the engine (checked against its fingerprint) and unpacks the parts that are needed.
pub fn download_engine(progress: &dyn Fn(u32), cancel: &AtomicBool) -> Result<(), String> {
    let url = format!("https://github.com/ggml-org/llama.cpp/releases/download/{ENGINE_VERSION}/llama-{ENGINE_VERSION}-bin-win-cpu-x64.zip");
    let zip = folder().join("engine.zip");
    download(&url, &zip, ENGINE_SIZE, progress, cancel)?;
    if sha256_of(&zip).map_err(|e| e.to_string())? != ENGINE_SHA {
        let _ = std::fs::remove_file(&zip);
        return Err("The downloaded brain engine didn't match its fingerprint, so it wasn't used.".into());
    }
    let unpack = folder().join("engine-unpacking");
    let _ = std::fs::remove_dir_all(&unpack);
    std::fs::create_dir_all(&unpack).map_err(|e| e.to_string())?;
    let ok = hidden(Command::new(system_tool("tar.exe")).arg("-xf").arg(&zip).arg("-C").arg(&unpack))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&zip);
    if !ok {
        let _ = std::fs::remove_dir_all(&unpack);
        return Err("Fido couldn't unpack the brain's engine.".into());
    }
    let target = engine_folder();
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    copy_wanted(&unpack, &target);
    let _ = std::fs::remove_dir_all(&unpack);
    if has_engine() { Ok(()) } else { Err("The brain's engine wasn't all there after unpacking.".into()) }
}

fn copy_wanted(from: &Path, to: &Path) {
    let Ok(dir) = std::fs::read_dir(from) else { return };
    for item in dir.flatten() {
        let p = item.path();
        if p.is_dir() {
            copy_wanted(&p, to);
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if name.ends_with(".dll") || name == "llama-server.exe" || name.starts_with("LICENSE") {
            let _ = std::fs::copy(&p, to.join(&name));
        }
    }
}

pub fn download_model(id: &str, progress: &dyn Fn(u32), cancel: &AtomicBool) -> Result<(), String> {
    let m = model(id);
    let path = model_path(id);
    if id == EYES.id && !is_model_file(&eyes_part()) {
        download(EYES_PART_URL, &eyes_part(), EYES_PART_SIZE, &|p| progress(p * 40 / 100), cancel)?;
        if !is_model_file(&path) {
            download(m.url, &path, m.size, &|p| progress(40 + p * 60 / 100), cancel)?;
        }
    } else if !is_model_file(&path) {
        download(m.url, &path, m.size, progress, cancel)?;
    }
    if has_model(id) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&path);
        Err("The downloaded model wasn't right. Try again later.".into())
    }
}

// ---- the running brain ----

struct Running {
    child: Child,
    port: u16,
    model: String,
    last_used: Instant,
}

static SERVER: Mutex<Option<Running>> = Mutex::new(None);

#[cfg(windows)]
mod job {
    use std::sync::OnceLock;
    use windows_sys::Win32::{
        Foundation::HANDLE,
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
    };

    struct Job(HANDLE);
    // SAFETY: a job handle can be used from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}
    static JOB: OnceLock<Job> = OnceLock::new();

    /// Puts the brain in a job that Windows closes when Fido does, so it never stays behind.
    pub fn adopt(process: HANDLE) {
        let job = JOB.get_or_init(|| {
            // SAFETY: a new unnamed job, given its limit with a correctly sized structure.
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                Job(h)
            }
        });
        // SAFETY: both handles are valid; failing only means the brain isn't tied to Fido.
        unsafe {
            AssignProcessToJobObject(job.0, process);
        }
    }
}

fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port())
}

fn start(id: &str, cancel: &AtomicBool) -> Result<Running, String> {
    let port = free_port().map_err(|e| e.to_string())?;
    // Half the computer's cores at most, and no more than four: with nearly all of them, a laptop
    // slowed down for everything else (the screen reader, saving) while Fido was reading.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4);
    let mut cmd = Command::new(server_exe());
    cmd.arg("-m")
        .arg(model_path(id))
        .args(["--host", "127.0.0.1", "--port", &port.to_string(), "-c", "8192", "-np", "1", "-t", &threads.to_string()])
        .args(if id == EYES.id { vec![std::ffi::OsString::from("--mmproj"), eyes_part().into_os_string()] } else { Vec::new() })
        .current_dir(engine_folder())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Fido's brain couldn't start: {e}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        job::adopt(child.as_raw_handle() as _);
    }
    let tail = Arc::new(Mutex::new(VecDeque::<String>::new()));
    if let Some(err) = child.stderr.take() {
        let tail = tail.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if line.trim().is_empty() {
                    continue;
                }
                let mut t = tail.lock().unwrap_or_else(|p| p.into_inner());
                t.push_back(line);
                while t.len() > 40 {
                    t.pop_front();
                }
            }
        });
    }
    let until = Instant::now() + Duration::from_secs(240);
    while Instant::now() < until {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            return Err("cancelled".into());
        }
        if let Ok(Some(status)) = child.try_wait() {
            if status.code() == Some(0xC000_0135_u32 as i32) {
                return Err("Fido's brain needs a part of Windows that isn't on this computer (the Microsoft Visual C++ runtime).".into());
            }
            std::thread::sleep(Duration::from_millis(200));
            let lines: Vec<String> = tail.lock().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect();
            let telling: Vec<&String> = lines
                .iter()
                .filter(|l| ["error", "fail", "alloc", "unable", "memory", "mmap", "invalid"].iter().any(|w| l.to_lowercase().contains(w)))
                .collect();
            let pick: Vec<&String> = if telling.is_empty() { lines.iter().collect() } else { telling };
            let why: Vec<String> = pick.iter().rev().take(4).rev().map(|l| l.chars().take(160).collect()).collect();
            let why = why.join(" | ");
            return Err(format!(
                "Fido's brain stopped while starting. There may not be enough free memory; closing other programs, or choosing the quicker brain in Settings, can help.{}",
                if why.is_empty() { format!(" It gave no reason (exit code {}).", status.code().unwrap_or(0)) } else { format!(" The brain said: {why}") }
            ));
        }
        if http(port, "GET", "/health", "", Duration::from_secs(3), cancel).is_ok_and(|(code, body)| code == 200 && body.contains("ok")) {
            return Ok(Running { child, port, model: id.to_owned(), last_used: Instant::now() });
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = child.kill();
    Err("Fido's brain took too long to start.".into())
}

fn stop_running(slot: &mut Option<Running>) {
    if let Some(mut r) = slot.take() {
        let _ = r.child.kill();
        // Wait, so a new brain never starts while the old one still holds its memory.
        let _ = r.child.wait();
    }
}

/// One plain HTTP request to the brain on this computer. Returns the status code and body.
fn http(port: u16, method: &str, path: &str, body: &str, timeout: Duration, cancel: &AtomicBool) -> Result<(u16, String), String> {
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_millis(500))).map_err(|e| e.to_string())?;
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).and_then(|()| s.write_all(body.as_bytes())).map_err(|e| e.to_string())?;
    let until = Instant::now() + timeout;
    let mut raw = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                if Instant::now() > until {
                    return Err("Fido's brain took too long to answer.".into());
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("Fido's brain gave a broken answer.")?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut rest = raw[split + 4..].to_vec();
    let code = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    if head.to_lowercase().contains("transfer-encoding: chunked") {
        rest = unchunk(&rest);
    }
    Ok((code, String::from_utf8_lossy(&rest).into_owned()))
}

fn unchunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = data.windows(2).position(|w| w == b"\r\n") {
        let size_text = String::from_utf8_lossy(&data[..eol]);
        let Ok(size) = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16) else { break };
        data = &data[eol + 2..];
        if size == 0 || data.len() < size {
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = data.get(size + 2..).unwrap_or(&[]);
    }
    out
}

/// What the brain is asked, as llama-server's chat expects it.
pub fn request_json(messages: &[Message], max_tokens: u32) -> String {
    let msgs: Vec<serde_json::Value> = messages.iter().map(|(role, content)| serde_json::json!({ "role": role, "content": content })).collect();
    serde_json::json!({
        "messages": msgs,
        "temperature": 0.6,
        "max_tokens": max_tokens,
        "stream": false,
        // Keeps Fido from saying the same things over and over.
        "repeat_penalty": 1.12,
        "presence_penalty": 0.4,
        "frequency_penalty": 0.3,
    })
    .to_string()
}

fn reply_from(json: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "Fido's brain didn't answer.".to_owned())?;
    v["choices"][0]["message"]["content"].as_str().map(str::to_owned).ok_or_else(|| "Fido's brain didn't answer.".to_owned())
}

/// Asks the brain and waits for its answer, starting it first if needed. Runs on a worker thread.
/// When the Smarter brain won't start and the Quicker one is here, the Quicker one answers, and
/// the second value says so.
pub fn ask(id: &str, messages: &[Message], max_tokens: u32, cancel: &AtomicBool) -> Result<(String, bool), String> {
    ask_with(id, &request_json(messages, max_tokens), cancel)
}

/// For writing from the journal (day summaries, reading it): steady, and free to repeat the entries'
/// own words. The chat settings' variety and penalties for repeating words made Fido reword names
/// ("the mover" became "a mover") and drift from what was written.
pub fn ask_faithful(id: &str, messages: &[Message], max_tokens: u32, cancel: &AtomicBool) -> Result<(String, bool), String> {
    let msgs: Vec<serde_json::Value> = messages.iter().map(|(role, content)| serde_json::json!({ "role": role, "content": content })).collect();
    let body = serde_json::json!({
        "messages": msgs,
        "temperature": 0.1,
        "top_p": 0.9,
        "max_tokens": max_tokens,
        "stream": false,
        "repeat_penalty": 1.0,
        "presence_penalty": 0.0,
        "frequency_penalty": 0.0,
    })
    .to_string();
    ask_with(id, &body, cancel)
}

/// What the picture brain sees in a small JPEG.
pub fn look(jpeg: &[u8], name: &str, cancel: &AtomicBool) -> Result<String, String> {
    use base64::Engine;
    let ask = if name.trim().is_empty() { LOOK_RULES.to_owned() } else { format!("{LOOK_RULES} The user calls this picture: {name}.") };
    let body = serde_json::json!({
        "messages": [{ "role": "user", "content": [
            { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)) } },
            { "type": "text", "text": ask },
        ]}],
        "temperature": 0.2,
        "max_tokens": 160,
        "stream": false,
    })
    .to_string();
    ask_with(EYES.id, &body, cancel).map(|(s, _)| s.trim().replace(['\r', '\n'], " "))
}

fn ask_with(id: &str, body: &str, cancel: &AtomicBool) -> Result<(String, bool), String> {
    let mut slot = SERVER.lock().unwrap_or_else(|p| p.into_inner());
    let mut id = id.to_owned();
    let mut fell_back = false;
    let alive = slot.as_mut().is_some_and(|r| r.model == id && matches!(r.child.try_wait(), Ok(None)));
    if !alive {
        stop_running(&mut slot);
        let started = start(&id, cancel).or_else(|first| {
            if cancel.load(Ordering::Relaxed) {
                return Err(first);
            }
            // Memory may still be going back from whatever just closed: wait a moment and try once more.
            std::thread::sleep(Duration::from_secs(4));
            start(&id, cancel)
        });
        match started {
            Ok(r) => *slot = Some(r),
            Err(e) if (id == SMARTER.id || id == CAREFUL.id) && has_model(QUICKER.id) && !cancel.load(Ordering::Relaxed) => {
                let _ = e;
                id = QUICKER.id.to_owned();
                fell_back = true;
                *slot = Some(start(&id, cancel)?);
            }
            Err(e) => return Err(e),
        }
    }
    let r = slot.as_mut().expect("running");
    r.last_used = Instant::now();
    let (code, body) = http(r.port, "POST", "/v1/chat/completions", body, Duration::from_secs(600), cancel)?;
    r.last_used = Instant::now();
    if code != 200 {
        return Err(format!("Fido's brain had a problem (error {code})."));
    }
    Ok((reply_from(&body)?, fell_back))
}

/// Frees the memory when the brain hasn't been used for a while. Never waits for a brain that's busy.
pub fn stop_if_idle(idle: Duration) {
    if let Ok(mut slot) = SERVER.try_lock()
        && slot.as_ref().is_some_and(|r| r.last_used.elapsed() > idle)
    {
        stop_running(&mut slot);
    }
}

pub fn stop() {
    if let Ok(mut slot) = SERVER.try_lock() {
        stop_running(&mut slot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchunks() {
        assert_eq!(unchunk(b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"), b"hello world");
    }

    #[test]
    fn reads_replies() {
        assert_eq!(reply_from(r#"{"choices":[{"message":{"role":"assistant","content":"Woof."}}]}"#).unwrap(), "Woof.");
        assert!(request_json(&[("user".into(), "Hi \"Fido\"".into())], 320).contains(r#""content":"Hi \"Fido\"""#));
    }
}
