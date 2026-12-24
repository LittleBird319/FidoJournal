//! The Settings window, in tabs. Settings for parts of Fido that aren't in this preview yet are
//! still shown and kept, so nothing set in the C# Fido is lost.

use std::{cell::RefCell, rc::Rc};

use chrono::NaiveDate;
use fido_core::{datetext, storage::AppSettings};
use wx_utils::{form::Form};
use wxdragon::prelude::*;

use crate::{dialogs, speech};

const FILLERS: [&str; 9] = ["um", "umm", "uh", "uhh", "er", "erm", "hmm", "mm", "ah"];
const SPEECH_MODELS: [(&str, &str); 2] =
    [("base.en", "Faster: faster, a little rougher. About 142 MB."), ("small.en", "More accurate: slower, more accurate. About 466 MB.")];
const BRAINS: [(&str, &str); 3] = [
    ("auto", "Automatic: Fido picks Quicker or Smarter for each job."),
    ("qwen2.5-3b", "Quicker: quicker replies, simpler thinking. About 1.9 GB."),
    ("qwen2.5-7b", "Smarter: smarter opinions, slower replies (maybe half a minute). About 4.7 GB."),
];

/// What the user chose for the password.
pub enum PasswordChange {
    None,
    Remove,
    Set(String),
}

fn time_text(minutes: i32) -> String {
    let m = minutes.clamp(0, 1439) as u32;
    let t = NaiveDate::from_ymd_opt(2000, 1, 1).and_then(|d| d.and_hms_opt(m / 60, m % 60, 0)).expect("valid");
    datetext::time(t)
}

fn minutes_of(text: &str) -> Option<i32> {
    use chrono::Timelike;
    datetext::try_time(text).map(|t| (t.hour() * 60 + t.minute()) as i32)
}

fn lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n").split('\n').map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// Shows Settings. Returns true when the user chose OK (the settings are then changed), with any password change.
pub fn show(parent: &dyn WxWidget, s: &mut AppSettings, has_password: bool) -> Option<PasswordChange> {
    let dialog = Dialog::builder(parent, "Settings").build();
    let outer = BoxSizer::builder(Orientation::Vertical).build();
    let tabs = Notebook::builder(&dialog).build();
    outer.add(&tabs, 1, SizerFlag::Expand | SizerFlag::All, 10);

    let page = |title: &str| {
        let panel = Panel::builder(&tabs).build();
        let form = Form::new(panel);
        tabs.add_page(&panel, title, false, None);
        (panel, form)
    };
    let text = |form: &Form<Panel>, label: &str, value: &str| form.labeled(label, |p| TextCtrl::builder(p).with_value(value).build());
    let multi = |form: &Form<Panel>, label: &str, value: &str| {
        form.labeled_above(label, true, |p| {
            TextCtrl::builder(p).with_value(value).with_style(TextCtrlStyle::MultiLine).with_size(Size::new(560, 80)).build()
        })
    };
    let check = |form: &Form<Panel>, label: &str, on: bool| {
        let c = form.check_box(label);
        c.set_value(on);
        c
    };
    let note = |form: &Form<Panel>, words: &str| {
        form.add(|p| StaticText::builder(p).with_label(words).build());
    };
    let choice = |form: &Form<Panel>, label: &str, items: &[String], selected: usize| {
        let c = form.labeled(label, |p| Choice::builder(p).build());
        for i in items {
            c.append(i);
        }
        c.set_selection(selected.min(items.len().saturating_sub(1)) as u32);
        c
    };

    // General
    let (general_panel, general) = page("General");
    let default_time = text(&general, "&Time for imported entries that have none:", &time_text(s.default_import_minutes));
    let updates = check(&general, "Check for &updates when Fido opens", s.check_updates_at_start);
    let music = check(&general, "&Look for music playing when I start a new entry", !s.music_auto_off);
    let sounds = check(&general, "Play Fido's &sounds", !s.sounds_off);
    let say_as = multi(&general, "Words Fido should &say differently, one per line, like Siobhan = Shivawn:", &s.say_as.join("\r\n"));
    let to_tray = check(&general, "Closing the window keeps Fido running in the &notification area for reminders", !s.close_to_tray_off);
    let ask_password = check(&general, "Ask for the journal's &password when Fido is opened from the notification area", !s.tray_opens_without_password);
    let starts = crate::winsys::starts_with_windows(crate::STARTUP_NAME);
    let start_windows = check(&general, "Start this Fido (the Rust preview) when &Windows starts. It opens its window, ready for the password", starts);

    // Recording
    let (rec_panel, rec) = page("Recording");
    let keep_recordings = check(&rec, "&Keep recordings with their entries", !s.discard_recordings);
    let fillers = check(&rec, "&Remove filler words (um, uh) from recordings", !s.keep_fillers);
    let filler_text = if s.filler_words.is_empty() { FILLERS.join(", ") } else { s.filler_words.join(", ") };
    let filler_words = text(&rec, "Filler &words, separated by commas:", &filler_text);
    let model_names: Vec<String> = SPEECH_MODELS.iter().map(|(_, n)| (*n).to_owned()).collect();
    let current_model = SPEECH_MODELS.iter().position(|(id, _)| Some(*id) == s.speech_model.as_deref()).unwrap_or(0);
    let model = choice(&rec, "Speech &model:", &model_names, current_model);

    // Reminders
    let (remind_panel, remind) = page("Reminders");
    let morning = text(&remind, "&Morning reminders come at:", &time_text(s.morning_minutes));
    let nag = text(&remind, "Repeat an unanswered reminder every this many minu&tes:", &s.nag_minutes.to_string());
    let events = check(&remind, "Offer to add &plans I write about to the calendar", !s.events_from_entries_off);
    note(&remind, "Reminders show even while the journal is locked, as long as Fido is running (also in the notification area).");

    // Weather
    let (wx_panel, wx) = page("Weather");
    let celsius = check(&wx, "Use &Celsius", s.celsius);
    let weather_auto = check(&wx, "Add the weather to &every new entry (otherwise, only when you press Alt+N)", s.weather_auto);
    let town = text(&wx, "&Town (and state, if you like):", s.weather_place.as_deref().unwrap_or(""));
    let find_town = wx.add(|p| Button::builder(p).with_label("&Find the town").build());
    let town_now = wx.add(|p| {
        StaticText::builder(p)
            .with_label(&match s.weather_place.as_deref().filter(|p| !p.is_empty()) {
                Some(place) => format!("Weather for: {place}."),
                None => "Weather is off: no town chosen.".to_owned(),
            })
            .build()
    });
    note(&wx, "Only the town's position is sent to Open-Meteo, never anything from your journal. To turn the weather off, empty the town box.");
    let picked: Rc<RefCell<Option<fido_core::weather::Place>>> = Rc::new(RefCell::new(None));
    {
        let picked = picked.clone();
        find_town.on_click(move |_| {
            let typed = town.get_value();
            if typed.trim().is_empty() {
                dialogs::problem(&dialog, "Type your town first.");
                town.set_focus();
                return;
            }
            speech::say("Looking up the town.");
            let places = match crate::net::get(&fido_core::weather::places_url(&typed)) {
                Ok(json) => fido_core::weather::parse_places(&json),
                Err(e) => {
                    dialogs::problem(&dialog, &format!("Fido couldn't look up the town: {e}."));
                    return;
                }
            };
            if places.is_empty() {
                dialogs::problem(&dialog, "No town by that name was found. Try just the town's name.");
                town.set_focus();
                return;
            }
            let i = if places.len() == 1 {
                0
            } else {
                let names: Vec<String> = places.iter().take(8).map(ToString::to_string).collect();
                match dialogs::choose(&dialog, "Which town?", "Choose your &town:", &names) {
                    Some(i) => i,
                    None => return,
                }
            };
            let p = places[i].clone();
            town.set_value(&p.to_string());
            town_now.set_label(&format!("Weather for: {p}."));
            speech::say(&format!("Weather for {p}. Choose OK to keep it."));
            *picked.borrow_mut() = Some(p);
        });
    }

    // Connections
    let (con_panel, con) = page("Connections");
    let masto_bookmarks = check(&con, "Bring in my Mastodon &bookmarks", !s.mastodon_bookmarks_off);
    let masto_favorites = check(&con, "Bring in my Mastodon fa&vorites", !s.mastodon_favorites_off);
    let tg_reminders = check(&con, "Send my &reminders to Telegram too", !s.telegram_reminders_off);
    let connected = |yes: bool, what: &str| if yes { format!("{what}: connected.") } else { format!("{what}: not connected.") };
    note(&con, &connected(s.mastodon_token.as_deref().is_some_and(|t| !t.is_empty()), "Mastodon"));
    note(&con, &connected(s.telegram_token.as_deref().is_some_and(|t| !t.is_empty()), "Telegram"));
    note(&con, &connected(s.email_address.as_deref().is_some_and(|t| !t.is_empty()), "Email"));
    note(&con, "To connect or disconnect, use the Connections menu in the main window. Connections made in the other Fido work here too.");

    // Thoughts
    let (th_panel, th) = page("Fido's thoughts");
    let your_name = text(&th, "Your name, so Fido knows what to call &you:", s.your_name.as_deref().unwrap_or(""));
    let brain_names: Vec<String> = BRAINS.iter().map(|(_, n)| (*n).to_owned()).collect();
    let current_brain = BRAINS.iter().position(|(id, _)| Some(*id) == s.brain_model.as_deref()).unwrap_or(0);
    let brain = choice(&th, "Fido's &brain:", &brain_names, current_brain);
    let offer = check(&th, "Fido may &offer a thought after I save an entry", !s.thoughts_offer_off);
    let look_up = check(&th, "&Look things up on Wikipedia and my sites when I ask Fido to (only the question is sent)", !s.look_up_off);
    let sites = multi(
        &th,
        "Sites Fido can &search when you ask, one per line, like allrecipes.com or a Bible Gateway version page (up to three):",
        &s.search_sites.join("\r\n"),
    );
    let mut voices = vec!["My screen reader".to_owned()];
    voices.extend(crate::voice::names());
    let saved = s.fido_voice_name.clone().unwrap_or_default();
    if !saved.is_empty() && !voices.contains(&saved) {
        voices.push(saved.clone());
    }
    let current_voice = if saved.is_empty() { 0 } else { voices.iter().position(|v| *v == saved).unwrap_or(0) };
    let voice = choice(&th, "Fido speaks &through:", &voices, current_voice);
    let daily = check(&th, "Fido writes a summary of each &day I write in, in its own entry", s.daily_summary_on);
    let daily_time = text(&th, "Daily summary &time:", &time_text(s.daily_summary_minutes));
    note(&th, "If the computer is off or asleep at that time, Fido writes the summary the next time he's open. Days without entries are skipped.");
    let notice = th.add(|p| Button::builder(p).with_label("&About Fido's opinions").build());

    // Backups
    let (bk_panel, bk) = page("Backups");
    let backups = check(&bk, "Make a &backup automatically each day", !s.backups_off);
    let backup_folder = text(&bk, "Backup &folder (empty: a Backups folder beside the journal):", s.backup_folder.as_deref().unwrap_or(""));
    let browse = bk.add(|p| Button::builder(p).with_label("B&rowse for a backup folder...").build());
    let kept = bk.labeled("How many backups to &keep:", |p| SpinCtrl::builder(p).build());
    kept.set_range(1, 500);
    kept.set_value(s.backups_kept.clamp(1, 500));

    // Password
    let (pw_panel, pw) = page("Password");
    note(
        &pw,
        if has_password {
            "Your journal has a password. It's locked so that only someone with the password can read it."
        } else {
            "Your journal has no password. Anyone who can open your files could read it."
        },
    );
    let set_pw = pw.add(|p| Button::builder(p).with_label(if has_password { "&Change the password..." } else { "&Set a password..." }).build());
    let remove_pw = has_password.then(|| pw.add(|p| Button::builder(p).with_label("&Remove the password...").build()));
    note(&pw, "If you forget the password, nobody can open the journal, not even Fido. Keep it somewhere safe.");

    for (panel, form) in [
        (general_panel, &general),
        (rec_panel, &rec),
        (remind_panel, &remind),
        (wx_panel, &wx),
        (con_panel, &con),
        (th_panel, &th),
        (bk_panel, &bk),
        (pw_panel, &pw),
    ] {
        panel.set_sizer_and_fit(form.sizer(), true);
    }

    let ok = Button::builder(&dialog).with_id(ID_OK).with_label("OK").build();
    let cancel = Button::builder(&dialog).with_id(ID_CANCEL).with_label("Cancel").build();
    let buttons = StdDialogButtonSizerBuilder::new().build();
    buttons.add_button(&ok);
    buttons.add_button(&cancel);
    buttons.realize();
    outer.add_sizer(&buttons, 0, SizerFlag::Expand | SizerFlag::All, 10);
    dialog.set_escape_id(ID_CANCEL);
    dialog.set_affirmative_id(ID_OK);
    dialog.set_sizer_and_fit(outer, true);
    dialog.centre();

    let change = Rc::new(RefCell::new(PasswordChange::None));
    notice.on_click(move |_| crate::dialogs::info(&dialog, dialogs::NO_ADVICE));
    browse.on_click(move |_| {
        let d = DirDialog::builder(&dialog, "Choose a folder for backups", "").build();
        if d.show_modal() == ID_OK
            && let Some(path) = d.get_path()
        {
            backup_folder.set_value(&path);
        }
    });
    {
        let change = change.clone();
        set_pw.on_click(move |_| {
            if let Some(p) = dialogs::new_password(&dialog) {
                *change.borrow_mut() = PasswordChange::Set(p);
                speech::say("The new password is used when you choose OK.");
            }
        });
    }
    if let Some(remove_pw) = remove_pw {
        let change = change.clone();
        remove_pw.on_click(move |_| {
            if crate::dialogs::yes_no(&dialog, "Remove the password? Anyone who can open your files could then read your journal.") {
                *change.borrow_mut() = PasswordChange::Remove;
                speech::say("The password is removed when you choose OK.");
            }
        });
    }
    tabs.set_focus();

    let result = loop {
        if dialog.show_modal() != ID_OK {
            break None;
        }
        let problem = |tab: usize, field: &TextCtrl, words: &str| {
            tabs.set_selection(tab);
            dialogs::problem(&dialog, words);
            field.set_focus();
        };
        let Some(import_minutes) = minutes_of(&default_time.get_value()) else {
            problem(0, &default_time, "Fido couldn't read the time for imported entries. Try something like 12:00 PM.");
            continue;
        };
        let Some(morning_minutes) = minutes_of(&morning.get_value()) else {
            problem(2, &morning, "Fido couldn't read the time for morning reminders. Try something like 8:00 AM.");
            continue;
        };
        let Some(summary_minutes) = minutes_of(&daily_time.get_value()) else {
            problem(5, &daily_time, "Fido couldn't read the time for the daily summary. Try something like 11:00 PM.");
            continue;
        };
        let Some(nag_minutes) = nag.get_value().trim().parse::<i32>().ok().filter(|n| (1..=120).contains(n)) else {
            problem(2, &nag, "Choose a number of minutes from 1 to 120.");
            continue;
        };
        let folder = backup_folder.get_value().trim().to_owned();
        if !folder.is_empty() && std::fs::create_dir_all(&folder).is_err() {
            problem(6, &backup_folder, "Fido can't use that backup folder. Choose another, or leave it empty.");
            continue;
        }
        s.default_import_minutes = import_minutes;
        s.check_updates_at_start = updates.get_value();
        s.music_auto_off = !music.get_value();
        s.sounds_off = !sounds.get_value();
        s.say_as = lines(&say_as.get_value())
            .into_iter()
            .filter_map(|l| l.split_once('=').map(|(a, b)| format!("{}={}", a.trim(), b.trim())))
            .collect();
        s.close_to_tray_off = !to_tray.get_value();
        s.tray_opens_without_password = !ask_password.get_value();
        if start_windows.get_value() != starts {
            set_start_with_windows(&dialog, start_windows.get_value());
        }
        s.discard_recordings = !keep_recordings.get_value();
        s.keep_fillers = !fillers.get_value();
        let words: Vec<String> = filler_words.get_value().split(',').map(str::trim).filter(|w| !w.is_empty()).map(String::from).collect();
        s.filler_words = if words.iter().map(String::as_str).eq(FILLERS) { Vec::new() } else { words };
        s.speech_model = Some(SPEECH_MODELS[model.get_selection().unwrap_or(0) as usize].0.to_owned());
        s.morning_minutes = morning_minutes;
        s.nag_minutes = nag_minutes;
        s.events_from_entries_off = !events.get_value();
        s.celsius = celsius.get_value();
        s.weather_auto = weather_auto.get_value();
        if let Some(p) = picked.borrow_mut().take() {
            s.weather_place = Some(p.to_string());
            s.weather_latitude = p.latitude;
            s.weather_longitude = p.longitude;
        } else if town.get_value().trim().is_empty() {
            s.weather_place = None;
        }
        s.mastodon_bookmarks_off = !masto_bookmarks.get_value();
        s.mastodon_favorites_off = !masto_favorites.get_value();
        s.telegram_reminders_off = !tg_reminders.get_value();
        s.your_name = Some(your_name.get_value().trim().to_owned());
        s.brain_model = Some(BRAINS[brain.get_selection().unwrap_or(0) as usize].0.to_owned());
        s.auto_brain_set = true;
        s.thoughts_offer_off = !offer.get_value();
        s.look_up_off = !look_up.get_value();
        s.daily_summary_on = daily.get_value();
        s.daily_summary_minutes = summary_minutes;
        let mut site_list: Vec<String> = Vec::new();
        for l in lines(&sites.get_value()) {
            if !site_list.iter().any(|x| x.to_lowercase() == l.to_lowercase()) {
                site_list.push(l);
            }
        }
        site_list.truncate(3);
        s.search_sites = site_list;
        s.fido_voice_name = if voice.get_selection().unwrap_or(0) == 0 { None } else { voice.get_string_selection() };
        s.backups_off = !backups.get_value();
        s.backup_folder = (!folder.is_empty()).then_some(folder);
        s.backups_kept = kept.value();
        break Some(std::mem::replace(&mut *change.borrow_mut(), PasswordChange::None));
    };
    dialog.destroy();
    result
}

/// Starts this Fido with Windows, or stops it. The other Fido starting too would only be turned
/// away, so Fido offers to stop that one.
fn set_start_with_windows(parent: &dyn WxWidget, on: bool) {
    use crate::winsys;
    if !on {
        winsys::set_start_with_windows(crate::STARTUP_NAME, None);
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    winsys::set_start_with_windows(crate::STARTUP_NAME, Some(&format!("\"{}\" /startup", exe.display())));
    if winsys::starts_with_windows("Fido")
        && dialogs::yes_no(parent, "The other Fido (the C# one) also starts with Windows, and only one Fido can have your journal open. Stop the other Fido starting with Windows? You can turn it back on in its own Settings.")
    {
        winsys::set_start_with_windows("Fido", None);
    }
}
