//! `Fido.exe /keytest reminders|calendar`: opens only that window, over a bare main window, so the
//! build machine can press keys in it (as a person would) and check which window comes up each time.
//! Used to catch windows that open again by themselves after OK, Save, Cancel or Escape.

use std::rc::Rc;

use wxdragon::{prelude::*, timer::Timer};

use crate::{calendar, speech};

pub fn run(which: String) {
    let frame = Frame::builder().with_title("Fido key test").with_size(Size::new(420, 300)).build();
    let panel = Panel::builder(&frame).build();
    let list = ListBox::builder(&panel).with_size(Size::new(380, 240)).build();
    list.append("The main window");
    frame.show(true);
    list.set_focus();
    speech::init(|_| {});
    let settings = fido_core::storage::load_settings();
    let (cal, _) = calendar::Calendar::new(&settings);
    let cal = Rc::new(cal);
    let timer = Rc::new(Timer::new(&panel));
    let t2 = timer.clone();
    timer.on_tick(move |_| {
        let _keep = &t2;
        match which.as_str() {
            "calendar" => {
                calendar::calendar_window(&frame, &cal, &|_| false);
            }
            _ => calendar::reminders_window(&frame, &cal),
        }
        list.set_focus();
    });
    timer.start(1500, true);
    std::mem::forget(timer);
}
