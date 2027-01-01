//! A key press belongs to the window where it started.
//!
//! Enter, Escape, Space or Delete often closes one window and opens or shows another (OK or Save
//! closes a dialog and a list comes back; Enter in a list opens a dialog). While the key is still
//! down, Windows keeps sending it again (key repeat), and the character it types arrives after the
//! window has already changed. Both then land in the new window, which acts on them: a dialog that
//! opens again and again, or one that closes by itself. So for these keys, only a new press counts in
//! a new window: repeats and characters that belong to a press made in another window are dropped.
//! This is done once, for every window in Fido, by looking at the keys before wxWidgets sees them.

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicIsize, Ordering};

    use windows_sys::Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{CallNextHookEx, GA_ROOT, GetAncestor, MSG, PM_REMOVE, SetWindowsHookExW, WH_GETMESSAGE, WM_CHAR, WM_KEYDOWN, WM_NULL},
    };

    const KEYS: [u32; 4] = [0x0D, 0x1B, 0x20, 0x2E]; // Enter, Escape, Space, Delete
    static OWNER: [AtomicIsize; 4] = [const { AtomicIsize::new(0) }; 4];
    static HOOK: AtomicIsize = AtomicIsize::new(0);

    fn slot_for_key(vk: u32) -> Option<usize> {
        KEYS.iter().position(|k| *k == vk)
    }

    fn slot_for_char(c: u32) -> Option<usize> {
        match c {
            0x0D | 0x0A => Some(0),
            0x1B => Some(1),
            0x20 => Some(2),
            _ => None,
        }
    }

    unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && wparam == PM_REMOVE as usize && lparam != 0 {
            // SAFETY: for WH_GETMESSAGE, lparam points at the message being taken from the queue.
            let m = unsafe { &mut *(lparam as *mut MSG) };
            let top = unsafe { GetAncestor(m.hwnd, GA_ROOT) } as isize;
            match m.message {
                WM_KEYDOWN => {
                    if let Some(i) = slot_for_key(m.wParam as u32) {
                        let repeat = (m.lParam >> 30) & 1 == 1;
                        if !repeat {
                            OWNER[i].store(top, Ordering::Relaxed);
                        } else if OWNER[i].load(Ordering::Relaxed) != top {
                            m.message = WM_NULL;
                        }
                    }
                }
                WM_CHAR => {
                    if let Some(i) = slot_for_char(m.wParam as u32)
                        && OWNER[i].load(Ordering::Relaxed) != top
                    {
                        m.message = WM_NULL;
                    }
                }
                _ => {}
            }
        }
        unsafe { CallNextHookEx(HOOK.load(Ordering::Relaxed) as _, code, wparam, lparam) }
    }

    pub fn install() {
        if HOOK.load(Ordering::Relaxed) != 0 {
            return;
        }
        // SAFETY: a hook on this thread's own messages, kept for the life of the program.
        let h = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(hook), std::ptr::null_mut(), GetCurrentThreadId()) };
        HOOK.store(h as isize, Ordering::Relaxed);
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn install() {}
}

/// Call once, on the thread that runs the windows.
pub use imp::install;
