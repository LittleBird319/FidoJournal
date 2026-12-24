//! The journal: entries, quotes and the user's own lists. Everything lives in one file on the
//! user's computer, in the same layout the C# Fido used.

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::serde_util::{never, new_id, now, or_default, time};

/// Anything in the file this Fido doesn't know about, kept so saving never loses it.
pub type Extra = Map<String, Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    #[serde(default = "new_id", deserialize_with = "or_default")]
    pub id: String,
    /// Date and time of the entry, to the minute, local time.
    #[serde(with = "time", default = "never")]
    pub when: NaiveDateTime,
    #[serde(default, deserialize_with = "or_default")]
    pub text: String,
    /// "What are you doing?" choice (empty for none), and what was typed for it.
    #[serde(default, deserialize_with = "or_default")]
    pub doing: String,
    #[serde(default, deserialize_with = "or_default")]
    pub doing_detail: String,
    /// "How are you feeling?" choice, or the feeling typed under Other.
    #[serde(default, deserialize_with = "or_default")]
    pub feeling: String,
    #[serde(default, deserialize_with = "or_default")]
    pub music: String,
    #[serde(default, deserialize_with = "or_default")]
    pub tags: Vec<String>,
    /// Quotes attached to this entry (their IDs). The quote isn't part of the entry's own text.
    #[serde(default, deserialize_with = "or_default")]
    pub quote_ids: Vec<String>,
    /// Where it came from: "fido", "word", "momento"...
    #[serde(default = "fido_source", deserialize_with = "or_default")]
    pub source: String,
    /// Imported without a time: the default time was used.
    #[serde(default, deserialize_with = "or_default")]
    pub time_guessed: bool,
    /// The duplicate check: date, time and text.
    #[serde(default, deserialize_with = "or_default")]
    pub fingerprint: String,
    #[serde(with = "time", default = "now")]
    pub created: NaiveDateTime,
    #[serde(with = "time", default = "now")]
    pub changed: NaiveDateTime,
    /// Recordings, pictures and other files kept with the entry.
    #[serde(default, deserialize_with = "or_default")]
    pub attachments: Vec<Attachment>,
    /// The weather when the entry was written, like "34 degrees and light snow".
    #[serde(default, deserialize_with = "or_default")]
    pub weather: String,
    /// Fido's thoughts about the entry, and the user's replies: the thread under it.
    #[serde(default, deserialize_with = "or_default")]
    pub fido_notes: Vec<FidoNote>,
    #[serde(flatten)]
    pub extra: Extra,
}

fn fido_source() -> String {
    "fido".into()
}

pub const OTHER: &str = "Other";

impl Default for Entry {
    fn default() -> Self {
        let now = now();
        Self {
            id: new_id(),
            when: never(),
            text: String::new(),
            doing: String::new(),
            doing_detail: String::new(),
            feeling: String::new(),
            music: String::new(),
            tags: Vec::new(),
            quote_ids: Vec::new(),
            source: fido_source(),
            time_guessed: false,
            fingerprint: String::new(),
            created: now,
            changed: now,
            attachments: Vec::new(),
            weather: String::new(),
            fido_notes: Vec::new(),
            extra: Extra::new(),
        }
    }
}

impl Entry {
    /// What the user was doing, said naturally: "Playing Stardew Valley", "Reading Wizard's First Rule".
    pub fn doing_text(&self) -> String {
        let (d, x) = (self.doing.trim(), self.doing_detail.trim());
        if d.is_empty() {
            return String::new();
        }
        if x.is_empty() {
            return if d == OTHER { String::new() } else { d.to_owned() };
        }
        match d {
            "Playing a game" => format!("Playing {x}"),
            "Listening to music" => format!("Listening to {x}"),
            "Reading a book" => format!("Reading {x}"),
            "Watching TV" => format!("Watching {x}"),
            OTHER => x.to_owned(),
            _ => format!("{d}: {x}"),
        }
    }

    /// The music, unless it's already said by "Listening to ...".
    pub fn music_text(&self) -> String {
        let m = self.music.trim();
        if m.is_empty() {
            return String::new();
        }
        if self.doing == "Listening to music" && m.to_lowercase() == self.doing_detail.trim().to_lowercase() {
            return String::new();
        }
        m.to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Attachment {
    #[serde(default = "new_id", deserialize_with = "or_default")]
    pub id: String,
    /// The file's name in the media folder beside the journal.
    #[serde(default, deserialize_with = "or_default")]
    pub file: String,
    /// What the user would call it: "Recording" or the original file name.
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(with = "time", default = "now")]
    pub added: NaiveDateTime,
    /// Locked with the journal's password.
    #[serde(default, deserialize_with = "or_default")]
    pub locked: bool,
    /// For a picture: what Fido's picture brain saw in it, so it can be searched.
    #[serde(default, deserialize_with = "or_default")]
    pub seen: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Attachment {
    fn default() -> Self {
        Self { id: new_id(), file: String::new(), name: String::new(), added: now(), locked: false, seen: String::new(), extra: Extra::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Quote {
    #[serde(default = "new_id", deserialize_with = "or_default")]
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub text: String,
    #[serde(default, deserialize_with = "or_default")]
    pub author: String,
    /// Where it was found: a book, a post, a show...
    #[serde(default, deserialize_with = "or_default")]
    pub source: String,
    #[serde(with = "time", default = "now")]
    pub added: NaiveDateTime,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Quote {
    fn default() -> Self {
        Self { id: new_id(), text: String::new(), author: String::new(), source: String::new(), added: now(), extra: Extra::new() }
    }
}

/// One of Fido's thoughts under an entry, or the user's reply to one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FidoNote {
    #[serde(with = "time", default = "now")]
    pub when: NaiveDateTime,
    #[serde(default, deserialize_with = "or_default")]
    pub text: String,
    #[serde(default, deserialize_with = "or_default")]
    pub sources: Vec<String>,
    /// True when the user wrote it (a reply to Fido); false when it's Fido's thought.
    #[serde(default, deserialize_with = "or_default")]
    pub from_user: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for LearnedPart {
    fn default() -> Self {
        Self { from: never(), to: never(), text: String::new(), entries: 0, extra: Extra::new() }
    }
}

impl Default for FidoNote {
    fn default() -> Self {
        Self { when: now(), text: String::new(), sources: Vec::new(), from_user: false, extra: Extra::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LearnedPart {
    #[serde(with = "time", default = "never")]
    pub from: NaiveDateTime,
    #[serde(with = "time", default = "never")]
    pub to: NaiveDateTime,
    #[serde(default, deserialize_with = "or_default")]
    pub text: String,
    #[serde(default, deserialize_with = "or_default")]
    pub entries: i32,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Fido's reading of the journal: kept in the journal (so it's locked with it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct Learning {
    #[serde(default, deserialize_with = "or_default")]
    pub parts: Vec<LearnedPart>,
    /// Entries already read.
    #[serde(default, deserialize_with = "or_default")]
    pub read: Vec<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(with = "time", default = "never")]
    pub summary_when: NaiveDateTime,
    /// True while Fido is reading (so it carries on next time Fido starts).
    #[serde(default, deserialize_with = "or_default")]
    pub running: bool,
    /// True when the summary needs writing again.
    #[serde(default, deserialize_with = "or_default")]
    pub stale: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

pub const FILE_VERSION: i32 = 1;

pub const BUILT_IN_DOINGS: [&str; 4] = ["Playing a game", "Listening to music", "Reading a book", "Watching TV"];

pub const BUILT_IN_FEELINGS: [&str; 28] = [
    "Happy", "Content", "Calm", "Grateful", "Excited", "Hopeful", "Proud", "Loved", "Relaxed", "Silly", "Tired", "Bored",
    "Confused", "Nervous", "Anxious", "Worried", "Stressed", "Frustrated", "Angry", "Annoyed", "Sad", "Lonely", "Hurt",
    "Disappointed", "Overwhelmed", "Scared", "Sick", "In pain",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Journal {
    #[serde(default = "file_version", deserialize_with = "or_default")]
    pub version: i32,
    #[serde(default, deserialize_with = "or_default")]
    pub entries: Vec<Entry>,
    #[serde(default, deserialize_with = "or_default")]
    pub quotes: Vec<Quote>,
    /// Feelings the user added to the list permanently.
    #[serde(default, deserialize_with = "or_default")]
    pub extra_feelings: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub extra_doings: Vec<String>,
    /// Words the spell checker should accept.
    #[serde(default, deserialize_with = "or_default")]
    pub dictionary: Vec<String>,
    /// What has already come in from elsewhere ("mastodon:server:id"), so it never comes in twice.
    #[serde(default, deserialize_with = "or_default")]
    pub imported_ids: Vec<String>,
    /// Entries waiting to be checked before they're saved (voice messages from Telegram).
    #[serde(default, deserialize_with = "or_default")]
    pub inbox: Vec<Entry>,
    /// What Fido has learned from reading the journal (none until it has been offered).
    #[serde(default)]
    pub learning: Option<Learning>,
    #[serde(flatten)]
    pub extra: Extra,
}

fn file_version() -> i32 {
    FILE_VERSION
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            version: FILE_VERSION,
            entries: Vec::new(),
            quotes: Vec::new(),
            extra_feelings: Vec::new(),
            extra_doings: Vec::new(),
            dictionary: Vec::new(),
            imported_ids: Vec::new(),
            inbox: Vec::new(),
            learning: None,
            extra: Extra::new(),
        }
    }
}

/// Built-in choices, then the user's own (without repeats, ignoring capitals), then Other last.
fn choices(built_in: &[&str], extra: &[String]) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for item in built_in.iter().map(|s| (*s).to_owned()).chain(extra.iter().cloned()) {
        if !list.iter().any(|x| x.to_lowercase() == item.to_lowercase()) {
            list.push(item);
        }
    }
    list.push(OTHER.into());
    list
}

impl Journal {
    /// The "What are you doing?" list.
    pub fn doing_choices(&self) -> Vec<String> {
        choices(&BUILT_IN_DOINGS, &self.extra_doings)
    }

    pub fn feeling_choices(&self) -> Vec<String> {
        choices(&BUILT_IN_FEELINGS, &self.extra_feelings)
    }

    /// Entries, newest first.
    pub fn newest(&self) -> Vec<&Entry> {
        let mut list: Vec<&Entry> = self.entries.iter().collect();
        list.sort_by(|a, b| b.when.cmp(&a.when).then(b.created.cmp(&a.created)));
        list
    }

    /// The entries in the order the user chose: newest first, or oldest first.
    pub fn in_order(&self, oldest_first: bool) -> Vec<&Entry> {
        let mut list = self.newest();
        if oldest_first {
            list.reverse();
        }
        list
    }

    pub fn find_quote(&self, id: &str) -> Option<&Quote> {
        self.quotes.iter().find(|q| q.id == id)
    }
}
