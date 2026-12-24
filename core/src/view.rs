//! How entries are put into words: one line for the list (nothing cut off, so the screen reader
//! reads all of it), the full text for reading, the conversation with Fido, and finding words.

use std::sync::LazyLock;

use regex::Regex;

use crate::{
    datetext::{self, count},
    fingerprint,
    model::{Entry, FidoNote, Journal, Quote},
};

static LINE_BREAKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\n\s*").expect("valid"));

/// A quote in one line: “Text” Author, Source.
pub fn quote_line(q: &Quote) -> String {
    let mut s = format!("\u{201c}{}\u{201d}", q.text);
    if !q.author.trim().is_empty() {
        s.push(' ');
        s.push_str(&q.author);
    }
    if !q.source.trim().is_empty() {
        s.push_str(", ");
        s.push_str(&q.source);
    }
    s
}

/// The conversation under an entry, oldest first.
pub fn thread(e: &Entry) -> Vec<&FidoNote> {
    let mut notes: Vec<&FidoNote> = e.fido_notes.iter().collect();
    notes.sort_by_key(|n| n.when);
    notes
}

/// Who spoke and when: "Fido's thoughts, Sunday, December 20, 2026, 2:33 PM" or "Your reply, ...".
pub fn heading(n: &FidoNote) -> String {
    format!("{}{}", if n.from_user { "Your reply, " } else { "Fido's thoughts, " }, datetext::date_and_time(n.when))
}

pub fn note_text(n: &FidoNote) -> String {
    if n.sources.is_empty() { n.text.clone() } else { format!("{} Source: {}.", n.text, n.sources.join("; ")) }
}

/// The whole conversation as text, each message headed by who said it and when.
pub fn thread_text(e: &Entry) -> String {
    thread(e).iter().map(|n| format!("{}:\r\n{}", heading(n), note_text(n))).collect::<Vec<_>>().join("\r\n\r\n")
}

/// The whole entry on one line, for the list.
pub fn line(e: &Entry, j: &Journal) -> String {
    let mut parts = vec![format!(
        "{}{}",
        datetext::date_and_time(e.when),
        if e.time_guessed { " (time missing)" } else { "" }
    )];
    parts.push(e.doing_text());
    if !e.feeling.is_empty() {
        parts.push(format!("Feeling {}", e.feeling.to_lowercase()));
    }
    let music = e.music_text();
    if !music.is_empty() {
        parts.push(format!("Listening to {music}"));
    }
    if !e.weather.is_empty() {
        parts.push(format!("Weather: {}", e.weather));
    }
    parts.push(LINE_BREAKS.replace_all(&e.text, " ").trim().to_owned());
    if !e.tags.is_empty() {
        parts.push(format!("Tags: {}", e.tags.join(", ")));
    }
    for q in e.quote_ids.iter().filter_map(|id| j.find_quote(id)) {
        parts.push(format!("Quote: {}", quote_line(q)));
    }
    for n in thread(e) {
        parts.push(format!("{}: {}", heading(n), note_text(n)));
    }
    if !e.attachments.is_empty() {
        let what = if e.attachments.len() == 1 {
            format!("Attachment: {}", e.attachments[0].name)
        } else {
            count(e.attachments.len(), "attachment", "attachments")
        };
        parts.push(format!("{what}, Control P opens"));
    }
    let parts: Vec<String> = parts
        .into_iter()
        .map(|p| p.trim_end_matches(['.', ' ']).to_owned())
        .filter(|p| !p.is_empty())
        .collect();
    format!("{}.", parts.join(". "))
}

/// The entry in full, for the reading box.
pub fn full_text(e: &Entry, j: &Journal) -> String {
    let mut lines = vec![format!(
        "{}{}",
        datetext::date_and_time(e.when),
        if e.time_guessed { " (no time was written; this is a placeholder)" } else { "" }
    )];
    let doing = e.doing_text();
    if !doing.is_empty() {
        lines.push(doing);
    }
    if !e.feeling.is_empty() {
        lines.push(format!("Feeling {}", e.feeling.to_lowercase()));
    }
    let music = e.music_text();
    if !music.is_empty() {
        lines.push(format!("Listening to {music}"));
    }
    if !e.weather.is_empty() {
        lines.push(format!("Weather: {}", e.weather));
    }
    if !e.tags.is_empty() {
        lines.push(format!("Tags: {}", e.tags.join(", ")));
    }
    lines.push(String::new());
    lines.push(e.text.clone());
    for q in e.quote_ids.iter().filter_map(|id| j.find_quote(id)) {
        lines.push(String::new());
        lines.push(format!("Quote: {}", quote_line(q)));
    }
    for n in thread(e) {
        lines.push(String::new());
        lines.push(format!("{}:", heading(n)));
        lines.push(note_text(n));
    }
    lines.join("\n").replace("\r\n", "\n").replace('\n', "\r\n")
}

/// Everything about an entry that finding words looks through.
fn searchable(j: &Journal, e: &Entry) -> String {
    let mut all = vec![e.text.clone()];
    all.extend(e.fido_notes.iter().map(|n| n.text.clone()));
    all.extend(e.attachments.iter().map(|a| format!("{} {}", a.name, a.seen)));
    all.extend([e.feeling.clone(), e.doing_text(), e.doing.clone(), e.music.clone()]);
    all.extend(e.tags.iter().cloned());
    all.extend(e.quote_ids.iter().filter_map(|id| j.find_quote(id)).map(|q| format!("{} {}", q.text, q.author)));
    fingerprint::normal(&all.join(" "))
}

/// Entries holding every word typed (in any order), newest first.
pub fn find<'a>(j: &'a Journal, words: &str) -> Vec<&'a Entry> {
    let normal = fingerprint::normal(words);
    let terms: Vec<&str> = normal.split(' ').filter(|t| !t.is_empty()).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    j.newest().into_iter().filter(|e| {
        let s = searchable(j, e);
        terms.iter().all(|t| s.contains(t))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn entry(text: &str, y: i32, m: u32, d: u32) -> Entry {
        Entry { text: text.into(), when: NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(9, 30, 0).unwrap(), ..Entry::default() }
    }

    #[test]
    fn one_line_says_everything() {
        let mut j = Journal::default();
        let mut e = entry("Took the dog out.\nIt snowed.", 2026, 12, 21);
        e.feeling = "Happy".into();
        e.tags = vec!["Walks".into()];
        e.fido_notes.push(FidoNote { text: "Sounds cold".into(), when: e.when, ..FidoNote::default() });
        j.entries.push(e.clone());
        assert_eq!(
            line(&e, &j),
            "Monday, December 21, 2026, 9:30 AM. Feeling happy. Took the dog out. It snowed. Tags: Walks. Fido's thoughts, Monday, December 21, 2026, 9:30 AM: Sounds cold."
        );
        assert!(full_text(&e, &j).contains("\r\nTook the dog out.\r\nIt snowed."));
    }

    #[test]
    fn finds_every_word() {
        let mut j = Journal::default();
        j.entries.push(entry("Baked cookies with Mom", 2025, 1, 1));
        j.entries.push(entry("Cookies again", 2026, 1, 1));
        assert_eq!(find(&j, "cookies").len(), 2);
        assert_eq!(find(&j, "mom COOKIES").len(), 1);
        assert_eq!(find(&j, "  ").len(), 0);
    }
}
