// Fido - bringing in diaries from Word documents and from Momento.
// Every imported entry is checked against the journal first, so importing the same file twice adds nothing.
// Entries that are nearly, but not exactly, the same as one already there are set aside for the user to decide.

using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Xml;

namespace Fido
{
    /// <summary>An entry read from a file, before it goes into the journal.</summary>
    public class Candidate
    {
        public DateTime When;
        public string Text = "";
        public List<string> Tags = new List<string>();
        public bool TimeGuessed;
        public string Source = "";
        /// <summary>The whole entry is a quotation and who said it, like "Only a fool..." Terry Goodkind.</summary>
        public bool LooksLikeQuote;
        public Entry ToEntry()
        {
            return new Entry { When = DateText.ToMinute(When), Text = Text, Tags = new List<string>(Tags), Source = Source, TimeGuessed = TimeGuessed, Fingerprint = Fingerprint.Of(DateText.ToMinute(When), Text) };
        }
    }

    public class ReadResult
    {
        public List<Candidate> Entries = new List<Candidate>();
        /// <summary>Places where a time sits right under a line of writing: maybe a new entry, maybe part of the text.</summary>
        public List<DateTime> PossibleStarts = new List<DateTime>();
    }

    public static class Quotes
    {
        static readonly Regex QuoteRe = new Regex("^[\"\u201c](.+?)[\"\u201d]\\s*(?:[-\u2013\u2014]+\\s*)?(.{0,80})$", RegexOptions.Singleline);

        /// <summary>Splits an entry that's only a quotation into the quote and who said it. False if it isn't one.</summary>
        public static bool TrySplit(string text, out string quote, out string author)
        {
            quote = author = "";
            if (string.IsNullOrWhiteSpace(text)) return false;
            string t = text.Trim();
            if (t.Contains('\n')) return false;
            var m = QuoteRe.Match(t);
            if (!m.Success) return false;
            quote = m.Groups[1].Value.Trim();
            author = m.Groups[2].Value.Trim();
            return quote.Length > 0;
        }
    }

    public static class WordReader
    {
        /// <summary>The paragraphs of a .docx, in order. Line breaks inside a paragraph become new lines.</summary>
        public static List<string> Paragraphs(byte[] docx)
        {
            var list = new List<string>();
            using (var zip = new ZipArchive(new MemoryStream(docx), ZipArchiveMode.Read))
            {
                var part = zip.GetEntry("word/document.xml");
                if (part == null) throw new InvalidDataException("This doesn't look like a Word document.");
                var settings = new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null };
                using (var s = part.Open())
                using (var r = XmlReader.Create(s, settings))
                {
                    StringBuilder sb = null;
                    int deleted = 0;
                    while (r.Read())
                    {
                        if (r.NodeType == XmlNodeType.Element)
                        {
                            switch (r.LocalName)
                            {
                                case "p": if (!r.IsEmptyElement) sb = new StringBuilder(); else list.Add(""); break;
                                case "del": if (!r.IsEmptyElement) deleted++; break;
                                case "t": if (sb != null && deleted == 0 && !r.IsEmptyElement) sb.Append(r.ReadElementContentAsString()); break;
                                case "tab": if (sb != null) sb.Append('\t'); break;
                                case "br": case "cr": if (sb != null) sb.Append('\n'); break;
                            }
                        }
                        else if (r.NodeType == XmlNodeType.EndElement)
                        {
                            if (r.LocalName == "p" && sb != null) { list.Add(sb.ToString()); sb = null; }
                            else if (r.LocalName == "del" && deleted > 0) deleted--;
                        }
                    }
                }
            }
            return list;
        }

        /// <summary>
        /// Reads a diary written in Word: a date on its own line ("Monday, July 4, 2005"), an optional time on
        /// the next line ("12:00 AM"), then the writing. A time after a blank line starts another entry on that day.
        /// Entries without a time get defaultTime and are marked so the user can fix them.
        /// </summary>
        public static ReadResult Read(byte[] file, string password, TimeSpan defaultTime)
        {
            byte[] docx = OfficeCrypto.IsLocked(file) ? OfficeCrypto.Unlock(file, password) : file;
            return FromParagraphs(Paragraphs(docx), defaultTime);
        }

        public static ReadResult FromParagraphs(List<string> paragraphs, TimeSpan defaultTime)
        {
            var result = new ReadResult();
            DateTime? day = null;
            TimeSpan? time = null;
            var lines = new List<string>();
            Action finish = () =>
            {
                if (day == null) return;
                while (lines.Count > 0 && lines[lines.Count - 1].Trim().Length == 0) lines.RemoveAt(lines.Count - 1);
                while (lines.Count > 0 && lines[0].Trim().Length == 0) lines.RemoveAt(0);
                string text = string.Join("\n", lines).Trim();
                if (text.Length > 0)
                {
                    string q, a;
                    result.Entries.Add(new Candidate { When = day.Value + (time ?? defaultTime), TimeGuessed = time == null, Text = text, Source = "word", LooksLikeQuote = Quotes.TrySplit(text, out q, out a) });
                }
                lines.Clear();
                time = null;
            };
            DateTime today = DateTime.Today;
            foreach (var raw in paragraphs)
            {
                string p = raw ?? "";
                DateTime d; TimeSpan t;
                if (DateText.TryWrittenDate(p, out d))
                {
                    finish();
                    day = d;
                    continue;
                }
                if (day != null && DateText.TryTime(p, out t))
                {
                    bool atStart = lines.All(l => l.Trim().Length == 0);
                    bool afterBlank = lines.Count > 0 && lines[lines.Count - 1].Trim().Length == 0;
                    if (atStart && time == null) { time = t; lines.Clear(); continue; }
                    if (afterBlank) { finish(); time = t; continue; }
                }
                if (day != null) lines.Add(p);
            }
            finish();
            return result;
        }
    }

    public static class MomentoReader
    {
        static readonly Regex DayRe = new Regex(@"^(\d{1,2}) ([A-Za-z]+) (\d{4})\s*$");
        static readonly Regex RuleRe = new Regex(@"^=+\s*$");

        /// <summary>
        /// Reads Momento's text export: each day is "31 December 2024" over a line of = signs; each entry starts
        /// with its time on its own line after a blank line; a last line "Tags: a, b" holds the entry's tags.
        /// </summary>
        public static ReadResult Read(string text)
        {
            var result = new ReadResult();
            var L = text.Replace("\r\n", "\n").Replace('\r', '\n').Split('\n');
            DateTime? day = null;
            DateTime? when = null;
            TimeSpan lastTime = TimeSpan.MinValue;
            var lines = new List<string>();
            Action finish = () =>
            {
                if (when == null) return;
                while (lines.Count > 0 && lines[lines.Count - 1].Trim().Length == 0) lines.RemoveAt(lines.Count - 1);
                var tags = new List<string>();
                if (lines.Count > 0 && lines[lines.Count - 1].StartsWith("Tags:"))
                {
                    tags = lines[lines.Count - 1].Substring(5).Split(',').Select(x => x.Trim()).Where(x => x.Length > 0).ToList();
                    lines.RemoveAt(lines.Count - 1);
                }
                string body = string.Join("\n", lines).Trim();
                if (body.Length > 0 || tags.Count > 0)
                {
                    string q, a;
                    result.Entries.Add(new Candidate { When = when.Value, Text = body, Tags = tags, Source = "momento", LooksLikeQuote = Quotes.TrySplit(body, out q, out a) });
                }
                lines.Clear();
                when = null;
            };
            for (int i = 0; i < L.Length; i++)
            {
                string line = L[i];
                var m = DayRe.Match(line);
                DateTime d;
                if (m.Success && i + 1 < L.Length && RuleRe.IsMatch(L[i + 1]) && DateText.TryWrittenDate(line, out d))
                {
                    finish();
                    day = d; lastTime = TimeSpan.MinValue;
                    i++;
                    continue;
                }
                TimeSpan t;
                if (day != null && DateText.TryTime(line, out t))
                {
                    bool afterBlank = i == 0 || L[i - 1].Trim().Length == 0 || RuleRe.IsMatch(L[i - 1]);
                    if (afterBlank)
                    {
                        finish();
                        when = day.Value + t; lastTime = t;
                        continue;
                    }
                    // A time right under some writing is kept as writing. If it's later than the entry above it,
                    // it might really be a new entry, so the user is told about it.
                    if (t > lastTime) result.PossibleStarts.Add(day.Value + t);
                }
                if (when != null) lines.Add(line);
            }
            finish();
            return result;
        }
    }

    public class SimilarPair { public Candidate New; public Entry Existing; }

    public class MergeResult
    {
        public int Added, Duplicates;
        public List<Entry> AddedEntries = new List<Entry>();
        /// <summary>Nearly the same as an entry already in the journal: not added until the user decides.</summary>
        public List<SimilarPair> Similar = new List<SimilarPair>();
    }

    public static class Importer
    {
        /// <summary>
        /// Adds entries that aren't already in the journal. An exact copy (same date, time and text, ignoring
        /// spacing and kinds of quote marks) is skipped. A near copy on the same day is held back in Similar.
        /// Nothing already in the journal is ever changed or removed.
        /// </summary>
        public static MergeResult Merge(Journal j, IEnumerable<Candidate> candidates)
        {
            var r = new MergeResult();
            var prints = new HashSet<string>(j.Entries.Select(e => string.IsNullOrEmpty(e.Fingerprint) ? Fingerprint.Of(e.When, e.Text) : e.Fingerprint));
            var byDay = j.Entries.GroupBy(e => e.When.Date).ToDictionary(g => g.Key, g => g.ToList());
            foreach (var c in candidates)
            {
                var e = c.ToEntry();
                if (!prints.Add(e.Fingerprint)) { r.Duplicates++; continue; }
                List<Entry> same;
                var near = byDay.TryGetValue(e.When.Date, out same) ? same.FirstOrDefault(x => Fingerprint.Similar(x.Text, e.Text)) : null;
                if (near != null) { r.Similar.Add(new SimilarPair { New = c, Existing = near }); continue; }
                Add(j, e, byDay, r);
            }
            return r;
        }

        static void Add(Journal j, Entry e, Dictionary<DateTime, List<Entry>> byDay, MergeResult r)
        {
            j.Entries.Add(e);
            List<Entry> same;
            if (!byDay.TryGetValue(e.When.Date, out same)) byDay[e.When.Date] = same = new List<Entry>();
            same.Add(e);
            r.Added++;
            r.AddedEntries.Add(e);
        }

        /// <summary>The user chose to keep a near copy as well.</summary>
        public static Entry KeepSimilar(Journal j, SimilarPair p)
        {
            var e = p.New.ToEntry();
            if (j.Entries.Any(x => x.Fingerprint == e.Fingerprint)) return null;
            j.Entries.Add(e);
            return e;
        }

        /// <summary>Turns an imported entry that's only a quotation into a quote, and removes the entry.</summary>
        public static Quote MakeQuote(Journal j, Entry e)
        {
            string q, a;
            if (!Quotes.TrySplit(e.Text, out q, out a)) return null;
            var quote = new Quote { Text = q, Author = a, Added = e.When };
            j.Quotes.Add(quote);
            j.Entries.Remove(e);
            return quote;
        }
    }

    public static class Fillers
    {
        public static readonly string[] Default = { "um", "umm", "uh", "uhh", "er", "erm", "hmm", "mm", "ah" };

        /// <summary>
        /// Takes filler words out of transcribed speech ("um", "uh"...), with the commas around them, and tidies
        /// the spaces. Whole words only: "umbrella" and "her" are untouched.
        /// </summary>
        public static string Remove(string text, IEnumerable<string> words)
        {
            if (string.IsNullOrEmpty(text)) return text ?? "";
            var list = (words ?? Default).Select(w => w.Trim()).Where(w => w.Length > 0).OrderByDescending(w => w.Length).Select(Regex.Escape).ToList();
            if (list.Count == 0) return text;
            string alt = string.Join("|", list);
            // ", um," in the middle of a sentence, then the filler at the start (with what follows capitalized), then any other.
            string s = Regex.Replace(text, @",\s*\b(?:" + alt + @")\b[.,]*(?=[\s,.!?]|$)", "", RegexOptions.IgnoreCase);
            s = Regex.Replace(s, @"(^|[.!?]\s+)\b(?:" + alt + @")\b[,.]*\s*(\w?)", m => m.Groups[1].Value + m.Groups[2].Value.ToUpperInvariant(), RegexOptions.IgnoreCase);
            s = Regex.Replace(s, @"\s*\b(?:" + alt + @")\b,?", "", RegexOptions.IgnoreCase);
            s = Regex.Replace(s, @"[ \t]{2,}", " ");
            s = Regex.Replace(s, @"\s+([,.!?])", "$1");
            return s.Trim();
        }
    }
}
