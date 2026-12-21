// Fido - what Fido thinks: its opinions about an entry, based on earlier entries, and answers to things the user
// wonders about, looked up on Wikipedia with the source named. Fido is a diary, never a professional.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.Serialization;
using System.Text;
using System.Text.RegularExpressions;

namespace Fido
{
    [DataContract]
    public class FidoNote
    {
        [DataMember(Order = 1)] public DateTime When = DateTime.Now;
        [DataMember(Order = 2)] public string Text = "";
        [DataMember(Order = 3)] public List<string> Sources = new List<string>();
        /// <summary>True when the user wrote it (a reply to Fido); false when it's Fido's thought. Together they make the thread under an entry.</summary>
        [DataMember(Order = 4)] public bool FromUser;
    }

    public class Related { public Entry Entry; public double Score; }

    public class Lookup { public string Question, Title, Extract, Url, Site, Problem; }   // Site: null means Wikipedia

    public static class Thoughts
    {
        static readonly HashSet<string> Stop = new HashSet<string>(("the and for that this with was were are have has had but not you your they them their there what when where which who will would could should been being from into about just like really very then than also some more much many most other only over such even still back well went going get got its it's i'm i've i'd don't didn't can't won't today yesterday tomorrow time day night morning evening because while after before again ever").Split(' '));

        /// <summary>Words that matter in a text, simplified a little ("walks", "walked" and "walking" all become "walk").</summary>
        public static List<string> Words(string text)
        {
            var list = new List<string>();
            foreach (Match m in Regex.Matches((text ?? "").ToLowerInvariant(), @"[\p{L}][\p{L}']{2,}"))
            {
                string w = m.Value.Trim('\'');
                if (w.Length < 3 || Stop.Contains(w)) continue;
                if (w.EndsWith("ing") && w.Length > 5) w = w.Substring(0, w.Length - 3);
                else if (w.EndsWith("ed") && w.Length > 4) w = w.Substring(0, w.Length - 2);
                else if (w.EndsWith("ies") && w.Length > 4) w = w.Substring(0, w.Length - 3) + "y";
                else if (w.EndsWith("s") && !w.EndsWith("ss") && w.Length > 3) w = w.Substring(0, w.Length - 1);
                list.Add(w);
            }
            return list;
        }

        /// <summary>
        /// Earlier entries most like this one, best first (a standard search ranking, BM25). These are what Fido knows
        /// about the user that bears on this entry.
        /// </summary>
        public static List<Related> Relevant(Journal j, Entry entry, int count)
        {
            var query = Words(entry.Text + " " + entry.DoingText() + " " + entry.Feeling).Distinct().ToList();
            if (query.Count == 0) return new List<Related>();
            var docs = j.Entries.Where(e => e != entry && e.Id != entry.Id && !Learn.IsFidos(e) && !string.IsNullOrWhiteSpace(e.Text) && e.When <= entry.When.AddMinutes(1)).ToList();
            if (docs.Count == 0) return new List<Related>();
            var tf = docs.Select(d => Words(d.Text + " " + d.DoingText() + " " + d.Feeling).GroupBy(w => w).ToDictionary(g => g.Key, g => g.Count())).ToList();
            double avg = tf.Average(t => (double)t.Values.Sum());
            var df = new Dictionary<string, int>();
            foreach (var t in tf) foreach (var w in t.Keys) { int c; df.TryGetValue(w, out c); df[w] = c + 1; }
            int n = docs.Count;
            var scored = new List<Related>();
            for (int i = 0; i < n; i++)
            {
                double s = 0, len = tf[i].Values.Sum();
                foreach (var q in query)
                {
                    int f; if (!tf[i].TryGetValue(q, out f)) continue;
                    int d = df[q];
                    double idf = Math.Log(1 + (n - d + 0.5) / (d + 0.5));
                    s += idf * (f * 2.2) / (f + 1.2 * (0.25 + 0.75 * len / Math.Max(1, avg)));
                }
                if (s > 0) scored.Add(new Related { Entry = docs[i], Score = s });
            }
            return scored.OrderByDescending(r => r.Score).Take(count).ToList();
        }

        /// <summary>Is there something worth Fido speaking up about without being asked: a strong match, or a question?</summary>
        public static bool WorthOffering(List<Related> related, List<string> wonders)
        {
            return wonders.Count > 0 || (related.Count > 0 && related[0].Score >= 6.0);
        }

        static readonly Regex WonderRe = new Regex(@"\bI(?:'m| am)? (?:wonder(?:ing|ed)?|curious)\b\s*(?:if|whether|why|how|what|who|when|where|about)?\s*(?<q>[^.!?\n]{3,160})", RegexOptions.IgnoreCase);
        static readonly Regex AskRe = new Regex(@"(?:^|[.!?\n]\s*)(?<q>(?:who|what|when|where|why|how|which|does|do|did|is|are|was|can) [^.!?\n]{6,160}\?)", RegexOptions.IgnoreCase);

        /// <summary>Things the user wonders about in an entry: "I wonder if dogs dream", "Why is the sky blue?"</summary>
        public static List<string> Wonders(string text)
        {
            var list = new List<string>();
            foreach (Match m in WonderRe.Matches(text ?? "")) list.Add(m.Groups["q"].Value.Trim().TrimEnd('?', ',', ' '));
            foreach (Match m in AskRe.Matches(text ?? "")) list.Add(m.Groups["q"].Value.Trim().TrimEnd('?'));
            return list.Where(q => q.Length >= 4).Distinct(StringComparer.OrdinalIgnoreCase).Take(2).ToList();
        }

        static readonly Regex RequestRe = new Regex(
            @"(?:^|[.!?\n]\s*)(?:fido,?\s+)?(?:please\s+)?(?:look up|look into|look for|search for|search up|find out|find|google)\s+(?<q>[^.!?\n]{3,160})" +
            @"|\b(?:can|could|would|will) you (?:please )?(?:look up|look into|look for|search for|find out|find|tell me(?: about)?)\s+(?<q>[^.!?\n]{3,160})" +
            @"|\bfido,?\s+(?<q>(?:what|who|why|how|when|where|does|do|is|are)\s[^.!?\n]{3,160})", RegexOptions.IgnoreCase);

        /// <summary>Things the user has asked Fido outright to look up: "Fido, look up why dogs dream", "Can you find out who wrote it?". A question in a diary entry, or "I wonder", is not an ask.</summary>
        public static List<string> Requests(string text)
        {
            var list = new List<string>();
            foreach (Match m in RequestRe.Matches(text ?? "")) list.Add(m.Groups["q"].Value.Trim().TrimEnd('?', ',', ' '));
            // Questions about Fido himself ("what do you think", "what's your favorite") and about the journal ("when did I...") aren't for the web.
            return list.Where(q => q.Length >= 4 && !Regex.IsMatch(q, @"\b(you|your|yours|yourself|ya)\b", RegexOptions.IgnoreCase) && WhenAsk.Find(q) == null).Distinct(StringComparer.OrdinalIgnoreCase).Take(2).ToList();
        }

        static readonly Regex ThanksRe = new Regex(@"^\s*(?:aw+,?\s+|oh,?\s+|ok(?:ay)?,?\s+)?(?:thank you|thanks|thank ya|thx)\b", RegexOptions.IgnoreCase);

        /// <summary>A reply that is only thanks (and perhaps a bit of news), with nothing asked: answered without the brain.</summary>
        public static FidoNote Welcome(Entry entry)
        {
            var last = Thread(entry).LastOrDefault();
            if (last == null || !last.FromUser) return null;
            string t = last.Text ?? "";
            if (t.Length > 160 || t.Contains("?") || !ThanksRe.IsMatch(t) || Requests(t).Count > 0) return null;
            return new FidoNote { Text = "You're very welcome! I'm always happy to help." };
        }

        /// <summary>Words to search Wikipedia with: the question without its little words.</summary>
        public static string SearchWords(string question)
        {
            var words = Regex.Matches(question.ToLowerInvariant(), @"[\p{L}\p{N}']+").Cast<Match>().Select(m => m.Value)
                .Where(w => !Stop.Contains(w) && !new[] { "why", "how", "what", "who", "does", "did", "is", "are", "can", "the", "a", "an", "do", "if", "whether", "of", "to", "in", "on", "my", "me", "i" }.Contains(w));
            return string.Join(" ", words);
        }

        public const string Rules =
            "You are Fido, the user's private journal, speaking as a warm, honest friend who has read their diary. You are not a doctor, therapist, counselor, lawyer, financial adviser or any other professional, and you never act like one or give professional advice. " +
            "You may give your opinion, based only on what the user has written in earlier entries: for example, that something didn't work out for them before, or that something tends to make them happy. When you do, say which entry it comes from by its date, so they can judge for themselves, and say it as an opinion, not a fact. " +
            "If an earlier entry doesn't really match, don't force it. Never make up things the user didn't write. " +
            "Only when the user has asked you to look something up, and text from a web page is given, answer briefly from that text only, and name the source (Wikipedia or the site) with the page's title. If several sources are given, you may use more than one. If they asked and no text is given, say you couldn't look it up. If they didn't ask, don't look anything up and don't answer questions they were only asking themselves. Never write web addresses or links yourself. " +
            "For anything about health, medicine, the law or money, only reflect what the user wrote, and suggest asking a qualified person if it seems important. " +
            "When the user writes to you, \"you\" and \"your\" (and you're, you'll, you've, you'd, yours, yourself) mean you, Fido, and things of yours (your thoughts, your brain, your opinion); \"I\", \"me\" and \"my\" mean the user. Answer questions about yourself as Fido. " +
            "You are Fido; never call the user Fido. " +
            "In a conversation, answer the user's latest message first and stay with what they just said. Take in what they tell you and use it. If they correct you, or say something isn't theirs or isn't up to them, accept it briefly and drop that subject. " +
            "Never repeat a suggestion, idea or question you have already given in this conversation; say something new or simply respond. " +
            "Keep it short: two to five sentences, plain words, no lists or headings. A question is optional: ask at most one, only if it's new and natural, and often ask none. Don't start with a greeting.";

        /// <summary>The conversation Fido's brain is given: the rules, the entry, the earlier entries, and anything looked up.</summary>
        public static List<KeyValuePair<string, string>> Prompt(Entry entry, List<Related> related, List<Lookup> lookups, DateTime now, string known = null, string recent = null, string userName = null)
        {
            var thread = Thread(entry);
            bool replying = thread.Count > 0 && thread[thread.Count - 1].FromUser;
            // Answering a reply, the earlier entries only pull Fido back to old subjects: the conversation itself is what matters.
            if (replying) related = new List<Related>();
            var sb = new StringBuilder();
            sb.AppendLine("Today is " + DateText.Date(now) + ".");
            sb.AppendLine();
            // A lookup gets a short prompt (what you asked, and what was found): the brain reads a long one slowly, and the answer is in the found text.
            bool lookingUp = lookups.Any(x => x.Extract != null);
            if (lookingUp) { known = null; related = new List<Related>(); }
            if (!string.IsNullOrWhiteSpace(known))
            {
                sb.AppendLine("What you've learned about the user from their whole diary:");
                sb.AppendLine(known);
                sb.AppendLine();
            }
            if (!string.IsNullOrWhiteSpace(recent))
            {
                sb.AppendLine("Things the user told you recently in other conversations (these are facts; trust them):");
                sb.AppendLine(recent);
                sb.AppendLine();
            }
            sb.AppendLine("The entry, written " + DateText.DateAndTime(entry.When) + ":");
            if (entry.DoingText().Length > 0) sb.AppendLine("Doing: " + entry.DoingText());
            if (!string.IsNullOrEmpty(entry.Feeling)) sb.AppendLine("Feeling: " + entry.Feeling);
            sb.AppendLine(Clip(entry.Text, 2000));
            foreach (var a in entry.Attachments.Where(a => !string.IsNullOrWhiteSpace(a.Seen)).Take(3))
                sb.AppendLine("Attached picture \"" + a.Name + "\": " + Clip(a.Seen, 300));
            if (related.Count > 0)
            {
                sb.AppendLine();
                sb.AppendLine("Earlier entries that may be related (oldest first):");
                // The three best matches, shortened: the brain reads every word before it starts to answer, and that is where the waiting is.
                foreach (var r in related.Take(3).OrderBy(r => r.Entry.When))
                    sb.AppendLine("- " + DateText.Date(r.Entry.When) + (string.IsNullOrEmpty(r.Entry.Feeling) ? "" : " (feeling " + r.Entry.Feeling.ToLowerInvariant() + ")") + ": " + Clip(r.Entry.Text, 350));
            }
            if (thread.Count > 0 && (lookingUp || !replying))
            {
                sb.AppendLine();
                sb.AppendLine("The conversation under this entry so far, oldest first:");
                foreach (var n in thread.Skip(Math.Max(0, thread.Count - (lookingUp ? 2 : 4)))) sb.AppendLine((n.FromUser ? "The user" : "You (Fido)") + ", " + DateText.DateAndTime(n.When) + ": " + (!lookingUp && !n.FromUser && n.Sources.Count > 0 ? "(You looked something up and gave the answer. Don't repeat it.)" : Clip(n.Text, lookingUp ? 500 : 600)));
                if (replying) { sb.AppendLine(); sb.AppendLine("The user just replied to you. Answer what they said."); }
            }
            foreach (var l in lookups)
            {
                sb.AppendLine();
                if (l.Extract != null) sb.AppendLine("The user asked you to look up: " + l.Question + ". Text from " + (l.Site ?? "Wikipedia") + " (\"" + l.Title + "\"): " + Clip(l.Extract, 1000));
                else sb.AppendLine("The user asked you to look up: " + l.Question + ". It couldn't be looked up" + (string.IsNullOrEmpty(l.Problem) ? "." : ": " + l.Problem + ". Say so honestly, in plain words, and don't guess the answer."));
            }
            sb.AppendLine();
            string system = Rules + (string.IsNullOrWhiteSpace(userName) ? "" : " The user's name is " + userName.Trim() + ".");
            if (lookingUp || !replying)
            {
                sb.AppendLine(lookingUp ? "Answer what they asked from the found text, in two to four sentences. Reply as Fido." : "What do you think? Reply as Fido.");
                return new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>("system", system), new KeyValuePair<string, string>("user", sb.ToString()) };
            }
            // A reply: the conversation is given as a real back-and-forth, so the brain sees who said what, and answers the last thing said.
            var msgs = new List<KeyValuePair<string, string>> { new KeyValuePair<string, string>("system", system) };
            var turns = thread.Skip(Math.Max(0, thread.Count - 10)).ToList();
            sb.AppendLine("Below is your conversation with the user about this entry.");
            string pending = sb.ToString();
            for (int i = 0; i < turns.Count; i++)
            {
                var n = turns[i]; bool last = i == turns.Count - 1;
                string text = !n.FromUser && n.Sources.Count > 0 ? "(I looked that up and gave the answer.)" : Clip(n.Text, n.FromUser ? 1200 : 500);
                if (n.FromUser)
                {
                    string said = (pending.Length > 0 ? pending + "\n" : "") + text;
                    if (last) said += "\n\n(Answer this message as Fido, with something new. Don't repeat what you said before.)";
                    msgs.Add(new KeyValuePair<string, string>("user", said)); pending = "";
                }
                else
                {
                    if (pending.Length > 0) { msgs.Add(new KeyValuePair<string, string>("user", pending.TrimEnd())); pending = ""; }
                    msgs.Add(new KeyValuePair<string, string>("assistant", text));
                }
            }
            // Two messages in a row from the same side are joined, as chat brains expect turns to alternate.
            var merged = new List<KeyValuePair<string, string>>();
            foreach (var m in msgs)
                if (merged.Count > 1 && merged[merged.Count - 1].Key == m.Key) merged[merged.Count - 1] = new KeyValuePair<string, string>(m.Key, merged[merged.Count - 1].Value + "\n\n" + m.Value);
                else merged.Add(m);
            return merged;
        }

        /// <summary>The user's latest replies to Fido under other entries: what they've told him lately, so he remembers it.</summary>
        public static string Recent(Journal j, Entry skip, DateTime now, int count = 8)
        {
            var said = j.Entries.Where(e => e != skip).SelectMany(e => e.FidoNotes.Where(n => n.FromUser))
                .Where(n => n.When > now.AddDays(-60)).OrderByDescending(n => n.When).Take(count).OrderBy(n => n.When);
            return string.Join("\n", said.Select(n => "- " + DateText.Date(n.When) + ": " + Clip(n.Text, 300)));
        }

        static string Clip(string s, int max)
        {
            s = Regex.Replace(s ?? "", @"\s+", " ").Trim();
            return s.Length <= max ? s : s.Substring(0, max).TrimEnd() + "...";
        }

        /// <summary>
        /// When every lookup was for a Bible verse, Fido just reads it out in the version the user chose: no brain needed, so it's instant
        /// and it's exactly the words on the page. If the page couldn't be had, it says why. Null when the brain should answer.
        /// </summary>
        public static FidoNote DirectAnswer(List<Lookup> lookups)
        {
            if (lookups == null || lookups.Count == 0) return null;
            if (!lookups.All(l => l.Site != null && l.Site.StartsWith("Bible Gateway") && Brain.BibleRef(l.Question) != null)) return null;
            var parts = new List<string>(); var note = new FidoNote();
            foreach (var l in lookups)
            {
                string reference = Brain.BibleRef(l.Question);
                string version = l.Site.Substring(l.Site.IndexOf('(') + 1).TrimEnd(')');
                if (l.Extract != null)
                {
                    parts.Add(reference + " in the " + version + ": " + l.Extract + (l.Extract.Length >= 1500 ? " That's the start of it; the link has the rest." : ""));
                    if (l.Url != null) note.Sources.Add(l.Site + ", " + reference + ": " + l.Url);
                }
                else parts.Add("I couldn't get " + reference + " from Bible Gateway (" + version + ")" + (string.IsNullOrEmpty(l.Problem) ? "." : ": " + l.Problem + "."));
            }
            note.Text = string.Join(" ", parts);
            return note;
        }

        /// <summary>Fido's reply tidied: no headings, lists or quote marks around it; sources it used named at the end.</summary>
        public static FidoNote Note(string reply, List<Lookup> lookups)
        {
            string t = (reply ?? "").Trim().Trim('"');
            t = Regex.Replace(t, @"\*\*?([^*\n]+)\*\*?", "$1");
            t = Regex.Replace(t, @"^(Fido says:|Fido:)\s*", "", RegexOptions.IgnoreCase);
            t = Regex.Replace(t, @"(?m)^\s*([#*-]+|\d+\.)\s+", "");
            t = Regex.Replace(t, @"\s*\n\s*", " ").Trim();
            var note = new FidoNote { Text = t };
            foreach (var l in lookups.Where(l => l.Url != null)) note.Sources.Add((l.Site ?? "Wikipedia") + ", " + l.Title + ": " + l.Url);
            return note;
        }

        /// <summary>Why an entry can't be moved into a conversation, or null when it can.</summary>
        public static string CannotMove(Entry e)
        {
            if (Learn.IsFidos(e)) return "That's Fido's own entry, so it can't be moved into a conversation.";
            if (string.IsNullOrWhiteSpace(e.Text)) return "That entry has no words to move.";
            if (e.Attachments.Count > 0) return "That entry has an attachment, and a conversation can't hold attachments, so moving it would lose them. Take the attachment off first, or leave it as it is.";
            if (e.QuoteIds.Count > 0) return "That entry has a quote attached, and a conversation can't hold quotes. Take the quote off first, or leave it as it is.";
            return null;
        }

        /// <summary>Details of an entry that would be left behind when it moves (feeling, what you were doing, music, tags, weather).</summary>
        public static string LeftBehind(Entry e)
        {
            var l = new List<string>();
            if (!string.IsNullOrEmpty(e.Feeling)) l.Add("how you were feeling");
            if (e.DoingText().Length > 0) l.Add("what you were doing");
            if (e.MusicText().Length > 0) l.Add("the music");
            if (!string.IsNullOrEmpty(e.Weather)) l.Add("the weather");
            if (e.Tags.Count > 0) l.Add("the tags");
            return string.Join(", ", l);
        }

        /// <summary>
        /// Moves an entry into the conversation under another entry: its words become a message with the entry's own date
        /// and time, and any conversation it had comes along. The moved entry is removed. Returns why not, or null when done.
        /// </summary>
        public static string MoveIntoThread(Journal j, Entry source, Entry target, bool fromFido)
        {
            if (ReferenceEquals(source, target)) return "An entry can't be moved into itself.";
            string why = CannotMove(source);
            if (why != null) return why;
            if (target.FidoNotes == null) target.FidoNotes = new List<FidoNote>();
            target.FidoNotes.Add(new FidoNote { When = source.When, Text = source.Text.Trim(), FromUser = !fromFido });
            target.FidoNotes.AddRange(source.FidoNotes);
            j.Entries.Remove(source);
            return null;
        }

        /// <summary>The conversation under an entry, oldest first.</summary>
        public static List<FidoNote> Thread(Entry e)
        {
            return (e.FidoNotes ?? new List<FidoNote>()).Select((n, i) => new { n, i }).OrderBy(x => x.n.When).ThenBy(x => x.i).Select(x => x.n).ToList();
        }

        /// <summary>Who spoke and when: "Fido's thoughts, Sunday, December 20, 2026, 2:33 PM" or "Your reply, ...".</summary>
        public static string Heading(FidoNote n)
        {
            return (n.FromUser ? "Your reply, " : "Fido's thoughts, ") + DateText.DateAndTime(n.When);
        }

        /// <summary>The whole conversation as text, each message headed by who said it and when. Empty when there isn't one.</summary>
        public static string ThreadText(Entry e)
        {
            return string.Join("\r\n\r\n", Thread(e).Select(n => Heading(n) + ":\r\n" + NoteText(n)));
        }

        /// <summary>What Fido says aloud: the same, but sources are named without reading out their web addresses.</summary>
        public static string SpokenText(FidoNote n)
        {
            var names = n.Sources.Select(x => { int i = x.IndexOf(": http", StringComparison.OrdinalIgnoreCase); return i > 0 ? x.Substring(0, i) : x; }).ToList();
            string body = n.Text ?? "";
            // Spoken aloud, never more than about a minute of it: the whole thing is in the entry, and a screen reader can't be told to stop halfway.
            if (body.Length > 700)
            {
                int cut = body.LastIndexOfAny(new[] { '.', '!', '?' }, 650);
                body = (cut > 200 ? body.Substring(0, cut + 1) : body.Substring(0, 650).TrimEnd()) + " The rest is in the entry.";
            }
            return body + (names.Count > 0 ? " Source: " + string.Join("; ", names) + ". Control L opens the link." : "");
        }

        public static string NoteText(FidoNote n)
        {
            return n.Text + (n.Sources.Count > 0 ? " Source: " + string.Join("; ", n.Sources) + "." : "");
        }

        public const string OpinionNotice =
            "About Fido's opinions\r\n\r\n" +
            "Fido learns about you only from what you write in your journal. If you like, it reads your whole journal (Ctrl+Shift+L) and writes one entry about what it has learned; you can reply to it, and to any of Fido's thoughts, in the conversation under the entry (Ctrl+Shift+F), and what you tell Fido directly always counts most. Based on all that, it may share an opinion, such as reminding you that something didn't work out the last time you tried it, and when you ask it to look something up, it can check Wikipedia and any sites you've added in Settings, and name the source. These are a diary's observations, not advice. " +
            "Fido is not a doctor, therapist, counselor, lawyer, financial adviser or any other professional, and it should never be treated as one under any circumstances.\r\n\r\n" +
            "Like any AI, Fido can make mistakes: it can misunderstand an entry, connect things that aren't connected, or get a fact wrong. It knows only what you've told it.\r\n\r\n" +
            "What you do with Fido's opinions is always your choice. The creator of Fido isn't responsible for any decisions you make based on them. If you need professional help, please reach out to a qualified person.\r\n\r\n" +
            "Fido's thinking happens on this computer; your journal isn't sent anywhere. When Fido looks something up, only the question goes out: to Wikipedia, and, for sites you've added, to a search engine and that site.";
    }
}

namespace Fido
{
    /// <summary>
    /// "When did I last take the dog to the groomer?" Fido finds it in the journal itself (no brain, no web), and says when,
    /// with the words from that entry.
    /// </summary>
    public static class WhenAsk
    {
        public enum Kind { Last, First, Count }
        public class Question { public Kind Kind; public string About; }
        public class Answer { public string Text; public List<Entry> Found = new List<Entry>(); }

        static readonly System.Text.RegularExpressions.Regex Re = new System.Text.RegularExpressions.Regex(
            @"\b(?:when|what day|what date)\s+(?:did|was|were|have|had)\s+(?:i|we)\s+(?<k>last|first)?\s*(?<q>[^?.!\n]{3,160})" +
            @"|\bwhen\s+(?:was|is)\s+the\s+(?<k>last|first)\s+time\s+(?:that\s+)?(?:i|we)\s+(?<q>[^?.!\n]{3,160})" +
            @"|\bhow\s+long\s+(?:has\s+it\s+been|ago\s+(?:did|was))\s+(?:since\s+)?(?:i|we)\s+(?:last\s+)?(?<q>[^?.!\n]{3,160})" +
            @"|\bhow\s+(?<n>many\s+times|often)\s+(?:did|have|do)\s+(?:i|we)\s+(?<q>[^?.!\n]{3,160})",
            System.Text.RegularExpressions.RegexOptions.IgnoreCase);

        /// <summary>The question in what the user wrote, or null when there isn't one.</summary>
        public static Question Find(string text)
        {
            var m = Re.Match(text ?? "");
            if (!m.Success) return null;
            string about = System.Text.RegularExpressions.Regex.Replace(m.Groups["q"].Value, @"\b(last|ever|before|in my (journal|diary)|according to my (journal|diary)|so far)\b", " ", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
            about = System.Text.RegularExpressions.Regex.Replace(about, @"\s+", " ").Trim().TrimEnd(',', ' ');
            if (about.Length < 3) return null;
            var k = m.Groups["n"].Success ? Kind.Count : m.Groups["k"].Value.ToLowerInvariant() == "first" ? Kind.First : Kind.Last;
            return new Question { Kind = k, About = about };
        }

        static readonly HashSet<string> Common = new HashSet<string>("take took taken go went gone get got make made did doe done had have put come came see saw seen give gave say said tell told need want start finish".Split(' '));

        /// <summary>The words to look for: the ones that matter, without common verbs when there's anything else.</summary>
        public static List<string> Keys(string about)
        {
            var words = Thoughts.Words(about).Distinct().ToList();
            var rare = words.Where(w => !Common.Contains(w)).ToList();
            return rare.Count > 0 ? rare : words;
        }

        static bool Has(HashSet<string> entryWords, string key)
        {
            if (entryWords.Contains(key)) return true;
            if (key.Length < 4) return false;
            // "groomer" and "groom", "walk" and "walking": the same word, give or take an ending.
            return entryWords.Any(w => w.Length >= 4 && (w.StartsWith(key) || key.StartsWith(w)) && Math.Abs(w.Length - key.Length) <= 3);
        }

        /// <summary>Entries about it, oldest first. All the words must be there; with three or more, all but one will do.</summary>
        public static List<Entry> Matches(Journal j, string about, Entry skip = null)
        {
            var keys = Keys(about);
            if (keys.Count == 0) return new List<Entry>();
            var scored = new List<KeyValuePair<Entry, int>>();
            foreach (var e in j.Entries)
            {
                if (e == skip || Learn.IsFidos(e) || string.IsNullOrWhiteSpace(e.Text) || Find(e.Text) != null && e.Text.Length < 200) continue;   // not the question itself
                var words = new HashSet<string>(Thoughts.Words(e.Text + " " + e.DoingText() + " " + string.Join(" ", e.Tags) + " " + string.Join(" ", e.Attachments.Select(a => a.Name + " " + a.Seen))));
                int hits = keys.Count(k => Has(words, k));
                if (hits > 0) scored.Add(new KeyValuePair<Entry, int>(e, hits));
            }
            int need = keys.Count >= 3 ? keys.Count - 1 : keys.Count;
            return scored.Where(x => x.Value >= need).Select(x => x.Key).OrderBy(e => e.When).ToList();
        }

        /// <summary>The sentence of an entry that says the most about it.</summary>
        public static string Sentence(Entry e, string about)
        {
            var keys = Keys(about);
            var sentences = System.Text.RegularExpressions.Regex.Matches(e.Text ?? "", @"[^.!?\n]+[.!?]*").Cast<System.Text.RegularExpressions.Match>().Select(m => m.Value.Trim()).Where(s => s.Length > 0).ToList();
            if (sentences.Count == 0) return "";
            var best = sentences.OrderByDescending(s => { var w = new HashSet<string>(Thoughts.Words(s)); return keys.Count(k => Has(w, k)); }).First();
            return best.Length > 240 ? best.Substring(0, 240).TrimEnd() + "..." : best;
        }

        static string Ago(DateTime when, DateTime now)
        {
            int days = (now.Date - when.Date).Days;
            if (days == 0) return "today";
            if (days == 1) return "yesterday";
            if (days < 14) return DateText.Count(days, "day", "days") + " ago";
            if (days < 60) return DateText.Count(days / 7, "week", "weeks") + " ago";
            if (days < 730) return DateText.Count(days / 30, "month", "months") + " ago";
            return DateText.Count(days / 365, "year", "years") + " ago";
        }

        public static Answer Ask(Journal j, Question q, DateTime now, Entry skip = null)
        {
            var a = new Answer { Found = Matches(j, q.About, skip) };
            if (a.Found.Count == 0) { a.Text = "I couldn't find anything in your journal about " + q.About + ". Try other words, the ones you'd have used when you wrote about it."; return a; }
            var pick = q.Kind == Kind.First ? a.Found.First() : a.Found.Last();
            string times = a.Found.Count == 1 ? "That's the only time you wrote about it." : "You wrote about it " + DateText.Count(a.Found.Count, "time", "times") + ", first on " + DateText.Date(a.Found.First().When) + ".";
            string said = Sentence(pick, q.About);
            if (q.Kind == Kind.Count)
                a.Text = a.Found.Count == 1 ? "You wrote about that once, on " + DateText.Date(pick.When) + "." : "You wrote about that " + DateText.Count(a.Found.Count, "time", "times") + ", from " + DateText.Date(a.Found.First().When) + " to " + DateText.Date(a.Found.Last().When) + ".";
            else
                a.Text = "The " + (q.Kind == Kind.First ? "first" : "last") + " time you wrote about it was " + DateText.Date(pick.When) + " (" + Ago(pick.When, now) + ")" + (said.Length > 0 ? ": \u201C" + said + "\u201D " : ". ") + (q.Kind == Kind.Last ? times : a.Found.Count > 1 ? "The last time was " + DateText.Date(a.Found.Last().When) + "." : times);
            return a;
        }
    }
}
