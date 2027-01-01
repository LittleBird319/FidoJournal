//! Fido: your secrets are safe with me.
//!
//! The main window holds every entry, newest first. Arrow through the list; the entry's full text
//! is in the box after it. Enter opens an entry. Nothing needs scrolling: Control G goes straight
//! to a date, Control F finds words, Control Page Up and Page Down move by month.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod attachments;
mod audio;
mod brain;
mod calendar;
mod connections;
mod dialogs;
mod emoji;
mod entry;
mod keyguard;
mod keytest;
mod fido;
mod lookups;
mod music;
mod pictures;
mod net;
mod reading;
mod quotes;
mod settings;
mod sounds;
mod speech;
mod spell;
mod updates;
mod voice;
mod winsys;
mod wordfiles;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime};
use fido_core::{
    datetext::{self, Partial, count},
    model::{Entry, FidoNote, Journal},
    thoughts, whenask,
    storage::{self, AppSettings, JournalError},
    view,
};
use wx_utils::{
    tray::{Tray, Visibility},
};
use wxdragon::{prelude::*, timer::Timer};

use crate::{
    dialogs::{NO_ADVICE, problem},
    sounds::Sound,
    speech::{say, say_after},
};

pub const APP: &str = "Fido";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A menu command: its menu, its name, its shortcut as wxWidgets writes it, and what it does.
struct Command {
    menu: &'static str,
    name: &'static str,
    keys: &'static str,
    run: fn(&Rc<App>),
}

const COMMANDS: &[Command] = &[
    Command { menu: "&File", name: "&New entry", keys: "Ctrl+N", run: |a| a.new_entry(false) },
    Command { menu: "&File", name: "New &recorded entry", keys: "Ctrl+R", run: |a| a.new_entry(true) },
    Command { menu: "&File", name: "Add a &quote", keys: "Ctrl+Q", run: |a| a.add_quote() },
    Command { menu: "&File", name: "&Attach a quote to this entry", keys: "Ctrl+Shift+A", run: |a| a.attach_quote() },
    Command { menu: "&File", name: "&Back up now", keys: "Ctrl+B", run: |a| a.back_up(true) },
    Command { menu: "&File", name: "&Settings", keys: "Ctrl+Shift+S", run: |a| a.open_settings() },
    Command { menu: "&File", name: "E&xit Fido", keys: "", run: |a| a.exit_fully() },
    Command { menu: "&Go", name: "Go to a &date", keys: "Ctrl+G", run: |a| a.go_to_date() },
    Command { menu: "&Go", name: "&Find words", keys: "Ctrl+F", run: |a| a.find() },
    Command { menu: "&Go", name: "On &this day", keys: "Ctrl+D", run: |a| a.on_this_day() },
    Command { menu: "&Go", name: "View &quotes", keys: "Ctrl+Shift+Q", run: |a| a.view_quotes() },
    Command { menu: "&Go", name: "Entries &missing a time", keys: "Ctrl+Shift+Y", run: |a| a.missing_times() },
    // Shown with their keys but handled in the list, so they don't take Control Home and End from the text box.
    Command { menu: "&Go", name: "&Newest entry", keys: "", run: |a| a.select_newest(true) },
    Command { menu: "&Go", name: "&Oldest entry", keys: "", run: |a| a.select_newest(false) },
    Command { menu: "&Go", name: "Mont&h below in the list", keys: "Ctrl+PgDn", run: |a| a.jump_month_down(true) },
    Command { menu: "&Go", name: "Mon&th above in the list", keys: "Ctrl+PgUp", run: |a| a.jump_month_down(false) },
    Command { menu: "&View", name: "&Newest entries first", keys: "", run: |a| a.set_order(false) },
    Command { menu: "&View", name: "&Oldest entries first", keys: "", run: |a| a.set_order(true) },
    Command { menu: "Fi&do", name: "&What do you think? (Fido's thoughts on this entry)", keys: "Ctrl+T", run: |a| a.think_selected() },
    Command { menu: "Fi&do", name: "Reply to &Fido (in the conversation under the entry)", keys: "Ctrl+Shift+F", run: |a| a.reply_to_fido() },
    Command { menu: "Fi&do", name: "Your &conversation with Fido (change or delete messages)", keys: "Ctrl+Shift+C", run: |a| a.conversation() },
    Command { menu: "Fi&do", name: "&Remove the last message in this entry's conversation", keys: "Ctrl+Shift+T", run: |a| a.remove_last_message() },
    Command { menu: "&File", name: "&Open this entry's attachments", keys: "Ctrl+P", run: |a| a.open_attachments() },
    Command { menu: "&File", name: "Add &files to this entry", keys: "Ctrl+Shift+D", run: |a| a.add_files() },
    Command { menu: "&File", name: "&Import a diary", keys: "Ctrl+I", run: |a| a.import_diary() },
    Command { menu: "&File", name: "Save as Word documents by year (ex&port)", keys: "Ctrl+Shift+X", run: |a| a.export_word() },
    Command { menu: "&File", name: "New &event", keys: "Ctrl+E", run: |a| a.new_event() },
    Command { menu: "&File", name: "New &reminder (in 20 minutes, check the laundry)", keys: "Ctrl+Shift+R", run: |a| a.new_reminder() },
    Command { menu: "&Go", name: "&Calendar", keys: "Ctrl+K", run: |a| a.open_calendar() },
    Command { menu: "&Go", name: "Re&minders", keys: "Ctrl+Shift+K", run: |a| a.open_reminders() },
    Command { menu: "Fi&do", name: "&Learn about me, or how far along Fido's reading is", keys: "Ctrl+Shift+L", run: |a| a.learn_command() },
    Command { menu: "Fi&do", name: "Write the summary of t&oday now", keys: "", run: |a| a.summarize_today() },
    Command { menu: "Fi&do", name: "Write the summary of &another day...", keys: "", run: |a| a.summarize_other_day() },
    Command { menu: "Fi&do", name: "Get the &Careful brain for summaries", keys: "", run: |a| { crate::fido::offer_careful(&a.frame, &a.settings, true); } },
    Command { menu: "&Go", name: "&When did I...? (ask your journal)", keys: "Ctrl+Shift+W", run: |a| a.when_did_i() },
    Command { menu: "Fi&do", name: "What's in this entry's &pictures?", keys: "Ctrl+Shift+P", run: |a| a.look_at_entry() },
    Command { menu: "Fi&do", name: "Look at all my pictures, so they can be &found", keys: "", run: |a| a.look_at_all() },
    Command { menu: "Fi&do", name: "&Move this entry into another entry's conversation", keys: "Ctrl+Shift+O", run: |a| a.move_entry() },
    Command { menu: "Fi&do", name: "&About Fido's opinions", keys: "", run: |a| dialogs::reading(&a.frame, "About Fido's opinions", OPINION_NOTICE) },
    Command { menu: "Co&nnections", name: "Check &Mastodon now", keys: "Ctrl+Shift+M", run: |a| a.check_mastodon(false) },
    Command { menu: "Co&nnections", name: "Check &email now", keys: "Ctrl+Shift+E", run: |a| a.check_email(false) },
    Command { menu: "Co&nnections", name: "Connect or disconnect Mas&todon...", keys: "", run: |a| a.connect_mastodon() },
    Command { menu: "Co&nnections", name: "Connect or disconnect Te&legram...", keys: "", run: |a| a.connect_telegram() },
    Command { menu: "Co&nnections", name: "Set up or disconnect em&ail...", keys: "", run: |a| a.connect_email() },
    Command { menu: "&Go", name: "&Inbox (voice messages to check)", keys: "Ctrl+Shift+I", run: |a| a.open_inbox() },
    Command { menu: "&Go", name: "Open a &link in this entry", keys: "Ctrl+L", run: |a| a.open_link() },
    Command { menu: "&Help", name: "&Keyboard shortcuts", keys: "F1", run: |a| a.show_shortcuts() },
    Command { menu: "&Help", name: "What Fido &will and won't do", keys: "", run: |a| crate::dialogs::info(&a.frame, NO_ADVICE) },
    Command { menu: "&Help", name: "Check for &updates", keys: "", run: |a| a.check_online(false) },
    Command { menu: "&Help", name: "&About Fido", keys: "", run: |a| a.about() },
];

const FIRST_COMMAND_ID: i32 = ID_HIGHEST + 100;
const MENUS: [&str; 6] = ["&File", "&Go", "&View", "Fi&do", "Co&nnections", "&Help"];

const OPINION_NOTICE: &str = "About Fido's opinions\r\n\r\n\
Fido learns about you only from what you write in your journal. You can reply to any of Fido's thoughts in the conversation under the entry (Ctrl+Shift+F), and change or delete your replies later (Ctrl+Shift+C); what you tell Fido directly always counts most. Based on all that, he may share an opinion, such as reminding you that something didn't work out the last time you tried it. These are a diary's observations, not advice. \
Fido is not a doctor, therapist, counselor, lawyer, financial adviser or any other professional, and he should never be treated as one under any circumstances.\r\n\r\n\
Like any AI, Fido can make mistakes: he can misunderstand an entry, connect things that aren't connected, or get a fact wrong. He knows only what you've told him.\r\n\r\n\
What you do with Fido's opinions is always your choice. The creator of Fido isn't responsible for any decisions you make based on them. If you need professional help, please reach out to a qualified person.\r\n\r\n\
Fido's thinking happens on this computer; your journal isn't sent anywhere.";

/// What came back from Fido's brain: which entry, whether he was asked, and his reply (or the
/// problem), and whether the Quicker brain had to stand in.
struct Thought {
    entry: String,
    asked: bool,
    result: Result<FidoNote, String>,
}

struct App {
    frame: Frame,
    list: ListBox,
    view: TextCtrl,
    settings: RefCell<AppSettings>,
    journal: RefCell<Journal>,
    password: RefCell<String>,
    /// The entries in the list, newest first, by ID.
    shown: RefCell<Vec<String>>,
    unlocked: Cell<bool>,
    exiting: Cell<bool>,
    visibility: Rc<Visibility>,
    tray: RefCell<Option<Tray>>,
    clock: Timer<Panel>,
    thinking: Cell<bool>,
    thoughts: RefCell<Option<Receiver<Thought>>>,
    background: reading::State,
    /// The program file and its time when Fido started, to notice when it's been updated.
    exe: Option<(PathBuf, std::time::SystemTime)>,
    update_seen: Cell<Option<(std::time::SystemTime, Instant)>>,
    update_said: Cell<bool>,
    cal: calendar::Calendar,
    pictures: pictures::State,
    connections: connections::State,
    /// Clock ticks until the next look at the reminders.
    reminder_ticks: Cell<u32>,
    /// An update check on its way from GitHub, and whether it was asked for (or quiet, at opening).
    online: RefCell<Option<(Receiver<Result<updates::Info, String>>, bool)>>,
    /// The chosen update, downloading.
    downloading: RefCell<Option<Receiver<Result<PathBuf, String>>>>,
}

fn with(app: &Weak<App>, f: impl FnOnce(&Rc<App>)) {
    if let Some(app) = app.upgrade() {
        f(&app);
    }
}

/// Whether another copy of Fido (the C# one) is running, by its program name.
#[cfg(windows)]
fn other_fido_running() -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Threading::GetCurrentProcessId,
        },
    };
    // SAFETY: a process snapshot walked with a correctly sized entry, then closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let me = GetCurrentProcessId();
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            if name == "fido.exe" && entry.th32ProcessID != me {
                found = true;
                break;
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        found
    }
}

#[cfg(not(windows))]
fn other_fido_running() -> bool {
    false
}

/// The name Fido starts with Windows under, the same as the C# Fido's. The preview used its own.
pub const STARTUP_NAME: &str = "Fido";
const PREVIEW_STARTUP_NAME: &str = "FidoRustPreview";

fn main() {
    attachments::clean_temporary();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Restarting after an update: the old Fido is still closing, and holds the doorbell until it's gone.
    if let Some(pid) = args.iter().position(|a| a == "/after").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()) {
        winsys::wait_for(pid, 20);
    }
    if let Some(i) = args.iter().position(|a| a == "/keytest") {
        let which = args.get(i + 1).cloned().unwrap_or_default();
        let _ = wxdragon::main(move |_| {
            if std::env::var_os("FIDO_NO_KEYGUARD").is_none() {
                keyguard::install();
            }
            keytest::run(which)
        });
        return;
    }
    let in_tray = args.iter().any(|a| a.eq_ignore_ascii_case("/tray"));
    let (raise_tx, raise) = mpsc::channel();
    match doorbell::ring("FidoJournalRust", &[] as &[&str]) {
        Ok(doorbell::Ring::Delivered) => return,
        Ok(doorbell::Ring::First(door)) => door.listen(move |_| {
            let _ = raise_tx.send(());
        }),
        Err(_) => {}
    }
    let _ = wxdragon::main(move |_| {
        keyguard::install();
        App::run(raise, in_tray)
    });
}

impl App {
    fn run(raise: Receiver<()>, in_tray: bool) {
        let settings = storage::load_settings();
        let frame = Frame::builder().with_title(APP).with_size(Size::new(900, 640)).build();
        let panel = Panel::builder(&frame).build();
        let sizer = BoxSizer::builder(Orientation::Vertical).build();
        let label = StaticText::builder(&panel).with_label("&Entries:").build();
        sizer.add(&label, 0, SizerFlag::Left | SizerFlag::Top, 12);
        // Shift with the arrows chooses several entries; Control Space adds or takes away one.
        let list = ListBox::builder(&panel).with_style(ListBoxStyle::Extended).build();
        sizer.add(&list, 1, SizerFlag::Expand | SizerFlag::All, 12);
        let label = StaticText::builder(&panel).with_label("Entry te&xt:").build();
        sizer.add(&label, 0, SizerFlag::Left, 12);
        let view = TextCtrl::builder(&panel).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).build();
        sizer.add(&view, 1, SizerFlag::Expand | SizerFlag::All, 12);
        panel.set_sizer(sizer, true);
        let outer = BoxSizer::builder(Orientation::Vertical).build();
        outer.add(&panel, 1, SizerFlag::Expand, 0);
        frame.set_sizer(outer, true);
        let status = frame.create_status_bar(1, 0, -1, "status");
        speech::init(move |text| status.set_status_text(text, 0));
        speech::set_say_as(&settings.say_as);
        sounds::set_off(settings.sounds_off);
        voice::set(settings.fido_voice_name.as_deref().unwrap_or(""));
        emoji::set_recent(&settings.recent_emoji);

        let (cal, cal_problem) = calendar::Calendar::new(&settings);
        let app = Rc::new(Self {
            visibility: Rc::new(Visibility::new(frame)),
            clock: Timer::new(&panel),
            frame,
            list,
            view,
            settings: RefCell::new(settings),
            journal: RefCell::new(Journal::default()),
            password: RefCell::new(String::new()),
            shown: RefCell::new(Vec::new()),
            unlocked: Cell::new(false),
            exiting: Cell::new(false),
            tray: RefCell::new(None),
            thinking: Cell::new(false),
            thoughts: RefCell::new(None),
            background: reading::State::default(),
            exe: std::env::current_exe().ok().and_then(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (p, t))),
            update_seen: Cell::new(None),
            update_said: Cell::new(false),
            cal,
            pictures: pictures::State::default(),
            connections: connections::State::default(),
            reminder_ticks: Cell::new(8),
            online: RefCell::new(None),
            downloading: RefCell::new(None),
        });
        if let Some(p) = cal_problem {
            say_after(&format!("Fido couldn't open your calendar: {p}"));
        }
        app.build_menu();
        app.wire(raise);
        app.connections_started();
        app.frame.centre();
        let set_up = {
            let s = app.settings.borrow();
            s.first_run_done && !s.journal_file.as_deref().unwrap_or("").is_empty()
        };
        if in_tray && set_up {
            // Restarted into the notification area after an update: it opens from there, as before.
            app.visibility.hide();
            return;
        }
        app.frame.show(true);
        app.frame.raise();
        app.start();
    }

    fn build_menu(&self) {
        let mut bar = MenuBar::builder();
        for menu_name in MENUS {
            let menu = Menu::builder().build();
            for (i, c) in COMMANDS.iter().enumerate().filter(|(_, c)| c.menu == menu_name) {
                let oldest = self.settings.borrow().oldest_first;
                let chosen = (c.name == "&Newest entries first" && !oldest) || (c.name == "&Oldest entries first" && oldest);
                let name = if chosen { format!("{}, chosen", c.name) } else { c.name.to_owned() };
                let label = if c.keys.is_empty() { name } else { format!("{name}\t{}", c.keys) };
                menu.append(FIRST_COMMAND_ID + i as i32, &label, "", ItemKind::Normal);
            }
            bar = bar.append(menu, menu_name);
        }
        self.frame.set_menu_bar(bar.build());
    }

    fn wire(self: &Rc<Self>, raise: Receiver<()>) {
        let weak = Rc::downgrade(self);
        let w = || weak.clone();
        self.frame.on_menu({
            let a = w();
            move |event| {
                let i = event.get_id() - FIRST_COMMAND_ID;
                if let Some(c) = usize::try_from(i).ok().and_then(|i| COMMANDS.get(i)) {
                    with(&a, |app| if app.unlocked.get() || c.name.starts_with("E&xit") { (c.run)(app) });
                }
            }
        });
        self.list.on_selection_changed({
            let a = w();
            move |_| with(&a, |app| app.show_selected())
        });
        self.list.on_item_double_clicked({
            let a = w();
            move |_| with(&a, |app| app.edit_selected())
        });
        self.list.on_char_hook({
            let a = w();
            move |event| {
                // wxDragon passes a key on unless told not to; the keys not used here say so below.
                event.skip(false);
                let mut handled = false;
                if let WindowEventData::Keyboard(key) = &event {
                    let (ctrl, other) = (key.control_down(), key.alt_down() || key.shift_down());
                    let code = key.get_key_code().unwrap_or(0);
                    with(&a, |app| {
                        handled = true;
                        match (ctrl, other, code) {
                            (false, false, WXK_RETURN | WXK_NUMPAD_ENTER) => app.edit_selected(),
                            (false, false, WXK_DELETE | WXK_NUMPAD_DELETE) => app.delete_selected(),
                            (true, false, WXK_HOME) => app.select_index(0),
                            (true, false, WXK_END) => app.select_last(),
                            (true, false, WXK_UP | WXK_NUMPAD_UP) => app.list_move(-1),
                            (true, false, WXK_DOWN | WXK_NUMPAD_DOWN) => app.list_move(1),
                            (true, false, WXK_SPACE) => app.list_toggle(),
                            _ => handled = false,
                        }
                    });
                }
                if !handled {
                    event.skip(true);
                }
            }
        });

        let tray = {
            let (a1, a2) = (w(), w());
            Tray::builder("Fido")
                .show_hide_label("&Open Fido", "Open Fido")
                .on_click(move || with(&a1, |app| app.show_from_tray()))
                .on_show_hide(move || with(&a2, |app| app.show_from_tray()))
                .build(&self.frame)
        };
        tray.on_exit({
            let a = w();
            move || with(&a, |app| app.exiting.set(true))
        });
        *self.tray.borrow_mut() = Some(tray);

        self.clock.on_tick({
            let a = w();
            move |_| {
                with(&a, |app| {
                    if app.exiting.get() && !app.visibility.close_dialog() {
                        app.exiting.set(false);
                        app.exit_fully();
                    }
                    if raise.try_iter().count() > 0 {
                        // Opened again after an update (say, from the installer): the new version takes over.
                        if app.updated() {
                            app.restart(false);
                            return;
                        }
                        app.show_from_tray();
                    }
                    app.check_for_update();
                    // Reminders, about every 20 seconds, whether or not the journal is open.
                    let t = app.reminder_ticks.get();
                    if t == 0 {
                        app.reminder_ticks.set(80);
                        let notify = |w: &str| connections::send_reminder(&app.settings.borrow(), w);
                        if app.cal.check(&app.frame, &notify) && app.frame.is_shown() && app.unlocked.get() {
                            app.list.set_focus();
                        }
                    } else {
                        app.reminder_ticks.set(t - 1);
                    }
                    app.take_thoughts();
                    app.take_online();
                    app.background_tick();
                    app.pictures_tick();
                    app.connections_tick();
                    if !app.thinking.get() && !app.pictures.busy.get() && app.background.job.borrow().is_none() {
                        brain::stop_if_idle(Duration::from_secs(15 * 60));
                    }
                });
            }
        });
        self.clock.start(250, false);

        // Control S saves in the entry window, which closes while the keys are still down; the rest
        // of the press (or a repeat of it) then lands here. With nothing to do it, Windows would play
        // its Default Beep, so the main window takes Control S quietly.
        self.frame.on_char_hook(move |event| {
            // wxDragon passes a key on unless told not to; the paths that don't use it say so below.
            event.skip(false);
            // Any key stops Fido's own voice, so he doesn't talk over the screen reader.
            voice::stop();
            if let WindowEventData::Keyboard(key) = &event
                && key.control_down()
                && !key.alt_down()
                && !key.shift_down()
                && matches!(key.get_key_code(), Some(83 | 115 | 19))
            {
                return;
            }
            event.skip(true);
        });
        self.list.on_char(|event| {
            event.skip(false);
            if let WindowEventData::Keyboard(key) = &event
                && matches!(key.get_key_code(), Some(19))
            {
                return;
            }
            event.skip(true);
        });
        self.view.on_char(|event| {
            event.skip(false);
            if let WindowEventData::Keyboard(key) = &event
                && matches!(key.get_key_code(), Some(19))
            {
                return;
            }
            event.skip(true);
        });

        // Holds the app for as long as the window is open; every other handler holds only a weak link.
        self.frame.on_close({
            let app = Rc::clone(self);
            move |event| {
                let keep_running = app.closing_to_tray();
                match (&event, keep_running) {
                    (WindowEventData::General(e), true) if e.can_veto() => e.veto(),
                    _ => event.skip(true),
                }
            }
        });
    }

    // ---- opening and saving ----

    fn start(self: &Rc<Self>) {
        sounds::play(Sound::Startup);
        // Two Fidos saving the same journal would save over each other's changes.
        while other_fido_running() {
            if !dialogs::yes_no(
                &self.frame,
                "An older Fido is still running. Close it completely first (in it, File, Exit Fido), so the two don't save over each other's changes. Choose Yes once it's closed, or No to exit.",
            ) {
                self.exit_fully();
                return;
            }
        }
        if !self.unlock() {
            self.exit_fully();
            return;
        }
        self.after_unlock();
    }

    /// First run, or opening the journal (with its password). False if the user gave up.
    fn unlock(&self) -> bool {
        let needs_first_run = {
            let s = self.settings.borrow();
            !s.first_run_done || s.journal_file.as_deref().unwrap_or("").is_empty()
        };
        if needs_first_run {
            let mut s = self.settings.borrow().clone();
            let Some(password) = dialogs::first_run(&self.frame, &mut s) else { return false };
            storage::save_settings(&s);
            let exists = s.journal_file.as_deref().is_some_and(|f| PathBuf::from(f).exists());
            *self.settings.borrow_mut() = s;
            if exists {
                if !self.open() {
                    return false;
                }
            } else {
                *self.journal.borrow_mut() = Journal::default();
                *self.password.borrow_mut() = password.unwrap_or_default();
                self.save();
            }
        } else if !self.open() {
            return false;
        }
        self.unlocked.set(true);
        true
    }

    fn journal_file(&self) -> PathBuf {
        PathBuf::from(self.settings.borrow().journal_file.clone().unwrap_or_default())
    }

    fn open(&self) -> bool {
        let file = self.journal_file();
        if !file.exists() {
            dialogs::system_sound(dialogs::Kind::Question);
            match wx_utils::ask(
                &self.frame,
                format!("Fido couldn't find your journal at {}.", file.display()),
                "Journal not found",
                "&Find it",
                "&Start a new journal there",
            ) {
                wx_utils::Answer::Yes => {
                    let fd = FileDialog::builder(&self.frame)
                        .with_message("Find your journal")
                        .with_wildcard("Fido journals (*.fido)|*.fido|All files|*.*")
                        .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
                        .build();
                    if fd.show_modal() != ID_OK {
                        return false;
                    }
                    self.settings.borrow_mut().journal_file = fd.get_path();
                    storage::save_settings(&self.settings.borrow());
                    return self.open();
                }
                wx_utils::Answer::No => {
                    *self.journal.borrow_mut() = Journal::default();
                    self.save();
                    return true;
                }
                wx_utils::Answer::Cancel => return false,
            }
        }
        let mut message = "Type your journal's password.";
        loop {
            let password = if storage::is_locked(&file) {
                match dialogs::ask_password(&self.frame, message) {
                    Some(pw) => pw,
                    None => return false,
                }
            } else {
                String::new()
            };
            match storage::load(&file, &password) {
                Ok(j) => {
                    *self.journal.borrow_mut() = j;
                    *self.password.borrow_mut() = password;
                    return true;
                }
                Err(JournalError::WrongPassword | JournalError::PasswordNeeded) => {
                    message = "That password didn't open your journal. Try again.";
                }
                Err(e) => {
                    let backups = storage::backup_folder_for(&self.settings.borrow(), &file);
                    problem(&self.frame, &format!("{e}\r\n\r\nBackups are in {}.", backups.display()));
                    return false;
                }
            }
        }
    }

    fn after_unlock(&self) {
        self.safety_copy();
        self.move_startup();
        if self.settings.borrow().check_updates_at_start {
            self.check_online(true);
        }
        self.refill(None);
        self.back_up_daily();
        self.background_opened();
        self.connections_opened();
        let n = self.journal.borrow().entries.len();
        let words = if n == 0 {
            "Fido is ready. Your journal is empty. Press Control N to write your first entry.".to_owned()
        } else {
            format!("Fido is ready. {}.", count(n, "entry", "entries"))
        };
        let today = self.cal.today_count();
        let words = if today > 0 { format!("{words} Today's calendar has {}. Control K opens it.", count(today, "event", "events")) } else { words };
        say_after(&words);
        self.list.set_focus();
    }

    /// The first time Fido 4 opens a journal, it's copied as the C# Fido left it, so that can always
    /// be gone back to. After that, the usual backups do the job.
    fn safety_copy(&self) {
        let file = self.journal_file();
        let folder = storage::backup_folder_for(&self.settings.borrow(), &file);
        let name = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mark = format!("{name} before Fido 4");
        let have = std::fs::read_dir(&folder)
            .map(|d| d.flatten().any(|f| f.file_name().to_string_lossy().starts_with(&mark)))
            .unwrap_or(false);
        if have {
            return;
        }
        let stamp = Local::now().format("%Y-%m-%d %H-%M-%S");
        let target = folder.join(format!("{mark} {stamp}.fido"));
        if std::fs::create_dir_all(&folder).and_then(|()| std::fs::copy(&file, &target)).is_err() {
            problem(&self.frame, &format!("Fido couldn't make a safety copy of your journal in {}.", folder.display()));
        }
    }

    /// Starting with Windows moves from the preview's name, or the C# Fido's command, to this Fido.
    fn move_startup(&self) {
        let preview = winsys::starts_with_windows(PREVIEW_STARTUP_NAME);
        if (preview || winsys::starts_with_windows(STARTUP_NAME))
            && let Ok(exe) = std::env::current_exe()
        {
            winsys::set_start_with_windows(STARTUP_NAME, Some(&format!("\"{}\" /startup", exe.display())));
        }
        if preview {
            winsys::set_start_with_windows(PREVIEW_STARTUP_NAME, None);
        }
    }

    /// Asks GitHub whether there's a newer Fido. Quiet at opening: it only speaks up for a new version not skipped.
    fn check_online(&self, quiet: bool) {
        if self.online.borrow().is_some() || self.downloading.borrow().is_some() {
            if !quiet {
                say("Fido is already checking for updates.");
            }
            return;
        }
        if !quiet {
            say("Checking for updates.");
        }
        let feed = updates::feed(self.settings.borrow().update_feed_url.as_deref());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || drop(tx.send(updates::check(&feed))));
        *self.online.borrow_mut() = Some((rx, quiet));
    }

    /// On the clock: an answer from GitHub, or a finished download, once no other window is open.
    fn take_online(&self) {
        if self.window_open() {
            return;
        }
        let done = self.downloading.borrow().as_ref().and_then(|rx| match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("the download stopped".into())),
            Err(mpsc::TryRecvError::Empty) => None,
        });
        if let Some(r) = done {
            *self.downloading.borrow_mut() = None;
            self.install_update(r);
            return;
        }
        let got = {
            let o = self.online.borrow();
            let Some((rx, quiet)) = o.as_ref() else { return };
            match rx.try_recv() {
                Ok(r) => Some((r, *quiet)),
                Err(mpsc::TryRecvError::Disconnected) => Some((Err("the check stopped".into()), *quiet)),
                Err(mpsc::TryRecvError::Empty) => None,
            }
        };
        let Some((result, quiet)) = got else { return };
        *self.online.borrow_mut() = None;
        match result {
            Err(e) if !quiet => problem(&self.frame, &format!("Fido couldn't check for updates: {e}.")),
            Err(_) => {}
            Ok(info) if !updates::is_newer(&info.version, VERSION) => {
                if !quiet {
                    dialogs::info(&self.frame, format!("You have the newest Fido, version {}.", updates::shown(VERSION)));
                }
            }
            Ok(info) => {
                if quiet && self.settings.borrow().skipped_version.as_deref() == Some(info.version.as_str()) {
                    return;
                }
                self.offer_update(info);
            }
        }
    }

    fn offer_update(&self, info: updates::Info) {
        let notes = info.notes.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| format!(" {n}")).unwrap_or_default();
        let label = format!(
            "Fido {} is available. You have {}.{notes} Updating never changes your journal, backups or settings.",
            updates::shown(&info.version),
            updates::shown(VERSION)
        );
        match dialogs::choose(&self.frame, "Update available", &label, &["Install now".to_owned(), "Later".to_owned(), "Skip this version".to_owned()]) {
            Some(0) => {
                say("Downloading the update. Fido will close and open again when it's installed.");
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || drop(tx.send(updates::download(&info))));
                *self.downloading.borrow_mut() = Some(rx);
            }
            Some(2) => {
                self.settings.borrow_mut().skipped_version = Some(info.version.clone());
                storage::save_settings(&self.settings.borrow());
            }
            _ => {}
        }
    }

    fn install_update(&self, downloaded: Result<PathBuf, String>) {
        let file = match downloaded {
            Ok(f) => f,
            Err(e) => {
                problem(&self.frame, &format!("The update couldn't be downloaded: {e}."));
                return;
            }
        };
        if self.unlocked.get() {
            self.save();
        }
        storage::save_settings(&self.settings.borrow());
        if let Err(e) = updates::start_installer(&file) {
            problem(&self.frame, &format!("The update couldn't start: {e}."));
            return;
        }
        self.exit_fully();
    }

    fn save(&self) {
        let result = storage::save(&self.journal.borrow(), &self.journal_file(), &self.password.borrow());
        if let Err(e) = result {
            problem(&self.frame, &format!("Fido couldn't save your journal: {e}\r\nYour last saved copy is still there."));
        }
    }

    fn back_up_daily(&self) {
        let due = {
            let s = self.settings.borrow();
            !s.backups_off && (Local::now().naive_local() - s.last_backup).num_hours() >= 20
        };
        if due {
            self.back_up(false);
        }
    }

    fn back_up(&self, tell: bool) {
        self.save();
        let file = self.journal_file();
        let result = storage::backup(&mut self.settings.borrow_mut(), &file);
        storage::save_settings(&self.settings.borrow());
        match result {
            Ok(Some(target)) if tell => {
                say(&format!("Backed up to {}.", target.parent().map(|p| p.display().to_string()).unwrap_or_default()))
            }
            Err(e) if tell => problem(&self.frame, &format!("The backup didn't work: {e}")),
            _ => {}
        }
    }

    // ---- the notification area ----

    /// Closing the window keeps Fido running in the notification area, unless that's turned off.
    /// True when it went there instead of closing.
    fn closing_to_tray(&self) -> bool {
        if self.exiting.get() || self.settings.borrow().close_to_tray_off || !self.unlocked.get() {
            self.shut_down();
            return false;
        }
        self.visibility.hide();
        if !self.settings.borrow().tray_explained {
            self.settings.borrow_mut().tray_explained = true;
            storage::save_settings(&self.settings.borrow());
            say("Fido is still running in the notification area. To open it, choose Fido there. To close it completely, use File, Exit Fido.");
        }
        // Lock the journal again, so it asks for the password when it's opened.
        if !self.password.borrow().is_empty() && !self.settings.borrow().tray_opens_without_password {
            *self.journal.borrow_mut() = Journal::default();
            self.password.borrow_mut().clear();
            self.background_closed();
            self.unlocked.set(false);
            self.shown.borrow_mut().clear();
            self.list.clear();
            self.view.set_value("");
        }
        true
    }

    fn show_from_tray(&self) {
        self.visibility.come_forward();
        if !self.unlocked.get() {
            if !self.open() {
                self.visibility.hide();
                return;
            }
            self.unlocked.set(true);
            self.after_unlock();
        } else {
            self.list.set_focus();
        }
    }

    fn shut_down(&self) {
        self.clock.stop();
        self.background_closed();
        self.stop_telegram();
        brain::stop();
        voice::stop();
        speech::stop();
        attachments::clean_temporary();
        self.settings.borrow_mut().recent_emoji = emoji::recent();
        storage::save_settings(&self.settings.borrow());
    }

    /// Whether a new version of Fido has been installed since this one started. The file has to
    /// stay the same for a few seconds, so the installer has finished.
    fn updated(&self) -> bool {
        let Some((path, started)) = &self.exe else { return false };
        let Ok(now) = std::fs::metadata(path).and_then(|m| m.modified()) else { return false };
        if now == *started {
            return false;
        }
        match self.update_seen.get() {
            Some((seen, at)) if seen == now => at.elapsed() >= Duration::from_secs(3),
            _ => {
                self.update_seen.set(Some((now, Instant::now())));
                false
            }
        }
    }

    /// Every few seconds: when an update is installed, switch to it if Fido is closed to the
    /// notification area and locked (nothing is lost); otherwise say once that it will switch next time.
    fn check_for_update(&self) {
        if !self.updated() {
            return;
        }
        let hidden = !self.frame.is_shown();
        if hidden && !self.unlocked.get() {
            self.restart(true);
        } else if hidden && !self.thinking.get() && self.background.job.borrow().is_none() && !self.window_open() {
            self.restart(true);
        } else if !self.update_said.get() && !hidden {
            self.update_said.set(true);
            say_after("A new version of Fido has been installed. Fido switches to it the next time you close his window.");
        }
    }

    /// Starts the new version, which waits for this one to close, and closes this one.
    fn restart(&self, in_tray: bool) {
        let Some((path, _)) = &self.exe else { return };
        if self.unlocked.get() {
            self.save();
        }
        let mut cmd = std::process::Command::new(path);
        cmd.arg("/after").arg(std::process::id().to_string());
        if in_tray {
            cmd.arg("/tray");
        }
        if cmd.spawn().is_ok() {
            self.exit_fully();
        }
    }

    fn exit_fully(&self) {
        self.exiting.set(true);
        self.frame.close(true);
    }

    // ---- the list ----

    fn refill(&self, select: Option<&str>) {
        let j = self.journal.borrow();
        let newest = j.in_order(self.settings.borrow().oldest_first);
        self.list.clear();
        if newest.is_empty() {
            self.list.append("No entries yet. Press Control N to write one.");
        }
        let lines: Vec<String> = newest.iter().map(|e| view::line(e, &j)).collect();
        let ids: Vec<String> = newest.iter().map(|e| e.id.clone()).collect();
        drop(newest);
        drop(j);
        for line in &lines {
            self.list.append(line);
        }
        // With nothing to stay on, it starts on the newest entry, at the top or the bottom.
        let newest_at = if self.settings.borrow().oldest_first { ids.len().saturating_sub(1) } else { 0 };
        let i = select.and_then(|id| ids.iter().position(|x| x == id)).unwrap_or(newest_at);
        *self.shown.borrow_mut() = ids;
        if self.list.get_count() > 0 {
            winsys::select_only(self.list_handle(), i);
        }
        self.show_selected();
        let name = self.journal_file().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Journal".into());
        self.frame.set_title(&format!("Fido - {name}"));
    }

    fn list_handle(&self) -> isize {
        self.list.get_handle() as isize
    }

    /// The entry the list is on.
    fn selected_id(&self) -> Option<String> {
        let i = winsys::caret(self.list_handle())?;
        self.shown.borrow().get(i).cloned()
    }

    /// The entries chosen (with Shift and the arrows, or Control Space), newest first. When none
    /// is chosen, the one the list is on.
    fn chosen_ids(&self) -> Vec<String> {
        let shown = self.shown.borrow();
        let mut picked: Vec<String> = winsys::selected(self.list_handle()).into_iter().filter_map(|i| shown.get(i).cloned()).collect();
        if picked.is_empty() {
            picked.extend(self.selected_id());
        }
        picked
    }

    /// Control Up and Down move without changing what's chosen; Control Space chooses or unchooses.
    fn list_move(&self, by: isize) {
        let h = self.list_handle();
        let count = self.shown.borrow().len();
        if count == 0 {
            return;
        }
        let at = winsys::caret(h).unwrap_or(0) as isize;
        let to = (at + by).clamp(0, count as isize - 1) as usize;
        winsys::move_to(h, to);
        let line = self.list.get_string(to as u32).unwrap_or_default();
        say(&format!("{line}, {}", if winsys::is_selected(h, to) { "chosen" } else { "not chosen" }));
        self.show_selected();
    }

    fn list_toggle(&self) {
        let h = self.list_handle();
        let Some(at) = winsys::caret(h) else { return };
        if self.shown.borrow().is_empty() {
            return;
        }
        let on = !winsys::is_selected(h, at);
        winsys::set_selected(h, at, on);
        let n = winsys::selected(h).len();
        say(&format!("{}. {} chosen.", if on { "Chosen" } else { "Not chosen" }, count(n, "entry", "entries")));
    }

    fn show_selected(&self) {
        let text = self.selected_id().and_then(|id| {
            let j = self.journal.borrow();
            j.entries.iter().find(|e| e.id == id).map(|e| view::full_text(e, &j))
        });
        self.view.set_value(&text.unwrap_or_default());
    }

    fn select_id(&self, id: &str) {
        if let Some(i) = self.shown.borrow().iter().position(|x| x == id) {
            winsys::select_only(self.list_handle(), i);
        }
        self.show_selected();
        self.list.set_focus();
    }

    fn select_index(&self, i: usize) {
        let count = self.shown.borrow().len();
        if count == 0 {
            return;
        }
        winsys::select_only(self.list_handle(), i.min(count - 1));
        self.show_selected();
        self.list.set_focus();
    }

    fn select_last(&self) {
        let count = self.shown.borrow().len();
        self.select_index(count.saturating_sub(1));
    }

    /// The newest or the oldest entry, wherever the chosen order puts it.
    fn select_newest(&self, newest: bool) {
        if newest == self.settings.borrow().oldest_first {
            self.select_last();
        } else {
            self.select_index(0);
        }
    }

    /// Control Page Down goes to the month below in the list, Control Page Up the one above.
    fn jump_month_down(&self, down: bool) {
        let oldest = self.settings.borrow().oldest_first;
        self.jump_month(if down != oldest { -1 } else { 1 });
    }

    /// View menu: newest or oldest entries first, in the list and in lists like On this day.
    fn set_order(&self, oldest_first: bool) {
        let current = self.selected_id();
        {
            let mut s = self.settings.borrow_mut();
            s.oldest_first = oldest_first;
            storage::save_settings(&s);
        }
        self.build_menu();
        self.refill(current.as_deref());
        say(if oldest_first { "Oldest entries first." } else { "Newest entries first." });
    }

    /// Entries for lists like On this day, in the chosen order.
    fn ordered(&self, mut list: Vec<Entry>) -> Vec<String> {
        list.sort_by(|a, b| b.when.cmp(&a.when).then(b.created.cmp(&a.created)));
        if self.settings.borrow().oldest_first {
            list.reverse();
        }
        list.into_iter().map(|e| e.id).collect()
    }

    /// The entry an ID names, with what's needed to talk about it.
    fn entry(&self, id: &str) -> Option<Entry> {
        self.journal.borrow().entries.iter().find(|e| e.id == id).cloned()
    }

    fn jump_month(&self, direction: i32) {
        let Some(cur) = self.selected_id().and_then(|id| self.entry(&id)) else { return };
        let j = self.journal.borrow();
        let shown: Vec<&Entry> = j.newest();
        let in_list: Vec<&Entry> = j.in_order(self.settings.borrow().oldest_first);
        let month = NaiveDate::from_ymd_opt(cur.when.year(), cur.when.month(), 1).expect("valid").and_hms_opt(0, 0, 0).expect("valid");
        let next_month = if cur.when.month() == 12 {
            NaiveDate::from_ymd_opt(cur.when.year() + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(cur.when.year(), cur.when.month() + 1, 1)
        }
        .expect("valid")
        .and_hms_opt(0, 0, 0)
        .expect("valid");
        let target = if direction < 0 {
            shown.iter().find(|x| x.when < month).copied()
        } else {
            shown.iter().rev().find(|x| x.when >= next_month).copied()
        };
        let Some(target) = target else {
            drop(shown);
            drop(j);
            say(if direction < 0 { "No earlier months." } else { "No later months." });
            return;
        };
        let same = |x: &&Entry| x.when.year() == target.when.year() && x.when.month() == target.when.month();
        // It lands on the month's first entry in the list, whichever way it's going.
        let target = in_list.iter().find(|x| same(x)).copied().unwrap_or(target);
        let n = shown.iter().filter(|x| same(x)).count();
        let (id, words) = (target.id.clone(), format!("{}, {}.", datetext::month_year(target.when), count(n, "entry", "entries")));
        drop(shown);
        drop(in_list);
        drop(j);
        self.select_id(&id);
        say_after(&words);
    }

    // ---- commands ----

    fn new_entry(&self, record: bool) {
        let fresh = Entry { when: datetext::to_minute(Local::now().naive_local()), ..Entry::default() };
        // A copy, so nothing holds the journal while the window is open.
        let snapshot = self.journal.borrow().clone();
        let (file, password, settings) = (self.journal_file(), self.password.borrow().clone(), self.settings.borrow().clone());
        let ctx = entry::Ctx { journal_file: &file, password: &password, settings: &settings, transcribe_first: None };
        let edited = entry::edit(&self.frame, &ctx, &snapshot, &fresh, true, record);
        edited.keep_lists(&mut self.journal.borrow_mut());
        self.keep_from_entry_window(&edited);
        let Some(e) = edited.entry else {
            if edited.lists_changed {
                self.save();
            }
            return;
        };
        let id = e.id.clone();
        self.journal.borrow_mut().entries.push(e);
        self.save();
        self.refill(Some(&id));
        self.list.set_focus();
        sounds::play(Sound::Saved);
        say("Entry saved.");
        self.offer_events(&id);
        self.look_then_think(&id);
    }

    /// What the entry window changed outside the entry: the speech model, recent emojis.
    fn keep_from_entry_window(&self, edited: &entry::Edited) {
        let mut s = self.settings.borrow_mut();
        if let Some(m) = &edited.speech_model {
            s.speech_model = Some(m.clone());
        }
        s.recent_emoji = emoji::recent();
        storage::save_settings(&s);
    }

    fn edit_selected(&self) {
        let Some(id) = self.selected_id() else { return };
        let Some(current) = self.entry(&id) else { return };
        let snapshot = self.journal.borrow().clone();
        let (file, password, settings) = (self.journal_file(), self.password.borrow().clone(), self.settings.borrow().clone());
        let ctx = entry::Ctx { journal_file: &file, password: &password, settings: &settings, transcribe_first: None };
        let edited = entry::edit(&self.frame, &ctx, &snapshot, &current, false, false);
        edited.keep_lists(&mut self.journal.borrow_mut());
        self.keep_from_entry_window(&edited);
        let Some(e) = edited.entry else {
            // Only new list choices or words to change: saved here. With an entry, it's one save below.
            if edited.lists_changed {
                self.save();
            }
            self.list.set_focus();
            return;
        };
        if let Some(slot) = self.journal.borrow_mut().entries.iter_mut().find(|x| x.id == id) {
            // The entry window doesn't change the conversation, and Fido may have added to it meanwhile.
            let mut e = e;
            e.fido_notes = std::mem::take(&mut slot.fido_notes);
            *slot = e;
        }
        self.save();
        self.refill(Some(&id));
        self.list.set_focus();
        sounds::play(Sound::Saved);
        say("Entry saved.");
        self.offer_events(&id);
        self.look_then_think(&id);
    }

    /// Delete: the chosen entries (or the one the list is on), after asking once.
    fn delete_selected(&self) {
        let ids = self.chosen_ids();
        let mut whens: Vec<NaiveDateTime> = ids.iter().filter_map(|id| self.entry(id)).map(|e| e.when).collect();
        if whens.is_empty() {
            return;
        }
        whens.sort();
        let question = if whens.len() == 1 {
            format!("Delete the entry from {}? A copy stays in your backups.", datetext::date_and_time(whens[0]))
        } else {
            let (first, last) = (whens[0].date(), whens[whens.len() - 1].date());
            let same_year = first.year() == last.year() && first.year() == Local::now().year();
            let day = |d: NaiveDate| if same_year { d.format("%B %-d").to_string() } else { d.format("%B %-d, %Y").to_string() };
            let span = if first == last { format!("all from {}", day(first)) } else { format!("from {} to {}", day(first), day(last)) };
            format!("Delete these {}, {span}? Copies stay in your backups.", count(whens.len(), "entry", "entries"))
        };
        if !crate::dialogs::yes_no(&self.frame, question) {
            return;
        }
        let i = winsys::selected(self.list_handle()).into_iter().min().or_else(|| winsys::caret(self.list_handle())).unwrap_or(0);
        self.journal.borrow_mut().entries.retain(|x| !ids.contains(&x.id));
        self.save();
        self.refill(None);
        self.select_index(i);
        sounds::play(Sound::Saved);
        say(&if ids.len() == 1 { "Entry deleted.".to_owned() } else { format!("{} deleted.", count(ids.len(), "entry", "entries")) });
    }

    fn add_quote(&self) {
        let mut j = self.journal.borrow().clone();
        if quotes::new_quote(&self.frame, &mut j).is_some() {
            *self.journal.borrow_mut() = j;
            self.save();
        }
    }

    fn attach_quote(&self) {
        let Some(id) = self.selected_id() else {
            say("Choose an entry first.");
            return;
        };
        let mut j = self.journal.borrow().clone();
        let Some(quote) = quotes::choose_quote(&self.frame, &mut j) else { return };
        if let Some(e) = j.entries.iter_mut().find(|e| e.id == id) {
            if e.quote_ids.contains(&quote) {
                say("That quote is already on this entry.");
            } else {
                e.quote_ids.push(quote);
                say("Quote attached.");
            }
        }
        *self.journal.borrow_mut() = j;
        self.save();
        self.refill(Some(&id));
    }

    fn view_quotes(&self) {
        let mut j = self.journal.borrow().clone();
        let file = self.journal_file();
        let password = self.password.borrow().clone();
        let save = |j: &Journal| {
            if let Err(e) = storage::save(j, &file, &password) {
                problem(&self.frame, &format!("Fido couldn't save your journal: {e}"));
            }
        };
        let go_to = quotes::quotes_window(&self.frame, &mut j, &save);
        *self.journal.borrow_mut() = j;
        let current = self.selected_id();
        self.refill(current.as_deref());
        if let Some(id) = go_to
            && let Some(e) = self.entry(&id)
        {
            self.select_id(&id);
            say_after(&datetext::date_and_time(e.when));
        }
    }

    fn choose_from(&self, title: &str, ids: Option<Vec<String>>) {
        let j = self.journal.borrow().clone();
        let given = ids.map(|ids| ids.iter().filter_map(|id| j.entries.iter().find(|e| &e.id == id)).collect());
        if let Some(id) = dialogs::entry_list(&self.frame, &j, title, given) {
            self.select_id(&id);
        }
    }

    fn find(&self) {
        self.choose_from("Find words", None);
    }

    fn on_this_day(&self) {
        let today = Local::now().date_naive();
        let hits: Vec<Entry> = self
            .journal
            .borrow()
            .entries
            .iter()
            .filter(|e| e.when.year() != today.year() && fido_core::datetext::same_day_of_year(e.when.date(), today))
            .cloned()
            .collect();
        let title = format!("On this day: {}", datetext::month_day(today.month(), today.day()));
        let ids = self.ordered(hits);
        self.choose_from(&title, Some(ids));
    }

    fn missing_times(&self) {
        let mut hits: Vec<Entry> = self.journal.borrow().entries.iter().filter(|e| e.time_guessed).cloned().collect();
        hits.sort_by_key(|e| e.when);
        let before = self.selected_id();
        self.choose_from("Entries missing a time", Some(hits.into_iter().map(|e| e.id).collect()));
        if self.selected_id() != before {
            self.edit_selected();
        }
    }

    fn go_to_date(&self) {
        let Some(typed) = wx_utils::prompt_text(
            &self.frame,
            "Type a date any way you like: July 4, 2019, or 7/4/2019, or yesterday. If you don't remember everything, July 4 shows that day in every year, July 2019 goes to that month, and 2019 goes to that year.",
            "Go to a date",
        ) else {
            return;
        };
        self.go_to_typed(&typed);
    }

    fn go_to_typed(&self, typed: &str) {
        if self.shown.borrow().is_empty() {
            say("There are no entries yet.");
            return;
        }
        let first_of = |y: i32, m: u32| NaiveDate::from_ymd_opt(y, m, 1).expect("valid").and_hms_opt(0, 0, 0).expect("valid");
        let month_after = |y: i32, m: u32| if m == 12 { first_of(y + 1, 1) } else { first_of(y, m + 1) };
        match datetext::try_partial(typed) {
            Partial::MonthDay(m, d) => {
                let mut on_day: Vec<Entry> =
                    self.journal.borrow().entries.iter().filter(|e| e.when.month() == m && e.when.day() == d).cloned().collect();
                on_day.sort_by(|a, b| b.when.cmp(&a.when));
                let name = datetext::month_day(m, d);
                if on_day.is_empty() {
                    say(&format!("No entries on {name} in any year."));
                    return;
                }
                if on_day.iter().all(|e| e.when.year() == on_day[0].when.year()) {
                    self.go_to(on_day[0].when.date());
                    return;
                }
                let ids = self.ordered(on_day);
                self.choose_from(&format!("Entries on {name}, every year"), Some(ids));
            }
            Partial::MonthYear(m, y) => self.go_to_range(first_of(y, m), month_after(y, m), &datetext::month_year(first_of(y, m))),
            Partial::Month(m) => {
                let latest = self.journal.borrow().newest().into_iter().find(|e| e.when.month() == m).map(|e| e.when.year());
                let Some(y) = latest else {
                    say(&format!("No entries in {} in any year.", datetext::month_name(m)));
                    return;
                };
                self.go_to_range(first_of(y, m), month_after(y, m), &datetext::month_year(first_of(y, m)));
                say_after(&format!("That's the most recent {}. Type a year too for another.", datetext::month_name(m)));
            }
            Partial::Year(y) => self.go_to_range(first_of(y, 1), first_of(y + 1, 1), &y.to_string()),
            Partial::None => match datetext::try_date(typed, Local::now().date_naive()) {
                Some(day) => self.go_to(day),
                None => say("Fido couldn't read that date. Try something like July 4, 2019, or just July 4."),
            },
        }
    }

    /// Goes to the first entry in a stretch of time, or the nearest one if it has none.
    fn go_to_range(&self, from: chrono::NaiveDateTime, to: chrono::NaiveDateTime, name: &str) {
        let j = self.journal.borrow();
        let newest = j.newest();
        let inside: Vec<&Entry> = newest.iter().filter(|x| x.when >= from && x.when < to).copied().collect();
        let (id, words) = if let Some(first) = inside.last() {
            (first.id.clone(), format!("{name}: {}. This is the first one.", count(inside.len(), "entry", "entries")))
        } else {
            let nearest = newest.iter().min_by_key(|x| (x.when - from).num_days().abs()).expect("not empty");
            (nearest.id.clone(), format!("No entries in {name}. The nearest is {}.", datetext::date(nearest.when)))
        };
        drop(inside);
        drop(newest);
        drop(j);
        self.select_id(&id);
        say_after(&words);
    }

    fn go_to(&self, day: NaiveDate) {
        let j = self.journal.borrow();
        let newest = j.newest();
        let on_day: Vec<&Entry> = newest.iter().filter(|x| x.when.date() == day).copied().collect();
        let (id, words) = if let Some(first) = on_day.last() {
            (first.id.clone(), format!("{}: {}.", datetext::date_only(day), count(on_day.len(), "entry", "entries")))
        } else {
            let nearest = newest.iter().min_by_key(|x| (x.when.date() - day).num_days().abs()).expect("not empty");
            (nearest.id.clone(), format!("No entries on {}. The nearest is {}.", datetext::date_only(day), datetext::date(nearest.when)))
        };
        drop(on_day);
        drop(newest);
        drop(j);
        self.select_id(&id);
        say_after(&words);
    }

    fn open_settings(&self) {
        let mut s = self.settings.borrow().clone();
        let has_password = !self.password.borrow().is_empty();
        let was_summarizing = s.daily_summary_on;
        let Some(change) = settings::show(&self.frame, &mut s, has_password) else { return };
        // Turned on again: summaries start from today, not from a backlog of the days it was off.
        if s.daily_summary_on && !was_summarizing {
            s.daily_summary_done = Local::now().date_naive().pred_opt().expect("valid").format("%Y-%m-%d").to_string();
        }
        speech::set_say_as(&s.say_as);
        sounds::set_off(s.sounds_off);
        voice::set(s.fido_voice_name.as_deref().unwrap_or(""));
        self.cal.settings_changed(&s);
        storage::save_settings(&s);
        *self.settings.borrow_mut() = s;
        let new_password = match change {
            settings::PasswordChange::None => {
                say("Settings saved.");
                return;
            }
            settings::PasswordChange::Remove => String::new(),
            settings::PasswordChange::Set(p) => p,
        };
        let old = self.password.borrow().clone();
        let file = self.journal_file();
        let relocked = fido_core::media::relock(&file, &mut self.journal.borrow_mut(), &old, &new_password);
        if let Err(e) = relocked {
            problem(&self.frame, &format!("Fido couldn't change the password on every attachment: {e}. The password wasn't changed."));
            let _ = fido_core::media::relock(&file, &mut self.journal.borrow_mut(), &new_password, &old);
            return;
        }
        *self.password.borrow_mut() = new_password;
        self.save();
        say(if self.password.borrow().is_empty() { "Your journal no longer has a password." } else { "Your journal's password is set." });
    }

    // ---- Fido's thoughts ----

    fn think_selected(&self) {
        match self.selected_id() {
            Some(id) => self.think(&id, true),
            None => say("Select an entry first."),
        }
    }

    /// Fido's thoughts on an entry, from his brain on this computer. Asked: he always answers.
    /// Not asked (after saving): he speaks up only when an earlier entry matches well, and only
    /// if that's turned on and his brain is here.
    fn think(&self, id: &str, asked: bool) {
        let Some(entry) = self.entry(id) else { return };
        if thoughts::is_to_fido(&entry) {
            return;
        }
        let thread = view::thread(&entry);
        let last = thread.last().copied().cloned();
        drop(thread);
        let replying = last.as_ref().is_some_and(|n| n.from_user);
        if thoughts::is_fidos(&entry) && !(asked && replying) {
            if asked {
                say("That's Fido's own entry. To answer it, press Control Shift F.");
            }
            return;
        }
        let (mut setting, offer_off, look_up_off) = {
            let s = self.settings.borrow();
            (s.brain_model.clone().unwrap_or_else(|| brain::AUTO.into()), s.thoughts_offer_off, s.look_up_off)
        };
        let ask_text = if replying { last.as_ref().map(|n| n.text.clone()).unwrap_or_default() } else { entry.text.clone() };
        // "When did I last...?" asked of Fido is answered from the journal itself: no brain, no web, and right away.
        static FIDO: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::RegexBuilder::new(r"\bfido\b").case_insensitive(true).build().expect("valid"));
        if (replying || FIDO.is_match(&ask_text))
            && (replying || asked || !entry.fido_notes.iter().any(|n| !n.from_user))
            && let Some(q) = whenask::find(&ask_text)
        {
            let text = whenask::ask(&self.journal.borrow(), &q, Local::now().naive_local(), Some(id)).text;
            self.add_thought(id, FidoNote { text: format!("{text} Control Shift W lists every entry about it."), ..FidoNote::default() }, true);
            return;
        }
        // Something you asked Fido outright to look up is always answered, even in a short entry,
        // and even if his thoughts after saving are off.
        let requests = if look_up_off { Vec::new() } else { thoughts::requests(&ask_text) };
        let asked = asked || (!requests.is_empty() && brain::ready(&setting));
        // Links in the entry are read when Fido thinks about it, after you save or when you ask (in a reply,
        // a link you give, or the entry's when you ask about it), so he can talk about the page. Not when
        // looking things up is off in Settings.
        static ABOUT_LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::RegexBuilder::new(r"\b(link|links|video|page|article|site|website|post|listing|product|recipe|story)\b").case_insensitive(true).build().expect("valid")
        });
        let links: Vec<String> = if look_up_off {
            Vec::new()
        } else {
            let mut l = fido_core::connect::links_in(&ask_text);
            if l.is_empty() && (!replying || ABOUT_LINK.is_match(&ask_text)) {
                l = fido_core::connect::links_in(&entry.text);
            }
            l.truncate(2);
            l
        };
        // He doesn't add a second thought on his own while his last one hasn't been answered.
        if !asked && (last.is_some() && !replying || offer_off || !brain::ready(&setting) || entry.text.chars().count() < 60 && links.is_empty()) {
            return;
        }
        if self.thinking.get() {
            if asked {
                say("Fido is still thinking about another entry.");
            }
            return;
        }
        if asked {
            let Some(ready) = fido::ensure(&self.frame, &setting) else { return };
            if ready != setting {
                self.settings.borrow_mut().brain_model = Some(ready.clone());
                storage::save_settings(&self.settings.borrow());
                setting = ready;
            }
            if let Some(welcome) = thoughts::welcome(&entry) {
                self.add_thought(id, welcome, true);
                return;
            }
            if !self.settings.borrow().opinion_notice_shown {
                self.settings.borrow_mut().opinion_notice_shown = true;
                storage::save_settings(&self.settings.borrow());
                dialogs::reading(&self.frame, "About Fido's opinions", OPINION_NOTICE);
            }
        }
        let now = Local::now().naive_local();
        let (related, known, recent) = {
            let j = self.journal.borrow();
            let related = thoughts::relevant(&j, &entry, 6);
            if !asked && links.is_empty() && !thoughts::worth_offering(&related, &requests) {
                return;
            }
            let scored: Vec<(Entry, f64)> = related.iter().map(|r| (r.entry.clone(), r.score)).collect();
            (scored, thoughts::known(&j, now), thoughts::recent(&j, &entry, now, 8))
        };
        let name = self.settings.borrow().your_name.clone().unwrap_or_default();
        let sites = fido_core::lookup::parse_sites(&self.settings.borrow().search_sites).into_iter().take(3).collect::<Vec<_>>();
        let job = if !requests.is_empty() { brain::Job::LookUp } else if replying { brain::Job::Reply } else { brain::Job::Thought };
        let model = brain::pick(&setting, job, &ask_text).to_owned();
        self.thinking.set(true);
        // A thought goes first: Fido's reading in the background waits.
        self.pause_background();
        if asked {
            say(if !requests.is_empty() {
                "Fido is looking it up. This can take a little while."
            } else if !links.is_empty() {
                "Fido is reading the link. This can take a little while."
            } else {
                "Fido is thinking. This can take a little while."
            });
        }
        let (tx, rx) = mpsc::channel();
        *self.thoughts.borrow_mut() = Some(rx);
        let id = id.to_owned();
        std::thread::spawn(move || {
            let mut lookups: Vec<fido_core::lookup::Lookup> = links.iter().map(|l| lookups::link(l)).collect();
            if !requests.is_empty() {
                lookups.extend(lookups::run(&requests, &ask_text, &sites));
            }
            // A Bible verse is read out as it is: no waiting for the brain.
            let result = match fido_core::lookup::direct_answer(&lookups) {
                Some(note) => Ok(note),
                None => {
                    let related: Vec<thoughts::Related> = related.iter().map(|(e, s)| thoughts::Related { entry: e, score: *s }).collect();
                    let messages = thoughts::prompt(&entry, &related, &lookups, now, &known, &recent, &name);
                    let found = lookups.iter().any(|l| l.extract.is_some());
                    let cancel = Arc::new(AtomicBool::new(false));
                    brain::ask(&model, &messages, if found { 220 } else { 320 }, &cancel).map(|(reply, fell_back)| {
                        let mut note = thoughts::note(&reply, &lookups);
                        if fell_back && !note.text.is_empty() {
                            note.text.push_str(" (The Smarter brain couldn't start, so the Quicker brain answered.)");
                        }
                        note
                    })
                }
            };
            let _ = tx.send(Thought { entry: id, asked, result });
        });
    }

    /// Whether one of Fido's windows (an entry, Settings, a question) is open over the main one.
    /// Those work on a copy of the journal, so Fido's answer waits until they close.
    #[cfg(windows)]
    fn window_open(&self) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetLastActivePopup, IsWindowVisible};
        let me = self.frame.get_handle();
        // SAFETY: both only look at windows.
        unsafe {
            let popup = GetLastActivePopup(me as _);
            !popup.is_null() && popup != me as _ && IsWindowVisible(popup) != 0
        }
    }

    #[cfg(not(windows))]
    fn window_open(&self) -> bool {
        false
    }

    /// Picks up Fido's answer when his brain has finished.
    fn take_thoughts(&self) {
        if self.thoughts.borrow().is_none() || self.window_open() {
            return;
        }
        let done = self.thoughts.borrow().as_ref().and_then(|rx| match rx.try_recv() {
            Ok(t) => Some(Some(t)),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        });
        let Some(done) = done else { return };
        *self.thoughts.borrow_mut() = None;
        self.thinking.set(false);
        let Some(t) = done else { return };
        match t.result {
            Err(e) => {
                if t.asked {
                    problem(&self.frame, &e);
                }
            }
            Ok(note) if note.text.is_empty() => {
                if t.asked {
                    say("Fido didn't have anything to say.");
                }
            }
            Ok(note) => self.add_thought(&t.entry, note, t.asked),
        }
    }

    fn add_thought(&self, id: &str, mut note: FidoNote, asked: bool) {
        note.when = datetext::to_minute(Local::now().naive_local());
        note.from_user = false;
        let when = {
            let mut j = self.journal.borrow_mut();
            let Some(e) = j.entries.iter_mut().find(|e| e.id == id) else { return };
            e.fido_notes.push(note.clone());
            e.when
        };
        self.save();
        let current = self.selected_id();
        self.refill(current.as_deref());
        sounds::play(Sound::Words);
        let opening = if asked { "Fido says: ".to_owned() } else { format!("Fido has a thought about your entry from {}: ", datetext::date_and_time(when)) };
        voice::say(&format!("{opening}{} It's in the entry, under Fido's thoughts. Control Shift F replies.", thoughts::spoken(&note)));
    }

    /// Control Shift F: your reply goes into the conversation under the selected entry (or under
    /// Fido's entry about you, when he hasn't said anything about this one), and Fido answers it.
    fn reply_to_fido(&self) {
        let Some(id) = self.selected_id() else {
            say("Select an entry first.");
            return;
        };
        let Some(entry) = self.entry(&id) else { return };
        let mut target = id.clone();
        if !thoughts::is_fidos(&entry) && !entry.fido_notes.iter().any(|n| !n.from_user) {
            let fidos = self.journal.borrow().entries.iter().filter(|e| thoughts::is_learned(e)).max_by_key(|e| e.when).map(|e| e.id.clone());
            if let Some(f) = fidos {
                target = f;
                say("Fido hasn't said anything about this entry, so your reply goes under Fido's entry about you.");
            }
        }
        let mut dict = self.journal.borrow().dictionary.clone();
        let reply = fido::reply_dialog(&self.frame, "Reply to Fido", "", &mut dict);
        self.journal.borrow_mut().dictionary = dict;
        let Some(text) = reply else {
            self.save();
            return;
        };
        {
            let mut j = self.journal.borrow_mut();
            if let Some(e) = j.entries.iter_mut().find(|e| e.id == target) {
                e.fido_notes.push(FidoNote { when: datetext::to_minute(Local::now().naive_local()), text, from_user: true, ..FidoNote::default() });
            }
            if let Some(l) = j.learning.as_mut().filter(|l| l.summary.is_some()) {
                l.stale = true;
            }
        }
        self.save();
        self.refill(Some(&id));
        sounds::play(Sound::Saved);
        if !brain::ready(&self.settings.borrow().brain_model.clone().unwrap_or_else(|| brain::AUTO.into())) {
            say("Reply saved. Fido will use what you said. His brain isn't set up yet, so he can't answer.");
            return;
        }
        say_after("Reply saved.");
        self.think(&target, true);
    }

    /// The conversation under the selected entry: read it, change your replies, delete messages.
    fn conversation(&self) {
        let Some(id) = self.selected_id() else {
            say("Select an entry first.");
            return;
        };
        let Some(entry) = self.entry(&id) else { return };
        if entry.fido_notes.is_empty() {
            say("Nothing has been said under this entry yet. Control T asks Fido what he thinks.");
            return;
        }
        let dict = self.journal.borrow().dictionary.clone();
        let Some(changed) = fido::conversation(&self.frame, &entry.fido_notes, &dict) else {
            self.list.set_focus();
            return;
        };
        {
            let mut j = self.journal.borrow_mut();
            j.dictionary = changed.dictionary;
            if let Some(e) = j.entries.iter_mut().find(|e| e.id == id) {
                e.fido_notes = changed.notes;
            }
            if let Some(l) = j.learning.as_mut().filter(|l| l.summary.is_some()) {
                l.stale = true;
            }
        }
        self.save();
        self.refill(Some(&id));
        self.list.set_focus();
        if changed.answer_again && dialogs::yes_no(&self.frame, "Should Fido answer your changed reply now?") {
            self.think(&id, true);
        }
    }

    // ---- attachments ----

    /// Control P: one attachment opens (or plays) straight away; several open the attachments window.
    fn open_attachments(&self) {
        let Some(id) = self.selected_id() else { return };
        let Some(e) = self.entry(&id) else { return };
        if audio::playing() {
            audio::stop_playing();
            say("Stopped.");
            return;
        }
        if e.attachments.is_empty() {
            say("This entry has no attachments. Control Shift D adds some.");
            return;
        }
        let file = self.journal_file();
        let password = self.password.borrow().clone();
        if e.attachments.len() == 1 {
            attachments::open(&self.frame, &attachments::Item::from_saved(&e.attachments[0]), &file, &password);
            return;
        }
        self.attachments_window(&id, false);
    }

    /// Control Shift D: add files to the entry the list is on.
    fn add_files(&self) {
        match self.selected_id() {
            Some(id) => self.attachments_window(&id, true),
            None => say("Choose an entry first."),
        }
    }

    fn attachments_window(&self, id: &str, add_now: bool) {
        let Some(e) = self.entry(id) else { return };
        let file = self.journal_file();
        let password = self.password.borrow().clone();
        let mut items: Vec<attachments::Item> = e.attachments.iter().map(attachments::Item::from_saved).collect();
        let mut removed = Vec::new();
        if attachments::window(&self.frame, "Attachments", &mut items, &mut removed, &file, &password, add_now) {
            let kept = attachments::keep(&self.frame, &items, &removed, &file, &password, false);
            if let Some(slot) = self.journal.borrow_mut().entries.iter_mut().find(|x| x.id == id) {
                slot.attachments = kept;
                slot.changed = Local::now().naive_local();
            }
            self.save();
            self.refill(Some(id));
            sounds::play(Sound::Saved);
            self.look_at_new(id);
        }
        self.list.set_focus();
    }

    // ---- the calendar ----

    fn new_event(&self) {
        if let Some(Some(e)) = calendar::event_dialog(&self.frame, &calendar::new_event_template(), true, self.cal.morning.get()) {
            let said = format!("Event saved: {}, {}.", e.title, e.when_text(e.start));
            self.cal.add(&self.frame, e);
            say(&said);
            self.offer_start_with_windows();
        }
        self.list.set_focus();
    }

    fn new_reminder(&self) {
        if calendar::new_reminder(&self.frame, &self.cal) {
            self.offer_start_with_windows();
        }
        self.list.set_focus();
    }

    fn open_calendar(&self) {
        let before = self.cal.data.borrow().events.len();
        let exists = |id: &str| self.journal.borrow().entries.iter().any(|e| e.id == id);
        let go = calendar::calendar_window(&self.frame, &self.cal, &exists);
        if self.cal.data.borrow().events.len() > before {
            self.offer_start_with_windows();
        }
        match go {
            Some(id) => {
                self.select_id(&id);
                if let Some(e) = self.entry(&id) {
                    say_after(&datetext::date_and_time(e.when));
                }
            }
            None => self.list.set_focus(),
        }
    }

    fn open_reminders(&self) {
        let before = self.cal.data.borrow().events.len();
        calendar::reminders_window(&self.frame, &self.cal);
        if self.cal.data.borrow().events.len() > before {
            self.offer_start_with_windows();
        }
        self.list.set_focus();
    }

    /// After an entry is saved: plans in it can go on the calendar.
    fn offer_events(&self, id: &str) {
        if self.settings.borrow().events_from_entries_off {
            return;
        }
        let Some(e) = self.entry(id) else { return };
        let before = self.cal.data.borrow().events.len();
        calendar::offer_events(&self.frame, &self.cal, id, &e.text, e.when);
        if self.cal.data.borrow().events.len() > before {
            self.offer_start_with_windows();
        }
    }

    /// The first time something goes on the calendar: reminders need Fido running.
    fn offer_start_with_windows(&self) {
        if self.settings.borrow().start_with_windows_asked {
            return;
        }
        self.settings.borrow_mut().start_with_windows_asked = true;
        storage::save_settings(&self.settings.borrow());
        if winsys::starts_with_windows(STARTUP_NAME) {
            return;
        }
        if dialogs::yes_no(
            &self.frame,
            "To remind you, Fido needs to be running. Should this Fido start when Windows starts? It opens its window, ready for your journal's password. Closing the window keeps it running in the notification area. You can change this in Settings.",
        ) && let Ok(exe) = std::env::current_exe()
        {
            winsys::set_start_with_windows(STARTUP_NAME, Some(&format!("\"{}\" /startup", exe.display())));
            if winsys::starts_with_windows("Fido")
                && dialogs::yes_no(&self.frame, "The other Fido also starts with Windows, and only one Fido can have your journal open. Stop the other Fido starting with Windows?")
            {
                winsys::set_start_with_windows("Fido", None);
            }
        }
    }

    /// Control Shift W: "When did I last...?", answered from the journal, with the entries about it.
    fn when_did_i(&self) {
        let Some(typed) = wx_utils::prompt_text(
            &self.frame,
            "Ask your journal, like: when did I last take the dog to the groomer? Or: how many times have I baked bread?",
            "When did I...?",
        ) else {
            return;
        };
        let q = whenask::find(&typed)
            .or_else(|| whenask::find(&format!("when did I {typed}")))
            .unwrap_or(whenask::Question { kind: whenask::Kind::Last, about: typed.trim().to_owned() });
        let (text, ids) = {
            let j = self.journal.borrow();
            let a = whenask::ask(&j, &q, Local::now().naive_local(), None);
            let mut ids: Vec<String> = a.found.iter().map(|e| e.id.clone()).collect();
            ids.reverse();
            (a.text, ids)
        };
        say(&text);
        if !ids.is_empty() {
            self.choose_from("Entries about it, newest first", Some(ids));
        }
    }

    /// Control Shift O: the entry joins the conversation under another entry, as your reply or Fido's thought.
    fn move_entry(&self) {
        let Some(id) = self.selected_id() else { return };
        let Some(src) = self.entry(&id) else { return };
        let why = if thoughts::is_fidos(&src) {
            Some("That's Fido's own entry, so it can't be moved into a conversation.")
        } else if src.text.trim().is_empty() {
            Some("That entry has no words to move.")
        } else if !src.attachments.is_empty() {
            Some("That entry has an attachment, and a conversation can't hold attachments, so moving it would lose them. Take the attachment off first, or leave it as it is.")
        } else if !src.quote_ids.is_empty() {
            Some("That entry has a quote attached, and a conversation can't hold quotes. Take the quote off first, or leave it as it is.")
        } else {
            None
        };
        if let Some(w) = why {
            problem(&self.frame, w);
            return;
        }
        let fidos = self.journal.borrow().entries.iter().filter(|e| thoughts::is_learned(e)).max_by_key(|e| e.when).map(|e| e.id.clone());
        let target = match &fidos {
            Some(f) => {
                let c = dialogs::choose(&self.frame, "Move into a conversation", "Which entry's conversation should this entry &join?", &["Fido's entry about you".to_owned(), "Another entry (search for it)".to_owned()]);
                match c {
                    Some(0) => Some(f.clone()),
                    Some(1) => dialogs::entry_list(&self.frame, &self.journal.borrow(), "Find the entry to move it under", None),
                    _ => None,
                }
            }
            None => dialogs::entry_list(&self.frame, &self.journal.borrow(), "Find the entry to move it under", None),
        };
        let Some(target) = target else { return };
        if target == id {
            problem(&self.frame, "An entry can't be moved into itself.");
            return;
        }
        let Some(who) = dialogs::choose(&self.frame, "Whose words are these?", "Is this entry something you said, or something Fido said?", &["My reply".to_owned(), "Fido's thought".to_owned()]) else { return };
        let mut left = Vec::new();
        if !src.feeling.is_empty() {
            left.push("how you were feeling");
        }
        if !src.doing_text().is_empty() {
            left.push("what you were doing");
        }
        if !src.music.is_empty() {
            left.push("the music");
        }
        if !src.tags.is_empty() {
            left.push("the tags");
        }
        if !src.weather.is_empty() {
            left.push("the weather");
        }
        let preview: String = src.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview = if preview.chars().count() > 100 { format!("{}...", preview.chars().take(100).collect::<String>()) } else { preview };
        let target_when = self.entry(&target).map(|e| e.when).unwrap_or(src.when);
        if !dialogs::yes_no(
            &self.frame,
            format!(
                "Move the entry from {} (\"{preview}\") into the conversation under the entry from {}? It will show there as {}, with its own date and time, and the entry itself goes away.{} Your journal is backed up first.",
                datetext::date_and_time(src.when),
                datetext::date_and_time(target_when),
                if who == 0 { "your reply" } else { "Fido's thoughts" },
                if left.is_empty() { String::new() } else { format!(" The details that don't come along: {}.", left.join(", ")) }
            ),
        ) {
            return;
        }
        self.back_up(false);
        {
            let mut j = self.journal.borrow_mut();
            if let Some(t) = j.entries.iter_mut().find(|e| e.id == target) {
                t.fido_notes.push(FidoNote { when: src.when, text: src.text.trim().to_owned(), from_user: who == 0, ..FidoNote::default() });
                t.fido_notes.extend(src.fido_notes.iter().cloned());
            }
            j.entries.retain(|e| e.id != id);
            if who == 0
                && let Some(l) = j.learning.as_mut().filter(|l| l.summary.is_some())
            {
                l.stale = true;
            }
        }
        self.save();
        self.refill(Some(&target));
        sounds::play(Sound::Saved);
        say(&format!("Moved into the conversation under the entry from {}.", datetext::date_and_time(target_when)));
    }

    fn remove_last_message(&self) {
        let Some(id) = self.selected_id() else { return };
        let Some(entry) = self.entry(&id) else { return };
        let Some(last) = view::thread(&entry).last().copied().cloned() else {
            say("Nothing has been said under this entry.");
            return;
        };
        if !dialogs::yes_no(&self.frame, format!("Remove the last message in this entry's conversation?\r\n\r\n{}:\r\n{}", view::heading(&last), view::note_text(&last))) {
            return;
        }
        if let Some(e) = self.journal.borrow_mut().entries.iter_mut().find(|e| e.id == id)
            && let Some(i) = e.fido_notes.iter().position(|n| n.when == last.when && n.text == last.text && n.from_user == last.from_user)
        {
            e.fido_notes.remove(i);
        }
        self.save();
        self.refill(Some(&id));
        say("Removed.");
    }

    fn show_shortcuts(&self) {
        let mut lines = vec!["Keyboard shortcuts".to_owned(), String::new()];
        for menu in MENUS {
            lines.push(format!("{} menu:", menu.replace('&', "")));
            for c in COMMANDS.iter().filter(|c| c.menu == menu && !c.keys.is_empty()) {
                lines.push(format!("  {}: {}", c.name.replace('&', ""), c.keys.replace("PgDn", "Page Down").replace("PgUp", "Page Up")));
            }
            lines.push(String::new());
        }
        lines.extend(
            [
                "In the list of entries:",
                "  Open an entry: Enter",
                "  Delete an entry: Delete",
                "  Top of the list: Ctrl+Home. Bottom of the list: Ctrl+End",
                "  Newest or oldest entries first: View menu",
                "  Read the whole entry: Tab to the entry text",
                "",
                "While writing an entry:",
                "  Save: Ctrl+S or Ctrl+Enter",
                "  Go to a field: Ctrl+1 date, Ctrl+2 time, Ctrl+3 what you're doing, Ctrl+4 how you're feeling,",
                "    Ctrl+5 listening to, Ctrl+6 tags, Ctrl+7 weather, Ctrl+8 the entry itself,",
                "    Ctrl+9 Fido's thoughts and your replies under the entry",
                "  Check the spelling: F7",
                "  Close without saving: Escape (Fido asks first if anything changed)",
                "",
                "In your conversation with Fido (Ctrl+Shift+C):",
                "  Change one of your replies: Enter. Delete a message: Delete",
                "  While writing a reply: Ctrl+S or Ctrl+Enter saves, F7 checks the spelling",
            ]
            .map(String::from),
        );
        dialogs::reading(&self.frame, "Keyboard shortcuts", &lines.join("\r\n"));
    }

    fn about(&self) {
        dialogs::info(
            &self.frame,
            format!("Fido {}\r\nYour secrets are safe with me.\r\n\r\nFido is Latin for \"I trust.\"", updates::shown(VERSION)),
        );
    }
}
