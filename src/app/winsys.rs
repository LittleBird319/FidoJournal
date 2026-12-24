//! Small bits of Windows that wxDragon doesn't cover: choosing several entries in the list,
//! starting with Windows, and waiting for an older Fido to finish closing.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HWND},
        System::{
            Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW},
            Threading::{AttachThreadInput, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        },
        UI::WindowsAndMessaging::SendMessageW,
    };

    const LB_SETSEL: u32 = 0x0185;
    const LB_GETSEL: u32 = 0x0187;
    const LB_GETSELCOUNT: u32 = 0x0190;
    const LB_GETSELITEMS: u32 = 0x0191;
    const LB_SETANCHORINDEX: u32 = 0x019C;
    const LB_SETCARETINDEX: u32 = 0x019E;
    const LB_GETCARETINDEX: u32 = 0x019F;
    const LB_GETCOUNT: u32 = 0x018B;

    fn send(list: isize, msg: u32, w: usize, l: isize) -> isize {
        // SAFETY: list-box messages to the list's own window.
        unsafe { SendMessageW(list as HWND, msg, w, l) }
    }

    pub fn count(list: isize) -> usize {
        send(list, LB_GETCOUNT, 0, 0).max(0) as usize
    }

    /// The entry the list is on (where the focus is), whether or not it's selected.
    pub fn caret(list: isize) -> Option<usize> {
        let i = send(list, LB_GETCARETINDEX, 0, 0);
        (i >= 0 && (i as usize) < count(list)).then_some(i as usize)
    }

    pub fn selected(list: isize) -> Vec<usize> {
        let n = send(list, LB_GETSELCOUNT, 0, 0);
        if n <= 0 {
            return Vec::new();
        }
        let mut items = vec![0i32; n as usize];
        let got = send(list, LB_GETSELITEMS, n as usize, items.as_mut_ptr() as isize);
        items.truncate(got.max(0) as usize);
        items.into_iter().map(|i| i as usize).collect()
    }

    pub fn is_selected(list: isize, i: usize) -> bool {
        send(list, LB_GETSEL, i, 0) > 0
    }

    /// Selects only this entry, and moves there.
    pub fn select_only(list: isize, i: usize) {
        send(list, LB_SETSEL, 0, -1);
        send(list, LB_SETSEL, 1, i as isize);
        send(list, LB_SETANCHORINDEX, i, 0);
        send(list, LB_SETCARETINDEX, i, 0);
    }

    /// Moves to an entry without changing what's selected.
    pub fn move_to(list: isize, i: usize) {
        send(list, LB_SETCARETINDEX, i, 0);
    }

    pub fn set_selected(list: isize, i: usize, on: bool) {
        send(list, LB_SETSEL, usize::from(on), i as isize);
        send(list, LB_SETANCHORINDEX, i, 0);
        send(list, LB_SETCARETINDEX, i, 0);
    }

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn open(access: u32) -> Option<HKEY> {
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: opening the current user's Run key.
        let ok = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), 0, access, &mut key) } == 0;
        ok.then_some(key)
    }

    pub fn starts_with_windows(name: &str) -> bool {
        let Some(key) = open(KEY_READ) else { return false };
        // SAFETY: asks only whether the value is there.
        unsafe {
            let found = RegQueryValueExW(key, wide(name).as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) == 0;
            RegCloseKey(key);
            found
        }
    }

    pub fn set_start_with_windows(name: &str, command: Option<&str>) {
        let Some(key) = open(KEY_SET_VALUE) else { return };
        // SAFETY: sets or removes one value of the current user's Run key.
        unsafe {
            match command {
                Some(c) => {
                    let data = wide(c);
                    RegSetValueExW(key, wide(name).as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32);
                }
                None => {
                    RegDeleteValueW(key, wide(name).as_ptr());
                }
            }
            RegCloseKey(key);
        }
    }

    /// The window that has the focus now, in any program.
    pub fn foreground() -> isize {
        // SAFETY: only asks.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as isize }
    }

    /// Brings a window forward even when another program has the focus (as a reminder must).
    pub fn force_foreground(hwnd: isize) {
        use windows_sys::Win32::{
            System::Threading::GetCurrentThreadId,
            UI::{
                WindowsAndMessaging::{BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SW_SHOW, SetForegroundWindow, ShowWindow},
            },
        };
        // SAFETY: plain window calls; the input is attached to the foreground window's thread only for a moment.
        unsafe {
            let h = hwnd as HWND;
            let fg = GetForegroundWindow();
            let fg_thread = GetWindowThreadProcessId(fg, std::ptr::null_mut());
            let me = GetCurrentThreadId();
            let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, 1) != 0;
            ShowWindow(h, SW_SHOW);
            BringWindowToTop(h);
            SetForegroundWindow(h);
            if attached {
                AttachThreadInput(me, fg_thread, 0);
            }
        }
    }

    /// After a reminder: back to the window that had the focus, if it was another program's.
    pub fn restore_foreground(before: isize, mine: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};
        // SAFETY: only looks at the window before bringing it back.
        let other = before != 0 && before != mine && unsafe { IsWindow(before as HWND) != 0 && IsWindowVisible(before as HWND) != 0 };
        if other {
            force_foreground(before);
        } else if unsafe { IsWindowVisible(mine as HWND) != 0 } {
            force_foreground(mine);
        }
    }

    /// Waits up to `seconds` for a process to end.
    pub fn wait_for(pid: u32, seconds: u32) {
        // SAFETY: a handle only good for waiting, closed afterwards.
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !h.is_null() {
                WaitForSingleObject(h, seconds * 1000);
                CloseHandle(h);
            }
        }
    }
}

#[cfg(windows)]
mod dpapi {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData},
    };

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() }
    }

    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: Windows gave us this many bytes, which we copy and then free.
        unsafe {
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            v
        }
    }

    /// Locks data to this Windows account (Windows' data protection), as the C# Fido's ProtectedData does.
    pub fn lock(plain: &[u8], entropy: &[u8]) -> Option<Vec<u8>> {
        let (input, extra) = (blob(plain), blob(entropy));
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: valid buffers.
        let ok = unsafe { CryptProtectData(&input, std::ptr::null(), &extra, std::ptr::null(), std::ptr::null(), 0, &mut out) } != 0;
        ok.then(|| take(out))
    }

    pub fn unlock(locked: &[u8], entropy: &[u8]) -> Option<Vec<u8>> {
        let (input, extra) = (blob(locked), blob(entropy));
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: valid buffers.
        let ok = unsafe { CryptUnprotectData(&input, std::ptr::null_mut(), &extra, std::ptr::null(), std::ptr::null(), 0, &mut out) } != 0;
        ok.then(|| take(out))
    }
}

#[cfg(not(windows))]
mod dpapi {
    pub fn lock(plain: &[u8], _: &[u8]) -> Option<Vec<u8>> {
        Some(plain.to_vec())
    }
    pub fn unlock(locked: &[u8], _: &[u8]) -> Option<Vec<u8>> {
        Some(locked.to_vec())
    }
}

pub use dpapi::{lock, unlock};

/// A secret (a token or app password) as the C# Fido keeps it: locked to this Windows account, in base64.
pub fn protect_secret(plain: &str) -> Option<String> {
    use base64::Engine;
    if plain.is_empty() {
        return None;
    }
    lock(plain.as_bytes(), b"Fido secret").map(|b| base64::engine::general_purpose::STANDARD.encode(b))
}

pub fn unprotect_secret(locked: Option<&str>) -> Option<String> {
    use base64::Engine;
    let b = base64::engine::general_purpose::STANDARD.decode(locked.filter(|l| !l.is_empty())?).ok()?;
    unlock(&b, b"Fido secret").map(|p| String::from_utf8_lossy(&p).into_owned())
}

#[cfg(not(windows))]
mod imp {
    pub fn count(_: isize) -> usize {
        0
    }
    pub fn caret(_: isize) -> Option<usize> {
        None
    }
    pub fn selected(_: isize) -> Vec<usize> {
        Vec::new()
    }
    pub fn is_selected(_: isize, _: usize) -> bool {
        false
    }
    pub fn select_only(_: isize, _: usize) {}
    pub fn move_to(_: isize, _: usize) {}
    pub fn set_selected(_: isize, _: usize, _: bool) {}
    pub fn starts_with_windows(_: &str) -> bool {
        false
    }
    pub fn set_start_with_windows(_: &str, _: Option<&str>) {}
    pub fn wait_for(_: u32, _: u32) {}
    pub fn foreground() -> isize {
        0
    }
    pub fn force_foreground(_: isize) {}
    pub fn restore_foreground(_: isize, _: isize) {}
}

pub use imp::*;
