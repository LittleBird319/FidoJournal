//! Talking with Fido: writing a reply, and the conversation window, where your own replies can be
//! changed (with spelling) or deleted. Fido's own thoughts stay as he wrote them, but can be deleted.

use std::{cell::RefCell, rc::Rc, sync::atomic::AtomicBool};

use fido_core::{datetext, model::FidoNote, view};
use wx_utils::{add_ok_cancel_footer, build_ok_cancel_buttons, form::Form};
use wxdragon::prelude::*;

use crate::{
    brain,
    dialogs::{problem, yes_no},
    speech,
};

/// Writes or changes a reply to Fido. Control S or Control Enter saves, F7 checks the spelling.
/// None if cancelled.
pub fn reply_dialog(parent: &dyn WxWidget, title: &str, initial: &str, dictionary: &mut Vec<String>) -> Option<String> {
    let dialog = Dialog::builder(parent, title).build();
    let form = Form::new(dialog);
    let text = form.labeled_above("Your &reply:", true, |p| {
        TextCtrl::builder(p)
            .with_value(initial)
            .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::Rich2)
            .with_size(Size::new(520, 180))
            .build()
    });
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "Sa&ve");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();

    let dict = Rc::new(RefCell::new(std::mem::take(dictionary)));
    // Saving a moment after the key, so the rest of the key press doesn't land elsewhere.
    let save_soon = Rc::new(wxdragon::timer::Timer::new(&dialog));
    save_soon.on_tick(move |_| dialog.end_modal(ID_OK));
    {
        let (save_soon, dict) = (save_soon.clone(), dict.clone());
        dialog.on_char_hook(move |event| {
            event.skip(false);
            if let WindowEventData::Keyboard(key) = &event
                && let Some(code) = key.get_key_code()
            {
                if code == WXK_F7 && !key.control_down() && !key.alt_down() {
                    crate::spell::check_box(&dialog, &text, &mut dict.borrow_mut());
                    return;
                }
                if key.control_down() && !key.alt_down() && (code == 'S' as i32 || code == WXK_RETURN || code == WXK_NUMPAD_ENTER) {
                    if !save_soon.is_running() {
                        save_soon.start(60, true);
                    }
                    return;
                }
            }
            event.skip(true);
        });
    }
    text.on_char(|event| {
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event
            && key.control_down()
            && matches!(key.get_key_code(), Some(10 | 13 | 19))
        {
            return;
        }
        event.skip(true);
    });
    text.set_focus();
    text.set_insertion_point_end();
    let answer = loop {
        if dialog.show_modal() != ID_OK {
            break None;
        }
        let t = text.get_value().replace("\r\n", "\n").trim().to_owned();
        if t.is_empty() {
            problem(&dialog, "Write your reply first, or choose Cancel.");
            text.set_focus();
            continue;
        }
        break Some(t);
    };
    save_soon.stop();
    dialog.destroy();
    *dictionary = dict.take();
    answer
}

/// What the conversation window changed.
pub struct Changed {
    pub notes: Vec<FidoNote>,
    pub dictionary: Vec<String>,
    /// The ID-free position of a reply that was changed and is now the last thing said: Fido can answer it again.
    pub answer_again: bool,
}

/// The conversation under an entry, oldest first. Enter or Alt E changes one of your replies,
/// Delete or Alt D deletes a message. None when nothing changed.
pub fn conversation(parent: &dyn WxWidget, notes: &[FidoNote], dictionary: &[String]) -> Option<Changed> {
    let mut notes: Vec<FidoNote> = notes.to_vec();
    notes.sort_by_key(|n| n.when);
    let mut dict = dictionary.to_vec();
    let dialog = Dialog::builder(parent, "Your conversation with Fido").build();
    let form = Form::new(dialog);
    let list = form.labeled_above("&Messages, oldest first:", true, |p| ListBox::builder(p).with_size(Size::new(720, 320)).build());
    let full = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let show_full = crate::dialogs::reading_under(&form, list, full.clone());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    const EDIT: i32 = ID_HIGHEST + 11;
    const DELETE: i32 = ID_HIGHEST + 12;
    let edit = Button::builder(&dialog).with_id(EDIT).with_label("&Edit my reply").build();
    let delete = Button::builder(&dialog).with_id(DELETE).with_label("&Delete message").build();
    let close = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Close").build();
    for b in [&edit, &delete, &close] {
        row.add(b, 0, SizerFlag::All, 4);
    }
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    edit.on_click(move |_| dialog.end_modal(EDIT));
    delete.on_click(move |_| dialog.end_modal(DELETE));
    list.on_item_double_clicked(move |_| dialog.end_modal(EDIT));
    list.on_char_hook(move |event| {
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event
            && !key.control_down()
            && !key.alt_down()
            && !key.shift_down()
        {
            match key.get_key_code() {
                Some(WXK_RETURN | WXK_NUMPAD_ENTER) => {
                    dialog.end_modal(EDIT);
                    return;
                }
                Some(WXK_DELETE | WXK_NUMPAD_DELETE) => {
                    dialog.end_modal(DELETE);
                    return;
                }
                _ => {}
            }
        }
        event.skip(true);
    });

    let mut changed = false;
    let mut answer_again = false;
    let mut select = notes.len().saturating_sub(1);
    speech::say_after(&format!("Your conversation with Fido: {}. Enter changes one of your replies; Delete deletes a message.", datetext::count(notes.len(), "message", "messages")));
    loop {
        list.clear();
        for n in &notes {
            list.append(&format!("{}:", view::heading(n)));
        }
        if notes.is_empty() {
            list.append("Nothing has been said under this entry.");
        }
        list.set_selection(select.min(list.get_count().saturating_sub(1) as usize) as u32, true);
        *full.borrow_mut() = notes.iter().map(|n| format!("{}:\r\n{}", view::heading(n), view::note_text(n))).collect();
        show_full();
        list.set_focus();
        let action = dialog.show_modal();
        if action != EDIT && action != DELETE {
            break;
        }
        let Some(i) = list.get_selection().map(|i| i as usize).filter(|&i| i < notes.len()) else { continue };
        select = i;
        if action == EDIT {
            if !notes[i].from_user {
                speech::say("That's Fido's thought. His stay as he wrote them; only your own replies can be changed. Delete takes his away.");
                continue;
            }
            let Some(text) = reply_dialog(&dialog, "Change your reply to Fido", &notes[i].text, &mut dict) else { continue };
            if text == notes[i].text {
                continue;
            }
            notes[i].text = text;
            changed = true;
            // Fido answered the old wording: offer to take his answer away, so he can answer the new one.
            let last_is_his_answer = i + 2 == notes.len() && !notes[i + 1].from_user;
            if last_is_his_answer
                && yes_no(&dialog, "Reply changed. Fido answered what it said before. Take his answer away, so he can answer what it says now?")
            {
                notes.remove(i + 1);
                answer_again = true;
            } else {
                answer_again = i + 1 == notes.len();
                speech::say("Reply changed.");
            }
        } else {
            let who = if notes[i].from_user { "your reply" } else { "Fido's thought" };
            if !yes_no(&dialog, format!("Delete {who} from {}? A copy stays in your backups.\r\n\r\n{}", datetext::date_and_time(notes[i].when), view::note_text(&notes[i]))) {
                continue;
            }
            notes.remove(i);
            changed = true;
            speech::say("Deleted.");
        }
    }
    dialog.destroy();
    changed.then_some(Changed { notes, dictionary: dict, answer_again })
}

/// Downloads with a progress bar that says how far along it is. True when it finished.
pub fn download(parent: &dyn WxWidget, what: &str, work: impl FnOnce(&dyn Fn(u32), &AtomicBool) -> Result<(), String> + Send + 'static) -> bool {
    download_titled(parent, "Downloading Fido's brain", what, work)
}

pub fn download_titled(
    parent: &dyn WxWidget,
    title: &str,
    what: &str,
    work: impl FnOnce(&dyn Fn(u32), &AtomicBool) -> Result<(), String> + Send + 'static,
) -> bool {
    use std::sync::{Arc, mpsc};
    let dialog = Dialog::builder(parent, title).build();
    let form = Form::new(dialog);
    let label = form.add(|p| StaticText::builder(p).with_label("Starting the download...").build());
    let gauge = form.add(|p| Gauge::builder(p).with_range(100).with_size(Size::new(420, 20)).build());
    let cancel_button = form.add(|p| Button::builder(p).with_id(ID_CANCEL).with_label("Cancel").build());
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Result<u32, String>>();
    {
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let result = work(&move |p| drop(tx2.send(Ok(p))), &cancel);
            let _ = tx.send(match result {
                Ok(()) => Ok(1000),
                Err(e) => Err(e),
            });
        });
    }
    let outcome: Rc<RefCell<Option<Result<(), String>>>> = Rc::new(RefCell::new(None));
    let timer = Rc::new(wxdragon::timer::Timer::new(&dialog));
    {
        let outcome = outcome.clone();
        let mut last_said = 0;
        timer.on_tick(move |_| {
            for m in rx.try_iter() {
                match m {
                    Ok(1000) => {
                        *outcome.borrow_mut() = Some(Ok(()));
                        dialog.end_modal(ID_OK);
                    }
                    Ok(p) => {
                        gauge.set_value(p as i32);
                        label.set_label(&format!("{p} percent downloaded."));
                        if p >= last_said + 25 && p < 100 {
                            last_said = p / 25 * 25;
                            speech::say(&format!("{last_said} percent."));
                        }
                    }
                    Err(e) => {
                        *outcome.borrow_mut() = Some(Err(e));
                        dialog.end_modal(ID_CANCEL);
                    }
                }
            }
        });
    }
    timer.start(200, false);
    cancel_button.set_focus();
    speech::say_after(&format!("Downloading {what}. Fido will say how far along it is."));
    dialog.show_modal();
    timer.stop();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    dialog.destroy();
    match outcome.take() {
        Some(Ok(())) => true,
        Some(Err(e)) if e != "cancelled" => {
            problem(parent, &format!("The download didn't finish: {e}"));
            false
        }
        _ => false,
    }
}

/// Makes sure Fido's brain is here, offering to download it. Returns the model setting to use, or None.
pub fn ensure(parent: &dyn WxWidget, setting: &str) -> Option<String> {
    if brain::ready(setting) {
        return Some(setting.to_owned());
    }
    let mut setting = setting.to_owned();
    let mut wanted = if setting == brain::AUTO { brain::SMARTER.id } else { brain::model(&setting).id };
    if !brain::has_model(&setting) {
        wanted = match wx_utils::ask(
            parent,
            "For Fido to think about your entries, he needs a brain: a small AI that runs right here on your computer, so your journal is never sent anywhere. It's downloaded once: the engine (about 28 MB, from llama.cpp on GitHub) and a model (from Hugging Face). The Smarter one is about 4.7 GB and slower; the Quicker one is about 1.9 GB. You can change it later in Settings.",
            "Fido's brain",
            "&Smarter",
            "&Quicker",
        ) {
            wx_utils::Answer::Yes => brain::SMARTER.id,
            wx_utils::Answer::No => brain::QUICKER.id,
            wx_utils::Answer::Cancel => return None,
        };
        if setting != brain::AUTO {
            setting = wanted.to_owned();
        }
    }
    if !brain::has_engine() && !download(parent, "the brain's engine", brain::download_engine) {
        return None;
    }
    if !brain::has_model(&setting) {
        let id = wanted.to_owned();
        if !download(parent, "the brain's model. It's big, so this can take a while", move |p, c| brain::download_model(&id, p, c)) {
            return None;
        }
    }
    speech::say("Fido's brain is ready.");
    brain::ready(&setting).then_some(setting)
}

/// Offers the Careful brain for summaries, once (or every time when `asked`, from the menu).
/// True if it's here afterwards.
pub fn offer_careful(parent: &dyn WxWidget, settings: &std::cell::RefCell<fido_core::storage::AppSettings>, asked: bool) -> bool {
    if brain::ready(brain::CAREFUL.id) {
        if asked {
            speech::say("The Careful brain is already here. Fido uses it for summaries and for reading your journal.");
        }
        return true;
    }
    if !asked && settings.borrow().careful_brain_declined {
        return false;
    }
    let yes = wx_utils::ask(
        parent,
        "Fido writes much more accurate summaries with his Careful brain: a newer small AI that sticks to what your entries say. Like his other brains, it runs right here on your computer. It's downloaded once from Hugging Face, about 2.5 GB. Get it now?",
        "Fido's Careful brain",
        "&Get it",
        "&Not now",
    ) == wx_utils::Answer::Yes;
    if !yes {
        settings.borrow_mut().careful_brain_declined = true;
        fido_core::storage::save_settings(&settings.borrow());
        return false;
    }
    if !brain::has_engine() && !download(parent, "the brain's engine", brain::download_engine) {
        return false;
    }
    if !download(parent, "the Careful brain. It's big, so this can take a while", |p, c| brain::download_model(brain::CAREFUL.id, p, c)) {
        return false;
    }
    speech::say("Fido's Careful brain is ready. He'll use it for summaries.");
    true
}

/// Makes sure the speech model is here, offering to download it (once, from Hugging Face). Returns
/// the model to use, which may be a different one from Settings if that's the one that's here.
pub fn speech_ensure(parent: &dyn WxWidget, setting: &str) -> Option<String> {
    use crate::audio;
    if !audio::engine_folder().join("whisper-cli.exe").exists() {
        problem(parent, "Fido's speech engine is missing from its program folder. Installing Fido again puts it back.");
        return None;
    }
    if audio::has_model(setting) {
        return Some(setting.to_owned());
    }
    if let Some(other) = ["base.en", "small.en"].into_iter().find(|m| audio::has_model(m)) {
        return Some(other.to_owned());
    }
    let id = match wx_utils::ask(
        parent,
        "To turn speech into words, Fido needs a speech model. It's downloaded once, from Hugging Face, the site that shares these models. After that, your recordings are turned into words right here on your computer and never sent anywhere. Which would you like? You can change it later in Settings.",
        "Speech model",
        "&Faster (about 142 MB)",
        "&More accurate (about 466 MB)",
    ) {
        wx_utils::Answer::Yes => "base.en",
        wx_utils::Answer::No => "small.en",
        wx_utils::Answer::Cancel => return None,
    };
    let size = if id == "base.en" { 147_964_211 } else { 487_601_967 };
    let path = audio::model_path(id);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{id}.bin");
    let target = path.clone();
    let ok = download_titled(parent, "Downloading the speech model", "the speech model", move |p, c| brain::download(&url, &target, size, p, c));
    if ok && audio::has_model(id) {
        speech::say("The speech model is ready.");
        Some(id.to_owned())
    } else {
        if ok {
            let _ = std::fs::remove_file(&path);
            problem(parent, "The downloaded speech model wasn't right. Try again later.");
        }
        None
    }
}
