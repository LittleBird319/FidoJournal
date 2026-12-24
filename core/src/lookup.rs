//! Looking things up when the user asks Fido to: Wikipedia, the sites they added in Settings, and
//! Bible Gateway versions. Only the question's words are sent. This part reads what comes back;
//! the app does the fetching.

use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};

fn ci(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).build().expect("valid")
}
fn ci_dot(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).dot_matches_new_line(true).build().expect("valid")
}

#[derive(Clone, Debug, Default)]
pub struct Lookup {
    pub question: String,
    pub title: Option<String>,
    pub extract: Option<String>,
    pub url: Option<String>,
    /// None means Wikipedia.
    pub site: Option<String>,
    pub problem: Option<String>,
    /// A page the user linked in the entry, read so Fido can talk about it (not a question to answer).
    pub linked: bool,
}

const SMALL: [&str; 23] = ["why", "how", "what", "who", "does", "did", "is", "are", "can", "the", "a", "an", "do", "if", "whether", "of", "to", "in", "on", "my", "me", "i", "about"];

/// Words to search with: the question without its little words.
pub fn search_words(question: &str) -> String {
    static W: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}']+").expect("valid"));
    let lower = question.to_lowercase();
    W.find_iter(&lower)
        .map(|m| m.as_str())
        .filter(|w| !SMALL.contains(w) && !crate::thoughts::is_stop_word(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Percent-encodes text for a web address.
pub fn escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Turns &amp;, &#39; and the like back into characters.
pub fn html_decode(s: &str) -> String {
    static ENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);").expect("valid"));
    ENT.replace_all(s, |c: &regex::Captures| {
        let e = &c[1];
        let ch = if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
            u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
        } else if let Some(d) = e.strip_prefix('#') {
            d.parse().ok().and_then(char::from_u32)
        } else {
            match e {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                "rsquo" | "lsquo" => Some('\''),
                "rdquo" | "ldquo" => Some('"'),
                "mdash" => Some('\u{2014}'),
                "ndash" => Some('\u{2013}'),
                "hellip" => Some('\u{2026}'),
                _ => None,
            }
        };
        ch.map_or_else(|| c[0].to_owned(), String::from)
    })
    .into_owned()
}

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("valid"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));

fn plain(html: &str) -> String {
    SPACES.replace_all(&html_decode(&TAG.replace_all(html, " ")), " ").trim().to_owned()
}

fn cut(s: String, max: usize) -> String {
    if s.chars().count() > max { s.chars().take(max).collect() } else { s }
}

// ---- Wikipedia ----

pub fn wikipedia_search_url(words: &str) -> String {
    format!("https://en.wikipedia.org/w/api.php?action=query&list=search&format=json&srlimit=3&srsearch={}", escape(words))
}

pub fn wikipedia_summary_url(title: &str) -> String {
    format!("https://en.wikipedia.org/api/rest_v1/page/summary/{}", escape(&title.replace(' ', "_")))
}

pub fn first_title(search_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(search_json).ok()?;
    v["query"]["search"][0]["title"].as_str().map(str::to_owned)
}

pub fn fill_summary(l: &mut Lookup, title: &str, summary_json: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(summary_json) else { return };
    let extract = v["extract"].as_str().unwrap_or("").trim();
    if extract.is_empty() || v["type"].as_str() == Some("disambiguation") {
        return;
    }
    l.title = Some(v["title"].as_str().unwrap_or(title).to_owned());
    l.extract = Some(extract.to_owned());
    l.url = Some(
        v["content_urls"]["desktop"]["page"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("https://en.wikipedia.org/wiki/{}", escape(&title.replace(' ', "_")))),
    );
}

// ---- the user's own sites ----

/// A line from Settings as a plain site name: "https://www.AllRecipes.com/recipes" becomes "allrecipes.com".
pub fn normalize_site(line: &str) -> String {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]+://").expect("valid"));
    static OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9-]+(\.[a-z0-9-]+)+$").expect("valid"));
    let t = line.trim().to_lowercase();
    let t = SCHEME.replace(&t, "");
    let t = t.strip_prefix("www.").unwrap_or(&t);
    let t = t.split(['/', '?', '#', ' ']).next().unwrap_or("");
    if OK.is_match(t) { t.to_owned() } else { String::new() }
}

fn site_word(site: &str) -> &str {
    site.split('.').next().unwrap_or(site)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteRule {
    pub host: String,
    /// Set for a Bible Gateway version page (ERV, NIV...).
    pub version: Option<String>,
}

impl SiteRule {
    pub fn is_bible(&self) -> bool {
        self.version.is_some()
    }
    pub fn name(&self) -> String {
        match &self.version {
            Some(v) => format!("Bible Gateway ({v})"),
            None => self.host.clone(),
        }
    }
}

pub fn parse_site(line: &str) -> Option<SiteRule> {
    let host = normalize_site(line);
    if host.is_empty() {
        return None;
    }
    let mut version = None;
    if host == "biblegateway.com" {
        static PAGE: LazyLock<Regex> = LazyLock::new(|| ci(r"/versions/[^/]*?-([A-Za-z0-9]+)-Bible"));
        static PARAM: LazyLock<Regex> = LazyLock::new(|| ci(r"[?&]version=([A-Za-z0-9]+)"));
        // Plain "biblegateway.com" reads the Easy-to-Read Version, never a search that might land on another.
        version = Some(PAGE.captures(line).or_else(|| PARAM.captures(line)).map_or_else(|| "ERV".to_owned(), |c| c[1].to_uppercase()));
    }
    Some(SiteRule { host, version })
}

pub fn parse_sites(lines: &[String]) -> Vec<SiteRule> {
    let mut list: Vec<SiteRule> = Vec::new();
    for l in lines {
        if let Some(r) = parse_site(l)
            && !list.contains(&r)
        {
            list.push(r);
        }
    }
    list
}

pub fn names_site(question: &str, site: &str) -> bool {
    let q = question.to_lowercase();
    q.contains(site) || ci(&format!(r"\b{}\b", regex::escape(site_word(site)))).is_match(&q)
}

/// The words to search one site with: the question without its little words or the site's name.
pub fn site_search_words(question: &str, site: &str) -> String {
    let words = search_words(question);
    let words = ci(&format!(r"\b({}|{})\b", regex::escape(site_word(site)), regex::escape(site))).replace_all(&words, " ");
    SPACES.replace_all(&words, " ").trim().to_owned()
}

pub fn duckduckgo_url(site: &str, words: &str) -> String {
    format!("https://html.duckduckgo.com/html/?q={}", escape(&format!("site:{site} {words}")))
}

pub fn bing_url(site: &str, words: &str) -> String {
    format!("https://www.bing.com/search?q={}", escape(&format!("site:{site} {words}")))
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?.split(':').next()?.to_lowercase();
    Some(host)
}

/// The first result on a search engine's page (DuckDuckGo's or Bing's) that belongs to the site.
pub fn first_result_link(html: &str, site: &str) -> Option<String> {
    static DDG: LazyLock<Regex> = LazyLock::new(|| ci(r#"<a\b[^>]*class="[^"]*result__a[^"]*"[^>]*>"#));
    static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="([^"]+)""#).expect("valid"));
    static UDDG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&]uddg=([^&]+)").expect("valid"));
    static BING: LazyLock<Regex> = LazyLock::new(|| ci_dot(r#"<li class="b_algo"[^>]*>.*?<a[^>]+href="(https?://[^"]+)""#));
    let mut found = Vec::new();
    for m in DDG.find_iter(html) {
        let Some(h) = HREF.captures(m.as_str()) else { continue };
        let href = html_decode(&h[1]);
        found.push(UDDG.captures(&href).map_or(href.clone(), |u| unescape(&u[1])));
    }
    for c in BING.captures_iter(html) {
        found.push(html_decode(&c[1]));
    }
    found.into_iter().find(|f| host_of(f).is_some_and(|h| h == site || h.ends_with(&format!(".{site}"))))
}

pub fn title_of(html: &str) -> Option<String> {
    static T: LazyLock<Regex> = LazyLock::new(|| ci_dot(r"<title[^>]*>(.*?)</title>"));
    T.captures(html).map(|c| plain(&c[1])).filter(|t| !t.is_empty())
}

/// A page's own short description (og:description or the description meta tag).
pub fn description_of(html: &str) -> Option<String> {
    static D: LazyLock<Regex> = LazyLock::new(|| {
        ci_dot(r#"<meta\b[^>]*(?:property|name)\s*=\s*["'](?:og:description|description|twitter:description)["'][^>]*?content\s*=\s*["']([^"']*)["']|<meta\b[^>]*content\s*=\s*["']([^"']*)["'][^>]*(?:property|name)\s*=\s*["'](?:og:description|description)["']"#)
    });
    D.captures_iter(html).filter_map(|c| c.get(1).or_else(|| c.get(2)).map(|m| plain(m.as_str()))).find(|d| d.chars().count() >= 10)
}

/// The site's name for a link, like youtube.com.
pub fn site_of(link: &str) -> String {
    host_of(link).map(|h| h.trim_start_matches("www.").trim_start_matches("m.").to_owned()).unwrap_or_else(|| "the web".into())
}

/// For a YouTube link, the address that tells a video's title and channel without the page itself.
pub fn youtube_info_url(link: &str) -> Option<String> {
    let site = site_of(link);
    (site == "youtube.com" || site == "youtu.be" || site == "music.youtube.com").then(|| format!("https://www.youtube.com/oembed?format=json&url={}", escape(link)))
}

/// Fills a linked page's look-up from its HTML: its title, and its words or, failing that, its description.
pub fn fill_linked(l: &mut Lookup, html: &str) {
    let title = title_of(html);
    let text = page_text(html);
    let text = if text.chars().count() >= 80 { Some(text) } else { description_of(html).or_else(|| (text.chars().count() >= 20).then_some(text)) };
    match (title, text) {
        (None, None) => l.problem = Some("the page had nothing Fido could read".into()),
        (t, x) => {
            l.title = t.clone();
            l.extract = Some(x.unwrap_or_else(|| format!("The page's title is {}.", t.unwrap_or_default())));
        }
    }
}

/// Fills a YouTube link's look-up from YouTube's video information.
pub fn fill_youtube(l: &mut Lookup, json: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return false };
    let Some(title) = v["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) else { return false };
    let channel = v["author_name"].as_str().map(str::trim).filter(|t| !t.is_empty());
    l.title = Some(title.to_owned());
    l.extract = Some(match channel {
        Some(c) => format!("A YouTube video called \"{title}\", from the channel {c}."),
        None => format!("A YouTube video called \"{title}\"."),
    });
    true
}

/// The readable words on a web page.
pub fn page_text(html: &str) -> String {
    static JUNK: LazyLock<Regex> = LazyLock::new(|| ci_dot(r"<(script|style|nav|header|footer|svg|noscript|form|aside)\b.*?</(script|style|nav|header|footer|svg|noscript|form|aside)>"));
    static PARA: LazyLock<Regex> = LazyLock::new(|| ci_dot(r"<(?:p|li)\b[^>]*>(.*?)</(?:p|li)>"));
    let body = JUNK.replace_all(html, " ");
    let paras: Vec<String> = PARA.captures_iter(&body).map(|c| plain(&c[1])).filter(|x| x.chars().count() >= 40).collect();
    let text = if paras.is_empty() { plain(&body) } else { paras.join(" ") };
    cut(text, 1500)
}

// ---- Bible Gateway ----

const BOOKS: &str = r"(?:[1-3]|I{1,3}|First|Second|Third)\s*(?:Samuel|Kings|Chronicles|Corinthians|Thessalonians|Timothy|Peter|John)|Song of (?:Solomon|Songs)|Genesis|Exodus|Leviticus|Numbers|Deuteronomy|Joshua|Judges|Ruth|Ezra|Nehemiah|Esther|Job|Psalms?|Proverbs|Ecclesiastes|Isaiah|Jeremiah|Lamentations|Ezekiel|Daniel|Hosea|Joel|Amos|Obadiah|Jonah|Micah|Nahum|Habakkuk|Zephaniah|Haggai|Zechariah|Malachi|Matthew|Mark|Luke|John|Acts|Romans|Galatians|Ephesians|Philippians|Colossians|Titus|Philemon|Hebrews|James|Jude|Revelation";

/// A Bible reference in the question ("John 3:16", "Psalm 23", "John chapter 3 verse 16").
pub fn bible_ref(question: &str) -> Option<String> {
    static CV: LazyLock<Regex> = LazyLock::new(|| ci(r"chapter\s+(\d+)\s*,?\s*verses?\s+(\d+)"));
    static C: LazyLock<Regex> = LazyLock::new(|| ci(r"chapter\s+(\d+)"));
    static REF: LazyLock<Regex> = LazyLock::new(|| {
        ci(&format!(r"\b(?P<book>{BOOKS})\s+(?P<ch>\d{{1,3}})(?:\s*:\s*(?P<v>\d{{1,3}})(?:\s*[-\u{{2013}}]\s*(?P<v2>\d{{1,3}}))?)?\b"))
    });
    let q = CV.replace_all(question, "$1:$2");
    let q = C.replace_all(&q, "$1");
    let m = REF.captures(&q)?;
    let mut r = format!("{} {}", SPACES.replace_all(&m["book"], " "), &m["ch"]);
    if let Some(v) = m.name("v") {
        r.push(':');
        r.push_str(v.as_str());
        if let Some(v2) = m.name("v2") {
            r.push('-');
            r.push_str(v2.as_str());
        }
    }
    Some(r)
}

pub fn bible_url(question: &str, version: &str) -> Option<String> {
    if let Some(r) = bible_ref(question) {
        return Some(format!("https://www.biblegateway.com/passage/?search={}&version={version}", escape(&r)));
    }
    let words = search_words(question);
    let words = ci(&format!(r"\b(bible|gateway|biblegateway|{}|version|verse|verses|scripture|passage|say|says|said)\b", regex::escape(&version.to_lowercase())))
        .replace_all(&words, " ");
    let words = SPACES.replace_all(&words, " ").trim().to_owned();
    (!words.is_empty()).then(|| format!("https://www.biblegateway.com/quicksearch/?quicksearch={}&version={version}&searchtype=all", escape(&words)))
}

/// The words of a Bible Gateway page: a passage, or the first few search results.
pub fn bible_text(html: &str) -> String {
    let lower = html.to_lowercase();
    let Some(at) = lower.find("passage-text").or_else(|| lower.find("bible-item-text")) else { return String::new() };
    let mut end_at = (at + 60000).min(html.len());
    while !html.is_char_boundary(end_at) {
        end_at -= 1;
    }
    let h = &html[at..end_at];
    static SCRIPT: LazyLock<Regex> = LazyLock::new(|| ci_dot(r"<(?:script|style)\b.*?</(?:script|style)>"));
    static SUP: LazyLock<Regex> = LazyLock::new(|| ci_dot(r"<sup\b[^>]*>.*?</sup>"));
    let h = SCRIPT.replace_all(h, " ");
    let h = SUP.replace_all(&h, " ").into_owned();
    let hl = h.to_lowercase();
    let part = if let Some(i) = hl.find("passage-text") {
        let mut part = &h[i..];
        let pl = part.to_lowercase();
        let end = ["full-chap-link", "passage-other-trans", "passage-resources", "footnotes", "publisher-info", "read full chapter"]
            .iter()
            .filter_map(|s| pl.find(s).filter(|&k| k > 0))
            .min();
        if let Some(e) = end {
            part = &part[..e];
        }
        static OPEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*$").expect("valid"));
        OPEN.replace(part, "").into_owned()
    } else {
        static ITEM: LazyLock<Regex> = LazyLock::new(|| ci_dot(r"bible-item-text[^>]*>(.*?)</div>"));
        ITEM.captures_iter(&h).take(3).map(|c| c[1].to_owned()).collect::<Vec<_>>().join(" ")
    };
    if part.is_empty() {
        return String::new();
    }
    let text = plain(&part);
    static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[a-z]\]").expect("valid"));
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[^>]*?>\s*").expect("valid"));
    static FULL: LazyLock<Regex> = LazyLock::new(|| ci("Read full chapter"));
    static ALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[1-3]?\s?[A-Za-z ]+\d+(?::\d+(?:-\d+)?)? in all English translations").expect("valid"));
    let text = NOTE.replace_all(&text, "");
    let text = LEAD.replace(&text, "");
    let text = FULL.replace_all(&text, "");
    let text = ALL.replace_all(&text, "");
    cut(SPACES.replace_all(&text, " ").trim().to_owned(), 1500)
}

/// True when the question is for this site: it names it, or holds a verse and the site is a Bible.
pub fn wants(question: &str, rule: &SiteRule) -> bool {
    if names_site(question, &rule.host) || question.to_lowercase().replace(' ', "").contains(site_word(&rule.host)) {
        return true;
    }
    // A verse, not just "John 3" (which might be John, three times).
    rule.is_bible() && bible_ref(question).is_some_and(|r| r.contains(':'))
}

/// When every lookup was for a Bible verse, Fido reads it out as it is: no brain needed.
pub fn direct_answer(lookups: &[Lookup]) -> Option<crate::model::FidoNote> {
    if lookups.is_empty()
        || !lookups.iter().all(|l| l.site.as_deref().is_some_and(|s| s.starts_with("Bible Gateway")) && bible_ref(&l.question).is_some())
    {
        return None;
    }
    let mut note = crate::model::FidoNote::default();
    let mut parts = Vec::new();
    for l in lookups {
        let reference = bible_ref(&l.question).unwrap_or_default();
        let site = l.site.clone().unwrap_or_default();
        let version = site.split_once('(').map_or("", |(_, v)| v.trim_end_matches(')')).to_owned();
        match &l.extract {
            Some(x) => {
                parts.push(format!(
                    "{reference} in the {version}: {x}{}",
                    if x.chars().count() >= 1500 { " That's the start of it; the link has the rest." } else { "" }
                ));
                if let Some(u) = &l.url {
                    note.sources.push(format!("{site}, {reference}: {u}"));
                }
            }
            None => parts.push(format!(
                "I couldn't get {reference} from Bible Gateway ({version}){}",
                l.problem.as_ref().map_or_else(|| ".".to_owned(), |p| format!(": {p}."))
            )),
        }
    }
    note.text = parts.join(" ");
    Some(note)
}

/// Where the sources go on Fido's note: "Wikipedia, Dog: https://...".
pub fn sources(lookups: &[Lookup]) -> Vec<String> {
    lookups
        .iter()
        .filter(|l| !l.linked)
        .filter_map(|l| {
            let url = l.url.as_ref()?;
            Some(format!("{}, {}: {url}", l.site.as_deref().unwrap_or("Wikipedia"), l.title.as_deref().unwrap_or("")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_pages() {
        let mut l = Lookup::default();
        fill_linked(&mut l, r#"<html><head><title>Best Dog Beds of 2026</title><meta name="description" content="We tested twenty dog beds for comfort."></head><body><div>Buy</div></body></html>"#);
        assert_eq!(l.title.as_deref(), Some("Best Dog Beds of 2026"));
        assert_eq!(l.extract.as_deref(), Some("We tested twenty dog beds for comfort."));
        assert!(youtube_info_url("https://youtu.be/abc").is_some() && youtube_info_url("https://www.amazon.com/x").is_none());
        let mut y = Lookup::default();
        assert!(fill_youtube(&mut y, r#"{"title":"Puppy learns stairs","author_name":"Dog Tales"}"#));
        assert_eq!(y.extract.as_deref(), Some("A YouTube video called \"Puppy learns stairs\", from the channel Dog Tales."));
        assert_eq!(site_of("https://www.amazon.com/dp/1"), "amazon.com");
    }

    #[test]
    fn sites_and_verses() {
        assert_eq!(normalize_site("https://www.AllRecipes.com/recipes"), "allrecipes.com");
        let r = parse_site("https://www.biblegateway.com/versions/New-International-Version-NIV-Bible/").unwrap();
        assert_eq!(r.version.as_deref(), Some("NIV"));
        assert_eq!(parse_site("biblegateway.com").unwrap().version.as_deref(), Some("ERV"));
        assert_eq!(bible_ref("Fido, look up John chapter 3 verse 16").as_deref(), Some("John 3:16"));
        assert_eq!(bible_ref("what does 1 Corinthians 13:4-7 say").as_deref(), Some("1 Corinthians 13:4-7"));
        assert!(wants("look up John 3:16", &r));
        assert!(!wants("look up dogs", &r));
        assert_eq!(search_words("why do dogs dream?"), "dogs dream");
    }

    #[test]
    fn reads_pages() {
        let ddg = r#"<a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.allrecipes.com%2Frecipe%2F1%2Fpie%2F&amp;rut=x">Pie</a>"#;
        assert_eq!(first_result_link(ddg, "allrecipes.com").as_deref(), Some("https://www.allrecipes.com/recipe/1/pie/"));
        let page = "<html><title>Pie &amp; More</title><script>x</script><p>Apple pie is a pie with apples baked inside a crust, often served warm.</p></html>";
        assert_eq!(title_of(page).as_deref(), Some("Pie & More"));
        assert!(page_text(page).starts_with("Apple pie"));
        let bible = r#"<div class="passage-text"><p><sup class="versenum">16 </sup>For God so loved the world.<sup>[a]</sup></p><a class="full-chap-link">Read full chapter</a>"#;
        assert_eq!(bible_text(bible), "For God so loved the world.");
        let mut l = Lookup::default();
        fill_summary(&mut l, "Dog", r#"{"type":"standard","title":"Dog","extract":"The dog is a domesticated canine.","content_urls":{"desktop":{"page":"https://en.wikipedia.org/wiki/Dog"}}}"#);
        assert_eq!(l.extract.as_deref(), Some("The dog is a domesticated canine."));
        assert_eq!(first_title(r#"{"query":{"search":[{"title":"Dream"}]}}"#).as_deref(), Some("Dream"));
    }
}
