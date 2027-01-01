//! The calendar and reminders. The calendar is its own file in Fido's folder (calendar.dat),
//! locked with Windows' protection for this Windows account (the app does that part), so
//! reminders work even before the journal's password is typed. Same file and format as the C# Fido.

use std::{collections::HashSet, sync::LazyLock};

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::{
    datetext,
    model::Extra,
    serde_util::{never, new_id, now, or_default, time},
};

pub mod repeats {
    pub const NONE: &str = "";
    pub const HOURLY: &str = "hourly";
    pub const DAILY: &str = "daily";
    pub const WEEKDAYS: &str = "weekdays";
    pub const WEEKLY: &str = "weekly";
    pub const MONTHLY: &str = "monthly";
    pub const YEARLY: &str = "yearly";
    /// The choices for an event.
    pub const ALL: [&str; 6] = [NONE, DAILY, WEEKDAYS, WEEKLY, MONTHLY, YEARLY];
    /// The choices for a reminder on its own.
    pub const FOR_REMINDERS: [&str; 7] = [NONE, HOURLY, DAILY, WEEKDAYS, WEEKLY, MONTHLY, YEARLY];

    pub fn name(r: &str) -> &'static str {
        match r {
            HOURLY => "Every hour",
            DAILY => "Every day",
            WEEKDAYS => "Every weekday",
            WEEKLY => "Every week",
            MONTHLY => "Every month",
            YEARLY => "Every year",
            _ => "Doesn't repeat",
        }
    }
}

pub mod remind_when {
    pub const WEEK_BEFORE: &str = "week";
    pub const TWO_DAYS_BEFORE: &str = "twodays";
    pub const MORNING_OF: &str = "morning";
    pub const DAY_BEFORE: &str = "daybefore";
    pub const HOUR_BEFORE: &str = "hour";
    pub const QUARTER_HOUR: &str = "15min";
    pub const AT_TIME: &str = "attime";
    pub const ALL: [&str; 7] = [WEEK_BEFORE, TWO_DAYS_BEFORE, DAY_BEFORE, MORNING_OF, HOUR_BEFORE, QUARTER_HOUR, AT_TIME];

    pub fn name(k: &str, morning: &str) -> String {
        match k {
            WEEK_BEFORE => "One week before (in the morning)".into(),
            TWO_DAYS_BEFORE => "Two days before (in the morning)".into(),
            MORNING_OF => format!("The morning of ({morning})"),
            DAY_BEFORE => "The day before".into(),
            HOUR_BEFORE => "One hour before".into(),
            QUARTER_HOUR => "15 minutes before".into(),
            _ => "At the time".into(),
        }
    }

    pub fn short(k: &str) -> &'static str {
        match k {
            WEEK_BEFORE => "one week before",
            TWO_DAYS_BEFORE => "two days before",
            MORNING_OF => "the morning of",
            DAY_BEFORE => "the day before",
            HOUR_BEFORE => "one hour before",
            QUARTER_HOUR => "15 minutes before",
            _ => "at the time",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarEvent {
    #[serde(default = "new_id", deserialize_with = "or_new_id")]
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub title: String,
    /// The (first) date and time. For an all-day event, only the date counts.
    #[serde(with = "time", default = "never")]
    pub start: NaiveDateTime,
    #[serde(default, deserialize_with = "or_default")]
    pub all_day: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub notes: String,
    #[serde(default, deserialize_with = "or_default")]
    pub repeat: String,
    #[serde(default, deserialize_with = "or_default")]
    pub reminders: Vec<String>,
    /// The entry it came from, if any.
    #[serde(default)]
    pub entry_id: Option<String>,
    /// Occurrences marked done (their start times).
    #[serde(default, with = "time_list")]
    pub done: Vec<NaiveDateTime>,
    #[serde(with = "time", default = "now")]
    pub created: NaiveDateTime,
    /// A reminder on its own ("in 20 minutes, check the laundry"), not an event.
    #[serde(default, deserialize_with = "or_default")]
    pub just_reminder: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

fn or_new_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.filter(|s| !s.is_empty()).unwrap_or_else(new_id))
}

mod time_list {
    use chrono::NaiveDateTime;
    use serde::{Deserialize, Deserializer, Serializer, ser::SerializeSeq};

    use crate::serde_util::{TIME_FORMAT, time::parse};

    pub fn serialize<S: Serializer>(v: &[NaiveDateTime], s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(v.len()))?;
        for t in v {
            seq.serialize_element(&t.format(TIME_FORMAT).to_string())?;
        }
        seq.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<NaiveDateTime>, D::Error> {
        let v: Option<Vec<String>> = Option::deserialize(d)?;
        Ok(v.unwrap_or_default().iter().map(|t| parse(t)).collect())
    }
}

impl Default for CalendarEvent {
    fn default() -> Self {
        Self {
            id: new_id(),
            title: String::new(),
            start: never(),
            all_day: false,
            notes: String::new(),
            repeat: String::new(),
            reminders: Vec::new(),
            entry_id: None,
            done: Vec::new(),
            created: now(),
            just_reminder: false,
            extra: Extra::new(),
        }
    }
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let next = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { NaiveDate::from_ymd_opt(y, m + 1, 1) };
    next.expect("valid").pred_opt().expect("valid").day()
}

fn add_months(start: NaiveDateTime, n: i32) -> NaiveDateTime {
    let total = start.year() * 12 + start.month0() as i32 + n;
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    let d = start.day().min(days_in_month(y, m));
    NaiveDate::from_ymd_opt(y, m, d).expect("valid").and_time(NaiveTime::from_hms_opt(start.hour(), start.minute(), 0).expect("valid"))
}

fn add_years(start: NaiveDateTime, n: i32) -> NaiveDateTime {
    let y = start.year() + n;
    let d = start.day().min(days_in_month(y, start.month()));
    NaiveDate::from_ymd_opt(y, start.month(), d).expect("valid").and_time(NaiveTime::from_hms_opt(start.hour(), start.minute(), 0).expect("valid"))
}

fn weekday(t: NaiveDateTime) -> bool {
    !matches!(t.weekday(), Weekday::Sat | Weekday::Sun)
}

impl CalendarEvent {
    /// The first time this event happens at or after a moment (for all-day events, any time that day counts).
    pub fn next_occurrence(&self, from: NaiveDateTime) -> Option<NaiveDateTime> {
        let not_over = |x: NaiveDateTime| if self.all_day { x.date() >= from.date() } else { x >= from };
        let mut t = self.start;
        if not_over(t) && (self.repeat != repeats::WEEKDAYS || weekday(t)) {
            return Some(t);
        }
        if self.repeat.is_empty() {
            return None;
        }
        let since = from - t;
        match self.repeat.as_str() {
            repeats::HOURLY => t += Duration::hours((since.num_hours() - 1).max(0)),
            repeats::DAILY => {
                let days = (since.num_seconds() as f64 / 86400.0).ceil() as i64;
                t += Duration::days((days - 1).max(0));
            }
            repeats::WEEKLY => t += Duration::days(7 * (since.num_days() / 7 - 1).max(0)),
            repeats::MONTHLY => {
                let months = (from.year() - t.year()) * 12 + from.month() as i32 - t.month() as i32;
                t = add_months(self.start, (months - 1).max(0));
            }
            repeats::YEARLY => t = add_years(self.start, (from.year() - t.year() - 1).max(0)),
            _ => {}
        }
        for _ in 0..4000 {
            if not_over(t) && (self.repeat != repeats::WEEKDAYS || weekday(t)) {
                return Some(t);
            }
            t = match self.repeat.as_str() {
                repeats::HOURLY => t + Duration::hours(1),
                repeats::DAILY | repeats::WEEKDAYS => t + Duration::days(1),
                repeats::WEEKLY => t + Duration::days(7),
                repeats::MONTHLY => add_months(self.start, (t.year() - self.start.year()) * 12 + t.month() as i32 - self.start.month() as i32 + 1),
                repeats::YEARLY => add_years(self.start, t.year() - self.start.year() + 1),
                _ => return None,
            };
        }
        None
    }

    /// When a reminder goes off for one occurrence.
    pub fn alert_time(&self, occurrence: NaiveDateTime, when: &str, morning_minutes: i32) -> NaiveDateTime {
        let morning = |d: NaiveDate| d.and_hms_opt(0, 0, 0).expect("valid") + Duration::minutes(i64::from(morning_minutes));
        let day = occurrence.date();
        match when {
            remind_when::WEEK_BEFORE => morning(day - Duration::days(7)),
            remind_when::TWO_DAYS_BEFORE => morning(day - Duration::days(2)),
            remind_when::MORNING_OF => morning(day),
            remind_when::DAY_BEFORE => if self.all_day { morning(day - Duration::days(1)) } else { occurrence - Duration::days(1) },
            remind_when::HOUR_BEFORE => if self.all_day { morning(day) } else { occurrence - Duration::hours(1) },
            remind_when::QUARTER_HOUR => if self.all_day { morning(day) } else { occurrence - Duration::minutes(15) },
            _ => if self.all_day { morning(day) } else { occurrence },
        }
    }

    pub fn when_text(&self, occurrence: NaiveDateTime) -> String {
        if self.all_day { format!("{}, all day", datetext::date(occurrence)) } else { datetext::date_and_time(occurrence) }
    }
}

/// A key and its value, as C# writes a dictionary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snooze {
    #[serde(rename = "Key", default)]
    pub key: String,
    #[serde(rename = "Value", with = "time", default = "never")]
    pub until: NaiveDateTime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarData {
    #[serde(default, deserialize_with = "or_default")]
    pub events: Vec<CalendarEvent>,
    /// Reminders already answered: "event id|occurrence|when".
    #[serde(default, deserialize_with = "or_default")]
    pub answered: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub snoozed: Vec<Snooze>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone)]
pub struct DueReminder {
    pub event_id: String,
    pub occurrence: NaiveDateTime,
    pub when: String,
    pub alert_at: NaiveDateTime,
}

pub fn key(event_id: &str, occurrence: NaiveDateTime, when: &str) -> String {
    format!("{event_id}|{}|{when}", occurrence.format("%Y%m%d%H%M"))
}

impl DueReminder {
    pub fn key(&self) -> String {
        key(&self.event_id, self.occurrence, &self.when)
    }
}

impl CalendarData {
    pub fn event(&self, id: &str) -> Option<&CalendarEvent> {
        self.events.iter().find(|e| e.id == id)
    }

    fn snoozed_until(&self, k: &str) -> Option<NaiveDateTime> {
        self.snoozed.iter().find(|s| s.key == k).map(|s| s.until)
    }

    /// Tidies before saving: forgets answers and snoozes more than two months old, and long-past
    /// one-time reminders, so the file doesn't keep growing.
    pub fn tidy(&mut self, now: NaiveDateTime) {
        let cutoff = now - Duration::days(60);
        self.answered.retain(|k| {
            k.split('|').nth(1).and_then(|t| NaiveDateTime::parse_from_str(t, "%Y%m%d%H%M").ok()).is_none_or(|t| t >= cutoff)
        });
        self.snoozed.retain(|s| s.until >= cutoff);
        for e in self.events.iter_mut().filter(|e| !e.repeat.is_empty()) {
            e.done.retain(|t| *t >= cutoff);
        }
        self.events.retain(|e| !(e.just_reminder && e.repeat.is_empty() && e.start < cutoff));
    }

    /// Reminders that should be showing now: their time has come, they haven't been answered or
    /// snoozed past now, and the event isn't long over (one missed while Fido was closed still
    /// shows, up to a day late).
    pub fn due(&self, morning: i32, now: NaiveDateTime) -> Vec<DueReminder> {
        let answered: HashSet<&str> = self.answered.iter().map(String::as_str).collect();
        let mut list = Vec::new();
        for e in &self.events {
            if e.reminders.is_empty() {
                continue;
            }
            // The latest time this event has come round whose first reminder has gone off: only that one matters.
            let mut latest = None;
            let mut from = if e.repeat == repeats::HOURLY { now - Duration::hours(3) } else { now - Duration::days(2) };
            for _ in 0..14 {
                let Some(occ) = e.next_occurrence(from) else { break };
                if occ > now + Duration::days(8) {
                    break;
                }
                if e.reminders.iter().any(|w| e.alert_time(occ, w, morning) <= now) {
                    latest = Some(occ);
                }
                from = if e.all_day { (occ.date() + Duration::days(1)).and_hms_opt(0, 0, 0).expect("valid") } else { occ + Duration::minutes(1) };
            }
            let Some(o) = latest else { continue };
            if e.done.contains(&o) {
                continue;
            }
            let end = if e.all_day { (o.date() + Duration::days(1)).and_hms_opt(0, 0, 0).expect("valid") } else { o + Duration::hours(1) };
            if now > end + Duration::days(1) || (e.repeat == repeats::HOURLY && now > o + Duration::hours(1)) {
                continue;
            }
            let mut best: Option<DueReminder> = None;
            let mut kinds: Vec<&String> = e.reminders.iter().collect();
            kinds.dedup();
            let mut snoozed = false;
            for w in kinds {
                let at = e.alert_time(o, w, morning);
                if at > now {
                    continue;
                }
                let r = DueReminder { event_id: e.id.clone(), occurrence: o, when: w.clone(), alert_at: at };
                if answered.contains(r.key().as_str()) {
                    continue;
                }
                if self.snoozed_until(&r.key()).is_some_and(|u| u > now) {
                    snoozed = true;
                    break;
                }
                if best.as_ref().is_none_or(|b| at > b.alert_at) {
                    best = Some(r);
                }
            }
            if snoozed {
                continue;
            }
            // A later reminder that's been answered covers the earlier ones too.
            if let Some(b) = &best
                && e.reminders.iter().any(|w| {
                    let at = e.alert_time(o, w, morning);
                    at > b.alert_at && at <= now && answered.contains(key(&e.id, o, w).as_str())
                })
            {
                best = None;
            }
            list.extend(best);
        }
        list.sort_by_key(|r| r.occurrence);
        list
    }

    /// Marks every reminder up to now for that occurrence as answered, so earlier ones don't pop up after.
    pub fn answer(&mut self, r: &DueReminder, morning: i32, now: NaiveDateTime) {
        let Some(e) = self.event(&r.event_id).cloned() else { return };
        for w in &e.reminders {
            if e.alert_time(r.occurrence, w, morning) <= now {
                let k = key(&e.id, r.occurrence, w);
                if !self.answered.contains(&k) {
                    self.answered.push(k.clone());
                }
                self.snoozed.retain(|s| s.key != k);
            }
        }
    }

    pub fn mark_done(&mut self, r: &DueReminder, morning: i32, now: NaiveDateTime) {
        if let Some(e) = self.events.iter_mut().find(|e| e.id == r.event_id)
            && !e.done.contains(&r.occurrence)
        {
            e.done.push(r.occurrence);
        }
        self.answer(r, morning, now);
    }

    pub fn snooze(&mut self, r: &DueReminder, until: NaiveDateTime) {
        let k = r.key();
        self.snoozed.retain(|s| s.key != k);
        self.snoozed.push(Snooze { key: k, until });
    }

    /// Events (or reminders on their own) coming up, by their next time, soonest first, up to a year ahead.
    pub fn upcoming(&self, now: NaiveDateTime, just_reminders: bool) -> Vec<(&CalendarEvent, NaiveDateTime)> {
        let mut list: Vec<(&CalendarEvent, NaiveDateTime)> = self
            .events
            .iter()
            .filter(|e| e.just_reminder == just_reminders)
            .filter_map(|e| {
                let from = if e.all_day { now.date().and_hms_opt(0, 0, 0).expect("valid") } else { now };
                e.next_occurrence(from).filter(|o| *o <= now + Duration::days(366)).map(|o| (e, o))
            })
            .collect();
        list.sort_by_key(|x| x.1);
        list
    }

    pub fn past(&self, now: NaiveDateTime) -> Vec<&CalendarEvent> {
        let mut list: Vec<&CalendarEvent> = self
            .events
            .iter()
            .filter(|e| !e.just_reminder && e.repeat.is_empty() && if e.all_day { e.start.date() < now.date() } else { e.start < now })
            .collect();
        list.sort_by(|a, b| b.start.cmp(&a.start));
        list
    }

    /// What's on today and coming up, said briefly.
    pub fn summary(&self, now: NaiveDateTime) -> String {
        let up = self.upcoming(now, false);
        if up.is_empty() {
            return "No events coming up.".into();
        }
        let today = up.iter().filter(|x| x.1.date() == now.date()).count();
        format!(
            "{}{} coming up.",
            if today == 0 { "Nothing today. ".to_owned() } else { format!("Today: {}. ", datetext::count(today, "event", "events")) },
            datetext::count(up.len(), "event", "events")
        )
    }
}

/// An event as one line in the calendar's list.
pub fn line(e: &CalendarEvent, when: NaiveDateTime) -> String {
    let mut parts = vec![e.when_text(when), e.title.clone()];
    if !e.repeat.is_empty() {
        parts.push(repeats::name(&e.repeat).into());
    }
    parts.push(if e.reminders.is_empty() {
        "No reminders".into()
    } else {
        format!("Reminders: {}", e.reminders.iter().map(|r| remind_when::short(r)).collect::<Vec<_>>().join(", "))
    });
    if e.done.contains(&when) {
        parts.push("Done".into());
    }
    if !e.notes.trim().is_empty() {
        parts.push(format!("Notes: {}", e.notes.replace('\n', " ")));
    }
    format!("{}.", parts.join(". "))
}

/// What a reminder says.
pub fn reminder_words(e: &CalendarEvent, occurrence: NaiveDateTime, now: NaiveDateTime) -> String {
    if e.just_reminder {
        return format!(
            "Reminder: {}.{}",
            e.title,
            if e.repeat.is_empty() { String::new() } else { format!(" ({}.)", repeats::name(&e.repeat)) }
        );
    }
    let lead = if occurrence > now {
        if e.all_day && occurrence.date() == now.date() { "Today: " } else { "Coming up: " }
    } else if occurrence - Duration::minutes(1) < now && now < occurrence + Duration::minutes(5) {
        "Now: "
    } else {
        ""
    };
    format!(
        "Reminder. {lead}{}, {}.{}",
        e.title,
        e.when_text(occurrence),
        if e.notes.trim().is_empty() { String::new() } else { format!(" Notes: {}", e.notes.replace('\n', " ")) }
    )
}

fn ci(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).build().expect("valid")
}

fn hm(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).expect("valid")
}

fn weekday_from(name: &str) -> Option<Weekday> {
    match name.to_lowercase().as_str() {
        "monday" => Some(Weekday::Mon),
        "tuesday" => Some(Weekday::Tue),
        "wednesday" => Some(Weekday::Wed),
        "thursday" => Some(Weekday::Thu),
        "friday" => Some(Weekday::Fri),
        "saturday" => Some(Weekday::Sat),
        "sunday" => Some(Weekday::Sun),
        _ => None,
    }
}

fn days_ahead(from: NaiveDate, want: Weekday) -> i64 {
    (i64::from(want.num_days_from_sunday()) - i64::from(from.weekday().num_days_from_sunday())).rem_euclid(7)
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match (c.next(), s.chars().nth(1)) {
        (Some(f), Some(second)) if f.is_uppercase() && !second.is_uppercase() => f.to_lowercase().collect::<String>() + c.as_str(),
        _ => s.to_owned(),
    }
}

/// A reminder said in a sentence: "in 20 minutes, check the laundry", "take dinner out at 4",
/// "tomorrow at 9 am call the vet". Returns what to be reminded of, and when.
/// A date written in a reminder, and where it is in the text: the next time that date comes if no
/// year is written (today counts). None if there's no date, or the date can't be.
fn reminder_date(text: &str, today: NaiveDate) -> Option<(NaiveDate, usize, usize)> {
    const MONTHS: &str = "january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|jul|aug|sep|sept|oct|nov|dec";
    const DAYS: &str = "monday|tuesday|wednesday|thursday|friday|saturday|sunday";
    static MONTH_DAY: LazyLock<Regex> =
        LazyLock::new(|| ci(&format!(r"\b(?:on\s+)?(?:(?:this\s+|next\s+)?(?:{DAYS}),?\s+)?(?:the\s+)?({MONTHS})\.?\s+(\d{{1,2}})(?:st|nd|rd|th)?\b(?:,?\s+(\d{{4}})\b)?")));
    static DAY_OF_MONTH: LazyLock<Regex> =
        LazyLock::new(|| ci(&format!(r"\b(?:on\s+)?(?:(?:this\s+|next\s+)?(?:{DAYS}),?\s+)?(?:the\s+)?(\d{{1,2}})(?:st|nd|rd|th)?\s+(?:of\s+)?({MONTHS})\b\.?(?:,?\s+(\d{{4}})\b)?")));
    static NUMERIC: LazyLock<Regex> =
        LazyLock::new(|| ci(&format!(r"\b(?:on\s+)?(?:(?:{DAYS}),?\s+)?(\d{{1,2}})[/-](\d{{1,2}})(?:[/-](\d{{2}}|\d{{4}}))?\b")));
    static THE_NTH: LazyLock<Regex> = LazyLock::new(|| ci(&format!(r"\b(?:on\s+)?(?:(?:{DAYS}),?\s+)?the\s+(\d{{1,2}})(?:st|nd|rd|th)\b(?:\s+of\s+(?:this|the|next)\s+month\b)?")));
    let month_of = |s: &str| -> u32 {
        let s = s.to_lowercase();
        ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| s.starts_with(m)).map_or(0, |i| i as u32 + 1)
    };
    let num = |m: &regex::Captures, i: usize| -> i32 { m.get(i).and_then(|x| x.as_str().parse().ok()).unwrap_or(0) };
    let next = |month: u32, day: u32, year: i32| -> Option<NaiveDate> {
        if year > 0 {
            return NaiveDate::from_ymd_opt(if year < 100 { year + 2000 } else { year }, month, day);
        }
        (today.year()..=today.year() + 1).find_map(|y| NaiveDate::from_ymd_opt(y, month, day).filter(|d| *d >= today))
    };
    let span = |m: &regex::Captures| {
        let w = m.get(0).expect("match");
        (w.start(), w.end())
    };
    if let Some(m) = MONTH_DAY.captures(text) {
        let (a, b) = span(&m);
        return next(month_of(&m[1]), num(&m, 2) as u32, num(&m, 3)).map(|d| (d, a, b));
    }
    if let Some(m) = DAY_OF_MONTH.captures(text) {
        let (a, b) = span(&m);
        return next(month_of(&m[2]), num(&m, 1) as u32, num(&m, 3)).map(|d| (d, a, b));
    }
    if let Some(m) = NUMERIC.captures(text) {
        let (a, b) = span(&m);
        return next(num(&m, 1) as u32, num(&m, 2) as u32, num(&m, 3)).map(|d| (d, a, b));
    }
    if let Some(m) = THE_NTH.captures(text) {
        let (a, b) = span(&m);
        let day = num(&m, 1) as u32;
        // This month if it hasn't passed, otherwise the next month that has that day.
        let found = (0..3).find_map(|i| {
            let total = today.year() * 12 + today.month0() as i32 + i;
            NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, day).filter(|x| *x >= today)
        });
        return found.map(|d| (d, a, b));
    }
    None
}

pub fn quick_reminder(text: &str, now: NaiveDateTime) -> Option<(String, NaiveDateTime)> {
    const NUM: &str = r"(\d+(?:\.\d+)?|a|an|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|forty|forty-five|fifty|sixty|ninety|a couple of|a few)";
    static IN: LazyLock<Regex> = LazyLock::new(|| {
        ci(&format!(r"\b(?:in|after)\s+(?:(half an hour|half a hour|an hour and a half|a half hour)|{NUM}\s*(?:and a half\s+)?(minutes?|mins?|hours?|hrs?|days?|weeks?)(\s+and a half)?)\b"))
    });
    static AT: LazyLock<Regex> = LazyLock::new(|| {
        ci(r"\b(?:at|by)\s+(?:(noon|midday|midnight)|(\d{1,2})(?::(\d{2}))?\s*(a\.?m\.?|p\.?m\.?)?)\b|\b(noon|midnight|(\d{1,2})(?::(\d{2}))?\s*(a\.?m\.?|p\.?m\.?))")
    });
    static DAY: LazyLock<Regex> = LazyLock::new(|| {
        ci(r"\b(?:(day after tomorrow)|(tomorrow)|(today)|(tonight)|(?:on\s+|next\s+|this\s+)?(monday|tuesday|wednesday|thursday|friday|saturday|sunday))\b")
    });
    let number = |w: &str| -> f64 {
        match w.to_lowercase().as_str() {
            "a" | "an" | "one" => 1.0,
            "two" | "a couple of" => 2.0,
            "three" | "a few" => 3.0,
            "four" => 4.0,
            "five" => 5.0,
            "six" => 6.0,
            "seven" => 7.0,
            "eight" => 8.0,
            "nine" => 9.0,
            "ten" => 10.0,
            "eleven" => 11.0,
            "twelve" => 12.0,
            "fifteen" => 15.0,
            "twenty" => 20.0,
            "thirty" => 30.0,
            "forty" => 40.0,
            "forty-five" => 45.0,
            "fifty" => 50.0,
            "sixty" => 60.0,
            "ninety" => 90.0,
            other => other.parse().unwrap_or(0.0),
        }
    };
    let now = now.date().and_time(hm(now.hour(), now.minute()));
    let mut t = format!(" {} ", text.trim());
    let cut = |t: &str, start: usize, end: usize| format!("{} {}", &t[..start], &t[end..]);
    let when;
    if let Some(m) = IN.captures(&t) {
        let whole = m.get(0).expect("match");
        let minutes = if let Some(g) = m.get(1) {
            if g.as_str().to_lowercase().contains("and a half") { 90.0 } else { 30.0 }
        } else {
            let half = m.get(4).is_some() || whole.as_str().to_lowercase().contains(" and a half ");
            let n = number(m.get(2).map_or("", |x| x.as_str())) + if half { 0.5 } else { 0.0 };
            let u = m.get(3).map_or("", |x| x.as_str()).to_lowercase();
            n * if u.starts_with('m') { 1.0 } else if u.starts_with('h') { 60.0 } else if u.starts_with('d') { 1440.0 } else { 10080.0 }
        };
        if minutes < 1.0 {
            return None;
        }
        when = now + Duration::minutes(minutes.round() as i64);
        t = cut(&t, whole.start(), whole.end());
    } else {
        // A date ("January 5", "on Tuesday, January 5th at 3", "5 January 2027", "1/5", "the 5th")
        // comes out first, so its day number isn't taken for a time, and the weekday with it goes too.
        let date = reminder_date(&t, now.date());
        if let Some((_, start, end)) = date {
            t = cut(&t, start, end);
        }
        let d = if date.is_some() { None } else { DAY.captures(&t) };
        let a = AT.captures(&t);
        if a.is_none() && d.is_none() && date.is_none() {
            return None;
        }
        let day_given = d.is_some() || date.is_some();
        let tonight = d.as_ref().is_some_and(|d| d.get(4).is_some());
        let mut day = date.map_or(now.date(), |x| x.0);
        if let Some(d) = &d {
            if d.get(1).is_some() {
                day += Duration::days(2);
            } else if d.get(2).is_some() {
                day += Duration::days(1);
            } else if let Some(w) = d.get(5).and_then(|w| weekday_from(w.as_str())) {
                let ahead = days_ahead(now.date(), w);
                day += Duration::days(if ahead == 0 { 7 } else { ahead });
            }
        }
        let time_of_day;
        if let Some(a) = &a {
            let word = a.get(1).or_else(|| a.get(5)).map_or(String::new(), |w| w.as_str().to_lowercase());
            if word == "noon" || word == "midday" {
                time_of_day = hm(12, 0);
            } else if word == "midnight" {
                time_of_day = hm(0, 0);
            } else {
                let at = a.get(2).is_some();
                let g = |i: usize, j: usize| a.get(if at { i } else { j });
                let mut h: u32 = g(2, 6)?.as_str().parse().ok()?;
                let mi: u32 = g(3, 7).map_or(Some(0), |x| x.as_str().parse().ok())?;
                let ap = g(4, 8).map_or(String::new(), |x| x.as_str().to_lowercase());
                if mi > 59 || h > 23 {
                    return None;
                }
                if ap.starts_with('p') && h < 12 {
                    h += 12;
                } else if ap.starts_with('a') && h == 12 {
                    h = 0;
                } else if ap.is_empty() && (1..=12).contains(&h) {
                    if tonight && h < 12 {
                        h += 12;
                    } else if !day_given {
                        // "at 4": the next 4 o'clock.
                        if now.date().and_time(hm(h, mi)) <= now && h < 12 {
                            h += 12;
                        }
                    } else if (1..=6).contains(&h) {
                        // "tomorrow at 3" is more likely the afternoon.
                        h += 12;
                    }
                }
                time_of_day = hm(h, mi);
            }
            let whole = a.get(0).expect("match");
            t = cut(&t, whole.start(), whole.end());
        } else {
            time_of_day = if tonight { hm(19, 0) } else { hm(9, 0) };
        }
        let mut w = day.and_time(time_of_day);
        if !day_given && w <= now {
            w += Duration::days(1);
        }
        if w <= now {
            return None;
        }
        when = w;
        if date.is_none()
            && let Some(d) = DAY.find(&t)
        {
            t = cut(&t, d.start(), d.end());
        }
    }
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));
    static LEAD: LazyLock<Regex> = LazyLock::new(|| ci(r"^(?:please\s+)?(?:fido,?\s+)?(?:please\s+)?(?:remind me|reminder)\s*(?:to|that|about|of)?\b"));
    static EDGES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\s,:;-]+|[\s,:;-]+$").expect("valid"));
    static JOIN: LazyLock<Regex> = LazyLock::new(|| ci(r"^(?:to|that|and|then)\s+"));
    static TAIL: LazyLock<Regex> = LazyLock::new(|| ci(r"\s+(?:to|on|at)$"));
    static PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+([,.!?])").expect("valid"));
    let t = SPACES.replace_all(&t, " ").trim().to_owned();
    let t = LEAD.replace(&t, "").trim().to_owned();
    let t = EDGES.replace_all(&t, "").into_owned();
    let t = JOIN.replace(&t, "").into_owned();
    let t = TAIL.replace(&t, "").trim().trim_end_matches(['.', '!', ',']).to_owned();
    let t = PUNCT.replace_all(&t, "$1").into_owned();
    if t.is_empty() {
        return None;
    }
    Some((upper_first(&t), when))
}

/// "at 4:00 PM today", "at 9:00 AM tomorrow", or the whole date further off.
pub fn when_said(when: NaiveDateTime, now: NaiveDateTime) -> String {
    if when.date() == now.date() {
        format!("at {} today", datetext::time(when))
    } else if when.date() == now.date() + Duration::days(1) {
        format!("at {} tomorrow", datetext::time(when))
    } else {
        format!("on {}", datetext::date_and_time(when))
    }
}

/// A possible event found in what the user wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct FoundEvent {
    pub title: String,
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
}

impl FoundEvent {
    pub fn when(&self) -> NaiveDateTime {
        self.date.and_time(self.time.unwrap_or(hm(0, 0)))
    }
}

/// Future plans in an entry, like "Biscuit has a grooming appointment at 10:00 AM on December 30."
/// Dates are read from the day the entry was written. Only plans still to come are offered.
pub fn find_events(text: &str, written: NaiveDateTime, now: NaiveDateTime) -> Vec<FoundEvent> {
    const MONTHS: &str = "january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|jul|aug|sep|sept|oct|nov|dec";
    const DAYS: &str = "monday|tuesday|wednesday|thursday|friday|saturday|sunday";
    static MONTH_DAY: LazyLock<Regex> =
        LazyLock::new(|| ci(&format!(r"\b(?:on\s+)?(?:(?:{DAYS}),?\s+)?(?:the\s+)?({MONTHS})\.?\s+(\d{{1,2}})(?:st|nd|rd|th)?\b(?:,?\s+(\d{{4}})\b)?")));
    static DAY_OF_MONTH: LazyLock<Regex> =
        LazyLock::new(|| ci(&format!(r"\b(?:on\s+)?(?:(?:{DAYS}),?\s+)?(?:the\s+)?(\d{{1,2}})(?:st|nd|rd|th)?\s+(?:of\s+)?({MONTHS})\b(?:,?\s+(\d{{4}})\b)?")));
    static NUMERIC: LazyLock<Regex> = LazyLock::new(|| ci(r"\b(?:on\s+)?(\d{1,2})/(\d{1,2})(?:/(\d{2,4}))?\b"));
    static THE_NTH: LazyLock<Regex> = LazyLock::new(|| ci(r"\b(?:on\s+)?the\s+(\d{1,2})(?:st|nd|rd|th)\b"));
    static RELATIVE: LazyLock<Regex> = LazyLock::new(|| ci(r"\b(tomorrow|tonight|today|day after tomorrow)\b"));
    static WEEKDAY: LazyLock<Regex> = LazyLock::new(|| ci(&format!(r"\b(?:(next|this|on)\s+)?({DAYS})\b")));
    static IN_DAYS: LazyLock<Regex> = LazyLock::new(|| ci(r"\bin\s+(a|an|one|two|three|four|five|six|seven|\d{1,2})\s+(day|days|week|weeks)\b"));
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| ci(r"\b(?:at\s+|by\s+|around\s+)?(?:(noon|midday|midnight)|(\d{1,2})(?::(\d{2}))?\s*(a\.?m\.?|p\.?m\.?)|\bat\s(\d{1,2}):(\d{2}))\b"));
    static PAST: LazyLock<Regex> = LazyLock::new(|| {
        ci(r"\b(was|were|went|did|had|saw|got|came|visited|met|called|finished|left|ate|celebrated|happened|played|watched|read|listened|talked|last|yesterday|ago|used to)\b")
    });
    static FUTURE: LazyLock<Regex> = LazyLock::new(|| {
        ci(r"\b(will|going to|gonna|have to|has to|need to|needs to|is coming|are coming|next|tomorrow|tonight|plan|plans|planning|scheduled|appointment is|due)\b")
    });
    static PLANNY: LazyLock<Regex> = LazyLock::new(|| ci(r"\b(will|going to|have to|need to|appointment|meeting|plan|planning|gonna|is coming|are coming)\b"));
    static SENTENCES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^.!?\n]+[.!?]*").expect("valid"));
    static AMPM: LazyLock<Regex> = LazyLock::new(|| ci(r"\b([ap])\.\s?m\."));
    static TITLES: LazyLock<Regex> = LazyLock::new(|| ci(r"\b(Dr|Mr|Mrs|Ms|St|Mt|Jr|Sr)\."));
    static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{4}").expect("valid"));
    let num = |w: &str| -> i64 {
        match w.to_lowercase().as_str() {
            "a" | "an" | "one" => 1,
            "two" => 2,
            "three" => 3,
            "four" => 4,
            "five" => 5,
            "six" => 6,
            "seven" => 7,
            other => other.parse().unwrap_or(0),
        }
    };
    let month_of = |s: &str| -> u32 {
        let s = s.to_lowercase();
        ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| s.starts_with(m)).map_or(0, |i| i as u32 + 1)
    };
    let upcoming = |month: u32, day: u32, year: i32, from: NaiveDate| -> Option<NaiveDate> {
        if !(1..=12).contains(&month) || day < 1 {
            return None;
        }
        if year > 0 {
            let y = if year < 100 { year + 2000 } else { year };
            return NaiveDate::from_ymd_opt(y, month, day);
        }
        (from.year()..=from.year() + 1).find_map(|y| NaiveDate::from_ymd_opt(y, month, day).filter(|d| *d >= from))
    };
    let text = AMPM.replace_all(text, "${1}m");
    let text = TITLES.replace_all(&text, "$1");
    let w = written.date();
    let mut found = Vec::new();
    for sm in SENTENCES.find_iter(&text) {
        let sentence = sm.as_str().trim();
        if sentence.chars().count() < 4 {
            continue;
        }
        let g = |c: &regex::Captures, i: usize| c.get(i).map_or("", |m| m.as_str()).to_owned();
        let (date, dm, has_year): (Option<NaiveDate>, String, bool) = if let Some(m) = MONTH_DAY.captures(sentence) {
            (upcoming(month_of(&g(&m, 1)), g(&m, 2).parse().unwrap_or(0), g(&m, 3).parse().unwrap_or(0), w), g(&m, 0), m.get(3).is_some())
        } else if let Some(m) = DAY_OF_MONTH.captures(sentence) {
            (upcoming(month_of(&g(&m, 2)), g(&m, 1).parse().unwrap_or(0), g(&m, 3).parse().unwrap_or(0), w), g(&m, 0), m.get(3).is_some())
        } else if let Some(m) = NUMERIC.captures(sentence).filter(|m| !TIME.is_match(&g(m, 0))) {
            (upcoming(g(&m, 1).parse().unwrap_or(0), g(&m, 2).parse().unwrap_or(0), g(&m, 3).parse().unwrap_or(0), w), g(&m, 0), m.get(3).is_some())
        } else if let Some(m) = RELATIVE.captures(sentence) {
            let word = g(&m, 1).to_lowercase();
            let d = match word.as_str() {
                "tomorrow" => w + Duration::days(1),
                "day after tomorrow" => w + Duration::days(2),
                _ => w,
            };
            (Some(d), g(&m, 0), false)
        } else if let Some(m) = IN_DAYS.captures(sentence) {
            let n = num(&g(&m, 1));
            (Some(w + Duration::days(if g(&m, 2).to_lowercase().starts_with("week") { 7 * n } else { n })), g(&m, 0), false)
        } else if let Some(m) = THE_NTH.captures(sentence) {
            let day: u32 = g(&m, 1).parse().unwrap_or(0);
            let mut d = None;
            for i in 0..3 {
                let total = w.year() * 12 + w.month0() as i32 + i;
                if let Some(x) = NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, day).filter(|x| *x >= w) {
                    d = Some(x);
                    break;
                }
            }
            (d, g(&m, 0), false)
        } else if let Some(m) = WEEKDAY.captures(sentence).filter(|m| m.get(1).is_some() || PLANNY.is_match(sentence)) {
            let want = weekday_from(&g(&m, 2)).unwrap_or(Weekday::Mon);
            let ahead = days_ahead(w, want);
            (Some(w + Duration::days(if ahead == 0 { 7 } else { ahead })), g(&m, 0), false)
        } else {
            (None, String::new(), false)
        };
        let Some(date) = date else { continue };
        // Writing about what already happened isn't a plan: "We went to the vet on Friday."
        if PAST.is_match(sentence) && !FUTURE.is_match(sentence) {
            continue;
        }
        // A day and month with no year, more than half a year away, is probably about the past.
        let has_year = has_year || YEAR.is_match(&dm);
        if !has_year && (date - w).num_days() > 183 {
            continue;
        }
        let mut time = None;
        let mut tm_text = None;
        if let Some(tm) = TIME.captures(sentence) {
            if let Some(word) = tm.get(1) {
                time = Some(if word.as_str().eq_ignore_ascii_case("midnight") { hm(0, 0) } else { hm(12, 0) });
            } else if let Some(h) = tm.get(2) {
                let h: u32 = h.as_str().parse().unwrap_or(99);
                let mi: u32 = tm.get(3).map_or(0, |m| m.as_str().parse().unwrap_or(99));
                let pm = tm.get(4).is_some_and(|x| x.as_str().to_lowercase().starts_with('p'));
                if (1..=12).contains(&h) && mi < 60 {
                    time = Some(hm(h % 12 + if pm { 12 } else { 0 }, mi));
                }
            } else if let (Some(h), Some(mi)) = (tm.get(5), tm.get(6)) {
                let (h, mi): (u32, u32) = (h.as_str().parse().unwrap_or(99), mi.as_str().parse().unwrap_or(99));
                if h <= 23 && mi < 60 {
                    // "at 3:00" is more likely afternoon.
                    time = Some(hm(if (1..=6).contains(&h) { h + 12 } else { h }, mi));
                }
            }
            if time.is_some() {
                tm_text = Some(tm.get(0).expect("match").as_str().to_owned());
            }
        }
        if dm.to_lowercase().contains("tonight") && time.is_none() {
            time = Some(hm(19, 0));
        }
        // "Today" with no time is usually about what's happening now, not a plan.
        if dm.eq_ignore_ascii_case("today") && time.is_none() {
            continue;
        }
        let when = date.and_time(time.unwrap_or(hm(23, 59)));
        if when <= now {
            continue;
        }
        let mut title = sentence.to_owned();
        if let Some(tt) = &tm_text {
            title = title.replacen(tt.as_str(), " ", 1);
        }
        if !dm.is_empty() {
            title = title.replacen(dm.as_str(), " ", 1);
        }
        static SP2: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").expect("valid"));
        static LEAD: LazyLock<Regex> = LazyLock::new(|| ci(r"^(?:and|so|but|also|then|oh|well)\b[\s,]*"));
        static TRAIL: LazyLock<Regex> = LazyLock::new(|| ci(r"(?:\s*\b(?:at|on|by|for|around|in)\b)+\s*([.!?,]*)$"));
        static PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+([,.!?])").expect("valid"));
        static IS: LazyLock<Regex> = LazyLock::new(|| ci(r"\s+(?:is|are|will be|was)$"));
        let t = SP2.replace_all(&title, " ").trim().to_owned();
        let t = LEAD.replace(&t, "").into_owned();
        let t = TRAIL.replace(&t, "$1").into_owned();
        let t = PUNCT.replace_all(&t, "$1").trim().trim_matches([',', ' ']).trim_end_matches(['.', '!', ' ']).trim_end_matches(',').to_owned();
        let t = IS.replace(&t, "").trim().to_owned();
        let title = if t.is_empty() { "Event".to_owned() } else { upper_first(&t) };
        found.push(FoundEvent { title, date, time });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, mi, 0).unwrap()
    }

    #[test]
    fn repeats() {
        let e = CalendarEvent { start: at(2026, 1, 31, 9, 0), repeat: repeats::MONTHLY.into(), ..CalendarEvent::default() };
        assert_eq!(e.next_occurrence(at(2026, 2, 10, 0, 0)), Some(at(2026, 2, 28, 9, 0)));
        let e = CalendarEvent { start: at(2026, 12, 18, 9, 0), repeat: repeats::WEEKDAYS.into(), ..CalendarEvent::default() };
        assert_eq!(e.next_occurrence(at(2026, 12, 19, 10, 0)), Some(at(2026, 12, 21, 9, 0)));
        let e = CalendarEvent { start: at(2026, 12, 1, 8, 0), repeat: repeats::DAILY.into(), ..CalendarEvent::default() };
        assert_eq!(e.next_occurrence(at(2026, 12, 22, 8, 30)), Some(at(2026, 12, 23, 8, 0)));
    }

    #[test]
    fn reminders_come_due_and_go() {
        let mut d = CalendarData::default();
        let e = CalendarEvent {
            title: "Vet".into(),
            start: at(2026, 12, 23, 10, 0),
            reminders: vec![remind_when::MORNING_OF.into(), remind_when::HOUR_BEFORE.into()],
            ..CalendarEvent::default()
        };
        d.events.push(e);
        assert!(d.due(480, at(2026, 12, 23, 7, 0)).is_empty());
        let due = d.due(480, at(2026, 12, 23, 8, 1));
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].when, remind_when::MORNING_OF);
        d.answer(&due[0], 480, at(2026, 12, 23, 8, 1));
        assert!(d.due(480, at(2026, 12, 23, 8, 30)).is_empty());
        let due = d.due(480, at(2026, 12, 23, 9, 0));
        assert_eq!(due[0].when, remind_when::HOUR_BEFORE);
        d.snooze(&due[0], at(2026, 12, 23, 9, 10));
        assert!(d.due(480, at(2026, 12, 23, 9, 5)).is_empty());
        assert_eq!(d.due(480, at(2026, 12, 23, 9, 11)).len(), 1);
        let json = serde_json::to_string(&d).unwrap();
        assert!(json.contains(r#""Snoozed":[{"Key":""#), "{json}");
        let back: CalendarData = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn quick_reminders() {
        let now = at(2026, 12, 22, 15, 10);
        assert_eq!(quick_reminder("in 20 minutes, check the laundry", now), Some(("Check the laundry".into(), at(2026, 12, 22, 15, 30))));
        assert_eq!(quick_reminder("take dinner out at 4", now), Some(("Take dinner out".into(), at(2026, 12, 22, 16, 0))));
        assert_eq!(quick_reminder("tomorrow at 9 am call the vet", now), Some(("Call the vet".into(), at(2026, 12, 23, 9, 0))));
        assert_eq!(quick_reminder("remind me to feed the dog in an hour and a half", now), Some(("Feed the dog".into(), at(2026, 12, 22, 16, 40))));
        assert_eq!(quick_reminder("nothing here", now), None);
        // Dates: the day written, not tomorrow. Its number isn't a time; the weekday with it goes too.
        assert_eq!(quick_reminder("January 5 at 3, call the vet", now), Some(("Call the vet".into(), at(2027, 1, 5, 15, 0))));
        assert_eq!(quick_reminder("on Tuesday, January 5th at 10:30 AM, dentist", now), Some(("Dentist".into(), at(2027, 1, 5, 10, 30))));
        assert_eq!(quick_reminder("pay the rent on 1/3", now), Some(("Pay the rent".into(), at(2027, 1, 3, 9, 0))));
        assert_eq!(quick_reminder("December 28 at 7 pm, book club", now), Some(("Book club".into(), at(2026, 12, 28, 19, 0))));
        assert_eq!(quick_reminder("remind me to call Mom on December 20", now), Some(("Call Mom".into(), at(2027, 12, 20, 9, 0))));
        assert_eq!(quick_reminder("5 January 2027 at 2 pm, haircut", now), Some(("Haircut".into(), at(2027, 1, 5, 14, 0))));
        assert_eq!(quick_reminder("on the 30th at 4, set up a ride", now), Some(("Set up a ride".into(), at(2026, 12, 30, 16, 0))));
        assert_eq!(quick_reminder("12/25/2026 at noon, open presents", now), Some(("Open presents".into(), at(2026, 12, 25, 12, 0))));
        assert_eq!(quick_reminder("on December 22 at 3 pm, too late", now), None);
        assert_eq!(quick_reminder("today at 5 pm, feed the dog", now), Some(("Feed the dog".into(), at(2026, 12, 22, 17, 0))));
        assert_eq!(when_said(at(2026, 12, 23, 9, 0), now), "at 9:00 AM tomorrow");
    }

    #[test]
    fn finds_plans() {
        let written = at(2026, 12, 22, 20, 0);
        let f = find_events("The dog has a grooming appointment at 10:00 AM on December 30. We went to the vet on Friday.", written, written);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].title, "The dog has a grooming appointment");
        assert_eq!(f[0].when(), at(2026, 12, 30, 10, 0));
        let f = find_events("I need to call Mom tomorrow.", written, written);
        assert_eq!(f[0].date, NaiveDate::from_ymd_opt(2026, 12, 23).unwrap());
        assert!(f[0].time.is_none());
    }
}
