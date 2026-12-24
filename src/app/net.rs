//! Fetching web pages for Fido's look-ups, with Windows' own curl, so Fido needs no web library of
//! its own. Only the question's words are ever sent.

use std::process::{Command, Stdio};

const FIDO_AGENT: &str = concat!("Fido/", env!("CARGO_PKG_VERSION"));
/// Some sites only answer a browser.
const BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";

fn curl(url: &str, agent: &str, seconds: u32) -> Result<String, String> {
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let mut cmd = Command::new(root.join("System32").join("curl.exe"));
    cmd.args(["-s", "-S", "-L", "-f", "--compressed", "--max-time", &seconds.to_string(), "-A", agent, "-H", "Accept-Language: en-US,en;q=0.9", "--", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("Windows' web tool (curl) couldn't start: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let why = String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("curl: ").to_owned();
        Err(if why.is_empty() { "the site didn't answer".into() } else { why })
    }
}

/// A web service's answer (Wikipedia's).
pub fn get(url: &str) -> Result<String, String> {
    curl(url, FIDO_AGENT, 15)
}

/// A web page, asked for as a browser would.
pub fn get_page(url: &str) -> Result<String, String> {
    curl(url, BROWSER_AGENT, 20)
}

/// Writes text as a quoted value in a curl config file.
pub fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Runs curl with its settings given on stdin, so addresses holding a token, passwords and
/// sign-in headers never show in the list of running programs. Returns the body, and the response
/// headers if asked for.
pub fn curl_config(config: &str, seconds: u32, want_headers: bool) -> Result<(Vec<u8>, String), String> {
    use std::io::Write;
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let headers_file = std::env::temp_dir().join(format!("Fido headers {}", fido_core::serde_util::new_id()));
    let mut cmd = Command::new(root.join("System32").join("curl.exe"));
    cmd.args(["-s", "-S", "-f", "--max-time", &seconds.to_string(), "-K", "-"]);
    if want_headers {
        cmd.arg("-D").arg(&headers_file);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Windows' web tool (curl) couldn't start: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let headers = std::fs::read_to_string(&headers_file).unwrap_or_default();
    let _ = std::fs::remove_file(&headers_file);
    if out.status.success() {
        Ok((out.stdout, headers))
    } else {
        let why = String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("curl: ").to_owned();
        Err(if why.is_empty() { "the site didn't answer".into() } else { why })
    }
}

fn agent_line() -> String {
    format!("user-agent = {}\n", quote(FIDO_AGENT))
}

/// GET with an optional bearer token. Returns the body and the Link header.
pub fn get_with(url: &str, bearer: Option<&str>, seconds: u32) -> Result<(String, String), String> {
    let mut c = format!("url = {}\n{}location\n", quote(url), agent_line());
    if let Some(b) = bearer {
        c.push_str(&format!("header = {}\n", quote(&format!("Authorization: Bearer {b}"))));
    }
    let (body, headers) = curl_config(&c, seconds, true)?;
    let link = headers.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("link")).map(|(_, v)| v.trim().to_owned()).unwrap_or_default();
    Ok((String::from_utf8_lossy(&body).into_owned(), link))
}

/// POST a form.
pub fn post_form(url: &str, form: &[(&str, &str)], bearer: Option<&str>) -> Result<String, String> {
    let mut c = format!("url = {}\n{}", quote(url), agent_line());
    if let Some(b) = bearer {
        c.push_str(&format!("header = {}\n", quote(&format!("Authorization: Bearer {b}"))));
    }
    for (k, v) in form {
        c.push_str(&format!("data-urlencode = {}\n", quote(&format!("{k}={v}"))));
    }
    curl_config(&c, 30, false).map(|(b, _)| String::from_utf8_lossy(&b).into_owned())
}

/// Downloads a file, up to `max` bytes.
pub fn download(url: &str, max: u64) -> Result<Vec<u8>, String> {
    let c = format!("url = {}\n{}location\nmax-filesize = {max}\n", quote(url), agent_line());
    curl_config(&c, 120, false).map(|(b, _)| b)
}

/// One IMAP request to a mailbox, signed in with the user's app password.
pub fn imap(url: &str, user: &str, password: &str, request: Option<&str>) -> Result<Vec<u8>, String> {
    let mut c = format!("url = {}\nuser = {}\n", quote(url), quote(&format!("{user}:{password}")));
    if let Some(r) = request {
        c.push_str(&format!("request = {}\n", quote(r)));
    }
    curl_config(&c, 90, false).map(|(b, _)| b)
}
