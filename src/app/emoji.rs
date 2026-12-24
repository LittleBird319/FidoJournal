//! Picking an emoji: type a word ("dog", "laugh", "heart"), arrow to the one you want, press
//! Enter. It goes in where you were typing, and the picker closes straight away.

use std::{cell::RefCell, rc::Rc};

use fido_core::{datetext::count, emoji};
use wx_utils::form::Form;
use wxdragon::prelude::*;

use crate::speech;

thread_local! {
    static RECENT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub fn set_recent(list: &[String]) {
    RECENT.with(|r| *r.borrow_mut() = list.to_vec());
}

pub fn recent() -> Vec<String> {
    RECENT.with(|r| r.borrow().clone())
}

fn choose(parent: &dyn WxWidget) -> Option<String> {
    let dialog = Dialog::builder(parent, "Insert an emoji").build();
    let form = Form::new(dialog);
    let search = form.labeled("&Search (like dog, laugh, heart):", |p| TextCtrl::builder(p).with_style(TextCtrlStyle::ProcessEnter).build());
    let list = form.labeled("&Emojis:", |p| ListBox::builder(p).with_size(Size::new(420, 260)).build());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let insert = Button::builder(&dialog).with_id(ID_OK).with_label("Insert").build();
    let cancel = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Cancel").build();
    row.add(&insert, 0, SizerFlag::All, 4);
    row.add(&cancel, 0, SizerFlag::All, 4);
    form.sizer().add_sizer(&row, 0, SizerFlag::All, 8);
    dialog.set_sizer_and_fit(form.sizer(), true);
    dialog.centre();
    let shown: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let fill = {
        let shown = shown.clone();
        move || {
            let typed = search.get_value();
            let items: Vec<(String, String)> = if typed.trim().is_empty() {
                recent().iter().filter_map(|e| emoji::find(e)).map(|e| (e.emoji.clone(), e.line())).collect()
            } else {
                emoji::search(&typed).into_iter().map(|e| (e.emoji.clone(), e.line())).collect()
            };
            list.clear();
            for (_, line) in &items {
                list.append(line);
            }
            if items.is_empty() {
                list.append(if typed.trim().is_empty() { "Type a word to find emojis. Ones you use will be listed here." } else { "No emojis found" });
            }
            list.set_selection(0, true);
            *shown.borrow_mut() = items.into_iter().map(|(e, _)| e).collect();
        }
    };
    fill();
    {
        let fill = fill.clone();
        search.on_text_updated(move |_| fill());
    }
    {
        let shown = shown.clone();
        search.on_char_hook(move |event| {
            event.skip(false);
            if let WindowEventData::Keyboard(key) = &event {
                match key.get_key_code() {
                    Some(WXK_RETURN | WXK_NUMPAD_ENTER) => {
                        let n = shown.borrow().len();
                        if n > 0 {
                            list.set_focus();
                            list.set_selection(0, true);
                            speech::say_after(&format!("{} found.", count(n, "emoji", "emojis")));
                        } else {
                            speech::say("No emojis found.");
                        }
                        return;
                    }
                    Some(WXK_DOWN) if !shown.borrow().is_empty() => {
                        list.set_focus();
                        list.set_selection(0, true);
                        return;
                    }
                    _ => {}
                }
            }
            event.skip(true);
        });
    }
    list.on_char_hook(move |event| {
        event.skip(false);
        if let WindowEventData::Keyboard(key) = &event
            && matches!(key.get_key_code(), Some(WXK_RETURN | WXK_NUMPAD_ENTER))
        {
            dialog.end_modal(ID_OK);
            return;
        }
        event.skip(true);
    });
    list.on_item_double_clicked(move |_| dialog.end_modal(ID_OK));
    search.set_focus();
    let chosen = loop {
        if dialog.show_modal() != ID_OK {
            break None;
        }
        match list.get_selection().and_then(|i| shown.borrow().get(i as usize).cloned()) {
            Some(e) => break Some(e),
            None => {
                speech::say("Choose an emoji first, or Cancel.");
                search.set_focus();
            }
        }
    };
    dialog.destroy();
    chosen
}

/// Asks for an emoji and puts it into a text box where the cursor was. The focus goes straight back there.
pub fn insert_into(parent: &dyn WxWidget, text_box: &TextCtrl) {
    let (from, to) = text_box.get_selection();
    let chosen = choose(parent);
    text_box.set_focus();
    let Some(chosen) = chosen else { return };
    RECENT.with(|r| emoji::used(&mut r.borrow_mut(), &chosen));
    text_box.set_selection(from, to);
    text_box.write_text(&chosen);
    let name = emoji::find(&chosen).map_or("Emoji", |e| e.name.as_str());
    speech::say(&format!("{name} inserted."));
}
