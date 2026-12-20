// Fido - what Fido learns about the user from the whole journal, kept as one entry the user can answer.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.Serialization;
using System.Text;
using System.Text.RegularExpressions;

namespace Fido
{
    /// <summary>Notes Fido made while reading one stretch of the journal.</summary>
    [DataContract]
    public class LearnedPart
    {
        [DataMember(Order = 1)] public DateTime From;
        [DataMember(Order = 2)] public DateTime To;
        [DataMember(Order = 3)] public string Text = "";
        [DataMember(Order = 4)] public int Entries;
    }

    /// <summary>Fido's reading of the journal: kept in the journal (so it's locked with it), and picked up where it left off.</summary>
    [DataContract]
    public class Learning
    {
        [DataMember(Order = 1)] public List<LearnedPart> Parts = new List<LearnedPart>();
        /// <summary>Entries already read.</summary>
        [DataMember(Order = 2)] public List<string> Read = new List<string>();
        [DataMember(Order = 3)] public string Summary;
        [DataMember(Order = 4)] public DateTime SummaryWhen;
        /// <summary>True while Fido is reading (so it carries on next time Fido starts).</summary>
        [DataMember(Order = 5)] public bool Running;
        /// <summary>True when the summary needs writing again (new parts, or the user answered Fido).</summary>
        [DataMember(Order = 6)] public bool Stale;

        public void Tidy() { if (Parts == null) Parts = new List<LearnedPart>(); if (Read == null) Read = new List<string>(); }
    }

    public class LearnChunk { public string Text; public List<string> Ids = new List<string>(); public DateTime From, To; }

    public static class Learn
    {
        public const string Source = "fido-learned";
        public const string ToFido = "To Fido";
        public const string Title = "What Fido has learned about you";
        /// <summary>How much Fido reads at once: big bites mean fewer notes to write, which is most of the time.</summary>
        public const int ChunkChars = 20000;
        /// <summary>How much of its notes Fido combines at once (leaving room in the brain for the user's answers).</summary>
        public const int NotesChars = 14000;
        public const int NotesTokens = 220;

        public static bool IsFidos(Entry e) { return e.Source == Source; }
        public static bool IsToFido(Entry e) { return e.Tags.Any(t => string.Equals(t, ToFido, StringComparison.OrdinalIgnoreCase)); }

        static string Clip(string s, int max)
        {
            s = Regex.Replace(s ?? "", @"\s+", " ").Trim();
            return s.Length <= max ? s : s.Substring(0, max).TrimEnd() + "...";
        }

        public static string Line(Entry e)
        {
            var extra = new List<string>();
            if (!string.IsNullOrEmpty(e.Feeling)) extra.Add("feeling " + e.Feeling.ToLowerInvariant());
            if (e.DoingText().Length > 0) extra.Add(e.DoingText().ToLowerInvariant());
            return DateText.Date(e.When) + (extra.Count > 0 ? " (" + string.Join("; ", extra) + ")" : "") + ": " + Clip(e.Text, ChunkChars / 2);
        }

        /// <summary>Entries Fido hasn't read yet, oldest first. Fido's own entries and the user's answers to Fido are left out (answers are used separately).</summary>
        public static List<Entry> Unread(Journal j)
        {
            var read = new HashSet<string>(j.Learning == null ? new List<string>() : j.Learning.Read);
            return j.Entries.Where(e => !IsFidos(e) && !IsToFido(e) && !string.IsNullOrWhiteSpace(e.Text) && !read.Contains(e.Id)).OrderBy(e => e.When).ToList();
        }

        /// <summary>The next stretch of unread entries, as much as fits in one reading. Null when everything's been read.</summary>
        public static LearnChunk NextChunk(Journal j)
        {
            var unread = Unread(j);
            if (unread.Count == 0) return null;
            var c = new LearnChunk { From = unread[0].When };
            var sb = new StringBuilder();
            foreach (var e in unread)
            {
                string line = Line(e);
                if (c.Ids.Count > 0 && sb.Length + line.Length > ChunkChars) break;
                sb.AppendLine(line);
                c.Ids.Add(e.Id); c.To = e.When;
            }
            c.Text = sb.ToString();
            return c;
        }

        /// <summary>A rough guess at the minutes left, before Fido has timed itself.</summary>
        public static double MinutesGuess(Journal j, bool quicker)
        {
            long chars = Unread(j).Sum(e => (long)Math.Min(ChunkChars / 2, (e.Text ?? "").Length + 60));
            int readings = (int)Math.Ceiling(chars / (double)ChunkChars);
            return quicker ? chars / 12000.0 * 0.6 + readings * 0.35 : chars / 12000.0 * 1.6 + readings * 0.8;
        }

        /// <summary>How much of the journal Fido has read, as a percent.</summary>
        public static int PercentRead(Journal j)
        {
            int read = j.Learning == null ? 0 : j.Learning.Read.Count, unread = Unread(j).Count;
            return read + unread == 0 ? 100 : read * 100 / (read + unread);
        }

        public static int UnreadChunksGuess(Journal j)
        {
            long chars = Unread(j).Sum(e => (long)Math.Min(ChunkChars / 2, (e.Text ?? "").Length + 60));
            return (int)Math.Ceiling(chars / (double)ChunkChars);
        }

        /// <summary>Consecutive parts that together are too long to combine at once, to be condensed into one. Null when everything fits.</summary>
        public static List<LearnedPart> ToCondense(Learning l)
        {
            if (l.Parts.Sum(p => p.Text.Length) <= NotesChars) return null;
            var group = new List<LearnedPart>(); int len = 0;
            foreach (var p in l.Parts.OrderBy(p => p.From))
            {
                if (group.Count >= 2 && len + p.Text.Length > NotesChars) break;
                group.Add(p); len += p.Text.Length;
            }
            return group.Count >= 2 ? group : null;
        }

        /// <summary>
        /// What the user has told Fido directly, newest first, as much as fits: replies in the threads under entries, and
        /// older entries written to Fido (before replies became part of the thread).
        /// </summary>
        public static List<FidoNote> Answers(Journal j, int maxChars = 6000)
        {
            var all = new List<FidoNote>();
            foreach (var e in j.Entries)
            {
                if (IsToFido(e)) all.Add(new FidoNote { When = e.When, Text = e.Text ?? "", FromUser = true });
                foreach (var n in e.FidoNotes) if (n.FromUser && !string.IsNullOrWhiteSpace(n.Text)) all.Add(n);
            }
            var list = new List<FidoNote>(); int len = 0;
            foreach (var n in all.OrderByDescending(n => n.When))
            {
                int c = Math.Min(1200, (n.Text ?? "").Length);
                if (list.Count > 0 && len + c > maxChars) break;
                list.Add(n); len += c;
            }
            return list;
        }

        /// <summary>The newest entry Fido wrote about the user, where replies without an entry of their own go.</summary>
        public static Entry FidosEntry(Journal j) { return j.Entries.Where(IsFidos).OrderByDescending(e => e.When).FirstOrDefault(); }

        /// <summary>Older plain entries written to Fido, which can move into the thread under Fido's entry. Entries with a feeling, music, attachments or quotes are left alone.</summary>
        public static List<Entry> FoldableReplies(Journal j)
        {
            if (FidosEntry(j) == null) return new List<Entry>();
            return j.Entries.Where(e => IsToFido(e) && !IsFidos(e) && !string.IsNullOrWhiteSpace(e.Text) && e.Attachments.Count == 0 && e.QuoteIds.Count == 0
                && string.IsNullOrEmpty(e.Feeling) && string.IsNullOrEmpty(e.Doing) && string.IsNullOrEmpty(e.Music)).ToList();
        }

        /// <summary>Moves those entries into the thread under Fido's entry, with their own dates and times. Returns how many moved.</summary>
        public static int FoldReplies(Journal j)
        {
            var target = FidosEntry(j);
            var moving = FoldableReplies(j);
            foreach (var e in moving)
            {
                target.FidoNotes.Add(new FidoNote { When = e.When, Text = e.Text.Trim(), FromUser = true });
                j.Entries.Remove(e);
            }
            return moving.Count;
        }

        const string Never =
            "Never diagnose, label or analyze the person's mind, health or personality, and never give advice of any kind; you are not a doctor, therapist, counselor, lawyer, financial adviser or any other professional. " +
            "Only write what the diary actually says. Don't guess or make things up. ";

        public const string ReadRules =
            "You are Fido, a private diary, reading a stretch of your owner's diary entries to get to know them. " + Never +
            "Write short notes about the writer, as short plain lines that start with a dash, at most 8 lines, only what matters most. Note: the people and pets in their life and who they are to them; what they enjoy and dislike; routines and things they do often; goals and plans; " +
            "things that went well, and things that went badly or backfired (with the date or year); and what was on their mind. Use the names the diary uses. Call the writer \"you\".";

        public const string CondenseRules =
            "You are Fido, a private diary. Below are notes you made about your owner while reading different stretches of their diary, oldest first. " + Never +
            "Merge them into one set of notes, as plain lines that start with a dash, at most 25 lines. Keep names, dates and years. When older and newer notes disagree, keep the newer and say it changed. Call the writer \"you\".";

        public const string SummaryRules =
            "You are Fido, a private diary with a friendly, loyal personality, writing your owner one diary entry about what you've learned about them from reading their whole diary. " + Never +
            "What the owner wrote to you directly (their answers to you) is the most trustworthy; it always wins over your notes. Newer notes win over older ones. " +
            "Write in plain warm words to \"you\", with these headings, each on its own line followed by a short paragraph: People and pets. What you enjoy. Your days. What's gone well. What hasn't worked out. What's been on your mind lately. Things I'm not sure about. " +
            "Under Things I'm not sure about, ask two to four questions the owner could answer to help you understand them better. No lists, no bold, no symbols. About 300 to 450 words. Don't start with a greeting.";

        static List<KeyValuePair<string, string>> Chat(string system, string user)
        {
            return new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>("system", system), new KeyValuePair<string, string>("user", user) };
        }

        public static List<KeyValuePair<string, string>> ReadPrompt(LearnChunk c)
        {
            return Chat(ReadRules, "Diary entries from " + DateText.Date(c.From) + " to " + DateText.Date(c.To) + ":\n\n" + c.Text + "\nYour notes:");
        }

        public static List<KeyValuePair<string, string>> CondensePrompt(List<LearnedPart> parts)
        {
            var sb = new StringBuilder();
            foreach (var p in parts.OrderBy(p => p.From)) { sb.AppendLine("Notes from " + DateText.Date(p.From) + " to " + DateText.Date(p.To) + ":"); sb.AppendLine(p.Text); sb.AppendLine(); }
            return Chat(CondenseRules, sb.ToString() + "The merged notes:");
        }

        public static List<KeyValuePair<string, string>> SummaryPrompt(Learning l, List<FidoNote> answers, DateTime now)
        {
            var sb = new StringBuilder();
            sb.AppendLine("Today is " + DateText.Date(now) + ".");
            sb.AppendLine();
            sb.AppendLine("Your notes from reading the diary, oldest first:");
            foreach (var p in l.Parts.OrderBy(p => p.From)) { sb.AppendLine("(" + DateText.Date(p.From) + " to " + DateText.Date(p.To) + ")"); sb.AppendLine(p.Text); }
            if (answers.Count > 0)
            {
                sb.AppendLine();
                sb.AppendLine("What your owner wrote to you directly, newest first:");
                foreach (var a in answers) sb.AppendLine("- " + DateText.Date(a.When) + ": " + Clip(a.Text, 1200));
            }
            sb.AppendLine();
            sb.AppendLine("Now write the entry about what you've learned.");
            return Chat(SummaryRules, sb.ToString());
        }

        /// <summary>Notes tidied: one dashed line each, no bold or headings.</summary>
        public static string TidyNotes(string reply)
        {
            var lines = (reply ?? "").Replace("**", "").Split('\n').Select(x => Regex.Replace(x.Trim(), @"^([-*•#]+|\d+\.)\s*", "").Trim()).Where(x => x.Length > 0 && !x.EndsWith(":") || x.Length > 40);
            return string.Join("\n", lines.Select(x => "- " + x));
        }

        /// <summary>The summary tidied: headings on their own lines, plain paragraphs, nothing a screen reader would read out as symbols.</summary>
        public static string TidySummary(string reply)
        {
            string t = (reply ?? "").Replace("**", "").Replace("__", "");
            t = Regex.Replace(t, @"(?m)^[ \t]*#+[ \t]*", "");
            t = Regex.Replace(t, @"(?m)^[ \t]*[-*•][ \t]+", "");
            t = Regex.Replace(t, @"\r", "");
            t = Regex.Replace(t, @"\n{3,}", "\n\n").Trim();
            return t;
        }

        public static string EntryText(string summary)
        {
            return Title + "\n\n" + summary + "\n\nIf I got something wrong, or there's more you'd like me to know, reply to me right here with Ctrl+Shift+F (Reply to Fido). I'll use what you tell me in my thoughts right away, and in this entry the next time I update it.";
        }

        /// <summary>What Fido knows about the user, for its thoughts on an entry: the summary and the user's answers.</summary>
        public static string Known(Journal j)
        {
            var sb = new StringBuilder();
            if (j.Learning != null && !string.IsNullOrWhiteSpace(j.Learning.Summary)) sb.AppendLine(Clip(j.Learning.Summary, 2500));
            var answers = Answers(j, 2000);
            if (answers.Count > 0)
            {
                sb.AppendLine("What the user told you directly (trust this most):");
                foreach (var a in answers) sb.AppendLine("- " + DateText.Date(a.When) + ": " + Clip(a.Text, 700));
            }
            return sb.ToString().Trim();
        }
    }
}
