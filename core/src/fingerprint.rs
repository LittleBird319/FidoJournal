//! Telling whether two entries are the same, so imports never make duplicates.

use std::{collections::HashSet, sync::LazyLock};

use chrono::NaiveDateTime;
use regex::Regex;
use sha2::{Digest, Sha256};

static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));
static NOT_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}']+").expect("valid"));

/// Lowercase one letter at a time, as C#'s ToLowerInvariant does (one letter in, one letter out).
fn lower(text: &str) -> String {
    text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

/// Text with the small differences between programs taken out: curly and straight quotes, kinds
/// of space, line breaks, capital letters. Two copies of the same entry give the same text.
pub fn normal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201b}' | '\u{2032}' => out.push('\''),
            '\u{201c}' | '\u{201d}' | '\u{201f}' | '\u{2033}' => out.push('"'),
            '\u{2013}' | '\u{2014}' => out.push('-'),
            '\u{2026}' => out.push_str("..."),
            '\u{00a0}' | '\u{202f}' | '\u{2009}' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    lower(SPACES.replace_all(&out, " ").trim())
}

/// The same date, time (to the minute) and text always give the same fingerprint.
pub fn of(when: NaiveDateTime, text: &str) -> String {
    let key = format!("{}|{}", when.format("%Y-%m-%d %H:%M"), normal(text));
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn words(normal: &str) -> HashSet<&str> {
    NOT_WORD.split(normal).filter(|w| !w.is_empty()).collect()
}

/// Nearly the same text: one copy holds the other, or nine words in ten are shared.
pub fn similar(a: &str, b: &str) -> bool {
    let (na, nb) = (normal(a), normal(b));
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    if na.chars().count().min(nb.chars().count()) >= 20 && (na.contains(&nb) || nb.contains(&na)) {
        return true;
    }
    let (wa, wb) = (words(&na), words(&nb));
    if wa.len() < 4 || wb.len() < 4 {
        return false;
    }
    let shared = wa.iter().filter(|w| wb.contains(*w)).count();
    shared as f64 >= 0.9 * wa.len().max(wb.len()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn matches_the_csharp_fido() {
        let when = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap().and_hms_opt(17, 55, 0).unwrap();
        // Made by the C# Fido for the same entry.
        assert_eq!(
            of(when, "Walked the dog. \u{201c}Good boy\u{201d}"),
            "7e840d6c357592c32f525a8d6ed2db057948e77b230cbc6f50557e447c59004a"
        );
    }

    #[test]
    fn similar_texts() {
        assert!(similar("Went to the store today", "went to the store   today"));
        assert!(!similar("one two three four five", "six seven eight nine ten"));
        assert!(similar("A long entry about going to the park with friends", "A long entry about going to the park with friends. Then home."));
    }
}
