//! Importing a diary (Word, or Momento's text export) and saving the journal as Word documents.
//! A backup is made before importing; nothing already in the journal is changed. Exact copies are
//! skipped; near copies are shown to the user, who decides.

use std::path::{Path, PathBuf};

use chrono::{Datelike, Local};
use fido_core::{
    datetext::{self, count},
    import::{self, ReadResult, SimilarPair},
    office::{self, OfficeError},
    storage, word,
};
use wx_utils::form::Form;
use wxdragon::prelude::*;

use crate::{
    App,
    dialogs::{self, problem, yes_no},
    sounds::{self, Sound},
    speech::{say, say_after},
};

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn read_file(parent: &dyn WxWidget, file: &Path, default_time: chrono::NaiveTime) -> Result<Option<ReadResult>, String> {
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
        let text = String::from_utf8_lossy(&bytes);
        return Ok(Some(import::momento(text.trim_start_matches('\u{feff}'))));
    }
    if office::is_locked(&bytes) {
        let mut tries = 0;
        loop {
            let message = if tries == 0 {
                format!("{} has a password. Type it so Fido can import it. Fido uses it only to open this file, and never saves it.", file_name(file))
            } else {
                format!("That password didn't open {}. Try again.", file_name(file))
            };
            let Some(pw) = dialogs::ask_password(parent, &message) else { return Ok(None) };
            match word::read(&bytes, Some(&pw)) {
                Ok(p) => return Ok(Some(import::from_paragraphs(&p, default_time))),
                Err(OfficeError::WrongPassword) => tries += 1,
                Err(e) => return Err(e.to_string()),
            }
        }
    }
    let p = word::paragraphs(&bytes)?;
    Ok(Some(import::from_paragraphs(&p, default_time)))
}

fn two_texts(parent: &dyn WxWidget, title: &str, first: (&str, &str), second: (&str, &str)) -> i32 {
    let dialog = Dialog::builder(parent, title).build();
    let form = Form::new(dialog);
    let a = form.labeled_above(first.0, true, |p| TextCtrl::builder(p).with_value(first.1).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).with_size(Size::new(560, 120)).build());
    form.labeled_above(second.0, true, |p| TextCtrl::builder(p).with_value(second.1).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).with_size(Size::new(560, 120)).build());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    for (id, label) in [(ID_YES, "&Keep both"), (ID_NO, "&Skip this one"), (ID_CANCEL, "Stop reviewing")] {
        let b = Button::builder(&dialog).with_id(id).with_label(label).build();
        b.on_click(move |_| dialog.end_modal(id));
        row.add(&b, 0, SizerFlag::All, 4);
    }
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    a.set_focus();
    let r = dialog.show_modal();
    dialog.destroy();
    r
}

/// Shows each near copy beside the entry already there. Returns how many the user kept.
fn review_similar(parent: &dyn WxWidget, j: &mut fido_core::model::Journal, pairs: &[SimilarPair]) -> usize {
    let one = pairs.len() == 1;
    let choices = if one { ["Review it", "Keep it", "Skip it"] } else { ["Review them one by one", "Keep them all", "Skip them all"] }.map(String::from);
    let how = dialogs::choose(
        parent,
        "Nearly the same entries",
        &format!(
            "{} nearly, but not exactly, the same as {} already in your journal on the same day. Fido didn't add {} yet.",
            if one { "One entry is".to_owned() } else { format!("{} entries are", pairs.len()) },
            if one { "an entry" } else { "entries" },
            if one { "it" } else { "them" }
        ),
        &choices,
    );
    match how {
        Some(1) => pairs.iter().filter(|p| import::keep_similar(j, p)).count(),
        Some(0) => {
            let mut kept = 0;
            for (i, p) in pairs.iter().enumerate() {
                let r = two_texts(
                    parent,
                    &format!("Nearly the same, {} of {}", i + 1, pairs.len()),
                    ("&Already in your journal:", &format!("{}\r\n\r\n{}", datetext::date_and_time(p.existing.when), p.existing.text.replace('\n', "\r\n"))),
                    ("&From the file:", &format!("{}\r\n\r\n{}", datetext::date_and_time(p.new.when), p.new.text.replace('\n', "\r\n"))),
                );
                if r == ID_YES && import::keep_similar(j, p) {
                    kept += 1;
                }
                if r == ID_CANCEL {
                    break;
                }
            }
            kept
        }
        _ => 0,
    }
}

impl App {
    /// Control I: import a diary.
    pub fn import_diary(&self) {
        let start = self.settings.borrow().last_import_folder.clone().filter(|f| Path::new(f).is_dir()).unwrap_or_default();
        let fd = FileDialog::builder(&self.frame)
            .with_message("Import a diary")
            .with_default_dir(&start)
            .with_wildcard("Word documents (*.docx)|*.docx|Momento export (*.txt)|*.txt|All files|*.*")
            .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
            .build();
        if fd.show_modal() != ID_OK {
            return;
        }
        let Some(file) = fd.get_path().map(PathBuf::from) else { return };
        self.settings.borrow_mut().last_import_folder = file.parent().map(|p| p.to_string_lossy().into_owned());
        storage::save_settings(&self.settings.borrow());
        let default_time = self.settings.borrow().default_import_time();
        let read = match read_file(&self.frame, &file, default_time) {
            Ok(Some(r)) => r,
            Ok(None) => return,
            Err(e) => {
                problem(&self.frame, &format!("Fido couldn't read {}: {e}", file_name(&file)));
                return;
            }
        };
        if read.entries.is_empty() {
            problem(&self.frame, &format!("Fido didn't find any entries in {}. Each entry should start with a date on its own line.", file_name(&file)));
            return;
        }
        self.back_up(false);
        let mut j = self.journal.borrow().clone();
        let result = import::merge(&mut j, &read.entries);
        // Entries that are only a quotation: offer to keep them as quotes instead.
        let quote_like: Vec<String> = result.added.iter().filter(|id| j.entries.iter().any(|e| e.id == **id && import::split_quote(&e.text).is_some())).cloned().collect();
        let mut made_quotes = 0;
        if let Some(first) = quote_like.first().and_then(|id| j.entries.iter().find(|e| e.id == *id)) {
            let example: String = if first.text.chars().count() > 120 { format!("{}...", first.text.chars().take(120).collect::<String>()) } else { first.text.clone() };
            let one = quote_like.len() == 1;
            if yes_no(
                &self.frame,
                format!(
                    "{} only a quotation, like:\r\n\r\n{example}\r\n\r\nSave {} instead, so {} take up an entry?",
                    if one { "One entry is".to_owned() } else { format!("{} entries are", quote_like.len()) },
                    if one { "it as a quote" } else { "them as quotes" },
                    if one { "it doesn't" } else { "they don't" }
                ),
            ) {
                for id in &quote_like {
                    if import::make_quote(&mut j, id) {
                        made_quotes += 1;
                    }
                }
            }
        }
        let kept_similar = if result.similar.is_empty() { 0 } else { review_similar(&self.frame, &mut j, &result.similar) };
        let added_now: Vec<&fido_core::model::Entry> = j.entries.iter().filter(|e| result.added.contains(&e.id)).collect();
        let guessed = added_now.iter().filter(|e| e.time_guessed).count();
        let entries = added_now.len() + kept_similar;
        *self.journal.borrow_mut() = j;
        self.save();
        self.refill(None);
        let mut lines = vec![format!("Imported {} from {}.", count(entries, "entry", "entries"), file_name(&file))];
        if made_quotes > 0 {
            lines.push(format!("Saved {}.", count(made_quotes, "quote", "quotes")));
        }
        if result.duplicates > 0 {
            lines.push(format!("Skipped {} already in your journal.", count(result.duplicates, "entry", "entries")));
        }
        if !result.similar.is_empty() {
            lines.push(format!("Of {} nearly the same as one already there, you kept {kept_similar}.", count(result.similar.len(), "entry that was", "entries that were")));
        }
        if guessed > 0 {
            let t = datetext::time(Local::now().date_naive().and_time(default_time));
            lines.push(format!(
                "{} no time, so {} given {t}. Control Shift Y lists them so you can fix them.",
                count(guessed, "entry had", "entries had"),
                if guessed == 1 { "it was" } else { "they were" }
            ));
        }
        if !read.possible_starts.is_empty() {
            let n = read.possible_starts.len();
            lines.push(String::new());
            lines.push(format!(
                "In {}, a time sits right under a line of writing, with no blank line before it. Fido kept {} as part of the writing, but {} might be the start of a separate entry. You may want to check:",
                count(n, "place", "places"),
                if n == 1 { "it" } else { "them" },
                if n == 1 { "it" } else { "each" }
            ));
            let mut starts = read.possible_starts.clone();
            starts.sort();
            for w in starts {
                lines.push(format!("  {}", datetext::date_and_time(w)));
            }
        }
        say_after(&lines[0]);
        dialogs::reading(&self.frame, "Import finished", &lines.join("\r\n"));
        self.list.set_focus();
    }

    /// Control Shift X: the journal as Word documents, one per year.
    pub fn export_word(&self) {
        let years = word::years(&self.journal.borrow());
        if years.is_empty() {
            say("Your journal is empty, so there's nothing to save yet.");
            return;
        }
        let password = self.password.borrow().clone();
        let dialog = Dialog::builder(&self.frame, "Save as Word documents").build();
        let form = Form::new(dialog);
        form.add(|p| StaticText::builder(p).with_label("Fido saves each year as its own Word document, like Fido Journal 2025. Dates and times are headings, so H jumps between days in Word.").build());
        let which = form.labeled("&Which years:", |p| Choice::builder(p).build());
        which.append(&format!("Every year ({})", count(years.len(), "document", "documents")));
        for y in years.iter().rev() {
            let n = self.journal.borrow().entries.iter().filter(|e| e.when.year() == *y).count();
            which.append(&format!("{y} ({})", count(n, "entry", "entries")));
        }
        which.set_selection(0);
        let documents = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Documents").join("Fido Journal in Word");
        let folder = form.labeled("Save in &folder:", |p| TextCtrl::builder(p).with_value(&documents.to_string_lossy()).with_size(Size::new(420, -1)).build());
        let browse = form.add(|p| Button::builder(p).with_label("&Browse...").build());
        let with_fido = form.add(|p| CheckBox::builder(p).with_label("Include &Fido's thoughts and my replies").build());
        with_fido.set_value(true);
        let locked = form.add(|p| CheckBox::builder(p).with_label("&Lock the documents with my journal's password").build());
        locked.set_value(!password.is_empty());
        if password.is_empty() {
            locked.enable(false);
            form.add(|p| StaticText::builder(p).with_label("Your journal has no password, so the documents won't be locked.").build());
        }
        let (ok, cancel) = wx_utils::build_ok_cancel_buttons(&dialog, "Save");
        wx_utils::add_ok_cancel_footer(form.sizer(), ok, cancel);
        dialog.set_sizer_and_fit(form.sizer(), true);
        dialog.centre();
        browse.on_click(move |_| {
            let d = DirDialog::builder(&dialog, "Where should Fido save the Word documents?", &folder.get_value()).build();
            if d.show_modal() == ID_OK
                && let Some(p) = d.get_path()
            {
                folder.set_value(&p);
            }
        });
        which.set_focus();
        let go = dialog.show_modal() == ID_OK;
        let (sel, dir, fido_too, lock) = (which.get_selection().unwrap_or(0) as usize, folder.get_value().trim().to_owned(), with_fido.get_value(), locked.get_value());
        dialog.destroy();
        if !go {
            return;
        }
        let chosen: Vec<i32> = if sel == 0 { years.clone() } else { vec![years[years.len() - sel]] };
        let dir = PathBuf::from(dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            problem(&self.frame, &format!("Fido couldn't use that folder: {e}"));
            return;
        }
        let existing: Vec<i32> = chosen.iter().copied().filter(|y| dir.join(word::file_name(*y)).exists()).collect();
        if !existing.is_empty() {
            let what = if existing.len() == 1 {
                format!("{} is already there.", word::file_name(existing[0]))
            } else {
                format!("{} already there.", count(existing.len(), "of these documents is", "of these documents are"))
            };
            if !yes_no(&self.frame, format!("{what} Replace with the journal as it is now?")) {
                return;
            }
        }
        say(if lock { "Saving. Locking takes a moment for each year." } else { "Saving." });
        let mut saved = 0;
        for y in chosen {
            let bytes = word::year_document(&self.journal.borrow(), y, fido_too, if lock { &password } else { "" });
            let path = dir.join(word::file_name(y));
            let temp = path.with_extension("docx.saving");
            match std::fs::write(&temp, &bytes).and_then(|()| std::fs::rename(&temp, &path)) {
                Ok(()) => saved += 1,
                Err(e) => problem(&self.frame, &format!("{} couldn't be saved: {e}", word::file_name(y))),
            }
        }
        if saved > 0 {
            sounds::play(Sound::Saved);
            say(&format!(
                "{} saved in {}.{}",
                count(saved, "Word document", "Word documents"),
                dir.display(),
                if lock { " Word will ask for your journal's password to open them." } else { "" }
            ));
        }
    }
}
