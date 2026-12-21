// Fido - your secrets are safe with me.
// The journal: entries, quotes and the user's own lists. Everything lives in one file on the user's computer.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.Serialization;

namespace Fido
{
    [DataContract]
    public class Entry
    {
        [DataMember(Order = 1)] public string Id = Guid.NewGuid().ToString("N");
        /// <summary>Date and time of the entry, to the minute (no seconds), local time.</summary>
        [DataMember(Order = 2)] public DateTime When;
        [DataMember(Order = 3)] public string Text = "";
        /// <summary>"What are you doing?" choice (empty for none), and what was typed for it (game, book, show...).</summary>
        [DataMember(Order = 4)] public string Doing = "";
        [DataMember(Order = 5)] public string DoingDetail = "";
        /// <summary>"How are you feeling?" choice, or the feeling typed under Other.</summary>
        [DataMember(Order = 6)] public string Feeling = "";
        [DataMember(Order = 7)] public string Music = "";
        [DataMember(Order = 8)] public List<string> Tags = new List<string>();
        /// <summary>Quotes attached to this entry (their Ids). The quote isn't part of the entry's own text.</summary>
        [DataMember(Order = 9)] public List<string> QuoteIds = new List<string>();
        /// <summary>Where it came from: "fido", "word", "momento"...</summary>
        [DataMember(Order = 10)] public string Source = "fido";
        /// <summary>Imported without a time: the default time was used, and the user may want to fix it.</summary>
        [DataMember(Order = 11)] public bool TimeGuessed;
        /// <summary>The duplicate check: date, time and text, see Fingerprint.</summary>
        [DataMember(Order = 12)] public string Fingerprint = "";
        [DataMember(Order = 13)] public DateTime Created = DateTime.Now;
        [DataMember(Order = 14)] public DateTime Changed = DateTime.Now;
        /// <summary>Recordings and audio files kept with the entry.</summary>
        [DataMember(Order = 15)] public List<Attachment> Attachments = new List<Attachment>();
        /// <summary>The weather when the entry was written, like "34 degrees and light snow".</summary>
        [DataMember(Order = 16)] public string Weather = "";
        /// <summary>Fido's thoughts about the entry, kept under it, separate from the user's words.</summary>
        [DataMember(Order = 17)] public List<FidoNote> FidoNotes = new List<FidoNote>();

        /// <summary>What the user was doing, said naturally: "Playing Stardew Valley", "Reading Wizard's First Rule".</summary>
        public string DoingText()
        {
            string d = (Doing ?? "").Trim(), x = (DoingDetail ?? "").Trim();
            if (d.Length == 0) return "";
            if (x.Length == 0) return d == Journal.Other ? "" : d;
            switch (d)
            {
                case "Playing a game": return "Playing " + x;
                case "Listening to music": return "Listening to " + x;
                case "Reading a book": return "Reading " + x;
                case "Watching TV": return "Watching " + x;
                case Journal.Other: return x;
                default: return d + ": " + x;
            }
        }

        /// <summary>The music, unless it's already said by "Listening to ...".</summary>
        public string MusicText()
        {
            string m = (Music ?? "").Trim();
            if (m.Length == 0) return "";
            if (Doing == "Listening to music" && string.Equals(m, (DoingDetail ?? "").Trim(), StringComparison.OrdinalIgnoreCase)) return "";
            return m;
        }
    }

    [DataContract]
    public class Attachment
    {
        [DataMember(Order = 1)] public string Id = Guid.NewGuid().ToString("N");
        /// <summary>The file's name in the media folder beside the journal.</summary>
        [DataMember(Order = 2)] public string File = "";
        /// <summary>What the user would call it: "Recording" or the original file name.</summary>
        [DataMember(Order = 3)] public string Name = "";
        [DataMember(Order = 4)] public DateTime Added = DateTime.Now;
        /// <summary>Locked with the journal's password.</summary>
        [DataMember(Order = 5)] public bool Locked;
        /// <summary>For a picture: what Fido's picture brain saw in it, so it can be searched.</summary>
        [DataMember(Order = 6)] public string Seen = "";
    }

    [DataContract]
    public class Quote
    {
        [DataMember(Order = 1)] public string Id = Guid.NewGuid().ToString("N");
        [DataMember(Order = 2)] public string Text = "";
        [DataMember(Order = 3)] public string Author = "";
        /// <summary>Where it was found: a book, a post, a show...</summary>
        [DataMember(Order = 4)] public string Source = "";
        [DataMember(Order = 5)] public DateTime Added = DateTime.Now;
    }

    [DataContract]
    public class Journal
    {
        public const int FileVersion = 1;
        [DataMember(Order = 1)] public int Version = FileVersion;
        [DataMember(Order = 2)] public List<Entry> Entries = new List<Entry>();
        [DataMember(Order = 3)] public List<Quote> Quotes = new List<Quote>();
        /// <summary>Feelings the user added to the list permanently.</summary>
        [DataMember(Order = 4)] public List<string> ExtraFeelings = new List<string>();
        [DataMember(Order = 5)] public List<string> ExtraDoings = new List<string>();
        /// <summary>Words the spell checker should accept (names like Ellie or Biscuit).</summary>
        [DataMember(Order = 6)] public List<string> Dictionary = new List<string>();
        /// <summary>What has already come in from elsewhere ("mastodon:server:id"), so it never comes in twice.</summary>
        [DataMember(Order = 7)] public List<string> ImportedIds = new List<string>();
        /// <summary>Entries waiting to be checked before they're saved (voice messages from Telegram).</summary>
        [DataMember(Order = 8)] public List<Entry> Inbox = new List<Entry>();
        /// <summary>What Fido has learned from reading the journal (null until it has been offered).</summary>
        [DataMember(Order = 9)] public Learning Learning;

        public static readonly string[] BuiltInDoings = { "Playing a game", "Listening to music", "Reading a book", "Watching TV" };
        public const string Other = "Other";

        public static readonly string[] BuiltInFeelings = {
            "Happy", "Content", "Calm", "Grateful", "Excited", "Hopeful", "Proud", "Loved", "Relaxed", "Silly",
            "Tired", "Bored", "Confused", "Nervous", "Anxious", "Worried", "Stressed", "Frustrated", "Angry", "Annoyed",
            "Sad", "Lonely", "Hurt", "Disappointed", "Overwhelmed", "Scared", "Sick", "In pain" };

        /// <summary>The "What are you doing?" list: built-in choices, the user's own, then Other last.</summary>
        public List<string> DoingChoices()
        {
            var l = BuiltInDoings.Concat(ExtraDoings).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
            l.Add(Other);
            return l;
        }

        public List<string> FeelingChoices()
        {
            var l = BuiltInFeelings.Concat(ExtraFeelings).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
            l.Add(Other);
            return l;
        }

        public IEnumerable<Entry> Newest() { return Entries.OrderByDescending(e => e.When).ThenByDescending(e => e.Created); }

        public Quote FindQuote(string id) { return Quotes.FirstOrDefault(q => q.Id == id); }
    }
}
