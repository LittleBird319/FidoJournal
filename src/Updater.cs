// Fido - checking for and installing updates.
// update.json is attached to each GitHub release of FidoJournal. An update is installed only when the user
// chooses Install now. The installer is checked against its published SHA-256 fingerprint before it runs,
// and it never touches the journal, backups or settings.

using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Runtime.Serialization;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace Fido
{
    [DataContract]
    public class UpdateInfo
    {
        [DataMember(Order = 1)] public string Version;
        [DataMember(Order = 2)] public string Notes;
        [DataMember(Order = 3)] public string InstallerUrl;
        [DataMember(Order = 4)] public string Sha256;
        public Version Parsed { get { Version v; return System.Version.TryParse(Version ?? "", out v) ? v : new Version(0, 0); } }
    }

    public static class Updater
    {
        public const string DefaultFeedUrl = "https://github.com/LittleBird319/FidoJournal/releases/latest/download/update.json";
        public static Version Current { get { return typeof(Updater).Assembly.GetName().Version; } }
        public static string FeedUrl(AppSettings app) { return string.IsNullOrWhiteSpace(app.UpdateFeedUrl) ? DefaultFeedUrl : app.UpdateFeedUrl.Trim(); }

        static WebClient Client()
        {
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            var c = new WebClient();
            c.Headers[HttpRequestHeader.UserAgent] = "Fido/" + Current;
            c.Encoding = Encoding.UTF8;
            return c;
        }

        public static UpdateInfo Check(string feedUrl, out string error)
        {
            error = null;
            try
            {
                if (!feedUrl.StartsWith("https://", StringComparison.OrdinalIgnoreCase)) { error = "The update address must start with https."; return null; }
                string json;
                using (var c = Client()) json = c.DownloadString(feedUrl);
                var info = Storage.FromJson<UpdateInfo>(json);
                if (info == null || string.IsNullOrEmpty(info.Version) || string.IsNullOrEmpty(info.InstallerUrl) || string.IsNullOrEmpty(info.Sha256)) { error = "The update information couldn't be read."; return null; }
                return info;
            }
            catch (WebException ex) { error = ex.Message; return null; }
            catch (Exception) { error = "The update information couldn't be read."; return null; }
        }

        public static bool IsNewer(UpdateInfo info) { return info != null && info.Parsed > Current; }

        public static string Download(UpdateInfo info, out string error)
        {
            error = null;
            try
            {
                if (!info.InstallerUrl.StartsWith("https://", StringComparison.OrdinalIgnoreCase)) { error = "The update address must start with https."; return null; }
                string folder = Path.Combine(Path.GetTempPath(), "Fido update");
                Directory.CreateDirectory(folder);
                string file = Path.Combine(folder, "Fido Setup " + info.Version + ".exe");
                using (var c = Client()) c.DownloadFile(info.InstallerUrl, file);
                if (!string.Equals(Sha256Of(file), info.Sha256.Trim(), StringComparison.OrdinalIgnoreCase))
                {
                    try { File.Delete(file); } catch { }
                    error = "The downloaded update didn't match its fingerprint, so it wasn't installed.";
                    return null;
                }
                return file;
            }
            catch (Exception ex) { error = ex.Message; return null; }
        }

        public static string Sha256Of(string file)
        {
            using (var sha = SHA256.Create())
            using (var f = File.OpenRead(file))
            {
                var sb = new StringBuilder();
                foreach (var b in sha.ComputeHash(f)) sb.Append(b.ToString("x2"));
                return sb.ToString();
            }
        }

        public static bool StartInstaller(string file, out string error)
        {
            error = null;
            try
            {
                var p = Process.Start(new ProcessStartInfo(file, "/S /UPDATE") { UseShellExecute = true });
                // Fido has the focus now, so it can let the installer have it, and the installer passes it on to the
                // new Fido. Without this, Windows keeps the new Fido in the background and the screen reader stays put.
                try { if (p != null) Ui.AllowSetForegroundWindow(p.Id); } catch { }
                return true;
            }
            catch (Exception ex) { error = ex.Message; return false; }
        }
    }

    public static class UpdateUi
    {
        /// <summary>At opening: checks in the background and only speaks up if there's a new version the user hasn't skipped.</summary>
        public static void CheckQuietly(Form owner, AppSettings app)
        {
            string feed = Updater.FeedUrl(app);
            new Thread(() =>
            {
                string err;
                var info = Updater.Check(feed, out err);
                if (info == null || !Updater.IsNewer(info) || info.Version == app.SkippedVersion) return;
                try { owner.BeginInvoke((Action)(() => Offer(owner, app, info, true))); } catch { }
            }) { IsBackground = true }.Start();
        }

        public static void Check(Form owner, AppSettings app, bool quiet)
        {
            Speech.Say("Checking for updates.");
            string err;
            UpdateInfo info;
            Cursor.Current = Cursors.WaitCursor;
            try { info = Updater.Check(Updater.FeedUrl(app), out err); } finally { Cursor.Current = Cursors.Default; }
            if (info == null) { Ui.Problem(owner, "Fido couldn't check for updates: " + err); return; }
            if (!Updater.IsNewer(info)) { Ui.Info(owner, "You have the newest Fido, version " + Program.VersionNumber + "."); return; }
            Offer(owner, app, info, false);
        }

        static void Offer(Form owner, AppSettings app, UpdateInfo info, bool atStart)
        {
            string notes = string.IsNullOrWhiteSpace(info.Notes) ? "" : "\r\n\r\n" + info.Notes;
            int c = Ui.Choose(owner, "Update available", "Fido " + info.Version + " is available. You have " + Program.VersionNumber + "." + notes + "\r\n\r\nUpdating never changes your journal, backups or settings.",
                "Install now", "Later", "Skip this version");
            if (c == 2) { app.SkippedVersion = info.Version; Storage.SaveAppSettings(app); return; }
            if (c != 0) return;
            Speech.Say("Downloading the update.");
            string err;
            string file;
            Cursor.Current = Cursors.WaitCursor;
            try { file = Updater.Download(info, out err); } finally { Cursor.Current = Cursors.Default; }
            if (file == null) { Ui.Problem(owner, "The update couldn't be downloaded: " + err); return; }
            var main = owner as MainForm;
            if (main != null) main.Save();
            Storage.SaveAppSettings(app);
            if (!Updater.StartInstaller(file, out err)) { Ui.Problem(owner, "The update couldn't start: " + err); return; }
            Application.Exit();
        }
    }
}
