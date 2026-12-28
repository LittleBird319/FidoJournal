//! Fido's work in the background: reading the whole journal to learn about the user (Control
//! Shift L), and writing his summary of each day. One piece at a time, on a worker thread, and
//! never while he's answering you: a thought always goes first, and the reading carries on after.

use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

use chrono::{Local, NaiveDate, NaiveDateTime};
use fido_core::{
    datetext::count,
    learn,
    model::{LearnedPart, Learning},
    storage,
};

use crate::{App, brain, dialogs, sounds, speech::say_after};

pub enum Piece {
    Chunk { ids: Vec<String>, from: NaiveDateTime, to: NaiveDateTime, chars: usize },
    Condense(Vec<usize>),
    Summary,
    /// Step one of a day's summary: its facts, one per line.
    DayNotes(NaiveDate),
    Daily(NaiveDate),
}

pub struct Job {
    piece: Piece,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<(String, bool), String>>,
}

/// What the background work keeps between ticks.
#[derive(Default)]
pub struct State {
    pub job: RefCell<Option<Job>>,
    /// Reading the journal this session (it also carries on next time if it was left running).
    pub learning: Cell<bool>,
    pub resume_at: Cell<Option<Instant>>,
    started: Cell<Option<Instant>>,
    chunks_done: Cell<usize>,
    chars_read: Cell<usize>,
    said_quarter: Cell<usize>,
    failures: Cell<u32>,
    retry_at: Cell<Option<Instant>>,
    next_daily_check: Cell<Option<Instant>>,
    /// A day the user asked to have summarized now.
    asked_day: Cell<Option<NaiveDate>>,
    /// A day's facts list, waiting for its summary to be written from it.
    day_notes: RefCell<Option<(NaiveDate, String)>>,
    awake: Cell<bool>,
}

/// While Fido reads and the laptop is plugged in, the computer doesn't go to sleep by itself.
fn keep_awake(on: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::{
            Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetThreadExecutionState},
        };
        // SAFETY: plain power calls with a correctly sized structure.
        unsafe {
            let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
            let plugged = GetSystemPowerStatus(&mut s) != 0 && s.ACLineStatus == 1;
            SetThreadExecutionState(if on && plugged { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
        }
    }
    #[cfg(not(windows))]
    let _ = on;
}

fn duration(minutes: f64) -> String {
    if minutes < 2.0 {
        "a minute or two".into()
    } else if minutes < 90.0 {
        format!("about {}", count(minutes.round() as usize, "minute", "minutes"))
    } else {
        format!("about {}", count((minutes / 60.0).round() as usize, "hour", "hours"))
    }
}

fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

impl App {
    fn brain_setting(&self) -> String {
        self.settings.borrow().brain_model.clone().unwrap_or_else(|| brain::AUTO.into())
    }

    pub fn reading_now(&self) -> bool {
        self.background.learning.get()
    }

    /// Stops whatever Fido is doing in the background, so a thought can go first. It's picked up again afterwards.
    pub fn pause_background(&self) {
        if let Some(job) = self.background.job.borrow().as_ref() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Stops reading the journal. `remembered`: the user stopped it, so it doesn't carry on by itself next time.
    pub fn stop_learning(&self, remembered: bool) {
        let b = &self.background;
        b.learning.set(false);
        b.resume_at.set(None);
        if let Some(job) = b.job.borrow().as_ref()
            && !matches!(job.piece, Piece::Daily(_) | Piece::DayNotes(_))
        {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.set_awake(false);
        if remembered && self.unlocked.get() {
            if let Some(l) = self.journal.borrow_mut().learning.as_mut() {
                l.running = false;
            }
            self.save();
        }
    }

    fn set_awake(&self, on: bool) {
        if self.background.awake.get() != on {
            self.background.awake.set(on);
            keep_awake(on);
        }
    }

    fn start_learning(&self) {
        let b = &self.background;
        {
            let mut j = self.journal.borrow_mut();
            j.learning.get_or_insert_with(Learning::default).running = true;
        }
        self.save();
        b.learning.set(true);
        b.started.set(Some(Instant::now()));
        b.chunks_done.set(0);
        b.chars_read.set(0);
        b.failures.set(0);
        b.said_quarter.set(learn::percent_read(&self.journal.borrow()) / 25);
        self.set_awake(true);
    }

    fn minutes_left(&self) -> f64 {
        let b = &self.background;
        let j = self.journal.borrow();
        let left = learn::unread_chars_total(&j) as f64;
        if b.chunks_done.get() >= 2
            && b.chars_read.get() > 0
            && let Some(s) = b.started.get()
        {
            return s.elapsed().as_secs_f64() / 60.0 / b.chars_read.get() as f64 * left;
        }
        learn::minutes_guess(&j, self.brain_setting() == brain::QUICKER.id)
    }

    /// Control Shift L: start reading the whole journal, or say how far along it is.
    pub fn learn_command(&self) {
        if self.reading_now() {
            let pct = learn::percent_read(&self.journal.borrow()).min(99);
            let rough = if self.background.chunks_done.get() >= 2 { "." } else { ", but that's a rough guess until Fido has read for a while." };
            dialogs::system_sound(dialogs::Kind::Question);
            let answer = wx_utils::ask(
                &self.frame,
                format!("Fido has read about {pct} percent of your journal. {} to go{rough}", duration(self.minutes_left() + 3.0)),
                "Fido is reading",
                "&Keep reading",
                "&Stop for now",
            );
            if answer == wx_utils::Answer::No {
                self.stop_learning(true);
                speech_say("Fido stopped reading. Control Shift L carries on from where he left off.");
            }
            return;
        }
        let careful = crate::fido::offer_careful(&self.frame, &self.settings, false);
        let Some(setting) = (if careful { Some(self.brain_setting()) } else { crate::fido::ensure(&self.frame, &self.brain_setting()) }) else { return };
        if setting != self.brain_setting() {
            self.settings.borrow_mut().brain_model = Some(setting);
            storage::save_settings(&self.settings.borrow());
        }
        let (unread, read_before, stale, has_summary, any) = {
            let j = self.journal.borrow();
            let l = j.learning.as_ref();
            (
                learn::unread(&j).len(),
                l.map_or(0, |l| l.read.len()),
                l.is_some_and(|l| l.stale),
                l.is_some_and(|l| l.summary.is_some()),
                j.entries.iter().any(|e| !fido_core::thoughts::is_fidos(e)),
            )
        };
        if !any {
            speech_say("Your journal is empty, so there's nothing for Fido to read yet.");
            return;
        }
        if unread == 0 && !stale && has_summary {
            if !dialogs::yes_no(&self.frame, "Fido has read all of your journal and his entry about you is up to date. Write that entry again anyway?") {
                return;
            }
            if let Some(l) = self.journal.borrow_mut().learning.as_mut() {
                l.stale = true;
            }
        } else if unread > 0 {
            let what = if read_before == 0 {
                format!("Would you like Fido to read your whole journal ({}) and write one entry about what he's learned about you? You can answer that entry to help Fido understand you better.", count(unread, "entry", "entries"))
            } else {
                format!("Fido has {} he hasn't read yet. Read them and update the entry about what Fido has learned?", count(unread, "entry", "entries"))
            };
            let guess = duration(learn::minutes_guess(&self.journal.borrow(), self.brain_setting() == brain::QUICKER.id) + 5.0);
            if !dialogs::yes_no(
                &self.frame,
                format!("{what} Fido reads on this computer, in the background, while you keep using Fido and your computer. If you close Fido, he carries on where he left off next time. A rough guess: {guess}, and Fido gives a better one once he has read for a while. Control Shift L tells you how far along he is."),
            ) {
                return;
            }
        }
        self.start_learning();
        speech_say("Fido has started reading. He'll let you know when he's done.");
    }

    /// After the journal opens: carry on reading if it was left running, and catch up on daily summaries.
    pub fn background_opened(&self) {
        let running = self.journal.borrow().learning.as_ref().is_some_and(|l| l.running);
        if running && brain::ready(&self.brain_setting()) {
            self.background.resume_at.set(Some(Instant::now() + Duration::from_secs(60)));
        }
        // The first time, summaries start from today, so turning it on never starts a backlog.
        let off = !self.settings.borrow().daily_summary_on;
        if self.settings.borrow().daily_summary_done.is_empty() || off {
            let yesterday = Local::now().date_naive().pred_opt().expect("valid");
            self.settings.borrow_mut().daily_summary_done = day_key(yesterday);
            storage::save_settings(&self.settings.borrow());
        }
        self.background.next_daily_check.set(Some(Instant::now() + Duration::from_secs(20)));
    }

    /// The journal was locked or Fido is closing: nothing goes on in the background.
    pub fn background_closed(&self) {
        let b = &self.background;
        if let Some(job) = b.job.borrow_mut().take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        b.learning.set(false);
        b.resume_at.set(None);
        self.set_awake(false);
    }

    /// Called by the clock several times a second.
    pub fn background_tick(&self) {
        let b = &self.background;
        if !self.unlocked.get() {
            return;
        }
        if let Some(at) = b.resume_at.get()
            && Instant::now() >= at
        {
            b.resume_at.set(None);
            if !b.learning.get() {
                self.start_learning();
            }
        }
        // A finished piece is put in the journal once no other window is open over Fido.
        let done = b.job.borrow().as_ref().map(|j| j.rx.try_recv());
        match done {
            Some(Ok(result)) => {
                if self.window_open() {
                    // Keep it for the next tick: put the answer back by holding the job.
                    let job = b.job.borrow_mut().take().expect("job");
                    let (tx, rx) = mpsc::channel();
                    let _ = tx.send(result);
                    *b.job.borrow_mut() = Some(Job { rx, ..job });
                    return;
                }
                let job = b.job.borrow_mut().take().expect("job");
                self.finish_piece(job.piece, result, job.cancel.load(Ordering::Relaxed));
            }
            Some(Err(TryRecvError::Disconnected)) => {
                b.job.borrow_mut().take();
            }
            Some(Err(TryRecvError::Empty)) => {}
            None => {
                // Nothing new starts while you're writing (or any other window is open over Fido), so the
                // brain isn't busy while an entry is being written and saved.
                if !self.thinking.get() && !self.pictures.busy.get() && !self.window_open() && b.retry_at.get().is_none_or(|t| Instant::now() >= t) {
                    self.start_piece();
                }
            }
        }
    }

    fn daily_due(&self) -> Option<NaiveDate> {
        let s = self.settings.borrow();
        if !s.daily_summary_on || !brain::ready(&s.brain_model.clone().unwrap_or_else(|| brain::AUTO.into())) {
            return None;
        }
        let done = NaiveDate::parse_from_str(&s.daily_summary_done, "%Y-%m-%d").ok();
        learn::days_due(&self.journal.borrow(), done, Local::now().naive_local(), s.daily_summary_minutes).into_iter().next()
    }

    fn start_piece(&self) {
        let b = &self.background;
        // A day's summary comes first (it's short); the daily check runs about once a minute.
        // It's written in two steps: the day's facts, one per line, then the summary from them, which
        // keeps a small brain from blending things together or telling a memory as part of the day.
        let mut piece = None;
        let your_name = self.settings.borrow().your_name.clone().unwrap_or_default();
        if let Some((day, notes)) = b.day_notes.borrow_mut().take() {
            piece = Some((Piece::Daily(day), learn::daily_prompt(&self.journal.borrow(), day, &your_name, &notes), learn::DAILY_TOKENS));
        }
        if piece.is_none()
            && let Some(day) = b.asked_day.take()
        {
            piece = Some((Piece::DayNotes(day), learn::daily_notes_prompt(&self.journal.borrow(), day, &your_name), learn::DAY_NOTES_TOKENS));
        }
        if piece.is_none() && b.next_daily_check.get().is_some_and(|t| Instant::now() >= t) {
            b.next_daily_check.set(Some(Instant::now() + Duration::from_secs(60)));
            if let Some(day) = self.daily_due() {
                piece = Some((Piece::DayNotes(day), learn::daily_notes_prompt(&self.journal.borrow(), day, &your_name), learn::DAY_NOTES_TOKENS));
            }
        }
        if piece.is_none() && b.learning.get() {
            let j = self.journal.borrow();
            let l = j.learning.clone().unwrap_or_default();
            piece = if let Some(c) = learn::next_chunk(&j) {
                let prompt = learn::read_prompt(&c);
                Some((Piece::Chunk { ids: c.ids, from: c.from, to: c.to, chars: c.text.len() }, prompt, learn::NOTES_TOKENS))
            } else if let Some(group) = learn::to_condense(&l) {
                let prompt = learn::condense_prompt(&l, &group);
                Some((Piece::Condense(group), prompt, learn::CONDENSE_TOKENS))
            } else if l.stale || l.summary.is_none() {
                Some((Piece::Summary, learn::summary_prompt(&l, &learn::told(&j), Local::now().naive_local()), learn::SUMMARY_TOKENS))
            } else {
                None
            };
            if piece.is_none() {
                drop(j);
                // Nothing left to read or write.
                self.stop_learning(true);
                return;
            }
        }
        let Some((piece, prompt, tokens)) = piece else { return };
        let model = brain::pick(&self.brain_setting(), brain::Job::Reading, "").to_owned();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        {
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                let _ = tx.send(brain::ask_faithful(&model, &prompt, tokens, &cancel));
            });
        }
        *b.job.borrow_mut() = Some(Job { piece, cancel, rx });
    }

    fn finish_piece(&self, piece: Piece, result: Result<(String, bool), String>, cancelled: bool) {
        let b = &self.background;
        let reply = match result {
            Ok((reply, _)) => reply,
            Err(e) => {
                if cancelled || e == "cancelled" {
                    // A day's summary that was paused starts again from its first step.
                    if let Piece::Daily(day) | Piece::DayNotes(day) = piece {
                        b.asked_day.set(Some(day));
                    }
                    return; // paused for a thought, or stopped: picked up again later
                }
                // Often the computer slept, or the brain stopped: wait a little and try again.
                let n = b.failures.get() + 1;
                b.failures.set(n);
                if n <= 6 {
                    b.retry_at.set(Some(Instant::now() + Duration::from_secs(30 * u64::from(n))));
                    return;
                }
                b.failures.set(0);
                b.retry_at.set(None);
                if matches!(piece, Piece::Daily(_) | Piece::DayNotes(_)) {
                    self.mark_daily_done(piece_day(&piece));
                    speech_say(&format!("Fido couldn't write the summary of your day. {e}"));
                } else {
                    self.stop_learning(false);
                    speech_say(&format!("Fido had to stop reading your journal. {e} Control Shift L tries again."));
                }
                return;
            }
        };
        b.failures.set(0);
        b.retry_at.set(None);
        match piece {
            Piece::DayNotes(day) => {
                // The summary is written from these next; with none, it's written from the entries alone.
                *b.day_notes.borrow_mut() = Some((day, learn::tidy_day_notes(&reply)));
            }
            Piece::Daily(day) => {
                let text = reply.trim();
                if !text.is_empty() {
                    let minutes = self.settings.borrow().daily_summary_minutes;
                    let e = learn::daily_entry(day, minutes, text);
                    {
                        // A summary written again takes the place of the old one.
                        let mut j = self.journal.borrow_mut();
                        j.entries.retain(|x| !(learn::is_daily(x) && x.when.date() == day));
                        j.entries.push(e);
                    }
                    self.save();
                    let current = self.selected_id();
                    self.refill(current.as_deref());
                    sounds::play(sounds::Sound::Words);
                    say_after(&format!("Fido wrote a summary of {}. It's in your entries, tagged Daily summary.", fido_core::datetext::date_only(day)));
                }
                self.mark_daily_done(day);
            }
            Piece::Chunk { ids, from, to, chars } => {
                {
                    let mut j = self.journal.borrow_mut();
                    let l = j.learning.get_or_insert_with(Learning::default);
                    l.parts.push(LearnedPart { from, to, text: learn::tidy_notes(&reply), entries: ids.len() as i32, ..LearnedPart::default() });
                    l.read.extend(ids);
                    l.stale = true;
                }
                self.save();
                b.chunks_done.set(b.chunks_done.get() + 1);
                b.chars_read.set(b.chars_read.get() + chars);
                let pct = learn::percent_read(&self.journal.borrow()).min(99);
                if pct / 25 > b.said_quarter.get() && pct < 100 {
                    b.said_quarter.set(pct / 25);
                    say_after(&format!("Fido has read about {} percent of your journal.", pct / 25 * 25));
                }
            }
            Piece::Condense(group) => {
                {
                    let mut j = self.journal.borrow_mut();
                    let l = j.learning.get_or_insert_with(Learning::default);
                    if group.iter().all(|&i| i < l.parts.len()) {
                        let parts: Vec<&LearnedPart> = group.iter().map(|&i| &l.parts[i]).collect();
                        let merged = LearnedPart {
                            from: parts.iter().map(|p| p.from).min().expect("parts"),
                            to: parts.iter().map(|p| p.to).max().expect("parts"),
                            text: learn::tidy_notes(&reply),
                            entries: parts.iter().map(|p| p.entries).sum(),
                            ..LearnedPart::default()
                        };
                        let at = *group.iter().min().expect("parts");
                        let mut gone = group.clone();
                        gone.sort_unstable_by(|a, b| b.cmp(a));
                        for i in gone {
                            l.parts.remove(i);
                        }
                        l.parts.insert(at.min(l.parts.len()), merged);
                    }
                }
                self.save();
            }
            Piece::Summary => {
                let summary = learn::tidy_summary(&reply);
                if summary.is_empty() {
                    self.stop_learning(true);
                    speech_say("Fido couldn't put into words what he learned. Control Shift L tries again.");
                    return;
                }
                let now = Local::now().naive_local();
                let e = learn::learned_entry(&summary, now);
                let id = e.id.clone();
                {
                    let mut j = self.journal.borrow_mut();
                    if let Some(l) = j.learning.as_mut() {
                        l.summary = Some(summary);
                        l.summary_when = now;
                        l.stale = false;
                        l.running = false;
                    }
                    j.entries.push(e);
                }
                self.save();
                self.background.learning.set(false);
                self.set_awake(false);
                self.refill(Some(&id));
                sounds::play(sounds::Sound::Words);
                say_after("Fido finished reading your journal and wrote an entry about what he has learned about you. It's your newest entry. To answer it, press Control Shift F.");
            }
        }
    }

    /// Writes the summary of today now, instead of waiting for the summary time.
    pub fn summarize_today(&self) {
        self.summarize_day(Local::now().date_naive());
    }

    /// Writes (or writes again) the summary of a day the user types, such as one Fido got wrong.
    pub fn summarize_other_day(&self) {
        let today = Local::now().date_naive();
        let mut asked = "Which day? Type a date like December 22, or yesterday.".to_owned();
        let day = loop {
            let Some(typed) = wx_utils::prompt_text(&self.frame, &asked, "Summary of another day") else { return };
            let typed = typed.trim().to_lowercase();
            let day = match typed.as_str() {
                "today" => Some(today),
                "yesterday" => today.pred_opt(),
                _ => fido_core::datetext::try_date(&typed, today),
            };
            match day {
                Some(d) if d > today => asked = "That day hasn't come yet. Type a date like December 22, or yesterday.".into(),
                Some(d) => break d,
                None => asked = "Fido couldn't read that date. Type a date like December 22, or yesterday.".into(),
            }
        };
        self.summarize_day(day);
    }

    fn summarize_day(&self, day: NaiveDate) {
        let today = Local::now().date_naive();
        if learn::day_entries(&self.journal.borrow(), day).is_empty() {
            if day == today {
                speech_say("You haven't written anything today, so there's nothing to summarize yet.");
            } else {
                speech_say(&format!("You didn't write anything on {}, so there's nothing to summarize.", fido_core::datetext::date_only(day)));
            }
            return;
        }
        let Some(setting) = crate::fido::ensure(&self.frame, &self.brain_setting()) else { return };
        if setting != self.brain_setting() {
            self.settings.borrow_mut().brain_model = Some(setting);
            storage::save_settings(&self.settings.borrow());
        }
        let which = if day == today { "today".to_owned() } else { fido_core::datetext::date_only(day) };
        if learn::has_summary(&self.journal.borrow(), day)
            && !dialogs::yes_no(&self.frame, &format!("Fido already wrote a summary of {which}. Write it again, in its place?"))
        {
            return;
        }
        // Whatever Fido is reading waits for this.
        self.pause_background();
        self.background.day_notes.borrow_mut().take();
        self.background.asked_day.set(Some(day));
        self.background.retry_at.set(None);
        speech_say(&format!("Fido is writing the summary of {which}. He'll say when it's done."));
    }

    fn mark_daily_done(&self, day: NaiveDate) {
        let mut s = self.settings.borrow_mut();
        if s.daily_summary_done < day_key(day) {
            s.daily_summary_done = day_key(day);
        }
        storage::save_settings(&s);
    }
}

fn piece_day(p: &Piece) -> NaiveDate {
    match p {
        Piece::Daily(d) | Piece::DayNotes(d) => *d,
        _ => Local::now().date_naive(),
    }
}

fn speech_say(text: &str) {
    crate::speech::say(text);
}
