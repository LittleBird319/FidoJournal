//! Looking at pictures with the picture brain, on this computer, so they can be read out and
//! found by what's in them. What Fido saw goes into the conversation under the entry too.

use std::{
    cell::{Cell, RefCell},
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, TryRecvError},
    },
};

use chrono::Local;
use fido_core::{
    datetext::{self, count},
    media,
    model::{Attachment, Entry, FidoNote},
    storage,
};

use crate::{App, attachments, brain, dialogs, fido, sounds, speech::say_after, voice};

/// A kept picture as a small upright JPEG (the picture brain is much slower with a big one).
pub fn small_jpeg(journal_file: &Path, password: &str, a: &Attachment) -> Result<Vec<u8>, String> {
    use image::{ImageDecoder, ImageReader, imageops::FilterType};
    let path = media::folder(journal_file).join(&a.file);
    let mut bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    if storage::is_locked_bytes(&bytes) {
        bytes = storage::unlock_bytes(&bytes, password).map_err(|e| e.to_string())?;
    }
    let unreadable = || "this kind of picture can't be opened (HEIC pictures, for one)".to_owned();
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| unreadable())?.into_decoder().map_err(|_| unreadable())?;
    // Phones note which way up a picture was taken instead of turning it.
    let orientation = decoder.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|_| unreadable())?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let (w, h) = (img.width(), img.height());
    let scale = (768.0 / f64::from(w.max(h))).min(1.0);
    let img = if scale < 1.0 {
        img.resize(((f64::from(w) * scale) as u32).max(1), ((f64::from(h) * scale) as u32).max(1), FilterType::CatmullRom)
    } else {
        img
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn pictures_in(e: &Entry) -> Vec<&Attachment> {
    e.attachments.iter().filter(|a| attachments::is_picture(&extension(&a.file))).collect()
}

fn extension(file: &str) -> String {
    PathBuf::from(file).extension().map(|x| format!(".{}", x.to_string_lossy().to_lowercase())).unwrap_or_default()
}

pub fn said(pictures: &[&Attachment]) -> String {
    pictures.iter().filter(|a| !a.seen.is_empty()).map(|a| format!("{}: {}", a.name, a.seen)).collect::<Vec<_>>().join(" ")
}

pub enum Looked {
    Seen { entry: String, picture: String, text: String },
    Failed { count: usize, why: String },
    Done,
}

/// What Fido is looking at, and what happens after.
#[derive(Default)]
pub struct State {
    rx: RefCell<Option<Receiver<Looked>>>,
    pub busy: Cell<bool>,
    asked: Cell<bool>,
    /// After looking (at a just-saved entry's pictures), Fido has his say about it.
    think_after: RefCell<Option<String>>,
    /// The pictures looked at this time: (entry, picture).
    looked: RefCell<Vec<(String, String)>>,
    failed: Cell<usize>,
    why: RefCell<String>,
    /// What to say when it's done: about the pictures looked at, about all of an entry's, or a set line.
    finish: RefCell<Finish>,
}

#[derive(Default, Clone)]
enum Finish {
    #[default]
    Looked,
    Entry(String),
    Line(String),
}

impl App {
    fn eyes_ready(&self) -> bool {
        brain::ready(brain::EYES.id)
    }

    fn ensure_eyes(&self) -> bool {
        if self.eyes_ready() {
            return true;
        }
        if !dialogs::yes_no(
            &self.frame,
            "To tell you what's in a picture, Fido needs his picture brain. It's free, runs on your own computer, and is downloaded once: about 1.7 GB. Your pictures are never sent anywhere. Download it now?",
        ) {
            return false;
        }
        if !brain::has_engine() && !fido::download(&self.frame, "the brain's engine", brain::download_engine) {
            return false;
        }
        if !brain::has_model(brain::EYES.id)
            && !fido::download_titled(&self.frame, "Downloading the picture brain", "the picture brain. It's big, so this can take a while", |p, c| {
                brain::download_model(brain::EYES.id, p, c)
            })
        {
            return false;
        }
        self.eyes_ready()
    }

    fn start_looking(&self, unseen: Vec<(String, Attachment)>, asked: bool, think_after: Option<String>, finish: Finish) {
        let p = &self.pictures;
        p.busy.set(true);
        p.asked.set(asked);
        *p.think_after.borrow_mut() = think_after;
        p.looked.borrow_mut().clear();
        p.failed.set(0);
        p.why.borrow_mut().clear();
        *p.finish.borrow_mut() = finish;
        self.pause_background();
        if asked {
            say_after("Fido is looking. This can take a few minutes.");
        }
        let (tx, rx) = mpsc::channel();
        *p.rx.borrow_mut() = Some(rx);
        let (file, password) = (self.journal_file(), self.password.borrow().clone());
        std::thread::spawn(move || {
            let cancel = Arc::new(AtomicBool::new(false));
            let total = unseen.len();
            for (i, (entry, a)) in unseen.into_iter().enumerate() {
                let jpeg = match small_jpeg(&file, &password, &a) {
                    Ok(j) => j,
                    Err(why) => {
                        let _ = tx.send(Looked::Failed { count: 1, why });
                        continue;
                    }
                };
                match brain::look(&jpeg, &a.name, &cancel) {
                    Ok(text) => {
                        let _ = tx.send(Looked::Seen { entry, picture: a.id.clone(), text });
                    }
                    Err(why) => {
                        // The brain itself failed: the rest would too.
                        let _ = tx.send(Looked::Failed { count: total - i, why });
                        break;
                    }
                }
            }
            let _ = tx.send(Looked::Done);
        });
    }

    /// Called by the clock: puts what Fido saw into the journal, once no other window is open.
    pub fn pictures_tick(&self) {
        let p = &self.pictures;
        if p.rx.borrow().is_none() || self.window_open() {
            return;
        }
        loop {
            let next = p.rx.borrow().as_ref().map(Receiver::try_recv);
            match next {
                Some(Ok(Looked::Seen { entry, picture, text })) => {
                    if !self.unlocked.get() {
                        continue;
                    }
                    let mut j = self.journal.borrow_mut();
                    if let Some(e) = j.entries.iter_mut().find(|e| e.id == entry)
                        && let Some(a) = e.attachments.iter_mut().find(|a| a.id == picture)
                    {
                        a.seen = text.clone();
                        let name = a.name.clone();
                        e.fido_notes.push(FidoNote {
                            when: datetext::to_minute(Local::now().naive_local()),
                            text: format!("I looked at your picture \"{name}\". {text}"),
                            ..FidoNote::default()
                        });
                        drop(j);
                        p.looked.borrow_mut().push((entry, picture));
                        self.save();
                        let current = self.selected_id();
                        self.refill(current.as_deref());
                    }
                }
                Some(Ok(Looked::Failed { count, why })) => {
                    p.failed.set(p.failed.get() + count);
                    *p.why.borrow_mut() = why;
                }
                Some(Ok(Looked::Done)) | Some(Err(TryRecvError::Disconnected)) => {
                    *p.rx.borrow_mut() = None;
                    p.busy.set(false);
                    self.finish_looking();
                    return;
                }
                Some(Err(TryRecvError::Empty)) | None => return,
            }
        }
    }

    fn finish_looking(&self) {
        let p = &self.pictures;
        if !self.unlocked.get() {
            return;
        }
        let failed = p.failed.get();
        if failed > 0 && p.asked.get() {
            say_after(&format!("Fido couldn't look at {}: {}.", count(failed, "picture", "pictures"), p.why.borrow()));
        }
        let looked = p.looked.borrow().clone();
        let words = {
            let j = self.journal.borrow();
            let find = |(e, a): &(String, String)| j.entries.iter().find(|x| x.id == *e).and_then(|x| x.attachments.iter().find(|y| y.id == *a));
            match p.finish.borrow().clone() {
                Finish::Looked => {
                    let pics: Vec<&Attachment> = looked.iter().filter_map(find).collect();
                    let s = said(&pics);
                    (!s.is_empty()).then(|| format!("Fido looked at your {}. {s} It's in the entry, under Fido's thoughts.", if pics.len() == 1 { "picture" } else { "pictures" }))
                }
                Finish::Entry(id) => j.entries.iter().find(|x| x.id == id).map(|e| said(&pictures_in(e))).filter(|s| !s.is_empty()).map(|s| format!("{s} It's in the entry, under Fido's thoughts. Control Shift F replies.")),
                Finish::Line(l) => Some(l),
            }
        };
        if let Some(w) = words {
            sounds::play(sounds::Sound::Words);
            voice::say(&w);
        }
        if let Some(id) = p.think_after.borrow_mut().take() {
            self.think(&id, false);
        }
    }

    /// After files are added: Fido looks at any new pictures, if his picture brain is here.
    pub fn look_at_new(&self, id: &str) {
        let Some(e) = self.entry(id) else { return };
        let unseen: Vec<(String, Attachment)> = pictures_in(&e).into_iter().filter(|a| a.seen.is_empty()).map(|a| (e.id.clone(), a.clone())).collect();
        if unseen.is_empty() || self.pictures.busy.get() {
            return;
        }
        if !self.eyes_ready() {
            say_after("Control Shift P has Fido look at the pictures.");
            return;
        }
        say_after(&format!("Fido is looking at the {}.", if unseen.len() == 1 { "picture" } else { "pictures" }));
        self.start_looking(unseen, false, None, Finish::Looked);
    }

    /// After saving: looks at any new pictures (when the picture brain is here), then lets Fido have his say.
    pub fn look_then_think(&self, id: &str) {
        let Some(e) = self.entry(id) else { return };
        let unseen: Vec<(String, Attachment)> = pictures_in(&e).into_iter().filter(|a| a.seen.is_empty()).map(|a| (e.id.clone(), a.clone())).collect();
        if unseen.is_empty() || self.pictures.busy.get() || !self.eyes_ready() {
            self.think(id, false);
            return;
        }
        self.start_looking(unseen, false, Some(id.to_owned()), Finish::Looked);
    }

    /// Control Shift P: says what's in the entry's pictures, looking first if Fido hasn't yet.
    pub fn look_at_entry(&self) {
        let Some(id) = self.selected_id() else {
            crate::speech::say("Select an entry first.");
            return;
        };
        let Some(e) = self.entry(&id) else { return };
        let all = pictures_in(&e);
        if all.is_empty() {
            crate::speech::say("This entry has no pictures.");
            return;
        }
        let unseen: Vec<(String, Attachment)> = all.iter().filter(|a| a.seen.is_empty()).map(|a| (e.id.clone(), (*a).clone())).collect();
        if unseen.is_empty() {
            voice::say(&said(&all));
            return;
        }
        if self.pictures.busy.get() {
            crate::speech::say("Fido is still looking at pictures.");
            return;
        }
        if !self.ensure_eyes() {
            return;
        }
        self.start_looking(unseen, true, None, Finish::Entry(id));
    }

    /// Looks at every picture Fido hasn't seen yet, so searching can find them.
    pub fn look_at_all(&self) {
        if self.pictures.busy.get() {
            crate::speech::say("Fido is still looking at pictures.");
            return;
        }
        let unseen: Vec<(String, Attachment)> = self
            .journal
            .borrow()
            .entries
            .iter()
            .flat_map(|e| pictures_in(e).into_iter().filter(|a| a.seen.is_empty()).map(|a| (e.id.clone(), a.clone())).collect::<Vec<_>>())
            .collect();
        if unseen.is_empty() {
            crate::speech::say("There are no new pictures to look at.");
            return;
        }
        if !self.ensure_eyes() {
            return;
        }
        if !dialogs::yes_no(&self.frame, format!("Fido has {} to look at. This can take a while, and you can keep using Fido. Start?", count(unseen.len(), "picture", "pictures"))) {
            return;
        }
        self.start_looking(unseen, true, None, Finish::Line("Fido has finished looking. Control F finds pictures by what's in them.".into()));
    }
}
