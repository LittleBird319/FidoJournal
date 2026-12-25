//! How dates and times are written and read. Dates are shown the user's way:
//! "Monday, July 4, 2005". Times: "12:00 AM", never seconds.

use std::sync::LazyLock;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use regex::Regex;

const MONTHS: [&str; 12] =
    ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

pub fn date(d: NaiveDateTime) -> String {
    d.format("%A, %B %-d, %Y").to_string()
}

pub fn date_only(d: NaiveDate) -> String {
    d.format("%A, %B %-d, %Y").to_string()
}

pub fn time(t: NaiveDateTime) -> String {
    t.format("%-I:%M %p").to_string()
}

pub fn date_and_time(d: NaiveDateTime) -> String {
    format!("{}, {}", date(d), time(d))
}

pub fn month_year(d: NaiveDateTime) -> String {
    d.format("%B %Y").to_string()
}

/// "July 4".
pub fn month_day(month: u32, day: u32) -> String {
    NaiveDate::from_ymd_opt(2000, month, day).map(|d| d.format("%B %-d").to_string()).unwrap_or_default()
}

pub fn month_name(month: u32) -> String {
    NaiveDate::from_ymd_opt(2000, month, 1).map(|d| d.format("%B").to_string()).unwrap_or_default()
}

/// Drops seconds and smaller, so every time is to the minute.
pub fn to_minute(d: NaiveDateTime) -> NaiveDateTime {
    d.with_second(0).and_then(|d| d.with_nanosecond(0)).unwrap_or(d)
}

/// English plurals, never "1 entries", with thousands marked: count(1200, "entry", "entries") is "1,200 entries".
pub fn count(n: usize, one: &str, many: &str) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{grouped} {}", if n == 1 { one } else { many })
}

static TIME_12: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(\d{1,2}):(\d{2})[\s\u{00a0}\u{202f}]*([AaPp])\.?[Mm]\.?\s*$").expect("valid"));
static TIME_24: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,2}):(\d{2})\s*$").expect("valid"));

/// Reads a time like "6:15 PM", "6:15pm" or "18:15".
pub fn try_time(s: &str) -> Option<NaiveTime> {
    if let Some(m) = TIME_12.captures(s) {
        let (h, min): (u32, u32) = (m[1].parse().ok()?, m[2].parse().ok()?);
        if !(1..=12).contains(&h) || min > 59 {
            return None;
        }
        let pm = m[3].eq_ignore_ascii_case("p");
        return NaiveTime::from_hms_opt(h % 12 + if pm { 12 } else { 0 }, min, 0);
    }
    let m = TIME_24.captures(s)?;
    let (h, min): (u32, u32) = (m[1].parse().ok()?, m[2].parse().ok()?);
    if h > 23 || min > 59 {
        return None;
    }
    NaiveTime::from_hms_opt(h, min, 0)
}

static LONG_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[A-Za-z]+,?\s+)?([A-Za-z]+)\.?\s+(\d{1,2})(?:st|nd|rd|th)?,?\s+(\d{4})\s*$").expect("valid")
});
static DAY_FIRST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:[A-Za-z]+,?\s+)?(\d{1,2})\s+([A-Za-z]+)\.?,?\s+(\d{4})\s*$").expect("valid"));
static NUMERIC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(\d{1,2})[/\-.](\d{1,2})[/\-.](\d{2}|\d{4})\s*$").expect("valid"));
static ISO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{4})-(\d{1,2})-(\d{1,2})\s*$").expect("valid"));

fn month(name: &str) -> u32 {
    let name = name.to_lowercase();
    if name.len() < 3 {
        return 0;
    }
    MONTHS.iter().position(|m| m.starts_with(&name)).map_or(0, |i| i as u32 + 1)
}

fn make(y: i32, m: u32, d: u32) -> Option<NaiveDate> {
    if !(1..=9999).contains(&y) {
        return None;
    }
    NaiveDate::from_ymd_opt(y, m, d)
}

/// Reads a date typed by the user: "Monday, July 4, 2005", "July 4 2005", "19 March 2024",
/// "7/4/2005", "2005-07-04", "today", "yesterday". The weekday, if written, isn't checked.
pub fn try_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    try_date_with(s, today, true)
}

/// A date written out in a file: as [`try_date`], but words like "today" don't count.
pub fn try_written_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    try_date_with(s, today, false)
}

fn try_date_with(s: &str, today: NaiveDate, words: bool) -> Option<NaiveDate> {
    let t = s.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    if words {
        match t.as_str() {
            "today" => return Some(today),
            "yesterday" => return Some(today - Duration::days(1)),
            "tomorrow" => return Some(today + Duration::days(1)),
            _ => {}
        }
        if let Partial::MonthDay(m, d) = try_partial(s) {
            return make(today.year(), m, d);
        }
    }
    if let Some(c) = LONG_DATE.captures(s) {
        let mo = month(&c[1]);
        return if mo > 0 { make(c[3].parse().ok()?, mo, c[2].parse().ok()?) } else { None };
    }
    if let Some(c) = DAY_FIRST.captures(s) {
        let mo = month(&c[2]);
        return if mo > 0 { make(c[3].parse().ok()?, mo, c[1].parse().ok()?) } else { None };
    }
    if let Some(c) = ISO.captures(s) {
        return make(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?);
    }
    if let Some(c) = NUMERIC.captures(s) {
        let mut y: i32 = c[3].parse().ok()?;
        if y < 100 {
            y += if y > today.year() % 100 + 1 { 1900 } else { 2000 };
        }
        return make(y, c[1].parse().ok()?, c[2].parse().ok()?);
    }
    None
}

/// A date with something left out, for going to a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partial {
    None,
    /// "March 19" or "3/19": no year.
    MonthDay(u32, u32),
    /// "March 2019".
    MonthYear(u32, i32),
    /// "March".
    Month(u32),
    /// "2019".
    Year(i32),
}

static MONTH_DAY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*([A-Za-z]+)\.?\s+(\d{1,2})(?:st|nd|rd|th)?\s*$").expect("valid"));
static DAY_MONTH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(\d{1,2})(?:st|nd|rd|th)?\s+(?:of\s+)?([A-Za-z]+)\.?\s*$").expect("valid"));
static NUM_MONTH_DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,2})[/\-](\d{1,2})\s*$").expect("valid"));
static MONTH_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([A-Za-z]+)\.?,?\s+(\d{4})\s*$").expect("valid"));
static NUM_MONTH_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,2})[/\-](\d{4})\s*$").expect("valid"));
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{4})\s*$").expect("valid"));
static MONTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([A-Za-z]+)\.?\s*$").expect("valid"));

fn days_in(month: u32) -> u32 {
    // In a leap year, so February 29 counts.
    (28..=31).rev().find(|&d| NaiveDate::from_ymd_opt(2000, month, d).is_some()).unwrap_or(0)
}

fn partial_month_day(m: u32, d: u32) -> Partial {
    if (1..=12).contains(&m) && d >= 1 && d <= days_in(m) { Partial::MonthDay(m, d) } else { Partial::None }
}

pub fn try_partial(s: &str) -> Partial {
    if s.trim().is_empty() {
        return Partial::None;
    }
    if let Some(c) = MONTH_DAY.captures(s) {
        let m = month(&c[1]);
        if m > 0 {
            return partial_month_day(m, c[2].parse().unwrap_or(0));
        }
    }
    if let Some(c) = DAY_MONTH.captures(s) {
        let m = month(&c[2]);
        if m > 0 {
            return partial_month_day(m, c[1].parse().unwrap_or(0));
        }
    }
    if let Some(c) = NUM_MONTH_DAY.captures(s) {
        return partial_month_day(c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0));
    }
    if let Some(c) = MONTH_YEAR.captures(s) {
        let m = month(&c[1]);
        if m > 0 {
            let y: i32 = c[2].parse().unwrap_or(0);
            return if y >= 1 { Partial::MonthYear(m, y) } else { Partial::None };
        }
    }
    if let Some(c) = NUM_MONTH_YEAR.captures(s) {
        let (m, y): (u32, i32) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0));
        return if (1..=12).contains(&m) && y >= 1 { Partial::MonthYear(m, y) } else { Partial::None };
    }
    if let Some(c) = YEAR.captures(s) {
        let y: i32 = c[1].parse().unwrap_or(0);
        return if (1..9999).contains(&y) { Partial::Year(y) } else { Partial::None };
    }
    if let Some(c) = MONTH.captures(s) {
        let m = month(&c[1]);
        if m > 0 {
            return Partial::Month(m);
        }
    }
    Partial::None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn writes_dates_the_users_way() {
        let t = d(2005, 7, 4).and_hms_opt(0, 0, 0).unwrap();
        assert_eq!(date_and_time(t), "Monday, July 4, 2005, 12:00 AM");
        assert_eq!(month_year(t), "July 2005");
        assert_eq!(count(1, "entry", "entries"), "1 entry");
        assert_eq!(count(1234, "entry", "entries"), "1,234 entries");
    }

    #[test]
    fn reads_times() {
        assert_eq!(try_time("6:15 PM"), NaiveTime::from_hms_opt(18, 15, 0));
        assert_eq!(try_time("6:15pm"), NaiveTime::from_hms_opt(18, 15, 0));
        assert_eq!(try_time("12:00\u{202f}AM"), NaiveTime::from_hms_opt(0, 0, 0));
        assert_eq!(try_time("18:15"), NaiveTime::from_hms_opt(18, 15, 0));
        assert_eq!(try_time("13:00 PM"), None);
        assert_eq!(try_time("soon"), None);
    }

    #[test]
    fn reads_dates() {
        let today = d(2026, 12, 21);
        assert_eq!(try_date("Monday, July 4, 2005", today), Some(d(2005, 7, 4)));
        assert_eq!(try_date("July 4th 2005", today), Some(d(2005, 7, 4)));
        assert_eq!(try_date("19 March 2024", today), Some(d(2024, 3, 19)));
        assert_eq!(try_date("7/4/2005", today), Some(d(2005, 7, 4)));
        assert_eq!(try_date("7/4/05", today), Some(d(2005, 7, 4)));
        assert_eq!(try_date("7/4/99", today), Some(d(1999, 7, 4)));
        assert_eq!(try_date("2005-07-04", today), Some(d(2005, 7, 4)));
        assert_eq!(try_date("yesterday", today), Some(d(2026, 12, 20)));
        assert_eq!(try_date("March 19", today), Some(d(2026, 3, 19)));
        assert_eq!(try_written_date("today", today), None);
        assert_eq!(try_date("February 30, 2020", today), None);
    }

    #[test]
    fn reads_partial_dates() {
        assert_eq!(try_partial("March 19"), Partial::MonthDay(3, 19));
        assert_eq!(try_partial("19th of March"), Partial::MonthDay(3, 19));
        assert_eq!(try_partial("2/29"), Partial::MonthDay(2, 29));
        assert_eq!(try_partial("March 2019"), Partial::MonthYear(3, 2019));
        assert_eq!(try_partial("3/2019"), Partial::MonthYear(3, 2019));
        assert_eq!(try_partial("2019"), Partial::Year(2019));
        assert_eq!(try_partial("Mar"), Partial::Month(3));
        assert_eq!(try_partial("July 4, 2019"), Partial::None);
    }
}

/// Whether a day from another year counts as "on this day": the same month and day, and in a year with
/// no February 29, entries from a February 29 come up on February 28.
pub fn same_day_of_year(day: NaiveDate, today: NaiveDate) -> bool {
    if day.month() == today.month() && day.day() == today.day() {
        return true;
    }
    let leap = NaiveDate::from_ymd_opt(today.year(), 2, 29).is_some();
    !leap && today.month() == 2 && today.day() == 28 && day.month() == 2 && day.day() == 29
}

#[cfg(test)]
mod on_this_day_tests {
    use super::*;
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    #[test]
    fn same_day() {
        assert!(same_day_of_year(d(2020, 12, 25), d(2026, 12, 25)));
        assert!(!same_day_of_year(d(2020, 12, 24), d(2026, 12, 25)));
        assert!(same_day_of_year(d(2024, 2, 29), d(2026, 2, 28)), "a leap day shows on the 28th");
        assert!(!same_day_of_year(d(2024, 2, 29), d(2028, 2, 28)), "in a leap year it waits for the 29th");
        assert!(same_day_of_year(d(2024, 2, 29), d(2028, 2, 29)));
        assert!(same_day_of_year(d(2023, 2, 28), d(2026, 2, 28)));
    }
}
