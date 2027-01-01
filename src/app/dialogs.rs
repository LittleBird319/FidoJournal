//! Small windows: passwords, first run, and lists of entries to choose from.

use std::path::Path;

use fido_core::{
    model::{Entry, Journal},
    storage::{self, AppSettings},
    view,
};
use wx_utils::{add_ok_cancel_footer, build_ok_cancel_buttons, form::Form, show_info};
use wxdragon::prelude::*;

use crate::{APP, speech};

pub const NO_ADVICE: &str = "Fido is a diary. It is not a doctor, therapist, counselor, lawyer, financial adviser or any other professional, \
and it is not allowed to act like one. Fido may share opinions based on what you've written, but it never gives medical, \
mental health, legal, financial or other professional advice, and like any AI it can make mistakes. \
If you need that kind of help, please reach out to a qualified person.";

/// The kind of message, so Windows plays the matching sound from the user's sound scheme, as it
/// does for its own message boxes. People who rely on those sounds hear what kind of message it is
/// even without speech.
#[derive(Clone, Copy)]
pub enum Kind {
    Question,
    Exclamation,
    Information,
}

pub fn system_sound(kind: Kind) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            System::Diagnostics::Debug::MessageBeep,
            UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONEXCLAMATION, MB_ICONQUESTION},
        };
        let k = match kind {
            Kind::Question => MB_ICONQUESTION,
            Kind::Exclamation => MB_ICONEXCLAMATION,
            Kind::Information => MB_ICONASTERISK,
        };
        // SAFETY: MessageBeep only plays a sound.
        unsafe {
            MessageBeep(k);
        }
    }
    #[cfg(not(windows))]
    let _ = kind;
}

/// Asks Yes or No, with Windows' question sound.
pub fn yes_no(parent: &dyn WxWidget, message: impl std::fmt::Display) -> bool {
    system_sound(Kind::Question);
    wx_utils::confirm(parent, message, APP)
}

/// A notice, with Windows' information sound.
pub fn info(parent: &dyn WxWidget, message: impl std::fmt::Display) {
    system_sound(Kind::Information);
    show_info(parent, message, APP);
}

pub fn problem(parent: &dyn WxWidget, message: &str) {
    crate::sounds::play(crate::sounds::Sound::Problem);
    system_sound(Kind::Exclamation);
    show_info(parent, message, APP);
}

/// Asks for the journal's password. None if the user gave up.
pub fn ask_password(parent: &dyn WxWidget, message: &str) -> Option<String> {
    let dialog = Dialog::builder(parent, APP).build();
    let form = Form::new(dialog);
    form.add(|p| StaticText::builder(p).with_label(message).build());
    let box_ = form.labeled("&Password:", |p| TextCtrl::builder(p).with_style(TextCtrlStyle::Password).build());
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "OK");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    box_.set_focus();
    speech::say_after(message);
    let answer = (dialog.show_modal() == ID_OK).then(|| box_.get_value());
    dialog.destroy();
    answer
}

/// Asks for a new password twice. None if the user cancels.
pub fn new_password(parent: &dyn WxWidget) -> Option<String> {
    let dialog = Dialog::builder(parent, "Journal password").build();
    let form = Form::new(dialog);
    form.add(|p| {
        StaticText::builder(p)
            .with_label("Choose a password for your journal. If it's forgotten, nobody can open the journal, not even Fido, so keep it somewhere safe.")
            .build()
    });
    let a = form.labeled("&Password:", |p| TextCtrl::builder(p).with_style(TextCtrlStyle::Password).build());
    let b = form.labeled("Type it a&gain:", |p| TextCtrl::builder(p).with_style(TextCtrlStyle::Password).build());
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "OK");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    a.set_focus();
    let result = loop {
        if dialog.show_modal() != ID_OK {
            break None;
        }
        if a.get_value().is_empty() {
            problem(&dialog, "Type a password, or choose Cancel.");
            a.set_focus();
        } else if a.get_value() != b.get_value() {
            problem(&dialog, "The two passwords aren't the same. Type them again.");
            a.set_value("");
            b.set_value("");
            a.set_focus();
        } else {
            break Some(a.get_value());
        }
    };
    dialog.destroy();
    result
}

/// Welcome, the promise about advice, where to keep the journal, and an optional password. False if the user chose Exit.
pub fn first_run(parent: &dyn WxWidget, settings: &mut AppSettings) -> Option<Option<String>> {
    let dialog = Dialog::builder(parent, "Welcome to Fido").build();
    let form = Form::new(dialog);
    let welcome = format!("Welcome to Fido. Your secrets are safe with me.\r\n\r\n{NO_ADVICE}");
    let intro = form.labeled("&Welcome:", |p| {
        TextCtrl::builder(p)
            .with_value(&welcome)
            .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly)
            .with_size(Size::new(460, 170))
            .build()
    });
    let file = form.labeled("&Keep my journal here:", |p| {
        TextCtrl::builder(p).with_value(&storage::default_journal_file().to_string_lossy()).build()
    });
    let browse = form.add(|p| Button::builder(p).with_label("B&rowse for where to keep the journal...").build());
    let use_pw = form.check_box("&Lock my journal with a password");
    use_pw.set_value(true);
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "Start");
    cancel.set_label("Exit");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    browse.on_click(move |_| {
        let fd = FileDialog::builder(&dialog)
            .with_message("Where should Fido keep your journal?")
            .with_wildcard("Fido journals (*.fido)|*.fido")
            .with_style(FileDialogStyle::Save)
            .build();
        if fd.show_modal() == ID_OK
            && let Some(path) = fd.get_path()
        {
            file.set_value(&path);
        }
    });
    intro.set_focus();
    speech::say_after(&welcome.replace("\r\n", " "));
    let result = loop {
        if dialog.show_modal() != ID_OK {
            break None;
        }
        let mut path = file.get_value().trim().to_owned();
        if !path.to_lowercase().ends_with(".fido") {
            path.push_str(".fido");
        }
        let p = Path::new(&path);
        if p.parent().is_some_and(|d| std::fs::create_dir_all(d).is_err()) {
            problem(&dialog, "Fido can't keep the journal there. Choose another place.");
            continue;
        }
        if p.exists() && !yes_no(&dialog, "There's already a journal there. Open it instead of starting a new one?") {
            continue;
        }
        let mut password = None;
        if use_pw.get_value() && !p.exists() {
            match new_password(&dialog) {
                Some(pw) => password = Some(pw),
                None => continue,
            }
        }
        settings.journal_file = Some(path);
        settings.first_run_done = true;
        break Some(password);
    };
    dialog.destroy();
    result
}

/// Shows entries to choose from, or with a search box, finds words. Returns the ID of the entry chosen.
/// A read-only box under a list that shows, in full, what the list is on. A long list line can be cut
/// off when the screen reader reads it as one item, so arrowing to an item also says all of it, and
/// Tab (or Alt R) to this box reads it again at your own pace.
/// Call the returned function after filling or moving the list in code (that doesn't count as moving).
pub fn reading_under(form: &Form<Dialog>, list: ListBox, texts: std::rc::Rc<std::cell::RefCell<Vec<String>>>) -> impl Fn() + Clone + 'static {
    let reading = form.labeled_above("&Reading:", true, |p| {
        TextCtrl::builder(p).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).with_size(Size::new(700, 160)).build()
    });
    let current = {
        let texts = texts.clone();
        move || list.get_selection().and_then(|i| texts.borrow().get(i as usize).cloned()).unwrap_or_default()
    };
    let update = {
        let current = current.clone();
        move || reading.set_value(&current())
    };
    // The list line is short (an entry's date and time, a message's heading), so the screen reader
    // says all of it; Fido then says the rest after it, so nothing is cut off. He used to say the
    // whole item, date and all, which cut the screen reader off in the middle of the date
    // ("Fr... Friday"). Arrowing on makes the screen reader start the next one.
    let read_soon = std::rc::Rc::new(wxdragon::timer::Timer::new(&list));
    read_soon.on_tick(move |_| {
        let text = current();
        let line = list.get_string_selection().unwrap_or_default();
        let rest = text.strip_prefix(line.as_str()).unwrap_or(&text).trim();
        if !rest.is_empty() {
            speech::say_after(&rest.replace("\r\n", " "));
        }
    });
    let u = update.clone();
    list.on_selection_changed(move |_| {
        u();
        read_soon.start(250, true);
    });
    update
}

/// The first line of an item's full text: what its list line shows.
pub fn head(full: &str) -> String {
    full.lines().next().unwrap_or_default().trim_end().to_owned()
}

pub fn entry_list(parent: &dyn WxWidget, journal: &Journal, title: &str, given: Option<Vec<&Entry>>) -> Option<String> {
    let dialog = Dialog::builder(parent, title).build();
    let form = Form::new(dialog);
    let searching = given.is_none();
    let words = searching.then(|| form.labeled("&Words to find:", |p| TextCtrl::builder(p).with_style(TextCtrlStyle::ProcessEnter).build()));
    let results = form.labeled_above("&Entries:", true, |p| ListBox::builder(p).with_size(Size::new(700, 300)).build());
    let full = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let show_full = reading_under(&form, results, full.clone());
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "&Go to it");
    cancel.set_label("Close");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();

    let ids = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let fill = {
        let ids = ids.clone();
        let full = full.clone();
        let show_full = show_full.clone();
        move |list: &[&Entry]| {
            results.clear();
            for e in list {
                results.append(&head(&view::full_text(e, journal)));
            }
            if list.is_empty() {
                results.append("None found");
            }
            results.set_selection(0, true);
            *ids.borrow_mut() = list.iter().map(|e| e.id.clone()).collect();
            *full.borrow_mut() = list.iter().map(|e| view::full_text(e, journal)).collect();
            show_full();
        }
    };
    // When the window opens on a list, the screen reader says the title and the first entry's line
    // (its date). Then Fido reads the rest of that entry, and last how many there are: the date once,
    // the entry, then the count. He used to say the count first, before the screen reader got to
    // the entry, so the date came again after it.
    let opening = std::rc::Rc::new(wxdragon::timer::Timer::new(&dialog));
    if let Some(list) = &given {
        fill(list);
        results.set_focus();
        let count = if list.is_empty() { "None found.".to_owned() } else { format!("{}.", fido_core::datetext::count(list.len(), "entry", "entries")) };
        let first = full.borrow().first().cloned().unwrap_or_default();
        let line = head(&first);
        let rest = first.strip_prefix(line.as_str()).unwrap_or(&first).trim().replace("\r\n", " ");
        let said = if rest.is_empty() || list.is_empty() { count } else { format!("{rest} {count}") };
        opening.on_tick(move |_| speech::say_after(&said));
        opening.start(400, true);
    }
    if let Some(words) = words {
        words.set_focus();
        let journal_ptr = journal as *const Journal;
        let ids2 = ids.clone();
        let (full2, show_full2) = (full.clone(), show_full.clone());
        words.on_text_enter(move |_| {
            // SAFETY: the dialog is modal, so the journal outlives every event it handles.
            let journal = unsafe { &*journal_ptr };
            let found = view::find(journal, &words.get_value());
            results.clear();
            for e in &found {
                results.append(&head(&view::full_text(e, journal)));
            }
            if found.is_empty() {
                results.append("None found");
            }
            results.set_selection(0, true);
            *ids2.borrow_mut() = found.iter().map(|e| e.id.clone()).collect();
            *full2.borrow_mut() = found.iter().map(|e| view::full_text(e, journal)).collect();
            show_full2();
            if found.is_empty() {
                speech::say("No entries found.");
            } else {
                speech::say(&format!("{} found.", fido_core::datetext::count(found.len(), "entry", "entries")));
                results.set_focus();
            }
        });
    }
    results.on_item_double_clicked(move |_| dialog.end_modal(ID_OK));
    let chosen = loop {
        if dialog.show_modal() != ID_OK {
            break None;
        }
        // Enter in the search box finds; it only goes to an entry from the list.
        if words.is_some_and(|w| w.has_focus()) {
            continue;
        }
        let i = results.get_selection().unwrap_or(0) as usize;
        if let Some(id) = ids.borrow().get(i) {
            break Some(id.clone());
        }
    };
    opening.stop();
    drop(opening);
    dialog.destroy();
    chosen
}

/// Shows text to read, with a Close button.
/// Choosing one of a few things from a list. None if cancelled.
pub fn choose(parent: &dyn WxWidget, title: &str, label: &str, items: &[String]) -> Option<usize> {
    let dialog = Dialog::builder(parent, title).build();
    let form = Form::new(dialog);
    let list = form.labeled_above(label, true, |p| ListBox::builder(p).with_size(Size::new(460, 200)).build());
    for i in items {
        list.append(i);
    }
    list.set_selection(0, true);
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "OK");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    list.on_item_double_clicked(move |_| dialog.end_modal(ID_OK));
    ignore_held_enter(&dialog);
    list.set_focus();
    let chosen = (dialog.show_modal() == ID_OK).then(|| list.get_selection()).flatten().map(|i| i as usize);
    dialog.destroy();
    chosen
}

pub fn reading(parent: &dyn WxWidget, title: &str, text: &str) {
    wx_utils::show_text(parent, title, text);
}

/// True if this key press is Windows repeating a key that's still held down, not a new press.
/// The repeats of an Enter pressed in one window can land in the window that opens or comes back
/// next, which then acts on them as if Enter had been pressed there: that's how the event window
/// kept coming back after Save or Cancel. Windows sets bit 30 of the key's flags on a repeat.
pub fn is_repeat(key: &wxdragon::event::KeyboardEvent) -> bool {
    key.get_raw_key_flags().map(|f| f & (1 << 30) != 0).unwrap_or(false)
}

/// True while Enter is physically held down.
pub fn enter_held() -> bool {
    #[cfg(windows)]
    unsafe {
        (windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x0D) as u16 & 0x8000) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// With FIDO_TRACE set (by the keyboard test), notes what Fido did, in the same file as the dialogs.
pub fn trace(what: &str) {
    if let Some(path) = std::env::var_os("FIDO_TRACE") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "fido: {what}");
        }
    }
}

/// A window that opens because Enter was pressed in the one before (OK, Save) mustn't take that same
/// Enter, still held down, as its own answer. Windows' repeats of a held key never count, and for
/// the first moment after the window opens, neither does an Enter that was already down when it
/// opened. After that, every press of Enter works as usual.
pub fn ignore_held_enter(dialog: &Dialog) {
    let carried = enter_held();
    let opened = std::time::Instant::now();
    dialog.on_char_hook(move |event| {
        if let WindowEventData::Keyboard(key) = &event
            && matches!(key.get_key_code(), Some(WXK_RETURN | WXK_NUMPAD_ENTER))
        {
            let early = carried && opened.elapsed() < std::time::Duration::from_millis(1500) && enter_held();
            if is_repeat(key) || early {
                trace("ignored an Enter held from before");
                event.skip(false);
                return;
            }
        }
        event.skip(true);
    });
}
