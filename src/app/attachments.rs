//! An entry's attachments: pictures, recordings, documents, anything. Add, open, describe and
//! remove them. Every attachment has a description, so pictures make sense when read with a
//! screen reader years later.

use std::path::{Path, PathBuf};

use fido_core::{datetext::count, media, model::Attachment};
use wx_utils::{add_ok_cancel_footer, build_ok_cancel_buttons, form::Form};
use wxdragon::prelude::*;

use crate::{
    audio,
    dialogs::{problem, yes_no},
    speech,
};

/// An attachment kept with the entry, or a file chosen now that's kept when the entry is saved.
#[derive(Clone)]
pub struct Item {
    pub saved: Option<Attachment>,
    pub pending: Option<PathBuf>,
    pub name: String,
}

impl Item {
    pub fn from_saved(a: &Attachment) -> Self {
        Self { saved: Some(a.clone()), pending: None, name: a.name.clone() }
    }

    pub fn extension(&self) -> String {
        let f = self.saved.as_ref().map(|a| PathBuf::from(&a.file)).or_else(|| self.pending.clone()).unwrap_or_default();
        f.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default()
    }
}

const AUDIO: [&str; 10] = [".wav", ".mp3", ".m4a", ".aac", ".wma", ".ogg", ".opus", ".flac", ".amr", ".3gp"];
const PICTURES: [&str; 9] = [".jpg", ".jpeg", ".png", ".gif", ".bmp", ".heic", ".webp", ".tif", ".tiff"];

pub fn is_audio(ext: &str) -> bool {
    AUDIO.contains(&ext)
}

pub fn is_picture(ext: &str) -> bool {
    PICTURES.contains(&ext)
}

pub fn kind(ext: &str) -> String {
    if is_audio(ext) {
        return "audio".into();
    }
    if is_picture(ext) {
        return "picture".into();
    }
    match ext {
        ".pdf" => "PDF".into(),
        ".doc" | ".docx" => "Word document".into(),
        ".txt" => "text file".into(),
        ".mp4" | ".mov" => "video".into(),
        e if e.len() > 1 => format!("{} file", e[1..].to_uppercase()),
        _ => "file".into(),
    }
}

/// A name for a newly attached file: its file name without the extension, tidied.
pub fn name_for(path: &Path) -> String {
    let n = path.file_stem().map(|s| s.to_string_lossy().replace('_', " ")).unwrap_or_default();
    let n = n.trim();
    if n.is_empty() { "Attachment".into() } else { n.to_owned() }
}

/// Opens a file in its usual program.
pub fn shell_open(file: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let wide: Vec<u16> = file.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        let verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
        // SAFETY: opens the file with its registered program.
        let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), wide.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
        if (r as isize) <= 32 {
            return Err("Windows has no program to open this kind of file.".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        Err("not on Windows".into())
    }
}

/// Unlocked copies made to open attachments are deleted when Fido starts and closes.
pub fn clean_temporary() {
    if let Ok(dir) = std::fs::read_dir(std::env::temp_dir()) {
        for f in dir.flatten() {
            if f.file_name().to_string_lossy().starts_with("Fido ") && f.path().is_file() {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}

/// Opens an attachment: audio plays in Fido (the same key stops it); anything else opens in its usual program.
pub fn open(parent: &dyn WxWidget, item: &Item, journal_file: &Path, password: &str) {
    let file = match (&item.pending, &item.saved) {
        (Some(p), _) => p.clone(),
        (None, Some(a)) => match media::playable(journal_file, password, a) {
            Ok((p, _)) => p,
            Err(e) => {
                problem(parent, &format!("The attachment couldn't be opened: {e}"));
                return;
            }
        },
        _ => return,
    };
    if is_audio(&item.extension()) {
        if audio::playing() {
            audio::stop_playing();
            speech::say("Stopped.");
            return;
        }
        match audio::play(&file) {
            Ok(()) => speech::say_after(&format!("Playing {}. The same key stops it.", item.name)),
            Err(e) => problem(parent, &format!("Fido couldn't play it: {e}")),
        }
        return;
    }
    match shell_open(&file) {
        Ok(()) => speech::say_after(&format!("Opening {}.", item.name)),
        Err(e) => problem(parent, &e),
    }
}

fn pick_files(parent: &dyn WxWidget) -> Vec<PathBuf> {
    let fd = FileDialog::builder(parent)
        .with_message("Attach files")
        .with_wildcard("All files|*.*|Pictures|*.jpg;*.jpeg;*.png;*.gif;*.heic;*.bmp|Audio|*.wav;*.mp3;*.m4a;*.wma;*.ogg|Documents|*.pdf;*.docx;*.doc;*.txt")
        .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist | FileDialogStyle::Multiple)
        .build();
    if fd.show_modal() != ID_OK {
        return Vec::new();
    }
    let mut list = Vec::new();
    for f in fd.get_paths() {
        let p = PathBuf::from(f);
        let len = std::fs::metadata(&p).map_or(0, |m| m.len());
        if len > 200 * 1024 * 1024
            && !yes_no(parent, format!("{} is very big ({} MB). Attach it anyway?", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), len / 1024 / 1024))
        {
            continue;
        }
        list.push(p);
    }
    list
}

fn size_text(bytes: u64) -> String {
    if bytes < 1024 * 1024 { format!("{} KB", (bytes / 1024).max(1)) } else { format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0).replace(".0 MB", " MB") }
}

fn describe(parent: &dyn WxWidget, item: &Item) -> Option<String> {
    let dialog = Dialog::builder(parent, "Describe the attachment").build();
    let form = Form::new(dialog);
    form.add(|p| {
        StaticText::builder(p)
            .with_label(if is_picture(&item.extension()) { "Say what's in the picture, so it makes sense when you come back to it." } else { "A name or description for this attachment." })
            .build()
    });
    let text = form.labeled_above("&Description:", true, |p| TextCtrl::builder(p).with_value(&item.name).with_style(TextCtrlStyle::MultiLine).with_size(Size::new(460, 70)).build());
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "OK");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    text.set_focus();
    text.select_all();
    let r = (dialog.show_modal() == ID_OK).then(|| text.get_value().replace("\r\n", " ").replace('\n', " ").trim().to_owned()).filter(|t| !t.is_empty());
    dialog.destroy();
    r
}

/// The attachments window. Changes `items`, and adds what was removed to `removed`. True when anything changed.
pub fn window(parent: &dyn WxWidget, title: &str, items: &mut Vec<Item>, removed: &mut Vec<Attachment>, journal_file: &Path, password: &str, add_now: bool) -> bool {
    let dialog = Dialog::builder(parent, title).build();
    let form = Form::new(dialog);
    let list = form.labeled_above("&Attachments:", true, |p| ListBox::builder(p).with_size(Size::new(640, 220)).build());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    const ADD: i32 = ID_HIGHEST + 71;
    const OPEN: i32 = ID_HIGHEST + 72;
    const DESCRIBE: i32 = ID_HIGHEST + 73;
    const REMOVE: i32 = ID_HIGHEST + 74;
    for (id, label) in [(ADD, "A&dd files..."), (OPEN, "&Open"), (DESCRIBE, "Des&cribe..."), (REMOVE, "&Remove")] {
        let b = Button::builder(&dialog).with_id(id).with_label(label).build();
        b.on_click(move |_| dialog.end_modal(id));
        row.add(&b, 0, SizerFlag::All, 4);
    }
    let done = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Done").build();
    row.add(&done, 0, SizerFlag::All, 4);
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    list.on_char_hook(move |event| {
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event {
            match (key.control_down(), key.get_key_code()) {
                (false, Some(WXK_RETURN | WXK_NUMPAD_ENTER)) => return dialog.end_modal(OPEN),
                (false, Some(WXK_DELETE | WXK_NUMPAD_DELETE)) => return dialog.end_modal(REMOVE),
                (false, Some(WXK_F2)) => return dialog.end_modal(DESCRIBE),
                (false, Some(WXK_INSERT)) => return dialog.end_modal(ADD),
                (true, Some(c)) if c == 'O' as i32 => return dialog.end_modal(ADD),
                _ => {}
            }
        }
        event.skip(true);
    });
    list.on_item_double_clicked(move |_| dialog.end_modal(OPEN));
    let mut changed = false;
    let mut select = 0usize;
    let mut first = true;
    loop {
        list.clear();
        for it in items.iter() {
            let path = it.pending.clone().or_else(|| it.saved.as_ref().map(|a| media::folder(journal_file).join(&a.file)));
            let size = path.and_then(|p| std::fs::metadata(p).ok()).map(|m| format!(", {}", size_text(m.len()))).unwrap_or_default();
            let seen = it.saved.as_ref().filter(|a| !a.seen.is_empty()).map(|a| format!(". Fido sees: {}", a.seen)).unwrap_or_default();
            list.append(&format!("{}. {}{size}{}{seen}", it.name, kind(&it.extension()), if it.pending.is_some() { ", added now" } else { "" }));
        }
        if items.is_empty() {
            list.append("No attachments");
        }
        list.set_selection(select.min(list.get_count().saturating_sub(1) as usize) as u32, true);
        list.set_focus();
        let action = if first && add_now {
            first = false;
            ADD
        } else {
            if first {
                first = false;
                speech::say_after(&if items.is_empty() {
                    "No attachments. Choose Add files to attach some.".to_owned()
                } else {
                    format!("{}. Enter opens, F2 describes, Delete removes.", count(items.len(), "attachment", "attachments"))
                });
            }
            dialog.show_modal()
        };
        let at = list.get_selection().map_or(0, |i| i as usize);
        select = at;
        match action {
            ADD => {
                let files = pick_files(&dialog);
                if files.is_empty() {
                    continue;
                }
                let n = files.len();
                for f in files {
                    items.push(Item { name: name_for(&f), saved: None, pending: Some(f) });
                }
                changed = true;
                select = items.len() - 1;
                speech::say_after(&format!("{} attached. F2 lets you describe each one.", count(n, "file", "files")));
            }
            OPEN => {
                if let Some(it) = items.get(at) {
                    open(&dialog, it, journal_file, password);
                }
            }
            DESCRIBE => {
                let Some(it) = items.get(at).cloned() else { continue };
                if let Some(name) = describe(&dialog, &it) {
                    items[at].name = name;
                    changed = true;
                    speech::say("Described.");
                }
            }
            REMOVE => {
                let Some(it) = items.get(at).cloned() else { continue };
                let note = if it.pending.is_some() { "" } else { " It stays in your backups until they're replaced." };
                if yes_no(&dialog, format!("Remove {} from this entry?{note}", it.name)) {
                    items.remove(at);
                    if let Some(a) = it.saved {
                        removed.push(a);
                    }
                    changed = true;
                    speech::say("Removed.");
                }
            }
            _ => break,
        }
    }
    audio::stop_playing();
    dialog.destroy();
    changed
}

/// Keeps the attachments as the entry will have them: saved ones with their names, new files
/// copied (locked) into the media folder, removed ones deleted. Problems are said, words are kept.
pub fn keep(parent: &dyn WxWidget, items: &[Item], removed: &[Attachment], journal_file: &Path, password: &str, discard_recordings: bool) -> Vec<Attachment> {
    let mut kept = Vec::new();
    for it in items {
        match (&it.saved, &it.pending) {
            (Some(a), _) => {
                let mut a = a.clone();
                a.name = it.name.clone();
                kept.push(a);
            }
            (None, Some(p)) => {
                if discard_recordings && it.name.starts_with("Recording, ") {
                    continue;
                }
                match media::add(journal_file, password, p, &it.name) {
                    Ok(a) => kept.push(a),
                    Err(e) => problem(parent, &format!("{} couldn't be kept with the entry: {e} Your words are saved.", it.name)),
                }
            }
            _ => {}
        }
    }
    for r in removed {
        media::delete(journal_file, r);
    }
    kept
}
