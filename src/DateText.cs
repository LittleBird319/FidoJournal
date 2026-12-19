// Fido - how dates and times are written and read.
// Dates are always shown the user's way: "Monday, July 4, 2005". Times: "12:00 AM", never seconds.

using System;
using System.Globalization;
using System.Text.RegularExpressions;

namespace Fido
{
    public static class DateText
    {
        static readonly CultureInfo En = CultureInfo.GetCultureInfo("en-US");
        static readonly string[] Months = { "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december" };

        public static string Date(DateTime d) { return d.ToString("dddd, MMMM d, yyyy", En); }
        public static string Time(DateTime t) { return t.ToString("h:mm tt", En); }
        public static string DateAndTime(DateTime d) { return Date(d) + ", " + Time(d); }
        public static string MonthYear(DateTime d) { return d.ToString("MMMM yyyy", En); }

        /// <summary>Drops seconds and smaller, so every time is to the minute.</summary>
        public static DateTime ToMinute(DateTime d) { return new DateTime(d.Year, d.Month, d.Day, d.Hour, d.Minute, 0, d.Kind); }

        // Some programs (Momento among them) put a narrow no-break space before AM and PM.
        static readonly Regex TimeRe = new Regex(@"^\s*(\d{1,2}):(\d{2})[\s\u00a0\u202f]*([AaPp])\.?[Mm]\.?\s*$");
        static readonly Regex Time24Re = new Regex(@"^\s*(\d{1,2}):(\d{2})\s*$");

        /// <summary>Reads a time like "6:15 PM", "6:15pm" or "18:15". False when it isn't a time on its own.</summary>
        public static bool TryTime(string s, out TimeSpan time)
        {
            time = TimeSpan.Zero;
            if (s == null) return false;
            var m = TimeRe.Match(s);
            if (m.Success)
            {
                int h = int.Parse(m.Groups[1].Value), min = int.Parse(m.Groups[2].Value);
                if (h < 1 || h > 12 || min > 59) return false;
                bool pm = char.ToLowerInvariant(m.Groups[3].Value[0]) == 'p';
                time = new TimeSpan(h % 12 + (pm ? 12 : 0), min, 0);
                return true;
            }
            m = Time24Re.Match(s);
            if (m.Success)
            {
                int h = int.Parse(m.Groups[1].Value), min = int.Parse(m.Groups[2].Value);
                if (h > 23 || min > 59) return false;
                time = new TimeSpan(h, min, 0);
                return true;
            }
            return false;
        }

        static readonly Regex LongDateRe = new Regex(@"^\s*(?:[A-Za-z]+,?\s+)?([A-Za-z]+)\.?\s+(\d{1,2})(?:st|nd|rd|th)?,?\s+(\d{4})\s*$");
        static readonly Regex DayFirstRe = new Regex(@"^\s*(?:[A-Za-z]+,?\s+)?(\d{1,2})\s+([A-Za-z]+)\.?,?\s+(\d{4})\s*$");
        static readonly Regex NumericRe = new Regex(@"^\s*(\d{1,2})[/\-.](\d{1,2})[/\-.](\d{2}|\d{4})\s*$");
        static readonly Regex IsoRe = new Regex(@"^\s*(\d{4})-(\d{1,2})-(\d{1,2})\s*$");

        static int Month(string name)
        {
            name = name.ToLowerInvariant();
            if (name.Length < 3) return 0;
            for (int i = 0; i < 12; i++) if (Months[i].StartsWith(name)) return i + 1;
            return 0;
        }

        static bool Make(int y, int m, int d, out DateTime date)
        {
            date = DateTime.MinValue;
            if (m < 1 || m > 12 || d < 1 || y < 1 || y > 9999 || d > DateTime.DaysInMonth(y, m)) return false;
            date = new DateTime(y, m, d);
            return true;
        }

        /// <summary>
        /// Reads a date written on its own line or typed by the user: "Monday, July 4, 2005", "July 4 2005",
        /// "19 March 2024", "7/4/2005", "2005-07-04", "today", "yesterday". The weekday, if written, isn't checked.
        /// </summary>
        public static bool TryDate(string s, DateTime today, out DateTime date) { return TryDate(s, today, true, out date); }

        /// <summary>A date written out in a file: as TryDate, but words like "today" don't count.</summary>
        public static bool TryWrittenDate(string s, out DateTime date) { return TryDate(s, DateTime.Today, false, out date); }

        static bool TryDate(string s, DateTime today, bool words, out DateTime date)
        {
            date = DateTime.MinValue;
            if (string.IsNullOrWhiteSpace(s)) return false;
            string t = s.Trim().ToLowerInvariant();
            if (words)
            {
                if (t == "today") { date = today.Date; return true; }
                if (t == "yesterday") { date = today.Date.AddDays(-1); return true; }
                if (t == "tomorrow") { date = today.Date.AddDays(1); return true; }
                int py, pm, pd;
                if (TryPartial(s, out py, out pm, out pd) == Partial.MonthDay) return Make(today.Year, pm, pd, out date);
            }
            var m = LongDateRe.Match(s);
            if (m.Success) { int mo = Month(m.Groups[1].Value); return mo > 0 && Make(int.Parse(m.Groups[3].Value), mo, int.Parse(m.Groups[2].Value), out date); }
            m = DayFirstRe.Match(s);
            if (m.Success) { int mo = Month(m.Groups[2].Value); return mo > 0 && Make(int.Parse(m.Groups[3].Value), mo, int.Parse(m.Groups[1].Value), out date); }
            m = IsoRe.Match(s);
            if (m.Success) return Make(int.Parse(m.Groups[1].Value), int.Parse(m.Groups[2].Value), int.Parse(m.Groups[3].Value), out date);
            m = NumericRe.Match(s);
            if (m.Success)
            {
                int y = int.Parse(m.Groups[3].Value);
                if (y < 100) y += y > (today.Year % 100) + 1 ? 1900 : 2000;
                return Make(y, int.Parse(m.Groups[1].Value), int.Parse(m.Groups[2].Value), out date);
            }
            return false;
        }

        public enum Partial { None, MonthDay, MonthYear, Month, Year }
        static readonly Regex MonthDayRe = new Regex(@"^\s*([A-Za-z]+)\.?\s+(\d{1,2})(?:st|nd|rd|th)?\s*$");
        static readonly Regex DayMonthRe = new Regex(@"^\s*(\d{1,2})(?:st|nd|rd|th)?\s+(?:of\s+)?([A-Za-z]+)\.?\s*$");
        static readonly Regex NumMonthDayRe = new Regex(@"^\s*(\d{1,2})[/\-](\d{1,2})\s*$");
        static readonly Regex MonthYearRe = new Regex(@"^\s*([A-Za-z]+)\.?,?\s+(\d{4})\s*$");
        static readonly Regex NumMonthYearRe = new Regex(@"^\s*(\d{1,2})[/\-](\d{4})\s*$");
        static readonly Regex YearRe = new Regex(@"^\s*(\d{4})\s*$");
        static readonly Regex MonthRe = new Regex(@"^\s*([A-Za-z]+)\.?\s*$");

        /// <summary>
        /// A date with something left out, for going to a date: "March 19" or "3/19" (no year), "March 2019",
        /// "March" or "2019". None when it's a whole date or can't be read.
        /// </summary>
        public static Partial TryPartial(string s, out int year, out int month, out int day)
        {
            year = month = day = 0;
            if (string.IsNullOrWhiteSpace(s)) return Partial.None;
            Match m;
            if ((m = MonthDayRe.Match(s)).Success && (month = Month(m.Groups[1].Value)) > 0) { day = int.Parse(m.Groups[2].Value); return day >= 1 && day <= DateTime.DaysInMonth(2000, month) ? Partial.MonthDay : Partial.None; }
            if ((m = DayMonthRe.Match(s)).Success && (month = Month(m.Groups[2].Value)) > 0) { day = int.Parse(m.Groups[1].Value); return day >= 1 && day <= DateTime.DaysInMonth(2000, month) ? Partial.MonthDay : Partial.None; }
            if ((m = NumMonthDayRe.Match(s)).Success) { month = int.Parse(m.Groups[1].Value); day = int.Parse(m.Groups[2].Value); return month >= 1 && month <= 12 && day >= 1 && day <= DateTime.DaysInMonth(2000, month) ? Partial.MonthDay : Partial.None; }
            if ((m = MonthYearRe.Match(s)).Success && (month = Month(m.Groups[1].Value)) > 0) { year = int.Parse(m.Groups[2].Value); return year >= 1 ? Partial.MonthYear : Partial.None; }
            if ((m = NumMonthYearRe.Match(s)).Success) { month = int.Parse(m.Groups[1].Value); year = int.Parse(m.Groups[2].Value); return month >= 1 && month <= 12 && year >= 1 ? Partial.MonthYear : Partial.None; }
            if ((m = YearRe.Match(s)).Success) { year = int.Parse(m.Groups[1].Value); return year >= 1 && year < 9999 ? Partial.Year : Partial.None; }
            if ((m = MonthRe.Match(s)).Success && (month = Month(m.Groups[1].Value)) > 0) return Partial.Month;
            month = 0;
            return Partial.None;
        }

        /// <summary>English plurals, never "1 entries": Count(1, "entry", "entries") is "1 entry".</summary>
        public static string Count(int n, string one, string many) { return n.ToString("N0", En) + " " + (n == 1 ? one : many); }
    }
}
