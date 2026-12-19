// Fido - getting the speech model, and the messages around transcribing.

using System;
using System.Diagnostics;
using System.Drawing;
using System.Threading;
using System.Windows.Forms;

namespace Fido
{
    public static class SpeechUi
    {
        /// <summary>Makes sure the speech engine and model are there, offering to download the model. True when ready.</summary>
        public static bool Ensure(IWin32Window owner, AppSettings app)
        {
            if (!System.IO.File.Exists(SpeechToText.Engine)) { Ui.Problem(owner, "Fido's speech engine is missing from its program folder. Installing Fido again puts it back."); return false; }
            if (SpeechToText.HasModel(app.SpeechModel)) return true;
            foreach (var m in SpeechToText.Models) if (SpeechToText.HasModel(m.Id)) { app.SpeechModel = m.Id; Storage.SaveAppSettings(app); return true; }
            int c = Ui.Choose(owner, "Speech model",
                "To turn speech into words, Fido needs a speech model. It's downloaded once, from Hugging Face, the site that shares these models. After that, your recordings are turned into words right here on your computer and never sent anywhere. Which would you like? You can change it later in Settings.",
                "Faster (about 142 MB)", "More accurate (about 466 MB)", "Not now");
            if (c != 0 && c != 1) return false;
            app.SpeechModel = SpeechToText.Models[c].Id;
            Storage.SaveAppSettings(app);
            return Download(owner, app.SpeechModel);
        }

        /// <summary>Downloads a model with a progress window. True when it finished.</summary>
        public static bool Download(IWin32Window owner, string id)
        {
            using (var d = new DialogForm("Downloading the speech model"))
            {
                var label = d.AddText("Starting the download...");
                var bar = new ProgressBar { Width = DialogForm.TextWidth, Height = 20, Minimum = 0, Maximum = 100 };
                bar.AccessibleName = "Download progress";
                d.AddWide(bar);
                d.AddButton("Cancel", DialogResult.Cancel);
                var cancel = new CancellationTokenSource();
                Exception failed = null;
                bool finished = false;
                int lastSaid = 0;
                d.Shown += (s, e) =>
                {
                    Speech.Say("Downloading the speech model. Fido will say how far along it is.", false);
                    new Thread(() =>
                    {
                        try
                        {
                            SpeechToText.DownloadModel(id, p =>
                            {
                                try
                                {
                                    d.BeginInvoke((Action)(() =>
                                    {
                                        bar.Value = Math.Min(100, p);
                                        label.Text = p + " percent downloaded.";
                                        if (p >= lastSaid + 25 && p < 100) { lastSaid = p / 25 * 25; Speech.Say(lastSaid + " percent downloaded.", false); }
                                    }));
                                }
                                catch { }
                            }, cancel.Token);
                            finished = true;
                        }
                        catch (OperationCanceledException) { }
                        catch (Exception ex) { failed = ex; }
                        try { d.BeginInvoke((Action)(() => { d.DialogResult = finished ? DialogResult.OK : DialogResult.Cancel; })); } catch { }
                    }) { IsBackground = true }.Start();
                };
                d.FormClosing += (s, e) => { if (!finished) cancel.Cancel(); };
                d.ShowDialog(owner);
                if (failed != null) { Ui.Problem(owner, "The speech model couldn't be downloaded: " + failed.Message); return false; }
                if (finished) Speech.Say("The speech model is ready.");
                return finished;
            }
        }

        /// <summary>Explains a transcription problem, and offers the fix when there is one.</summary>
        public static void Problem(IWin32Window owner, Exception ex)
        {
            if (ex is SpeechToText.RuntimeMissingException)
            {
                if (Ui.YesNo(owner, ex.Message + " It's free from Microsoft, and many programs use it. Open Microsoft's download for it now? After installing it, try again.", true))
                    try { Process.Start(new ProcessStartInfo("https://aka.ms/vs/17/release/vc_redist.x64.exe") { UseShellExecute = true }); } catch { }
                return;
            }
            Ui.Problem(owner, ex.Message);
        }
    }
}
