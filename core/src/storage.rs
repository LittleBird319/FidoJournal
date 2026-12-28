//! Files: the journal, its backups, and Fido's own settings.
//!
//! The journal is JSON. With a password, it's locked with AES-256 (key made from the password
//! with PBKDF2), and checked with HMAC-SHA256 so a damaged or tampered file is noticed instead of
//! read wrongly. Saving writes a temporary file first and then swaps it in, so a power cut never
//! leaves a half-written journal. All of it matches the C# Fido byte for byte where it matters,
//! so either can open the other's files.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::Sha256;

use crate::{
    fingerprint,
    model::{FILE_VERSION, Journal},
    serde_util::{never, or_default, time},
};

const LOCKED_MARK: &[u8] = b"FIDOLOCK1";
const ITERATIONS: u32 = 200_000;

type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;
type HmacSha256 = Hmac<Sha256>;

#[derive(Debug)]
pub enum JournalError {
    /// The journal is locked and no password was given.
    PasswordNeeded,
    /// The password doesn't open it (or the file was changed).
    WrongPassword,
    /// Damaged, or from a newer Fido; the message says which, in words for the user.
    File(String),
    Io(io::Error),
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PasswordNeeded => write!(f, "This journal has a password."),
            Self::WrongPassword => write!(f, "That password doesn't open this journal."),
            Self::File(message) => write!(f, "{message}"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for JournalError {}

impl From<io::Error> for JournalError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Turns a value into the indented JSON Fido saves.
pub fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

// ---- the journal ----

pub fn is_locked_bytes(data: &[u8]) -> bool {
    data.starts_with(LOCKED_MARK)
}

pub fn is_locked(file: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 9];
    fs::File::open(file).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == LOCKED_MARK
}

pub fn encode(journal: &Journal, password: &str) -> Vec<u8> {
    let plain = to_json(journal).into_bytes();
    if password.is_empty() { plain } else { lock(&plain, password) }
}

pub fn decode(data: &[u8], password: &str) -> Result<Journal, JournalError> {
    let plain;
    let bytes = if is_locked_bytes(data) {
        if password.is_empty() {
            return Err(JournalError::PasswordNeeded);
        }
        plain = unlock(data, password)?;
        &plain[..]
    } else {
        data
    };
    let damaged = || JournalError::File("The journal file couldn't be read. It may be damaged; a backup can be opened instead.".into());
    let text = std::str::from_utf8(bytes).map_err(|_| damaged())?.trim_start_matches('\u{feff}');
    let mut journal: Journal = serde_json::from_str(text).map_err(|_| damaged())?;
    if journal.version > FILE_VERSION {
        return Err(JournalError::File("This journal was saved by a newer Fido. Update Fido to open it.".into()));
    }
    for entry in &mut journal.entries {
        if entry.fingerprint.is_empty() {
            entry.fingerprint = fingerprint::of(entry.when, &entry.text);
        }
    }
    Ok(journal)
}

/// Locks any bytes (a recording) the same way as the journal. Without a password, they're kept as they are.
pub fn lock_bytes(plain: &[u8], password: &str) -> Vec<u8> {
    if password.is_empty() { plain.to_vec() } else { lock(plain, password) }
}

pub fn unlock_bytes(data: &[u8], password: &str) -> Result<Vec<u8>, JournalError> {
    if !is_locked_bytes(data) {
        return Ok(data.to_vec());
    }
    if password.is_empty() {
        return Err(JournalError::PasswordNeeded);
    }
    unlock(data, password)
}

pub fn load(file: &Path, password: &str) -> Result<Journal, JournalError> {
    decode(&fs::read(file)?, password)
}

/// Saves through a temporary file, so the journal is never left half written.
pub fn save(journal: &Journal, file: &Path, password: &str) -> Result<(), JournalError> {
    if let Some(dir) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let mut temp = file.as_os_str().to_owned();
    temp.push(".saving");
    let temp = PathBuf::from(temp);
    fs::write(&temp, encode(journal, password))?;
    swap_in(&temp, file)?;
    Ok(())
}

/// Puts the newly written file in place of the old one. If a drive or synced folder refuses, the
/// old file is kept aside until the new one is in place.
fn swap_in(temp: &Path, file: &Path) -> io::Result<()> {
    if !file.exists() {
        return fs::rename(temp, file);
    }
    if fs::rename(temp, file).is_ok() {
        return Ok(());
    }
    let mut old = file.as_os_str().to_owned();
    old.push(".old");
    let old = PathBuf::from(old);
    if old.exists() {
        fs::remove_file(&old)?;
    }
    fs::rename(file, &old)?;
    fs::rename(temp, file)?;
    let _ = fs::remove_file(&old);
    Ok(())
}

/// Making keys from the password is slow on purpose (it makes guessing passwords slow), so they're
/// kept for this session, and the same salt is reused while the password stays the same. Every
/// save still gets a fresh random IV.
struct KeyCache {
    password: String,
    salt: [u8; 16],
    aes: [u8; 32],
    mac: [u8; 32],
}

static CACHE: Mutex<Option<KeyCache>> = Mutex::new(None);

fn keys(password: &str, salt: &[u8; 16]) -> ([u8; 32], [u8; 32]) {
    let mut cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(c) = cache.as_ref()
        && c.password == password
        && &c.salt == salt
    {
        return (c.aes, c.mac);
    }
    let mut both = [0u8; 64];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, ITERATIONS, &mut both);
    let (mut aes, mut mac) = ([0u8; 32], [0u8; 32]);
    aes.copy_from_slice(&both[..32]);
    mac.copy_from_slice(&both[32..]);
    *cache = Some(KeyCache { password: password.to_owned(), salt: *salt, aes, mac });
    (aes, mac)
}

fn cached_salt(password: &str) -> Option<[u8; 16]> {
    let cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.as_ref().filter(|c| c.password == password).map(|c| c.salt)
}

// Layout: FIDOLOCK1 | salt (16) | iv (16) | cipher text | HMAC (32) over everything before it.
fn lock(plain: &[u8], password: &str) -> Vec<u8> {
    let salt = cached_salt(password).unwrap_or_else(rand::random);
    let iv: [u8; 16] = rand::random();
    let (key, mac_key) = keys(password, &salt);
    let cipher = Aes256CbcEnc::new(&key.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(plain);
    let mut body = Vec::with_capacity(LOCKED_MARK.len() + 32 + cipher.len() + 32);
    body.extend_from_slice(LOCKED_MARK);
    body.extend_from_slice(&salt);
    body.extend_from_slice(&iv);
    body.extend_from_slice(&cipher);
    let mut mac = HmacSha256::new_from_slice(&mac_key).expect("any key length works");
    mac.update(&body);
    body.extend_from_slice(&mac.finalize().into_bytes());
    body
}

fn unlock(data: &[u8], password: &str) -> Result<Vec<u8>, JournalError> {
    let head = LOCKED_MARK.len();
    if data.len() < head + 32 + 16 + 32 {
        return Err(JournalError::File("The journal file is damaged.".into()));
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&data[head..head + 16]);
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&data[head + 16..head + 32]);
    let (key, mac_key) = keys(password, &salt);
    let (body, tag) = data.split_at(data.len() - 32);
    let mut mac = HmacSha256::new_from_slice(&mac_key).expect("any key length works");
    mac.update(body);
    // Checked in constant time, as the C# Fido did.
    mac.verify_slice(tag).map_err(|_| JournalError::WrongPassword)?;
    Aes256CbcDec::new(&key.into(), &iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(&body[head + 32..])
        .map_err(|_| JournalError::File("The journal file is damaged.".into()))
}

// ---- backups ----

pub fn backup_folder_for(settings: &AppSettings, journal_file: &Path) -> PathBuf {
    match settings.backup_folder.as_deref().map(str::trim) {
        Some(folder) if !folder.is_empty() => PathBuf::from(folder),
        _ => journal_file.parent().unwrap_or(Path::new(".")).join("Backups"),
    }
}

/// Copies the journal (still locked, if it has a password) into the backup folder, keeping the newest few.
pub fn backup(settings: &mut AppSettings, journal_file: &Path) -> io::Result<Option<PathBuf>> {
    if !journal_file.exists() {
        return Ok(None);
    }
    let folder = backup_folder_for(settings, journal_file);
    fs::create_dir_all(&folder)?;
    let name = journal_file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = journal_file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let now = chrono::Local::now().naive_local();
    let target = folder.join(format!("{name} {}{ext}", now.format("%Y-%m-%d %H-%M-%S")));
    fs::copy(journal_file, &target)?;
    let mut old: Vec<PathBuf> = fs::read_dir(&folder)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| is_backup_name(p, &name, &ext))
        .collect();
    old.sort();
    old.reverse();
    for f in old.into_iter().skip(settings.backups_kept.max(1) as usize) {
        let _ = fs::remove_file(f);
    }
    settings.last_backup = now;
    Ok(Some(target))
}

/// "My Journal 2026-12-21 17-55-00.fido": the journal's name, a date and time, and its extension.
fn is_backup_name(path: &Path, name: &str, ext: &str) -> bool {
    let Some(file) = path.file_name().map(|f| f.to_string_lossy().into_owned()) else { return false };
    let Some(rest) = file.strip_prefix(name).and_then(|r| r.strip_prefix(' ')).and_then(|r| r.strip_suffix(ext)) else {
        return false;
    };
    rest.len() == 19
        && rest.chars().enumerate().all(|(i, c)| match i {
            4 | 7 | 13 | 16 => c == '-',
            10 => c == ' ',
            _ => c.is_ascii_digit(),
        })
}

// ---- settings ----

fn default_true() -> bool {
    true
}
fn default_summary_minutes() -> i32 {
    23 * 60
}

fn or_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Option::<bool>::deserialize(d).ok().flatten().unwrap_or(true))
}

fn or_summary_minutes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
    Ok(Option::<i32>::deserialize(d).ok().flatten().filter(|m| (0..24 * 60).contains(m)).unwrap_or(23 * 60))
}

fn default_minutes_import() -> i32 {
    720
}
fn default_backups_kept() -> i32 {
    20
}
fn default_morning() -> i32 {
    480
}
fn default_nag() -> i32 {
    5
}
fn default_speech_model() -> Option<String> {
    Some("base.en".into())
}
fn empty_text() -> Option<String> {
    Some(String::new())
}
fn default_brain() -> Option<String> {
    Some("auto".into())
}

/// Fido's own settings, in settings.json in AppData\Roaming\Fido.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppSettings {
    #[serde(default, deserialize_with = "or_default")]
    pub first_run_done: bool,
    /// The journal file. None until first run picks a place.
    #[serde(default)]
    pub journal_file: Option<String>,
    /// Keep filler words (um, uh) in recordings; they're taken out by default.
    #[serde(default, deserialize_with = "or_default")]
    pub keep_fillers: bool,
    /// The filler words to take out. Empty means Fido's own list.
    #[serde(default, deserialize_with = "or_default")]
    pub filler_words: Vec<String>,
    /// Time given to imported entries that have none, in minutes after midnight (720 = 12:00 PM).
    #[serde(default = "default_minutes_import", deserialize_with = "or_default")]
    pub default_import_minutes: i32,
    #[serde(default, deserialize_with = "or_default")]
    pub backups_off: bool,
    /// A second place for backups. None: beside the journal.
    #[serde(default)]
    pub backup_folder: Option<String>,
    #[serde(default = "default_backups_kept", deserialize_with = "or_default")]
    pub backups_kept: i32,
    #[serde(default = "default_true", deserialize_with = "or_default")]
    pub check_updates_at_start: bool,
    #[serde(default)]
    pub skipped_version: Option<String>,
    #[serde(default)]
    pub update_feed_url: Option<String>,
    #[serde(default)]
    pub last_version: Option<String>,
    #[serde(default)]
    pub last_import_folder: Option<String>,
    #[serde(with = "time", default = "never")]
    pub last_backup: chrono::NaiveDateTime,
    #[serde(default, deserialize_with = "or_default")]
    pub music_auto_off: bool,
    /// Lists of entries show the oldest first instead of the newest (new in the Rust Fido).
    #[serde(default, deserialize_with = "or_default")]
    pub oldest_first: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub discard_recordings: bool,
    /// The speech model: "base.en" (faster) or "small.en" (more accurate).
    #[serde(default = "default_speech_model")]
    pub speech_model: Option<String>,
    #[serde(default = "default_morning", deserialize_with = "or_default")]
    pub morning_minutes: i32,
    #[serde(default = "default_nag", deserialize_with = "or_default")]
    pub nag_minutes: i32,
    #[serde(default)]
    pub reminder_sound: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub close_to_tray_off: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub start_with_windows_asked: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub tray_opens_without_password: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub tray_explained: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub events_from_entries_off: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub sounds_off: bool,
    /// How Fido should say some words: "written=spoken".
    #[serde(default, deserialize_with = "or_default")]
    pub say_as: Vec<String>,
    #[serde(default)]
    pub weather_place: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub weather_latitude: f64,
    #[serde(default, deserialize_with = "or_default")]
    pub weather_longitude: f64,
    #[serde(default, deserialize_with = "or_default")]
    pub celsius: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub weather_auto: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub recent_emoji: Vec<String>,
    #[serde(default)]
    pub mastodon_server: Option<String>,
    /// Locked to this Windows account.
    #[serde(default)]
    pub mastodon_token: Option<String>,
    #[serde(default)]
    pub mastodon_account: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub mastodon_bookmarks_off: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub mastodon_favorites_off: bool,
    #[serde(with = "time", default = "never")]
    pub mastodon_since: chrono::NaiveDateTime,
    #[serde(default, deserialize_with = "or_default")]
    pub mastodon_first_done: bool,
    /// Locked to this Windows account.
    #[serde(default)]
    pub telegram_token: Option<String>,
    #[serde(default)]
    pub telegram_bot_name: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub telegram_owner_id: i64,
    #[serde(default, deserialize_with = "or_default")]
    pub telegram_chat_id: i64,
    #[serde(default)]
    pub telegram_owner_name: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub telegram_reminders_off: bool,
    #[serde(default)]
    pub email_address: Option<String>,
    /// Locked to this Windows account.
    #[serde(default)]
    pub email_password: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub email_from: Vec<String>,
    #[serde(default = "default_brain")]
    pub brain_model: Option<String>,
    #[serde(default = "default_true", deserialize_with = "or_default")]
    pub auto_brain_set: bool,
    /// The user said no to the Careful brain for summaries: not asked again.
    #[serde(default, deserialize_with = "or_default")]
    pub careful_brain_declined: bool,
    /// What Fido calls the user.
    #[serde(default = "empty_text")]
    pub your_name: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub thoughts_offer_off: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub look_up_off: bool,
    #[serde(default)]
    pub fido_voice_name: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub opinion_notice_shown: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub replies_fold_declined: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub search_sites: Vec<String>,
    /// Fido writes a summary of each day that has entries (new in the Rust Fido).
    #[serde(default = "default_true", deserialize_with = "or_true")]
    pub daily_summary_on: bool,
    /// When, in minutes after midnight (11:00 PM unless changed).
    #[serde(default = "default_summary_minutes", deserialize_with = "or_summary_minutes")]
    pub daily_summary_minutes: i32,
    /// The last day summarized (or skipped), as yyyy-MM-dd. Empty until the first.
    #[serde(default, deserialize_with = "or_default")]
    pub daily_summary_done: String,
    /// Settings this Fido doesn't know, kept so saving never loses them.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for AppSettings {
    fn default() -> Self {
        serde_json::from_str("{}").expect("every setting has a default")
    }
}

impl AppSettings {
    /// Puts sensible values back where an older or damaged file left them out, as the C# Fido did.
    fn tidy(&mut self) {
        if self.brain_model.as_deref().unwrap_or("").is_empty() || !self.auto_brain_set {
            self.brain_model = Some("auto".into());
            self.auto_brain_set = true;
        }
        if self.speech_model.as_deref().unwrap_or("").is_empty() {
            self.speech_model = Some("base.en".into());
        }
        if self.morning_minutes <= 0 {
            self.morning_minutes = 480;
        }
        if self.nag_minutes <= 0 {
            self.nag_minutes = 5;
        }
    }

    /// The time imported entries get when they have none.
    pub fn default_import_time(&self) -> chrono::NaiveTime {
        let m = self.default_import_minutes.clamp(0, 1439) as u32;
        chrono::NaiveTime::from_hms_opt(m / 60, m % 60, 0).expect("in range")
    }
}

/// Fido's folder in AppData\Roaming, or FIDO_DATA when that is set (for testing).
pub fn app_folder() -> PathBuf {
    let folder = std::env::var_os("FIDO_DATA").map_or_else(
        || std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("Fido"),
        PathBuf::from,
    );
    let _ = fs::create_dir_all(&folder);
    folder
}

/// Where a new journal goes unless the user picks another place: Documents\Fido\My Journal.fido.
pub fn default_journal_file() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join("Documents").join("Fido").join("My Journal.fido")
}

fn settings_file() -> PathBuf {
    app_folder().join("settings.json")
}

pub fn load_settings() -> AppSettings {
    let mut s = fs::read_to_string(settings_file())
        .ok()
        .and_then(|t| serde_json::from_str::<AppSettings>(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    s.tidy();
    s
}

pub fn save_settings(s: &AppSettings) {
    let file = settings_file();
    let mut temp = file.as_os_str().to_owned();
    temp.push(".saving");
    let temp = PathBuf::from(temp);
    if fs::write(&temp, to_json(s)).is_ok() {
        let _ = swap_in(&temp, &file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Entry, FidoNote};

    fn oracle(name: &str) -> Vec<u8> {
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/oracle").join(name)).expect("sample from the C# Fido")
    }

    #[test]
    fn reads_a_plain_journal_from_csharp() {
        let j = decode(&oracle("plain.fido"), "").unwrap();
        assert_eq!(j.entries.len(), 1);
        let e = &j.entries[0];
        assert_eq!(e.text, "Walked the dog. \u{201c}Good boy\u{201d}");
        assert_eq!(e.doing_text(), "Playing Stardew Valley");
        assert_eq!(e.when.format("%Y-%m-%d %H:%M").to_string(), "2026-12-21 17:55");
        assert_eq!(e.fido_notes[0].text, "Sounds fun.");
        assert_eq!(e.attachments[0].name, "Recording");
        assert_eq!(j.quotes[0].author, "Me");
        assert!(j.learning.is_none());
    }

    #[test]
    fn opens_a_locked_journal_from_csharp() {
        let data = oracle("locked.fido");
        assert!(is_locked_bytes(&data));
        assert!(matches!(decode(&data, ""), Err(JournalError::PasswordNeeded)));
        assert!(matches!(decode(&data, "wrong"), Err(JournalError::WrongPassword)));
        let j = decode(&data, "secret pw").unwrap();
        assert_eq!(j.entries[0].feeling, "Happy");
    }

    #[test]
    fn locks_and_unlocks_its_own() {
        let mut j = Journal::default();
        j.entries.push(Entry { text: "Hello".into(), ..Entry::default() });
        j.entries[0].fido_notes.push(FidoNote { text: "Hi!".into(), from_user: false, ..FidoNote::default() });
        let data = encode(&j, "pw2");
        assert!(is_locked_bytes(&data));
        let back = decode(&data, "pw2").unwrap();
        assert_eq!(back.entries[0].text, "Hello");
        assert_eq!(back.entries[0].fido_notes[0].text, "Hi!");
    }

    #[test]
    fn keeps_what_it_does_not_know() {
        let text = r#"{"Version":1,"Entries":[{"Id":"x","When":"2020-01-02T03:04:00","Text":"t","Future":7}],"NewThing":[1,2]}"#;
        let j = decode(text.as_bytes(), "").unwrap();
        let again = to_json(&j);
        assert!(again.contains("\"NewThing\""));
        assert!(again.contains("\"Future\": 7"));
    }

    #[test]
    fn nulls_and_gaps_are_empty() {
        let text = r#"{"Version":1,"Entries":[{"When":"2020-01-02T03:04:00","Text":null,"Tags":null}],"Quotes":null}"#;
        let j = decode(text.as_bytes(), "").unwrap();
        assert_eq!(j.entries[0].text, "");
        assert!(j.entries[0].tags.is_empty());
        assert!(!j.entries[0].fingerprint.is_empty());
        assert!(!j.entries[0].id.is_empty());
    }

    #[test]
    fn refuses_a_newer_journal() {
        assert!(matches!(decode(br#"{"Version":2}"#, ""), Err(JournalError::File(_))));
    }

    #[test]
    fn reads_csharp_settings() {
        let s: AppSettings = serde_json::from_slice(&oracle("settings.json")).unwrap();
        assert_eq!(s, AppSettings::default());
        assert_eq!(s.backups_kept, 20);
        assert!(s.check_updates_at_start);
        assert_eq!(s.speech_model.as_deref(), Some("base.en"));
    }

    #[test]
    fn backup_names() {
        assert!(is_backup_name(Path::new("/b/My Journal 2026-12-21 17-55-00.fido"), "My Journal", ".fido"));
        assert!(!is_backup_name(Path::new("/b/My Journal 2026-12-21.fido"), "My Journal", ".fido"));
    }
}
