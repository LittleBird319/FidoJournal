//! Looking up what the user asked Fido to: on Wikipedia, then the sites they added. Runs on a
//! worker thread; every look-up runs at once, and Fido waits for them no longer than a minute.

use std::{sync::mpsc, time::Duration};

use fido_core::lookup::{self, Lookup, SiteRule};

use crate::net;

pub fn wikipedia(question: &str) -> Lookup {
    let mut l = Lookup { question: question.into(), ..Lookup::default() };
    let words = lookup::search_words(question);
    if words.is_empty() {
        return l;
    }
    match net::get(&lookup::wikipedia_search_url(&words)) {
        Ok(json) => {
            if let Some(title) = lookup::first_title(&json)
                && let Ok(summary) = net::get(&lookup::wikipedia_summary_url(&title))
            {
                lookup::fill_summary(&mut l, &title, &summary);
            }
        }
        Err(e) => l.problem = Some(format!("Wikipedia couldn't be reached ({e})")),
    }
    l
}

pub fn site(question: &str, site: &str) -> Lookup {
    let mut l = Lookup { question: question.into(), site: Some(site.into()), ..Lookup::default() };
    let words = lookup::site_search_words(question, site);
    if words.is_empty() {
        return l;
    }
    let mut why = None;
    let mut link = None;
    for url in [lookup::duckduckgo_url(site, &words), lookup::bing_url(site, &words)] {
        match net::get_page(&url) {
            Ok(html) => {
                link = lookup::first_result_link(&html, site);
                if link.is_some() {
                    break;
                }
            }
            Err(e) => why = Some(e),
        }
    }
    let Some(link) = link else {
        l.problem = Some(match why {
            Some(e) => format!("searching for it failed because {e}"),
            None => format!("the search found nothing on {site}"),
        });
        return l;
    };
    match net::get_page(&link) {
        Ok(html) => {
            let text = lookup::page_text(&html);
            if text.chars().count() < 40 {
                l.problem = Some("the page had no readable text".into());
            } else {
                l.title = Some(lookup::title_of(&html).unwrap_or_else(|| site.to_owned()));
                l.extract = Some(text);
                l.url = Some(link);
            }
        }
        Err(e) => l.problem = Some(e),
    }
    l
}

pub fn bible(question: &str, rule: &SiteRule) -> Lookup {
    let mut l = Lookup { question: question.into(), site: Some(rule.name()), ..Lookup::default() };
    let version = rule.version.clone().unwrap_or_else(|| "ERV".into());
    let Some(url) = lookup::bible_url(question, &version) else { return l };
    match net::get_page(&url) {
        Ok(html) => {
            let text = lookup::bible_text(&html);
            if text.chars().count() < 20 {
                l.problem = Some("the page came back, but Fido couldn't find any verse text on it".into());
            } else {
                l.title = Some(lookup::title_of(&html).or_else(|| lookup::bible_ref(question)).unwrap_or_else(|| "Bible Gateway".into()));
                l.extract = Some(text);
                l.url = Some(url);
            }
        }
        Err(e) => l.problem = Some(e),
    }
    l
}

/// Reads a page the user linked, so Fido can talk about it. YouTube says a video's title and channel directly.
pub fn link(link: &str) -> Lookup {
    let address = fido_core::connect::link_address(link);
    let mut l = Lookup { question: address.clone(), site: Some(lookup::site_of(&address)), url: Some(address.clone()), linked: true, ..Lookup::default() };
    if let Some(info) = lookup::youtube_info_url(&address)
        && let Ok(json) = net::get(&info)
        && lookup::fill_youtube(&mut l, &json)
    {
        return l;
    }
    match net::get_page(&address) {
        Ok(html) => lookup::fill_linked(&mut l, &html),
        Err(e) => l.problem = Some(e),
    }
    l
}

/// Every look-up for these questions, at once. `ask_text` is what the user wrote, which may name a site.
pub fn run(questions: &[String], ask_text: &str, sites: &[SiteRule]) -> Vec<Lookup> {
    let (tx, rx) = mpsc::channel();
    let mut jobs = 0;
    for q in questions {
        let named: Vec<SiteRule> = sites.iter().filter(|s| lookup::wants(ask_text, s)).cloned().collect();
        let mut spawn = |f: Box<dyn FnOnce() -> Lookup + Send>| {
            let tx = tx.clone();
            jobs += 1;
            std::thread::spawn(move || drop(tx.send(f())));
        };
        if named.is_empty() {
            // None named: Wikipedia, then the sites the user added.
            let q2 = q.clone();
            spawn(Box::new(move || wikipedia(&q2)));
        }
        for s in if named.is_empty() { sites.to_vec() } else { named } {
            let q2 = q.clone();
            spawn(Box::new(move || if s.is_bible() { bible(&q2, &s) } else { site(&q2, &s.host) }));
        }
    }
    drop(tx);
    let until = std::time::Instant::now() + Duration::from_secs(60);
    let mut found = Vec::new();
    while found.len() < jobs {
        let left = until.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok(l) => found.push(l),
            Err(_) => break,
        }
    }
    if found.len() < jobs
        && let Some(q) = questions.first()
    {
        found.push(Lookup { question: q.clone(), problem: Some("it took too long".into()), ..Lookup::default() });
    }
    // Leave out searches that found nothing, when something was found.
    if found.iter().any(|l| l.extract.is_some()) {
        found.retain(|l| l.extract.is_some());
    }
    found
}
