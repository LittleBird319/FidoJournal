//! Test helper (not part of Fido): prints a day's summary prompts for a made-up day, as JSON.
use chrono::NaiveDate;
use fido_core::{learn, model::*};

fn journal() -> Journal {
    let day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let mut j = Journal::default();
    let texts = [
        (8, "Slept well. Read a bit before coding. Bookmarked a post from @booknook on Mastodon about starting Night Train by Ada Moss. Pepper, her cat, was guarding the bookmark, which made me laugh."),
        (12, "Lunch was quesadillas from Casa Verde. They reminded me of the quesadillas Dan and I had in Boston years ago. Dan's were way better, but these were still filling. Biscuit got a new squeaky ball and won't stop chasing it."),
        (15, "Sam's leg started hurting again, so we called the clinic. The Shuttle picked him up at three. They said he'd be back by supper. Meanwhile Lee dropped his phone in the living room, and later I spilled the ice bucket in the kitchen. What a day."),
        (21, "Sam is home and we had soup. Biscuit knocked over the little tree. Tonight we watched Snow Week, the movie based on the book Cold Hands, which I read last winter."),
    ];
    for (i, (h, t)) in texts.iter().enumerate() {
        j.entries.push(Entry { id: format!("e{i}"), when: day.and_hms_opt(*h, 0, 0).unwrap(), text: (*t).into(), ..Entry::default() });
    }
    j
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let j = journal();
    let day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let msgs = if args.get(1).map(String::as_str) == Some("summary") {
        let notes = std::fs::read_to_string(&args[2]).unwrap();
        learn::daily_prompt(&j, day, "Robin", &learn::tidy_day_notes(&notes))
    } else {
        learn::daily_notes_prompt(&j, day, "Robin")
    };
    let v: Vec<_> = msgs.iter().map(|(r, c)| serde_json::json!({"role": r, "content": c})).collect();
    println!("{}", serde_json::to_string(&v).unwrap());
}
