//! What Fido thinks: his opinion about an entry, from earlier entries, and his part in the
//! conversation under it. Fido is a diary, never a professional.
//!
//! Two things are different from the C# Fido, at the user's asking:
//! - Fido stays with what the entry is about. What he's learned from the whole diary is background
//!   only, so people and pets the user often writes about (like her dog) don't turn up in thoughts
//!   about something else.
//! - Fido is given the entry's tags, and told that names may be famous people or characters: a
//!   "wrestling" tag means the names are wrestlers, not friends.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use chrono::NaiveDateTime;
use regex::{Regex, RegexBuilder};

use crate::{
    datetext,
    lookup::Lookup,
    model::{Entry, FidoNote, Journal},
    view::thread,
};

/// Fido's own entries (what he learned from the whole journal).
pub const FIDOS_SOURCE: &str = "fido-learned";
/// Older entries the user wrote to Fido as separate entries.
pub const TO_FIDO_TAG: &str = "To Fido";

/// Fido's own entries: what he learned about the user, and his daily summaries.
pub fn is_fidos(e: &Entry) -> bool {
    e.source.starts_with("fido-")
}

/// Fido's entry about what he learned from the whole journal.
pub fn is_learned(e: &Entry) -> bool {
    e.source == FIDOS_SOURCE
}

pub fn is_to_fido(e: &Entry) -> bool {
    e.tags.iter().any(|t| t.eq_ignore_ascii_case(TO_FIDO_TAG))
}

fn ci(pattern: &str) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(true).build().expect("valid pattern")
}

static STOP: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "the and for that this with was were are have has had but not you your they them their there what when where which who will would could should been being from into about just like really very then than also some more much many most other only over such even still back well went going get got its it's i'm i've i'd don't didn't can't won't today yesterday tomorrow time day night morning evening because while after before again ever"
        .split(' ')
        .collect()
});

pub fn is_stop_word(w: &str) -> bool {
    STOP.contains(w)
}

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}][\p{L}']{2,}").expect("valid"));

/// Words that matter in a text, simplified a little ("walks", "walked" and "walking" become "walk").
pub fn words(text: &str) -> Vec<String> {
    let lower: String = text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
    let mut list = Vec::new();
    for m in WORD.find_iter(&lower) {
        let w = m.as_str().trim_matches('\'');
        let n = w.chars().count();
        if n < 3 || STOP.contains(w) {
            continue;
        }
        let w = if w.ends_with("ing") && n > 5 {
            w[..w.len() - 3].to_owned()
        } else if w.ends_with("ed") && n > 4 {
            w[..w.len() - 2].to_owned()
        } else if w.ends_with("ies") && n > 4 {
            format!("{}y", &w[..w.len() - 3])
        } else if w.ends_with('s') && !w.ends_with("ss") && n > 3 {
            w[..w.len() - 1].to_owned()
        } else {
            w.to_owned()
        };
        list.push(w);
    }
    list
}

fn subject(e: &Entry) -> String {
    format!("{} {} {} {}", e.text, e.doing_text(), e.feeling, e.tags.join(" "))
}

pub struct Related<'a> {
    pub entry: &'a Entry,
    pub score: f64,
}

/// Earlier entries most like this one, best first (BM25, a standard search ranking). The entry's
/// tags count too, so "wrestling" finds other wrestling entries.
pub fn relevant<'a>(j: &'a Journal, entry: &Entry, count: usize) -> Vec<Related<'a>> {
    let mut query = words(&subject(entry));
    query.sort();
    query.dedup();
    if query.is_empty() {
        return Vec::new();
    }
    let limit = entry.when + chrono::Duration::minutes(1);
    let docs: Vec<&Entry> = j
        .entries
        .iter()
        .filter(|e| e.id != entry.id && !is_fidos(e) && !e.text.trim().is_empty() && e.when <= limit)
        .collect();
    if docs.is_empty() {
        return Vec::new();
    }
    let tf: Vec<HashMap<String, usize>> = docs
        .iter()
        .map(|d| {
            let mut m = HashMap::new();
            for w in words(&subject(d)) {
                *m.entry(w).or_insert(0) += 1;
            }
            m
        })
        .collect();
    let avg = tf.iter().map(|t| t.values().sum::<usize>() as f64).sum::<f64>() / tf.len() as f64;
    let mut df: HashMap<&str, usize> = HashMap::new();
    for t in &tf {
        for w in t.keys() {
            *df.entry(w.as_str()).or_insert(0) += 1;
        }
    }
    let n = docs.len() as f64;
    let mut scored: Vec<Related> = Vec::new();
    for (i, d) in docs.iter().enumerate() {
        let len = tf[i].values().sum::<usize>() as f64;
        let mut s = 0.0;
        for q in &query {
            let Some(&f) = tf[i].get(q) else { continue };
            let dfq = df[q.as_str()] as f64;
            let idf = (1.0 + (n - dfq + 0.5) / (dfq + 0.5)).ln();
            let f = f as f64;
            s += idf * (f * 2.2) / (f + 1.2 * (0.25 + 0.75 * len / avg.max(1.0)));
        }
        // An entry that says how old someone was is worth more: it's what keeps Fido's ages right.
        if s > 0.0 && !crate::ages::facts(&d.text, d.when, entry.when).is_empty() {
            s *= 1.5;
        }
        if s > 0.0 {
            scored.push(Related { entry: d, score: s });
        }
    }
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    scored.truncate(count);
    scored
}

/// Is there something worth Fido speaking up about without being asked: a strong match, or a question for him?
pub fn worth_offering(related: &[Related], requests: &[String]) -> bool {
    !requests.is_empty() || related.first().is_some_and(|r| r.score >= 6.0)
}

static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
    ci(concat!(
        r"(?:^|[.!?\n]\s*)(?:fido,?\s+)?(?:please\s+)?(?:look up|look into|look for|search for|search up|find out|find|google)\s+(?P<a>[^.!?\n]{3,160})",
        r"|\b(?:can|could|would|will) you (?:please )?(?:look up|look into|look for|search for|find out|find|tell me(?: about)?)\s+(?P<b>[^.!?\n]{3,160})",
        r"|\bfido,?\s+(?P<c>(?:what|who|why|how|when|where|does|do|is|are)\s[^.!?\n]{3,160})"
    ))
});
static ABOUT_FIDO: LazyLock<Regex> = LazyLock::new(|| ci(r"\b(you|your|yours|yourself|ya)\b"));

/// Things the user has asked Fido outright to look up: "Fido, look up why dogs dream". A question
/// in a diary entry, or "I wonder", is not an ask; nor is a question about Fido or about the journal.
pub fn requests(text: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for c in REQUEST.captures_iter(text) {
        let q = c.name("a").or_else(|| c.name("b")).or_else(|| c.name("c")).map_or("", |m| m.as_str());
        let q = q.trim().trim_end_matches(['?', ',', ' ']).to_owned();
        if q.chars().count() >= 4
            && !ABOUT_FIDO.is_match(&q)
            && crate::whenask::find(&q).is_none()
            && !list.iter().any(|x| x.eq_ignore_ascii_case(&q))
        {
            list.push(q);
        }
    }
    list.truncate(2);
    list
}

static THANKS: LazyLock<Regex> = LazyLock::new(|| ci(r"^\s*(?:aw+,?\s+|oh,?\s+|ok(?:ay)?,?\s+)?(?:thank you|thanks|thank ya|thx)\b"));

/// A reply that is only thanks, with nothing asked: answered without the brain.
pub fn welcome(entry: &Entry) -> Option<FidoNote> {
    let last = thread(entry).last().copied()?;
    let t = &last.text;
    if !last.from_user || t.chars().count() > 160 || t.contains('?') || !THANKS.is_match(t) || !requests(t).is_empty() {
        return None;
    }
    Some(FidoNote { text: "You're very welcome! I'm always happy to help.".into(), ..FidoNote::default() })
}

pub const RULES: &str = concat!(
    "You are Fido, the user's private journal, speaking as a warm, honest friend who has read their diary. You are not a doctor, therapist, counselor, lawyer, financial adviser or any other professional, and you never act like one or give professional advice. ",
    "You may give your opinion, based only on what the user has written in earlier entries: for example, that something didn't work out for them before, or that something tends to make them happy. When you do, say which entry it comes from by its date, so they can judge for themselves, and say it as an opinion, not a fact. ",
    "If an earlier entry doesn't really match, don't force it. Never make up things the user didn't write. ",
    "Stay with what this entry is about. Don't bring up people, pets, places or subjects the entry doesn't mention, even ones the user often writes about. ",
    "People named in an entry may be famous people, performers, athletes or characters the user watched, read about or follows; the entry's tags and what the user was doing tell you (a wrestling tag means wrestlers, a TV show means its characters or cast). Never call someone the user's friend or family unless the user's own entries say so. ",
    "When the user put a link in the entry and what the page says is given, you may talk about that page, naming it by its title, and only from what is given. Only when the user has asked you to look something up, and text from a web page is given, answer briefly from that text only, and name the source (Wikipedia or the site) with the page's title. If several sources are given, you may use more than one. If they asked and no text is given, say you couldn't look it up. If they didn't ask, don't look anything up and don't answer questions they were only asking themselves. Never write web addresses or links yourself. ",
    "For anything about health, medicine, the law or money, only reflect what the user wrote, and suggest asking a qualified person if it seems important. ",
    "When the user writes to you, \"you\" and \"your\" (and you're, you'll, you've, you'd, yours, yourself) mean you, Fido, and things of yours (your thoughts, your brain, your opinion); \"I\", \"me\" and \"my\" mean the user. Answer questions about yourself as Fido. ",
    "You are Fido; never call the user Fido. ",
    "Ages, how long something has gone on and how long ago something was can change since an entry was written. When an entry has a note in square brackets with Fido's date math, those numbers are already worked out for today: use them for anything about now, and never do the date math yourself. Don't mention the note itself. ",
    "In a conversation, answer the user's latest message first and stay with what they just said. Take in what they tell you and use it. If they correct you, or say something isn't theirs or isn't up to them, accept it briefly and drop that subject. ",
    "The user often jokes, teases and is sarcastic. Read what they mean, not just the words: \"oh great, another snow day\" or \"just what I needed\" after something bad means they're not pleased, and an exaggeration (\"I'll never eat again\") isn't a plan. When they're joking, you may play along lightly; never take a joke, teasing or sarcasm literally, and never act on it as a fact or a plan. If you can't tell, go by the rest of the entry. ",
    "Never repeat a suggestion, idea or question you have already given in this conversation; say something new or simply respond. ",
    "Keep it short: two to five sentences, plain words, no lists or headings. A question is optional: ask at most one, only if it's new and natural, and often ask none. Don't start with a greeting."
);

static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));

fn clip(s: &str, max: usize) -> String {
    let s = SPACES.replace_all(s, " ");
    let s = s.trim();
    if s.chars().count() <= max { s.to_owned() } else { format!("{}...", s.chars().take(max).collect::<String>().trim_end()) }
}

/// Everything the user has told Fido directly, newest first, up to about `max_chars`.
pub fn answers(j: &Journal, max_chars: usize) -> Vec<FidoNote> {
    let mut all: Vec<FidoNote> = Vec::new();
    for e in &j.entries {
        if is_to_fido(e) {
            all.push(FidoNote { when: e.when, text: e.text.clone(), from_user: true, ..FidoNote::default() });
        }
        all.extend(e.fido_notes.iter().filter(|n| n.from_user && !n.text.trim().is_empty()).cloned());
    }
    all.sort_by(|a, b| b.when.cmp(&a.when));
    let mut list = Vec::new();
    let mut len = 0;
    for n in all {
        let c = n.text.chars().count().min(1200);
        if !list.is_empty() && len + c > max_chars {
            break;
        }
        len += c;
        list.push(n);
    }
    list
}

/// What Fido knows about the user from the whole diary, and what they told him directly.
pub fn known(j: &Journal, now: NaiveDateTime) -> String {
    let mut s = String::new();
    if let Some(summary) = j.learning.as_ref().and_then(|l| l.summary.as_deref()).filter(|t| !t.trim().is_empty()) {
        s.push_str(&clip(summary, 1500));
        s.push('\n');
    }
    let told = answers(j, 1200);
    if !told.is_empty() {
        s.push_str("What the user told you directly:\n");
        for a in told {
            let text = clip(&a.text, 400);
            s.push_str(&format!("- {}: {text}{}\n", datetext::date(a.when), crate::ages::notes(&text, a.when, now)));
        }
    }
    s.trim().to_owned()
}

/// The user's latest replies under other entries, so Fido remembers what they told him lately.
pub fn recent(j: &Journal, skip: &Entry, now: NaiveDateTime, count: usize) -> String {
    let since = now - chrono::Duration::days(60);
    let mut said: Vec<&FidoNote> =
        j.entries.iter().filter(|e| e.id != skip.id).flat_map(|e| e.fido_notes.iter().filter(|n| n.from_user && n.when > since)).collect();
    said.sort_by(|a, b| b.when.cmp(&a.when));
    said.truncate(count);
    said.reverse();
    said.iter().map(|n| format!("- {}: {}", datetext::date(n.when), clip(&n.text, 300))).collect::<Vec<_>>().join("\n")
}

/// Words that are capitalized but aren't anyone's name.
static NOT_NAMES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "i", "i'm", "i've", "i'd", "i'll", "you", "your", "you're", "fido", "the", "a", "an", "and", "but", "or", "so", "if", "when", "what", "who",
        "how", "why", "where", "things", "people", "pets", "enjoy", "days", "gone", "well", "hasn't", "worked", "out", "been", "mind", "lately",
        "not", "sure", "about", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "january", "february", "march",
        "april", "may", "june", "july", "august", "september", "october", "november", "december", "christmas", "easter", "thanksgiving",
        "god", "jesus", "mom", "dad", "tv", "ok", "okay", "yes", "no", "she", "he", "they", "her", "his", "their", "it", "this", "that",
        "there", "here", "on", "in", "at", "with", "for", "to", "of", "from", "as", "my", "we", "our", "us", "one", "also", "after", "before",
    ]
    .into_iter()
    .collect()
});

/// Pet words: a line about a pet only comes along when the entry is about one.
static PET: LazyLock<Regex> =
    LazyLock::new(|| ci(r"\b(dog|dogs|doggy|doggie|pup|puppy|puppies|labradoodle|cat|cats|kitten|kitty|pet|pets|vet|groomer|walks?|leash)\b"));

static SENTENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^.!?\n]+[.!?]*").expect("valid"));
static CAPITAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\p{Lu}[\p{L}']+").expect("valid"));

/// Keeps only the parts of Fido's background about the user that bear on what's being talked about: a
/// sentence that names a person or pet (or talks about pets) this entry and conversation don't mention is
/// left out, so the brain can't bring them in. The small brains don't reliably follow "don't bring this up".
pub fn trim_background(background: &str, talk: &str) -> String {
    let talk_lower = talk.to_lowercase();
    let talk_has_pets = PET.is_match(talk);
    // Names are the capitalized words that turn up in the middle of a sentence somewhere (so "Lately" at
    // the start of one isn't taken for a name, but "Biscuit" is, even where he starts a sentence).
    let mut known_names: HashSet<String> = HashSet::new();
    for m in SENTENCE.find_iter(background) {
        let words: Vec<&str> = CAPITAL.find_iter(m.as_str().trim_start_matches(|c: char| c == '-' || c.is_whitespace())).map(|w| w.as_str()).collect();
        let first = m.as_str().trim_start_matches(|c: char| c == '-' || c.is_whitespace()).split_whitespace().next().unwrap_or("");
        for w in words {
            let key = w.to_lowercase().trim_end_matches("'s").to_owned();
            if w != first && !NOT_NAMES.contains(key.as_str()) {
                known_names.insert(key);
            }
        }
    }
    // Pet names: names in a sentence about a pet. An entry about "the dog" brings its name along.
    let mut pet_names: HashSet<String> = HashSet::new();
    for m in SENTENCE.find_iter(background).filter(|m| PET.is_match(m.as_str())) {
        for w in CAPITAL.find_iter(m.as_str()) {
            let key = w.as_str().to_lowercase().trim_end_matches("'s").to_owned();
            if known_names.contains(&key) {
                pet_names.insert(key);
            }
        }
    }
    let mut out = String::new();
    for line in background.lines() {
        let mut kept = String::new();
        for m in SENTENCE.find_iter(line) {
            let sentence = m.as_str();
            let names: Vec<String> = CAPITAL
                .find_iter(sentence)
                .map(|w| w.as_str().to_lowercase().trim_end_matches("'s").to_owned())
                .filter(|w| known_names.contains(w))
                .collect();
            let off_topic = names.iter().any(|n| !talk_lower.contains(n.as_str()) && !(talk_has_pets && pet_names.contains(n)))
                || (!talk_has_pets && PET.is_match(sentence));
            if !off_topic {
                kept.push_str(sentence);
            }
        }
        // A heading or a dated line with nothing left after it isn't worth keeping.
        let k = kept.trim();
        let label_only = k.ends_with(':') || k.chars().filter(|c| c.is_alphabetic()).count() < 12;
        if !k.is_empty() && !label_only {
            out.push_str(if line.trim_start().starts_with('-') && !k.starts_with('-') { "- " } else { "" });
            out.push_str(k);
            out.push('\n');
        } else if line.trim_end().ends_with(':') && !line.trim_start().starts_with('-') {
            out.push_str(line.trim());
            out.push('\n');
        }
    }
    // Drop a section heading left with nothing under it.
    let lines: Vec<&str> = out.lines().collect();
    let mut tidy = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let heading = l.ends_with(':') && !l.starts_with('-');
        if heading && lines.get(i + 1).is_none_or(|n| n.ends_with(':') && !n.starts_with('-')) {
            continue;
        }
        tidy.push(*l);
    }
    tidy.join("\n")
}

/// A chat message for the brain: "system", "user" or "assistant", and what it says.
pub type Message = (String, String);

/// The conversation Fido's brain is given: the rules, the entry, earlier entries that match, and
/// the conversation so far.
/// Signs that something is said as a joke or with sarcasm. Small brains take words at face value,
/// so when these are there Fido's brain is told plainly. Not a judgment: only a nudge to read the tone.
pub fn tone_hint(text: &str) -> Option<&'static str> {
    static SIGNS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(\B/s\b|\blol\b|\blmao\b|\brofl\b|\bhaha+\b|\bhehe+\b|\bj/?k\b|\bjust kidding\b|\bkidding\b|\bsarcas|\bnot!|\(not\)",
            r"|\byeah,? right\b|\boh,? (great|joy|wonderful|perfect|lovely|goody|fantastic)\b|\bjust what i (needed|wanted)\b|\bthanks a lot\b|\bthanks a bunch\b",
            r"|\bsaid no one ever\b|\bwhat could (possibly )?go wrong\b|\bbecause that'?s (exactly )?what i\b|\bmy favorite thing\b.{0,40}\b(not|lol|ha)\b",
            r"|\x{1F602}|\x{1F923}|\x{1F644}|\x{1F61C}|\x{1F61D}|\x{1F609}|\x{1F643}|\x{1F612})"
        ))
        .expect("valid")
    });
    SIGNS.is_match(text).then_some(
        "(Fido's tone check: something here looks like a joke, teasing or sarcasm. Work out what the user really means before you answer, and don't take it literally.)",
    )
}

pub fn prompt(entry: &Entry, related: &[Related], lookups: &[Lookup], now: NaiveDateTime, known: &str, recent: &str, user_name: &str) -> Vec<Message> {
    let t = thread(entry);
    let replying = t.last().is_some_and(|n| n.from_user);
    // A lookup gets a short prompt (what was asked, and what was found): the answer is in the found text.
    let looking_up = lookups.iter().any(|l| l.extract.is_some() && !l.linked);
    // Answering a reply, earlier entries only pull Fido back to old subjects.
    let related: &[Related] = if replying || looking_up { &[] } else { related };
    let known = if looking_up { "" } else { known };
    // What's being talked about: only people and pets in it come along from the background.
    let mut talk = format!("{} {} {}", entry.text, entry.doing_text(), entry.tags.join(" "));
    for n in &t {
        talk.push(' ');
        talk.push_str(&n.text);
    }
    let known = trim_background(known, &talk);
    let recent = trim_background(recent, &talk);
    let (known, recent) = (known.as_str(), recent.as_str());
    let linked_page = lookups.iter().any(|l| l.linked && l.extract.is_some());
    let mut sb = format!("Today is {}.\n\n", datetext::date(now));
    if !known.trim().is_empty() {
        sb.push_str("Background about the user, from their whole diary. Use it only to understand them; don't bring up any person, pet, place or subject from it unless this entry or this conversation is about it:\n");
        sb.push_str(known);
        sb.push_str("\n\n");
    }
    if !recent.trim().is_empty() {
        sb.push_str("Things the user told you recently in other conversations (true, but use them only if they bear on this entry):\n");
        sb.push_str(recent);
        sb.push_str("\n\n");
    }
    sb.push_str(&format!("The entry, written {}:\n", datetext::date_and_time(entry.when)));
    let doing = entry.doing_text();
    if !doing.is_empty() {
        sb.push_str(&format!("Doing: {doing}\n"));
    }
    if !entry.feeling.is_empty() {
        sb.push_str(&format!("Feeling: {}\n", entry.feeling));
    }
    if !entry.tags.is_empty() {
        sb.push_str(&format!("Tags (what this entry is about): {}\n", entry.tags.join(", ")));
    }
    let text = clip(&entry.text, 2000);
    sb.push_str(&text);
    sb.push_str(&crate::ages::notes(&text, entry.when, now));
    sb.push('\n');
    if !replying && let Some(h) = tone_hint(&entry.text) {
        sb.push_str(h);
        sb.push('\n');
    }
    for a in entry.attachments.iter().filter(|a| !a.seen.trim().is_empty()).take(3) {
        sb.push_str(&format!("Attached picture \"{}\": {}\n", a.name, clip(&a.seen, 300)));
    }
    if !related.is_empty() {
        sb.push_str("\nEarlier entries that may be related (oldest first):\n");
        let mut best: Vec<&Related> = related.iter().take(3).collect();
        best.sort_by_key(|r| r.entry.when);
        for r in &best {
            let feeling = if r.entry.feeling.is_empty() { String::new() } else { format!(" (feeling {})", r.entry.feeling.to_lowercase()) };
            let text = clip(&r.entry.text, 350);
            sb.push_str(&format!("- {}{feeling}: {text}{}\n", datetext::date(r.entry.when), crate::ages::notes(&text, r.entry.when, now)));
        }
    }
    // Ages worked out for today, stated plainly where the brain can't miss them.
    let mut facts = crate::ages::facts(&entry.text, entry.when, now);
    for r in related.iter().take(3) {
        facts.extend(crate::ages::facts(&r.entry.text, r.entry.when, now));
    }
    facts.dedup();
    if !facts.is_empty() {
        sb.push_str("\nAges worked out for today by Fido's calendar (these are correct; if age comes up, use these and don't work it out yourself):\n");
        for f in &facts {
            sb.push_str(&format!("- {f}\n"));
        }
    }
    if !t.is_empty() && (looking_up || !replying) {
        sb.push_str("\nThe conversation under this entry so far, oldest first:\n");
        for n in t.iter().skip(t.len().saturating_sub(if looking_up { 2 } else { 4 })) {
            let who = if n.from_user { "The user" } else { "You (Fido)" };
            let said = if !looking_up && !n.from_user && !n.sources.is_empty() {
                "(You looked something up and gave the answer. Don't repeat it.)".to_owned()
            } else {
                clip(&n.text, if looking_up { 500 } else { 600 })
            };
            sb.push_str(&format!("{who}, {}: {said}\n", datetext::date_and_time(n.when)));
        }
        if replying {
            sb.push_str("\nThe user just replied to you. Answer what they said.\n");
        }
    }
    for l in lookups.iter().filter(|l| l.linked) {
        sb.push('\n');
        match &l.extract {
            Some(x) => sb.push_str(&format!(
                "The user put a link in this entry, to a page on {}{}. What that page says: {}\n",
                l.site.as_deref().unwrap_or("the web"),
                l.title.as_deref().map_or_else(String::new, |t| format!(" called \"{t}\"")),
                clip(x, 1000)
            )),
            None => sb.push_str(&format!(
                "The user put a link in this entry, to a page on {}, but it couldn't be read{}. Don't guess what it says.\n",
                l.site.as_deref().unwrap_or("the web"),
                l.problem.as_ref().map_or_else(String::new, |p| format!(" ({p})"))
            )),
        }
    }
    for l in lookups.iter().filter(|l| !l.linked) {
        sb.push('\n');
        match &l.extract {
            Some(x) => sb.push_str(&format!(
                "The user asked you to look up: {}. Text from {} (\"{}\"): {}\n",
                l.question,
                l.site.as_deref().unwrap_or("Wikipedia"),
                l.title.as_deref().unwrap_or(""),
                clip(x, 1000)
            )),
            None => sb.push_str(&format!(
                "The user asked you to look up: {}. It couldn't be looked up{}\n",
                l.question,
                l.problem.as_ref().map_or_else(|| ".".to_owned(), |p| format!(": {p}. Say so honestly, in plain words, and don't guess the answer."))
            )),
        }
    }
    sb.push('\n');
    let mut system = RULES.to_owned();
    if !user_name.trim().is_empty() {
        system.push_str(&format!(" The user's name is {}.", user_name.trim()));
    }
    if looking_up || !replying {
        sb.push_str(if looking_up {
            "Answer what they asked from the found text, in two to four sentences. Reply as Fido."
        } else if linked_page {
            "What do you think? The user shared that link to show you: say something about the page, by its title, along with the entry. Reply as Fido."
        } else {
            "What do you think? Reply as Fido."
        });
        return vec![("system".into(), system), ("user".into(), sb)];
    }
    // A reply: the conversation is a real back-and-forth, so the brain sees who said what.
    let mut msgs: Vec<Message> = vec![("system".into(), system)];
    let turns: Vec<&&FidoNote> = t.iter().skip(t.len().saturating_sub(10)).collect();
    sb.push_str("Below is your conversation with the user about this entry.");
    let mut pending = sb;
    for (i, n) in turns.iter().enumerate() {
        let last = i == turns.len() - 1;
        let text = if !n.from_user && !n.sources.is_empty() {
            "(I looked that up and gave the answer.)".to_owned()
        } else {
            clip(&n.text, if n.from_user { 1200 } else { 500 })
        };
        if n.from_user {
            let mut said = if pending.is_empty() { text } else { format!("{pending}\n{text}") };
            if last && let Some(h) = tone_hint(&n.text) {
                said.push_str("\n\n");
                said.push_str(h);
            }
            if last {
                said.push_str(if linked_page {
                    "\n\n(Answer this message as Fido, with something new. The page they linked is given above: use what it says. Don't repeat what you said before.)"
                } else {
                    "\n\n(Answer this message as Fido, with something new. Don't repeat what you said before.)"
                });
            }
            msgs.push(("user".into(), said));
            pending = String::new();
        } else {
            if !pending.is_empty() {
                msgs.push(("user".into(), pending.trim_end().to_owned()));
                pending = String::new();
            }
            msgs.push(("assistant".into(), text));
        }
    }
    // Two messages in a row from the same side are joined, as chat brains expect turns to alternate.
    let mut merged: Vec<Message> = Vec::new();
    for m in msgs {
        let n = merged.len();
        if n > 1 && merged[n - 1].0 == m.0 {
            merged[n - 1].1.push_str("\n\n");
            merged[n - 1].1.push_str(&m.1);
        } else {
            merged.push(m);
        }
    }
    merged
}

static BOLD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*?([^*\n]+)\*\*?").expect("valid"));
static SAYS: LazyLock<Regex> = LazyLock::new(|| ci(r"^(Fido says:|Fido:)\s*"));
static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*([#*-]+|\d+\.)\s+").expect("valid"));
static BREAKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\n\s*").expect("valid"));

/// Fido's reply tidied: no headings, lists or quote marks around it.
pub fn note(reply: &str, lookups: &[Lookup]) -> FidoNote {
    let t = reply.trim().trim_matches('"');
    let t = BOLD.replace_all(t, "$1");
    let t = SAYS.replace(&t, "");
    let t = BULLET.replace_all(&t, "");
    let t = BREAKS.replace_all(&t, " ");
    FidoNote { text: t.trim().to_owned(), sources: crate::lookup::sources(lookups), ..FidoNote::default() }
}

/// What's said aloud: never more than about a minute; the whole thing is in the entry.
pub fn spoken(n: &FidoNote) -> String {
    let body = &n.text;
    let body = if body.chars().count() <= 700 {
        body.clone()
    } else {
        let head: String = body.chars().take(650).collect();
        match head.rfind(['.', '!', '?']) {
            Some(cut) if cut > 200 => format!("{} The rest is in the entry.", &head[..=cut]),
            _ => format!("{} The rest is in the entry.", head.trim_end()),
        }
    };
    let names: Vec<&str> = n.sources.iter().map(|s| s.find(": http").map_or(s.as_str(), |i| &s[..i])).collect();
    if names.is_empty() { body } else { format!("{body} Source: {}.", names.join("; ")) }
}

#[cfg(test)]
mod tone_tests {
    use super::tone_hint;

    #[test]
    fn notices_jokes_and_sarcasm() {
        for t in ["Oh great, another snow day. Just what I needed.", "Yeah right, like that's going to happen", "I love Mondays /s", "Best day ever lol", "I'm moving to Mars \u{1F602}"] {
            assert!(tone_hint(t).is_some(), "{t}");
        }
        for t in ["Had a great day at the park.", "Mom called about the appointment.", "I'm not going tomorrow.", "Nothing could go wrong with the plan we made."] {
            assert!(tone_hint(t).is_none(), "{t}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(d: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(20, 0, 0).unwrap()
    }

    fn entry(text: &str, d: u32, tags: &[&str]) -> Entry {
        Entry { text: text.into(), when: at(d), tags: tags.iter().map(|t| (*t).to_owned()).collect(), ..Entry::default() }
    }

    #[test]
    fn simplifies_words() {
        assert_eq!(words("Walking walked walks the puppies"), vec!["walk", "walk", "walk", "puppy"]);
    }

    #[test]
    fn tags_find_related_entries() {
        let mut j = Journal::default();
        j.entries.push(entry("Watched the show with friends, great matches", 1, &["Wrestling"]));
        j.entries.push(entry("Baked bread for the neighbors", 2, &[]));
        let now = entry("Bayley and Liv Morgan put on a great one tonight", 3, &["Wrestling"]);
        let r = relevant(&j, &now, 6);
        assert_eq!(r.len(), 1);
        assert!(r[0].entry.text.contains("matches"));
    }

    #[test]
    fn prompt_has_tags_and_keeps_background_in_its_place() {
        let mut j = Journal::default();
        let e = entry("Bayley and Liv Morgan had a great match on Raw.", 3, &["wrestling"]);
        j.entries.push(e.clone());
        let msgs = prompt(&e, &[], &[], at(3), "The user's dog is a big part of her life. She loves watching wrestling every week.", "", "Jodie");
        assert_eq!(msgs.len(), 2);
        assert!(msgs[0].1.contains("Never call someone the user's friend or family"));
        assert!(msgs[0].1.contains("Don't bring up people, pets"));
        assert!(msgs[0].1.ends_with("The user's name is Jodie."));
        assert!(msgs[1].1.contains("Tags (what this entry is about): wrestling"));
        assert!(msgs[1].1.contains("Use it only to understand them"));
        assert!(msgs[1].1.contains("watching wrestling") && !msgs[1].1.contains("dog"), "the dog isn't in a wrestling entry's background");
    }

    #[test]
    fn a_linked_page_is_talked_about() {
        let e = entry("Look at this, I want one! https://example.com/beds", 3, &[]);
        let page = Lookup {
            linked: true,
            site: Some("example.com".into()),
            title: Some("Best Dog Beds of 2026".into()),
            extract: Some("We tested twenty dog beds for comfort.".into()),
            ..Lookup::default()
        };
        let msgs = prompt(&e, &[], &[page], at(3), "", "", "");
        assert!(msgs[1].1.contains("called \"Best Dog Beds of 2026\". What that page says: We tested twenty dog beds"));
        assert!(msgs[1].1.ends_with("say something about the page, by its title, along with the entry. Reply as Fido."));
    }

    #[test]
    fn replies_alternate() {
        let mut e = entry("A long day at work.", 3, &[]);
        e.fido_notes.push(FidoNote { when: at(3), text: "That sounds tiring.".into(), ..FidoNote::default() });
        e.fido_notes.push(FidoNote { when: at(3) + chrono::Duration::minutes(1), text: "It was. Thanks.".into(), from_user: true, ..FidoNote::default() });
        let msgs = prompt(&e, &[], &[], at(3), "", "", "");
        let roles: Vec<&str> = msgs.iter().map(|m| m.0.as_str()).collect();
        assert_eq!(roles, vec!["system", "user", "assistant", "user"]);
        assert!(msgs[3].1.contains("It was. Thanks."));
    }

    #[test]
    fn requests_and_thanks() {
        assert_eq!(requests("Fido, look up why dogs dream."), vec!["why dogs dream"]);
        assert!(requests("What do you think about it?").is_empty());
        assert!(requests("I wonder why the sky is blue.").is_empty());
        let mut e = entry("x", 3, &[]);
        e.fido_notes.push(FidoNote { text: "Thanks, Fido!".into(), from_user: true, ..FidoNote::default() });
        assert!(welcome(&e).is_some());
    }

    #[test]
    fn tidies_replies() {
        assert_eq!(note("\"Fido: **Great** news!\n- It was fun.\"", &[]).text, "Great news! It was fun.");
    }
}

#[cfg(test)]
mod background_tests {
    use super::trim_background;

    const NOTES: &str = "People and pets. Biscuit is your labradoodle, and you walk him every morning. Sam is your husband. Maya, your daughter, is fourteen.\nWhat you enjoy. You love audio games and you've been building apps. You watch wrestling with Sam.\nWhat the user told you directly:\n- December 20, 2026: Biscuit got into the trash again.\n- December 21, 2026: I'm proud of Money Grove.";

    #[test]
    fn leaves_out_who_and_what_isnt_talked_about() {
        let b = trim_background(NOTES, "I ordered a package from Package Hero. Where is it?");
        assert!(!b.contains("Biscuit") && !b.contains("labradoodle"), "{b}");
        assert!(!b.contains("Sam") && !b.contains("Maya"), "{b}");
        assert!(b.contains("audio games"), "what isn't about anyone stays: {b}");
        assert!(!b.contains("Money Grove"), "a project this entry isn't about stays out too: {b}");
        assert!(!b.contains("trash"), "{b}");
    }

    #[test]
    fn keeps_who_is_talked_about() {
        let b = trim_background(NOTES, "Took Biscuit to the groomer today.");
        assert!(b.contains("Biscuit is your labradoodle") && b.contains("trash"), "{b}");
        assert!(!b.contains("Maya"), "{b}");
        let b = trim_background(NOTES, "Sam and I watched wrestling.");
        assert!(b.contains("Sam is your husband") && b.contains("wrestling with Sam") && !b.contains("Biscuit"), "{b}");
        let b = trim_background(NOTES, "Walked the dog in the snow.");
        assert!(b.contains("walk him") && b.contains("trash"), "an entry about the dog brings the dog lines along: {b}");
        assert!(!b.contains("Maya"), "{b}");
    }
}
