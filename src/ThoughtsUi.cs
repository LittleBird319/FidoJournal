// Fido - getting Fido's brain, and showing what Fido thinks.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Windows.Forms;

namespace Fido
{
    public static class ThoughtsUi
    {
        /// <summary>A download with a progress bar that says how far along it is. True when it finished.</summary>
        public static bool Download(IWin32Window owner, string title, string what, Action<Action<int>, CancellationToken> work)
        {
            using (var d = new DialogForm(title))
            {
                var label = d.AddText("Starting the download...");
                var bar = new ProgressBar { Width = DialogForm.TextWidth, Height = 20, Minimum = 0, Maximum = 100, AccessibleName = "Download progress" };
                d.AddWide(bar);
                d.AddButton("Cancel", DialogResult.Cancel);
                var cancel = new CancellationTokenSource();
                Exception failed = null; bool finished = false; int lastSaid = 0;
                d.Shown += (s, e) =>
                {
                    Speech.Say("Downloading " + what + ". Fido will say how far along it is.", false);
                    new Thread(() =>
                    {
                        try
                        {
                            work(p => { try { d.BeginInvoke((Action)(() => { bar.Value = Math.Min(100, p); label.Text = p + " percent downloaded."; if (p >= lastSaid + 25 && p < 100) { lastSaid = p / 25 * 25; Speech.Say(lastSaid + " percent.", false); } })); } catch { } }, cancel.Token);
                            finished = true;
                        }
                        catch (OperationCanceledException) { }
                        catch (Exception ex) { failed = ex; }
                        try { d.BeginInvoke((Action)(() => d.DialogResult = finished ? DialogResult.OK : DialogResult.Cancel)); } catch { }
                    }) { IsBackground = true }.Start();
                };
                d.FormClosing += (s, e) => { if (!finished) cancel.Cancel(); };
                d.ShowDialog(owner);
                if (failed != null) { Ui.Problem(owner, "The download didn't finish: " + failed.Message); return false; }
                return finished;
            }
        }

        /// <summary>Makes sure Fido's brain is here, offering to download it. True when ready.</summary>
        public static bool Ensure(IWin32Window owner, AppSettings app)
        {
            if (Brain.Ready(app.BrainModel)) return true;
            foreach (var m in Brain.Models) if (Brain.Ready(m.Id)) { app.BrainModel = m.Id; Storage.SaveAppSettings(app); return true; }
            string wanted = app.BrainModel;
            if (!Brain.HasModel(wanted))
            {
                int c = Ui.Choose(owner, "Fido's brain",
                    "For Fido to think about your entries, it needs a brain: a small AI that runs right here on your computer, so your journal is never sent anywhere. It's downloaded once: the engine (about 28 MB, from llama.cpp on GitHub) and a model (from Hugging Face). Which model would you like? You can change it later in Settings.",
                    "Smarter (about 4.7 GB, slower)", "Quicker (about 1.9 GB)", "Not now");
                if (c != 0 && c != 1) return false;
                wanted = c == 0 ? "qwen2.5-7b" : "qwen2.5-3b";
                if (app.BrainModel != Brain.Auto) { app.BrainModel = wanted; Storage.SaveAppSettings(app); }
            }
            if (!Brain.HasEngine && !Download(owner, "Downloading Fido's brain", "the brain's engine", Brain.DownloadEngine)) return false;
            if (!Brain.HasModel(wanted) && !Download(owner, "Downloading Fido's brain", "the brain's model. It's big, so this can take a while", (p, t) => Brain.DownloadModel(wanted, p, t))) return false;
            Speech.Say("Fido's brain is ready.");
            return Brain.Ready(app.BrainModel);
        }

        /// <summary>Makes sure the picture brain is here, offering to download it. It's free. True when ready.</summary>
        public static bool EnsureEyes(IWin32Window owner)
        {
            if (Brain.Ready(Brain.Eyes.Id)) return true;
            if (!Ui.YesNo(owner, "To tell you what's in a picture, Fido needs his picture brain. It's free, runs on your own computer, and is downloaded once: about 1.7 GB. Your pictures are never sent anywhere. Download it now?", true)) return false;
            if (!Brain.HasEngine && !Download(owner, "Downloading Fido's brain", "the brain's engine", Brain.DownloadEngine)) return false;
            if (!Brain.HasModel(Brain.Eyes.Id) && !Download(owner, "Downloading the picture brain", "the picture brain. It's big, so this can take a while", (p, t) => Brain.DownloadModel(Brain.Eyes.Id, p, t))) return false;
            return Brain.Ready(Brain.Eyes.Id);
        }

        public static void ShowNotice(IWin32Window owner)
        {
            using (var d = new DialogForm("About Fido's opinions"))
            {
                var box = DialogForm.Reading(Thoughts.OpinionNotice, 300);
                d.AddRow("&About:", box);
                d.AddButton("OK", DialogResult.OK);
                d.Shown += (s, e) => { box.Focus(); box.Select(0, 0); };
                d.ShowDialog(owner);
            }
        }
    }
    /// <summary>Fido's own voice: one of Windows' voices, through SAPI. Used only when chosen in Settings.</summary>
    public static class FidoVoice
    {
        static object _voice;
        public static string VoiceName;   // empty: speak through the screen reader instead

        static object Voice()
        {
            if (_voice != null) return _voice;
            var t = Type.GetTypeFromProgID("SAPI.SpVoice");
            if (t == null) return null;
            _voice = Activator.CreateInstance(t);
            return _voice;
        }

        public static List<string> Voices()
        {
            var list = new List<string>();
            try
            {
                var v = Voice(); if (v == null) return list;
                var tokens = v.GetType().InvokeMember("GetVoices", System.Reflection.BindingFlags.InvokeMethod, null, v, new object[] { "", "" });
                int n = (int)tokens.GetType().InvokeMember("Count", System.Reflection.BindingFlags.GetProperty, null, tokens, null);
                for (int i = 0; i < n; i++)
                {
                    var tok = tokens.GetType().InvokeMember("Item", System.Reflection.BindingFlags.InvokeMethod, null, tokens, new object[] { i });
                    list.Add((string)tok.GetType().InvokeMember("GetDescription", System.Reflection.BindingFlags.InvokeMethod, null, tok, new object[] { 0 }));
                }
            }
            catch { }
            return list;
        }

        /// <summary>Says Fido's words in its own voice. False if no voice is chosen or it couldn't speak.</summary>
        public static bool Say(string text)
        {
            if (string.IsNullOrEmpty(VoiceName)) return false;
            try
            {
                var v = Voice(); if (v == null) return false;
                var flags = System.Reflection.BindingFlags.InvokeMethod;
                var tokens = v.GetType().InvokeMember("GetVoices", flags, null, v, new object[] { "", "" });
                int n = (int)tokens.GetType().InvokeMember("Count", System.Reflection.BindingFlags.GetProperty, null, tokens, null);
                for (int i = 0; i < n; i++)
                {
                    var tok = tokens.GetType().InvokeMember("Item", flags, null, tokens, new object[] { i });
                    if ((string)tok.GetType().InvokeMember("GetDescription", flags, null, tok, new object[] { 0 }) == VoiceName)
                    { v.GetType().InvokeMember("Voice", System.Reflection.BindingFlags.SetProperty, null, v, new object[] { tok }); break; }
                }
                v.GetType().InvokeMember("Speak", flags, null, v, new object[] { Speech.Spoken(text), 1 | 2 });   // async, interrupting
                return true;
            }
            catch { return false; }
        }

        public static void Stop()
        {
            try { var v = _voice; if (v != null) v.GetType().InvokeMember("Speak", System.Reflection.BindingFlags.InvokeMethod, null, v, new object[] { "", 2 }); } catch { }
        }
    }
}
