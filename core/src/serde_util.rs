//! How Fido's files store things, so the Rust Fido reads and writes exactly what the C# Fido did.
//!
//! Times are local, to the second, written like "2026-12-21T17:55:00". A missing value or a null
//! counts as empty, as the C# Fido treated them.

use chrono::NaiveDateTime;
use serde::{Deserialize, Deserializer, Serializer};

pub const TIME_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

/// The time C# uses for "never": the first moment of year 1.
pub fn never() -> NaiveDateTime {
    chrono::NaiveDate::from_ymd_opt(1, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)).expect("year 1 exists")
}

pub mod time {
    use super::{TIME_FORMAT, never};
    use chrono::NaiveDateTime;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(t: &NaiveDateTime, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&t.format(TIME_FORMAT).to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<NaiveDateTime, D::Error> {
        let text: Option<String> = Option::deserialize(d)?;
        Ok(text.as_deref().map_or_else(never, parse))
    }

    /// Reads a stored time, with or without fractions of a second. Anything unreadable is "never".
    pub fn parse(text: &str) -> NaiveDateTime {
        let text = text.trim();
        NaiveDateTime::parse_from_str(text, TIME_FORMAT)
            .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f"))
            .unwrap_or_else(|_| never())
    }
}

/// A value that may be missing or null, read as its default (empty text, empty list, zero).
pub fn or_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Writes text that C# kept as null when empty, so either Fido reads it the same.
pub fn empty_as_null<S: Serializer>(v: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(text) if !text.is_empty() => s.serialize_str(text),
        _ => s.serialize_none(),
    }
}

/// A new ID, as C#'s Guid.NewGuid().ToString("N"): 32 lowercase hex digits.
pub fn new_id() -> String {
    let bytes: [u8; 16] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Now, to the second, local time.
pub fn now() -> NaiveDateTime {
    let n = chrono::Local::now().naive_local();
    n.with_nanosecond_zero()
}

trait NoNanos {
    fn with_nanosecond_zero(self) -> Self;
}

impl NoNanos for NaiveDateTime {
    fn with_nanosecond_zero(self) -> Self {
        use chrono::Timelike;
        self.with_nanosecond(0).unwrap_or(self)
    }
}
