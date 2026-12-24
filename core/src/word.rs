//! Word documents (.docx): reading a diary written in Word, and writing the journal as one
//! document per year, laid out the way Fido reads Word diaries (a date, a time, then the writing),
//! with the dates and times as headings so a screen reader can jump between them.

use std::io::{Cursor, Read, Write};

use quick_xml::{Reader, events::Event};

use crate::{
    datetext,
    model::Journal,
    office,
    view,
};

/// The paragraphs of a .docx, in order. Line breaks inside a paragraph become new lines; deleted (tracked) text is left out.
pub fn paragraphs(docx: &[u8]) -> Result<Vec<String>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(docx)).map_err(|_| "This doesn't look like a Word document.".to_owned())?;
    let mut xml = String::new();
    zip.by_name("word/document.xml").map_err(|_| "This doesn't look like a Word document.".to_owned())?.read_to_string(&mut xml).map_err(|e| e.to_string())?;
    let mut r = Reader::from_str(&xml);
    let mut list = Vec::new();
    let mut current: Option<String> = None;
    let (mut deleted, mut in_text) = (0usize, false);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"p" => current = Some(String::new()),
                b"del" => deleted += 1,
                b"t" => in_text = true,
                b"tab" => current.iter_mut().for_each(|c| c.push('\t')),
                b"br" | b"cr" => current.iter_mut().for_each(|c| c.push('\n')),
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                b"p" => list.push(String::new()),
                b"tab" => current.iter_mut().for_each(|c| c.push('\t')),
                b"br" | b"cr" => current.iter_mut().for_each(|c| c.push('\n')),
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if in_text && deleted == 0
                    && let Some(c) = current.as_mut()
                {
                    c.push_str(&t.unescape().map_err(|e| e.to_string())?);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"p" => list.extend(current.take()),
                b"del" => deleted = deleted.saturating_sub(1),
                b"t" => in_text = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => return Err("The Word document couldn't be read.".into()),
            _ => {}
        }
    }
    Ok(list)
}

/// A Word file's paragraphs, unlocking it first if it has a password.
pub fn read(file: &[u8], password: Option<&str>) -> Result<Vec<String>, office::OfficeError> {
    let docx = if office::is_locked(file) { office::unlock(file, password)? } else { file.to_vec() };
    paragraphs(&docx).map_err(office::OfficeError::Unsupported)
}

pub fn years(j: &Journal) -> Vec<i32> {
    use chrono::Datelike;
    let mut y: Vec<i32> = j.entries.iter().map(|e| e.when.year()).collect();
    y.sort_unstable();
    y.dedup();
    y
}

pub fn file_name(year: i32) -> String {
    format!("Fido Journal {year}.docx")
}

/// The paragraphs for one year: (style, text). Style is "Title", "Heading1", "Heading2" or "" for plain.
pub fn year_paragraphs(j: &Journal, year: i32, with_fido: bool) -> Vec<(&'static str, String)> {
    use chrono::Datelike;
    let mut list = vec![("Title", format!("Fido Journal, {year}"))];
    let mut entries: Vec<_> = j.entries.iter().filter(|e| e.when.year() == year).collect();
    entries.sort_by(|a, b| a.when.cmp(&b.when).then(a.created.cmp(&b.created)));
    let mut day = None;
    for e in entries {
        if day != Some(e.when.date()) {
            day = Some(e.when.date());
            list.push(("Heading1", datetext::date(e.when)));
        }
        list.push(("Heading2", datetext::time(e.when)));
        let mut details = Vec::new();
        let doing = e.doing_text();
        if !doing.is_empty() {
            details.push(doing);
        }
        if !e.feeling.is_empty() {
            details.push(format!("Feeling {}", e.feeling.to_lowercase()));
        }
        let music = e.music_text();
        if !music.is_empty() {
            details.push(format!("Listening to {music}"));
        }
        if !e.weather.is_empty() {
            details.push(format!("Weather: {}", e.weather));
        }
        if !e.tags.is_empty() {
            details.push(format!("Tags: {}", e.tags.join(", ")));
        }
        if !details.is_empty() {
            list.push(("", format!("{}.", details.join(". "))));
        }
        for line in e.text.replace("\r\n", "\n").split('\n') {
            list.push(("", line.to_owned()));
        }
        for id in &e.quote_ids {
            if let Some(q) = j.quotes.iter().find(|q| q.id == *id) {
                list.push(("", format!("Quote: \u{201C}{}\u{201D}{}", q.text, if q.author.trim().is_empty() { String::new() } else { format!(", {}", q.author) })));
            }
        }
        for a in &e.attachments {
            list.push(("", format!("Attachment: {}{}", a.name, if a.seen.is_empty() { String::new() } else { format!(". Fido sees: {}", a.seen) })));
        }
        if with_fido {
            for n in view::thread(e) {
                list.push(("", format!("{}:", view::heading(n))));
                list.push(("", view::note_text(n)));
            }
        }
        list.push(("", String::new()));
    }
    list
}

fn xml(s: &str) -> String {
    s.chars()
        .filter(|&c| c == '\t' || (c >= ' ' && c != '\u{FFFE}' && c != '\u{FFFF}'))
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&apos;".into(),
            c => c.to_string(),
        })
        .collect()
}

/// A Word document (.docx) of these paragraphs.
pub fn docx(paragraphs: &[(&str, String)]) -> Vec<u8> {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let mut body = String::new();
    for (style, text) in paragraphs {
        body.push_str("<w:p>");
        if !style.is_empty() {
            body.push_str(&format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>"));
        }
        if !text.is_empty() {
            body.push_str(&format!("<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>", xml(text)));
        }
        body.push_str("</w:p>");
    }
    let files: [(&str, String); 5] = [
        ("[Content_Types].xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>".into()),
        ("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>".into()),
        ("word/_rels/document.xml.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>".into()),
        ("word/styles.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:styles xmlns:w=\"{W}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"24\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:sz w:val=\"48\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"360\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"32\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"1\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"26\"/></w:rPr></w:style></w:styles>")),
        ("word/document.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"{W}\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>")),
    ];
    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, text) in files {
            zip.start_file(name, opts).expect("in memory");
            zip.write_all(text.as_bytes()).expect("in memory");
        }
        zip.finish().expect("in memory");
    }
    out.into_inner()
}

/// One year's document, locked with the password when there is one.
pub fn year_document(j: &Journal, year: i32, with_fido: bool, password: &str) -> Vec<u8> {
    let d = docx(&year_paragraphs(j, year, with_fido));
    if password.is_empty() { d } else { office::lock(&d, password) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;

    #[test]
    fn writes_and_reads_back() {
        let mut j = Journal::default();
        let when = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap().and_hms_opt(20, 15, 0).unwrap();
        j.entries.push(Entry { when, text: "Watched Raw & ate <pizza>.\nA second line.".into(), tags: vec!["wrestling".into()], ..Entry::default() });
        let d = docx(&year_paragraphs(&j, 2026, false));
        let p = paragraphs(&d).unwrap();
        assert_eq!(p[0], "Fido Journal, 2026");
        assert_eq!(p[1], "Tuesday, December 22, 2026");
        assert_eq!(p[2], "8:15 PM");
        assert_eq!(p[3], "Tags: wrestling.");
        assert_eq!(p[4], "Watched Raw & ate <pizza>.");
    }
}
