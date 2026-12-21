// Fido - the calendar and reminders.
// The calendar is kept in its own file in Fido's folder, locked with Windows' protection for this Windows account,
// so reminders work even before the journal's password is typed (when Fido starts with Windows).

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.Serialization;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace Fido
{
    public static class Repeats
    {
        public const string None = "", Hourly = "hourly", Daily = "daily", Weekdays = "weekdays", Weekly = "weekly", Monthly = "monthly", Yearly = "yearly";
        public static readonly string[] All = { None, Daily, Weekdays, Weekly, Monthly, Yearly };
        public static string Name(string r)
        {
            switch (r ?? "") { case Hourly: return "Every hour"; case Daily: return "Every day"; case Weekdays: return "Every weekday"; case Weekly: return "Every week"; case Monthly: return "Every month"; case Yearly: return "Every year"; default: return "Doesn't repeat"; }
        }
    }

    /// <summary>When to be reminded, before an event.</summary>
    public static class RemindWhen
    {
        public const string WeekBefore = "week", TwoDaysBefore = "twodays", MorningOf = "morning", DayBefore = "daybefore", HourBefore = "hour", QuarterHour = "15min", AtTime = "attime";
        public static readonly string[] All = { WeekBefore, TwoDaysBefore, DayBefore, MorningOf, HourBefore, QuarterHour, AtTime };
        public static string Name(string k, AppSettings app)
        {
            switch (k)
            {
                case WeekBefore: return "One week before (in the morning)";
                case TwoDaysBefore: return "Two days before (in the morning)";
                case MorningOf: return "The morning of (" + DateText.Time(DateTime.Today.AddMinutes(app.MorningMinutes)) + ")";
                case DayBefore: return "The day before";
                case HourBefore: return "One hour before";
                case QuarterHour: return "15 minutes before";
                default: return "At the time";
            }
        }
        public static string Short(string k)
        {
            switch (k) { case WeekBefore: return "one week before"; case TwoDaysBefore: return "two days before"; case MorningOf: return "the morning of"; case DayBefore: return "the day before"; case HourBefore: return "one hour before"; case QuarterHour: return "15 minutes before"; default: return "at the time"; }
        }
    }

    [DataContract]
    public class CalendarEvent
    {
        [DataMember(Order = 1)] public string Id = Guid.NewGuid().ToString("N");
        [DataMember(Order = 2)] public string Title = "";
        /// <summary>The (first) date and time. For an all-day event, only the date counts.</summary>
        [DataMember(Order = 3)] public DateTime Start;
        [DataMember(Order = 4)] public bool AllDay;
        [DataMember(Order = 5)] public string Notes = "";
        [DataMember(Order = 6)] public string Repeat = Repeats.None;
        [DataMember(Order = 7)] public List<string> Reminders = new List<string>();
        /// <summary>The entry it came from, if any.</summary>
        [DataMember(Order = 8)] public string EntryId;
        /// <summary>Occurrences marked done (their start times).</summary>
        [DataMember(Order = 9)] public List<DateTime> Done = new List<DateTime>();
        [DataMember(Order = 10)] public DateTime Created = DateTime.Now;
        /// <summary>A reminder on its own ("in 20 minutes, check the laundry"), not an event: it isn't in the calendar and doesn't go to Telegram.</summary>
        [DataMember(Order = 11)] public bool JustReminder;

        /// <summary>The first time this event happens at or after a moment (for all-day events, any time that day counts).</summary>
        public DateTime? NextOccurrence(DateTime from)
        {
            DateTime t = Start;
            Func<DateTime, bool> notOver = x => AllDay ? x.Date >= from.Date : x >= from;
            if (notOver(t)) return t;
            if (string.IsNullOrEmpty(Repeat)) return null;
            switch (Repeat)
            {
                case Repeats.Hourly:
                    { int hours = (int)Math.Floor((from - t).TotalHours); t = t.AddHours(Math.Max(0, hours - 1)); break; }
                case Repeats.Daily:
                    { int days = (int)Math.Ceiling((from - t).TotalDays); t = t.AddDays(Math.Max(0, days - 1)); break; }
                case Repeats.Weekly:
                    { int weeks = (int)Math.Floor((from - t).TotalDays / 7); t = t.AddDays(7 * Math.Max(0, weeks - 1)); break; }
                case Repeats.Monthly:
                    { int months = (from.Year - t.Year) * 12 + from.Month - t.Month; t = AddMonths(Start, Math.Max(0, months - 1)); break; }
                case Repeats.Yearly:
                    { t = AddYears(Start, Math.Max(0, from.Year - t.Year - 1)); break; }
            }
            for (int guard = 0; guard < 4000; guard++)
            {
                if (notOver(t) && (Repeat != Repeats.Weekdays || (t.DayOfWeek != DayOfWeek.Saturday && t.DayOfWeek != DayOfWeek.Sunday))) return t;
                t = Step(t);
            }
            return null;
        }

        DateTime Step(DateTime t)
        {
            switch (Repeat)
            {
                case Repeats.Hourly: return t.AddHours(1);
                case Repeats.Daily: case Repeats.Weekdays: return t.AddDays(1);
                case Repeats.Weekly: return t.AddDays(7);
                case Repeats.Monthly: return AddMonths(Start, (t.Year - Start.Year) * 12 + t.Month - Start.Month + 1);
                case Repeats.Yearly: return AddYears(Start, t.Year - Start.Year + 1);
                default: return DateTime.MaxValue;
            }
        }

        /// <summary>The same day of the month as the first time, or the month's last day when it's shorter (the 31st).</summary>
        static DateTime AddMonths(DateTime start, int n)
        {
            var m = new DateTime(start.Year, start.Month, 1).AddMonths(n);
            return new DateTime(m.Year, m.Month, Math.Min(start.Day, DateTime.DaysInMonth(m.Year, m.Month)), start.Hour, start.Minute, 0);
        }

        static DateTime AddYears(DateTime start, int n)
        {
            int y = start.Year + n;
            return new DateTime(y, start.Month, Math.Min(start.Day, DateTime.DaysInMonth(y, start.Month)), start.Hour, start.Minute, 0);
        }

        /// <summary>When a reminder goes off for one occurrence.</summary>
        public DateTime AlertTime(DateTime occurrence, string when, AppSettings app)
        {
            var morning = TimeSpan.FromMinutes(app.MorningMinutes);
            switch (when)
            {
                case RemindWhen.WeekBefore: return occurrence.Date.AddDays(-7) + morning;
                case RemindWhen.TwoDaysBefore: return occurrence.Date.AddDays(-2) + morning;
                case RemindWhen.MorningOf: return occurrence.Date + morning;
                case RemindWhen.DayBefore: return AllDay ? occurrence.Date.AddDays(-1) + morning : occurrence.AddDays(-1);
                case RemindWhen.HourBefore: return AllDay ? occurrence.Date + morning : occurrence.AddHours(-1);
                case RemindWhen.QuarterHour: return AllDay ? occurrence.Date + morning : occurrence.AddMinutes(-15);
                default: return AllDay ? occurrence.Date + morning : occurrence;
            }
        }

        public string WhenText(DateTime occurrence)
        {
            return AllDay ? DateText.Date(occurrence) + ", all day" : DateText.DateAndTime(occurrence);
        }
    }

    [DataContract]
    public class CalendarData
    {
        [DataMember(Order = 1)] public List<CalendarEvent> Events = new List<CalendarEvent>();
        /// <summary>Reminders already answered: "event id|occurrence|when".</summary>
        [DataMember(Order = 2)] public List<string> Answered = new List<string>();
        [DataMember(Order = 3)] public Dictionary<string, DateTime> Snoozed = new Dictionary<string, DateTime>();
    }

    public class DueReminder
    {
        public CalendarEvent Event; public DateTime Occurrence; public string When; public DateTime AlertAt;
        public string Key { get { return Calendar.Key(Event, Occurrence, When); } }
    }

    public static class Calendar
    {
        public static string FileFor(string folder) { return Path.Combine(folder, "calendar.dat"); }
        static readonly byte[] Entropy = Encoding.UTF8.GetBytes("Fido calendar");

        public static CalendarData Load(string file)
        {
            try
            {
                if (!File.Exists(file)) return new CalendarData();
                var plain = ProtectedData.Unprotect(File.ReadAllBytes(file), Entropy, DataProtectionScope.CurrentUser);
                var d = Storage.FromJson<CalendarData>(Encoding.UTF8.GetString(plain));
                if (d.Events == null) d.Events = new List<CalendarEvent>();
                if (d.Answered == null) d.Answered = new List<string>();
                if (d.Snoozed == null) d.Snoozed = new Dictionary<string, DateTime>();
                foreach (var e in d.Events) { if (e.Reminders == null) e.Reminders = new List<string>(); if (e.Done == null) e.Done = new List<DateTime>(); }
                return d;
            }
            catch (CryptographicException) { throw new JournalFileException("The calendar file can only be opened by the Windows account that made it."); }
        }

        public static void Save(CalendarData d, string file)
        {
            // Forget answered reminders more than two months old, so the file doesn't keep growing.
            var cutoff = DateTime.Now.AddDays(-60);
            d.Answered.RemoveAll(k => { var parts = k.Split('|'); DateTime t; return parts.Length > 1 && DateTime.TryParseExact(parts[1], "yyyyMMddHHmm", CultureInfo.InvariantCulture, DateTimeStyles.None, out t) && t < cutoff; });
            foreach (var k in d.Snoozed.Where(x => x.Value < cutoff).Select(x => x.Key).ToList()) d.Snoozed.Remove(k);
            // Done marks for repeating events and reminders are only needed for recent times (an hourly one adds one each hour).
            foreach (var e in d.Events.Where(x => !string.IsNullOrEmpty(x.Repeat))) e.Done.RemoveAll(t => t < cutoff);
            // A one-time reminder that's long past is gone for good.
            d.Events.RemoveAll(e => e.JustReminder && string.IsNullOrEmpty(e.Repeat) && e.Start < cutoff);
            var data = ProtectedData.Protect(Encoding.UTF8.GetBytes(Storage.ToJson(d)), Entropy, DataProtectionScope.CurrentUser);
            string temp = file + ".saving";
            File.WriteAllBytes(temp, data);
            if (File.Exists(file)) { File.Copy(temp, file, true); File.Delete(temp); } else File.Move(temp, file);
        }

        public static string Key(CalendarEvent e, DateTime occurrence, string when) { return e.Id + "|" + occurrence.ToString("yyyyMMddHHmm") + "|" + when; }

        /// <summary>
        /// Reminders that should be showing now: their time has come, they haven't been answered or snoozed past now,
        /// and the event isn't long over (one missed while Fido was closed still shows, up to a day late).
        /// </summary>
        public static List<DueReminder> Due(CalendarData d, AppSettings app, DateTime now)
        {
            var list = new List<DueReminder>();
            var answered = new HashSet<string>(d.Answered);
            foreach (var e in d.Events)
            {
                if (e.Reminders.Count == 0) continue;
                // The latest time this event has come round, among those whose first reminder has gone off: only that
                // one matters. (A daily reminder missed yesterday isn't shown once today's has come.)
                DateTime? latest = null;
                var from = e.Repeat == Repeats.Hourly ? now.AddHours(-3) : now.AddDays(-2);
                for (int i = 0; i < 14; i++)
                {
                    var occ = e.NextOccurrence(from);
                    if (occ == null || occ.Value > now.AddDays(8)) break;
                    if (e.Reminders.Any(w => e.AlertTime(occ.Value, w, app) <= now)) latest = occ.Value;
                    from = e.AllDay ? occ.Value.Date.AddDays(1) : occ.Value.AddMinutes(1);
                }
                if (latest == null) continue;
                var o = latest.Value;
                if (e.Done.Contains(o)) continue;
                var end = e.AllDay ? o.Date.AddDays(1) : o.AddHours(1);
                if (now > end.AddDays(1) || (e.Repeat == Repeats.Hourly && now > o.AddHours(1))) continue;
                DueReminder best = null;
                foreach (var w in e.Reminders.Distinct())
                {
                    var at = e.AlertTime(o, w, app);
                    if (at > now) continue;
                    var r = new DueReminder { Event = e, Occurrence = o, When = w, AlertAt = at };
                    if (answered.Contains(r.Key)) continue;
                    DateTime until;
                    if (d.Snoozed.TryGetValue(r.Key, out until) && until > now) { best = null; break; }
                    if (best == null || at > best.AlertAt) best = r;
                }
                // A later reminder that's been answered covers the earlier ones too.
                if (best != null && e.Reminders.Any(w => e.AlertTime(o, w, app) > best.AlertAt && e.AlertTime(o, w, app) <= now && answered.Contains(Key(e, o, w)))) best = null;
                if (best != null) list.Add(best);
            }
            return list.OrderBy(r => r.Occurrence).ToList();
        }

        /// <summary>Marks every reminder up to now for that occurrence as answered, so earlier ones don't pop up after.</summary>
        public static void Answer(CalendarData d, DueReminder r, AppSettings app, DateTime now)
        {
            foreach (var w in r.Event.Reminders)
                if (r.Event.AlertTime(r.Occurrence, w, app) <= now) { var k = Key(r.Event, r.Occurrence, w); if (!d.Answered.Contains(k)) d.Answered.Add(k); d.Snoozed.Remove(k); }
        }

        public static void MarkDone(CalendarData d, DueReminder r, AppSettings app, DateTime now)
        {
            if (!r.Event.Done.Contains(r.Occurrence)) r.Event.Done.Add(r.Occurrence);
            Answer(d, r, app, now);
        }

        public static void Snooze(CalendarData d, DueReminder r, TimeSpan howLong, DateTime now) { d.Snoozed[r.Key] = now + howLong; }

        /// <summary>Events coming up (their next time), soonest first, up to a year ahead.</summary>
        public static List<KeyValuePair<CalendarEvent, DateTime>> Upcoming(CalendarData d, DateTime now, bool justReminders = false)
        {
            var list = new List<KeyValuePair<CalendarEvent, DateTime>>();
            foreach (var e in d.Events.Where(x => x.JustReminder == justReminders))
            {
                var o = e.NextOccurrence(e.AllDay ? now.Date : now);
                if (o != null && o.Value <= now.AddYears(1)) list.Add(new KeyValuePair<CalendarEvent, DateTime>(e, o.Value));
            }
            return list.OrderBy(x => x.Value).ToList();
        }

        public static List<CalendarEvent> Past(CalendarData d, DateTime now)
        {
            return d.Events.Where(e => !e.JustReminder && string.IsNullOrEmpty(e.Repeat) && (e.AllDay ? e.Start.Date < now.Date : e.Start < now)).OrderByDescending(e => e.Start).ToList();
        }
    }

    /// <summary>
    /// A reminder said in a sentence: "in 20 minutes, check the laundry", "take dinner out at 4", "tomorrow at 9 am call the vet",
    /// "in an hour and a half, feed the dog". What's left once the time is taken out is what to be reminded of.
    /// </summary>
    public static class QuickReminder
    {
        static Regex R(string p) { return new Regex(p, RegexOptions.IgnoreCase); }
        const string Num = @"(\d+(?:\.\d+)?|a|an|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|forty|forty-five|fifty|sixty|ninety|a couple of|a few)";
        static readonly Regex InRe = R(@"\b(?:in|after)\s+(?:(half an hour|half a hour|an hour and a half|a half hour)|" + Num + @"\s*(?:and a half\s+)?(minutes?|mins?|hours?|hrs?|days?|weeks?)(\s+and a half)?)\b");
        static readonly Regex AtRe = R(@"\b(?:at|by)\s+(?:(noon|midday|midnight)|(\d{1,2})(?::(\d{2}))?\s*(a\.?m\.?|p\.?m\.?)?)(?![\w:])|\b(noon|midnight|(\d{1,2})(?::(\d{2}))?\s*(a\.?m\.?|p\.?m\.?))(?![\w:])");
        static readonly Regex DayRe = R(@"\b(?:(day after tomorrow)|(tomorrow)|(today)|(tonight)|(?:on\s+|next\s+|this\s+)?(monday|tuesday|wednesday|thursday|friday|saturday|sunday))\b");

        static double Number(string w)
        {
            switch (w.ToLowerInvariant())
            {
                case "a": case "an": case "one": return 1; case "two": case "a couple of": return 2; case "three": case "a few": return 3; case "four": return 4; case "five": return 5;
                case "six": return 6; case "seven": return 7; case "eight": return 8; case "nine": return 9; case "ten": return 10; case "eleven": return 11; case "twelve": return 12;
                case "fifteen": return 15; case "twenty": return 20; case "thirty": return 30; case "forty": return 40; case "forty-five": return 45; case "fifty": return 50; case "sixty": return 60; case "ninety": return 90;
            }
            double n; return double.TryParse(w, NumberStyles.Float, CultureInfo.InvariantCulture, out n) ? n : 0;
        }

        /// <summary>False when no time could be found, or nothing is left to be reminded of.</summary>
        public static bool Parse(string text, DateTime now, out string what, out DateTime when)
        {
            what = null; when = DateTime.MinValue;
            string t = " " + (text ?? "").Trim() + " ";
            now = new DateTime(now.Year, now.Month, now.Day, now.Hour, now.Minute, 0);
            var m = InRe.Match(t);
            if (m.Success)
            {
                TimeSpan span;
                if (m.Groups[1].Success) span = m.Groups[1].Value.ToLowerInvariant().Contains("and a half") ? TimeSpan.FromMinutes(90) : TimeSpan.FromMinutes(30);
                else
                {
                    double n = Number(m.Groups[2].Value) + (m.Groups[4].Success || m.Value.ToLowerInvariant().Contains(" and a half ") ? 0.5 : 0);
                    string u = m.Groups[3].Value.ToLowerInvariant();
                    span = u.StartsWith("m") ? TimeSpan.FromMinutes(n) : u.StartsWith("h") ? TimeSpan.FromHours(n) : u.StartsWith("d") ? TimeSpan.FromDays(n) : TimeSpan.FromDays(7 * n);
                }
                if (span.TotalMinutes < 1) return false;
                when = now + TimeSpan.FromMinutes(Math.Round(span.TotalMinutes));
                t = t.Remove(m.Index, m.Length).Insert(m.Index, " ");
            }
            else
            {
                var d = DayRe.Match(t);
                var a = AtRe.Match(t);
                if (!a.Success && !d.Success) return false;
                DateTime day = now.Date; bool dayGiven = d.Success;
                if (d.Success)
                {
                    if (d.Groups[1].Success) day = now.Date.AddDays(2);
                    else if (d.Groups[2].Success) day = now.Date.AddDays(1);
                    else if (d.Groups[5].Success)
                    {
                        var want = (DayOfWeek)Enum.Parse(typeof(DayOfWeek), d.Groups[5].Value, true);
                        int ahead = ((int)want - (int)now.DayOfWeek + 7) % 7;
                        day = now.Date.AddDays(ahead == 0 ? 7 : ahead);
                    }
                }
                TimeSpan time;
                if (a.Success)
                {
                    string word = (a.Groups[1].Success ? a.Groups[1].Value : a.Groups[5].Value).ToLowerInvariant();
                    if (word == "noon" || word == "midday") time = new TimeSpan(12, 0, 0);
                    else if (word == "midnight") time = TimeSpan.Zero;
                    else
                    {
                        bool at = a.Groups[2].Success;
                        int h = int.Parse(at ? a.Groups[2].Value : a.Groups[6].Value);
                        int mi = (at ? a.Groups[3] : a.Groups[7]).Success ? int.Parse((at ? a.Groups[3] : a.Groups[7]).Value) : 0;
                        string ap = (at ? a.Groups[4] : a.Groups[8]).Value.ToLowerInvariant();
                        if (mi > 59 || h > 23) return false;
                        if (ap.StartsWith("p") && h < 12) h += 12;
                        else if (ap.StartsWith("a") && h == 12) h = 0;
                        else if (ap.Length == 0 && h >= 1 && h <= 12)
                        {
                            if (d.Success && d.Groups[4].Success && h < 12) h += 12;   // "tonight at 8"
                            else if (!dayGiven) { var guess = now.Date + new TimeSpan(h, mi, 0); if (guess <= now && h < 12) h += 12; }   // "at 4": the next 4 o'clock
                            else if (h >= 1 && h <= 6) h += 12;   // "tomorrow at 3" is more likely the afternoon
                        }
                        time = new TimeSpan(h, mi, 0);
                    }
                    t = t.Remove(a.Index, a.Length).Insert(a.Index, " ");
                    d = DayRe.Match(t);
                }
                else time = d.Groups[4].Success ? new TimeSpan(19, 0, 0) : new TimeSpan(9, 0, 0);   // "tomorrow, call the vet": in the morning
                when = day + time;
                if (!dayGiven && when <= now) when = when.AddDays(1);
                if (when <= now) return false;
                if (d.Success) t = t.Remove(d.Index, d.Length).Insert(d.Index, " ");
            }
            t = Regex.Replace(t, @"\s+", " ").Trim();
            t = Regex.Replace(t, @"^(?:please\s+)?(?:fido,?\s+)?(?:please\s+)?(?:remind me|reminder)\s*(?:to|that|about|of)?\b", "", RegexOptions.IgnoreCase).Trim();
            t = Regex.Replace(t, @"^[\s,:;-]+|[\s,:;-]+$", "");
            t = Regex.Replace(t, @"^(?:to|that|and|then)\s+", "", RegexOptions.IgnoreCase);
            t = Regex.Replace(t, @"\s+(?:to|on|at)$", "", RegexOptions.IgnoreCase).Trim().TrimEnd('.', '!', ',');
            t = Regex.Replace(t, @"\s+([,.!?])", "$1");
            if (t.Length == 0) return false;
            what = char.ToUpper(t[0]) + t.Substring(1);
            return true;
        }

        /// <summary>"at 4:00 PM today", "at 9:00 AM tomorrow", or the whole date further off.</summary>
        public static string WhenSaid(DateTime when, DateTime now)
        {
            if (when.Date == now.Date) return "at " + DateText.Time(when) + " today";
            if (when.Date == now.Date.AddDays(1)) return "at " + DateText.Time(when) + " tomorrow";
            return "on " + DateText.DateAndTime(when);
        }
    }

    /// <summary>A possible event found in what the user wrote.</summary>
    public class FoundEvent
    {
        public string Title; public DateTime Date; public TimeSpan? Time; public string Sentence;
        public DateTime When { get { return Date.Date + (Time ?? TimeSpan.Zero); } }
    }

    /// <summary>
    /// Finds future plans in an entry, like "Biscuit has a grooming appointment at 10:00 AM on December 30."
    /// Dates are read from the day the entry was written. Only plans still to come are offered.
    /// </summary>
    public static class EventFinder
    {
        static readonly string Months = "january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|jul|aug|sep|sept|oct|nov|dec";
        static readonly string Days = "monday|tuesday|wednesday|thursday|friday|saturday|sunday";

        static Regex R(string p) { return new Regex(p, RegexOptions.IgnoreCase); }

        static readonly Regex MonthDay = R(@"\b(?:on\s+)?(?:(?:" + Days + @"),?\s+)?(?:the\s+)?(" + Months + @")\.?\s+(\d{1,2})(?:st|nd|rd|th)?\b(?:,?\s+(\d{4})\b)?");
        static readonly Regex DayOfMonth = R(@"\b(?:on\s+)?(?:(?:" + Days + @"),?\s+)?(?:the\s+)?(\d{1,2})(?:st|nd|rd|th)?\s+(?:of\s+)?(" + Months + @")\b(?:,?\s+(\d{4})\b)?");
        static readonly Regex Numeric = R(@"\b(?:on\s+)?(\d{1,2})/(\d{1,2})(?:/(\d{2,4}))?\b");
        static readonly Regex TheNth = R(@"\b(?:on\s+)?the\s+(\d{1,2})(?:st|nd|rd|th)\b");
        static readonly Regex Relative = R(@"\b(tomorrow|tonight|today|day after tomorrow)\b");
        static readonly Regex Weekday = R(@"\b(?:(next|this|on)\s+)?(" + Days + @")\b");
        static readonly Regex InDays = R(@"\bin\s+(a|an|one|two|three|four|five|six|seven|\d{1,2})\s+(day|days|week|weeks)\b");
        static readonly Regex TimeRe = R(@"\b(?:at\s+|by\s+|around\s+)?(?:(noon|midday|midnight)|(\d{1,2})(?::(\d{2}))?\s*(a\.?m\.?|p\.?m\.?)|(?<=\bat\s)(\d{1,2}):(\d{2}))(?![\w/])");
        static readonly Regex Past = R(@"\b(was|were|went|did|had|saw|got|came|visited|met|called|finished|left|ate|celebrated|happened|played|watched|read|listened|talked|last|yesterday|ago|used to)\b");
        static readonly Regex Future = R(@"\b(will|going to|gonna|have to|has to|need to|needs to|is coming|are coming|next|tomorrow|tonight|plan|plans|planning|scheduled|appointment is|due)\b");
        static readonly Regex Sentences = new Regex(@"[^.!?\n]+[.!?]*");

        static int Num(string w)
        {
            switch (w.ToLowerInvariant()) { case "a": case "an": case "one": return 1; case "two": return 2; case "three": return 3; case "four": return 4; case "five": return 5; case "six": return 6; case "seven": return 7; }
            int n; return int.TryParse(w, out n) ? n : 0;
        }

        static int MonthOf(string s)
        {
            s = s.ToLowerInvariant().TrimEnd('.');
            string[] names = { "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec" };
            for (int i = 0; i < 12; i++) if (s.StartsWith(names[i])) return i + 1;
            return 0;
        }

        /// <summary>The date that day and month next falls on, from a reference day (this year, or next if it's passed).</summary>
        static DateTime? Upcoming(int month, int day, int year, DateTime from)
        {
            if (month < 1 || month > 12 || day < 1) return null;
            if (year > 0)
            {
                if (year < 100) year += 2000;
                return day <= DateTime.DaysInMonth(year, month) ? new DateTime(year, month, day) : (DateTime?)null;
            }
            for (int y = from.Year; y <= from.Year + 1; y++)
                if (day <= DateTime.DaysInMonth(y, month)) { var d = new DateTime(y, month, day); if (d >= from.Date) return d; }
            return null;
        }

        public static List<FoundEvent> Find(string text, DateTime written, DateTime now)
        {
            var found = new List<FoundEvent>();
            if (string.IsNullOrWhiteSpace(text)) return found;
            // "p.m." and "Dr." would otherwise end a sentence early.
            text = Regex.Replace(text, @"\b([ap])\.\s?m\.", "$1m", RegexOptions.IgnoreCase);
            text = Regex.Replace(text, @"\b(Dr|Mr|Mrs|Ms|St|Mt|Jr|Sr)\.", "$1", RegexOptions.IgnoreCase);
            foreach (Match sm in Sentences.Matches(text))
            {
                string sentence = sm.Value.Trim();
                if (sentence.Length < 4) continue;
                DateTime? date = null; Match dm = null;
                Match m;
                if ((m = MonthDay.Match(sentence)).Success) { date = Upcoming(MonthOf(m.Groups[1].Value), int.Parse(m.Groups[2].Value), m.Groups[3].Success ? int.Parse(m.Groups[3].Value) : 0, written); dm = m; }
                else if ((m = DayOfMonth.Match(sentence)).Success) { date = Upcoming(MonthOf(m.Groups[2].Value), int.Parse(m.Groups[1].Value), m.Groups[3].Success ? int.Parse(m.Groups[3].Value) : 0, written); dm = m; }
                else if ((m = Numeric.Match(sentence)).Success && !TimeRe.IsMatch(m.Value)) { date = Upcoming(int.Parse(m.Groups[1].Value), int.Parse(m.Groups[2].Value), m.Groups[3].Success ? int.Parse(m.Groups[3].Value) : 0, written); dm = m; }
                else if ((m = Relative.Match(sentence)).Success)
                {
                    string w = m.Groups[1].Value.ToLowerInvariant();
                    date = w == "tomorrow" ? written.Date.AddDays(1) : w == "day after tomorrow" ? written.Date.AddDays(2) : written.Date;
                    dm = m;
                }
                else if ((m = InDays.Match(sentence)).Success) { int n = Num(m.Groups[1].Value); date = written.Date.AddDays(m.Groups[2].Value.StartsWith("week", StringComparison.OrdinalIgnoreCase) ? 7 * n : n); dm = m; }
                else if ((m = TheNth.Match(sentence)).Success)
                {
                    int day = int.Parse(m.Groups[1].Value);
                    var start = new DateTime(written.Year, written.Month, 1);
                    for (int i = 0; i < 3 && date == null; i++) { var mo = start.AddMonths(i); if (day <= DateTime.DaysInMonth(mo.Year, mo.Month) && new DateTime(mo.Year, mo.Month, day) >= written.Date) date = new DateTime(mo.Year, mo.Month, day); }
                    dm = m;
                }
                else if ((m = Weekday.Match(sentence)).Success && (m.Groups[1].Success || Regex.IsMatch(sentence, @"\b(will|going to|have to|need to|appointment|meeting|plan|planning|gonna|is coming|are coming)\b", RegexOptions.IgnoreCase)))
                {
                    var want = (DayOfWeek)Array.IndexOf(Days.Split('|'), m.Groups[2].Value.ToLowerInvariant()) ;
                    // Monday is first in the list; DayOfWeek starts at Sunday.
                    want = (DayOfWeek)(((int)want + 1) % 7);
                    int ahead = ((int)want - (int)written.DayOfWeek + 7) % 7;
                    if (ahead == 0) ahead = 7;
                    date = written.Date.AddDays(ahead);
                    dm = m;
                }
                if (date == null) continue;
                // Writing about what already happened isn't a plan: "We went to the vet on Friday."
                if (Past.IsMatch(sentence) && !Future.IsMatch(sentence)) continue;
                // A day and month with no year, more than half a year away, is probably about the past.
                bool hasYear = (dm.Groups.Count > 3 && dm.Groups[3].Success) || Regex.IsMatch(dm.Value, @"\d{4}");
                if (!hasYear && (date.Value - written.Date).TotalDays > 183) continue;

                TimeSpan? time = null;
                var tm = TimeRe.Match(sentence);
                if (tm.Success)
                {
                    if (tm.Groups[1].Success) time = tm.Groups[1].Value.ToLowerInvariant() == "midnight" ? TimeSpan.Zero : new TimeSpan(12, 0, 0);
                    else if (tm.Groups[2].Success)
                    {
                        int h = int.Parse(tm.Groups[2].Value), mi = tm.Groups[3].Success ? int.Parse(tm.Groups[3].Value) : 0;
                        bool pm = tm.Groups[4].Value.StartsWith("p", StringComparison.OrdinalIgnoreCase);
                        if (h >= 1 && h <= 12 && mi < 60) time = new TimeSpan(h % 12 + (pm ? 12 : 0), mi, 0);
                    }
                    else if (tm.Groups[5].Success)
                    {
                        int h = int.Parse(tm.Groups[5].Value), mi = int.Parse(tm.Groups[6].Value);
                        if (h <= 23 && mi < 60) time = new TimeSpan(h >= 1 && h <= 6 ? h + 12 : h, mi, 0);   // "at 3:00" is more likely afternoon
                    }
                    if (time == null) tm = null;
                }
                if (dm.Value.ToLowerInvariant().Contains("tonight") && time == null) time = new TimeSpan(19, 0, 0);
                // "Today" with no time is usually about what's happening now, not a plan.
                if (dm.Value.Equals("today", StringComparison.OrdinalIgnoreCase) && time == null) continue;

                var when = date.Value.Date + (time ?? new TimeSpan(23, 59, 0));
                if (when <= now) continue;

                string title = sentence;
                if (tm != null && tm.Success) title = title.Remove(tm.Index, tm.Length).Insert(tm.Index, " ");
                int di = title.IndexOf(dm.Value, StringComparison.Ordinal);
                if (di >= 0) title = title.Remove(di, dm.Value.Length).Insert(di, " ");
                title = Regex.Replace(title, @"\s{2,}", " ").Trim();
                title = Regex.Replace(title, @"^(?:and|so|but|also|then|oh|well)\b[\s,]*", "", RegexOptions.IgnoreCase);
                title = Regex.Replace(title, @"(?:\s*\b(?:at|on|by|for|around|in)\b)+\s*([.!?,]*)$", "$1", RegexOptions.IgnoreCase);
                title = Regex.Replace(title, @"\s+([,.!?])", "$1").Trim().Trim(',', ' ').TrimEnd('.', '!', ' ');
                title = Regex.Replace(title, @",\s*$", "");
                title = Regex.Replace(title, @"\s+(?:is|are|will be|was)$", "", RegexOptions.IgnoreCase).Trim();
                if (title.Length == 0) title = "Event";
                title = char.ToUpper(title[0]) + title.Substring(1);
                found.Add(new FoundEvent { Title = title, Date = date.Value.Date, Time = time, Sentence = sentence });
            }
            return found;
        }
    }
}
