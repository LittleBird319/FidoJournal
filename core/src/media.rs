//! Attachments: recordings, pictures and other files kept beside the journal.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    model::{Attachment, Journal},
    storage,
};

/// Copies a file into the media folder (locked if there's a password) and returns its attachment.
pub fn add(journal_file: &Path, password: &str, source: &Path, name: &str) -> io::Result<Attachment> {
    let dir = folder(journal_file);
    fs::create_dir_all(&dir)?;
    let mut a = Attachment { name: name.to_owned(), locked: !password.is_empty(), ..Attachment::default() };
    let ext = source.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    a.file = format!("{}{ext}", a.id);
    fs::write(dir.join(&a.file), storage::lock_bytes(&fs::read(source)?, password))?;
    Ok(a)
}

/// The attachment as a plain file that can be played: unlocked into a temporary file if it's
/// locked (the bool is true then, and the caller deletes it when done).
pub fn playable(journal_file: &Path, password: &str, a: &Attachment) -> io::Result<(PathBuf, bool)> {
    let path = folder(journal_file).join(&a.file);
    if !path.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("The file is missing from {}.", folder(journal_file).display())));
    }
    let bytes = fs::read(&path)?;
    if !storage::is_locked_bytes(&bytes) {
        return Ok((path, false));
    }
    let ext = Path::new(&a.file).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let temp = std::env::temp_dir().join(format!("Fido {}{ext}", crate::serde_util::new_id()));
    fs::write(&temp, storage::unlock_bytes(&bytes, password).map_err(|e| io::Error::other(e.to_string()))?)?;
    Ok((temp, true))
}

pub fn delete(journal_file: &Path, a: &Attachment) {
    let _ = fs::remove_file(folder(journal_file).join(&a.file));
}

/// The folder for a journal's attachments: "My Journal Media" beside "My Journal.fido".
pub fn folder(journal_file: &Path) -> PathBuf {
    let stem = journal_file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    journal_file.parent().unwrap_or(Path::new(".")).join(format!("{stem} Media"))
}

/// Locks every attachment again with a new password (or unlocks them, when it's empty). Each file
/// is written in full before the old one is replaced. Returns how many were done.
pub fn relock(journal_file: &Path, j: &mut Journal, old_password: &str, new_password: &str) -> io::Result<usize> {
    let dir = folder(journal_file);
    let mut n = 0;
    for a in j.entries.iter_mut().flat_map(|e| e.attachments.iter_mut()) {
        let path = dir.join(&a.file);
        if !path.exists() {
            continue;
        }
        let plain = storage::unlock_bytes(&fs::read(&path)?, old_password).map_err(|e| io::Error::other(e.to_string()))?;
        let mut temp = path.as_os_str().to_owned();
        temp.push(".saving");
        let temp = PathBuf::from(temp);
        fs::write(&temp, storage::lock_bytes(&plain, new_password))?;
        fs::remove_file(&path)?;
        fs::rename(&temp, &path)?;
        a.locked = !new_password.is_empty();
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attachment, Entry};

    #[test]
    fn relocks_attachments() {
        let dir = std::env::temp_dir().join("fido-media-test");
        let _ = fs::remove_dir_all(&dir);
        let journal = dir.join("My Journal.fido");
        fs::create_dir_all(folder(&journal)).unwrap();
        fs::write(folder(&journal).join("a.wav"), storage::lock_bytes(b"RIFFdata", "old")).unwrap();
        let mut j = Journal::default();
        let mut e = Entry::default();
        e.attachments.push(Attachment { file: "a.wav".into(), locked: true, ..Attachment::default() });
        j.entries.push(e);
        assert_eq!(relock(&journal, &mut j, "old", "new").unwrap(), 1);
        let data = fs::read(folder(&journal).join("a.wav")).unwrap();
        assert_eq!(storage::unlock_bytes(&data, "new").unwrap(), b"RIFFdata");
        assert_eq!(relock(&journal, &mut j, "new", "").unwrap(), 1);
        assert_eq!(fs::read(folder(&journal).join("a.wav")).unwrap(), b"RIFFdata");
        assert!(!j.entries[0].attachments[0].locked);
        let _ = fs::remove_dir_all(dir);
    }
}
