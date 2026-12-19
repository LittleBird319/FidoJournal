// Fido - entries by email, from a Gmail address used only for Fido.
// Fido signs in to Gmail with an app password (made in the Google account's settings) over IMAP, reads new mail,
// and turns mail from the user's own addresses into entries. Mail from anyone else is never added.
// Audio attachments (voice memos) wait in the inbox to be checked, like voice messages from Telegram.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Security;
using System.Net.Sockets;
using System.Text;
using System.Text.RegularExpressions;

namespace Fido
{
    public class MailPart { public string ContentType = "text/plain", Charset, FileName; public byte[] Data; public bool IsAttachment; }

    public class MailMessage
    {
        public Dictionary<string, string> Headers = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        public string Subject = "", From = "", FromAddress = "", MessageId = "", Body = "";
        public DateTime Date = DateTime.Now;
        public List<MailPart> Attachments = new List<MailPart>();
    }

    public static class Mime
    {
        static readonly Encoding Latin1 = Encoding.GetEncoding(28591);

        static Encoding Charset(string name)
        {
            try { return string.IsNullOrEmpty(name) ? Encoding.UTF8 : Encoding.GetEncoding(name.Trim('"', ' ')); } catch { return Encoding.UTF8; }
        }

        /// <summary>Headers and body of one MIME part. Header lines that continue on the next line are joined.</summary>
        static void Split(byte[] raw, out Dictionary<string, string> headers, out byte[] body)
        {
            headers = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            string text = Latin1.GetString(raw);
            int end = text.IndexOf("\r\n\r\n", StringComparison.Ordinal); int skip = 4;
            int lfEnd = text.IndexOf("\n\n", StringComparison.Ordinal);
            if (end < 0 || (lfEnd >= 0 && lfEnd < end)) { end = lfEnd; skip = 2; }
            string head = end < 0 ? text : text.Substring(0, end);
            body = end < 0 ? new byte[0] : raw.Skip(end + skip).ToArray();
            string current = null; bool repeated = false;
            foreach (var line in head.Replace("\r\n", "\n").Split('\n'))
            {
                if (line.Length > 0 && (line[0] == ' ' || line[0] == '\t')) { if (current != null && !repeated) headers[current] += " " + line.Trim(); continue; }
                int c = line.IndexOf(':');
                if (c <= 0) { current = null; continue; }
                current = line.Substring(0, c).Trim();
                repeated = headers.ContainsKey(current);   // the first of a repeated header counts
                if (!repeated) headers[current] = line.Substring(c + 1).Trim();
            }
        }

        static string Param(string header, string name)
        {
            if (header == null) return null;
            var m = Regex.Match(header, @"(?:^|;)\s*" + name + @"\*?\s*=\s*(?:""([^""]*)""|([^;\s]*))", RegexOptions.IgnoreCase);
            if (!m.Success) return null;
            string v = m.Groups[1].Success ? m.Groups[1].Value : m.Groups[2].Value;
            // name*=utf-8''encoded%20words
            var ext = Regex.Match(v, @"^([\w-]+)'[\w-]*'(.*)$");
            if (ext.Success) try { return Uri.UnescapeDataString(ext.Groups[2].Value); } catch { }
            return DecodeWords(v);
        }

        /// <summary>Encoded words in headers, like =?UTF-8?B?...?= or =?iso-8859-1?Q?...?=.</summary>
        public static string DecodeWords(string s)
        {
            if (string.IsNullOrEmpty(s)) return s ?? "";
            s = Regex.Replace(s, @"\?=\s+=\?", "?==?");
            return Regex.Replace(s, @"=\?([^?]+)\?([BbQq])\?([^?]*)\?=", m =>
            {
                var enc = Charset(m.Groups[1].Value);
                try
                {
                    if (m.Groups[2].Value.ToUpperInvariant() == "B") return enc.GetString(Convert.FromBase64String(m.Groups[3].Value));
                    return enc.GetString(QuotedPrintable(m.Groups[3].Value.Replace('_', ' ')));
                }
                catch { return m.Value; }
            });
        }

        public static byte[] QuotedPrintable(string s)
        {
            var bytes = new List<byte>();
            s = Regex.Replace(s, "=\r?\n", "");
            for (int i = 0; i < s.Length; i++)
            {
                if (s[i] == '=' && i + 2 < s.Length && Uri.IsHexDigit(s[i + 1]) && Uri.IsHexDigit(s[i + 2])) { bytes.Add(Convert.ToByte(s.Substring(i + 1, 2), 16)); i += 2; }
                else bytes.Add((byte)s[i]);
            }
            return bytes.ToArray();
        }

        static byte[] Decode(byte[] body, string transfer)
        {
            string t = (transfer ?? "").Trim().ToLowerInvariant();
            if (t == "base64") { try { return Convert.FromBase64String(Regex.Replace(Latin1.GetString(body), @"[^A-Za-z0-9+/=]", "")); } catch { return body; } }
            if (t == "quoted-printable") return QuotedPrintable(Latin1.GetString(body));
            return body;
        }

        public static MailMessage Parse(byte[] raw)
        {
            var msg = new MailMessage();
            Dictionary<string, string> h; byte[] body;
            Split(raw, out h, out body);
            msg.Headers = h;
            string v;
            if (h.TryGetValue("Subject", out v)) msg.Subject = DecodeWords(v).Trim();
            if (h.TryGetValue("From", out v)) { msg.From = DecodeWords(v).Trim(); var a = Regex.Match(msg.From, @"[\w.+'-]+@[\w.-]+"); msg.FromAddress = a.Success ? a.Value.ToLowerInvariant() : ""; }
            if (h.TryGetValue("Message-ID", out v)) msg.MessageId = v.Trim();
            if (h.TryGetValue("Date", out v)) msg.Date = ParseDate(v) ?? DateTime.Now;
            var texts = new List<KeyValuePair<string, string>>();
            Walk(h, body, msg, texts, 0);
            var plains = texts.Where(t => t.Key == "text/plain").Select(t => Tidy(t.Value)).Where(t => t.Length > 0).ToList();
            if (plains.Count > 0) msg.Body = string.Join("\n\n", plains);
            else { var html = texts.FirstOrDefault(t => t.Key == "text/html"); msg.Body = html.Value == null ? "" : HtmlText(html.Value); }
            msg.Body = Tidy(msg.Body);
            return msg;
        }

        static void Walk(Dictionary<string, string> h, byte[] body, MailMessage msg, List<KeyValuePair<string, string>> texts, int depth)
        {
            string ct; h.TryGetValue("Content-Type", out ct); ct = ct ?? "text/plain";
            string type = ct.Split(';')[0].Trim().ToLowerInvariant();
            string cd; h.TryGetValue("Content-Disposition", out cd);
            string te; h.TryGetValue("Content-Transfer-Encoding", out te);
            if (type.StartsWith("multipart/") && depth < 10)
            {
                string boundary = Param(ct, "boundary");
                if (string.IsNullOrEmpty(boundary)) return;
                string text = Latin1.GetString(body);
                var parts = text.Split(new[] { "--" + boundary }, StringSplitOptions.None);
                for (int i = 1; i < parts.Length; i++)
                {
                    string p = parts[i];
                    if (p.StartsWith("--")) break;
                    p = p.TrimStart('\r', '\n');
                    if (p.EndsWith("\r\n")) p = p.Substring(0, p.Length - 2); else if (p.EndsWith("\n")) p = p.Substring(0, p.Length - 1);
                    Dictionary<string, string> ph; byte[] pb;
                    Split(Latin1.GetBytes(p), out ph, out pb);
                    Walk(ph, pb, msg, texts, depth + 1);
                }
                return;
            }
            if (type == "message/rfc822" && depth < 10)
            {
                // A forwarded message attached whole: take its words.
                var inner = Parse(Decode(body, te));
                texts.Add(new KeyValuePair<string, string>("text/plain", "Forwarded message from " + inner.From + (inner.Subject.Length > 0 ? ", subject: " + inner.Subject : "") + "\n\n" + inner.Body));
                return;
            }
            string name = Param(cd, "filename") ?? Param(ct, "name");
            bool attachment = (cd ?? "").Trim().StartsWith("attachment", StringComparison.OrdinalIgnoreCase) || (name != null && !type.StartsWith("text/"));
            var data = Decode(body, te);
            if (!attachment && (type == "text/plain" || type == "text/html"))
            {
                texts.Add(new KeyValuePair<string, string>(type, Charset(Param(ct, "charset")).GetString(data)));
                return;
            }
            if (type.StartsWith("audio/") || type.StartsWith("image/") || type == "video/mp4" || (name != null && Regex.IsMatch(name, @"\.(m4a|mp3|wav|aac|ogg|opus|amr|3gp|jpg|jpeg|png|gif|heic)$", RegexOptions.IgnoreCase)))
                msg.Attachments.Add(new MailPart { ContentType = type, FileName = name ?? ("attachment" + Extension(type)), Data = data, IsAttachment = true });
        }

        public static string Extension(string type)
        {
            switch (type) { case "audio/mpeg": return ".mp3"; case "audio/mp4": case "audio/x-m4a": case "audio/m4a": return ".m4a"; case "audio/wav": case "audio/x-wav": return ".wav"; case "audio/ogg": return ".ogg"; case "audio/aac": return ".aac"; case "image/png": return ".png"; case "image/gif": return ".gif"; default: return type.StartsWith("image/") ? ".jpg" : ".dat"; }
        }

        public static bool IsAudio(MailPart p) { return p.ContentType.StartsWith("audio/") || p.ContentType == "video/mp4" || Regex.IsMatch(p.FileName ?? "", @"\.(m4a|mp3|wav|aac|ogg|opus|amr|3gp)$", RegexOptions.IgnoreCase); }

        public static DateTime? ParseDate(string v)
        {
            v = Regex.Replace(v ?? "", @"\s*\([^)]*\)\s*$", "").Trim();
            v = Regex.Replace(v, @"^[A-Za-z]{3},\s*", "");
            string[] formats = { "d MMM yyyy HH:mm:ss zzz", "d MMM yyyy HH:mm zzz", "dd MMM yyyy HH:mm:ss zzz" };
            var m = Regex.Match(v, @"^(.*\d{2}:\d{2}(?::\d{2})?)\s+([+-]\d{2})(\d{2})$");
            if (m.Success) v = m.Groups[1].Value + " " + m.Groups[2].Value + ":" + m.Groups[3].Value;
            else v = Regex.Replace(v, @"\s+(GMT|UT|UTC)$", " +00:00");
            DateTimeOffset dto;
            if (DateTimeOffset.TryParseExact(v, formats, CultureInfo.InvariantCulture, DateTimeStyles.AllowWhiteSpaces, out dto)) return DateText.ToMinute(dto.LocalDateTime);
            return null;
        }

        public static string HtmlText(string html)
        {
            string s = Regex.Replace(html, @"<(script|style)[^>]*>.*?</\1>", "", RegexOptions.IgnoreCase | RegexOptions.Singleline);
            s = Regex.Replace(s, @"<br\s*/?>|</p>|</div>|</li>", "\n", RegexOptions.IgnoreCase);
            s = Regex.Replace(s, "<[^>]+>", "");
            return WebUtility.HtmlDecode(s);
        }

        /// <summary>The words without the email furniture: the signature after "-- " and quoted earlier mail.</summary>
        public static string Tidy(string body)
        {
            var lines = (body ?? "").Replace("\r\n", "\n").Split('\n').ToList();
            int sig = lines.FindIndex(l => l == "-- " || l == "--");
            if (sig >= 0) lines = lines.Take(sig).ToList();
            int quoted = lines.FindIndex(l => Regex.IsMatch(l, @"^On .+wrote:\s*$"));
            if (quoted > 0) lines = lines.Take(quoted).ToList();
            lines = lines.Where(l => !l.StartsWith(">")).ToList();
            string s = string.Join("\n", lines);
            s = Regex.Replace(s, @"\n{3,}", "\n\n");
            s = Regex.Replace(s, @"(?m)^Sent from my .*$", "");
            return s.Trim();
        }
    }

    /// <summary>Just enough of IMAP to read new mail and mark it read.</summary>
    public class Imap : IDisposable
    {
        readonly TcpClient _tcp; readonly Stream _s; int _tag;
        static readonly Encoding Latin1 = Encoding.GetEncoding(28591);

        public Imap(string host, int port, bool tls = true)
        {
            _tcp = new TcpClient();
            _tcp.ReceiveTimeout = 60000; _tcp.SendTimeout = 60000;
            _tcp.Connect(host, port);
            Stream s = _tcp.GetStream();
            if (tls) { var ssl = new SslStream(s, false); ssl.AuthenticateAsClient(host); s = ssl; }
            _s = new BufferedStream(s);
            ReadLine();   // the greeting
        }

        byte[] ReadLineBytes()
        {
            var ms = new MemoryStream();
            int b;
            while ((b = _s.ReadByte()) >= 0)
            {
                if (b == '\n') break;
                if (b != '\r') ms.WriteByte((byte)b);
            }
            if (b < 0 && ms.Length == 0) throw new IOException("The mail server closed the connection.");
            return ms.ToArray();
        }

        string ReadLine() { return Latin1.GetString(ReadLineBytes()); }

        static string Quote(string s) { return "\"" + (s ?? "").Replace("\\", "\\\\").Replace("\"", "\\\"") + "\""; }

        /// <summary>Sends a command and reads to its tagged answer. Returns the untagged lines; literal data goes to literals.</summary>
        List<string> Command(string command, List<byte[]> literals = null)
        {
            string tag = "F" + (++_tag);
            var bytes = Encoding.UTF8.GetBytes(tag + " " + command + "\r\n");
            _s.Write(bytes, 0, bytes.Length); _s.Flush();
            var lines = new List<string>();
            while (true)
            {
                string line = ReadLine();
                var lit = Regex.Match(line, @"\{(\d+)\}$");
                if (lit.Success)
                {
                    int n = int.Parse(lit.Groups[1].Value);
                    var data = new byte[n]; int got = 0;
                    while (got < n) { int r = _s.Read(data, got, n - got); if (r <= 0) throw new IOException("The mail server closed the connection."); got += r; }
                    if (literals != null) literals.Add(data);
                    line += " " + ReadLine();
                }
                if (line.StartsWith(tag + " "))
                {
                    string rest = line.Substring(tag.Length + 1);
                    if (!rest.StartsWith("OK", StringComparison.OrdinalIgnoreCase)) throw new ImapException(rest.Length > 3 ? rest.Substring(3).Trim() : rest);
                    return lines;
                }
                lines.Add(line);
            }
        }

        public void Login(string user, string password) { Command("LOGIN " + Quote(user) + " " + Quote(password)); }
        public void Select(string mailbox) { Command("SELECT " + Quote(mailbox)); }

        public List<long> Unseen()
        {
            var ids = new List<long>();
            foreach (var l in Command("UID SEARCH UNSEEN"))
                if (l.StartsWith("* SEARCH", StringComparison.OrdinalIgnoreCase))
                    foreach (var p in l.Substring(8).Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries)) { long id; if (long.TryParse(p, out id)) ids.Add(id); }
            return ids;
        }

        /// <summary>The whole message, without marking it read.</summary>
        public byte[] Fetch(long uid)
        {
            var lits = new List<byte[]>();
            Command("UID FETCH " + uid + " (BODY.PEEK[])", lits);
            return lits.OrderByDescending(x => x.Length).FirstOrDefault() ?? new byte[0];
        }

        public void MarkRead(long uid) { Command("UID STORE " + uid + " +FLAGS (\\Seen)"); }

        public void Dispose()
        {
            try { Command("LOGOUT"); } catch { }
            try { _s.Dispose(); } catch { }
            try { _tcp.Close(); } catch { }
        }
    }

    public class ImapException : Exception { public ImapException(string m) : base(m) { } }

    public static class Gmail
    {
        public const string Host = "imap.gmail.com"; public const int Port = 993;

        /// <summary>The addresses mail is accepted from, written any way ("Me <me@x.com>, other@y.com").</summary>
        public static List<string> Addresses(string typed)
        {
            return Regex.Matches(typed ?? "", @"[\w.+'-]+@[\w.-]+\.\w+").Cast<Match>().Select(m => m.Value.ToLowerInvariant()).Distinct().ToList();
        }

        public static bool Allowed(MailMessage m, IEnumerable<string> allowed) { return allowed.Contains(m.FromAddress); }

        public static string Key(MailMessage m) { return "email:" + (m.MessageId.Length > 0 ? m.MessageId : m.Date.ToString("s") + "|" + m.Subject); }

        /// <summary>What an email becomes: its subject (unless it's just a word like "entry") and its words.</summary>
        public static string EntryText(MailMessage m)
        {
            string subject = m.Subject;
            if (Regex.IsMatch(subject, @"^(re:|fwd?:)?\s*(entry|journal|diary|fido|note|no subject)?\s*$", RegexOptions.IgnoreCase)) subject = "";
            subject = Regex.Replace(subject, @"^(fwd?|fw):\s*", "", RegexOptions.IgnoreCase).Trim();
            string body = m.Body.Trim();
            if (subject.Length == 0) return body;
            if (body.Length == 0) return subject;
            return subject + "\n\n" + body;
        }
    }
}
