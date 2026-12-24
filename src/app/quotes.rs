//! Quotes: saved without using up an entry, and attachable to entries.

use chrono::Local;
use fido_core::{
    datetext::{self, count},
    model::{Journal, Quote},
    view::quote_line,
};
use wx_utils::{add_ok_cancel_footer, build_ok_cancel_buttons, form::Form};
use wxdragon::prelude::*;

use crate::{dialogs::problem, speech};

/// The quote window. Returns true when the quote was saved.
pub fn edit_quote(parent: &dyn WxWidget, q: &mut Quote, is_new: bool) -> bool {
    let dialog = Dialog::builder(parent, if is_new { "New quote" } else { "Quote" }).build();
    let form = Form::new(dialog);
    let text = form.labeled("&Quote:", |p| {
        TextCtrl::builder(p).with_value(&q.text).with_style(TextCtrlStyle::MultiLine).with_size(Size::new(460, 90)).build()
    });
    let author = form.labeled("&Who said it:", |p| TextCtrl::builder(p).with_value(&q.author).build());
    let source = form.labeled("Where you &found it:", |p| TextCtrl::builder(p).with_value(&q.source).build());
    let added = form.labeled("&Date added:", |p| TextCtrl::builder(p).with_value(&datetext::date(q.added)).build());
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "Sa&ve");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    text.set_focus();
    let saved = loop {
        if dialog.show_modal() != ID_OK {
            break false;
        }
        if text.get_value().trim().is_empty() {
            problem(&dialog, "Type the quote, or choose Cancel.");
            text.set_focus();
            continue;
        }
        let Some(day) = datetext::try_date(&added.get_value(), Local::now().date_naive()) else {
            problem(&dialog, "Fido couldn't read the date added.");
            added.set_focus();
            continue;
        };
        q.text = text.get_value().trim().replace("\r\n", "\n");
        q.author = author.get_value().trim().to_owned();
        q.source = source.get_value().trim().to_owned();
        if day != q.added.date() {
            q.added = day.and_time(q.added.time());
        }
        break true;
    };
    dialog.destroy();
    saved
}

/// Adds a quote. Returns its ID when one was saved.
pub fn new_quote(parent: &dyn WxWidget, j: &mut Journal) -> Option<String> {
    let mut q = Quote::default();
    if !edit_quote(parent, &mut q, true) {
        return None;
    }
    let id = q.id.clone();
    j.quotes.push(q);
    speech::say("Quote saved.");
    Some(id)
}

fn used_by(j: &Journal, id: &str) -> Vec<String> {
    let mut list: Vec<_> = j.entries.iter().filter(|e| e.quote_ids.iter().any(|q| q == id)).collect();
    list.sort_by_key(|e| e.when);
    list.into_iter().map(|e| e.id.clone()).collect()
}

fn list_line(j: &Journal, q: &Quote) -> String {
    let used = used_by(j, &q.id).len();
    let on = if used > 0 { format!(" On {}.", count(used, "entry", "entries")) } else { String::new() };
    format!("{}. Added {}.{on}", quote_line(q), datetext::date(q.added))
}

fn newest(j: &Journal) -> Vec<String> {
    let mut list: Vec<&Quote> = j.quotes.iter().collect();
    list.sort_by(|a, b| b.added.cmp(&a.added));
    list.into_iter().map(|q| q.id.clone()).collect()
}

/// Every quote, newest first. `save` is called after any change. Returns an entry ID to go to, if chosen.
pub fn quotes_window(parent: &dyn WxWidget, j: &mut Journal, save: &dyn Fn(&Journal)) -> Option<String> {
    let dialog = Dialog::builder(parent, "Quotes").build();
    let form = Form::new(dialog);
    let list = form.labeled_above("&Quotes:", true, |p| ListBox::builder(p).with_size(Size::new(620, 220)).build());
    let whole = form.labeled_above("&The whole quote:", false, |p| {
        TextCtrl::builder(p).with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly).with_size(Size::new(620, 120)).build()
    });
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let button = |label: &str, id: i32| {
        let b = Button::builder(&dialog).with_id(id).with_label(label).build();
        row.add(&b, 0, SizerFlag::Right, 8);
        b
    };
    const NEW: i32 = ID_HIGHEST + 1;
    const EDIT: i32 = ID_HIGHEST + 2;
    const DELETE: i32 = ID_HIGHEST + 3;
    const GO: i32 = ID_HIGHEST + 4;
    for (label, id) in [("&New quote", NEW), ("&Edit", EDIT), ("&Delete", DELETE), ("&Go to its entry", GO), ("Close", ID_CANCEL)] {
        let b = button(label, id);
        if id != ID_CANCEL {
            b.on_click(move |_| dialog.end_modal(id));
        }
    }
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 10);
    dialog.set_escape_id(ID_CANCEL);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    // Enter edits and Delete deletes, in the list.
    list.on_char_hook(move |event| {
        // wxDragon passes a key on unless told not to; the paths that don't use it say so below.
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event
            && !key.control_down()
            && !key.alt_down()
        {
            match key.get_key_code() {
                Some(WXK_RETURN | WXK_NUMPAD_ENTER) => return dialog.end_modal(EDIT),
                Some(WXK_DELETE) => return dialog.end_modal(DELETE),
                _ => {}
            }
        }
        event.skip(true);
    });

    // The whole text of each quote in the list, for the box under it; refilled with the list.
    let wholes = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let show = {
        let wholes = wholes.clone();
        move || {
            let i = list.get_selection().unwrap_or(0) as usize;
            whole.set_value(wholes.borrow().get(i).map_or("", String::as_str));
        }
    };
    {
        let show = show.clone();
        list.on_selection_changed(move |_| show());
    }
    let mut select: Option<String> = None;
    let mut first = true;
    let go_to = loop {
        let ids = newest(j);
        list.clear();
        for id in &ids {
            if let Some(q) = j.find_quote(id) {
                list.append(&list_line(j, q));
            }
        }
        if ids.is_empty() {
            list.append("No quotes yet");
        }
        let at = select.as_ref().and_then(|s| ids.iter().position(|i| i == s)).unwrap_or(0);
        list.set_selection(at as u32, true);
        {
            let lines: Vec<String> = ids
                .iter()
                .filter_map(|id| j.find_quote(id))
                .map(|q| {
                    let mut l = vec![format!("\u{201c}{}\u{201d}", q.text)];
                    if !q.author.trim().is_empty() {
                        l.push(format!("Who said it: {}", q.author));
                    }
                    if !q.source.trim().is_empty() {
                        l.push(format!("Where it's from: {}", q.source));
                    }
                    l.push(format!("Added {}.", datetext::date(q.added)));
                    let used = used_by(j, &q.id);
                    if !used.is_empty() {
                        let whens: Vec<String> =
                            used.iter().filter_map(|id| j.entries.iter().find(|e| &e.id == id)).map(|e| datetext::date_and_time(e.when)).collect();
                        l.push(format!("Attached to the {} from {}.", if used.len() == 1 { "entry" } else { "entries" }, whens.join("; ")));
                    }
                    l.join("\r\n")
                })
                .collect();
            *wholes.borrow_mut() = lines;
        }
        show();
        list.set_focus();
        if first {
            first = false;
            speech::say_after(&if ids.is_empty() {
                "No quotes yet. Choose New quote to add one.".to_owned()
            } else {
                format!("{}.", count(ids.len(), "quote", "quotes"))
            });
        }
        let chosen = list.get_selection().and_then(|i| ids.get(i as usize).cloned());
        let action = dialog.show_modal();
        let chosen = list.get_selection().and_then(|i| ids.get(i as usize).cloned()).or(chosen);
        match action {
            NEW => {
                if let Some(id) = new_quote(&dialog, j) {
                    save(j);
                    select = Some(id);
                }
            }
            EDIT => {
                let Some(id) = chosen else { continue };
                if let Some(q) = j.quotes.iter_mut().find(|q| q.id == id)
                    && edit_quote(&dialog, q, false)
                {
                    save(j);
                    speech::say("Quote saved.");
                }
                select = Some(id);
            }
            DELETE => {
                let Some(id) = chosen else { continue };
                let used = used_by(j, &id).len();
                let extra = if used > 0 {
                    format!(
                        " It's attached to {}; it will be taken off {}. The {}.",
                        count(used, "entry", "entries"),
                        if used == 1 { "it" } else { "them" },
                        if used == 1 { "entry stays" } else { "entries stay" }
                    )
                } else {
                    String::new()
                };
                if crate::dialogs::yes_no(&dialog, format!("Delete this quote?{extra}")) {
                    for e in &mut j.entries {
                        e.quote_ids.retain(|q| q != &id);
                    }
                    j.quotes.retain(|q| q.id != id);
                    save(j);
                    speech::say("Quote deleted.");
                    select = None;
                }
            }
            GO => {
                let Some(id) = chosen else { continue };
                let used = used_by(j, &id);
                match used.len() {
                    0 => speech::say("This quote isn't attached to an entry."),
                    1 => break Some(used[0].clone()),
                    _ => {
                        let entries: Vec<_> = used.iter().filter_map(|u| j.entries.iter().find(|e| &e.id == u)).collect();
                        if let Some(e) = crate::dialogs::entry_list(&dialog, j, "Entries with this quote", Some(entries)) {
                            break Some(e);
                        }
                    }
                }
                select = Some(id);
            }
            _ => break None,
        }
    };
    dialog.destroy();
    go_to
}

/// Chooses a quote to attach to an entry: an existing one, or a new one. Returns its ID.
pub fn choose_quote(parent: &dyn WxWidget, j: &mut Journal) -> Option<String> {
    let ids = newest(j);
    if ids.is_empty() {
        speech::say("You have no quotes yet. Type the new one.");
        return new_quote(parent, j);
    }
    let dialog = Dialog::builder(parent, "Attach a quote").build();
    let form = Form::new(dialog);
    let list = form.labeled_above("&Quotes:", true, |p| ListBox::builder(p).with_size(Size::new(620, 220)).build());
    list.append("A new quote...");
    for id in &ids {
        if let Some(q) = j.find_quote(id) {
            list.append(&quote_line(q));
        }
    }
    list.set_selection(1, true);
    let (ok, cancel) = build_ok_cancel_buttons(&dialog, "&Attach");
    add_ok_cancel_footer(form.sizer(), ok, cancel);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    list.set_focus();
    list.on_item_double_clicked(move |_| dialog.end_modal(ID_OK));
    let chosen = (dialog.show_modal() == ID_OK).then(|| list.get_selection().unwrap_or(1) as usize);
    dialog.destroy();
    match chosen {
        Some(0) => new_quote(parent, j),
        Some(i) => ids.get(i - 1).cloned(),
        None => None,
    }
}
