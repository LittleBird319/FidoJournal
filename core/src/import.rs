//! Bringing in diaries from Word documents and from Momento. Every imported entry is checked
//! against the journal first, so importing the same file twice adds nothing. Entries that are
//! nearly, but not exactly, the same as one already there are set aside for the user to decide.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use regex::{Regex, RegexBuilder};

use crate::{
    datetext::{self, try_time, try_written_date},
    fingerprint,
    model::{Entry, Journal, Quote},
};

/// An entry read from a file, before it goes into the journal.
#[derive(Clone, Debug, Default)]
pub struct Candidate {
    pub when: NaiveDateTime,
    pub text: String,
    pub tags: Vec<String>,
    pub time_guessed: bool,
    pub source: String,
}

impl Candidate {
    pub fn to_entry(&self) -> Entry {
        let when = datetext::to_minute(self.when);
        Entry {
            when,
            text: self.text.clone(),
            tags: self.tags.clone(),
            source: self.source.clone(),
            time_guessed: self.time_guessed,
            fingerprint: fingerprint::of(when, &self.text),
            ..Entry::default()
        }
    }
}

#[derive(Debug, Default)]
pub struct ReadResult {
    pub entries: Vec<Candidate>,
    /// Places where a time sits right under a line of writing: maybe a new entry, maybe part of the text.
    pub possible_starts: Vec<NaiveDateTime>,
}

/// Splits an entry that's only a quotation into the quote and who said it.
pub fn split_quote(text: &str) -> Option<(String, String)> {
    static Q: LazyLock<Regex> =
        LazyLock::new(|| RegexBuilder::new("^[\"\u{201c}](.+?)[\"\u{201d}]\\s*(?:[-\u{2013}\u{2014}]+\\s*)?(.{0,80})$").dot_matches_new_line(true).build().expect("valid"));
    let t = text.trim();
    if t.is_empty() || t.contains('\n') {
        return None;
    }
    let m = Q.captures(t)?;
    let quote = m[1].trim().to_owned();
    (!quote.is_empty()).then(|| (quote, m[2].trim().to_owned()))
}

/// Reads a diary written in Word: a date on its own line ("Monday, July 4, 2005"), an optional
/// time on the next line ("12:00 AM"), then the writing. A time after a blank line starts another
/// entry on that day. Entries without a time get `default_time` and are marked so they can be fixed.
pub fn from_paragraphs(paragraphs: &[String], default_time: NaiveTime) -> ReadResult {
    let mut result = ReadResult::default();
    let mut day: Option<NaiveDate> = None;
    let mut time: Option<NaiveTime> = None;
    let mut lines: Vec<String> = Vec::new();
    let today = chrono::Local::now().date_naive();
    let finish = |day: Option<NaiveDate>, time: &mut Option<NaiveTime>, lines: &mut Vec<String>, result: &mut ReadResult| {
        let Some(d) = day else { return };
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        while lines.first().is_some_and(|l| l.trim().is_empty()) {
            lines.remove(0);
        }
        let text = lines.join("\n").trim().to_owned();
        if !text.is_empty() {
            result.entries.push(Candidate { when: d.and_time(time.unwrap_or(default_time)), time_guessed: time.is_none(), text, source: "word".into(), ..Candidate::default() });
        }
        lines.clear();
        *time = None;
    };
    for p in paragraphs {
        if let Some(d) = try_written_date(p, today) {
            finish(day, &mut time, &mut lines, &mut result);
            day = Some(d);
            continue;
        }
        if day.is_some()
            && let Some(t) = try_time(p)
        {
            let at_start = lines.iter().all(|l| l.trim().is_empty());
            let after_blank = lines.last().is_some_and(|l| l.trim().is_empty());
            if at_start && time.is_none() {
                time = Some(t);
                lines.clear();
                continue;
            }
            if after_blank {
                finish(day, &mut time, &mut lines, &mut result);
                time = Some(t);
                continue;
            }
        }
        if day.is_some() {
            lines.push(p.clone());
        }
    }
    finish(day, &mut time, &mut lines, &mut result);
    result
}

/// Reads Momento's text export: each day is "31 December 2024" over a line of = signs; each entry
/// starts with its time on its own line after a blank line; a last line "Tags: a, b" holds its tags.
pub fn momento(text: &str) -> ReadResult {
    static DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,2}) ([A-Za-z]+) (\d{4})\s*$").expect("valid"));
    static RULE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^=+\s*$").expect("valid"));
    let mut result = ReadResult::default();
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let l: Vec<&str> = normalized.split('\n').collect();
    let today = chrono::Local::now().date_naive();
    let mut day: Option<NaiveDate> = None;
    let mut when: Option<NaiveDateTime> = None;
    let mut last_time: Option<NaiveTime> = None;
    let mut lines: Vec<String> = Vec::new();
    let finish = |when: &mut Option<NaiveDateTime>, lines: &mut Vec<String>, result: &mut ReadResult| {
        let Some(w) = *when else { return };
        while lines.last().is_some_and(|x| x.trim().is_empty()) {
            lines.pop();
        }
        let mut tags = Vec::new();
        if let Some(last) = lines.last()
            && let Some(t) = last.strip_prefix("Tags:")
        {
            tags = t.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
            lines.pop();
        }
        let body = lines.join("\n").trim().to_owned();
        if !body.is_empty() || !tags.is_empty() {
            result.entries.push(Candidate { when: w, text: body, tags, source: "momento".into(), ..Candidate::default() });
        }
        lines.clear();
        *when = None;
    };
    let mut i = 0;
    while i < l.len() {
        let line = l[i];
        if DAY.is_match(line)
            && i + 1 < l.len()
            && RULE.is_match(l[i + 1])
            && let Some(d) = try_written_date(line, today)
        {
            finish(&mut when, &mut lines, &mut result);
            day = Some(d);
            last_time = None;
            i += 2;
            continue;
        }
        if let Some(d) = day
            && let Some(t) = try_time(line)
        {
            let after_blank = i == 0 || l[i - 1].trim().is_empty() || RULE.is_match(l[i - 1]);
            if after_blank {
                finish(&mut when, &mut lines, &mut result);
                when = Some(d.and_time(t));
                last_time = Some(t);
                i += 1;
                continue;
            }
            // A time right under some writing is kept as writing; if it's later than the entry
            // above it, it might really be a new entry, so the user is told about it.
            if last_time.is_none_or(|lt| t > lt) {
                result.possible_starts.push(d.and_time(t));
            }
        }
        if when.is_some() {
            lines.push(line.to_owned());
        }
        i += 1;
    }
    finish(&mut when, &mut lines, &mut result);
    result
}

pub struct SimilarPair {
    pub new: Candidate,
    pub existing: Entry,
}

#[derive(Default)]
pub struct MergeResult {
    pub duplicates: usize,
    pub added: Vec<String>,
    /// Nearly the same as an entry already in the journal: not added until the user decides.
    pub similar: Vec<SimilarPair>,
}

/// Adds entries that aren't already in the journal. An exact copy (same date, time and text,
/// ignoring spacing and kinds of quote marks) is skipped. A near copy on the same day is held back.
/// Nothing already in the journal is ever changed or removed.
pub fn merge(j: &mut Journal, candidates: &[Candidate]) -> MergeResult {
    let mut r = MergeResult::default();
    let mut prints: HashSet<String> =
        j.entries.iter().map(|e| if e.fingerprint.is_empty() { fingerprint::of(e.when, &e.text) } else { e.fingerprint.clone() }).collect();
    let mut by_day: HashMap<NaiveDate, Vec<usize>> = HashMap::new();
    for (i, e) in j.entries.iter().enumerate() {
        by_day.entry(e.when.date()).or_default().push(i);
    }
    for c in candidates {
        let e = c.to_entry();
        if !prints.insert(e.fingerprint.clone()) {
            r.duplicates += 1;
            continue;
        }
        let near = by_day.get(&e.when.date()).and_then(|list| list.iter().find(|&&i| fingerprint::similar(&j.entries[i].text, &e.text)).copied());
        if let Some(i) = near {
            r.similar.push(SimilarPair { new: c.clone(), existing: j.entries[i].clone() });
            continue;
        }
        by_day.entry(e.when.date()).or_default().push(j.entries.len());
        r.added.push(e.id.clone());
        j.entries.push(e);
    }
    r
}

/// The user chose to keep a near copy as well.
pub fn keep_similar(j: &mut Journal, p: &SimilarPair) -> bool {
    let e = p.new.to_entry();
    if j.entries.iter().any(|x| x.fingerprint == e.fingerprint) {
        return false;
    }
    j.entries.push(e);
    true
}

/// Turns an imported entry that's only a quotation into a quote, and removes the entry.
pub fn make_quote(j: &mut Journal, id: &str) -> bool {
    let Some(i) = j.entries.iter().position(|e| e.id == id) else { return false };
    let Some((text, author)) = split_quote(&j.entries[i].text) else { return false };
    let when = j.entries[i].when;
    j.quotes.push(Quote { text, author, added: when, ..Quote::default() });
    j.entries.remove(i);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn reads_word_diaries() {
        let r = from_paragraphs(&p(&["Monday, July 4, 2005", "12:00 AM", "Fireworks.", "", "9:30 PM", "Late swim.", "July 5, 2005", "No time here."]), NaiveTime::from_hms_opt(12, 0, 0).unwrap());
        assert_eq!(r.entries.len(), 3);
        assert_eq!(r.entries[1].when.to_string(), "2005-07-04 21:30:00");
        assert!(r.entries[2].time_guessed);
        let mut j = Journal::default();
        let m = merge(&mut j, &r.entries);
        assert_eq!(m.added.len(), 3);
        let again = merge(&mut j, &r.entries);
        assert_eq!(again.duplicates, 3);
        assert_eq!(split_quote("\u{201c}Only a fool.\u{201d} Terry Goodkind"), Some(("Only a fool.".into(), "Terry Goodkind".into())));
    }

    #[test]
    fn reads_momento() {
        let r = momento("31 December 2024\n==========\n\n10:15 PM\nHappy new year soon.\nTags: party, family\n\n11:00 PM\nBed.\n");
        assert_eq!(r.entries.len(), 2);
        assert_eq!(r.entries[0].tags, vec!["party", "family"]);
        assert_eq!(r.entries[1].text, "Bed.");
    }
}
