//! "When did I last...?" answered from the journal itself: no brain, no web, and right away.

use std::{collections::HashSet, sync::LazyLock};

use chrono::NaiveDateTime;
use regex::{Regex, RegexBuilder};

use crate::{
    datetext::{self, count},
    model::{Entry, Journal},
    thoughts::{is_fidos, words},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Last,
    First,
    Count,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub kind: Kind,
    pub about: String,
}

pub struct Answer<'a> {
    pub text: String,
    pub found: Vec<&'a Entry>,
}

fn ci(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).build().expect("valid")
}

static RE: LazyLock<Regex> = LazyLock::new(|| {
    ci(concat!(
        r"\b(?:when|what day|what date)\s+(?:did|was|were|have|had)\s+(?:i|we)\s+(?P<k1>last|first)?\s*(?P<q1>[^?.!\n]{3,160})",
        r"|\bwhen\s+(?:was|is)\s+the\s+(?P<k2>last|first)\s+time\s+(?:that\s+)?(?:i|we)\s+(?P<q2>[^?.!\n]{3,160})",
        r"|\bhow\s+long\s+(?:has\s+it\s+been|ago\s+(?:did|was))\s+(?:since\s+)?(?:i|we)\s+(?:last\s+)?(?P<q3>[^?.!\n]{3,160})",
        r"|\bhow\s+(?P<n>many\s+times|often)\s+(?:did|have|do)\s+(?:i|we)\s+(?P<q4>[^?.!\n]{3,160})"
    ))
});

/// The question in what the user wrote, if there is one.
pub fn find(text: &str) -> Option<Question> {
    static FILLER: LazyLock<Regex> = LazyLock::new(|| ci(r"\b(last|ever|before|in my (journal|diary)|according to my (journal|diary)|so far)\b"));
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));
    let m = RE.captures(text)?;
    let q = ["q1", "q2", "q3", "q4"].iter().find_map(|n| m.name(n))?.as_str();
    let about = FILLER.replace_all(q, " ");
    let about = SPACES.replace_all(&about, " ").trim().trim_end_matches([',', ' ']).to_owned();
    if about.chars().count() < 3 {
        return None;
    }
    let k = m.name("k1").or_else(|| m.name("k2")).map(|k| k.as_str().to_lowercase());
    let kind = if m.name("n").is_some() {
        Kind::Count
    } else if k.as_deref() == Some("first") {
        Kind::First
    } else {
        Kind::Last
    };
    Some(Question { kind, about })
}

const COMMON: &str = "take took taken go went gone get got make made did doe done had have put come came see saw seen give gave say said tell told need want start finish";

/// The words to look for: the ones that matter, without common verbs when there's anything else.
pub fn keys(about: &str) -> Vec<String> {
    let common: HashSet<&str> = COMMON.split(' ').collect();
    let mut all = words(about);
    let mut seen = HashSet::new();
    all.retain(|w| seen.insert(w.clone()));
    let rare: Vec<String> = all.iter().filter(|w| !common.contains(w.as_str())).cloned().collect();
    if rare.is_empty() { all } else { rare }
}

fn has(entry_words: &HashSet<String>, key: &str) -> bool {
    if entry_words.contains(key) {
        return true;
    }
    let kl = key.chars().count();
    if kl < 4 {
        return false;
    }
    // "groomer" and "groom", "walk" and "walking": the same word, give or take an ending.
    entry_words.iter().any(|w| {
        let wl = w.chars().count();
        wl >= 4 && (w.starts_with(key) || key.starts_with(w.as_str())) && wl.abs_diff(kl) <= 3
    })
}

/// Entries about it, oldest first. All the words must be there; with three or more, all but one will do.
pub fn matches<'a>(j: &'a Journal, about: &str, skip: Option<&str>) -> Vec<&'a Entry> {
    let keys = keys(about);
    if keys.is_empty() {
        return Vec::new();
    }
    let need = if keys.len() >= 3 { keys.len() - 1 } else { keys.len() };
    let mut found: Vec<&Entry> = j
        .entries
        .iter()
        .filter(|e| Some(e.id.as_str()) != skip && !is_fidos(e) && !e.text.trim().is_empty())
        // Not the question itself.
        .filter(|e| !(find(&e.text).is_some() && e.text.chars().count() < 200))
        .filter(|e| {
            let pics: Vec<String> = e.attachments.iter().map(|a| format!("{} {}", a.name, a.seen)).collect();
            let w: HashSet<String> = words(&format!("{} {} {} {}", e.text, e.doing_text(), e.tags.join(" "), pics.join(" "))).into_iter().collect();
            keys.iter().filter(|k| has(&w, k)).count() >= need
        })
        .collect();
    found.sort_by_key(|e| e.when);
    found
}

/// The sentence of an entry that says the most about it.
pub fn sentence(e: &Entry, about: &str) -> String {
    static S: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^.!?\n]+[.!?]*").expect("valid"));
    let keys = keys(about);
    let sentences: Vec<&str> = S.find_iter(&e.text).map(|m| m.as_str().trim()).filter(|s| !s.is_empty()).collect();
    let mut best: Option<(&str, usize)> = None;
    for s in sentences {
        let w: HashSet<String> = words(s).into_iter().collect();
        let score = keys.iter().filter(|k| has(&w, k)).count();
        if best.is_none_or(|(_, b)| score > b) {
            best = Some((s, score));
        }
    }
    let Some((best, _)) = best else { return String::new() };
    if best.chars().count() > 240 { format!("{}...", best.chars().take(240).collect::<String>().trim_end()) } else { best.to_owned() }
}

fn ago(when: NaiveDateTime, now: NaiveDateTime) -> String {
    let days = (now.date() - when.date()).num_days().max(0) as usize;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        d if d < 14 => format!("{} ago", count(d, "day", "days")),
        d if d < 60 => format!("{} ago", count(d / 7, "week", "weeks")),
        d if d < 730 => format!("{} ago", count(d / 30, "month", "months")),
        d => format!("{} ago", count(d / 365, "year", "years")),
    }
}

pub fn ask<'a>(j: &'a Journal, q: &Question, now: NaiveDateTime, skip: Option<&str>) -> Answer<'a> {
    let found = matches(j, &q.about, skip);
    let (Some(first), Some(last)) = (found.first().copied(), found.last().copied()) else {
        return Answer {
            text: format!("I couldn't find anything in your journal about {}. Try other words, the ones you'd have used when you wrote about it.", q.about),
            found,
        };
    };
    let pick = if q.kind == Kind::First { first } else { last };
    let times = if found.len() == 1 {
        "That's the only time you wrote about it.".to_owned()
    } else {
        format!("You wrote about it {}, first on {}.", count(found.len(), "time", "times"), datetext::date(first.when))
    };
    let said = sentence(pick, &q.about);
    let text = if q.kind == Kind::Count {
        if found.len() == 1 {
            format!("You wrote about that once, on {}.", datetext::date(pick.when))
        } else {
            format!("You wrote about that {}, from {} to {}.", count(found.len(), "time", "times"), datetext::date(first.when), datetext::date(last.when))
        }
    } else {
        let tail = if q.kind == Kind::Last {
            times
        } else if found.len() > 1 {
            format!("The last time was {}.", datetext::date(last.when))
        } else {
            times
        };
        format!(
            "The {} time you wrote about it was {} ({}){}{tail}",
            if q.kind == Kind::First { "first" } else { "last" },
            datetext::date(pick.when),
            ago(pick.when, now),
            if said.is_empty() { ". ".to_owned() } else { format!(": \u{201C}{said}\u{201D} ") }
        )
    };
    Answer { text, found }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(m: u32, d: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(9, 0, 0).unwrap()
    }

    #[test]
    fn finds_and_answers() {
        assert_eq!(find("Fido, when did I last take the dog to the groomer?"), Some(Question { kind: Kind::Last, about: "take the dog to the groomer".into() }));
        assert_eq!(find("How many times have I baked bread?").unwrap().kind, Kind::Count);
        let mut j = Journal::default();
        for (m, d, t) in [(10, 1, "Took the dog to the groomer today. She looks great."), (12, 1, "The dog went to the groomers again."), (12, 5, "Baked bread.")] {
            j.entries.push(Entry { text: t.into(), when: at(m, d), id: format!("{m}{d}"), ..Entry::default() });
        }
        let q = find("when did I last take the dog to the groomer").unwrap();
        let a = ask(&j, &q, at(12, 22), None);
        assert_eq!(a.found.len(), 2);
        assert!(a.text.starts_with("The last time you wrote about it was Tuesday, December 1, 2026 (3 weeks ago)"), "{}", a.text);
        assert!(a.text.ends_with("You wrote about it 2 times, first on Thursday, October 1, 2026."));
    }
}
