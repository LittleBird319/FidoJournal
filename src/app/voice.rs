//! Fido's own voice: one of Windows' voices (SAPI), used only for what Fido himself says, when
//! one is chosen in Settings. Everything else goes through the screen reader. The voice names
//! are the same ones the C# Fido lists, so the saved choice carries over.

use std::cell::RefCell;

thread_local! {
    static CHOSEN: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The voice to use, by name; empty means the screen reader.
pub fn set(name: &str) {
    CHOSEN.with(|c| *c.borrow_mut() = name.to_owned());
}

#[cfg(windows)]
mod sapi {
    use std::cell::OnceCell;

    use windows::{
        Win32::{
            Media::Speech::{ISpeechObjectToken, ISpeechVoice, SVSFPurgeBeforeSpeak, SVSFlagsAsync, SpVoice, SpeechVoiceSpeakFlags},
            System::Com::{CLSCTX_ALL, CoCreateInstance},
        },
        core::BSTR,
    };

    thread_local! {
        static VOICE: OnceCell<Option<ISpeechVoice>> = const { OnceCell::new() };
    }

    fn with<T>(f: impl FnOnce(&ISpeechVoice) -> Option<T>) -> Option<T> {
        VOICE.with(|v| {
            // SAFETY: COM is started on the window thread by wxWidgets.
            let voice = v.get_or_init(|| unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok() });
            voice.as_ref().and_then(f)
        })
    }

    fn tokens(v: &ISpeechVoice) -> Vec<(String, ISpeechObjectToken)> {
        let mut list = Vec::new();
        // SAFETY: plain COM calls on the thread that made the voice.
        unsafe {
            let Ok(all) = v.GetVoices(&BSTR::new(), &BSTR::new()) else { return list };
            let n = all.Count().unwrap_or(0);
            for i in 0..n {
                if let Ok(t) = all.Item(i)
                    && let Ok(d) = t.GetDescription(0)
                {
                    list.push((d.to_string(), t));
                }
            }
        }
        list
    }

    pub fn names() -> Vec<String> {
        with(|v| Some(tokens(v).into_iter().map(|(n, _)| n).collect())).unwrap_or_default()
    }

    pub fn say(name: &str, text: &str) -> bool {
        with(|v| {
            let (_, token) = tokens(v).into_iter().find(|(n, _)| n == name)?;
            // SAFETY: plain COM calls; speaking is asynchronous and cuts off what he was saying.
            unsafe {
                v.putref_Voice(&token).ok()?;
                v.Speak(&BSTR::from(text), SpeechVoiceSpeakFlags(SVSFlagsAsync.0 | SVSFPurgeBeforeSpeak.0)).ok()?;
            }
            Some(())
        })
        .is_some()
    }

    pub fn stop() {
        with(|v| {
            // SAFETY: speaking nothing, purging, stops him.
            unsafe { v.Speak(&BSTR::new(), SpeechVoiceSpeakFlags(SVSFlagsAsync.0 | SVSFPurgeBeforeSpeak.0)).ok() }
        });
    }
}

#[cfg(not(windows))]
mod sapi {
    pub fn names() -> Vec<String> {
        Vec::new()
    }
    pub fn say(_: &str, _: &str) -> bool {
        false
    }
    pub fn stop() {}
}

/// The Windows voices on this computer.
pub fn names() -> Vec<String> {
    sapi::names()
}

/// Says what Fido said: in his own voice when one is chosen (the words also go on the status
/// line), otherwise through the screen reader.
pub fn say(text: &str) {
    let name = CHOSEN.with(|c| c.borrow().clone());
    if !name.is_empty() {
        crate::speech::show(text);
        if sapi::say(&name, &crate::speech::spoken(text)) {
            return;
        }
    }
    crate::speech::say(text);
}

pub fn stop() {
    sapi::stop();
}
