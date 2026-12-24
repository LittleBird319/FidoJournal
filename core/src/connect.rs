//! What comes in from Mastodon, Telegram and email, turned into entries. The fetching is the
//! app's; this part reads what comes back, so it can be tested.

use std::{collections::HashMap, sync::LazyLock};

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use regex::{Regex, RegexBuilder};
use serde_json::Value;

use crate::{
    datetext::to_minute,
    fingerprint,
    lookup::{escape, html_decode},
    model::Entry,
};

fn ci(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).build().expect("valid")
}
fn ci_dot(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).dot_matches_new_line(true).build().expect("valid")
}

fn local(t: DateTime<chrono::FixedOffset>) -> NaiveDateTime {
    to_minute(t.with_timezone(&Local).naive_local())
}

// ---------------- Mastodon ----------------

pub const MASTODON_SCOPES: &str = "read:accounts read:bookmarks read:favourites";
pub const OOB: &str = "urn:ietf:wg:oauth:2.0:oob";

/// "mastodon.social", "https://mastodon.social/" or "@me@mastodon.social" all become "mastodon.social".
pub fn mastodon_server(typed: &str) -> Option<String> {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new("^https?://").expect("valid"));
    static OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9.-]+\.[a-z]{2,}$").expect("valid"));
    let s = typed.trim().to_lowercase();
    let s = SCHEME.replace(&s, "").into_owned();
    let s = s.rsplit('@').next().unwrap_or("").split('/').next().unwrap_or("").trim().to_owned();
    OK.is_match(&s).then_some(s)
}

pub fn mastodon_authorize_url(server: &str, client_id: &str) -> String {
    format!(
        "https://{server}/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}",
        escape(client_id),
        escape(OOB),
        escape(MASTODON_SCOPES)
    )
}

/// A post's HTML as plain text: paragraphs and line breaks kept, links written out.
pub fn mastodon_text(html: &str) -> String {
    static BR: LazyLock<Regex> = LazyLock::new(|| ci(r"<br\s*/?>"));
    static PARA: LazyLock<Regex> = LazyLock::new(|| ci(r"</p>\s*<p[^>]*>"));
    static LINK: LazyLock<Regex> = LazyLock::new(|| ci_dot(r#"<a [^>]*href="(https?://[^"]+)"[^>]*>(.*?)</a>"#));
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("<[^>]+>").expect("valid"));
    static SPACE_NL: LazyLock<Regex> = LazyLock::new(|| Regex::new("[ \\t]+\n").expect("valid"));
    if html.is_empty() {
        return String::new();
    }
    let s = BR.replace_all(html, "\n");
    let s = PARA.replace_all(&s, "\n\n");
    // Mastodon shortens shown links with "invisible" and "ellipsis" spans; take the full address instead.
    let s = LINK.replace_all(&s, |c: &regex::Captures| {
        let inner = TAG.replace_all(&c[2], "").into_owned();
        if inner.starts_with('#') || inner.starts_with('@') { inner } else { c[1].to_owned() }
    });
    let s = TAG.replace_all(&s, "");
    let s = html_decode(&s);
    SPACE_NL.replace_all(&s, "\n").trim().to_owned()
}

pub fn mastodon_when(status: &Value) -> NaiveDateTime {
    status["created_at"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map_or_else(|| to_minute(Local::now().naive_local()), local)
}

pub fn mastodon_key(server: &str, status: &Value) -> String {
    format!("mastodon:{server}:{}", status["id"].as_str().unwrap_or(""))
}

/// A post as an entry: who wrote it, the post, its pictures' descriptions, and the link to it.
pub fn mastodon_entry(status: &Value, kind: &str) -> Entry {
    let acct = &status["account"];
    let who = if acct.is_null() {
        "someone".to_owned()
    } else {
        let name = acct["display_name"].as_str().unwrap_or("").trim();
        format!("{}@{}", if name.is_empty() { String::new() } else { format!("{name} ") }, acct["acct"].as_str().unwrap_or(""))
    };
    let mut s = format!("{} from {who} on Mastodon:\n\n", if kind == "favourites" { "Favorited" } else { "Bookmarked" });
    let spoiler = status["spoiler_text"].as_str().unwrap_or("").trim();
    if !spoiler.is_empty() {
        s.push_str(&format!("Content warning: {spoiler}\n\n"));
    }
    s.push_str(&mastodon_text(status["content"].as_str().unwrap_or("")));
    for m in status["media_attachments"].as_array().into_iter().flatten() {
        let kind = match m["type"].as_str().unwrap_or("") {
            "image" => "Picture",
            "video" | "gifv" => "Video",
            "audio" => "Audio",
            _ => "Attachment",
        };
        let d = m["description"].as_str().unwrap_or("").trim();
        s.push_str(&format!("\n\n{kind}: {}", if d.is_empty() { "no description" } else { d }));
    }
    if let Some(u) = status["url"].as_str().or_else(|| status["uri"].as_str()).filter(|u| !u.is_empty()) {
        s.push_str(&format!("\n\n{u}"));
    }
    let when = mastodon_when(status);
    let text = s.trim().to_owned();
    Entry {
        when,
        fingerprint: fingerprint::of(when, &text),
        text,
        source: "mastodon".into(),
        tags: vec!["Mastodon".into(), if kind == "favourites" { "Favorite".into() } else { "Bookmark".into() }],
        ..Entry::default()
    }
}

/// The address marked rel="next" in a Link header.
pub fn next_link(link: &str) -> Option<String> {
    static NEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<([^>]+)>\s*;\s*rel="?next"?"#).expect("valid"));
    link.split(',').find_map(|part| NEXT.captures(part).map(|c| c[1].to_owned()))
}

// ---------------- Telegram ----------------

pub fn telegram_api(token: &str, method: &str) -> String {
    format!("https://api.telegram.org/bot{token}/{method}")
}

/// Something that came in from Telegram, kept (locked) until the journal is open. Same format as the C# Fido's.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Incoming {
    #[serde(default = "crate::serde_util::new_id")]
    pub id: String,
    #[serde(with = "crate::serde_util::time", default = "crate::serde_util::never")]
    pub when: NaiveDateTime,
    #[serde(default, deserialize_with = "crate::serde_util::or_default")]
    pub text: String,
    /// "text", "voice" or "photo".
    #[serde(default, deserialize_with = "crate::serde_util::or_default")]
    pub kind: String,
    /// A file in Fido's incoming folder (locked with Windows' protection).
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub extension: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct IncomingQueue {
    #[serde(default, deserialize_with = "crate::serde_util::or_default")]
    pub items: Vec<Incoming>,
    #[serde(default, deserialize_with = "crate::serde_util::or_default")]
    pub offset: i64,
}

fn ext_of(name: Option<&str>, fallback: &str) -> String {
    name.and_then(|n| std::path::Path::new(n).extension()).map_or_else(|| fallback.to_owned(), |e| format!(".{}", e.to_string_lossy()))
}

/// What a message from the owner becomes: text and photos go straight into the journal; voice
/// messages and audio wait in the inbox so the words can be checked first. None: ignore it.
pub fn telegram_incoming(m: &Value) -> Option<Incoming> {
    if m.is_null() {
        return None;
    }
    let text = m["text"].as_str().or_else(|| m["caption"].as_str()).unwrap_or("").trim().to_owned();
    let lower = text.to_lowercase();
    if lower.starts_with("/start") || lower.starts_with("/help") {
        return None;
    }
    let when = m["date"].as_i64().and_then(|d| Local.timestamp_opt(d, 0).single()).map_or_else(|| Local::now().naive_local(), |t| t.naive_local());
    let mut inc = Incoming { id: crate::serde_util::new_id(), when: to_minute(when), text: text.clone(), kind: "text".into(), file: None, extension: None, name: None };
    let doc = &m["document"];
    let mime = doc["mime_type"].as_str().unwrap_or("");
    let fname = doc["file_name"].as_str();
    if !m["voice"].is_null() {
        inc.kind = "voice".into();
        inc.extension = Some(".ogg".into());
        inc.name = Some("Voice message".into());
        inc.file = m["voice"]["file_id"].as_str().map(String::from);
    } else if !m["audio"].is_null() {
        let n = m["audio"]["file_name"].as_str();
        inc.kind = "voice".into();
        inc.extension = Some(ext_of(n, ".mp3"));
        inc.name = Some(n.unwrap_or("Audio").to_owned());
        inc.file = m["audio"]["file_id"].as_str().map(String::from);
    } else if let Some(photos) = m["photo"].as_array().filter(|p| !p.is_empty()) {
        let best = photos.iter().max_by_key(|p| p["width"].as_i64().unwrap_or(0)).expect("not empty");
        inc.kind = "photo".into();
        inc.extension = Some(".jpg".into());
        inc.name = Some("Picture".into());
        inc.file = best["file_id"].as_str().map(String::from);
    } else if mime.starts_with("audio") {
        inc.kind = "voice".into();
        inc.extension = Some(ext_of(fname, ".m4a"));
        inc.name = Some(fname.unwrap_or("Audio").to_owned());
        inc.file = doc["file_id"].as_str().map(String::from);
    } else if mime.starts_with("image") {
        inc.kind = "photo".into();
        inc.extension = Some(ext_of(fname, ".jpg"));
        inc.name = Some(fname.unwrap_or("Picture").to_owned());
        inc.file = doc["file_id"].as_str().map(String::from);
    } else if text.is_empty() {
        return None;
    }
    Some(inc)
}

// ---------------- email ----------------

#[derive(Debug, Clone, Default)]
pub struct MailPart {
    pub content_type: String,
    pub file_name: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct MailMessage {
    pub subject: String,
    pub from: String,
    pub from_address: String,
    pub message_id: String,
    pub body: String,
    pub date: Option<NaiveDateTime>,
    pub attachments: Vec<MailPart>,
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn latin1_bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

fn decode_charset(data: &[u8], charset: Option<&str>) -> String {
    let label = charset.unwrap_or("utf-8").trim_matches(['"', ' ']);
    let enc = encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::UTF_8);
    enc.decode(data).0.into_owned()
}

/// Headers and body of one MIME part. Header lines that continue on the next line are joined.
fn split(raw: &[u8]) -> (HashMap<String, String>, Vec<u8>) {
    let text = latin1(raw);
    let crlf = text.find("\r\n\r\n");
    let lf = text.find("\n\n");
    let (end, skip) = match (crlf, lf) {
        (Some(c), Some(l)) if l < c => (Some(l), 2),
        (Some(c), _) => (Some(c), 4),
        (None, Some(l)) => (Some(l), 2),
        _ => (None, 0),
    };
    let head = end.map_or(text.as_str(), |e| &text[..e]);
    let body = end.map_or_else(Vec::new, |e| raw[e + skip..].to_vec());
    let mut headers: HashMap<String, String> = HashMap::new();
    let mut current: Option<String> = None;
    let mut repeated = false;
    for line in head.replace("\r\n", "\n").split('\n') {
        if line.starts_with([' ', '\t']) {
            if let Some(c) = &current
                && !repeated
                && let Some(v) = headers.get_mut(c)
            {
                v.push(' ');
                v.push_str(line.trim());
            }
            continue;
        }
        let Some(c) = line.find(':').filter(|&c| c > 0) else {
            current = None;
            continue;
        };
        let name = line[..c].trim().to_lowercase();
        repeated = headers.contains_key(&name);
        if !repeated {
            headers.insert(name.clone(), line[c + 1..].trim().to_owned());
        }
        current = Some(name);
    }
    (headers, body)
}

fn param(header: Option<&String>, name: &str) -> Option<String> {
    let h = header?;
    let re = ci(&format!(r#"(?:^|;)\s*{name}\*?\s*=\s*(?:"([^"]*)"|([^;\s]*))"#));
    let m = re.captures(h)?;
    let v = m.get(1).or_else(|| m.get(2)).map_or("", |x| x.as_str()).to_owned();
    static EXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([\w-]+)'[\w-]*'(.*)$").expect("valid"));
    if let Some(e) = EXT.captures(&v) {
        return Some(percent_decode(&e[2]));
    }
    Some(decode_words(&v))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn quoted_printable(s: &str) -> Vec<u8> {
    static SOFT: LazyLock<Regex> = LazyLock::new(|| Regex::new("=\r?\n").expect("valid"));
    let s = SOFT.replace_all(s, "");
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '=' && i + 2 < c.len() && c[i + 1].is_ascii_hexdigit() && c[i + 2].is_ascii_hexdigit() {
            out.push(u8::from_str_radix(&format!("{}{}", c[i + 1], c[i + 2]), 16).expect("hex"));
            i += 3;
        } else {
            out.push(c[i] as u32 as u8);
            i += 1;
        }
    }
    out
}

/// Encoded words in headers, like =?UTF-8?B?...?= or =?iso-8859-1?Q?...?=.
pub fn decode_words(s: &str) -> String {
    use base64::Engine;
    static JOIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\?=\s+=\?").expect("valid"));
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"=\?([^?]+)\?([BbQq])\?([^?]*)\?=").expect("valid"));
    let s = JOIN.replace_all(s, "?==?");
    WORD.replace_all(&s, |m: &regex::Captures| {
        let data = if m[2].eq_ignore_ascii_case("b") {
            base64::engine::general_purpose::STANDARD.decode(&m[3]).ok()
        } else {
            Some(quoted_printable(&m[3].replace('_', " ")))
        };
        data.map_or_else(|| m[0].to_owned(), |d| decode_charset(&d, Some(&m[1])))
    })
    .into_owned()
}

fn decode_body(body: &[u8], transfer: Option<&String>) -> Vec<u8> {
    use base64::Engine;
    match transfer.map(|t| t.trim().to_lowercase()).as_deref() {
        Some("base64") => {
            let clean: String = latin1(body).chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')).collect();
            base64::engine::general_purpose::STANDARD.decode(clean.trim_end_matches('=').to_owned() + &"=".repeat((4 - clean.trim_end_matches('=').len() % 4) % 4)).unwrap_or_else(|_| body.to_vec())
        }
        Some("quoted-printable") => quoted_printable(&latin1(body)),
        _ => body.to_vec(),
    }
}

pub fn mail_extension(t: &str) -> &'static str {
    match t {
        "audio/mpeg" => ".mp3",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => ".m4a",
        "audio/wav" | "audio/x-wav" => ".wav",
        "audio/ogg" => ".ogg",
        "audio/aac" => ".aac",
        "image/png" => ".png",
        "image/gif" => ".gif",
        t if t.starts_with("image/") => ".jpg",
        _ => ".dat",
    }
}

pub fn is_audio(p: &MailPart) -> bool {
    static A: LazyLock<Regex> = LazyLock::new(|| ci(r"\.(m4a|mp3|wav|aac|ogg|opus|amr|3gp)$"));
    p.content_type.starts_with("audio/") || p.content_type == "video/mp4" || A.is_match(&p.file_name)
}

fn walk(h: &HashMap<String, String>, body: &[u8], msg: &mut MailMessage, texts: &mut Vec<(String, String)>, depth: usize) {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| ci(r"\.(m4a|mp3|wav|aac|ogg|opus|amr|3gp|jpg|jpeg|png|gif|heic)$"));
    let ct = h.get("content-type").cloned().unwrap_or_else(|| "text/plain".into());
    let kind = ct.split(';').next().unwrap_or("").trim().to_lowercase();
    let cd = h.get("content-disposition");
    let te = h.get("content-transfer-encoding");
    if kind.starts_with("multipart/") && depth < 10 {
        let Some(boundary) = param(Some(&ct), "boundary").filter(|b| !b.is_empty()) else { return };
        let text = latin1(body);
        for (i, part) in text.split(&format!("--{boundary}")).enumerate() {
            if i == 0 {
                continue;
            }
            if part.starts_with("--") {
                break;
            }
            let p = part.trim_start_matches(['\r', '\n']);
            let p = p.strip_suffix("\r\n").or_else(|| p.strip_suffix('\n')).unwrap_or(p);
            let (ph, pb) = split(&latin1_bytes(p));
            walk(&ph, &pb, msg, texts, depth + 1);
        }
        return;
    }
    if kind == "message/rfc822" && depth < 10 {
        let inner = parse_mail(&decode_body(body, te));
        texts.push((
            "text/plain".into(),
            format!(
                "Forwarded message from {}{}\n\n{}",
                inner.from,
                if inner.subject.is_empty() { String::new() } else { format!(", subject: {}", inner.subject) },
                inner.body
            ),
        ));
        return;
    }
    let name = param(cd, "filename").or_else(|| param(Some(&ct), "name"));
    let attachment = cd.is_some_and(|c| c.trim().to_lowercase().starts_with("attachment")) || (name.is_some() && !kind.starts_with("text/"));
    let data = decode_body(body, te);
    if !attachment && (kind == "text/plain" || kind == "text/html") {
        texts.push((kind, decode_charset(&data, param(Some(&ct), "charset").as_deref())));
        return;
    }
    if kind.starts_with("audio/") || kind.starts_with("image/") || kind == "video/mp4" || name.as_deref().is_some_and(|n| NAMED.is_match(n)) {
        let file_name = name.unwrap_or_else(|| format!("attachment{}", mail_extension(&kind)));
        msg.attachments.push(MailPart { content_type: kind, file_name, data });
    }
}

pub fn mail_date(v: &str) -> Option<NaiveDateTime> {
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\([^)]*\)\s*$").expect("valid"));
    static GMT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+(GMT|UT|UTC)$").expect("valid"));
    let v = COMMENT.replace(v, "");
    let v = GMT.replace(v.trim(), " +0000");
    DateTime::parse_from_rfc2822(&v)
        .or_else(|_| DateTime::parse_from_str(&v, "%d %b %Y %H:%M %z"))
        .or_else(|_| DateTime::parse_from_str(&v, "%a, %d %b %Y %H:%M %z"))
        .ok()
        .map(local)
}

pub fn html_text(html: &str) -> String {
    static SCRIPT: LazyLock<Regex> = LazyLock::new(|| ci_dot(r"<(?:script|style)[^>]*>.*?</(?:script|style)>"));
    static BREAKS: LazyLock<Regex> = LazyLock::new(|| ci(r"<br\s*/?>|</p>|</div>|</li>"));
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("<[^>]+>").expect("valid"));
    let s = SCRIPT.replace_all(html, "");
    let s = BREAKS.replace_all(&s, "\n");
    html_decode(&TAG.replace_all(&s, ""))
}

/// The words without the email furniture: the signature after "-- " and quoted earlier mail.
pub fn tidy_mail(body: &str) -> String {
    static WROTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^On .+wrote:\s*$").expect("valid"));
    static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").expect("valid"));
    static SENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Sent from my .*$").expect("valid"));
    let body = body.replace("\r\n", "\n");
    let mut lines: Vec<&str> = body.split('\n').collect();
    if let Some(sig) = lines.iter().position(|l| *l == "-- " || *l == "--") {
        lines.truncate(sig);
    }
    if let Some(q) = lines.iter().position(|l| WROTE.is_match(l)).filter(|&q| q > 0) {
        lines.truncate(q);
    }
    lines.retain(|l| !l.starts_with('>'));
    let s = lines.join("\n");
    let s = BLANKS.replace_all(&s, "\n\n");
    SENT.replace_all(&s, "").trim().to_owned()
}

pub fn parse_mail(raw: &[u8]) -> MailMessage {
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+'-]+@[\w.-]+").expect("valid"));
    let mut msg = MailMessage::default();
    let (h, body) = split(raw);
    if let Some(v) = h.get("subject") {
        msg.subject = decode_words(v).trim().to_owned();
    }
    if let Some(v) = h.get("from") {
        msg.from = decode_words(v).trim().to_owned();
        msg.from_address = ADDRESS.find(&msg.from).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
    }
    if let Some(v) = h.get("message-id") {
        msg.message_id = v.trim().to_owned();
    }
    msg.date = h.get("date").and_then(|v| mail_date(v));
    let mut texts = Vec::new();
    walk(&h, &body, &mut msg, &mut texts, 0);
    let plains: Vec<String> = texts.iter().filter(|t| t.0 == "text/plain").map(|t| tidy_mail(&t.1)).filter(|t| !t.is_empty()).collect();
    msg.body = if plains.is_empty() { texts.iter().find(|t| t.0 == "text/html").map(|t| html_text(&t.1)).unwrap_or_default() } else { plains.join("\n\n") };
    msg.body = tidy_mail(&msg.body);
    msg
}

/// The addresses mail is accepted from, written any way ("Me <me@x.com>, other@y.com").
pub fn addresses(typed: &str) -> Vec<String> {
    static A: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+'-]+@[\w.-]+\.\w+").expect("valid"));
    let mut v: Vec<String> = A.find_iter(typed).map(|m| m.as_str().to_lowercase()).collect();
    v.dedup();
    v
}

pub fn mail_key(m: &MailMessage) -> String {
    if m.message_id.is_empty() {
        format!("email:{}|{}", m.date.map(|d| d.format("%Y-%m-%dT%H:%M:%S").to_string()).unwrap_or_default(), m.subject)
    } else {
        format!("email:{}", m.message_id)
    }
}

/// What an email becomes: its subject (unless it's just a word like "entry") and its words.
pub fn mail_text(m: &MailMessage) -> String {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| ci(r"^(re:|fwd?:)?\s*(entry|journal|diary|fido|note|no subject)?\s*$"));
    static FWD: LazyLock<Regex> = LazyLock::new(|| ci(r"^(fwd?|fw):\s*"));
    let subject = if PLAIN.is_match(&m.subject) { String::new() } else { FWD.replace(&m.subject, "").trim().to_owned() };
    let body = m.body.trim();
    match (subject.is_empty(), body.is_empty()) {
        (true, _) => body.to_owned(),
        (false, true) => subject,
        (false, false) => format!("{subject}\n\n{body}"),
    }
}

// ---------------- links ----------------

/// Web addresses in a text, without trailing punctuation, each once.
pub fn links_in(text: &str) -> Vec<String> {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        ci(r#"\b(?:https?://|www\.)[^\s<>"]+|(?:^|[^\w@/.:-])((?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+(?:com|org|net|edu|gov|io|co|us|uk|ca|au|tv|me|app|dev|info|fm|ly|gg|ai)(?::\d+)?(?:/[^\s<>"]*)?)(?:[^\w@-]|$)"#)
    });
    let mut out: Vec<String> = Vec::new();
    for c in URL.captures_iter(text) {
        let raw = c.get(1).map_or_else(|| c[0].to_owned(), |m| m.as_str().to_owned());
        let mut u = raw;
        loop {
            let Some(last) = u.chars().last() else { break };
            if ".,;:!?'\"".contains(last) {
                u.pop();
                continue;
            }
            if last == ')' && u.matches(')').count() > u.matches('(').count() {
                u.pop();
                continue;
            }
            if last == ']' && u.matches(']').count() > u.matches('[').count() {
                u.pop();
                continue;
            }
            break;
        }
        if u.len() > 3 && !out.iter().any(|x| x.eq_ignore_ascii_case(&u)) {
            out.push(u);
        }
    }
    out
}

/// The address to open: "www.example.com" and "example.com" get https:// in front.
pub fn link_address(link: &str) -> String {
    let l = link.to_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") { link.to_owned() } else { format!("https://{link}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mastodon_bits() {
        assert_eq!(mastodon_server("@me@Mastodon.Social").as_deref(), Some("mastodon.social"));
        let html = r#"<p>Hi <a href="https://example.com/long/path" rel="nofollow"><span class="invisible">https://</span><span class="ellipsis">example.com/lo</span></a></p><p>Bye<br>now</p>"#;
        assert_eq!(mastodon_text(html), "Hi https://example.com/long/path\n\nBye\nnow");
        assert_eq!(next_link(r#"<https://m.s/api?max_id=1>; rel="next", <https://m.s/api?min_id=2>; rel="prev""#).as_deref(), Some("https://m.s/api?max_id=1"));
        let st: Value = serde_json::from_str(r#"{"id":"9","created_at":"2026-12-22T15:00:00.000Z","content":"<p>Raw tonight</p>","account":{"acct":"wwe","display_name":"WWE"},"url":"https://x/9","media_attachments":[{"type":"image","description":"A ring"}]}"#).unwrap();
        let e = mastodon_entry(&st, "bookmarks");
        assert!(e.text.starts_with("Bookmarked from WWE @wwe on Mastodon:\n\nRaw tonight\n\nPicture: A ring"));
        assert_eq!(mastodon_key("m.s", &st), "mastodon:m.s:9");
    }

    #[test]
    fn telegram_bits() {
        let m: Value = serde_json::from_str(r#"{"date":1766419200,"voice":{"file_id":"abc"}}"#).unwrap();
        let i = telegram_incoming(&m).unwrap();
        assert_eq!((i.kind.as_str(), i.file.as_deref()), ("voice", Some("abc")));
        assert!(telegram_incoming(&serde_json::from_str(r#"{"date":1,"text":"/start"}"#).unwrap()).is_none());
        let q = IncomingQueue { items: vec![i], offset: 5 };
        let back: IncomingQueue = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert_eq!(back, q);
    }

    #[test]
    fn mail() {
        let raw = b"From: =?UTF-8?B?Sm9kaWU=?= <Me@Example.com>\r\nSubject: Fwd: A good day\r\nMessage-ID: <1@x>\r\nDate: Tue, 22 Dec 2026 20:15:00 -0500\r\nContent-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nWe went sledding =E2=9D=84\r\n\r\nOn Mon someone wrote:\r\n> old\r\n--b1\r\nContent-Type: audio/mp4; name=\"memo.m4a\"\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--b1--\r\n";
        let m = parse_mail(raw);
        assert_eq!(m.from_address, "me@example.com");
        assert!(m.from.starts_with("Jodie"));
        assert_eq!(m.body, "We went sledding \u{2744}");
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].data, vec![0, 1, 2]);
        assert!(is_audio(&m.attachments[0]));
        assert_eq!(mail_text(&m), "A good day\n\nWe went sledding \u{2744}");
        assert!(m.date.is_some());
        assert_eq!(addresses("Me <me@x.com>, other@y.com"), vec!["me@x.com", "other@y.com"]);
    }

    #[test]
    fn links() {
        assert_eq!(links_in("See https://en.wikipedia.org/wiki/Cat_(band). Also www.x.com, and dog.com!"), vec!["https://en.wikipedia.org/wiki/Cat_(band)", "www.x.com", "dog.com"]);
        assert!(links_in("mail me at a@b.com").is_empty());
    }
}
