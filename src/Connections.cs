// Fido - bringing entries in from Mastodon and Telegram.
// Sign-in details (tokens) are kept locked with Windows' protection for this Windows account, never in plain text.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Threading;
using System.Runtime.Serialization;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace Fido
{
    /// <summary>Keeps a secret locked to this Windows account.</summary>
    public static class Secret
    {
        static readonly byte[] Entropy = Encoding.UTF8.GetBytes("Fido secret");
        public static string Protect(string plain)
        {
            if (string.IsNullOrEmpty(plain)) return null;
            return Convert.ToBase64String(ProtectedData.Protect(Encoding.UTF8.GetBytes(plain), Entropy, DataProtectionScope.CurrentUser));
        }
        public static string Unprotect(string locked)
        {
            if (string.IsNullOrEmpty(locked)) return null;
            try { return Encoding.UTF8.GetString(ProtectedData.Unprotect(Convert.FromBase64String(locked), Entropy, DataProtectionScope.CurrentUser)); }
            catch { return null; }
        }
    }

    public static class Net
    {
        static Net() { ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12; }

        public static string Agent { get { return "Fido/" + typeof(Net).Assembly.GetName().Version; } }

        /// <summary>A web request. Returns the body and, through links, the "Link" header (for the next page).</summary>
        public static string Get(string url, string bearer, out string link, int timeoutMs = 30000)
        {
            var r = (HttpWebRequest)WebRequest.Create(url);
            r.UserAgent = Agent; r.Timeout = timeoutMs; r.ReadWriteTimeout = timeoutMs;
            if (bearer != null) r.Headers[HttpRequestHeader.Authorization] = "Bearer " + bearer;
            // The timeouts above apply to each wait; this one stops the whole request, so a reply that trickles in forever can't hang Fido.
            using (var deadline = new Timer(x => { try { r.Abort(); } catch { } }, null, timeoutMs * 2, Timeout.Infinite))
            using (var resp = (HttpWebResponse)r.GetResponse())
            using (var s = new StreamReader(resp.GetResponseStream(), Encoding.UTF8))
            {
                link = resp.Headers["Link"];
                return s.ReadToEnd();
            }
        }

        public static string Get(string url, string bearer = null, int timeoutMs = 30000) { string l; return Get(url, bearer, out l, timeoutMs); }

        /// <summary>A web page the way a browser asks for it (many sites turn away unknown programs). Throws a plain-words reason on failure.</summary>
        public static string GetPage(string url, int timeoutMs = 20000)
        {
            try
            {
                var r = (HttpWebRequest)WebRequest.Create(url);
                r.UserAgent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";
                r.Accept = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
                r.Headers[HttpRequestHeader.AcceptLanguage] = "en-US,en;q=0.9";
                r.AutomaticDecompression = DecompressionMethods.GZip | DecompressionMethods.Deflate;
                r.Timeout = timeoutMs; r.ReadWriteTimeout = timeoutMs;
                using (var deadline = new Timer(x => { try { r.Abort(); } catch { } }, null, timeoutMs, Timeout.Infinite))   // the whole request, not each wait
                using (var resp = (HttpWebResponse)r.GetResponse())
                using (var st = resp.GetResponseStream())
                using (var rd = new StreamReader(st, Encoding.UTF8))
                {
                    var sb = new StringBuilder(); var buf = new char[8192]; int n;
                    while ((n = rd.Read(buf, 0, buf.Length)) > 0) { sb.Append(buf, 0, n); if (sb.Length > 3000000) break; }   // a page is never bigger than this to Fido
                    return sb.ToString();
                }
            }
            catch (WebException ex)
            {
                var hr = ex.Response as HttpWebResponse;
                throw new Exception(hr != null ? "the site answered with error " + (int)hr.StatusCode : "the site couldn't be reached (" + ex.Status + ")");
            }
        }

        public static string Post(string url, IDictionary<string, string> form, string bearer = null)
        {
            var r = (HttpWebRequest)WebRequest.Create(url);
            r.UserAgent = Agent; r.Method = "POST"; r.ContentType = "application/x-www-form-urlencoded"; r.Timeout = 30000;
            if (bearer != null) r.Headers[HttpRequestHeader.Authorization] = "Bearer " + bearer;
            var body = Encoding.UTF8.GetBytes(string.Join("&", form.Select(kv => Uri.EscapeDataString(kv.Key) + "=" + Uri.EscapeDataString(kv.Value ?? ""))));
            r.ContentLength = body.Length;
            using (var s = r.GetRequestStream()) s.Write(body, 0, body.Length);
            using (var resp = (HttpWebResponse)r.GetResponse())
            using (var s = new StreamReader(resp.GetResponseStream(), Encoding.UTF8)) return s.ReadToEnd();
        }

        public static byte[] Download(string url, int maxBytes = 50 * 1024 * 1024)
        {
            var r = (HttpWebRequest)WebRequest.Create(url);
            r.UserAgent = Agent; r.Timeout = 60000;
            using (var resp = r.GetResponse())
            using (var s = resp.GetResponseStream())
            using (var ms = new MemoryStream())
            {
                var buf = new byte[65536]; int n;
                while ((n = s.Read(buf, 0, buf.Length)) > 0) { ms.Write(buf, 0, n); if (ms.Length > maxBytes) throw new InvalidDataException("The file is too big."); }
                return ms.ToArray();
            }
        }

        /// <summary>The address marked rel="next" in a Link header, or null.</summary>
        public static string NextLink(string link)
        {
            if (string.IsNullOrEmpty(link)) return null;
            foreach (var part in link.Split(','))
            {
                var m = Regex.Match(part, "<([^>]+)>\\s*;\\s*rel=\"?next\"?");
                if (m.Success) return m.Groups[1].Value;
            }
            return null;
        }
    }

    // ---------------- Mastodon ----------------

    [DataContract] public class MastodonAccount { [DataMember(Name = "acct")] public string Acct; [DataMember(Name = "display_name")] public string DisplayName; [DataMember(Name = "username")] public string Username; }
    [DataContract] public class MastodonMedia { [DataMember(Name = "type")] public string Type; [DataMember(Name = "url")] public string Url; [DataMember(Name = "description")] public string Description; }
    [DataContract]
    public class MastodonStatus
    {
        [DataMember(Name = "id")] public string Id;
        [DataMember(Name = "created_at")] public string CreatedAt;
        [DataMember(Name = "content")] public string Content;
        [DataMember(Name = "spoiler_text")] public string SpoilerText;
        [DataMember(Name = "url")] public string Url;
        [DataMember(Name = "uri")] public string Uri;
        [DataMember(Name = "account")] public MastodonAccount Account;
        [DataMember(Name = "media_attachments")] public List<MastodonMedia> Media;
    }
    [DataContract] class MastodonApp { [DataMember(Name = "client_id")] public string ClientId; [DataMember(Name = "client_secret")] public string ClientSecret; }
    [DataContract] class MastodonToken { [DataMember(Name = "access_token")] public string AccessToken; }

    public static class Mastodon
    {
        public const string Scopes = "read:accounts read:bookmarks read:favourites";
        const string Oob = "urn:ietf:wg:oauth:2.0:oob";

        /// <summary>"mastodon.social", "https://mastodon.social/" or "@me@mastodon.social" all become "mastodon.social".</summary>
        public static string Server(string typed)
        {
            string s = (typed ?? "").Trim().ToLowerInvariant();
            s = Regex.Replace(s, "^https?://", "");
            if (s.Contains("@")) s = s.Substring(s.LastIndexOf('@') + 1);
            s = s.Split('/')[0].Trim();
            return Regex.IsMatch(s, @"^[a-z0-9.-]+\.[a-z]{2,}$") ? s : null;
        }

        /// <summary>Step one of connecting: registers Fido with the server. Returns the page where the user signs in.</summary>
        public static string Begin(string server, out string clientId, out string clientSecret)
        {
            var json = Net.Post("https://" + server + "/api/v1/apps", new Dictionary<string, string> { { "client_name", "Fido journal" }, { "redirect_uris", Oob }, { "scopes", Scopes }, { "website", "https://github.com/LittleBird319/FidoJournal" } });
            var app = Storage.FromJson<MastodonApp>(json);
            clientId = app.ClientId; clientSecret = app.ClientSecret;
            return "https://" + server + "/oauth/authorize?response_type=code&client_id=" + Uri.EscapeDataString(clientId) + "&redirect_uri=" + Uri.EscapeDataString(Oob) + "&scope=" + Uri.EscapeDataString(Scopes);
        }

        /// <summary>Step two: the code the server showed after signing in becomes Fido's access token.</summary>
        public static string Finish(string server, string clientId, string clientSecret, string code)
        {
            var json = Net.Post("https://" + server + "/oauth/token", new Dictionary<string, string> { { "grant_type", "authorization_code" }, { "code", code.Trim() }, { "client_id", clientId }, { "client_secret", clientSecret }, { "redirect_uri", Oob }, { "scope", Scopes } });
            return Storage.FromJson<MastodonToken>(json).AccessToken;
        }

        public static MastodonAccount Me(string server, string token) { return Storage.FromJson<MastodonAccount>(Net.Get("https://" + server + "/api/v1/accounts/verify_credentials", token)); }

        /// <summary>Every bookmark or favorite, newest first, a page at a time. kind is "bookmarks" or "favourites".</summary>
        public static List<MastodonStatus> All(string server, string token, string kind, int max = 5000)
        {
            var list = new List<MastodonStatus>();
            string url = "https://" + server + "/api/v1/" + kind + "?limit=40";
            for (int page = 0; url != null && list.Count < max && page < 200; page++)
            {
                string link;
                var json = Net.Get(url, token, out link);
                var batch = Storage.FromJson<List<MastodonStatus>>(json);
                if (batch == null || batch.Count == 0) break;
                list.AddRange(batch);
                url = Net.NextLink(link);
            }
            return list;
        }

        /// <summary>A post's HTML as plain text: paragraphs and line breaks kept, links written out.</summary>
        public static string Text(string html)
        {
            if (string.IsNullOrEmpty(html)) return "";
            string s = Regex.Replace(html, @"<br\s*/?>", "\n", RegexOptions.IgnoreCase);
            s = Regex.Replace(s, @"</p>\s*<p[^>]*>", "\n\n", RegexOptions.IgnoreCase);
            // Mastodon shortens shown links with "invisible" and "ellipsis" spans; take the full address instead.
            s = Regex.Replace(s, @"<a [^>]*href=""(https?://[^""]+)""[^>]*>(?:(?!</a>).)*</a>", m =>
            {
                string inner = Regex.Replace(m.Value, "<[^>]+>", "");
                return inner.StartsWith("#") || inner.StartsWith("@") ? inner : m.Groups[1].Value;
            }, RegexOptions.IgnoreCase | RegexOptions.Singleline);
            s = Regex.Replace(s, "<[^>]+>", "");
            s = WebUtility.HtmlDecode(s);
            s = Regex.Replace(s, "[ \\t]+\n", "\n");
            return s.Trim();
        }

        public static DateTime When(MastodonStatus st)
        {
            DateTime t;
            if (DateTime.TryParse(st.CreatedAt, CultureInfo.InvariantCulture, DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal, out t)) return DateText.ToMinute(t.ToLocalTime());
            return DateText.ToMinute(DateTime.Now);
        }

        public static string Key(string server, MastodonStatus st) { return "mastodon:" + server + ":" + st.Id; }

        /// <summary>A post as an entry: who wrote it, the post, its pictures' descriptions, and the link to it.</summary>
        public static Entry ToEntry(MastodonStatus st, string kind)
        {
            var who = st.Account == null ? "someone" : (string.IsNullOrWhiteSpace(st.Account.DisplayName) ? "" : st.Account.DisplayName.Trim() + " ") + "@" + st.Account.Acct;
            var sb = new StringBuilder();
            sb.Append((kind == "favourites" ? "Favorited" : "Bookmarked") + " from " + who + " on Mastodon:\n\n");
            if (!string.IsNullOrWhiteSpace(st.SpoilerText)) sb.Append("Content warning: " + st.SpoilerText.Trim() + "\n\n");
            sb.Append(Text(st.Content));
            foreach (var m in st.Media ?? new List<MastodonMedia>())
                sb.Append("\n\n" + (m.Type == "image" ? "Picture" : m.Type == "video" || m.Type == "gifv" ? "Video" : m.Type == "audio" ? "Audio" : "Attachment") + ": " + (string.IsNullOrWhiteSpace(m.Description) ? "no description" : m.Description.Trim()));
            if (!string.IsNullOrEmpty(st.Url ?? st.Uri)) sb.Append("\n\n" + (st.Url ?? st.Uri));
            var e = new Entry { When = When(st), Text = sb.ToString().Trim(), Source = "mastodon", Tags = new List<string> { "Mastodon", kind == "favourites" ? "Favorite" : "Bookmark" } };
            e.Fingerprint = Fingerprint.Of(e.When, e.Text);
            return e;
        }
    }

    // ---------------- Telegram ----------------

    [DataContract] public class TgUser { [DataMember(Name = "id")] public long Id; [DataMember(Name = "username")] public string Username; [DataMember(Name = "first_name")] public string FirstName; [DataMember(Name = "is_bot")] public bool IsBot; }
    [DataContract] public class TgChat { [DataMember(Name = "id")] public long Id; [DataMember(Name = "type")] public string Type; }
    [DataContract] public class TgFile { [DataMember(Name = "file_id")] public string FileId; [DataMember(Name = "file_size")] public long Size; [DataMember(Name = "duration")] public int Duration; [DataMember(Name = "file_name")] public string FileName; [DataMember(Name = "mime_type")] public string MimeType; [DataMember(Name = "width")] public int Width; }
    [DataContract]
    public class TgMessage
    {
        [DataMember(Name = "message_id")] public long MessageId;
        [DataMember(Name = "from")] public TgUser From;
        [DataMember(Name = "chat")] public TgChat Chat;
        [DataMember(Name = "date")] public long Date;
        [DataMember(Name = "text")] public string Text;
        [DataMember(Name = "caption")] public string Caption;
        [DataMember(Name = "voice")] public TgFile Voice;
        [DataMember(Name = "audio")] public TgFile Audio;
        [DataMember(Name = "photo")] public List<TgFile> Photo;
        [DataMember(Name = "document")] public TgFile Document;
        public DateTime When { get { return DateText.ToMinute(new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc).AddSeconds(Date).ToLocalTime()); } }
    }
    [DataContract] public class TgUpdate { [DataMember(Name = "update_id")] public long UpdateId; [DataMember(Name = "message")] public TgMessage Message; }
    [DataContract] class TgUpdates { [DataMember(Name = "ok")] public bool Ok; [DataMember(Name = "result")] public List<TgUpdate> Result; [DataMember(Name = "description")] public string Description; }
    [DataContract] class TgMe { [DataMember(Name = "ok")] public bool Ok; [DataMember(Name = "result")] public TgUser Result; }
    [DataContract] class TgFileInfo { [DataMember(Name = "file_path")] public string Path; }
    [DataContract] class TgFileResult { [DataMember(Name = "ok")] public bool Ok; [DataMember(Name = "result")] public TgFileInfo Result; }

    /// <summary>Something that came in from Telegram, kept (locked) until the journal is open.</summary>
    [DataContract]
    public class Incoming
    {
        [DataMember(Order = 1)] public string Id = Guid.NewGuid().ToString("N");
        [DataMember(Order = 2)] public DateTime When;
        [DataMember(Order = 3)] public string Text = "";
        /// <summary>"text", "voice" or "photo".</summary>
        [DataMember(Order = 4)] public string Kind = "text";
        /// <summary>A file in Fido's incoming folder (locked with Windows' protection), and its original kind of file.</summary>
        [DataMember(Order = 5)] public string File;
        [DataMember(Order = 6)] public string Extension;
        [DataMember(Order = 7)] public string Name;
    }

    [DataContract]
    public class IncomingQueue
    {
        [DataMember(Order = 1)] public List<Incoming> Items = new List<Incoming>();
        [DataMember(Order = 2)] public long Offset;
    }

    public static class Telegram
    {
        public static string Api(string token, string method) { return "https://api.telegram.org/bot" + token + "/" + method; }

        public static TgUser Me(string token)
        {
            var me = Storage.FromJson<TgMe>(Net.Get(Api(token, "getMe")));
            if (me == null || !me.Ok || me.Result == null) throw new InvalidOperationException("Telegram didn't accept that bot token.");
            return me.Result;
        }

        public static List<TgUpdate> ParseUpdates(string json)
        {
            var u = Storage.FromJson<TgUpdates>(json);
            if (u == null || !u.Ok) throw new InvalidOperationException(u == null ? "Telegram's answer couldn't be read." : u.Description ?? "Telegram refused.");
            return u.Result ?? new List<TgUpdate>();
        }

        public static List<TgUpdate> Updates(string token, long offset, int waitSeconds)
        {
            return ParseUpdates(Net.Get(Api(token, "getUpdates") + "?timeout=" + waitSeconds + "&offset=" + offset + "&allowed_updates=" + Uri.EscapeDataString("[\"message\"]"), null, (waitSeconds + 15) * 1000));
        }

        public static void Send(string token, long chatId, string text)
        {
            Net.Post(Api(token, "sendMessage"), new Dictionary<string, string> { { "chat_id", chatId.ToString(CultureInfo.InvariantCulture) }, { "text", text } });
        }

        public static byte[] DownloadFile(string token, string fileId)
        {
            var info = Storage.FromJson<TgFileResult>(Net.Get(Api(token, "getFile") + "?file_id=" + Uri.EscapeDataString(fileId)));
            if (info == null || !info.Ok || info.Result == null || string.IsNullOrEmpty(info.Result.Path)) throw new InvalidOperationException("Telegram couldn't give the file.");
            return Net.Download("https://api.telegram.org/file/bot" + token + "/" + info.Result.Path, 20 * 1024 * 1024);
        }

        /// <summary>
        /// What a message from the owner becomes: text and photos go straight into the journal; voice messages and
        /// audio wait in Fido's inbox so the words can be checked first. Returns null for messages to ignore.
        /// </summary>
        public static Incoming FromMessage(TgMessage m)
        {
            if (m == null) return null;
            string text = (m.Text ?? m.Caption ?? "").Trim();
            if (text.StartsWith("/start", StringComparison.OrdinalIgnoreCase) || text.StartsWith("/help", StringComparison.OrdinalIgnoreCase)) return null;
            var inc = new Incoming { When = m.When, Text = text };
            if (m.Voice != null) { inc.Kind = "voice"; inc.Extension = ".ogg"; inc.Name = "Voice message"; inc.File = m.Voice.FileId; }
            else if (m.Audio != null) { inc.Kind = "voice"; inc.Extension = Path.GetExtension(m.Audio.FileName ?? ".mp3"); inc.Name = m.Audio.FileName ?? "Audio"; inc.File = m.Audio.FileId; }
            else if (m.Photo != null && m.Photo.Count > 0) { inc.Kind = "photo"; inc.Extension = ".jpg"; inc.Name = "Picture"; inc.File = m.Photo.OrderByDescending(p => p.Width).First().FileId; }
            else if (m.Document != null && (m.Document.MimeType ?? "").StartsWith("audio")) { inc.Kind = "voice"; inc.Extension = Path.GetExtension(m.Document.FileName ?? ".m4a"); inc.Name = m.Document.FileName ?? "Audio"; inc.File = m.Document.FileId; }
            else if (m.Document != null && (m.Document.MimeType ?? "").StartsWith("image")) { inc.Kind = "photo"; inc.Extension = Path.GetExtension(m.Document.FileName ?? ".jpg"); inc.Name = m.Document.FileName ?? "Picture"; inc.File = m.Document.FileId; }
            else if (text.Length == 0) return null;
            return inc;
        }

        static readonly byte[] Entropy = Encoding.UTF8.GetBytes("Fido incoming");
        public static string QueueFile { get { return Path.Combine(Storage.AppFolder, "incoming.dat"); } }
        public static string FilesFolder { get { var f = Path.Combine(Storage.AppFolder, "Incoming"); Directory.CreateDirectory(f); return f; } }

        public static IncomingQueue LoadQueue()
        {
            try
            {
                if (!System.IO.File.Exists(QueueFile)) return new IncomingQueue();
                var q = Storage.FromJson<IncomingQueue>(Encoding.UTF8.GetString(ProtectedData.Unprotect(System.IO.File.ReadAllBytes(QueueFile), Entropy, DataProtectionScope.CurrentUser)));
                if (q.Items == null) q.Items = new List<Incoming>();
                return q;
            }
            catch { return new IncomingQueue(); }
        }

        public static void SaveQueue(IncomingQueue q)
        {
            var data = ProtectedData.Protect(Encoding.UTF8.GetBytes(Storage.ToJson(q)), Entropy, DataProtectionScope.CurrentUser);
            System.IO.File.WriteAllBytes(QueueFile + ".saving", data);
            if (System.IO.File.Exists(QueueFile)) System.IO.File.Delete(QueueFile);
            System.IO.File.Move(QueueFile + ".saving", QueueFile);
        }

        /// <summary>Keeps a downloaded file locked to this Windows account until the journal takes it.</summary>
        public static string KeepFile(byte[] data, string extension)
        {
            string name = Guid.NewGuid().ToString("N") + ".dat";
            System.IO.File.WriteAllBytes(Path.Combine(FilesFolder, name), ProtectedData.Protect(data, Entropy, DataProtectionScope.CurrentUser));
            return name;
        }

        /// <summary>Unlocks a kept file into a temporary file with its own extension, for the journal to take.</summary>
        public static string TakeFile(Incoming inc)
        {
            string kept = Path.Combine(FilesFolder, inc.File);
            var plain = ProtectedData.Unprotect(System.IO.File.ReadAllBytes(kept), Entropy, DataProtectionScope.CurrentUser);
            string temp = Path.Combine(Path.GetTempPath(), "Fido " + Guid.NewGuid().ToString("N") + (string.IsNullOrEmpty(inc.Extension) ? ".dat" : inc.Extension));
            System.IO.File.WriteAllBytes(temp, plain);
            return temp;
        }

        public static void DropFile(Incoming inc) { try { if (inc.File != null) System.IO.File.Delete(Path.Combine(FilesFolder, inc.File)); } catch { } }
    }

    public static class Links
    {
        // Web addresses: with http(s)://, starting with www., or a bare site name like example.com (only common endings,
        // and never an email address).
        static readonly Regex UrlRe = new Regex(
            @"\b(?:https?://|www\.)[^\s<>""]+" +
            @"|(?<![\w@/.:-])(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+(?:com|org|net|edu|gov|io|co|us|uk|ca|au|tv|me|app|dev|info|fm|ly|gg|ai)(?![\w@-])(?::\d+)?(?:/[^\s<>""]*)?",
            RegexOptions.IgnoreCase);

        static string Trim(string u)
        {
            while (u.Length > 0)
            {
                char c = u[u.Length - 1];
                if (".,;:!?'\"".IndexOf(c) >= 0) { u = u.Substring(0, u.Length - 1); continue; }
                // A closing bracket belongs to the address only when it has an opening one inside it (like Wikipedia's Cat_(band)).
                if (c == ')' && u.Count(x => x == ')') > u.Count(x => x == '(')) { u = u.Substring(0, u.Length - 1); continue; }
                if (c == ']' && u.Count(x => x == ']') > u.Count(x => x == '[')) { u = u.Substring(0, u.Length - 1); continue; }
                break;
            }
            return u;
        }

        /// <summary>Web addresses in a text, without trailing punctuation, each once.</summary>
        public static List<string> In(string text)
        {
            return UrlRe.Matches(text ?? "").Cast<Match>().Select(m => Trim(m.Value)).Where(u => u.Length > 3).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
        }

        /// <summary>Every link in an entry: its own words, its quotes, and the whole conversation under it (including the sources Fido names).</summary>
        public static List<string> InEntry(Entry e, Journal j)
        {
            var parts = new List<string> { e.Text ?? "" };
            foreach (var id in e.QuoteIds) { var q = j.FindQuote(id); if (q != null) { parts.Add(q.Text); parts.Add(q.Source); } }
            parts.Add(Thoughts.ThreadText(e));
            return In(string.Join("\n", parts));
        }

        /// <summary>The address to open: "www.example.com" and "example.com" get https:// in front.</summary>
        public static string Address(string link)
        {
            return link.StartsWith("http://", StringComparison.OrdinalIgnoreCase) || link.StartsWith("https://", StringComparison.OrdinalIgnoreCase) ? link : "https://" + link;
        }
    }
}
