// Fido - turning speech into words, on this computer.
// Uses whisper.cpp (installed with Fido in its "speech" folder) and a speech model downloaded once, with the
// user's permission, into Fido's own folder. After that, nothing about the recording ever leaves the computer.

using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Fido
{
    public class SpeechModel
    {
        public string Id, Name, Description; public long Size;
        public string Url { get { return "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-" + Id + ".bin"; } }
        public string FileName { get { return "ggml-" + Id + ".bin"; } }
    }

    public static class SpeechToText
    {
        public static readonly SpeechModel[] Models =
        {
            new SpeechModel { Id = "base.en", Name = "Faster", Description = "Faster, a little rougher. About 142 MB.", Size = 147964211 },
            new SpeechModel { Id = "small.en", Name = "More accurate", Description = "Slower, more accurate. About 466 MB.", Size = 487601967 },
        };

        public static SpeechModel Model(string id) { foreach (var m in Models) if (m.Id == id) return m; return Models[0]; }

        public static string EngineFolder { get { return Path.Combine(Path.GetDirectoryName(typeof(SpeechToText).Assembly.Location), "speech"); } }
        public static string Engine { get { return Path.Combine(EngineFolder, "whisper-cli.exe"); } }

        public static string ModelFolder
        {
            get { var f = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fido", "Speech"); Directory.CreateDirectory(f); return f; }
        }

        public static string ModelPath(string id) { return Path.Combine(ModelFolder, Model(id).FileName); }

        /// <summary>A model file is there and looks right (it starts with the model format's mark).</summary>
        public static bool HasModel(string id)
        {
            string p = ModelPath(id);
            if (!File.Exists(p) || new FileInfo(p).Length < 10000000) return false;
            var head = new byte[4];
            using (var f = File.OpenRead(p)) f.Read(head, 0, 4);
            return BitConverter.ToUInt32(head, 0) == 0x67676d6c;   // "ggml"
        }

        /// <summary>Downloads a model, reporting progress in percent. Runs on the calling thread.</summary>
        public static void DownloadModel(string id, Action<int> progress, CancellationToken cancel)
        {
            var m = Model(id);
            string target = ModelPath(id), part = target + ".download";
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            var request = (HttpWebRequest)WebRequest.Create(m.Url);
            request.UserAgent = "Fido/" + typeof(SpeechToText).Assembly.GetName().Version;
            request.AllowAutoRedirect = true;
            using (var response = (HttpWebResponse)request.GetResponse())
            using (var input = response.GetResponseStream())
            using (var output = File.Create(part))
            {
                long total = response.ContentLength > 0 ? response.ContentLength : m.Size, done = 0;
                var buffer = new byte[81920];
                int read, lastPercent = -1;
                while ((read = input.Read(buffer, 0, buffer.Length)) > 0)
                {
                    cancel.ThrowIfCancellationRequested();
                    output.Write(buffer, 0, read);
                    done += read;
                    int percent = (int)(done * 100 / Math.Max(1, total));
                    if (percent != lastPercent && progress != null) { lastPercent = percent; progress(percent); }
                }
            }
            if (File.Exists(target)) File.Delete(target);
            File.Move(part, target);
            if (!HasModel(id)) { try { File.Delete(target); } catch { } throw new InvalidDataException("The downloaded speech model wasn't right. Try again later."); }
        }

        const int MissingRuntime = unchecked((int)0xC0000135);   // a DLL the engine needs isn't installed

        public class RuntimeMissingException : Exception
        {
            public RuntimeMissingException() : base("Fido's speech engine needs the Microsoft Visual C++ Redistributable, which isn't installed on this computer.") { }
        }

        /// <summary>
        /// Turns an audio file into 16,000-a-second mono WAV with Windows' own converter, if it isn't one already.
        /// Handles phone recordings (M4A), MP3, WMA and more. Returns the WAV, or null if Windows couldn't convert it.
        /// </summary>
        public static string ToWav(string source)
        {
            string temp = Path.Combine(Path.GetTempPath(), "fido" + Guid.NewGuid().ToString("N").Substring(0, 8) + ".wav");
            string script = @"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$methods = [System.WindowsRuntimeSystemExtensions].GetMethods()
$asTask = ($methods | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
$asAction = ($methods | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncActionWithProgress`1' })[0]
function Await($op, $type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); $t.Wait(-1) | Out-Null; $t.Result }
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Media.Transcoding.MediaTranscoder, Windows.Media.Transcoding, ContentType=WindowsRuntime]
$null = [Windows.Media.MediaProperties.MediaEncodingProfile, Windows.Media.MediaProperties, ContentType=WindowsRuntime]
$src = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync('" + source.Replace("'", "''") + @"')) ([Windows.Storage.StorageFile])
$folder = Await ([Windows.Storage.StorageFolder]::GetFolderFromPathAsync('" + Path.GetDirectoryName(temp).Replace("'", "''") + @"')) ([Windows.Storage.StorageFolder])
$dst = Await ($folder.CreateFileAsync('" + Path.GetFileName(temp) + @"', [Windows.Storage.CreationCollisionOption]::ReplaceExisting)) ([Windows.Storage.StorageFile])
$profile = [Windows.Media.MediaProperties.MediaEncodingProfile]::CreateWav([Windows.Media.MediaProperties.AudioEncodingQuality]::Low)
$profile.Audio.SampleRate = 16000; $profile.Audio.ChannelCount = 1; $profile.Audio.BitsPerSample = 16
$tc = New-Object Windows.Media.Transcoding.MediaTranscoder
$prep = Await ($tc.PrepareFileTranscodeAsync($src, $dst, $profile)) ([Windows.Media.Transcoding.PrepareTranscodeResult])
if (-not $prep.CanTranscode) { exit 2 }
$t = $asAction.MakeGenericMethod([double]).Invoke($null, @($prep.TranscodeAsync())); $t.Wait(-1) | Out-Null
exit 0";
            try
            {
                var psi = new ProcessStartInfo("powershell.exe", "-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand " + Convert.ToBase64String(Encoding.Unicode.GetBytes(script)))
                { UseShellExecute = false, CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden, RedirectStandardOutput = true, RedirectStandardError = true };
                using (var p = Process.Start(psi))
                {
                    p.StandardOutput.ReadToEndAsync(); p.StandardError.ReadToEndAsync();
                    if (!p.WaitForExit(30 * 60 * 1000)) { try { p.Kill(); } catch { } return null; }
                    if (p.ExitCode == 0 && File.Exists(temp) && new FileInfo(temp).Length > 44) return temp;
                }
            }
            catch { }
            try { File.Delete(temp); } catch { }
            return null;
        }

        static readonly Regex ProgressRe = new Regex(@"progress\s*=\s*(\d+)%");

        /// <summary>
        /// Transcribes an audio file. Reports progress in percent. Returns the words, with filler words removed when
        /// asked. Throws with a plain message when something's wrong.
        /// </summary>
        public static string Transcribe(string audio, AppSettings app, Action<int> progress, CancellationToken cancel)
        {
            if (!File.Exists(Engine)) throw new FileNotFoundException("Fido's speech engine is missing. Installing Fido again puts it back.");
            if (!HasModel(app.SpeechModel)) throw new FileNotFoundException("The speech model isn't downloaded yet.");
            string wav = audio, made = null;
            if (!audio.EndsWith(".wav", StringComparison.OrdinalIgnoreCase) || !IsSpeechWav(audio))
            {
                made = ToWav(audio);
                if (made != null) wav = made;
            }
            string outBase = Path.Combine(Path.GetTempPath(), "fido" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                int threads = Math.Max(1, Math.Min(8, Environment.ProcessorCount));
                var psi = new ProcessStartInfo(Engine, "-m \"" + ModelPath(app.SpeechModel) + "\" -f \"" + wav + "\" -l en -nt -pp -otxt -of \"" + outBase + "\" -t " + threads)
                {
                    UseShellExecute = false, CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden,
                    RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = EngineFolder,
                    StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
                };
                var errors = new StringBuilder();
                using (var p = new Process { StartInfo = psi })
                {
                    DataReceivedEventHandler onLine = (s, e) =>
                    {
                        if (e.Data == null) return;
                        var m = ProgressRe.Match(e.Data);
                        if (m.Success) { if (progress != null) progress(int.Parse(m.Groups[1].Value)); }
                        else if (e.Data.Contains("error")) errors.AppendLine(e.Data);
                    };
                    p.OutputDataReceived += onLine; p.ErrorDataReceived += onLine;
                    try { p.Start(); }
                    catch (Win32Exception ex) { throw new InvalidOperationException("Fido's speech engine couldn't start: " + ex.Message); }
                    p.BeginOutputReadLine(); p.BeginErrorReadLine();
                    while (!p.WaitForExit(250))
                    {
                        if (cancel.IsCancellationRequested) { try { p.Kill(); } catch { } cancel.ThrowIfCancellationRequested(); }
                    }
                    p.WaitForExit();
                    if (p.ExitCode == MissingRuntime) throw new RuntimeMissingException();
                    if (p.ExitCode != 0 || !File.Exists(outBase + ".txt"))
                        throw new InvalidOperationException("Fido couldn't understand that audio file." + (errors.Length > 0 ? " " + errors.ToString().Trim() : ""));
                }
                string text = File.ReadAllText(outBase + ".txt", Encoding.UTF8);
                text = Tidy(text);
                return app.KeepFillers ? text : Fillers.Remove(text, app.Fillers());
            }
            finally
            {
                try { File.Delete(outBase + ".txt"); } catch { }
                if (made != null) { try { File.Delete(made); } catch { } }
            }
        }

        /// <summary>Is this a WAV the engine can read as it is (16,000 a second)?</summary>
        static bool IsSpeechWav(string file)
        {
            try
            {
                var h = new byte[44];
                using (var f = File.OpenRead(file)) if (f.Read(h, 0, 44) < 44) return false;
                return Encoding.ASCII.GetString(h, 0, 4) == "RIFF" && Encoding.ASCII.GetString(h, 8, 4) == "WAVE" && BitConverter.ToInt32(h, 24) == 16000;
            }
            catch { return false; }
        }

        /// <summary>Puts the engine's lines back together into ordinary sentences, and drops its noise markers like [BLANK_AUDIO].</summary>
        public static string Tidy(string raw)
        {
            if (raw == null) return "";
            string s = Regex.Replace(raw, @"\[[A-Z_ ]+\]|\((?:music|silence|inaudible|blank audio)\)", "", RegexOptions.IgnoreCase);
            s = Regex.Replace(s, @"\s*\r?\n\s*", " ");
            s = Regex.Replace(s, @"[ \t]{2,}", " ");
            return s.Trim();
        }
    }
}
