// Fido - its brain: a small AI model running on this computer with llama.cpp, so nothing in the journal leaves it.
// The engine and the model are downloaded once, with the user's permission. The engine is checked against its
// known fingerprint. The brain is started when Fido first thinks, and stopped when Fido closes or after a while idle.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text.RegularExpressions;
using System.Runtime.Serialization;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

namespace Fido
{
    public class BrainModel
    {
        public string Id, Name, Description, File, Url; public long Size;
        public string EyesFile, EyesUrl;   // the picture brain has a second file, the part that sees
    }

    [DataContract] class ChatMessage { [DataMember(Name = "role", Order = 1)] public string Role; [DataMember(Name = "content", Order = 2)] public string Content; }
    [DataContract]
    class ChatRequest
    {
        [DataMember(Name = "messages", Order = 1)] public List<ChatMessage> Messages;
        [DataMember(Name = "temperature", Order = 2)] public double Temperature = 0.6;
        [DataMember(Name = "max_tokens", Order = 3)] public int MaxTokens = 320;
        [DataMember(Name = "stream", Order = 4, EmitDefaultValue = true)] public bool Stream;
        // Keeps Fido from saying the same things over and over.
        [DataMember(Name = "repeat_penalty", Order = 5)] public double RepeatPenalty = 1.12;
        [DataMember(Name = "presence_penalty", Order = 6)] public double PresencePenalty = 0.4;
        [DataMember(Name = "frequency_penalty", Order = 7)] public double FrequencyPenalty = 0.3;
    }
    [DataContract] class ChatChoice { [DataMember(Name = "message")] public ChatMessage Message; }
    [DataContract] class ChatResponse { [DataMember(Name = "choices")] public List<ChatChoice> Choices; }
    [DataContract] class WikiSearchHit { [DataMember(Name = "title")] public string Title; }
    [DataContract] class WikiQuery { [DataMember(Name = "search")] public List<WikiSearchHit> Search; }
    [DataContract] class WikiSearch { [DataMember(Name = "query")] public WikiQuery Query; }
    [DataContract] class WikiUrls { [DataMember(Name = "page")] public string Page; }
    [DataContract] class WikiContentUrls { [DataMember(Name = "desktop")] public WikiUrls Desktop; }
    [DataContract] class WikiSummary { [DataMember(Name = "title")] public string Title; [DataMember(Name = "extract")] public string Extract; [DataMember(Name = "content_urls")] public WikiContentUrls Urls; [DataMember(Name = "type")] public string Type; }

    public static class Brain
    {
        public const string EngineVersion = "b13520";
        public const string EngineSha = "b6725c483c63f6250de49a08eda64c672fdc040c9f6fbbb1bd6cfff0c9a8448a";
        public static string EngineUrl { get { return "https://github.com/ggml-org/llama.cpp/releases/download/" + EngineVersion + "/llama-" + EngineVersion + "-bin-win-cpu-x64.zip"; } }

        public static readonly BrainModel[] Models =
        {
            new BrainModel { Id = "qwen2.5-3b", Name = "Quicker", Description = "Quicker replies, simpler thinking. About 1.9 GB.", File = "Qwen2.5-3B-Instruct-Q4_K_M.gguf",
                Url = "https://huggingface.co/bartowski/Qwen2.5-3B-Instruct-GGUF/resolve/main/Qwen2.5-3B-Instruct-Q4_K_M.gguf", Size = 1930000000 },
            new BrainModel { Id = "qwen2.5-7b", Name = "Smarter", Description = "Smarter opinions, slower replies (maybe half a minute). About 4.7 GB.", File = "Qwen2.5-7B-Instruct-Q4_K_M.gguf",
                Url = "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/main/Qwen2.5-7B-Instruct-Q4_K_M.gguf", Size = 4680000000 },
        };

        /// <summary>The brain that looks at pictures (Qwen2-VL 2B, free, Apache license). Not one of the thinking brains.</summary>
        public static readonly BrainModel Eyes = new BrainModel { Id = "eyes", Name = "Picture", Description = "Looks at pictures. About 1.7 GB.", File = "Qwen2-VL-2B-Instruct-Q4_K_M.gguf",
            Url = "https://huggingface.co/ggml-org/Qwen2-VL-2B-Instruct-GGUF/resolve/main/Qwen2-VL-2B-Instruct-Q4_K_M.gguf", Size = 986046944,
            EyesFile = "mmproj-Qwen2-VL-2B-Instruct-Q8_0.gguf", EyesUrl = "https://huggingface.co/ggml-org/Qwen2-VL-2B-Instruct-GGUF/resolve/main/mmproj-Qwen2-VL-2B-Instruct-Q8_0.gguf" };

        /// <summary>The setting that lets Fido choose between Quicker and Smarter for each job.</summary>
        public const string Auto = "auto";

        public static BrainModel Model(string id) { return id == Eyes.Id ? Eyes : Models.FirstOrDefault(m => m.Id == id) ?? Models[1]; }

        public enum Job { Reply, LookUp, Thought, Reading }

        /// <summary>
        /// Which thinking brain does a job. With Automatic: Quicker for replies and looked-up answers, and for thoughts on short
        /// entries; Smarter for long entries, for being asked what to do, and for reading the journal. A brain that isn't
        /// downloaded is never picked while the other one is.
        /// </summary>
        public static string Pick(string setting, Job job, string words, Func<string, bool> has)
        {
            string quick = Models[0].Id, smart = Models[1].Id;
            if (setting != Auto) return Model(setting).Id;
            string w = words ?? "";
            bool big = job == Job.Reading
                || Regex.IsMatch(w, @"what do you think|should i|your opinion|help me (decide|figure)|why do i|have i ever|what have i", RegexOptions.IgnoreCase)
                || (job == Job.Thought && w.Length > 600);
            string first = big ? smart : quick, second = big ? quick : smart;
            return has(first) || !has(second) ? first : second;
        }

        public static string Pick(string setting, Job job, string words) { return Pick(setting, job, words, HasModel); }

        public static string Folder { get { var f = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fido", "Brain"); Directory.CreateDirectory(f); return f; } }
        public static string EngineFolder { get { return Path.Combine(Folder, "engine-" + EngineVersion); } }
        public static string Server { get { return Path.Combine(EngineFolder, "llama-server.exe"); } }
        public static string ModelPath(string id) { return Path.Combine(Folder, Model(id).File); }

        public static bool HasEngine { get { return File.Exists(Server) && File.Exists(Path.Combine(EngineFolder, "llama-server-impl.dll")); } }

        public static string EyesPath { get { return Path.Combine(Folder, Eyes.EyesFile); } }

        public static bool HasModel(string id)
        {
            if (id == Auto) return Models.Any(m => HasModel(m.Id));
            if (id == Eyes.Id && !IsModelFile(EyesPath)) return false;
            return IsModelFile(ModelPath(id));
        }

        static bool IsModelFile(string p)
        {
            if (!File.Exists(p) || new FileInfo(p).Length < 100000000) return false;
            var head = new byte[4];
            using (var f = File.OpenRead(p)) f.Read(head, 0, 4);
            return Encoding.ASCII.GetString(head) == "GGUF";
        }

        public static bool Ready(string id) { return HasEngine && HasModel(id); }

        static void Download(string url, string target, long expected, Action<int> progress, CancellationToken cancel)
        {
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            string part = target + ".download";
            var request = (HttpWebRequest)WebRequest.Create(url);
            request.UserAgent = Net.Agent; request.AllowAutoRedirect = true; request.Timeout = 60000; request.ReadWriteTimeout = 120000;
            try
            {
            using (var response = request.GetResponse())
            using (var input = response.GetResponseStream())
            using (var output = File.Create(part))
            {
                long total = response.ContentLength > 0 ? response.ContentLength : expected, done = 0;
                var buffer = new byte[1 << 17]; int read, last = -1;
                while ((read = input.Read(buffer, 0, buffer.Length)) > 0)
                {
                    cancel.ThrowIfCancellationRequested();
                    output.Write(buffer, 0, read);
                    done += read;
                    int pct = (int)(done * 100 / Math.Max(1, total));
                    if (pct != last && progress != null) { last = pct; progress(pct); }
                }
                if (response.ContentLength > 0 && done != response.ContentLength) throw new IOException("The connection dropped before the download finished. Please try again.");
            }
            }
            catch { try { File.Delete(part); } catch { } throw; }
            if (File.Exists(target)) File.Delete(target);
            File.Move(part, target);
        }

        /// <summary>Downloads the engine (checked against its fingerprint) and unpacks it.</summary>
        public static void DownloadEngine(Action<int> progress, CancellationToken cancel)
        {
            string zip = Path.Combine(Folder, "engine.zip");
            Download(EngineUrl, zip, 27719208, progress, cancel);
            string sha;
            using (var s = SHA256.Create()) using (var f = File.OpenRead(zip)) sha = BitConverter.ToString(s.ComputeHash(f)).Replace("-", "").ToLowerInvariant();
            if (sha != EngineSha) { File.Delete(zip); throw new InvalidDataException("The downloaded brain engine didn't match its fingerprint, so it wasn't used."); }
            if (Directory.Exists(EngineFolder)) Directory.Delete(EngineFolder, true);
            Directory.CreateDirectory(EngineFolder);
            using (var zs = File.OpenRead(zip))
            using (var z = new ZipArchive(zs, ZipArchiveMode.Read))
                foreach (var e in z.Entries)
                {
                    string name = Path.GetFileName(e.FullName);
                    if (name.Length == 0 || e.FullName.Contains("..")) continue;
                    if (!(name.EndsWith(".dll") || name == "llama-server.exe" || name.StartsWith("LICENSE"))) continue;
                    using (var src = e.Open()) using (var dst = File.Create(Path.Combine(EngineFolder, name))) src.CopyTo(dst);
                }
            File.Delete(zip);
        }

        public static void DownloadModel(string id, Action<int> progress, CancellationToken cancel)
        {
            var m = Model(id);
            if (m.EyesUrl != null && !IsModelFile(EyesPath)) Download(m.EyesUrl, EyesPath, 709883360, p => { if (progress != null) progress(p * 40 / 100); }, cancel);
            if (m.EyesUrl != null) { var whole = progress; if (whole != null) progress = p => whole(40 + p * 60 / 100); }
            if (!IsModelFile(ModelPath(id))) Download(m.Url, ModelPath(id), m.Size, progress, cancel);
            if (!HasModel(id)) { try { File.Delete(ModelPath(id)); } catch { } throw new InvalidDataException("The downloaded model wasn't right. Try again later."); }
        }

        // ---- the running brain ----

        static Process _server;
        static int _port;
        static string _loaded;
        static DateTime _lastUsed;
        static readonly object Gate = new object();

        static int FreePort() { var l = new TcpListener(IPAddress.Loopback, 0); l.Start(); int p = ((IPEndPoint)l.LocalEndpoint).Port; l.Stop(); return p; }

        /// <summary>Starts the brain with a model if it isn't running, and waits until it's ready (loading takes a little while).</summary>
        static void EnsureRunning(string id, CancellationToken cancel)
        {
            if (_server != null && !_server.HasExited && _loaded == id) return;
            try { StartOnce(id, cancel); }
            catch (InvalidOperationException) when (!cancel.IsCancellationRequested)
            {
                // It can fail only because memory was still being given back by whatever just closed: wait a moment and try once more.
                Thread.Sleep(4000);
                StartOnce(id, cancel);
            }
        }

        static void StartOnce(string id, CancellationToken cancel)
        {
            Stop();
            var errTail = new Queue<string>();
            _port = FreePort();
            int threads = Math.Max(1, Math.Min(8, Environment.ProcessorCount - 1));
            var psi = new ProcessStartInfo(Server, "-m \"" + ModelPath(id) + "\" --host 127.0.0.1 --port " + _port + " -c 8192 -np 1 -t " + threads + (id == Eyes.Id ? " --mmproj \"" + EyesPath + "\"" : ""))
            { UseShellExecute = false, CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden, WorkingDirectory = EngineFolder, RedirectStandardOutput = true, RedirectStandardError = true };
            _server = new Process { StartInfo = psi };
            _server.OutputDataReceived += (s, e) => { }; _server.ErrorDataReceived += (s, e) => { if (!string.IsNullOrWhiteSpace(e.Data)) lock (errTail) { errTail.Enqueue(e.Data); while (errTail.Count > 40) errTail.Dequeue(); } };
            _server.Start();
            _server.BeginOutputReadLine(); _server.BeginErrorReadLine();
            try { _server.PriorityClass = ProcessPriorityClass.BelowNormal; } catch { }
            _loaded = id;
            var until = DateTime.Now.AddMinutes(4);
            while (DateTime.Now < until)
            {
                cancel.ThrowIfCancellationRequested();
                if (_server.HasExited)
                {
                    int code = _server.ExitCode; _server = null;
                    if (code == unchecked((int)0xC0000135)) throw new SpeechToText.RuntimeMissingException();
                    string why;
                    lock (errTail)
                    {
                        var lines = errTail.ToArray();
                        var telling = lines.Where(x => Regex.IsMatch(x, "error|fail|alloc|unable|memory|mmap|invalid", RegexOptions.IgnoreCase)).ToArray();
                        why = string.Join(" | ", (telling.Length > 0 ? telling : lines).Reverse().Take(4).Reverse().Select(x => x.Length > 160 ? x.Substring(0, 160) : x).ToArray());
                    }
                    if (why.Length > 600) why = why.Substring(why.Length - 600);
                    throw new InvalidOperationException("Fido's brain stopped while starting. There may not be enough free memory; closing other programs, or choosing the quicker brain in Settings, can help." + (why.Length > 0 ? " The brain said: " + why : " It gave no reason (exit code " + code + ")."));
                }
                try { var r = Net.Get("http://127.0.0.1:" + _port + "/health", null, 3000); if (r.Contains("ok")) return; } catch { }
                Thread.Sleep(500);
            }
            Stop();
            throw new TimeoutException("Fido's brain took too long to start.");
        }

        /// <summary>Asks the brain. Returns its reply. Runs on the calling thread; can take a while.</summary>
        public static string Ask(string id, List<KeyValuePair<string, string>> messages, CancellationToken cancel) { return Ask(id, messages, cancel, 320); }

        public static string Ask(string id, List<KeyValuePair<string, string>> messages, CancellationToken cancel, int maxTokens)
        {
            bool unused; return Ask(id, messages, cancel, maxTokens, false, out unused);
        }

        /// <summary>
        /// Like Ask, but when the chosen brain won't start (usually for want of memory) and the Quicker one is on this computer,
        /// the Quicker one answers instead, so there's an answer rather than an error. fellBack says that it did.
        /// </summary>
        public static string Ask(string id, List<KeyValuePair<string, string>> messages, CancellationToken cancel, int maxTokens, bool fallBack, out bool fellBack)
        {
            fellBack = false;
            lock (Gate)
            {
                try { EnsureRunning(id, cancel); }
                catch (InvalidOperationException) when (fallBack && id == Models[1].Id && HasModel(Models[0].Id) && !cancel.IsCancellationRequested)
                {
                    id = Models[0].Id; fellBack = true;
                    EnsureRunning(id, cancel);
                }
                return Post(RequestJson(messages, maxTokens), cancel);
            }
        }

        public const string LookRules = "Describe this picture for someone who is blind, in two or three plain sentences: who or what is in it, what they are doing, the colors and the place. If there is writing in it, say what it says. Don't guess anyone's name, and don't say anything you can't see.";

        /// <summary>What the picture brain sees in a JPEG picture. name is what the user calls it, which may say who is in it.</summary>
        public static string Look(byte[] jpeg, string name, CancellationToken cancel)
        {
            lock (Gate)
            {
                EnsureRunning(Eyes.Id, cancel);
                return Post(LookJson(jpeg, name), cancel).Trim();
            }
        }

        public static string LookJson(byte[] jpeg, string name)
        {
            string ask = LookRules + (string.IsNullOrWhiteSpace(name) ? "" : " The user calls this picture: " + name + ".");
            return "{\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"image_url\",\"image_url\":{\"url\":\"data:image/jpeg;base64," + Convert.ToBase64String(jpeg)
                + "\"}},{\"type\":\"text\",\"text\":" + Quote(ask) + "}]}],\"temperature\":0.2,\"max_tokens\":160,\"stream\":false}";
        }

        static string Quote(string s)
        {
            var sb = new StringBuilder("\"");
            foreach (char c in s ?? "")
                if (c == '"' || c == '\\') sb.Append('\\').Append(c);
                else if (c < ' ') sb.Append("\\u").Append(((int)c).ToString("x4"));
                else sb.Append(c);
            return sb.Append('"').ToString();
        }

        static string Post(string requestJson, CancellationToken cancel)
        {
                _lastUsed = DateTime.Now;
                var body = Encoding.UTF8.GetBytes(requestJson);
                var http = (HttpWebRequest)WebRequest.Create("http://127.0.0.1:" + _port + "/v1/chat/completions");
                http.Method = "POST"; http.ContentType = "application/json"; http.Timeout = 10 * 60 * 1000; http.ReadWriteTimeout = 10 * 60 * 1000;
                using (cancel.Register(() => { try { http.Abort(); } catch { } }))
                {
                using (var s = http.GetRequestStream()) s.Write(body, 0, body.Length);
                string json;
                try
                {
                using (var resp = http.GetResponse()) using (var r = new StreamReader(resp.GetResponseStream(), Encoding.UTF8)) json = r.ReadToEnd();
                }
                catch (WebException) when (cancel.IsCancellationRequested) { throw new OperationCanceledException(); }
                _lastUsed = DateTime.Now;
                return ReplyFrom(json);
                }
        }

        public static string RequestJson(List<KeyValuePair<string, string>> messages, int maxTokens = 320)
        {
            return Storage.ToJson(new ChatRequest { MaxTokens = maxTokens, Messages = messages.Select(m => new ChatMessage { Role = m.Key, Content = m.Value }).ToList() });
        }

        public static string ReplyFrom(string json)
        {
            var c = Storage.FromJson<ChatResponse>(json);
            if (c == null || c.Choices == null || c.Choices.Count == 0 || c.Choices[0].Message == null) throw new InvalidOperationException("Fido's brain didn't answer.");
            return c.Choices[0].Message.Content;
        }

        /// <summary>Frees the memory when the brain hasn't been used for a while.</summary>
        public static void StopIfIdle(TimeSpan idle) { if (_server != null && DateTime.Now - _lastUsed > idle && Monitor.TryEnter(Gate)) { try { Stop(); } finally { Monitor.Exit(Gate); } } }

        public static void Stop()
        {
            try { if (_server != null && !_server.HasExited) { _server.Kill(); _server.WaitForExit(10000); } } catch { }   // wait: a new brain starting while the old one still holds its memory is what runs a computer short
            _server = null; _loaded = null;
        }

        // ---- looking things up ----

        /// <summary>Looks a question up on Wikipedia: only the question's words are sent. Null fields when nothing is found.</summary>
        public static Lookup LookUp(string question)
        {
            var l = new Lookup { Question = question };
            try
            {
                string words = Thoughts.SearchWords(question);
                if (words.Length == 0) return l;
                string title = FirstTitle(Net.Get("https://en.wikipedia.org/w/api.php?action=query&list=search&format=json&srlimit=3&srsearch=" + Uri.EscapeDataString(words), null, 15000));
                if (title == null) return l;
                FillSummary(l, title, Net.Get("https://en.wikipedia.org/api/rest_v1/page/summary/" + Uri.EscapeDataString(title.Replace(' ', '_')), null, 15000));
            }
            catch { }
            return l;
        }

        // ---- sites the user has added ----

        /// <summary>A line from Settings as a plain site name: "https://www.AllRecipes.com/recipes" becomes "allrecipes.com". Empty if it isn't one.</summary>
        public static string NormalizeSite(string line)
        {
            string t = (line ?? "").Trim().ToLowerInvariant();
            t = Regex.Replace(t, @"^[a-z]+://", "");
            t = Regex.Replace(t, @"^www\.", "");
            int cut = t.IndexOfAny(new[] { '/', '?', '#', ' ' });
            if (cut >= 0) t = t.Substring(0, cut);
            return Regex.IsMatch(t, @"^[a-z0-9-]+(\.[a-z0-9-]+)+$") ? t : "";
        }

        public static List<string> NormalizeSites(IEnumerable<string> lines)
        {
            return (lines ?? new string[0]).Select(NormalizeSite).Where(x => x.Length > 0).Distinct().ToList();
        }

        /// <summary>The first word of a site's name: "allrecipes" for allrecipes.com.</summary>
        static string SiteWord(string site) { return site.Split('.')[0]; }

        /// <summary>True when the question names this site ("on allrecipes"), so the search should be only there.</summary>
        public static bool NamesSite(string question, string site)
        {
            string q = (question ?? "").ToLowerInvariant();
            return q.Contains(site) || Regex.IsMatch(q, @"\b" + Regex.Escape(SiteWord(site)) + @"\b");
        }

        /// <summary>The first result address on a search engine's page (DuckDuckGo's or Bing's) that belongs to the site.</summary>
        public static string FirstResultLink(string html, string site)
        {
            if (string.IsNullOrEmpty(html)) return null;
            var found = new List<string>();
            foreach (Match m in Regex.Matches(html, "<a\\b[^>]*class=\"[^\"]*result__a[^\"]*\"[^>]*>", RegexOptions.IgnoreCase))
            {
                var h = Regex.Match(m.Value, "href=\"([^\"]+)\"");
                if (!h.Success) continue;
                string href = WebUtility.HtmlDecode(h.Groups[1].Value);
                var u = Regex.Match(href, @"[?&]uddg=([^&]+)");
                found.Add(u.Success ? Uri.UnescapeDataString(u.Groups[1].Value) : href);
            }
            foreach (Match m in Regex.Matches(html, "<li class=\"b_algo\"[^>]*>.*?<a[^>]+href=\"(https?://[^\"]+)\"", RegexOptions.Singleline | RegexOptions.IgnoreCase))
                found.Add(WebUtility.HtmlDecode(m.Groups[1].Value));
            foreach (var f in found)
            {
                Uri uri;
                if (!Uri.TryCreate(f, UriKind.Absolute, out uri) || (uri.Scheme != "http" && uri.Scheme != "https")) continue;
                string host = uri.Host.ToLowerInvariant();
                if (host == site || host.EndsWith("." + site)) return uri.ToString();
            }
            return null;
        }

        public static string TitleOf(string html)
        {
            var t = Regex.Match(html ?? "", @"<title[^>]*>(.*?)</title>", RegexOptions.Singleline | RegexOptions.IgnoreCase);
            return t.Success ? Regex.Replace(WebUtility.HtmlDecode(Regex.Replace(t.Groups[1].Value, "<[^>]+>", "")), @"\s+", " ").Trim() : null;
        }

        /// <summary>The readable words on a web page, and its title.</summary>
        public static string PageText(string html, out string title)
        {
            title = null;
            if (string.IsNullOrEmpty(html)) return "";
            var t = Regex.Match(html, @"<title[^>]*>(.*?)</title>", RegexOptions.Singleline | RegexOptions.IgnoreCase);
            if (t.Success) title = Regex.Replace(WebUtility.HtmlDecode(Regex.Replace(t.Groups[1].Value, "<[^>]+>", "")), @"\s+", " ").Trim();
            string body = Regex.Replace(html, @"<(script|style|nav|header|footer|svg|noscript|form|aside)\b.*?</\1>", " ", RegexOptions.Singleline | RegexOptions.IgnoreCase);
            var paras = new List<string>();
            foreach (Match m in Regex.Matches(body, @"<(?:p|li)\b[^>]*>(.*?)</(?:p|li)>", RegexOptions.Singleline | RegexOptions.IgnoreCase))
            {
                string x = Regex.Replace(WebUtility.HtmlDecode(Regex.Replace(m.Groups[1].Value, "<[^>]+>", " ")), @"\s+", " ").Trim();
                if (x.Length >= 40) paras.Add(x);
            }
            string text = paras.Count > 0
                ? string.Join(" ", paras)
                : Regex.Replace(WebUtility.HtmlDecode(Regex.Replace(body, "<[^>]+>", " ")), @"\s+", " ").Trim();
            return text.Length > 1500 ? text.Substring(0, 1500) : text;
        }

        /// <summary>Looks a question up on one of the user's own sites: a search limited to that site (only the question's words are sent), then the top page's words.</summary>
        public static Lookup LookUpSite(string question, string site)
        {
            var l = new Lookup { Question = question, Site = site };
            try
            {
                string words = Thoughts.SearchWords(question);
                words = Regex.Replace(words, @"\b(" + Regex.Escape(SiteWord(site)) + "|" + Regex.Escape(site) + @")\b", " ", RegexOptions.IgnoreCase);
                words = Regex.Replace(words, @"\s+", " ").Trim();
                if (words.Length == 0) return l;
                string q = Uri.EscapeDataString("site:" + site + " " + words);
                string link = null;
                string why = null;
                try { link = FirstResultLink(Net.GetPage("https://html.duckduckgo.com/html/?q=" + q), site); } catch (Exception ex) { why = ex.Message; }
                if (link == null) try { link = FirstResultLink(Net.GetPage("https://www.bing.com/search?q=" + q), site); } catch (Exception ex) { why = ex.Message; }
                if (link == null) { l.Problem = why != null ? "searching for it failed because " + why : "the search found nothing on " + site; return l; }
                string title;
                string text = PageText(Net.GetPage(link), out title);
                if (text.Length < 40) { l.Problem = "the page had no readable text"; return l; }
                l.Title = string.IsNullOrWhiteSpace(title) ? site : title; l.Extract = text; l.Url = link;
            }
            catch (Exception ex) { l.Problem = ex.Message; }
            return l;
        }

        // ---- Bible Gateway: a version page the user added, like .../versions/Easy-to-Read-Version-ERV-Bible/ ----

        /// <summary>One site the user added. Version is set for a Bible Gateway version page (ERV, NIV...).</summary>
        public class SiteRule
        {
            public string Host, Version;
            public bool IsBible { get { return Version != null; } }
            public string Name { get { return IsBible ? "Bible Gateway (" + Version + ")" : Host; } }
        }

        public static SiteRule ParseSite(string line)
        {
            string host = NormalizeSite(line);
            if (host.Length == 0) return null;
            var r = new SiteRule { Host = host };
            if (host == "biblegateway.com")
            {
                var m = Regex.Match(line ?? "", @"/versions/[^/]*?-([A-Za-z0-9]+)-Bible", RegexOptions.IgnoreCase);
                if (!m.Success) m = Regex.Match(line ?? "", @"[?&]version=([A-Za-z0-9]+)", RegexOptions.IgnoreCase);
                if (m.Success) r.Version = m.Groups[1].Value.ToUpperInvariant();
                else r.Version = "ERV";   // plain "biblegateway.com" with no version page: read the Easy-to-Read Version, never a web search that might land on another one
            }
            return r;
        }

        public static List<SiteRule> ParseSites(IEnumerable<string> lines)
        {
            var list = new List<SiteRule>();
            foreach (var l in lines ?? new string[0])
            {
                var r = ParseSite(l);
                if (r != null && !list.Any(x => x.Host == r.Host && x.Version == r.Version)) list.Add(r);
            }
            return list;
        }

        /// <summary>The lines to keep in Settings: real sites only, no repeats, at most three, as the user typed them.</summary>
        public static List<string> CleanSiteLines(IEnumerable<string> lines)
        {
            var keep = new List<string>(); var seen = new List<SiteRule>();
            foreach (var l in lines ?? new string[0])
            {
                var r = ParseSite(l);
                if (r == null || seen.Any(x => x.Host == r.Host && x.Version == r.Version)) continue;
                seen.Add(r); keep.Add(l.Trim());
            }
            return keep.Take(3).ToList();
        }

        const string Books = @"(?:[1-3]|I{1,3}|First|Second|Third)\s*(?:Samuel|Kings|Chronicles|Corinthians|Thessalonians|Timothy|Peter|John)|Song of (?:Solomon|Songs)|Genesis|Exodus|Leviticus|Numbers|Deuteronomy|Joshua|Judges|Ruth|Ezra|Nehemiah|Esther|Job|Psalms?|Proverbs|Ecclesiastes|Isaiah|Jeremiah|Lamentations|Ezekiel|Daniel|Hosea|Joel|Amos|Obadiah|Jonah|Micah|Nahum|Habakkuk|Zephaniah|Haggai|Zechariah|Malachi|Matthew|Mark|Luke|John|Acts|Romans|Galatians|Ephesians|Philippians|Colossians|Titus|Philemon|Hebrews|James|Jude|Revelation";
        static readonly Regex RefRe = new Regex(@"\b(?<book>" + Books + @")\s+(?<ch>\d{1,3})(?:\s*:\s*(?<v>\d{1,3})(?:\s*[-\u2013]\s*(?<v2>\d{1,3}))?)?\b", RegexOptions.IgnoreCase);

        /// <summary>A Bible reference in the question ("John 3:16", "Psalm 23", "John chapter 3 verse 16"), or null.</summary>
        public static string BibleRef(string question)
        {
            string q = Regex.Replace(question ?? "", @"chapter\s+(\d+)\s*,?\s*verses?\s+(\d+)", "$1:$2", RegexOptions.IgnoreCase);
            q = Regex.Replace(q, @"chapter\s+(\d+)", "$1", RegexOptions.IgnoreCase);
            var m = RefRe.Match(q);
            if (!m.Success) return null;
            string r = Regex.Replace(m.Groups["book"].Value, @"\s+", " ") + " " + m.Groups["ch"].Value;
            if (m.Groups["v"].Success) { r += ":" + m.Groups["v"].Value; if (m.Groups["v2"].Success) r += "-" + m.Groups["v2"].Value; }
            return r;
        }

        /// <summary>The words of a Bible Gateway page: a passage, or the first few search results.</summary>
        public static string BibleText(string html)
        {
            if (string.IsNullOrEmpty(html)) return "";
            // Cut the page down first: the passage is near the start of the part that matters, and a whole page is large.
            int at = html.IndexOf("passage-text", StringComparison.OrdinalIgnoreCase);
            if (at < 0) at = html.IndexOf("bible-item-text", StringComparison.OrdinalIgnoreCase);
            if (at < 0) return "";
            string h = html.Substring(at, Math.Min(html.Length - at, 60000));
            h = Regex.Replace(h, @"<(script|style)\b.*?</\1>", " ", RegexOptions.Singleline | RegexOptions.IgnoreCase);
            h = Regex.Replace(h, @"<sup\b[^>]*>.*?</sup>", " ", RegexOptions.Singleline | RegexOptions.IgnoreCase);   // footnote and cross-reference marks
            string part = null;
            int i = h.IndexOf("passage-text", StringComparison.OrdinalIgnoreCase);
            if (i >= 0)
            {
                part = h.Substring(i);
                // The verse ends where the page's "Read full chapter" link, the other-translations line, the footnotes or the publisher's notes begin.
                // (Without one of these, the rest of the page, with its links and ads, would be read out as if it were scripture.)
                int end = -1;
                foreach (var stop in new[] { "full-chap-link", "passage-other-trans", "passage-resources", "footnotes", "publisher-info", "Read full chapter" })
                {
                    int k = part.IndexOf(stop, StringComparison.OrdinalIgnoreCase);
                    if (k > 0 && (end < 0 || k < end)) end = k;
                }
                if (end > 0) part = part.Substring(0, end);
                part = Regex.Replace(part, @"<[^>]*$", "");   // the cut can land inside a tag, like <a class="full-chap-link"
            }
            else
            {
                var items = Regex.Matches(h, "bible-item-text[^>]*>(.*?)</div>", RegexOptions.Singleline | RegexOptions.IgnoreCase).Cast<Match>().Take(3).Select(m => m.Groups[1].Value);
                part = string.Join(" ", items);
            }
            if (string.IsNullOrEmpty(part)) return "";
            string text = Regex.Replace(WebUtility.HtmlDecode(Regex.Replace(part, "<[^>]+>", " ")), @"\s+", " ").Trim();
            text = Regex.Replace(text, @"\[[a-z]\]", "");
            text = Regex.Replace(text, @"^[^>]*?>\s*", "");      // what's left of the opening tag
            text = Regex.Replace(text, @"Read full chapter", "", RegexOptions.IgnoreCase);
            text = Regex.Replace(text, @"[1-3]?\s?[A-Za-z ]+\d+(?::\d+(?:-\d+)?)? in all English translations", "");
            text = Regex.Replace(text, @"\s+", " ").Trim();
            return text.Length > 1500 ? text.Substring(0, 1500) : text;
        }

        public static Lookup LookUpBible(string question, SiteRule rule)
        {
            var l = new Lookup { Question = question, Site = rule.Name };
            try
            {
                string reference = BibleRef(question), url;
                if (reference != null)
                    url = "https://www.biblegateway.com/passage/?search=" + Uri.EscapeDataString(reference) + "&version=" + rule.Version;
                else
                {
                    string words = Thoughts.SearchWords(question);
                    words = Regex.Replace(words, @"\b(bible|gateway|biblegateway|" + Regex.Escape(rule.Version.ToLowerInvariant()) + @"|version|verse|verses|scripture|passage|say|says|said)\b", " ", RegexOptions.IgnoreCase);
                    words = Regex.Replace(words, @"\s+", " ").Trim();
                    if (words.Length == 0) return l;
                    url = "https://www.biblegateway.com/quicksearch/?quicksearch=" + Uri.EscapeDataString(words) + "&version=" + rule.Version + "&searchtype=all";
                }
                string html = Net.GetPage(url);
                string text = BibleText(html);
                string title = TitleOf(html);
                if (text.Length < 20) { l.Problem = "the page came back, but Fido couldn't find any verse text on it"; return l; }
                l.Title = string.IsNullOrWhiteSpace(title) ? (reference ?? "Bible Gateway") : title; l.Extract = text; l.Url = url;
            }
            catch (Exception ex) { l.Problem = ex.Message; }
            return l;
        }

        /// <summary>True when the question is for this site: it names it ("on allrecipes", "on Bible Gateway"), or it holds a verse and the site is a Bible.</summary>
        public static bool Wants(string question, SiteRule rule)
        {
            if (NamesSite(question, rule.Host) || (question ?? "").ToLowerInvariant().Replace(" ", "").Contains(SiteWord(rule.Host))) return true;
            var r = BibleRef(question);
            return rule.IsBible && r != null && r.Contains(":");   // a verse, not just "John 3" (which might be John, three times)
        }

        public static string FirstTitle(string searchJson)
        {
            var s = Storage.FromJson<WikiSearch>(searchJson);
            var hit = s == null || s.Query == null || s.Query.Search == null ? null : s.Query.Search.FirstOrDefault();
            return hit == null ? null : hit.Title;
        }

        public static void FillSummary(Lookup l, string title, string summaryJson)
        {
            var sum = Storage.FromJson<WikiSummary>(summaryJson);
            if (sum == null || string.IsNullOrWhiteSpace(sum.Extract) || sum.Type == "disambiguation") return;
            l.Title = sum.Title ?? title; l.Extract = sum.Extract;
            l.Url = sum.Urls != null && sum.Urls.Desktop != null ? sum.Urls.Desktop.Page : "https://en.wikipedia.org/wiki/" + Uri.EscapeDataString(title.Replace(' ', '_'));
        }
    }

}
