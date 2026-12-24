//! Spelling, with Windows' own spell checker: F7 goes through the words it doesn't know, one at a
//! time, as the C# Fido does. The journal's own dictionary is honored, and words can be added to it.

use std::collections::HashSet;

use fido_core::datetext::count;
use wx_utils::form::Form;
use wxdragon::prelude::*;

use crate::{dialogs::problem, speech};

pub struct Misspelling {
    /// Where the word is, in characters.
    pub start: usize,
    pub len: usize,
    pub word: String,
    pub suggestions: Vec<String>,
    /// The same word twice in a row.
    pub repeated: bool,
}

#[cfg(windows)]
mod windows_checker {
    use std::cell::OnceCell;

    use windows::{
        Win32::{
            Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory},
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        },
        core::{HSTRING, PWSTR},
    };

    thread_local! {
        static CHECKER: OnceCell<Option<ISpellChecker>> = const { OnceCell::new() };
    }

    fn make() -> Option<ISpellChecker> {
        // SAFETY: COM is started on the window thread by wxWidgets; these are plain COM calls.
        unsafe {
            let factory: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            for tag in [sys_locale(), "en-US".to_owned()] {
                if tag.is_empty() {
                    continue;
                }
                let tag = HSTRING::from(tag);
                if factory.IsSupported(&tag).is_ok_and(|b| b.as_bool())
                    && let Ok(c) = factory.CreateSpellChecker(&tag)
                {
                    return Some(c);
                }
            }
            None
        }
    }

    fn sys_locale() -> String {
        use windows::Win32::Globalization::GetUserDefaultLocaleName;
        let mut buf = [0u16; 85];
        // SAFETY: the buffer is the documented maximum size.
        let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
        if n > 1 { String::from_utf16_lossy(&buf[..n as usize - 1]) } else { String::new() }
    }

    pub fn available() -> bool {
        CHECKER.with(|c| c.get_or_init(make).is_some())
    }

    /// (start, length) in UTF-16 units, whether it's a repeated word, and suggestions.
    pub fn check(text: &str) -> Vec<(usize, usize, bool, Vec<String>)> {
        CHECKER.with(|c| {
            let Some(checker) = c.get_or_init(make) else { return Vec::new() };
            let mut out = Vec::new();
            // SAFETY: COM calls on the thread that made the checker; returned strings are freed.
            unsafe {
                let Ok(errors) = checker.Check(&HSTRING::from(text)) else { return out };
                let wide: Vec<u16> = text.encode_utf16().collect();
                loop {
                    let mut next = None;
                    if errors.Next(&mut next).0 != 0 {
                        break;
                    }
                    let Some(err) = next else { break };
                    let (Ok(start), Ok(len)) = (err.StartIndex(), err.Length()) else { break };
                    let (start, len) = (start as usize, len as usize);
                    if start + len > wide.len() {
                        continue;
                    }
                    let repeated = err.CorrectiveAction().is_ok_and(|a| a.0 == 3);
                    let mut suggestions = Vec::new();
                    if !repeated {
                        let word = String::from_utf16_lossy(&wide[start..start + len]);
                        if let Ok(list) = checker.Suggest(&HSTRING::from(word)) {
                            let mut one = [PWSTR::null()];
                            while suggestions.len() < 8 && list.Next(&mut one, None).0 == 0 && !one[0].is_null() {
                                suggestions.push(one[0].to_string().unwrap_or_default());
                                CoTaskMemFree(Some(one[0].0 as _));
                                one[0] = PWSTR::null();
                            }
                        }
                    }
                    out.push((start, len, repeated, suggestions));
                }
            }
            out
        })
    }
}

#[cfg(not(windows))]
mod windows_checker {
    pub fn available() -> bool {
        false
    }
    pub fn check(_: &str) -> Vec<(usize, usize, bool, Vec<String>)> {
        Vec::new()
    }
}

pub fn available() -> bool {
    windows_checker::available()
}

/// Turns a position counted in UTF-16 units into one counted in characters.
fn chars_at(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.chars().enumerate() {
        if units >= utf16 {
            return i;
        }
        units += c.len_utf16();
    }
    text.chars().count()
}

/// Words Windows doesn't know, leaving out the journal's dictionary and words ignored for now.
pub fn check(text: &str, dictionary: &[String], ignored: &HashSet<String>) -> Vec<Misspelling> {
    let chars: Vec<char> = text.chars().collect();
    windows_checker::check(text)
        .into_iter()
        .filter_map(|(s16, l16, repeated, suggestions)| {
            let start = chars_at(text, s16);
            let end = chars_at(text, s16 + l16);
            let word: String = chars[start..end].iter().collect();
            let lower = word.to_lowercase();
            if dictionary.iter().any(|d| d.to_lowercase() == lower) || ignored.contains(&lower) {
                return None;
            }
            Some(Misspelling { start, len: end - start, word, suggestions, repeated })
        })
        .collect()
}

/// "Ellie" becomes "E l l i e": each letter, so the screen reader spells it.
pub fn spelled(word: &str) -> String {
    word.chars().map(String::from).collect::<Vec<_>>().join(" ")
}

fn replace_chars(text: &str, start: usize, len: usize, with: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut s: String = chars[..start].iter().collect();
    s.push_str(with);
    s.extend(&chars[start + len..]);
    s
}

/// Goes through the misspelled words in a text box, one at a time, and puts the corrected text
/// back in it. Words added to the dictionary go into `dictionary`. Returns whether the dictionary changed.
pub fn check_box(parent: &dyn WxWidget, text_box: &TextCtrl, dictionary: &mut Vec<String>) -> bool {
    if !available() {
        problem(parent, "Windows' spell checker isn't available on this computer.");
        return false;
    }
    let mut text = text_box.get_value().replace("\r\n", "\n");
    let mut ignored: HashSet<String> = HashSet::new();
    // Where the words ignored once are, so going round again never stops on them.
    let mut skipped: Vec<usize> = Vec::new();
    let mut changed = 0;
    let mut dictionary_changed = false;
    let mut from = 0;

    let dialog = Dialog::builder(parent, "Spelling").build();
    let form = Form::new(dialog);
    let context = form.labeled("&Not in the dictionary:", |p| {
        TextCtrl::builder(p).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).with_size(Size::new(460, 70)).build()
    });
    let suggestions = form.labeled("&Suggestions:", |p| ListBox::builder(p).with_size(Size::new(460, 140)).build());
    let change_to = form.labeled("Change &to:", |p| TextCtrl::builder(p).build());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let button = |label: &str, id: i32| {
        let b = Button::builder(&dialog).with_id(id).with_label(label).build();
        row.add(&b, 0, SizerFlag::All, 4);
        b
    };
    const CHANGE: i32 = ID_HIGHEST + 1;
    const IGNORE: i32 = ID_HIGHEST + 2;
    const IGNORE_ALL: i32 = ID_HIGHEST + 3;
    const ADD: i32 = ID_HIGHEST + 4;
    let change = button("&Change", CHANGE);
    let ignore = button("&Ignore", IGNORE);
    let ignore_all = button("Ignore &all", IGNORE_ALL);
    let add = button("A&dd to dictionary", ADD);
    let close = button("Close", ID_CANCEL);
    let _ = close;
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    change.set_default();
    for (b, id) in [(change, CHANGE), (ignore, IGNORE), (ignore_all, IGNORE_ALL), (add, ADD)] {
        b.on_click(move |_| dialog.end_modal(id));
    }

    let current_suggestions = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    suggestions.on_selection_changed({
        let cs = current_suggestions.clone();
        move |_| {
            if let Some(i) = suggestions.get_selection()
                && let Some(s) = cs.borrow().get(i as usize)
            {
                change_to.set_value(s);
            }
        }
    });

    loop {
        let all: Vec<Misspelling> = check(&text, dictionary, &ignored).into_iter().filter(|m| !skipped.contains(&m.start)).collect();
        let Some(pos) = all.iter().position(|m| m.start >= from).or(if from > 0 && !all.is_empty() { Some(0) } else { None }) else {
            speech::say(&if changed == 0 {
                "The spelling check is finished. No problems found.".to_owned()
            } else {
                format!("The spelling check is finished. {} changed.", count(changed, "word", "words"))
            });
            break;
        };
        let m = &all[pos];
        from = m.start;
        let chars: Vec<char> = text.chars().collect();
        let a = m.start.saturating_sub(60);
        let b = (m.start + m.len + 60).min(chars.len());
        let around: String = chars[a..b].iter().collect();
        context.set_value(&format!(
            "{}{}\r\n{}{}{}",
            if m.repeated { "Repeated word: " } else { "" },
            m.word,
            if a > 0 { "..." } else { "" },
            around.replace('\n', " "),
            if b < chars.len() { "..." } else { "" }
        ));
        suggestions.clear();
        *current_suggestions.borrow_mut() = m.suggestions.clone();
        for s in &m.suggestions {
            suggestions.append(&format!("{s}, spelled {}", spelled(s)));
        }
        if m.repeated {
            change_to.set_value("");
            suggestions.append("Choose Change to remove the repeated word");
            suggestions.set_selection(0, true);
        } else if m.suggestions.is_empty() {
            suggestions.append("No suggestions");
            suggestions.set_selection(0, true);
            change_to.set_value(&m.word);
        } else {
            suggestions.set_selection(0, true);
            change_to.set_value(&m.suggestions[0]);
        }
        speech::say_after(&format!(
            "{}{}, spelled {}.{}",
            if m.repeated { "Repeated word: " } else { "Not in the dictionary: " },
            m.word,
            spelled(&m.word),
            m.suggestions.first().map(|s| format!(" Suggestion: {s}.")).unwrap_or_default()
        ));
        suggestions.set_focus();
        match dialog.show_modal() {
            CHANGE => {
                let (mut start, mut len, mut with) = (m.start, m.len, change_to.get_value());
                if m.repeated {
                    // Take out the second copy and the space before it.
                    let chars: Vec<char> = text.chars().collect();
                    while start > 0 && chars[start - 1].is_whitespace() {
                        start -= 1;
                        len += 1;
                    }
                    with.clear();
                }
                text = replace_chars(&text, start, len, &with);
                let moved = with.chars().count() as isize - len as isize;
                for s in &mut skipped {
                    if *s > start {
                        *s = (*s as isize + moved) as usize;
                    }
                }
                changed += 1;
                from = start + with.chars().count();
            }
            IGNORE => {
                skipped.push(m.start);
                from = m.start + m.len;
            }
            IGNORE_ALL => {
                ignored.insert(m.word.to_lowercase());
            }
            ADD => {
                dictionary.push(m.word.clone());
                dictionary_changed = true;
                speech::say(&format!("{} added to Fido's dictionary.", m.word));
            }
            _ => break,
        }
    }
    dialog.destroy();
    if changed > 0 {
        text_box.set_value(&text);
    }
    text_box.set_focus();
    dictionary_changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_characters_not_units() {
        assert_eq!(chars_at("a😀b", 3), 2);
        assert_eq!(replace_chars("I has a dog", 2, 3, "have"), "I have a dog");
        assert_eq!(spelled("Ellie"), "E l l i e");
    }
}
