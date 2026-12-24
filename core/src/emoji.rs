//! Finding an emoji by a word ("dog", "laugh", "heart").

use std::sync::LazyLock;

pub struct EmojiInfo {
    pub emoji: String,
    pub name: String,
    words: Vec<String>,
}

impl EmojiInfo {
    pub fn line(&self) -> String {
        format!("{}  {}", self.name, self.emoji)
    }
}

/// Everyday words that the official names don't include.
const EXTRA: [(&str, &str); 48] = [
    ("😂", "laugh lol funny"), ("🤣", "laugh lol funny"), ("😆", "laugh"), ("❤️", "love"), ("😍", "love"), ("🥰", "love"),
    ("😘", "love kiss"), ("😊", "happy"), ("😀", "happy"), ("🙂", "happy"), ("😄", "happy"), ("😢", "sad cry"), ("😭", "sad cry"),
    ("😞", "sad"), ("☹️", "sad"), ("😡", "angry mad"), ("😠", "angry mad"), ("😤", "angry mad"), ("👍", "yes ok good like"),
    ("👎", "no bad"), ("🎉", "party celebrate"), ("🥳", "party celebrate birthday"), ("🎂", "birthday"), ("🙏", "thanks please pray"),
    ("😴", "tired sleep"), ("🥱", "tired"), ("🤒", "sick"), ("🤢", "sick"), ("🤧", "sick cold"), ("🐾", "paw dog"),
    ("🦴", "bone dog"), ("☕", "coffee"), ("🎮", "game gaming"), ("📖", "book read reading"), ("🎵", "music song"),
    ("🎶", "music song"), ("📺", "tv television watching"), ("🌧️", "rain"), ("❄️", "snow cold"), ("☀️", "sun sunny"),
    ("😬", "awkward nervous"), ("🤔", "think hmm"), ("😱", "scared shock"), ("🤗", "hug"), ("💤", "sleep"), ("🔥", "fire hot"),
    ("🎄", "christmas tree"), ("🎅", "christmas santa"),
];

pub static ALL: LazyLock<Vec<EmojiInfo>> = LazyLock::new(|| {
    include_str!("../data/emoji.txt")
        .lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split('\t').collect();
            if p.len() < 2 {
                return None;
            }
            let mut words: Vec<String> = p[1].to_lowercase().split(' ').map(str::to_owned).collect();
            if let Some(also) = p.get(2) {
                for a in also.split('|').filter(|a| !a.chars().any(|c| c.is_ascii_digit())) {
                    words.extend(a.trim().to_lowercase().split(' ').map(str::to_owned));
                }
            }
            if let Some((_, more)) = EXTRA.iter().find(|(e, _)| *e == p[0]) {
                words.extend(more.split(' ').map(str::to_owned));
            }
            words.retain(|w| !w.is_empty());
            words.dedup();
            Some(EmojiInfo { emoji: p[0].to_owned(), name: p[1].to_owned(), words })
        })
        .collect()
});

fn score(e: &EmojiInfo, terms: &[String]) -> i32 {
    let mut total = 0;
    for t in terms {
        let best = e
            .words
            .iter()
            .map(|w| if w == t { 3 } else if w.starts_with(t.as_str()) { 2 } else if t.len() >= 3 && w.contains(t.as_str()) { 1 } else { 0 })
            .max()
            .unwrap_or(0);
        if best == 0 {
            return 0;
        }
        total += best;
    }
    if e.name.eq_ignore_ascii_case(&terms.join(" ")) {
        total += 5;
    }
    total
}

/// Emojis matching every word typed, best first.
pub fn search(typed: &str) -> Vec<&'static EmojiInfo> {
    let terms: Vec<String> = typed.to_lowercase().split_whitespace().map(str::to_owned).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(&EmojiInfo, i32)> = ALL.iter().map(|e| (e, score(e, &terms))).filter(|(_, s)| *s > 0).collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.name.len().cmp(&b.0.name.len())));
    found.into_iter().take(300).map(|(e, _)| e).collect()
}

pub fn find(emoji: &str) -> Option<&'static EmojiInfo> {
    ALL.iter().find(|e| e.emoji == emoji)
}

/// Puts an emoji first in the recent list (kept to 24).
pub fn used(recent: &mut Vec<String>, emoji: &str) {
    recent.retain(|e| e != emoji);
    recent.insert(0, emoji.to_owned());
    recent.truncate(24);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds() {
        assert!(ALL.len() > 1800);
        assert_eq!(search("laugh")[0].emoji, "😂".to_owned().as_str().to_owned().as_str().to_owned());
        assert!(search("dog").iter().any(|e| e.emoji == "🐕" || e.emoji == "🐶"));
        assert!(search("zzqx").is_empty());
    }
}
