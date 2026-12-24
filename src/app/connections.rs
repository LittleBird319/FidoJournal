//! Bringing entries in from Mastodon (bookmarks and favorites), Telegram (Fido's own bot) and
//! email (a Gmail address just for Fido). Sign-in details are kept locked to this Windows account,
//! the same way the C# Fido keeps them, so connections made there work here too.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use chrono::{Local, NaiveDateTime};
use fido_core::{
    connect::{self, Incoming, IncomingQueue, MailMessage},
    datetext::{self, count},
    fingerprint, media,
    model::Entry,
    storage,
};
use serde_json::Value;
use wx_utils::form::Form;
use wxdragon::prelude::*;

use crate::{
    App, attachments,
    dialogs::{self, problem, yes_no},
    entry, net,
    sounds::{self, Sound},
    speech::{say, say_after},
    winsys,
};

const GMAIL: &str = "imaps://imap.gmail.com:993/INBOX";

// ---------------- the incoming queue (Telegram), shared with the C# Fido ----------------

static QUEUE_LOCK: Mutex<()> = Mutex::new(());
const INCOMING: &[u8] = b"Fido incoming";

fn queue_file() -> PathBuf {
    storage::app_folder().join("incoming.dat")
}

fn files_folder() -> PathBuf {
    let f = storage::app_folder().join("Incoming");
    let _ = std::fs::create_dir_all(&f);
    f
}

fn load_queue() -> IncomingQueue {
    let Ok(locked) = std::fs::read(queue_file()) else { return IncomingQueue::default() };
    winsys::unlock(&locked, INCOMING)
        .and_then(|p| serde_json::from_str(String::from_utf8_lossy(&p).trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

fn save_queue(q: &IncomingQueue) {
    let Ok(json) = serde_json::to_string_pretty(q) else { return };
    let Some(locked) = winsys::lock(json.as_bytes(), INCOMING) else { return };
    let f = queue_file();
    let temp = f.with_extension("dat.saving");
    if std::fs::write(&temp, locked).is_ok() {
        let _ = std::fs::rename(&temp, &f);
    }
}

fn keep_file(data: &[u8]) -> Option<String> {
    let name = format!("{}.dat", fido_core::serde_util::new_id());
    let locked = winsys::lock(data, INCOMING)?;
    std::fs::write(files_folder().join(&name), locked).ok()?;
    Some(name)
}

fn take_file(inc: &Incoming) -> Option<PathBuf> {
    let kept = files_folder().join(inc.file.as_deref()?);
    let plain = winsys::unlock(&std::fs::read(kept).ok()?, INCOMING)?;
    let ext = inc.extension.clone().filter(|e| !e.is_empty()).unwrap_or_else(|| ".dat".into());
    let temp = std::env::temp_dir().join(format!("Fido {}{ext}", fido_core::serde_util::new_id()));
    std::fs::write(&temp, plain).ok()?;
    Some(temp)
}

fn drop_file(inc: &Incoming) {
    if let Some(f) = &inc.file {
        let _ = std::fs::remove_file(files_folder().join(f));
    }
}

// ---------------- Telegram ----------------

fn tg_send(token: &str, chat: i64, text: &str) {
    let _ = net::post_form(&connect::telegram_api(token, "sendMessage"), &[("chat_id", &chat.to_string()), ("text", text)], None);
}

fn tg_download(token: &str, file_id: &str) -> Option<Vec<u8>> {
    let url = format!("{}?file_id={}", connect::telegram_api(token, "getFile"), fido_core::lookup::escape(file_id));
    let (json, _) = net::get_with(&url, None, 30).ok()?;
    let v: Value = serde_json::from_str(&json).ok()?;
    let path = v["result"]["file_path"].as_str()?;
    net::download(&format!("https://api.telegram.org/file/bot{token}/{path}"), 20 * 1024 * 1024).ok()
}

pub enum TgEvent {
    /// The first person to write: is it the journal's owner?
    Ask { who: String, from: i64, chat: i64 },
    Arrived,
    Say(String),
}

/// Listens to Fido's Telegram bot in the background, also while the journal is locked. What
/// arrives is kept, locked to the Windows account, until the journal is open.
fn listen(token: String, owner: Arc<Mutex<(i64, i64)>>, stop: Arc<AtomicBool>, tx: Sender<TgEvent>, answers: Receiver<bool>) {
    let mut told_conflict = false;
    let sleep = |s: u64, stop: &AtomicBool| {
        for _ in 0..s * 4 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    while !stop.load(Ordering::Relaxed) {
        let offset = {
            let _g = QUEUE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
            load_queue().offset
        };
        let url = format!("{}?timeout=50&offset={offset}&allowed_updates={}", connect::telegram_api(&token, "getUpdates"), fido_core::lookup::escape("[\"message\"]"));
        let got = net::get_with(&url, None, 70);
        let updates: Vec<Value> = match got {
            Ok((json, _)) => match serde_json::from_str::<Value>(&json) {
                Ok(v) if v["ok"].as_bool() == Some(true) => v["result"].as_array().cloned().unwrap_or_default(),
                _ => {
                    sleep(30, &stop);
                    continue;
                }
            },
            Err(e) => {
                if e.contains("409") && !told_conflict {
                    told_conflict = true;
                    let _ = tx.send(TgEvent::Say("Another program is reading Fido's Telegram bot, so Fido can't. Use a bot just for Fido.".into()));
                }
                sleep(if e.contains("409") { 60 } else { 30 }, &stop);
                continue;
            }
        };
        for u in updates {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            handle(&token, &u["message"], &owner, &tx, &answers);
            let _g = QUEUE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
            let mut q = load_queue();
            q.offset = u["update_id"].as_i64().unwrap_or(q.offset) + 1;
            save_queue(&q);
        }
    }
}

fn handle(token: &str, m: &Value, owner: &Mutex<(i64, i64)>, tx: &Sender<TgEvent>, answers: &Receiver<bool>) {
    let (from, chat) = (&m["from"], &m["chat"]);
    if m.is_null() || from.is_null() || chat["type"].as_str() != Some("private") || from["is_bot"].as_bool() == Some(true) {
        return;
    }
    let (from_id, chat_id) = (from["id"].as_i64().unwrap_or(0), chat["id"].as_i64().unwrap_or(0));
    let owner_id = owner.lock().unwrap_or_else(|p| p.into_inner()).0;
    if owner_id == 0 {
        let user = from["username"].as_str().map(|u| format!(" (@{u})")).unwrap_or_default();
        let who = format!("{}{user}", from["first_name"].as_str().unwrap_or("")).trim().to_owned();
        if tx.send(TgEvent::Ask { who, from: from_id, chat: chat_id }).is_err() {
            return;
        }
        let yes = answers.recv().unwrap_or(false);
        if !yes {
            tg_send(token, chat_id, "This journal is private.");
            return;
        }
        *owner.lock().unwrap_or_else(|p| p.into_inner()) = (from_id, chat_id);
        tg_send(token, chat_id, "Hi! Anything you send me now goes into your Fido journal: words, pictures, and voice messages (those wait for you to check them). Fido can also send your reminders here.");
        if m["text"].as_str().unwrap_or("").starts_with("/start") {
            return;
        }
    } else if from_id != owner_id {
        tg_send(token, chat_id, "This journal is private.");
        return;
    }
    let Some(mut inc) = connect::telegram_incoming(m) else { return };
    if let Some(file_id) = inc.file.clone() {
        match tg_download(token, &file_id).and_then(|d| keep_file(&d)) {
            Some(kept) => inc.file = Some(kept),
            None => {
                tg_send(token, chat_id, "Fido couldn't get that file from Telegram. Try sending it again.");
                return;
            }
        }
    }
    let voice = inc.kind == "voice";
    {
        let _g = QUEUE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let mut q = load_queue();
        q.items.push(inc);
        save_queue(&q);
    }
    tg_send(token, chat_id, if voice { "Got it. It's waiting in Fido's inbox for you to check the words." } else { "Got it. \u{2713}" });
    let _ = tx.send(TgEvent::Arrived);
}

/// Sends a reminder to the owner's phone too, if that's turned on.
pub fn send_reminder(s: &storage::AppSettings, words: &str) {
    if s.telegram_reminders_off || s.telegram_chat_id == 0 {
        return;
    }
    let Some(token) = winsys::unprotect_secret(s.telegram_token.as_deref()) else { return };
    let (chat, words) = (s.telegram_chat_id, format!("\u{23F0} {words}"));
    std::thread::spawn(move || tg_send(&token, chat, &words));
}

// ---------------- the state kept by the main window ----------------

struct Listener {
    stop: Arc<AtomicBool>,
    events: Receiver<TgEvent>,
    answers: Sender<bool>,
    owner: Arc<Mutex<(i64, i64)>>,
}

enum Synced {
    Mastodon { server: String, found: Result<Vec<(Value, String)>, String>, quiet: bool },
    MastodonPictures { take: Vec<(Value, String, Vec<(String, Vec<u8>)>)>, server: String, quiet: bool },
    Email { got: Result<Vec<(String, MailMessage)>, String>, quiet: bool },
}

#[derive(Default)]
pub struct State {
    listener: RefCell<Option<Listener>>,
    rx: RefCell<Vec<Receiver<Synced>>>,
    mastodon_busy: Cell<bool>,
    email_busy: Cell<bool>,
    next_sync: Cell<Option<Instant>>,
}

fn mastodon_connected(s: &storage::AppSettings) -> bool {
    s.mastodon_server.as_deref().is_some_and(|x| !x.is_empty()) && winsys::unprotect_secret(s.mastodon_token.as_deref()).is_some()
}

fn email_connected(s: &storage::AppSettings) -> bool {
    s.email_address.as_deref().is_some_and(|x| !x.is_empty()) && winsys::unprotect_secret(s.email_password.as_deref()).is_some()
}

fn reading_box(form: &Form<Dialog>, label: &str, text: &str) -> TextCtrl {
    form.labeled_above(label, true, |p| TextCtrl::builder(p).with_value(text).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).with_size(Size::new(560, 200)).build())
}

impl App {
    /// Starts listening to Telegram (if connected), and checks Mastodon and email after the journal opens.
    pub fn connections_started(&self) {
        self.start_telegram();
    }

    pub fn connections_opened(&self) {
        self.take_incoming();
        let waiting = self.journal.borrow().inbox.len();
        if waiting > 0 {
            say_after(&format!("{} waiting to be checked. Control Shift I opens the inbox.", count(waiting, "voice message is", "voice messages are")));
        }
        self.connections.next_sync.set(Some(Instant::now() + Duration::from_secs(5)));
    }

    pub fn stop_telegram(&self) {
        if let Some(l) = self.connections.listener.borrow_mut().take() {
            l.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn start_telegram(&self) {
        self.stop_telegram();
        let (token, owner) = {
            let s = self.settings.borrow();
            (winsys::unprotect_secret(s.telegram_token.as_deref()), (s.telegram_owner_id, s.telegram_chat_id))
        };
        let Some(token) = token else { return };
        let (tx, events) = mpsc::channel();
        let (answers, answer_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let owner = Arc::new(Mutex::new(owner));
        {
            let (stop, owner) = (stop.clone(), owner.clone());
            std::thread::spawn(move || listen(token, owner, stop, tx, answer_rx));
        }
        *self.connections.listener.borrow_mut() = Some(Listener { stop, events, answers, owner });
    }

    /// Called by the clock.
    pub fn connections_tick(&self) {
        // Telegram's news.
        let mut arrived = false;
        let mut asks = Vec::new();
        if let Some(l) = self.connections.listener.borrow().as_ref() {
            for ev in l.events.try_iter() {
                match ev {
                    TgEvent::Arrived => arrived = true,
                    TgEvent::Say(s) => say_after(&s),
                    TgEvent::Ask { who, from, chat } => asks.push((who, from, chat)),
                }
            }
        }
        for (who, from, chat) in asks {
            let yes = yes_no(&self.frame, format!("A Telegram message came to Fido's bot from {who}. Is that you? Only you will be able to send things to your journal."));
            if yes {
                let mut s = self.settings.borrow_mut();
                s.telegram_owner_id = from;
                s.telegram_chat_id = chat;
                s.telegram_owner_name = Some(who);
                storage::save_settings(&s);
            }
            if let Some(l) = self.connections.listener.borrow().as_ref() {
                let _ = l.answers.send(yes);
            }
        }
        if arrived && self.unlocked.get() && !self.window_open() {
            self.take_incoming();
        }
        // Every half hour, Mastodon and email.
        if self.unlocked.get() && self.connections.next_sync.get().is_some_and(|t| Instant::now() >= t) {
            self.connections.next_sync.set(Some(Instant::now() + Duration::from_secs(30 * 60)));
            self.check_mastodon(true);
            self.check_email(true);
        }
        if self.window_open() || !self.unlocked.get() {
            return;
        }
        let mut done = Vec::new();
        self.connections.rx.borrow_mut().retain(|rx| match rx.try_recv() {
            Ok(s) => {
                done.push(s);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => false,
        });
        for s in done {
            match s {
                Synced::Mastodon { server, found, quiet } => self.mastodon_arrived(&server, found, quiet),
                Synced::MastodonPictures { take, server, quiet } => self.mastodon_add(&server, take, quiet),
                Synced::Email { got, quiet } => self.email_arrived(got, quiet),
            }
        }
    }

    /// What came in from Telegram goes into the journal: words and pictures as entries, voice to the inbox.
    pub fn take_incoming(&self) {
        if !self.unlocked.get() {
            return;
        }
        let items = {
            let _g = QUEUE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
            let mut q = load_queue();
            let items = std::mem::take(&mut q.items);
            if !items.is_empty() {
                save_queue(&q);
            }
            items
        };
        if items.is_empty() {
            return;
        }
        let (file, password) = (self.journal_file(), self.password.borrow().clone());
        let (mut entries, mut to_check) = (0, 0);
        for inc in items {
            let mut e = Entry { when: inc.when, text: inc.text.clone(), source: "telegram".into(), tags: vec!["Telegram".into()], ..Entry::default() };
            if inc.file.is_some() {
                if let Some(temp) = take_file(&inc) {
                    if let Ok(a) = media::add(&file, &password, &temp, inc.name.as_deref().unwrap_or("Attachment")) {
                        e.attachments.push(a);
                    }
                    let _ = std::fs::remove_file(temp);
                }
                drop_file(&inc);
            }
            e.fingerprint = fingerprint::of(e.when, &e.text);
            if inc.kind == "voice" {
                self.journal.borrow_mut().inbox.push(e);
                to_check += 1;
            } else {
                self.journal.borrow_mut().entries.push(e);
                entries += 1;
            }
        }
        self.save();
        let current = self.selected_id();
        self.refill(current.as_deref());
        let mut words = Vec::new();
        if entries > 0 {
            words.push(format!("{} from Telegram added", count(entries, "entry", "entries")));
        }
        if to_check > 0 {
            words.push(format!("{} waiting in the inbox, Control Shift I", count(to_check, "voice message", "voice messages")));
        }
        sounds::play(Sound::Saved);
        say_after(&format!("{}.", words.join(". ")));
    }

    /// Control Shift I: voice messages to check. One opens in the entry window, turned into words.
    pub fn open_inbox(&self) {
        loop {
            let items: Vec<String> = self
                .journal
                .borrow()
                .inbox
                .iter()
                .map(|e| {
                    format!(
                        "{}. {}{}",
                        datetext::date_and_time(e.when),
                        e.attachments.first().map_or("Message", |a| a.name.as_str()),
                        if e.text.trim().is_empty() { String::new() } else { format!(". {}", e.text) }
                    )
                })
                .collect();
            if items.is_empty() {
                say("Nothing to check.");
                return;
            }
            let dialog = Dialog::builder(&self.frame, "Inbox: to check").build();
            let form = Form::new(dialog);
            let list = form.labeled_above("&Waiting to be checked:", true, |p| ListBox::builder(p).with_size(Size::new(620, 220)).build());
            for i in &items {
                list.append(i);
            }
            list.set_selection(0, true);
            let row = BoxSizer::builder(Orientation::Horizontal).build();
            const OPEN: i32 = ID_HIGHEST + 81;
            const DEL: i32 = ID_HIGHEST + 82;
            for (id, label) in [(OPEN, "&Open"), (DEL, "&Delete")] {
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
                    match key.get_key_code() {
                        Some(WXK_RETURN | WXK_NUMPAD_ENTER) => return dialog.end_modal(OPEN),
                        Some(WXK_DELETE | WXK_NUMPAD_DELETE) => return dialog.end_modal(DEL),
                        _ => {}
                    }
                }
                event.skip(true);
            });
            list.set_focus();
            say_after(&format!("{} to check.", count(items.len(), "item", "items")));
            let action = dialog.show_modal();
            let at = list.get_selection().map_or(0, |i| i as usize);
            dialog.destroy();
            match action {
                DEL => {
                    if yes_no(&self.frame, "Delete this voice message without saving it?") {
                        let gone = self.journal.borrow_mut().inbox.remove(at);
                        for a in &gone.attachments {
                            media::delete(&self.journal_file(), a);
                        }
                        self.save();
                        say("Deleted.");
                    }
                }
                OPEN => {
                    let chosen = self.journal.borrow().inbox[at].clone();
                    let (file, password, settings) = (self.journal_file(), self.password.borrow().clone(), self.settings.borrow().clone());
                    let audio = chosen.attachments.first().and_then(|a| media::playable(&file, &password, a).ok());
                    let snapshot = self.journal.borrow().clone();
                    let ctx = entry::Ctx { journal_file: &file, password: &password, settings: &settings, transcribe_first: audio.as_ref().map(|(p, _)| p.clone()) };
                    let edited = entry::edit(&self.frame, &ctx, &snapshot, &chosen, true, false);
                    if let Some((p, true)) = &audio {
                        let _ = std::fs::remove_file(p);
                    }
                    edited.keep_lists(&mut self.journal.borrow_mut());
                    self.keep_from_entry_window(&edited);
                    let Some(e) = edited.entry else {
                        self.save();
                        return;
                    };
                    let id = e.id.clone();
                    {
                        let mut j = self.journal.borrow_mut();
                        j.inbox.retain(|x| x.id != chosen.id);
                        j.entries.push(e);
                    }
                    self.save();
                    self.refill(Some(&id));
                    sounds::play(Sound::Saved);
                    let left = self.journal.borrow().inbox.len();
                    say(&format!("Entry saved.{}", if left > 0 { format!(" {} waiting.", count(left, "more is", "more are")) } else { String::new() }));
                    self.offer_events(&id);
                    self.look_then_think(&id);
                    if left == 0 {
                        return;
                    }
                }
                _ => return,
            }
        }
    }

    // ---- Mastodon ----

    pub fn check_mastodon(&self, quiet: bool) {
        let s = self.settings.borrow().clone();
        if !mastodon_connected(&s) {
            if !quiet {
                say("Mastodon isn't connected. Connect it from the Connections menu.");
            }
            return;
        }
        if self.connections.mastodon_busy.replace(true) {
            return;
        }
        let server = s.mastodon_server.clone().unwrap_or_default();
        let token = winsys::unprotect_secret(s.mastodon_token.as_deref()).unwrap_or_default();
        let known: HashSet<String> = self.journal.borrow().imported_ids.iter().cloned().collect();
        let kinds: Vec<&'static str> = [(!s.mastodon_bookmarks_off).then_some("bookmarks"), (!s.mastodon_favorites_off).then_some("favourites")].into_iter().flatten().collect();
        if !quiet {
            say("Checking Mastodon.");
        }
        let (tx, rx) = mpsc::channel();
        self.connections.rx.borrow_mut().push(rx);
        std::thread::spawn(move || {
            let mut found: Vec<(Value, String)> = Vec::new();
            let mut problem = None;
            'kinds: for kind in kinds {
                let mut url = Some(format!("https://{server}/api/v1/{kind}?limit=40"));
                let mut pages = 0;
                while let Some(u) = url.take() {
                    pages += 1;
                    match net::get_with(&u, Some(&token), 60) {
                        Ok((json, link)) => {
                            let batch: Vec<Value> = serde_json::from_str(&json).unwrap_or_default();
                            if batch.is_empty() {
                                break;
                            }
                            found.extend(batch.into_iter().map(|v| (v, kind.to_owned())));
                            if found.len() < 5000 && pages < 200 {
                                url = connect::next_link(&link);
                            }
                        }
                        Err(e) => {
                            problem = Some(e);
                            break 'kinds;
                        }
                    }
                }
            }
            let mut seen = HashSet::new();
            found.retain(|(v, _)| !known.contains(&connect::mastodon_key(&server, v)) && seen.insert(v["id"].as_str().unwrap_or("").to_owned()));
            let _ = tx.send(Synced::Mastodon { server, found: problem.map_or(Ok(found), Err), quiet });
        });
    }

    fn mastodon_arrived(&self, server: &str, found: Result<Vec<(Value, String)>, String>, quiet: bool) {
        let found = match found {
            Ok(f) => f,
            Err(e) => {
                self.connections.mastodon_busy.set(false);
                if !quiet {
                    problem(&self.frame, &format!("Fido couldn't check Mastodon: {e}"));
                }
                return;
            }
        };
        if !self.settings.borrow().mastodon_first_done {
            self.settings.borrow_mut().mastodon_first_done = true;
            let b = found.iter().filter(|f| f.1 == "bookmarks").count();
            let fav = found.len() - b;
            if !found.is_empty() {
                let choices = ["All of them", "Only ones from a date I choose", "None of these; only new ones from now on"].map(String::from);
                let c = dialogs::choose(
                    &self.frame,
                    "Mastodon",
                    &format!("Fido found {} and {} already on Mastodon. What should come into your journal?", count(b, "bookmark", "bookmarks"), count(fav, "favorite", "favorites")),
                    &choices,
                );
                match c {
                    Some(1) => match ask_date(&self.frame) {
                        Some(d) => self.settings.borrow_mut().mastodon_since = d,
                        None => {
                            self.settings.borrow_mut().mastodon_first_done = false;
                            self.connections.mastodon_busy.set(false);
                            return;
                        }
                    },
                    Some(0) => {}
                    _ => {
                        self.journal.borrow_mut().imported_ids.extend(found.iter().map(|(v, _)| connect::mastodon_key(server, v)));
                        self.save();
                        storage::save_settings(&self.settings.borrow());
                        self.connections.mastodon_busy.set(false);
                        say("From now on, new bookmarks and favorites will come into your journal.");
                        return;
                    }
                }
            }
            storage::save_settings(&self.settings.borrow());
        }
        let since = self.settings.borrow().mastodon_since;
        let mut take: Vec<(Value, String)> = found.into_iter().filter(|(v, _)| connect::mastodon_when(v) >= since).collect();
        take.sort_by_key(|(v, _)| connect::mastodon_when(v));
        if take.is_empty() {
            self.connections.mastodon_busy.set(false);
            if !quiet {
                say("No new Mastodon posts.");
            }
            return;
        }
        if take.len() > 20 {
            say_after(&format!("Bringing in {} from Mastodon. The pictures may take a moment.", count(take.len(), "post", "posts")));
        }
        // The pictures are downloaded off the window's thread.
        let (tx, rx) = mpsc::channel();
        self.connections.rx.borrow_mut().push(rx);
        let server = server.to_owned();
        std::thread::spawn(move || {
            let with_pictures = take
                .into_iter()
                .map(|(v, kind)| {
                    let pics: Vec<(String, Vec<u8>)> = v["media_attachments"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|m| m["type"].as_str() == Some("image"))
                        .filter_map(|m| {
                            let url = m["url"].as_str()?;
                            let data = net::download(url, 15 * 1024 * 1024).ok()?;
                            let ext = std::path::Path::new(url.split('?').next().unwrap_or(url)).extension().map(|e| format!(".{}", e.to_string_lossy())).filter(|e| e.len() <= 5).unwrap_or_else(|| ".jpg".into());
                            Some((format!("{}|{ext}", m["description"].as_str().unwrap_or("").trim()), data))
                        })
                        .collect();
                    (v, kind, pics)
                })
                .collect();
            let _ = tx.send(Synced::MastodonPictures { take: with_pictures, server, quiet });
        });
    }

    fn mastodon_add(&self, server: &str, take: Vec<(Value, String, Vec<(String, Vec<u8>)>)>, quiet: bool) {
        self.connections.mastodon_busy.set(false);
        let (file, password) = (self.journal_file(), self.password.borrow().clone());
        let mut added = 0;
        for (v, kind, pics) in take {
            let mut e = connect::mastodon_entry(&v, &kind);
            let key = connect::mastodon_key(server, &v);
            if self.journal.borrow().entries.iter().any(|x| x.fingerprint == e.fingerprint) {
                self.journal.borrow_mut().imported_ids.push(key);
                continue;
            }
            for (n, (label, data)) in pics.into_iter().enumerate() {
                let (description, ext) = label.rsplit_once('|').map_or((String::new(), ".jpg".to_owned()), |(d, x)| (d.to_owned(), x.to_owned()));
                let temp = std::env::temp_dir().join(format!("Fido {}{ext}", fido_core::serde_util::new_id()));
                if std::fs::write(&temp, data).is_ok() {
                    let name = format!("Picture{}{}", if n > 0 { format!(" {}", n + 1) } else { String::new() }, if description.is_empty() { String::new() } else { format!(": {description}") });
                    if let Ok(a) = media::add(&file, &password, &temp, &name) {
                        e.attachments.push(a);
                    }
                    let _ = std::fs::remove_file(temp);
                }
            }
            let mut j = self.journal.borrow_mut();
            j.entries.push(e);
            j.imported_ids.push(key);
            added += 1;
        }
        self.save();
        let current = self.selected_id();
        self.refill(current.as_deref());
        if added > 0 {
            sounds::play(Sound::Saved);
            say_after(&format!("{} from Mastodon added to your journal.", count(added, "post", "posts")));
        } else if !quiet {
            say("No new Mastodon posts.");
        }
    }

    pub fn connect_mastodon(&self) {
        if mastodon_connected(&self.settings.borrow()) {
            let account = self.settings.borrow().mastodon_account.clone().unwrap_or_default();
            if yes_no(&self.frame, format!("Fido is connected to Mastodon as {account}. Disconnect?")) {
                let mut s = self.settings.borrow_mut();
                s.mastodon_token = None;
                s.mastodon_account = None;
                s.mastodon_first_done = false;
                storage::save_settings(&s);
                say("Disconnected from Mastodon.");
            }
            return;
        }
        let Some(typed) = wx_utils::prompt_text(&self.frame, "Your Mastodon server, like mastodon.social, or your full address like @you@mastodon.social:", "Connect to Mastodon") else { return };
        let Some(server) = connect::mastodon_server(&typed) else {
            problem(&self.frame, "Type your Mastodon server, like mastodon.social, or your full address like @you@mastodon.social.");
            return;
        };
        let app = net::post_form(
            &format!("https://{server}/api/v1/apps"),
            &[("client_name", "Fido journal"), ("redirect_uris", connect::OOB), ("scopes", connect::MASTODON_SCOPES), ("website", "https://github.com/LittleBird319/FidoJournal")],
            None,
        )
        .ok()
        .and_then(|j| serde_json::from_str::<Value>(&j).ok());
        let Some(app) = app.filter(|a| a["client_id"].is_string()) else {
            problem(&self.frame, &format!("Fido couldn't reach {server}."));
            return;
        };
        let (id, secret) = (app["client_id"].as_str().unwrap_or("").to_owned(), app["client_secret"].as_str().unwrap_or("").to_owned());
        let page = connect::mastodon_authorize_url(&server, &id);
        let _ = attachments::shell_open(std::path::Path::new(&page));
        let Some(code) = wx_utils::prompt_text(
            &self.frame,
            &format!("Fido opened {server} in your web browser. Sign in there if it asks, and choose Authorize. Fido can only read your bookmarks and favorites; it can't post or change anything. The page then shows a code: copy it, come back here, and paste it below."),
            "Connect to Mastodon",
        )
        .filter(|c| !c.trim().is_empty()) else {
            return;
        };
        let token = net::post_form(
            &format!("https://{server}/oauth/token"),
            &[("grant_type", "authorization_code"), ("code", code.trim()), ("client_id", &id), ("client_secret", &secret), ("redirect_uri", connect::OOB), ("scope", connect::MASTODON_SCOPES)],
            None,
        )
        .ok()
        .and_then(|j| serde_json::from_str::<Value>(&j).ok())
        .and_then(|v| v["access_token"].as_str().map(String::from));
        let Some(token) = token else {
            problem(&self.frame, "That code didn't work. Try connecting again.");
            return;
        };
        let me = net::get_with(&format!("https://{server}/api/v1/accounts/verify_credentials"), Some(&token), 30).ok().and_then(|(j, _)| serde_json::from_str::<Value>(&j).ok());
        let acct = me.and_then(|m| m["acct"].as_str().map(String::from)).unwrap_or_default();
        {
            let mut s = self.settings.borrow_mut();
            s.mastodon_server = Some(server.clone());
            s.mastodon_token = winsys::protect_secret(&token);
            s.mastodon_account = Some(format!("@{acct}@{server}"));
            s.mastodon_first_done = false;
            storage::save_settings(&s);
        }
        say(&format!("Connected to Mastodon as @{acct}@{server}."));
        self.check_mastodon(false);
    }

    // ---- Telegram ----

    pub fn connect_telegram(&self) {
        if winsys::unprotect_secret(self.settings.borrow().telegram_token.as_deref()).is_some() {
            let bot = self.settings.borrow().telegram_bot_name.clone().unwrap_or_default();
            if yes_no(&self.frame, format!("Fido is connected to your Telegram bot, {bot}. Disconnect?")) {
                self.stop_telegram();
                let mut s = self.settings.borrow_mut();
                s.telegram_token = None;
                s.telegram_bot_name = None;
                s.telegram_owner_id = 0;
                s.telegram_chat_id = 0;
                s.telegram_owner_name = None;
                storage::save_settings(&s);
                say("Disconnected from Telegram.");
            }
            return;
        }
        let dialog = Dialog::builder(&self.frame, "Set up Telegram").build();
        let form = Form::new(dialog);
        let steps = reading_box(
            &form,
            "&How to:",
            "Fido needs its own Telegram bot, separate from any other bot you have, because only one program can listen to a bot at a time. Making one takes a minute:\r\n\r\n1. In Telegram, open a chat with BotFather (its user name is @BotFather).\r\n2. Send it: /newbot\r\n3. It asks for a name. Send something like: Fido journal\r\n4. It asks for a user name, which must end in bot. Send something like: MyFidoJournalBot (it has to be one nobody has used).\r\n5. BotFather answers with a token: a long line of numbers and letters with a colon in it. Copy that whole line and paste it below.\r\n\r\nKeep the token private: anyone with it could use the bot. Fido keeps it locked to your Windows account. After connecting, send your bot any message from your phone, and Fido will ask whether it's you.",
        );
        let token_box = form.labeled("Bot &token:", |p| TextCtrl::builder(p).with_style(TextCtrlStyle::Password).with_size(Size::new(360, -1)).build());
        let (ok, cancel) = wx_utils::build_ok_cancel_buttons(&dialog, "Connect");
        wx_utils::add_ok_cancel_footer(form.sizer(), ok, cancel);
        dialog.set_sizer_and_fit(form.sizer(), true);
        dialog.centre();
        steps.set_focus();
        let mut connected = None;
        while dialog.show_modal() == ID_OK {
            let t = token_box.get_value().trim().to_owned();
            let me = net::get_with(&connect::telegram_api(&t, "getMe"), None, 30).ok().and_then(|(j, _)| serde_json::from_str::<Value>(&j).ok());
            match me.filter(|m| m["ok"].as_bool() == Some(true)) {
                Some(m) => {
                    connected = Some((t, format!("@{}", m["result"]["username"].as_str().unwrap_or(""))));
                    break;
                }
                None => problem(&dialog, "That token didn't work. Check that you copied the whole line."),
            }
        }
        dialog.destroy();
        let Some((token, bot)) = connected else { return };
        {
            let mut s = self.settings.borrow_mut();
            s.telegram_token = winsys::protect_secret(&token);
            s.telegram_bot_name = Some(bot.clone());
            s.telegram_owner_id = 0;
            s.telegram_chat_id = 0;
            s.telegram_owner_name = None;
            storage::save_settings(&s);
        }
        self.start_telegram();
        dialogs::info(&self.frame, format!("Connected to your bot, {bot}. Now send it any message from your phone, like hello. Fido will ask whether it's you."));
    }

    // ---- email ----

    pub fn check_email(&self, quiet: bool) {
        let s = self.settings.borrow().clone();
        if !email_connected(&s) {
            if !quiet {
                say("Email isn't set up. Set it up from the Connections menu.");
            }
            return;
        }
        if self.connections.email_busy.replace(true) {
            return;
        }
        let address = s.email_address.clone().unwrap_or_default();
        let password = winsys::unprotect_secret(s.email_password.as_deref()).unwrap_or_default();
        if !quiet {
            say("Checking email.");
        }
        let (tx, rx) = mpsc::channel();
        self.connections.rx.borrow_mut().push(rx);
        std::thread::spawn(move || {
            let got = (|| -> Result<Vec<(String, MailMessage)>, String> {
                let found = net::imap(GMAIL, &address, &password, Some("UID SEARCH UNSEEN"))?;
                let text = String::from_utf8_lossy(&found);
                let uids: Vec<String> = text
                    .lines()
                    .filter(|l| l.to_uppercase().starts_with("* SEARCH"))
                    .flat_map(|l| l[8..].split_whitespace().map(String::from).collect::<Vec<_>>())
                    .filter(|u| u.chars().all(|c| c.is_ascii_digit()))
                    .take(200)
                    .collect();
                let mut out = Vec::new();
                for uid in uids {
                    let raw = net::imap(&format!("{GMAIL};UID={uid}"), &address, &password, None)?;
                    out.push((uid, connect::parse_mail(&raw)));
                }
                Ok(out)
            })();
            let _ = tx.send(Synced::Email { got, quiet });
        });
    }

    fn email_arrived(&self, got: Result<Vec<(String, MailMessage)>, String>, quiet: bool) {
        self.connections.email_busy.set(false);
        let got = match got {
            Ok(g) => g,
            Err(e) => {
                if !quiet {
                    problem(&self.frame, &format!("Fido couldn't check email: {e}"));
                }
                return;
            }
        };
        let allowed = self.settings.borrow().email_from.clone();
        let (file, password) = (self.journal_file(), self.password.borrow().clone());
        let (mut entries, mut to_check, mut skipped) = (0, 0, 0);
        for (_, m) in &got {
            let key = connect::mail_key(m);
            if !allowed.contains(&m.from_address) {
                skipped += 1;
                continue;
            }
            if self.journal.borrow().imported_ids.contains(&key) {
                continue;
            }
            let when = m.date.unwrap_or_else(|| datetext::to_minute(Local::now().naive_local()));
            let mut e = Entry { when, text: connect::mail_text(m), source: "email".into(), tags: vec!["Email".into()], ..Entry::default() };
            let (mut has_audio, mut pics) = (false, 0);
            for a in &m.attachments {
                let ext = std::path::Path::new(&a.file_name).extension().map(|x| format!(".{}", x.to_string_lossy())).unwrap_or_else(|| connect::mail_extension(&a.content_type).to_owned());
                let temp = std::env::temp_dir().join(format!("Fido {}{ext}", fido_core::serde_util::new_id()));
                if std::fs::write(&temp, &a.data).is_ok() {
                    let audio = connect::is_audio(a);
                    if !audio {
                        pics += 1;
                    }
                    let name = if audio { a.file_name.clone() } else { format!("Picture{}", if pics > 1 { format!(" {pics}") } else { String::new() }) };
                    if let Ok(x) = media::add(&file, &password, &temp, &name) {
                        e.attachments.push(x);
                        has_audio |= audio;
                    }
                    let _ = std::fs::remove_file(temp);
                }
            }
            e.fingerprint = fingerprint::of(e.when, &e.text);
            let mut j = self.journal.borrow_mut();
            j.imported_ids.push(key);
            if e.text.is_empty() && e.attachments.is_empty() {
                continue;
            }
            if has_audio {
                j.inbox.push(e);
                to_check += 1;
            } else {
                j.entries.push(e);
                entries += 1;
            }
        }
        if entries + to_check > 0 {
            self.save();
            let current = self.selected_id();
            self.refill(current.as_deref());
        }
        // Mark what was read as read on Gmail, in the background.
        let uids: Vec<String> = got.into_iter().map(|(u, _)| u).collect();
        if !uids.is_empty() {
            let s = self.settings.borrow().clone();
            let (address, pw) = (s.email_address.unwrap_or_default(), winsys::unprotect_secret(s.email_password.as_deref()).unwrap_or_default());
            std::thread::spawn(move || {
                for u in uids {
                    let _ = net::imap(GMAIL, &address, &pw, Some(&format!("UID STORE {u} +FLAGS (\\Seen)")));
                }
            });
        }
        let mut words = Vec::new();
        if entries > 0 {
            words.push(format!("{} from email added", count(entries, "entry", "entries")));
        }
        if to_check > 0 {
            words.push(format!("{} waiting in the inbox, Control Shift I", count(to_check, "email with a voice memo is", "emails with voice memos are")));
        }
        if skipped > 0 && !quiet {
            words.push(format!("{} from other addresses skipped", count(skipped, "email", "emails")));
        }
        if !words.is_empty() {
            if entries + to_check > 0 {
                sounds::play(Sound::Saved);
            }
            say_after(&format!("{}.", words.join(". ")));
        } else if !quiet {
            say("No new email.");
        }
    }

    pub fn connect_email(&self) {
        if email_connected(&self.settings.borrow()) {
            let a = self.settings.borrow().email_address.clone().unwrap_or_default();
            if yes_no(&self.frame, format!("Fido reads email sent to {a}. Disconnect?")) {
                let mut s = self.settings.borrow_mut();
                s.email_address = None;
                s.email_password = None;
                storage::save_settings(&s);
                say("Email disconnected.");
            }
            return;
        }
        let dialog = Dialog::builder(&self.frame, "Set up email").build();
        let form = Form::new(dialog);
        let steps = reading_box(
            &form,
            "&How to:",
            "Fido reads mail sent to a Gmail address of its own, and turns mail from your addresses into entries. Mail from anyone else is never added.\r\n\r\n1. Make a new Gmail account just for Fido, or use one you don't use for anything else.\r\n2. In that Google account, turn on 2-Step Verification (Google requires it for the next step). It's under Security in the account's settings.\r\n3. Go to myaccount.google.com/apppasswords, signed in to that account. Type Fido as the app name and choose Create. Google shows a password of 16 letters: copy it.\r\n4. Fill in the fields below: the Gmail address, the 16-letter app password, and the address or addresses you'll send from (your own email).\r\n\r\nThe app password is only for Fido. Fido keeps it locked to your Windows account, and you can remove it in your Google account any time. Voice memos attached to an email wait in the inbox for you to check.",
        );
        let addr = form.labeled("Fido's &Gmail address:", |p| TextCtrl::builder(p).with_value(self.settings.borrow().email_address.as_deref().unwrap_or("")).with_size(Size::new(360, -1)).build());
        let pass = form.labeled("&App password:", |p| TextCtrl::builder(p).with_style(TextCtrlStyle::Password).build());
        let from = form.labeled("Accept mail &from (your addresses):", |p| TextCtrl::builder(p).with_value(&self.settings.borrow().email_from.join(", ")).with_size(Size::new(360, -1)).build());
        let (ok, cancel) = wx_utils::build_ok_cancel_buttons(&dialog, "Connect");
        wx_utils::add_ok_cancel_footer(form.sizer(), ok, cancel);
        dialog.set_sizer_and_fit(form.sizer(), true);
        dialog.centre();
        steps.set_focus();
        let mut done = None;
        while dialog.show_modal() == ID_OK {
            let allowed = connect::addresses(&from.get_value());
            let a = addr.get_value().trim().to_owned();
            let p: String = pass.get_value().chars().filter(|c| !c.is_whitespace()).collect();
            if connect::addresses(&a).len() != 1 {
                problem(&dialog, "Type Fido's Gmail address.");
                continue;
            }
            if allowed.is_empty() {
                problem(&dialog, "Type at least one address you'll send from, so Fido knows which mail is yours.");
                continue;
            }
            say("Checking with Gmail.");
            match net::imap(GMAIL, &a, &p, Some("UID SEARCH UNSEEN")) {
                Ok(_) => {
                    done = Some((a, p, allowed));
                    break;
                }
                Err(e) => problem(&dialog, &format!("Gmail didn't accept that: {e}. Check the address and the app password.")),
            }
        }
        dialog.destroy();
        let Some((a, p, allowed)) = done else { return };
        {
            let mut s = self.settings.borrow_mut();
            s.email_address = Some(a.clone());
            s.email_password = winsys::protect_secret(&p);
            s.email_from = allowed.clone();
            storage::save_settings(&s);
        }
        dialogs::info(&self.frame, format!("Connected to {a}. Mail from {} will come into your journal. Fido checks every half hour, and Control Shift E checks now.", allowed.join(", ")));
        self.check_email(false);
    }

    /// Control L: the links in the entry (its words, quotes and conversation). One opens; several are listed.
    pub fn open_link(&self) {
        let Some(id) = self.selected_id() else { return };
        let Some(e) = self.entry(&id) else { return };
        let mut parts = vec![e.text.clone()];
        {
            let j = self.journal.borrow();
            for qid in &e.quote_ids {
                if let Some(q) = j.quotes.iter().find(|q| q.id == *qid) {
                    parts.push(q.text.clone());
                    parts.push(q.source.clone());
                }
            }
        }
        parts.push(fido_core::view::thread_text(&e));
        let links = connect::links_in(&parts.join("\n"));
        let chosen = match links.len() {
            0 => {
                say("This entry has no links.");
                return;
            }
            1 => 0,
            _ => match dialogs::choose(&self.frame, "Open a link", "&Links in this entry:", &links) {
                Some(i) => i,
                None => return,
            },
        };
        let address = connect::link_address(&links[chosen]);
        match attachments::shell_open(std::path::Path::new(&address)) {
            Ok(()) => say_after(&format!("Opening {}.", links[chosen])),
            Err(e) => problem(&self.frame, &e),
        }
    }
}

fn ask_date(parent: &dyn WxWidget) -> Option<NaiveDateTime> {
    loop {
        let typed = wx_utils::prompt_text(parent, "Bookmarks and favorites of posts from this date on will come in. Type a date like January 1, 2026.", "From which date?")?;
        if let Some(d) = datetext::try_date(&typed, Local::now().date_naive()) {
            return d.and_hms_opt(0, 0, 0);
        }
        problem(parent, "Fido couldn't read that date.");
    }
}
