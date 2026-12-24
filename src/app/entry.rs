//! The entry window: date, time, what you're doing, how you're feeling, music, tags, weather and
//! the entry itself, with Fido's thoughts and your replies under it.

use std::{cell::RefCell, rc::Rc};

use chrono::Local;
use fido_core::{
    datetext, fingerprint,
    model::{BUILT_IN_DOINGS, BUILT_IN_FEELINGS, Entry, Journal, OTHER},
    serde_util::{never, now},
    view,
};
use wx_utils::{Answer, ask, dialog_padding, form::Form};
use wxdragon::prelude::*;

use crate::{
    audio,
    dialogs::problem,
    sounds::{self, Sound},
    speech,
};

const NOTHING: &str = "(Nothing chosen)";

/// The question for the field after "What are you doing?", or None when that choice needs none.
pub fn detail_question(doing: &str) -> Option<&'static str> {
    match doing {
        "Playing a game" => Some("Which &game?"),
        "Listening to music" => Some("W&hat are you listening to?"),
        "Reading a book" => Some("&Book title and author:"),
        "Watching TV" => Some("What are &you watching?"),
        OTHER => Some("Your &activity:"),
        "" | NOTHING => None,
        _ => Some("&Notes about it (optional):"),
    }
}

/// What the edit came to.
pub struct Edited {
    /// The entry as saved, or None when it was cancelled.
    pub entry: Option<Entry>,
    /// Something was added to the doing or feeling lists, which are kept in the journal.
    pub lists_changed: bool,
    pub extra_doings: Vec<String>,
    pub extra_feelings: Vec<String>,
    /// The journal's spelling dictionary, with any words added while writing.
    pub dictionary: Vec<String>,
    /// A speech model chosen while recording, for Settings.
    pub speech_model: Option<String>,
}

impl Edited {
    /// Puts the lists the entry window changed into the journal.
    pub fn keep_lists(&self, journal: &mut Journal) {
        if self.lists_changed {
            journal.extra_doings.clone_from(&self.extra_doings);
            journal.extra_feelings.clone_from(&self.extra_feelings);
            journal.dictionary.clone_from(&self.dictionary);
        }
    }
}

struct Fields {
    date: TextCtrl,
    time: TextCtrl,
    doing: Choice,
    detail_label: StaticText,
    detail: TextCtrl,
    add_doing: Button,
    feeling: Choice,
    other_label: StaticText,
    other_feeling: TextCtrl,
    add_feeling: Button,
    music: TextCtrl,
    tags: TextCtrl,
    weather: TextCtrl,
    text: TextCtrl,
    thread: Option<TextCtrl>,
}

impl Fields {
    fn snapshot(&self) -> String {
        [
            self.date.get_value(),
            self.time.get_value(),
            self.doing.get_selection().unwrap_or(0).to_string(),
            self.detail.get_value(),
            self.feeling.get_selection().unwrap_or(0).to_string(),
            self.other_feeling.get_value(),
            self.music.get_value(),
            self.tags.get_value(),
            self.weather.get_value(),
            self.text.get_value(),
        ]
        .join("\u{1}")
    }

    fn choice_text(c: Choice) -> String {
        match c.get_selection() {
            Some(0) | None => String::new(),
            Some(_) => c.get_string_selection().unwrap_or_default(),
        }
    }
}

fn fill(choice: Choice, items: &[String], current: &str) -> bool {
    choice.clear();
    choice.append(NOTHING);
    for item in items {
        choice.append(item);
    }
    if current.is_empty() {
        choice.set_selection(0);
        return true;
    }
    match items.iter().position(|x| x.to_lowercase() == current.to_lowercase() && x != OTHER) {
        Some(i) => {
            choice.set_selection(i as u32 + 1);
            true
        }
        None => {
            choice.set_selection(items.len() as u32); // Other, last
            false
        }
    }
}

fn choices(built_in: &[&str], extra: &[String]) -> Vec<String> {
    let mut j = Journal::default();
    if built_in.len() == BUILT_IN_FEELINGS.len() {
        j.extra_feelings = extra.to_vec();
        j.feeling_choices()
    } else {
        j.extra_doings = extra.to_vec();
        j.doing_choices()
    }
}

/// Shows the entry window. `journal` gives the lists and the quotes; the entry itself is
/// returned, changed, when the user saves.
/// What the entry window needs to know beyond the entry: where the journal is, its password, and the settings.
pub struct Ctx<'a> {
    pub journal_file: &'a std::path::Path,
    pub password: &'a str,
    pub settings: &'a fido_core::storage::AppSettings,
    /// A voice message from the inbox, turned into words once the window shows.
    pub transcribe_first: Option<std::path::PathBuf>,
}


/// With `start_recording`, recording starts as soon as the window opens (Control R from the main window).
pub fn edit(parent: &dyn WxWidget, ctx: &Ctx, journal: &Journal, entry: &Entry, is_new: bool, start_recording: bool) -> Edited {
    let dialog = Dialog::builder(parent, if is_new { "New entry" } else { "Entry" }).build();
    let form = Form::new(dialog);
    let extra_doings = Rc::new(RefCell::new(journal.extra_doings.clone()));
    let extra_feelings = Rc::new(RefCell::new(journal.extra_feelings.clone()));
    let lists_changed = Rc::new(RefCell::new(false));
    let dictionary = Rc::new(RefCell::new(journal.dictionary.clone()));
    // A speech model downloaded here, to keep in Settings.
    let speech_model: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let when = if entry.when == never() { datetext::to_minute(now()) } else { entry.when };
    let text_box = |label: &str, value: &str| form.labeled(label, |p| TextCtrl::builder(p).with_value(value).build());
    let date = text_box("&Date:", &datetext::date(when));
    let time = text_box("T&ime:", &datetext::time(when));
    let doing = form.labeled("&What are you doing?", |p| Choice::builder(p).build());
    // The label changes with the choice; a screen reader names the field from the label before it.
    let detail_label;
    let detail;
    {
        let row = BoxSizer::builder(Orientation::Horizontal).build();
        detail_label = StaticText::builder(&dialog).with_label("Which &game?").build();
        detail = TextCtrl::builder(&dialog).with_value(&entry.doing_detail).with_size(Size::new(300, -1)).build();
        row.add(&detail_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, 8);
        row.add(&detail, 1, SizerFlag::Expand, 0);
        form.sizer().add_sizer(&row, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, dialog_padding(&dialog));
    }
    let add_doing = form.add(|p| Button::builder(p).with_label("Add to the list").build());
    let feeling = form.labeled("How are you &feeling?", |p| Choice::builder(p).build());
    let other_label;
    let other_feeling;
    {
        let row = BoxSizer::builder(Orientation::Horizontal).build();
        other_label = StaticText::builder(&dialog).with_label("&Other feeling:").build();
        other_feeling = TextCtrl::builder(&dialog).with_size(Size::new(300, -1)).build();
        row.add(&other_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, 8);
        row.add(&other_feeling, 1, SizerFlag::Expand, 0);
        form.sizer().add_sizer(&row, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, dialog_padding(&dialog));
    }
    let add_feeling = form.add(|p| Button::builder(p).with_label("Add this feeling to the list").build());
    let music = text_box("Listening to (m&usic):", &entry.music);
    let tags = text_box("&Tags, separated by commas:", &entry.tags.join(", "));
    let weather = text_box("Weathe&r:", &entry.weather);
    let extras_row = BoxSizer::builder(Orientation::Horizontal).build();
    let find_music = Button::builder(&dialog).with_label("Find music &playing").build();
    let get_weather = Button::builder(&dialog).with_label("Get the weather &now").build();
    let emoji_button = Button::builder(&dialog).with_label("Insert an emo&ji (Ctrl+J)").build();
    let attach_button = Button::builder(&dialog)
        .with_label(&if entry.attachments.is_empty() { "Attachments (F&8)".to_owned() } else { format!("Attachments (F&8): {}", entry.attachments.len()) })
        .build();
    for b in [&find_music, &get_weather, &emoji_button, &attach_button] {
        extras_row.add(b, 0, SizerFlag::Right, 8);
    }
    form.sizer().add_sizer(&extras_row, 0, SizerFlag::Left | SizerFlag::Top, dialog_padding(&dialog));
    let text = form.labeled_above("&Entry:", true, |p| {
        TextCtrl::builder(p)
            .with_value(&entry.text.replace("\r\n", "\n").replace('\n', "\r\n"))
            .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ProcessEnter)
            .with_size(Size::new(640, 220))
            .build()
    });
    let thread_text = view::thread_text(entry);
    let thread = (!thread_text.is_empty()).then(|| {
        form.labeled_above("Fido's thoughts and your replies:", false, |p| {
            TextCtrl::builder(p)
                .with_value(&thread_text)
                .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly)
                .with_size(Size::new(640, 130))
                .build()
        })
    });
    let record = Button::builder(&dialog).with_label("Re&cord (Ctrl+R)").build();
    // Enter makes a new line in the entry; Control S or Save saves.
    let save = Button::builder(&dialog).with_id(ID_OK).with_label("Sa&ve").build();
    let cancel = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Cancel").build();
    dialog.set_escape_id(ID_CANCEL);
    let buttons = StdDialogButtonSizerBuilder::new().build();
    let record_row = BoxSizer::builder(Orientation::Horizontal).build();
    record_row.add(&record, 0, SizerFlag::All, 0);
    form.sizer().add_sizer(&record_row, 0, SizerFlag::Left | SizerFlag::Top, dialog_padding(&dialog));
    buttons.add_button(&save);
    buttons.add_button(&cancel);
    buttons.realize();
    form.sizer().add_sizer(&buttons, 0, SizerFlag::Expand | SizerFlag::All, dialog_padding(&dialog));

    let f = Rc::new(Fields {
        date, time, doing, detail_label, detail, add_doing, feeling, other_label, other_feeling, add_feeling, music, tags, weather, text, thread,
    });
    if !fill(f.doing, &choices(&BUILT_IN_DOINGS, &extra_doings.borrow()), &entry.doing) {
        f.detail.set_value(&entry.doing);
    }
    if !fill(f.feeling, &choices(&BUILT_IN_FEELINGS, &extra_feelings.borrow()), &entry.feeling) {
        f.other_feeling.set_value(&entry.feeling);
    }

    // Music and weather: looked for quietly when a new entry opens (if they're turned on), or
    // right away with the buttons. Both take a few seconds, so they happen off the window's thread.
    enum Found {
        Music(Option<String>, bool),
        Weather(Result<String, String>, bool),
    }
    let (found_tx, found_rx) = std::sync::mpsc::channel::<Found>();
    let place = ctx.settings.weather_place.clone().filter(|p| !p.is_empty()).map(|_| (ctx.settings.weather_latitude, ctx.settings.weather_longitude, ctx.settings.celsius));
    let look_for_music = {
        let tx = found_tx.clone();
        move |asked: bool| {
            let tx = tx.clone();
            if asked {
                speech::say("Looking for music.");
            }
            std::thread::spawn(move || drop(tx.send(Found::Music(crate::music::find(), asked))));
        }
    };
    let look_for_weather = {
        let tx = found_tx.clone();
        move |asked: bool| {
            let Some((lat, lon, celsius)) = place else {
                if asked {
                    problem(&dialog, "Choose your town first, in Settings, on the Weather tab.");
                }
                return;
            };
            if asked {
                speech::say("Getting the weather.");
            }
            let tx = tx.clone();
            std::thread::spawn(move || drop(tx.send(Found::Weather(crate::music::weather(lat, lon, celsius), asked))));
        }
    };
    let found_timer = Rc::new(wxdragon::timer::Timer::new(&dialog));
    {
        let f2 = f.clone();
        found_timer.on_tick(move |_| {
            for found in found_rx.try_iter() {
                match found {
                    Found::Music(Some(m), asked) => {
                        if asked || f2.music.get_value().trim().is_empty() {
                            f2.music.set_value(&m);
                            if asked {
                                f2.music.set_focus();
                            }
                            speech::say_after(&format!("Listening to {m}"));
                        }
                    }
                    Found::Music(None, true) => {
                        speech::say("Fido didn't find any music playing. You can type it in the Listening to field.");
                        f2.music.set_focus();
                    }
                    Found::Weather(Ok(w), asked) => {
                        if asked || f2.weather.get_value().trim().is_empty() {
                            f2.weather.set_value(&w);
                            if asked {
                                f2.weather.set_focus();
                                speech::say(&w);
                            }
                        }
                    }
                    Found::Weather(Err(e), true) => problem(&dialog, &format!("Fido couldn't get the weather: {e}.")),
                    _ => {}
                }
            }
        });
        found_timer.start(250, false);
    }
    {
        let m = look_for_music.clone();
        find_music.on_click(move |_| m(true));
        let w = look_for_weather.clone();
        get_weather.on_click(move |_| w(true));
        let f2 = f.clone();
        emoji_button.on_click(move |_| crate::emoji::insert_into(&dialog, &f2.text));
    }
    if is_new {
        if !ctx.settings.music_auto_off && entry.music.is_empty() {
            look_for_music(false);
        }
        if ctx.settings.weather_auto && entry.weather.is_empty() {
            look_for_weather(false);
        }
    }

    let doing_changed = {
        let f = f.clone();
        move || {
            let choice = Fields::choice_text(f.doing);
            let q = detail_question(&choice);
            if let Some(q) = q {
                f.detail_label.set_label(q);
            }
            f.detail_label.show(q.is_some());
            f.detail.show(q.is_some());
            f.add_doing.show(choice == OTHER);
            dialog.layout();
            dialog.fit();
        }
    };
    let feeling_changed = {
        let f = f.clone();
        move || {
            let other = Fields::choice_text(f.feeling) == OTHER;
            f.other_label.show(other);
            f.other_feeling.show(other);
            f.add_feeling.show(other);
            dialog.layout();
            dialog.fit();
        }
    };
    doing_changed();
    feeling_changed();
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();

    {
        let dc = doing_changed.clone();
        f.doing.on_selection_changed(move |_| dc());
        let fc = feeling_changed.clone();
        f.feeling.on_selection_changed(move |_| fc());
    }
    // "Add to the list": keeps a typed activity or feeling as a choice for next time.
    let add_to_list = {
        let f = f.clone();
        let lists_changed = lists_changed.clone();
        let (extra_doings, extra_feelings) = (extra_doings.clone(), extra_feelings.clone());
        move |feelings: bool| {
            let (field, extras, built_in, list_name): (TextCtrl, &Rc<RefCell<Vec<String>>>, &[&str], &str) = if feelings {
                (f.other_feeling, &extra_feelings, &BUILT_IN_FEELINGS, "How are you feeling")
            } else {
                (f.detail, &extra_doings, &BUILT_IN_DOINGS, "What are you doing")
            };
            let typed = field.get_value().trim().to_owned();
            if typed.is_empty() {
                speech::say("Type it first, then choose Add to the list.");
                return;
            }
            let mut chars = typed.chars();
            let t: String = chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
            let exists = built_in.iter().map(|s| (*s).to_owned()).chain(extras.borrow().iter().cloned()).any(|x| x.to_lowercase() == t.to_lowercase());
            if exists {
                speech::say(&format!("{t} is already in the list."));
            } else {
                extras.borrow_mut().push(t.clone());
                *lists_changed.borrow_mut() = true;
                speech::say(&format!("{t} added to the {list_name} list."));
            }
            let choice = if feelings { f.feeling } else { f.doing };
            fill(choice, &choices(built_in, &extras.borrow()), &t);
            field.set_value("");
            choice.set_focus();
        }
    };
    {
        let (a, b) = (add_to_list.clone(), add_to_list.clone());
        let (dc, fc) = (doing_changed.clone(), feeling_changed.clone());
        f.add_doing.on_click(move |_| {
            a(false);
            dc();
        });
        f.add_feeling.on_click(move |_| {
            b(true);
            fc();
        });
    }
    // ---- recording and turning it into words ----
    // The entry's attachments as they'll be when it's saved: kept ones, and files (and recordings) added now.
    let pending: Rc<RefCell<Vec<crate::attachments::Item>>> =
        Rc::new(RefCell::new(entry.attachments.iter().map(crate::attachments::Item::from_saved).collect()));
    let removed: Rc<RefCell<Vec<fido_core::model::Attachment>>> = Rc::new(RefCell::new(Vec::new()));
    let attachments_changed = Rc::new(std::cell::Cell::new(false));
    let temporary: Rc<RefCell<Vec<std::path::PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    type Listening = (std::sync::mpsc::Receiver<audio::Heard>, std::sync::Arc<std::sync::atomic::AtomicBool>, bool, u32);
    let transcribing: Rc<RefCell<Option<Listening>>> = Rc::new(RefCell::new(None));
    let poll = wxdragon::timer::Timer::new(&dialog);
    {
        let (transcribing, f) = (transcribing.clone(), f.clone());
        poll.on_tick(move |_| {
            let mut done = None;
            if let Some((rx, _, say_progress, last)) = transcribing.borrow_mut().as_mut() {
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        audio::Heard::Progress(p) if *say_progress && p >= *last + 25 && p < 100 => {
                            *last = p / 25 * 25;
                            speech::say_after(&format!("{} percent.", *last));
                        }
                        audio::Heard::Progress(_) => {}
                        audio::Heard::Done(r) => done = Some(r),
                    }
                }
            }
            let Some(result) = done else { return };
            *transcribing.borrow_mut() = None;
            match result {
                Err(e) if e.is_empty() => {}
                Err(e) => problem(&dialog, &e),
                Ok(words) if words.trim().is_empty() => {
                    speech::say("Fido didn't hear any words in that recording. It's still kept with the entry.");
                    f.text.set_focus();
                }
                Ok(mut words) => {
                    let at = f.text.get_insertion_point();
                    let before: String = f.text.get_value().chars().take(at.max(0) as usize).collect();
                    if before.chars().last().is_some_and(|c| !c.is_whitespace()) {
                        words.insert(0, ' ');
                    }
                    f.text.set_insertion_point(at);
                    f.text.write_text(&words);
                    f.text.set_focus();
                    sounds::play(Sound::Words);
                    speech::say("The words are in your entry at the cursor. Check them, then save.");
                }
            }
        });
    }
    poll.start(200, false);
    let toggle_recording = {
        let (pending, temporary, transcribing) = (pending.clone(), temporary.clone(), transcribing.clone());
        let settings = RefCell::new(ctx.settings.clone());
        let speech_model = speech_model.clone();
        move || {
            if transcribing.borrow().is_some() {
                speech::say("Fido is still turning the last recording into words.");
                return;
            }
            if audio::recording() {
                let stopped = audio::stop_recording();
                sounds::play(Sound::RecordStop);
                record.set_label("Re&cord (Ctrl+R)");
                let (file, seconds) = match stopped {
                    Ok(Some(x)) => x,
                    Ok(None) => return,
                    Err(e) => {
                        problem(&dialog, &format!("The recording couldn't be saved: {e}"));
                        return;
                    }
                };
                if seconds < 0.7 {
                    let _ = std::fs::remove_file(&file);
                    speech::say("That recording was too short.");
                    return;
                }
                temporary.borrow_mut().push(file.clone());
                let name = format!("Recording, {}", datetext::date_and_time(now()));
                pending.borrow_mut().push(crate::attachments::Item { saved: None, pending: Some(file.clone()), name });
                let say_progress = seconds > 45.0;
                speech::say_after(if say_progress {
                    "Turning it into words. This may take a few minutes; Fido will say how far along it is."
                } else {
                    "Turning it into words."
                });
                let (tx, rx) = std::sync::mpsc::channel();
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                audio::transcribe(file, &settings.borrow(), tx, cancel.clone());
                *transcribing.borrow_mut() = Some((rx, cancel, say_progress, 0));
                return;
            }
            let model = settings.borrow().speech_model.clone().unwrap_or_else(|| "base.en".into());
            let Some(model) = crate::fido::speech_ensure(&dialog, &model) else { return };
            if Some(&model) != settings.borrow().speech_model.as_ref() {
                settings.borrow_mut().speech_model = Some(model.clone());
                *speech_model.borrow_mut() = Some(model);
            }
            sounds::play(Sound::RecordStart);
            // Starts after the beep, so the beep isn't in the recording.
            std::thread::sleep(std::time::Duration::from_millis(350));
            match audio::start_recording() {
                Ok(()) => record.set_label("Stop re&cording (Ctrl+R)"),
                Err(e) => problem(
                    &dialog,
                    &format!("Fido couldn't start recording. Is a microphone connected and allowed in Windows' privacy settings? ({e})"),
                ),
            }
        }
    };
    {
        let t = toggle_recording.clone();
        record.on_click(move |_| t());
    }
    // Control P plays the newest recording: one just made, or the entry's own.
    let play_recording = {
        let pending = pending.clone();
        let (journal_file, password) = (ctx.journal_file.to_path_buf(), ctx.password.to_owned());
        move || {
            if audio::playing() {
                audio::stop_playing();
                return;
            }
            let items = pending.borrow();
            let newest = items.iter().rev().find(|i| crate::attachments::is_audio(&i.extension()));
            match newest {
                None => speech::say("This entry has no recording."),
                Some(item) => crate::attachments::open(&dialog, item, &journal_file, &password),
            }
        }
    };
    // F8 (or Control Shift D, which adds files straight away): the entry's attachments.
    let edit_attachments = {
        let (pending, removed, changed) = (pending.clone(), removed.clone(), attachments_changed.clone());
        let (journal_file, password) = (ctx.journal_file.to_path_buf(), ctx.password.to_owned());
        move |add_now: bool| {
            let mut items = pending.borrow().clone();
            let mut gone = Vec::new();
            if crate::attachments::window(&dialog, "Attachments for this entry", &mut items, &mut gone, &journal_file, &password, add_now) {
                *pending.borrow_mut() = items;
                removed.borrow_mut().extend(gone);
                changed.set(true);
            }
            let n = pending.borrow().len();
            attach_button.set_label(&if n == 0 { "Attachments (F&8)".to_owned() } else { format!("Attachments (F&8): {n}") });
        }
    };
    {
        let e = edit_attachments.clone();
        attach_button.on_click(move |_| e(false));
    }

    // Control S or Control Enter saves, a moment after the key.
    let save_soon = Rc::new(wxdragon::timer::Timer::new(&dialog));
    save_soon.on_tick(move |_| dialog.end_modal(ID_OK));

    // Control S or Control Enter saves; Control 1 to 9 go to the fields.
    {
        let save_soon = save_soon.clone();
        let toggle = toggle_recording.clone();
        let play = play_recording.clone();
        let attachments = edit_attachments.clone();
        let f = f.clone();
        let (dictionary, lists_changed) = (dictionary.clone(), lists_changed.clone());
        dialog.on_char_hook(move |event| {
            // wxDragon passes a key on unless told not to; the paths that don't use it say so below.
            event.skip(false);
            if let WindowEventData::Keyboard(key) = &event {
                let code = key.get_key_code();
                if code == Some(WXK_F8) && !key.control_down() && !key.alt_down() {
                    attachments(false);
                    return;
                }
                if code == Some('D' as i32) && key.control_down() && key.shift_down() && !key.alt_down() {
                    attachments(true);
                    return;
                }
            }
            // F7 checks the spelling of the entry.
            if let WindowEventData::Keyboard(key) = &event
                && key.get_key_code() == Some(WXK_F7)
                && !key.control_down()
                && !key.alt_down()
            {
                if crate::spell::check_box(&dialog, &f.text, &mut dictionary.borrow_mut()) {
                    *lists_changed.borrow_mut() = true;
                }
                return;
            }
            if let WindowEventData::Keyboard(key) = &event
                && key.control_down()
                && !key.alt_down()
                && let Some(code) = key.get_key_code()
            {
                if code == 'S' as i32 || code == WXK_RETURN || code == WXK_NUMPAD_ENTER {
                    // As the C# Fido did: only ask for the save here, and close the window once
                    // Windows has finished with the key. Closing it in the middle of the key
                    // made Windows play its Default Beep.
                    if !save_soon.is_running() {
                        save_soon.start(60, true);
                    }
                    return;
                }
                if code == 'R' as i32 {
                    toggle();
                    return;
                }
                if code == 'P' as i32 {
                    play();
                    return;
                }
                if code == 'J' as i32 {
                    // Into whichever box you were typing in.
                    let boxes = [&f.text, &f.detail, &f.other_feeling, &f.music, &f.tags, &f.weather];
                    let target = boxes.iter().find(|b| b.has_focus()).copied().unwrap_or(&f.text);
                    crate::emoji::insert_into(&dialog, target);
                    return;
                }
                let fields: [&dyn WxWidget; 8] = [&f.date, &f.time, &f.doing, &f.feeling, &f.music, &f.tags, &f.weather, &f.text];
                if ('1' as i32..='8' as i32).contains(&code) {
                    fields[(code - '1' as i32) as usize].set_focus();
                    return;
                }
                if code == '9' as i32 {
                    match &f.thread {
                        Some(t) => t.set_focus(),
                        None => speech::say("Nothing has been said under this entry yet."),
                    }
                    return;
                }
            }
            // Escape stops a recording, instead of closing the window.
            if let WindowEventData::Keyboard(key) = &event
                && key.get_key_code() == Some(WXK_ESCAPE)
                && audio::recording()
            {
                toggle();
                return;
            }
            event.skip(true);
        });
    }

    // Windows also sends a typed-character copy of Control S, R, P and Enter to the text box. Text
    // boxes don't use them, so Windows would play its Default Beep; the window has already acted
    // on the key, so the copy is dropped here.
    {
        let mut boxes = vec![f.date, f.time, f.detail, f.other_feeling, f.music, f.tags, f.weather, f.text];
        boxes.extend(f.thread);
        for b in boxes {
            b.on_char(move |event| {
                // wxDragon passes a key on unless told not to; the paths that don't use it say so below.
                event.skip(false);
                if let WindowEventData::Keyboard(key) = &event
                    && let Some(code) = key.get_key_code()
                {
                    let used = matches!(code, 10 | 16 | 18 | 19)
                        || (key.control_down()
                            && !key.alt_down()
                            && [b'S', b'R', b'P', b's', b'r', b'p', b'\r', b'\n'].iter().any(|&c| code == i32::from(c)));
                    if used {
                        return;
                    }
                }
                event.skip(true);
            });
        }
    }

    // Starts recording once the window is showing, so the start sound and the window come first.
    let start_soon = wxdragon::timer::Timer::new(&dialog);
    if start_recording {
        let t = toggle_recording.clone();
        start_soon.on_tick(move |_| t());
        start_soon.start(300, true);
    }

    // A voice message from the inbox: its words go in the entry, to be checked before saving.
    let transcribe_soon = wxdragon::timer::Timer::new(&dialog);
    if let Some(file) = ctx.transcribe_first.clone() {
        let transcribing = transcribing.clone();
        let settings = RefCell::new(ctx.settings.clone());
        let speech_model = speech_model.clone();
        transcribe_soon.on_tick(move |_| {
            let model = settings.borrow().speech_model.clone().unwrap_or_else(|| "base.en".into());
            let Some(model) = crate::fido::speech_ensure(&dialog, &model) else { return };
            if Some(&model) != settings.borrow().speech_model.as_ref() {
                settings.borrow_mut().speech_model = Some(model.clone());
                *speech_model.borrow_mut() = Some(model);
            }
            speech::say_after("Turning the voice message into words. Fido will say how far along it is.");
            let (tx, rx) = std::sync::mpsc::channel();
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            audio::transcribe(file.clone(), &settings.borrow(), tx, cancel.clone());
            *transcribing.borrow_mut() = Some((rx, cancel, true, 0));
        });
        transcribe_soon.start(400, true);
    }

    let original = f.snapshot();
    if is_new {
        f.text.set_focus();
        f.text.set_insertion_point_end();
    } else {
        f.date.set_focus();
    }

    let mut result = entry.clone();
    let saved = loop {
        let wants_save = if dialog.show_modal() == ID_OK {
            true
        } else if f.snapshot() == original && !attachments_changed.get() {
            false
        } else {
            match ask(&dialog, "This entry has changes that aren't saved.", "Unsaved changes", "&Save", "&Don't save") {
                Answer::Yes => true,
                Answer::No => false,
                Answer::Cancel => continue,
            }
        };
        if !wants_save {
            break false;
        }
        if audio::recording() {
            problem(&dialog, "Fido is still recording. Press Control R to stop first.");
            continue;
        }
        if transcribing.borrow().is_some()
            && !crate::dialogs::yes_no(&dialog, "Fido is still turning the recording into words. Save without the words?")
        {
            continue;
        }
        if apply(&dialog, &f, &mut result, &original) {
            result.attachments = crate::attachments::keep(
                &dialog,
                &pending.borrow(),
                &removed.borrow(),
                ctx.journal_file,
                ctx.password,
                ctx.settings.discard_recordings,
            );
            break true;
        }
    };
    poll.stop();
    start_soon.stop();
    transcribe_soon.stop();
    save_soon.stop();
    found_timer.stop();
    audio::cancel_recording();
    audio::stop_playing();
    if let Some((_, cancel, _, _)) = transcribing.borrow_mut().take() {
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    for t in temporary.borrow().iter() {
        let _ = std::fs::remove_file(t);
    }
    dialog.destroy();
    let lists = *lists_changed.borrow();
    let (extra_doings, extra_feelings) = (extra_doings.borrow().clone(), extra_feelings.borrow().clone());
    Edited {
        entry: saved.then(|| {
            result.extra = entry.extra.clone();
            result
        }),
        lists_changed: lists,
        dictionary: dictionary.borrow().clone(),
        speech_model: speech_model.borrow().clone(),
        extra_doings,
        extra_feelings,
    }
}

/// Checks the fields and copies them into the entry. False, with the problem said, when something can't be read.
fn apply(dialog: &Dialog, f: &Fields, e: &mut Entry, original: &str) -> bool {
    let today = Local::now().date_naive();
    let Some(day) = datetext::try_date(&f.date.get_value(), today) else {
        problem(dialog, &format!("Fido couldn't read the date. Try something like {}, or 12/19/2026.", datetext::date_only(today)));
        f.date.set_focus();
        return false;
    };
    let Some(time) = datetext::try_time(&f.time.get_value()) else {
        problem(dialog, "Fido couldn't read the time. Try something like 9:30 AM.");
        f.time.set_focus();
        return false;
    };
    let doing = Fields::choice_text(f.doing);
    let mut feeling = Fields::choice_text(f.feeling);
    if feeling == OTHER {
        feeling = f.other_feeling.get_value().trim().to_owned();
    }
    if f.text.get_value().trim().is_empty() && doing.is_empty() && feeling.is_empty() && e.quote_ids.is_empty() {
        problem(dialog, "This entry is empty. Write something, or choose Cancel.");
        f.text.set_focus();
        return false;
    }
    e.when = datetext::to_minute(day.and_time(time));
    let original_time = original.split('\u{1}').nth(1).unwrap_or_default();
    if e.time_guessed && f.time.get_value() != original_time {
        e.time_guessed = false;
    }
    e.doing_detail = if detail_question(&doing).is_some() { f.detail.get_value().trim().to_owned() } else { String::new() };
    e.doing = doing;
    e.feeling = feeling;
    e.music = f.music.get_value().trim().to_owned();
    e.weather = f.weather.get_value().trim().to_owned();
    if e.music.is_empty() && e.doing == "Listening to music" {
        e.music = e.doing_detail.clone();
    }
    let mut tags: Vec<String> = Vec::new();
    for t in f.tags.get_value().split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
            tags.push(t.to_owned());
        }
    }
    e.tags = tags;
    e.text = f.text.get_value().replace("\r\n", "\n").trim_end().to_owned();
    e.changed = now();
    e.fingerprint = fingerprint::of(e.when, &e.text);
    true
}
