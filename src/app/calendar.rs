//! The calendar window, the event window, reminders on their own, and reminders that keep asking
//! until they're answered. The calendar is kept in calendar.dat in Fido's folder, locked with
//! Windows' protection for this Windows account (the same file the C# Fido uses), so reminders
//! work while the journal is still locked.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use chrono::{Duration, Local, NaiveDate, NaiveDateTime, Timelike};
use fido_core::{
    calendar::{self, CalendarData, CalendarEvent, DueReminder, remind_when, repeats},
    datetext,
    storage::{self, AppSettings},
};
use wx_utils::{add_ok_cancel_footer, build_ok_cancel_buttons, form::Form};
use wxdragon::prelude::*;

use crate::{
    dialogs::{self, problem, yes_no},
    sounds::{self, Sound},
    speech,
};

const ENTROPY: &[u8] = b"Fido calendar";

pub fn file() -> PathBuf {
    storage::app_folder().join("calendar.dat")
}

use crate::winsys as protect;

pub fn load() -> Result<CalendarData, String> {
    let f = file();
    if !f.exists() {
        return Ok(CalendarData::default());
    }
    let locked = std::fs::read(&f).map_err(|e| e.to_string())?;
    let plain = protect::unlock(&locked, ENTROPY).ok_or("The calendar file can only be opened by the Windows account that made it.")?;
    let text = String::from_utf8_lossy(&plain);
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "The calendar file couldn't be read.".to_owned())
}

pub fn save(d: &mut CalendarData) -> Result<(), String> {
    d.tidy(Local::now().naive_local());
    let json = serde_json::to_string_pretty(d).map_err(|e| e.to_string())?;
    let locked = protect::lock(json.as_bytes(), ENTROPY).ok_or("Windows couldn't lock the calendar.")?;
    let f = file();
    let temp = f.with_extension("dat.saving");
    std::fs::write(&temp, &locked).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &f).map_err(|e| e.to_string())
}

fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

fn morning_text(minutes: i32) -> String {
    let m = minutes.clamp(0, 1439) as u32;
    datetext::time(now().date().and_hms_opt(m / 60, m % 60, 0).expect("valid"))
}

/// The calendar, shared by the main window and its windows.
pub struct Calendar {
    pub data: RefCell<CalendarData>,
    /// Morning reminder time and how often a reminder repeats itself, from Settings.
    pub morning: std::cell::Cell<i32>,
    pub nag: std::cell::Cell<i32>,
    pub reminder_sound: RefCell<Option<String>>,
    showing: std::cell::Cell<bool>,
    /// Kept when the calendar couldn't be read, so it isn't saved over.
    broken: std::cell::Cell<bool>,
}

impl Calendar {
    pub fn new(s: &AppSettings) -> (Self, Option<String>) {
        let (data, problem, broken) = match load() {
            Ok(d) => (d, None, false),
            Err(e) => (CalendarData::default(), Some(e), true),
        };
        let c = Self {
            data: RefCell::new(data),
            morning: std::cell::Cell::new(s.morning_minutes),
            nag: std::cell::Cell::new(s.nag_minutes.max(1)),
            reminder_sound: RefCell::new(s.reminder_sound.clone()),
            showing: std::cell::Cell::new(false),
            broken: std::cell::Cell::new(broken),
        };
        (c, problem)
    }

    pub fn settings_changed(&self, s: &AppSettings) {
        self.morning.set(s.morning_minutes);
        self.nag.set(s.nag_minutes.max(1));
        *self.reminder_sound.borrow_mut() = s.reminder_sound.clone();
    }

    pub fn save(&self, parent: &dyn WxWidget) {
        if self.broken.get() {
            problem(parent, "Fido couldn't read your calendar, so he won't save over it.");
            return;
        }
        if let Err(e) = save(&mut self.data.borrow_mut()) {
            problem(parent, &format!("Fido couldn't save the calendar: {e}"));
        }
    }

    /// Adds an event, or a reminder on its own.
    pub fn add(&self, parent: &dyn WxWidget, e: CalendarEvent) {
        self.data.borrow_mut().events.push(e);
        self.save(parent);
        sounds::play(Sound::Event);
    }

    pub fn today_count(&self) -> usize {
        let n = now();
        self.data.borrow().upcoming(n, false).iter().filter(|x| x.1.date() == n.date()).count()
    }

    /// Shows any reminders that are due, one after another. `parent` is Fido's window. Returns whether any showed.
    pub fn check(&self, parent: &Frame, notify: &dyn Fn(&str)) -> bool {
        if self.showing.get() {
            return false;
        }
        let due = self.data.borrow().due(self.morning.get(), now());
        if due.is_empty() {
            return false;
        }
        self.showing.set(true);
        let before = crate::winsys::foreground();
        for r in due {
            let Some(e) = self.data.borrow().event(&r.event_id).cloned() else { continue };
            if !e.just_reminder {
                notify(&format!("Reminder: {}, {}.", e.title, e.when_text(r.occurrence)));
            }
            let answer = reminder_dialog(parent, self, &e, &r);
            let at = now();
            {
                let mut d = self.data.borrow_mut();
                match answer {
                    Answer::Done => {
                        d.mark_done(&r, self.morning.get(), at);
                        speech::say(&format!("{}: done.", e.title));
                    }
                    Answer::Snooze(until) => {
                        d.snooze(&r, until);
                        speech::say(&format!("I'll remind you again at {}.", datetext::time(until)));
                    }
                    Answer::Skip => d.answer(&r, self.morning.get(), at),
                }
            }
            self.save(parent);
        }
        self.showing.set(false);
        // Put the focus back where it was, so the screen reader isn't left nowhere.
        crate::winsys::restore_foreground(before, parent.get_handle() as isize);
        true
    }
}

enum Answer {
    Done,
    Snooze(NaiveDateTime),
    Skip,
}

/// The links in an event's name and notes (a Zoom meeting, say).
fn event_links(e: &CalendarEvent) -> Vec<String> {
    fido_core::connect::links_in(&format!("{}\n{}", e.title, e.notes))
}

/// Opens the event's link: the only one, or the one chosen from a list. False if there was none or none was chosen.
pub fn open_event_link(parent: &dyn WxWidget, e: &CalendarEvent) -> bool {
    let links = event_links(e);
    let chosen = match links.len() {
        0 => {
            speech::say("This event has no links.");
            return false;
        }
        1 => 0,
        _ => match dialogs::choose(parent, "Open a link", "&Links in this event:", &links) {
            Some(i) => i,
            None => return false,
        },
    };
    let address = fido_core::connect::link_address(&links[chosen]);
    match crate::attachments::shell_open(std::path::Path::new(&address)) {
        Ok(()) => {
            speech::say_after(&format!("Opening {}.", links[chosen]));
            true
        }
        Err(err) => {
            problem(parent, &err);
            false
        }
    }
}

/// A reminder: stays until it's answered, and repeats its sound and words every few minutes.
fn reminder_dialog(parent: &Frame, cal: &Calendar, e: &CalendarEvent, r: &DueReminder) -> Answer {
    let words = calendar::reminder_words(e, r.occurrence, now());
    let dialog = Dialog::builder(parent, "Reminder").with_style(DialogStyle::DefaultDialogStyle | DialogStyle::StayOnTop).build();
    let form = Form::new(dialog);
    let text = form.labeled_above("&Reminder:", true, |p| {
        TextCtrl::builder(p).with_value(&words).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).with_size(Size::new(460, 80)).build()
    });
    let _ = text;
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    const DONE: i32 = ID_HIGHEST + 31;
    const SNOOZE: i32 = ID_HIGHEST + 32;
    const LONGER: i32 = ID_HIGHEST + 33;
    const SKIP: i32 = ID_HIGHEST + 34;
    let mk = |id: i32, label: &str| {
        let b = Button::builder(&dialog).with_id(id).with_label(label).build();
        row.add(&b, 0, SizerFlag::All, 4);
        b.on_click(move |_| dialog.end_modal(id));
        b
    };
    // An event with a link (a Zoom meeting, say): Done and open link comes first, so Enter joins.
    const DONE_OPEN: i32 = ID_HIGHEST + 35;
    let has_link = !event_links(e).is_empty();
    let open_b = has_link.then(|| mk(DONE_OPEN, "Done and &open link"));
    let done = mk(DONE, "&Done");
    let done = open_b.unwrap_or(done);
    mk(SNOOZE, "&Snooze 10 minutes");
    mk(LONGER, "Snooze &longer...");
    mk(SKIP, "S&kip this reminder");
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    done.set_default();
    let announce = {
        let words = words.clone();
        move |sound: &dyn Fn()| {
            sound();
            speech::say(&words);
        }
    };
    let nag = Rc::new(wxdragon::timer::Timer::new(&dialog));
    {
        let words = words.clone();
        let sound_path = cal.reminder_sound.borrow().clone();
        nag.on_tick(move |_| {
            play_reminder_sound(sound_path.as_deref());
            speech::say(&words);
            crate::winsys::force_foreground(dialog.get_handle() as isize);
        });
    }
    // Escape doesn't make a reminder go away silently: it has to be answered.
    dialog.on_char_hook(move |event| {
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event
            && key.get_key_code() == Some(WXK_ESCAPE)
        {
            speech::say("Choose Done, Snooze, or Skip.");
            return;
        }
        event.skip(true);
    });
    dialog.on_close(move |event| {
        if let WindowEventData::General(g) = &event
            && g.can_veto()
        {
            g.veto();
            speech::say("Choose Done, Snooze, or Skip.");
            return;
        }
        event.skip(true);
    });
    let start = Rc::new(wxdragon::timer::Timer::new(&dialog));
    {
        let cal_sound = cal.reminder_sound.borrow().clone();
        start.on_tick(move |_| {
            crate::winsys::force_foreground(dialog.get_handle() as isize);
            done.set_focus();
            announce(&|| play_reminder_sound(cal_sound.as_deref()));
        });
    }
    start.start(150, true);
    nag.start(cal.nag.get() * 60_000, false);
    let answer = loop {
        match dialog.show_modal() {
            DONE => break Answer::Done,
            DONE_OPEN => {
                if open_event_link(&dialog, e) {
                    break Answer::Done;
                }
            }
            SNOOZE => break Answer::Snooze(now() + Duration::minutes(10)),
            SKIP => break Answer::Skip,
            LONGER => {
                let choices = ["30 minutes", "1 hour", "3 hours", "Tomorrow morning"].map(String::from);
                let Some(c) = dialogs::choose(&dialog, "Snooze", "Remind me again &in:", &choices) else { continue };
                let n = now();
                let morning = cal.morning.get();
                break Answer::Snooze(match c {
                    0 => n + Duration::minutes(30),
                    1 => n + Duration::hours(1),
                    2 => n + Duration::hours(3),
                    _ => (n.date() + Duration::days(1)).and_hms_opt(0, 0, 0).expect("valid") + Duration::minutes(i64::from(morning)),
                });
            }
            _ => continue,
        }
    };
    nag.stop();
    start.stop();
    dialog.destroy();
    answer
}

fn play_reminder_sound(path: Option<&str>) {
    if let Some(p) = path.filter(|p| std::path::Path::new(p).exists())
        && crate::audio::play(std::path::Path::new(p)).is_ok()
    {
        return;
    }
    if !sounds::is_off() {
        sounds::play(Sound::Reminder);
    } else {
        dialogs::system_sound(dialogs::Kind::Exclamation);
    }
}

/// The event window. Returns None if cancelled, Some(None) if the event should be deleted.
pub fn event_dialog(parent: &dyn WxWidget, e: &CalendarEvent, is_new: bool, morning: i32) -> Option<Option<CalendarEvent>> {
    let dialog = Dialog::builder(parent, if is_new { "New event" } else { "Event" }).build();
    let form = Form::new(dialog);
    let title = form.labeled("&What:", |p| TextCtrl::builder(p).with_value(&e.title).with_size(Size::new(360, -1)).build());
    let start = if e.start.date().year_ce().1 <= 1 { now() } else { e.start };
    let date = form.labeled("&Date:", |p| TextCtrl::builder(p).with_value(&datetext::date(start)).build());
    let time_text = if e.all_day || e.start.date().year_ce().1 <= 1 { String::new() } else { datetext::time(e.start) };
    let time_box = form.labeled("&Time (leave empty for all day):", |p| TextCtrl::builder(p).with_value(&time_text).build());
    let repeat = form.labeled("&Repeats:", |p| Choice::builder(p).build());
    for r in repeats::ALL {
        repeat.append(repeats::name(r));
    }
    repeat.set_selection(repeats::ALL.iter().position(|r| *r == e.repeat).unwrap_or(0) as u32);
    form.add(|p| StaticText::builder(p).with_label("Remind me:").build());
    let keys = "wybmhfa";
    let mut checks: Vec<(&str, CheckBox)> = Vec::new();
    for (i, w) in remind_when::ALL.iter().enumerate() {
        let name = remind_when::name(w, &morning_text(morning));
        let k = keys.chars().nth(i).unwrap_or('x');
        let label = match name.to_lowercase().find(k) {
            Some(at) => format!("{}&{}", &name[..at], &name[at..]),
            None => name.clone(),
        };
        let cb = form.add(|p| CheckBox::builder(p).with_label(&label).build());
        cb.set_value(e.reminders.iter().any(|r| r == w));
        checks.push((w, cb));
    }
    let notes = form.labeled_above("N&otes:", true, |p| {
        TextCtrl::builder(p).with_value(&e.notes.replace('\n', "\r\n")).with_style(TextCtrlStyle::MultiLine).with_size(Size::new(460, 70)).build()
    });
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let save_b = Button::builder(&dialog).with_id(ID_OK).with_label("Sa&ve").build();
    row.add(&save_b, 0, SizerFlag::All, 4);
    const DELETE: i32 = ID_HIGHEST + 41;
    if !is_new {
        let del = Button::builder(&dialog).with_id(DELETE).with_label("De&lete").build();
        del.on_click(move |_| dialog.end_modal(DELETE));
        row.add(&del, 0, SizerFlag::All, 4);
    }
    let cancel = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Cancel").build();
    cancel.on_click(move |_| dialog.end_modal(ID_CANCEL));
    save_b.set_default();
    row.add(&cancel, 0, SizerFlag::All, 4);
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_escape_id(ID_CANCEL);
    // Enter in the calendar opens this window: that same Enter, still down, mustn't press Save here.
    dialogs::ignore_held_enter(&dialog);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    title.set_focus();
    let result = loop {
        match dialog.show_modal() {
            DELETE => {
                if yes_no(&dialog, "Delete this event?") {
                    break Some(None);
                }
            }
            ID_OK => {
                let t = title.get_value().trim().to_owned();
                if t.is_empty() {
                    problem(&dialog, "Say what the event is.");
                    title.set_focus();
                    continue;
                }
                let Some(day) = datetext::try_date(&date.get_value(), now().date()) else {
                    problem(&dialog, "Fido couldn't read the date. Try something like December 30, or 12/30/2026.");
                    date.set_focus();
                    continue;
                };
                let typed = time_box.get_value();
                let all_day = typed.trim().is_empty();
                let tm = if all_day {
                    chrono::NaiveTime::from_hms_opt(0, 0, 0).expect("valid")
                } else {
                    match datetext::try_time(&typed) {
                        Some(t) => t,
                        None => {
                            problem(&dialog, "Fido couldn't read the time. Try something like 10:00 AM, or leave it empty for all day.");
                            time_box.set_focus();
                            continue;
                        }
                    }
                };
                let mut out = e.clone();
                out.title = t;
                out.all_day = all_day;
                out.start = day.and_time(tm.with_second(0).unwrap_or(tm));
                out.repeat = repeats::ALL[repeat.get_selection().unwrap_or(0) as usize].to_owned();
                out.reminders = checks.iter().filter(|(_, c)| c.get_value()).map(|(w, _)| (*w).to_owned()).collect();
                out.notes = notes.get_value().replace("\r\n", "\n").trim().to_owned();
                break Some(Some(out));
            }
            _ => break None,
        }
    };
    dialog.destroy();
    result
}

use chrono::Datelike;

pub fn new_event_template() -> CalendarEvent {
    CalendarEvent {
        start: now().date().and_hms_opt(0, 0, 0).expect("valid"),
        // All day until a time is typed: the window's time box starts empty, as its label says. It
        // used to start at 12:00 AM today, already past, so an event saved without a time vanished.
        all_day: true,
        reminders: vec![remind_when::MORNING_OF.into(), remind_when::HOUR_BEFORE.into()],
        ..CalendarEvent::default()
    }
}

/// The calendar window: what's coming up (or past), to add, change or delete. Returns an entry to go to.
pub fn calendar_window(parent: &dyn WxWidget, cal: &Calendar, entry_exists: &dyn Fn(&str) -> bool) -> Option<String> {
    let dialog = Dialog::builder(parent, "Calendar").build();
    let form = Form::new(dialog);
    let list = form.labeled_above("&Events:", true, |p| ListBox::builder(p).with_size(Size::new(720, 300)).build());
    let full = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let show_full = crate::dialogs::reading_under(&form, list, full.clone());
    let past = form.add(|p| CheckBox::builder(p).with_label("Show &past events").build());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    const NEW: i32 = ID_HIGHEST + 51;
    const EDIT: i32 = ID_HIGHEST + 52;
    const DEL: i32 = ID_HIGHEST + 53;
    const ENTRY: i32 = ID_HIGHEST + 54;
    const REFILL: i32 = ID_HIGHEST + 55;
    const LINK: i32 = ID_HIGHEST + 56;
    for (id, label) in [(NEW, "&New event"), (EDIT, "&Edit"), (DEL, "&Delete"), (ENTRY, "&Go to its entry"), (LINK, "Open its &link (Ctrl+L)")] {
        let b = Button::builder(&dialog).with_id(id).with_label(label).build();
        b.on_click(move |_| dialog.end_modal(id));
        row.add(&b, 0, SizerFlag::All, 4);
    }
    let close = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Close").build();
    row.add(&close, 0, SizerFlag::All, 4);
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    past.on_toggled(move |_| dialog.end_modal(REFILL));
    // When the event window closes with Enter (on Save or Cancel), Windows can hand the same Enter
    // to this list, which opened the event again: a loop. Keys in the first moment back are ignored.
    let back_at = Rc::new(std::cell::Cell::new(std::time::Instant::now()));
    let back = back_at.clone();
    list.on_char_hook(move |event| {
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event {
            // Only a new press counts: not a repeat of a key held down, nor one in the first moment back.
            let fresh = back.get().elapsed() > std::time::Duration::from_millis(500) && !crate::dialogs::is_repeat(key);
            match (key.control_down(), key.get_key_code()) {
                (false, Some(WXK_RETURN | WXK_NUMPAD_ENTER | WXK_DELETE | WXK_NUMPAD_DELETE)) if !fresh => return,
                (false, Some(WXK_RETURN | WXK_NUMPAD_ENTER)) => return dialog.end_modal(EDIT),
                (false, Some(WXK_DELETE | WXK_NUMPAD_DELETE)) => return dialog.end_modal(DEL),
                (true, Some(c)) if c == 'N' as i32 => return dialog.end_modal(NEW),
                (true, Some(c)) if c == 'L' as i32 => return dialog.end_modal(LINK),
                _ => {}
            }
        }
        event.skip(true);
    });
    list.on_item_double_clicked(move |_| dialog.end_modal(EDIT));
    speech::say_after(&cal.data.borrow().summary(now()));
    let mut select: Option<String> = None;
    let mut go_to = None;
    loop {
        let shown: Vec<(String, NaiveDateTime)> = {
            let d = cal.data.borrow();
            if past.get_value() { d.past(now()).into_iter().map(|e| (e.id.clone(), e.start)).collect() } else { d.upcoming(now(), false).into_iter().map(|(e, t)| (e.id.clone(), t)).collect() }
        };
        list.clear();
        {
            let d = cal.data.borrow();
            // Each line belongs to the event at the same place in `shown`, so the list and the choices stay in step.
            let lines: Vec<String> = shown.iter().map(|(id, t)| d.event(id).map(|e| calendar::line(e, *t)).unwrap_or_default()).collect();
            for l in &lines {
                list.append(l);
            }
            *full.borrow_mut() = lines.iter().map(|l| l.replace(". ", ".\r\n")).collect();
        }
        if shown.is_empty() {
            list.append(if past.get_value() { "No past events" } else { "No events coming up. Press Control N to add one." });
        }
        let at = select.as_ref().and_then(|s| shown.iter().position(|(id, _)| id == s)).unwrap_or(0);
        list.set_selection(at as u32, true);
        show_full();
        list.set_focus();
        back_at.set(std::time::Instant::now());
        let action = dialog.show_modal();
        let chosen = list.get_selection().and_then(|i| shown.get(i as usize)).map(|x| x.0.clone());
        match action {
            NEW => {
                if let Some(Some(e)) = event_dialog(&dialog, &new_event_template(), true, cal.morning.get()) {
                    dialogs::trace(&format!("calendar: new event {:?} on {} all day {}", e.title, e.start, e.all_day));
                    select = Some(e.id.clone());
                    cal.add(&dialog, e);
                    dialogs::trace(&format!("calendar: {} events, {} coming up", cal.data.borrow().events.len(), cal.data.borrow().upcoming(now(), false).len()));
                    speech::say("Event saved.");
                }
            }
            EDIT => {
                dialogs::trace(&format!("calendar: Edit, {} shown, selection {:?}, chosen {:?}", shown.len(), list.get_selection(), chosen));
                let Some(id) = chosen else { continue };
                let Some(e) = cal.data.borrow().event(&id).cloned() else {
                    dialogs::trace("calendar: that event isn't in the calendar");
                    continue;
                };
                match event_dialog(&dialog, &e, false, cal.morning.get()) {
                    Some(Some(changed)) => {
                        if let Some(slot) = cal.data.borrow_mut().events.iter_mut().find(|x| x.id == id) {
                            *slot = changed;
                        }
                        cal.save(&dialog);
                        select = Some(id);
                        speech::say("Event saved. You're back in the calendar; Escape goes back to the journal.");
                    }
                    Some(None) => {
                        cal.data.borrow_mut().events.retain(|x| x.id != id);
                        cal.save(&dialog);
                        speech::say("Event deleted.");
                    }
                    None => {}
                }
            }
            DEL => {
                let Some(id) = chosen else { continue };
                let title = cal.data.borrow().event(&id).map(|e| e.title.clone()).unwrap_or_default();
                if yes_no(&dialog, format!("Delete {title}?")) {
                    cal.data.borrow_mut().events.retain(|x| x.id != id);
                    cal.save(&dialog);
                    speech::say("Event deleted.");
                }
            }
            ENTRY => {
                let Some(id) = chosen else { continue };
                match cal.data.borrow().event(&id).and_then(|e| e.entry_id.clone()).filter(|x| entry_exists(x)) {
                    Some(entry) => {
                        go_to = Some(entry);
                        break;
                    }
                    None => speech::say("This event didn't come from an entry."),
                }
            }
            LINK => {
                let Some(id) = chosen else { continue };
                let Some(e) = cal.data.borrow().event(&id).cloned() else { continue };
                select = Some(id);
                open_event_link(&dialog, &e);
            }
            REFILL => {}
            _ => break,
        }
    }
    dialog.destroy();
    go_to
}

/// Asks how often a reminder repeats. None if cancelled.
pub fn ask_repeat(parent: &dyn WxWidget, what: &str) -> Option<String> {
    let choices = ["No, just once", "Every hour", "Every day", "Every weekday", "Every week", "Every month", "Every year"].map(String::from);
    let c = dialogs::choose(parent, "Repeat the reminder?", &format!("Should Fido remind you to {} again after that?", calendar::lower_first(what)), &choices)?;
    Some(repeats::FOR_REMINDERS[c].to_owned())
}

/// Control Shift R: "in 20 minutes, check the laundry". True when one was made.
pub fn new_reminder(parent: &dyn WxWidget, cal: &Calendar) -> bool {
    let dialog = Dialog::builder(parent, "New reminder").build();
    let form = Form::new(dialog);
    form.add(|p| {
        StaticText::builder(p)
            .with_label("Say what and when, for example: in 20 minutes, check the laundry. Or: take dinner out at 4. Or: tomorrow at 9 AM, call the vet. Or: January 5 at 3 PM, call for a ride. Reminders made here aren't in the calendar.")
            .build()
    });
    let text = form.labeled("&Remind me:", |p| TextCtrl::builder(p).with_size(Size::new(420, -1)).build());
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "OK");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    text.set_focus();
    let parsed = loop {
        if dialog.show_modal() != ID_OK {
            break None;
        }
        match calendar::quick_reminder(&text.get_value(), now()) {
            Some(x) => break Some(x),
            None => {
                speech::say(if text.get_value().trim().is_empty() {
                    "Type what to be reminded of, and when."
                } else {
                    "Fido couldn't tell when, or what. Try something like: in 20 minutes, check the laundry. Or: January 5 at 3 PM, call for a ride. If it's a date that has already passed, choose a later one."
                });
                text.set_focus();
            }
        }
    };
    dialog.destroy();
    let Some((what, when)) = parsed else { return false };
    let Some(repeat) = ask_repeat(parent, &what) else {
        speech::say("No reminder made.");
        return false;
    };
    let said = format!(
        "I'll remind you to {} {}{}",
        calendar::lower_first(&what),
        calendar::when_said(when, now()),
        if repeat.is_empty() { ".".to_owned() } else { format!(", then {}.", repeats::name(&repeat).to_lowercase()) }
    );
    cal.add(parent, CalendarEvent { title: what, start: when, just_reminder: true, repeat, reminders: vec![remind_when::AT_TIME.into()], ..CalendarEvent::default() });
    speech::say(&said);
    true
}

/// Control Shift K: every reminder made on its own, soonest first.
pub fn reminders_window(parent: &dyn WxWidget, cal: &Calendar) {
    let dialog = Dialog::builder(parent, "Reminders").build();
    let form = Form::new(dialog);
    let list = form.labeled_above("&Reminders:", true, |p| ListBox::builder(p).with_size(Size::new(640, 260)).build());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    const NEW: i32 = ID_HIGHEST + 61;
    const OFTEN: i32 = ID_HIGHEST + 62;
    const DEL: i32 = ID_HIGHEST + 63;
    for (id, label) in [(NEW, "&New reminder"), (OFTEN, "&How often..."), (DEL, "&Delete")] {
        let b = Button::builder(&dialog).with_id(id).with_label(label).build();
        b.on_click(move |_| dialog.end_modal(id));
        row.add(&b, 0, SizerFlag::All, 4);
    }
    let close = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Close").build();
    row.add(&close, 0, SizerFlag::All, 4);
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    list.on_char_hook(move |event| {
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event {
            match (key.control_down(), key.get_key_code()) {
                (false, Some(WXK_RETURN | WXK_NUMPAD_ENTER | WXK_DELETE | WXK_NUMPAD_DELETE)) if crate::dialogs::is_repeat(key) => return,
                (false, Some(WXK_RETURN | WXK_NUMPAD_ENTER)) => return dialog.end_modal(OFTEN),
                (false, Some(WXK_DELETE | WXK_NUMPAD_DELETE)) => return dialog.end_modal(DEL),
                (true, Some(c)) if c == 'N' as i32 => return dialog.end_modal(NEW),
                _ => {}
            }
        }
        event.skip(true);
    });
    let mut first = true;
    let mut select = 0usize;
    loop {
        let shown: Vec<(String, String)> = {
            let d = cal.data.borrow();
            d.upcoming(now(), true)
                .into_iter()
                .map(|(e, t)| (e.id.clone(), format!("{}, {}. {}.", e.title, calendar::when_said(t, now()), repeats::name(&e.repeat))))
                .collect()
        };
        list.clear();
        for (_, l) in &shown {
            list.append(l);
        }
        if shown.is_empty() {
            list.append("No reminders. Press Control N to make one.");
        }
        list.set_selection(select.min(list.get_count().saturating_sub(1) as usize) as u32, true);
        list.set_focus();
        if first {
            first = false;
            speech::say_after(&if shown.is_empty() {
                "No reminders. Control N makes one.".to_owned()
            } else {
                format!("{}. Enter changes how often, Delete removes.", datetext::count(shown.len(), "reminder", "reminders"))
            });
        }
        let action = dialog.show_modal();
        let at = list.get_selection().map_or(0, |i| i as usize);
        select = at;
        let chosen = shown.get(at).map(|x| x.0.clone());
        match action {
            NEW => {
                new_reminder(&dialog, cal);
            }
            OFTEN => {
                let Some(id) = chosen else { continue };
                let title = cal.data.borrow().event(&id).map(|e| e.title.clone()).unwrap_or_default();
                let Some(r) = ask_repeat(&dialog, &title) else { continue };
                {
                    let mut d = cal.data.borrow_mut();
                    if let Some(e) = d.events.iter_mut().find(|e| e.id == id) {
                        // Repeating from the next time it's due, so the times stay the same.
                        if let Some(next) = e.next_occurrence(now()) {
                            e.start = next;
                        }
                        e.repeat = r.clone();
                    }
                }
                cal.save(&dialog);
                speech::say(&format!("{}.", repeats::name(&r)));
            }
            DEL => {
                let Some(id) = chosen else { continue };
                let title = cal.data.borrow().event(&id).map(|e| e.title.clone()).unwrap_or_default();
                if yes_no(&dialog, format!("Delete the reminder to {}?", calendar::lower_first(&title))) {
                    cal.data.borrow_mut().events.retain(|e| e.id != id);
                    cal.save(&dialog);
                    speech::say("Deleted.");
                }
            }
            _ => break,
        }
    }
    dialog.destroy();
}

/// After an entry is saved: offers any future plans in it for the calendar, one at a time.
pub fn offer_events(parent: &dyn WxWidget, cal: &Calendar, entry_id: &str, text: &str, written: NaiveDateTime) {
    let mut found = calendar::find_events(text, written, now());
    // The same plan written twice in an entry is offered once.
    let mut seen: Vec<(NaiveDate, String)> = Vec::new();
    found.retain(|f| {
        let key = (f.date, f.title.to_lowercase());
        let new = !seen.contains(&key);
        seen.push(key);
        new
    });
    for f in found.into_iter().take(5) {
        // Already on the calendar: from this entry on that day (even if its name was changed when it
        // was added, or the entry is being saved again after an edit), or the same thing on the same day.
        let already = cal.data.borrow().events.iter().any(|x| {
            (x.entry_id.as_deref() == Some(entry_id) && x.start.date() == f.date)
                || (x.start.date() == f.date && x.title.eq_ignore_ascii_case(&f.title))
        });
        if already {
            continue;
        }
        let when = match f.time {
            None => format!("{} (no time was written; it would be all day)", datetext::date_only(f.date)),
            Some(_) => datetext::date_and_time(f.when()),
        };
        dialogs::system_sound(dialogs::Kind::Question);
        let choices = ["Add it", "Change it first", "Not an event", "Stop asking and go back to the journal"].map(String::from);
        // Escape or Cancel goes straight back to the journal, without the rest of the offers.
        let Some(c) = dialogs::choose(
            parent,
            "Possible event",
            &format!("Fido found something that might be an event: {}, {when}. Add it to your calendar?", f.title),
            &choices,
        ) else {
            break;
        };
        match c {
            2 => continue,
            3 => break,
            _ => {}
        }
        let mut ev = CalendarEvent {
            title: f.title.clone(),
            start: f.when(),
            all_day: f.time.is_none(),
            entry_id: Some(entry_id.to_owned()),
            reminders: if f.time.is_none() { vec![remind_when::MORNING_OF.into()] } else { vec![remind_when::MORNING_OF.into(), remind_when::HOUR_BEFORE.into()] },
            ..CalendarEvent::default()
        };
        if c == 1 {
            match event_dialog(parent, &ev, true, cal.morning.get()) {
                Some(Some(changed)) => ev = changed,
                // Cancel in the event window: nothing added, and back to the journal.
                _ => break,
            }
        }
        let said = format!("Added to your calendar: {}, {}.", ev.title, ev.when_text(ev.start));
        cal.add(parent, ev);
        speech::say(&said);
    }
}
