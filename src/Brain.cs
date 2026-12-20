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
using System.Runtime.Serialization;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

namespace Fido
{
    public class BrainModel
    {
        public string Id, Name, Description, File, Url; public long Size;
    }

    [DataContract] class ChatMessage { [DataMember(Name = "role", Order = 1)] public string Role; [DataMember(Name = "content", Order = 2)] public string Content; }
    [DataContract]
    class ChatRequest
    {
        [DataMember(Name = "messages", Order = 1)] public List<ChatMessage> Messages;
        [DataMember(Name = "temperature", Order = 2)] public double Temperature = 0.6;
        [DataMember(Name = "max_tokens", Order = 3)] public int MaxTokens = 320;
        [DataMember(Name = "stream", Order = 4, EmitDefaultValue = true)] public bool Stream;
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

        public static BrainModel Model(string id) { return Models.FirstOrDefault(m => m.Id == id) ?? Models[1]; }

        public static string Folder { get { var f = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fido", "Brain"); Directory.CreateDirectory(f); return f; } }
        public static string EngineFolder { get { return Path.Combine(Folder, "engine-" + EngineVersion); } }
        public static string Server { get { return Path.Combine(EngineFolder, "llama-server.exe"); } }
        public static string ModelPath(string id) { return Path.Combine(Folder, Model(id).File); }

        public static bool HasEngine { get { return File.Exists(Server) && File.Exists(Path.Combine(EngineFolder, "llama-server-impl.dll")); } }

        public static bool HasModel(string id)
        {
            string p = ModelPath(id);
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
            Download(m.Url, ModelPath(id), m.Size, progress, cancel);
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
            Stop();
            _port = FreePort();
            int threads = Math.Max(1, Math.Min(8, Environment.ProcessorCount - 1));
            var psi = new ProcessStartInfo(Server, "-m \"" + ModelPath(id) + "\" --host 127.0.0.1 --port " + _port + " -c 12288 -np 1 -t " + threads)
            { UseShellExecute = false, CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden, WorkingDirectory = EngineFolder, RedirectStandardOutput = true, RedirectStandardError = true };
            _server = new Process { StartInfo = psi };
            _server.OutputDataReceived += (s, e) => { }; _server.ErrorDataReceived += (s, e) => { };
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
                    throw new InvalidOperationException("Fido's brain stopped while starting. There may not be enough free memory; closing other programs, or choosing the quicker brain in Settings, can help.");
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
            lock (Gate)
            {
                EnsureRunning(id, cancel);
                _lastUsed = DateTime.Now;
                var body = Encoding.UTF8.GetBytes(RequestJson(messages, maxTokens));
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
            try { if (_server != null && !_server.HasExited) _server.Kill(); } catch { }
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
