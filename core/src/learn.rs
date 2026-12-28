//! What Fido learns about the user from the whole journal, kept as one entry the user can answer,
//! and his summary of each day. Fido never counts his own entries (what he learned, his daily
//! summaries) as things the user wrote.

use std::{collections::HashSet, sync::LazyLock};

use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;

use crate::{
    datetext,
    model::{Entry, FidoNote, Journal, LearnedPart, Learning},
    thoughts::{FIDOS_SOURCE, Message, answers, is_fidos, is_to_fido},
    view,
};

pub const TITLE: &str = "What Fido has learned about you";
/// How much Fido reads at once: big bites mean fewer notes to write, which is most of the time.
pub const CHUNK_CHARS: usize = 20000;
/// How much of his notes Fido combines at once.
pub const NOTES_CHARS: usize = 14000;
pub const NOTES_TOKENS: u32 = 220;
pub const CONDENSE_TOKENS: u32 = 700;
pub const SUMMARY_TOKENS: u32 = 900;

/// Fido's summary of a day: its own kind of entry.
pub const DAILY_SOURCE: &str = "fido-daily";
pub const DAILY_TAG: &str = "Daily summary";
pub const DAILY_TOKENS: u32 = 400;
/// The facts list before a day's summary.
pub const DAY_NOTES_TOKENS: u32 = 500;

pub fn is_daily(e: &Entry) -> bool {
    e.source == DAILY_SOURCE
}

static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));

fn clip(s: &str, max: usize) -> String {
    let s = SPACES.replace_all(s, " ");
    let s = s.trim();
    if s.chars().count() <= max { s.to_owned() } else { format!("{}...", s.chars().take(max).collect::<String>().trim_end()) }
}

/// One entry as Fido reads it: its date, feeling, what the user was doing, its tags, and its words.
pub fn line(e: &Entry) -> String {
    let mut extra = Vec::new();
    if !e.feeling.is_empty() {
        extra.push(format!("feeling {}", e.feeling.to_lowercase()));
    }
    let doing = e.doing_text();
    if !doing.is_empty() {
        extra.push(doing.to_lowercase());
    }
    if !e.tags.is_empty() {
        extra.push(format!("tags: {}", e.tags.join(", ")));
    }
    format!(
        "{}{}: {}",
        datetext::date(e.when),
        if extra.is_empty() { String::new() } else { format!(" ({})", extra.join("; ")) },
        clip(&e.text, CHUNK_CHARS / 2)
    )
}

/// Entries Fido hasn't read yet, oldest first. His own entries and older entries written to him are left out.
pub fn unread(j: &Journal) -> Vec<&Entry> {
    let read: HashSet<&str> = j.learning.as_ref().map(|l| l.read.iter().map(String::as_str).collect()).unwrap_or_default();
    let mut list: Vec<&Entry> =
        j.entries.iter().filter(|e| !is_fidos(e) && !is_to_fido(e) && !e.text.trim().is_empty() && !read.contains(e.id.as_str())).collect();
    list.sort_by_key(|e| e.when);
    list
}

pub struct Chunk {
    pub text: String,
    pub ids: Vec<String>,
    pub from: NaiveDateTime,
    pub to: NaiveDateTime,
}

/// The next stretch of unread entries, as much as fits in one reading.
pub fn next_chunk(j: &Journal) -> Option<Chunk> {
    let list = unread(j);
    let first = list.first()?;
    let mut c = Chunk { text: String::new(), ids: Vec::new(), from: first.when, to: first.when };
    for e in list {
        let l = line(e);
        if !c.ids.is_empty() && c.text.len() + l.len() > CHUNK_CHARS {
            break;
        }
        c.text.push_str(&l);
        c.text.push('\n');
        c.ids.push(e.id.clone());
        c.to = e.when;
    }
    Some(c)
}

fn unread_chars(j: &Journal) -> usize {
    unread(j).iter().map(|e| (e.text.len() + 60).min(CHUNK_CHARS / 2)).sum()
}

/// A rough guess at the minutes left, before Fido has timed himself.
pub fn minutes_guess(j: &Journal, quicker: bool) -> f64 {
    let chars = unread_chars(j) as f64;
    let readings = (chars / CHUNK_CHARS as f64).ceil();
    if quicker { chars / 12000.0 * 0.6 + readings * 0.35 } else { chars / 12000.0 * 1.6 + readings * 0.8 }
}

pub fn unread_chars_total(j: &Journal) -> usize {
    unread_chars(j)
}

/// How much of the journal Fido has read, as a percent.
pub fn percent_read(j: &Journal) -> usize {
    let read = j.learning.as_ref().map_or(0, |l| l.read.len());
    let left = unread(j).len();
    if read + left == 0 { 100 } else { read * 100 / (read + left) }
}

/// Consecutive parts too long to combine at once, to be condensed into one. Their positions, oldest first.
pub fn to_condense(l: &Learning) -> Option<Vec<usize>> {
    if l.parts.iter().map(|p| p.text.len()).sum::<usize>() <= NOTES_CHARS {
        return None;
    }
    let mut order: Vec<usize> = (0..l.parts.len()).collect();
    order.sort_by_key(|&i| l.parts[i].from);
    let mut group = Vec::new();
    let mut len = 0;
    for i in order {
        let p = &l.parts[i];
        if group.len() >= 2 && len + p.text.len() > NOTES_CHARS {
            break;
        }
        group.push(i);
        len += p.text.len();
    }
    (group.len() >= 2).then_some(group)
}

const NEVER: &str = "Never diagnose, label or analyze the person's mind, health or personality, and never give advice of any kind; you are not a doctor, therapist, counselor, lawyer, financial adviser or any other professional. Only write what the diary actually says. Don't guess or make things up. ";

const NAMES: &str = "People named in the diary may be famous people, performers, athletes or characters the writer watched, read about or follows; the tags and what they were doing tell you which. Only call someone a friend or family member when the diary says so. ";

fn read_rules() -> String {
    format!(
        "You are Fido, a private diary, reading a stretch of your owner's diary entries to get to know them. {NEVER}{NAMES}Write short notes about the writer, as short plain lines that start with a dash, at most 8 lines, only what matters most. Note: the people and pets in their life and who they are to them; what they enjoy and dislike, including shows, sports and hobbies they follow; routines and things they do often; goals and plans; things that went well, and things that went badly or backfired (with the date or year); and what was on their mind. Use the names the diary uses. Call the writer \"you\"."
    )
}

fn condense_rules() -> String {
    format!(
        "You are Fido, a private diary. Below are notes you made about your owner while reading different stretches of their diary, oldest first. {NEVER}Merge them into one set of notes, as plain lines that start with a dash, at most 25 lines. Keep names, dates and years. When older and newer notes disagree, keep the newer and say it changed. Call the writer \"you\"."
    )
}

fn summary_rules() -> String {
    format!(
        "You are Fido, a private diary with a friendly, loyal personality, writing your owner one diary entry about what you've learned about them from reading their whole diary. {NEVER}{NAMES}What the owner wrote to you directly (their answers to you) is the most trustworthy; it always wins over your notes. Newer notes win over older ones. Give each person, pet and interest the room the diary gives it, no more. Write in plain warm words to \"you\", with these headings, each on its own line followed by a short paragraph: People and pets. What you enjoy. Your days. What's gone well. What hasn't worked out. What's been on your mind lately. Things I'm not sure about. Under Things I'm not sure about, ask two to four questions the owner could answer to help you understand them better. No lists, no bold, no symbols. About 300 to 450 words. Don't start with a greeting."
    )
}

fn chat(system: String, user: String) -> Vec<Message> {
    vec![("system".into(), system), ("user".into(), user)]
}

pub fn read_prompt(c: &Chunk) -> Vec<Message> {
    chat(read_rules(), format!("Diary entries from {} to {}:\n\n{}\nYour notes:", datetext::date(c.from), datetext::date(c.to), c.text))
}

pub fn condense_prompt(l: &Learning, group: &[usize]) -> Vec<Message> {
    let mut s = String::new();
    for &i in group {
        let p = &l.parts[i];
        s.push_str(&format!("Notes from {} to {}:\n{}\n\n", datetext::date(p.from), datetext::date(p.to), p.text));
    }
    chat(condense_rules(), format!("{s}The merged notes:"))
}

/// What the user told Fido directly, for the summary.
pub fn told(j: &Journal) -> Vec<FidoNote> {
    answers(j, 6000)
}

pub fn summary_prompt(l: &Learning, told: &[FidoNote], now: NaiveDateTime) -> Vec<Message> {
    let mut s = format!("Today is {}.\n\nYour notes from reading the diary, oldest first:\n", datetext::date(now));
    let mut parts: Vec<&LearnedPart> = l.parts.iter().collect();
    parts.sort_by_key(|p| p.from);
    for p in parts {
        s.push_str(&format!("({} to {})\n{}\n", datetext::date(p.from), datetext::date(p.to), p.text));
    }
    if !told.is_empty() {
        s.push_str("\nWhat your owner wrote to you directly, newest first:\n");
        for a in told {
            s.push_str(&format!("- {}: {}\n", datetext::date(a.when), clip(&a.text, 1200)));
        }
    }
    s.push_str("\nNow write the entry about what you've learned.");
    chat(summary_rules(), s)
}

/// Notes tidied: one dashed line each, no bold or headings.
pub fn tidy_notes(reply: &str) -> String {
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([-*\u{2022}#]+|\d+\.)\s*").expect("valid"));
    reply
        .replace("**", "")
        .lines()
        .map(|x| LEAD.replace(x.trim(), "").trim().to_owned())
        .filter(|x| !x.is_empty() && (!x.ends_with(':') || x.chars().count() > 40))
        .map(|x| format!("- {x}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Plain paragraphs, headings on their own lines, nothing a screen reader would read out as symbols.
pub fn tidy_summary(reply: &str) -> String {
    static HASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t]*#+[ \t]*").expect("valid"));
    static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t]*[-*\u{2022}][ \t]+").expect("valid"));
    static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").expect("valid"));
    // Italics too: *Snow Week* becomes Snow Week (JAWS would read the stars).
    static STARS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*([^*\n]+)\*").expect("valid"));
    let t = reply.replace("**", "").replace("__", "").replace('\r', "");
    let t = STARS.replace_all(&t, "$1").into_owned();
    let t = HASH.replace_all(&t, "");
    let t = BULLET.replace_all(&t, "");
    BLANKS.replace_all(&t, "\n\n").trim().to_owned()
}

pub fn entry_text(summary: &str) -> String {
    format!(
        "{TITLE}\n\n{summary}\n\nIf I got something wrong, or there's more you'd like me to know, reply to me right here with Ctrl+Shift+F (Reply to Fido). I'll use what you tell me in my thoughts right away, and in this entry the next time I update it."
    )
}

/// Fido's entry about what he learned.
pub fn learned_entry(summary: &str, now: NaiveDateTime) -> Entry {
    Entry { when: datetext::to_minute(now), text: entry_text(summary), source: FIDOS_SOURCE.into(), tags: vec!["Fido".into()], ..Entry::default() }
}

// ---- the daily summary ----

/// The user's own entries on a day, oldest first.
pub fn day_entries(j: &Journal, day: NaiveDate) -> Vec<&Entry> {
    let mut list: Vec<&Entry> = j.entries.iter().filter(|e| e.when.date() == day && !is_fidos(e) && !e.text.trim().is_empty()).collect();
    list.sort_by_key(|e| e.when);
    list
}

pub fn has_summary(j: &Journal, day: NaiveDate) -> bool {
    let key = day.format("%Y-%m-%d").to_string();
    let heading = format!("Fido's summary of {}", datetext::date_only(day));
    j.entries.iter().any(|e| is_daily(e) && (e.extra.get("SummaryOf").and_then(|v| v.as_str()) == Some(&key) || e.text.starts_with(&heading)))
}

/// The day's entries for the brain: each with its time, feeling, what they were doing and tags,
/// and what the user said to Fido under it. Fido's own words are left out, so he can't take
/// something he said for something that happened.
fn day_material(j: &Journal, day: NaiveDate) -> String {
    let mut s = format!("The day: {}.\n\nThe user's diary entries that day, in order:\n", datetext::date_only(day));
    for e in day_entries(j, day) {
        let mut extra = Vec::new();
        if !e.feeling.is_empty() {
            extra.push(format!("feeling {}", e.feeling.to_lowercase()));
        }
        let doing = e.doing_text();
        if !doing.is_empty() {
            extra.push(doing.to_lowercase());
        }
        if !e.tags.is_empty() {
            extra.push(format!("tags: {}", e.tags.join(", ")));
        }
        let extra = if extra.is_empty() { String::new() } else { format!(" ({})", extra.join("; ")) };
        s.push_str(&format!("\nEntry at {}{extra}:\n{}\n", datetext::time(e.when), clip(&e.text, 3000)));
        for n in view::thread(e).iter().filter(|n| n.from_user) {
            s.push_str(&format!("Later the user added: {}\n", clip(&n.text, 400)));
        }
    }
    s
}

/// What goes wrong in small brains' summaries, and the rules against it, shared by both steps.
const DAY_RULES: &str = "You are Fido, the user's private diary. Fido is your own name: it is never the name of a person or pet in the entries, so call people and pets only by the names the entries use. \
Keep separate happenings separate: never join two things into one because they're in the same entry, sentence or paragraph. If the entry says they happened in different rooms, places or times, keep that. \
Keep who did what: if someone else did something, say they did it, not the user. \
Things the user remembers, or compares with, from before this day (\"I had these with Mike once\", \"years ago\", \"last year\", \"used to\", \"back when\", \"remember when\") did not happen this day: they are memories, and must never be told as part of this day. If today's food, place or thing is compared with one from the past, only today's is part of the day, and the past one is only a memory: someone from the memory wasn't there today unless the entry says so. \
Keep names and words exactly as the entry writes them: \"the mover\" stays \"the mover\" (it may be the name of a company or service), never \"a mover\"; don't turn a name into a description or a description into a name. \
Don't guess what someone or something is (a pet, a friend, a relative) unless the entry says so. \
Whose is it: \"my\" in an entry means the user's, but \"her\", \"his\" or \"their\" means someone else's. \"Pepper, her cat\" is someone else's cat, never \"your cat\". Only call a person or pet the user's when the entry says \"my\" or \"our\". \
When the entry says how two things are connected (a movie based on a book, a show that's part of a series), keep that connection, and don't treat them as two separate things. \
Don't bring in people, pets or subjects that aren't in that day's entries. Don't add reasons, lessons, morals or feelings the entries don't say, and don't guess. ";

/// Step one of a day's summary: the day's facts, one per line, so they're kept straight.
pub fn daily_notes_prompt(j: &Journal, day: NaiveDate, user_name: &str) -> Vec<Message> {
    // The user's name isn't given here: with it, the brain wrote it in place of "I", and then
    // "her cat" (someone else's) read as the user's.
    let _ = user_name;
    let name = String::new();
    chat(
        format!(
            "{DAY_RULES}{NEVER}{NAMES}List the facts of this day from the user's entries, in the order they happened. One fact per line, starting with a dash. Each line says who did what (and where or when, if the entry says), in plain words close to the entry's own. Keep the user's own voice: \"I\", \"me\" and \"my\" stay as the entry writes them; never put the user's name in their place. When a line says \"her\", \"his\" or \"their\", write whose it is instead (\"Pepper, @booknook's cat\", not \"Pepper, her cat\"). A memory from before this day goes on its own line, starting \"- Memory, not this day:\". A connection the entry states goes on the line of the thing it's about. Nothing else: no title, no comments.{name}"
        ),
        format!("{}\nNow list the facts of this day.", day_material(j, day)),
    )
}

/// The fact lines from step one, tidied: only lines that start with a dash.
pub fn tidy_day_notes(reply: &str) -> String {
    reply
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('-') || l.starts_with('*') || l.starts_with('\u{2022}'))
        .map(|l| format!("- {}", l.trim_start_matches(['-', '*', '\u{2022}']).trim()))
        .filter(|l| l.len() > 2)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Step two: the summary, written from the fact lines, with the entries there to check against.
pub fn daily_prompt(j: &Journal, day: NaiveDate, user_name: &str, notes: &str) -> Vec<Message> {
    let name = if user_name.trim().is_empty() { String::new() } else { format!(" The user's name is {}.", user_name.trim()) };
    let facts = if notes.trim().is_empty() { String::new() } else { format!("\nThe facts of this day, already checked against the entries:\n{notes}\n") };
    chat(
        format!(
            "{DAY_RULES}{NEVER}{NAMES}You are writing a short summary of one day, as a warm and loyal friend. Write it from the facts list, keeping every fact exactly as it is there: don't join facts, move them to another person, or change where or when they happened. In the facts, \"I\" and \"my\" are the user (\"you\" and \"your\" in the summary); a person or pet is the user's only when a fact says \"my\" or \"our\". Lines marked \"Memory, not this day\" are not part of this day; leave them out, or mention them only as a memory. Write to the user as \"you\", in the past tense, in one or two short paragraphs, about 80 to 180 words. No headings, lists, bold or symbols, no greeting, no advice and no questions.{name}"
        ),
        format!("{}{facts}\nNow write the summary of this day.", day_material(j, day)),
    )
}

/// The entry holding the summary of a day: dated that day, at the summary time.
pub fn daily_entry(day: NaiveDate, at_minutes: i32, summary: &str) -> Entry {
    let minutes = at_minutes.clamp(0, 24 * 60 - 1) as u32;
    let when = day.and_hms_opt(minutes / 60, minutes % 60, 0).expect("valid time");
    let mut e = Entry {
        when,
        text: format!("Fido's summary of {}\n\n{}", datetext::date_only(day), tidy_summary(summary)),
        source: DAILY_SOURCE.into(),
        tags: vec![DAILY_TAG.into()],
        ..Entry::default()
    };
    e.extra.insert("SummaryOf".into(), serde_json::Value::String(day.format("%Y-%m-%d").to_string()));
    e
}

/// The days that need a summary: after the last one done, up to today if it's past the summary
/// time (yesterday otherwise), with entries and no summary yet. At most the last week, so turning
/// it on never starts a long backlog.
pub fn days_due(j: &Journal, done: Option<NaiveDate>, now: NaiveDateTime, at_minutes: i32) -> Vec<NaiveDate> {
    let today = now.date();
    let past_time = now.time() >= chrono::NaiveTime::from_hms_opt((at_minutes / 60) as u32, (at_minutes % 60) as u32, 0).expect("valid");
    let last = if past_time { today } else { today.pred_opt().expect("valid") };
    let week_ago = today - chrono::Duration::days(7);
    let mut day = done.map_or(last, |d| d.succ_opt().expect("valid")).max(week_ago);
    let mut list = Vec::new();
    while day <= last {
        if !day_entries(j, day).is_empty() && !has_summary(j, day) {
            list.push(day);
        }
        day = day.succ_opt().expect("valid");
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(d: u32, h: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, 0, 0).unwrap()
    }

    #[test]
    fn days_and_summaries() {
        let mut j = Journal::default();
        j.entries.push(Entry { text: "Watched Raw.".into(), when: at(20, 21), tags: vec!["wrestling".into()], ..Entry::default() });
        j.entries.push(Entry { text: "Baked cookies.".into(), when: at(21, 15), ..Entry::default() });
        // Before 11 PM on the 21st: only the 20th is due (from a week back when never done).
        let due = days_due(&j, None, at(21, 22), 23 * 60);
        assert_eq!(due, vec![NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()]);
        let done = NaiveDate::from_ymd_opt(2026, 12, 19);
        let due = days_due(&j, done, at(21, 23), 23 * 60);
        assert_eq!(due.len(), 2);
        let e = daily_entry(due[0], 23 * 60, "You watched Raw.");
        assert!(e.text.starts_with("Fido's summary of Sunday, December 20, 2026"));
        j.entries.push(e);
        assert_eq!(days_due(&j, done, at(21, 23), 23 * 60).len(), 1);
        // Fido never reads his own summaries as the user's writing.
        assert_eq!(unread(&j).len(), 2);
        let day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let n = daily_notes_prompt(&j, day, "Jodie");
        assert!(n[1].1.contains("tags: wrestling"), "{}", n[1].1);
        assert!(n[0].1.contains("Don't bring in people, pets"));
        assert!(n[0].1.contains("Memory, not this day"));
        let p = daily_prompt(&j, day, "Jodie", "- You watched Raw.");
        assert!(p[1].1.contains("tags: wrestling") && p[1].1.contains("- You watched Raw."), "{}", p[1].1);
        assert!(p[0].1.contains("never the name of a person or pet"));
    }

    #[test]
    fn tidies_day_notes() {
        let reply = "Here are the facts:\n- Chris dropped his phone.\n* Ice was spilled in the kitchen.\n\n\u{2022} Memory, not this day: quesadillas with Mike.\nThat's all.";
        assert_eq!(tidy_day_notes(reply), "- Chris dropped his phone.\n- Ice was spilled in the kitchen.\n- Memory, not this day: quesadillas with Mike.");
        assert_eq!(tidy_day_notes("No list here."), "");
    }

    #[test]
    fn tidies() {
        assert_eq!(tidy_notes("**Notes:**\n- Likes tea\n* Walks daily"), "- Likes tea\n- Walks daily");
        assert_eq!(tidy_summary("## People\n\n\n\nYou love **tea**."), "People\n\nYou love tea.");
        assert_eq!(tidy_summary("You watched *Snow Week*, based on *Cold Hands*."), "You watched Snow Week, based on Cold Hands.");
    }
}
