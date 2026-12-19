// Fido - telling whether two entries are the same, so imports never make duplicates.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace Fido
{
    public static class Fingerprint
    {
        static readonly Regex Spaces = new Regex(@"\s+");

        /// <summary>
        /// Text with the small differences between programs taken out: curly and straight quotes, kinds of space,
        /// line breaks, capital letters. Two copies of the same entry give the same normal text.
        /// </summary>
        public static string Normal(string text)
        {
            if (text == null) return "";
            var sb = new StringBuilder(text.Length);
            foreach (char c in text)
            {
                switch (c)
                {
                    case '\u2018': case '\u2019': case '\u201b': case '\u2032': sb.Append('\''); break;
                    case '\u201c': case '\u201d': case '\u201f': case '\u2033': sb.Append('"'); break;
                    case '\u2013': case '\u2014': sb.Append('-'); break;
                    case '\u2026': sb.Append("..."); break;
                    case '\u00a0': case '\u202f': case '\u2009': case '\t': sb.Append(' '); break;
                    default: sb.Append(c); break;
                }
            }
            return Spaces.Replace(sb.ToString(), " ").Trim().ToLowerInvariant();
        }

        /// <summary>The same date, time (to the minute) and text always give the same fingerprint.</summary>
        public static string Of(DateTime when, string text)
        {
            string key = when.ToString("yyyy-MM-dd HH:mm") + "|" + Normal(text);
            using (var sha = SHA256.Create())
            {
                var sb = new StringBuilder();
                foreach (var b in sha.ComputeHash(Encoding.UTF8.GetBytes(key))) sb.Append(b.ToString("x2"));
                return sb.ToString();
            }
        }

        static HashSet<string> Words(string normal)
        {
            return new HashSet<string>(Regex.Split(normal, @"[^\p{L}\p{N}']+").Where(w => w.Length > 0));
        }

        /// <summary>
        /// Nearly the same text: one copy holds the other (a program added or cut a line), or nine words in ten
        /// are shared. Used to ask the user about entries on the same day that aren't exact copies.
        /// </summary>
        public static bool Similar(string a, string b)
        {
            string na = Normal(a), nb = Normal(b);
            if (na.Length == 0 || nb.Length == 0) return false;
            if (na == nb) return true;
            if (Math.Min(na.Length, nb.Length) >= 20 && (na.Contains(nb) || nb.Contains(na))) return true;
            var wa = Words(na); var wb = Words(nb);
            if (wa.Count < 4 || wb.Count < 4) return false;
            int shared = wa.Count(wb.Contains);
            return shared >= 0.9 * Math.Max(wa.Count, wb.Count);
        }
    }
}
