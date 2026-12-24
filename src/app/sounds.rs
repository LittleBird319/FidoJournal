//! Fido's own sounds, built into the program.

use std::cell::Cell;

use wxdragon::sound::{Sound as WxSound, SoundFlags};

#[derive(Debug, Clone, Copy)]
pub enum Sound {
    Startup,
    RecordStart,
    RecordStop,
    Saved,
    Words,
    Event,
    Reminder,
    Problem,
}

thread_local! {
    static OFF: Cell<bool> = const { Cell::new(false) };
    /// Each sound is made once and kept: Windows plays it from this memory, so it must outlive the playing.
    static LOADED: std::cell::RefCell<Vec<(usize, WxSound)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Turned off in Settings.
pub fn set_off(off: bool) {
    OFF.with(|o| o.set(off));
}

pub fn is_off() -> bool {
    OFF.with(Cell::get)
}

fn data(sound: Sound) -> &'static [u8] {
    match sound {
        Sound::Startup => include_bytes!("../../sounds/startup.wav"),
        Sound::RecordStart => include_bytes!("../../sounds/recordstart.wav"),
        Sound::RecordStop => include_bytes!("../../sounds/recordstop.wav"),
        Sound::Saved => include_bytes!("../../sounds/saved.wav"),
        Sound::Words => include_bytes!("../../sounds/words.wav"),
        Sound::Event => include_bytes!("../../sounds/event.wav"),
        Sound::Reminder => include_bytes!("../../sounds/reminder.wav"),
        Sound::Problem => include_bytes!("../../sounds/problem.wav"),
    }
}

pub fn play(sound: Sound) {
    if OFF.with(Cell::get) {
        return;
    }
    let key = sound as usize;
    LOADED.with(|loaded| {
        let mut loaded = loaded.borrow_mut();
        if !loaded.iter().any(|(k, _)| *k == key) {
            loaded.push((key, WxSound::from_data(data(sound))));
        }
        if let Some((_, s)) = loaded.iter().find(|(k, _)| *k == key) {
            s.play(SoundFlags::Async);
        }
    });
}
