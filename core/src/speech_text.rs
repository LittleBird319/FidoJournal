//! Tidying what the speech engine heard: its line breaks and noise markers, and filler words.

use regex::{Captures, Regex, RegexBuilder};

pub const DEFAULT_FILLERS: [&str; 9] = ["um", "umm", "uh", "uhh", "er", "erm", "hmm", "mm", "ah"];

fn re(pattern: &str) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(true).build().expect("valid pattern")
}

/// Puts the engine's lines back together into ordinary sentences, and drops its noise markers like [BLANK_AUDIO].
pub fn tidy(raw: &str) -> String {
    let s = re(r"\[[A-Z_ ]+\]|\((?:music|silence|inaudible|blank audio)\)").replace_all(raw, "");
    let s = Regex::new(r"\s*\r?\n\s*").expect("valid").replace_all(&s, " ");
    let s = Regex::new(r"[ \t]{2,}").expect("valid").replace_all(&s, " ");
    s.trim().to_owned()
}

/// Takes filler words out of transcribed speech ("um", "uh"...), with the commas around them, and
/// tidies the spaces. Whole words only: "umbrella" and "her" are untouched.
pub fn remove_fillers(text: &str, words: &[String]) -> String {
    let mut list: Vec<String> = if words.is_empty() { DEFAULT_FILLERS.iter().map(|w| (*w).to_owned()).collect() } else { words.to_vec() };
    list = list.into_iter().map(|w| w.trim().to_owned()).filter(|w| !w.is_empty()).collect();
    if list.is_empty() || text.is_empty() {
        return text.to_owned();
    }
    list.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
    let alt = list.iter().map(|w| regex::escape(w)).collect::<Vec<_>>().join("|");
    // ", um," in the middle of a sentence; then a filler starting a sentence (what follows gets a
    // capital); then any other.
    let s = re(&format!(r",\s*\b(?:{alt})\b[.,]*([\s,.!?]|$)")).replace_all(text, "$1");
    let s = re(&format!(r"(^|[.!?]\s+)\b(?:{alt})\b[,.]*\s*(\w?)"))
        .replace_all(&s, |c: &Captures| format!("{}{}", &c[1], c[2].to_uppercase()));
    let s = re(&format!(r"\s*\b(?:{alt})\b,?")).replace_all(&s, "");
    let s = Regex::new(r"[ \t]{2,}").expect("valid").replace_all(&s, " ");
    let s = Regex::new(r"\s+([,.!?])").expect("valid").replace_all(&s, "$1");
    s.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidies_engine_output() {
        assert_eq!(tidy(" Hello there.\n [BLANK_AUDIO]\n How are you?\n"), "Hello there. How are you?");
        assert_eq!(tidy("(music) Hi"), "Hi");
    }

    #[test]
    fn removes_fillers() {
        let none: Vec<String> = Vec::new();
        assert_eq!(remove_fillers("Um, I went to the store, uh, and bought milk.", &none), "I went to the store and bought milk.");
        assert_eq!(remove_fillers("I took my umbrella. Uh so it rained.", &none), "I took my umbrella. So it rained.");
        assert_eq!(remove_fillers("Her dog, um, er, barked.", &none), "Her dog barked.");
        assert_eq!(remove_fillers("Um", &none), "");
        // These match what the C# Fido gives for the same words.
        assert_eq!(remove_fillers("Well, um.", &none), "Well");
        assert_eq!(remove_fillers("Hmm, hmm, okay! Ah, yes, uh", &none), "Okay! Yes");
        assert_eq!(remove_fillers("like, you know, fine", &["like".into()]), "You know, fine");
    }
}
