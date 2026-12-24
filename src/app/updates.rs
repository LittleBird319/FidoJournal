//! Checking GitHub for a new Fido, as the C# Fido did: update.json is attached to each release of
//! FidoJournal. An update is installed only when the user chooses Install now, and the installer is
//! checked against its published SHA-256 fingerprint before it runs. Updating never touches the
//! journal, backups or settings.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

pub const DEFAULT_FEED: &str = "https://github.com/LittleBird319/FidoJournal/releases/latest/download/update.json";

#[derive(Debug, Clone, Deserialize)]
pub struct Info {
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "Notes", default)]
    pub notes: Option<String>,
    #[serde(rename = "InstallerUrl")]
    pub installer_url: String,
    #[serde(rename = "Sha256")]
    pub sha256: String,
}

/// "4.0.1" as numbers, so 4.10 comes after 4.9.
fn parts(v: &str) -> Vec<u32> {
    let mut p: Vec<u32> = v.trim().trim_start_matches(['v', 'V']).split('.').map(|x| x.trim().parse().unwrap_or(0)).collect();
    while p.len() > 1 && p.last() == Some(&0) {
        p.pop();
    }
    p
}

pub fn is_newer(available: &str, current: &str) -> bool {
    parts(available) > parts(current)
}

/// Fido's version as people see it: 4.0 rather than 4.0.0.
pub fn shown(v: &str) -> String {
    let p = parts(v);
    let p = if p.len() < 2 { vec![p[0], 0] } else { p };
    p.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
}

pub fn feed(setting: Option<&str>) -> String {
    setting.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_FEED).to_owned()
}

/// What the newest release offers. Call it off the window's thread.
pub fn check(feed: &str) -> Result<Info, String> {
    if !feed.starts_with("https://") {
        return Err("the update address must start with https".into());
    }
    let json = crate::net::get(feed)?;
    let info: Info = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|_| "the update information couldn't be read".to_owned())?;
    if info.version.trim().is_empty() || info.installer_url.trim().is_empty() || info.sha256.trim().is_empty() {
        return Err("the update information couldn't be read".into());
    }
    Ok(info)
}

/// Downloads the installer and checks its fingerprint. Call it off the window's thread.
pub fn download(info: &Info) -> Result<PathBuf, String> {
    if !info.installer_url.starts_with("https://") {
        return Err("the update address must start with https".into());
    }
    let bytes = crate::net::download(&info.installer_url, 200 * 1024 * 1024)?;
    let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if !got.eq_ignore_ascii_case(info.sha256.trim()) {
        return Err("the downloaded update didn't match its fingerprint, so it wasn't installed".into());
    }
    let folder = std::env::temp_dir().join("Fido update");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let file = folder.join(format!("Fido Setup {}.exe", shown(&info.version)));
    std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Starts the installer quietly; it waits for Fido to close, installs, and opens Fido again.
pub fn start_installer(file: &PathBuf) -> Result<(), String> {
    let child = std::process::Command::new(file).args(["/S", "/UPDATE"]).spawn().map_err(|e| e.to_string())?;
    // The new Fido should get the focus, so the screen reader lands in it.
    #[cfg(windows)]
    // SAFETY: a plain call with the installer's process ID.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(child.id());
    }
    let _ = child;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("4.0", "3.5.0"));
        assert!(is_newer("4.10", "4.9"));
        assert!(!is_newer("4.0", "4.0.0"));
        assert!(!is_newer("3.5", "4.0.0"));
        assert_eq!(shown("4.0.0"), "4.0");
        assert_eq!(shown("4.0.1"), "4.0.1");
        let i: Info = serde_json::from_str(r#"{"Version":"4.0","Notes":"New","InstallerUrl":"https://x/y.exe","Sha256":"ab"}"#).unwrap();
        assert_eq!(i.version, "4.0");
    }
}
