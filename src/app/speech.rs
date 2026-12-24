//! Fido talking: through the screen reader (JAWS, NVDA) or a Windows voice, using prism. What's
//! said also goes on the status line, so it can be read again.

use std::cell::RefCell;

use prismer::{Backend, Prism};
use regex::Regex;

thread_local! {
    // Only used from the UI thread; JAWS's COM object belongs to the thread that made it.
    static BACKEND: Option<Backend<'static>> = Prism::new().ok().and_then(|prism| {
        let prism: &'static Prism = Box::leak(Box::new(prism));
        prism.create_best().ok()
    });
    static STATUS: RefCell<Option<Box<dyn Fn(&str)>>> = RefCell::new(None);
    static SAY_AS: RefCell<Vec<(Regex, String)>> = const { RefCell::new(Vec::new()) };
}

pub fn init(status: impl Fn(&str) + 'static) {
    BACKEND.with(|_| {});
    STATUS.with(|s| *s.borrow_mut() = Some(Box::new(status)));
}

/// How some words should be said, from Settings: lines like "Siobhan=Shivawn".
pub fn set_say_as(lines: &[String]) {
    let pairs = lines
        .iter()
        .filter_map(|l| l.split_once('='))
        .map(|(a, b)| (a.trim(), b.trim()))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .filter_map(|(a, b)| Regex::new(&format!(r"(?i)\b{}\b", regex::escape(a))).ok().map(|r| (r, b.to_owned())))
        .collect();
    SAY_AS.with(|s| *s.borrow_mut() = pairs);
}

pub fn spoken(text: &str) -> String {
    SAY_AS.with(|s| s.borrow().iter().fold(text.to_owned(), |t, (r, with)| r.replace_all(&t, with.as_str()).into_owned()))
}

/// Says it, cutting off whatever was being said.
pub fn say(text: &str) {
    say_with(text, true);
}

/// Says it after whatever is being said now.
pub fn say_after(text: &str) {
    say_with(text, false);
}

/// Puts it on the status line only.
pub fn show(text: &str) {
    STATUS.with(|s| {
        if let Some(show) = s.borrow().as_ref() {
            show(text);
        }
    });
}

fn say_with(text: &str, interrupt: bool) {
    if text.is_empty() {
        return;
    }
    show(text);
    let text = spoken(text);
    BACKEND.with(|b| {
        if let Some(b) = b {
            let _ = b.output(&text, interrupt);
        }
    });
}

pub fn stop() {
    BACKEND.with(|b| {
        if let Some(b) = b {
            let _ = b.stop();
        }
    });
}
