//! Date math for Fido's brain. Small models are poor at adding years, so when an older entry
//! says how old someone is, how long something has gone on, or how long ago something was,
//! Fido works out what that means today and puts the answer beside the entry.

use chrono::{Datelike, NaiveDateTime};
use regex::Regex;
use std::sync::LazyLock;

const NUMBER: &str = r"(?P<n>\d{1,3}|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)";

static AGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)\b(?P<all>(?:is|was|am|are|turned|turns|turning|be|being|now|just|only)\s+(?:about\s+|almost\s+|nearly\s+)?{NUMBER}\s*(?:years?\s+old|yrs?\s+old|y/?o)\b|{NUMBER2}[- ]years?[- ]old\b|(?:turned|turns|turning)\s+{NUMBER3}\b(?:\s+(?:today|yesterday|this\s+(?:week|month|year)|next\s+(?:week|month))\b)?)", NUMBER2 = NUMBER.replace("?P<n>", "?P<n2>"), NUMBER3 = NUMBER.replace("?P<n>", "?P<n3>"))).expect("valid")
});

static SPAN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)\b(?P<all>(?:for|been|it's been|its been|it has been)\s+(?:about\s+|almost\s+|nearly\s+|over\s+)?{NUMBER}\s+(?P<u>years?|months?)(?:\s+now)?|{NUMBER2}\s+(?P<u2>years?|months?)\s+(?:ago|married|together|sober|clean))\b", NUMBER2 = NUMBER.replace("?P<n>", "?P<n2>"))).expect("valid")
});

fn number(s: &str) -> Option<i64> {
    if let Ok(n) = s.parse() {
        return Some(n);
    }
    let words = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty",
    ];
    let s = s.to_lowercase();
    if let Some(i) = words.iter().position(|w| *w == s) {
        return Some(i as i64);
    }
    ["thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"].iter().position(|w| *w == s).map(|i| (i as i64 + 3) * 10)
}

/// Whole months from one day to another.
fn months(from: NaiveDateTime, to: NaiveDateTime) -> i64 {
    let mut m = (i64::from(to.year()) - i64::from(from.year())) * 12 + i64::from(to.month()) - i64::from(from.month());
    if to.day() < from.day() {
        m -= 1;
    }
    m.max(0)
}

fn amount(n: i64, unit: &str) -> String {
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// How long ago, in plain words: "4 years", "1 year and 3 months", "7 months".
fn elapsed(m: i64) -> String {
    let (y, r) = (m / 12, m % 12);
    match (y, r) {
        (0, r) => amount(r, "month"),
        (y, 0) => amount(y, "year"),
        (y, r) if y < 3 => format!("{} and {}", amount(y, "year"), amount(r, "month")),
        (y, _) => format!("about {}", amount(y, "year")),
    }
}

/// The name just before a match, like Rosie in "My niece Rosie turned ten": the last capitalized word in the few
/// words before it, leaving out words that start sentences or aren't names.
fn who(text: &str, start: usize) -> Option<String> {
    const NOT: &[&str] = &["I", "My", "Our", "The", "We", "She", "He", "It", "They", "Today", "This", "That", "And", "But", "So", "A", "An", "Fido", "Now", "Just"];
    let before = &text[..start];
    let sentence = before.rsplit(['.', '!', '?', '\n']).next().unwrap_or(before);
    sentence
        .split_whitespace()
        .rev()
        .take(4)
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\''))
        .map(|w| w.trim_end_matches("'s").trim_end_matches("’s"))
        .find(|w| w.chars().next().is_some_and(char::is_uppercase) && w.len() > 1 && !NOT.contains(w))
        .map(str::to_owned)
}

/// Plain sentences of what an entry's numbers mean today, like "Rosie turned ten on December 20, 2022, so Rosie
/// is about 14 years old now." Empty when nothing needs working out.
pub fn facts(text: &str, written: NaiveDateTime, now: NaiveDateTime) -> Vec<String> {
    let m = months(written, now);
    let mut out = Vec::new();
    if m < 12 {
        return out;
    }
    let on = crate::datetext::date_only(written.date());
    for c in AGE.captures_iter(text) {
        let Some(n) = c.name("n").or(c.name("n2")).or(c.name("n3")).and_then(|n| number(n.as_str())) else { continue };
        if !(1..120).contains(&n) {
            continue;
        }
        let all = c.name("all").expect("always");
        let said = all.as_str().trim();
        let line = match who(text, all.start()) {
            Some(name) => format!("{name}: \"{said}\" was written on {on}, so {name} is about {} old now.", amount(n + m / 12, "year")),
            None => format!("\"{said}\" was written on {on}, so that age is about {} now.", amount(n + m / 12, "year")),
        };
        out.push(line);
    }
    out.dedup();
    out
}

/// The notes to put after an entry written at `written`, or an empty string when nothing in it needs working out
/// or it's too recent to matter.
pub fn notes(text: &str, written: NaiveDateTime, now: NaiveDateTime) -> String {
    let m = months(written, now);
    if m < 1 {
        return String::new();
    }
    let mut out: Vec<String> = Vec::new();
    for c in AGE.captures_iter(text) {
        let Some(n) = c.name("n").or(c.name("n2")).or(c.name("n3")).and_then(|n| number(n.as_str())) else { continue };
        // Older than a year, so the age has really changed; "turned 10" without "years old" counts too.
        if !(1..120).contains(&n) || m < 12 {
            continue;
        }
        if c.name("n3").is_some() && n > 100 {
            continue;
        }
        let said = c.name("all").map_or("", |a| a.as_str()).trim();
        out.push(format!("\"{said}\" means about {} now", amount(n + m / 12, "year")));
    }
    for c in SPAN.captures_iter(text) {
        let Some(n) = c.name("n").or(c.name("n2")).and_then(|n| number(n.as_str())) else { continue };
        let unit = c.name("u").or(c.name("u2")).map_or("", |u| u.as_str()).to_lowercase();
        let then = if unit.starts_with("year") { n * 12 } else { n };
        let total = then + m;
        let said = c.name("all").map_or("", |a| a.as_str()).trim();
        let now_words = if total % 12 == 0 || total >= 36 { amount((total + 6) / 12, "year") } else if total < 12 { amount(total, "month") } else { elapsed(total) };
        out.push(format!("\"{said}\" means {now_words} now"));
    }
    out.dedup();
    if out.is_empty() {
        return String::new();
    }
    format!(" [Fido's date math: written {} ago, so {}.]", elapsed(m), out.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, day).unwrap().and_hms_opt(12, 0, 0).unwrap()
    }

    #[test]
    fn works_out_ages_and_spans() {
        let now = d(2026, 12, 24);
        let n = notes("My child is ten years old today and we went bowling.", d(2022, 12, 20), now);
        assert!(n.contains("written 4 years ago"), "{n}");
        assert!(n.contains("means about 14 years now"), "{n}");
        let n = notes("She turned 10 yesterday!", d(2022, 6, 1), now);
        assert!(n.contains("about 14 years now"), "{n}");
        let n = notes("Our 9-year-old dog loves the snow.", d(2024, 1, 5), now);
        assert!(n.contains("means about 11 years now"), "{n}");
        let n = notes("We've been married for 15 years.", d(2023, 12, 1), now);
        assert!(n.contains("means 18 years now"), "{n}");
        let n = notes("I started the job 6 months ago.", d(2026, 3, 1), now);
        assert!(n.contains("means 15 months now") || n.contains("1 year and 3 months"), "{n}");
        assert_eq!(notes("She is 10 years old.", d(2026, 12, 1), now), "");
        assert_eq!(notes("Nothing to work out here.", d(2020, 1, 1), now), "");
        let f = facts("My niece Rosie turned ten today. We had cake.", d(2022, 12, 20), now);
        assert_eq!(f, vec!["Rosie: \"turned ten today\" was written on Tuesday, December 20, 2022, so Rosie is about 14 years old now."]);
        let f = facts("Today Rosie's brother Sam is 7 years old!", d(2023, 1, 2), now);
        assert!(f[0].starts_with("Sam:") && f[0].contains("about 10 years old now"), "{f:?}");
        assert!(facts("She is 7 years old.", d(2026, 6, 1), now).is_empty());
        let n = notes("He's been sober for 1 month.", d(2026, 11, 1), now);
        assert!(n.contains("written 1 month ago") && n.contains("means 2 months now"), "{n}");
    }
}
