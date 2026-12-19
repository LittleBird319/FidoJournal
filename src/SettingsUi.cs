// Fido - settings, in tabs: General, Recordings, Backups, Password.

using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;

namespace Fido
{
    public class SettingsDialog : Form
    {
        readonly AppSettings _app;
        readonly TabControl _tabs = new TabControl();
        readonly TextBox _defaultTime = new TextBox();
        readonly CheckBox _music = new CheckBox { Text = "&Look for music playing when I start a new entry", AutoSize = true };
        readonly CheckBox _updates = new CheckBox { Text = "Check for &updates when Fido opens", AutoSize = true };
        readonly CheckBox _fillers = new CheckBox { Text = "&Remove filler words (um, uh) from recordings", AutoSize = true };
        readonly TextBox _fillerWords = new TextBox();
        readonly CheckBox _backups = new CheckBox { Text = "Make a &backup automatically each day", AutoSize = true };
        readonly TextBox _backupFolder = new TextBox();
        readonly NumericUpDown _kept = new NumericUpDown { Minimum = 1, Maximum = 500, Width = 80 };
        readonly bool _hasPassword;
        /// <summary>null: no change. Empty: remove the password. Otherwise the new password.</summary>
        public string PasswordChange;

        public SettingsDialog(AppSettings app, bool hasPassword)
        {
            _app = app; _hasPassword = hasPassword;
            Text = "Settings";
            Font = SystemFonts.MessageBoxFont;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = MinimizeBox = false; ShowInTaskbar = false;
            ClientSize = new Size(640, 360);
            _tabs.Bounds = new Rectangle(10, 10, 620, 300);
            Controls.Add(_tabs);

            var general = Page("General");
            general.AddRow("&Time for imported entries that have none:", _defaultTime);
            general.AddWide(_music);
            general.AddWide(_updates);
            var rec = Page("Recordings");
            rec.AddWide(_fillers);
            rec.AddRow("Filler &words, separated by commas:", _fillerWords);
            rec.AddText("Recorded and transcribed entries always open for you to check before they're saved.");
            var bk = Page("Backups");
            bk.AddWide(_backups);
            bk.AddRow("Backup &folder (empty: a Backups folder beside the journal):", _backupFolder);
            var browse = new Button { Text = "B&rowse..." };
            bk.AddRow("", browse); browse.AccessibleName = "Browse for a backup folder";
            bk.AddRow("How many backups to &keep:", _kept);
            var pw = Page("Password");
            pw.AddText(_hasPassword ? "Your journal has a password. It's locked so that only someone with the password can read it." : "Your journal has no password. Anyone who can open your files could read it.");
            var setPw = new Button { Text = _hasPassword ? "&Change the password..." : "&Set a password..." };
            pw.AddRow("", setPw); setPw.AccessibleName = setPw.Text.Replace("&", "").TrimEnd('.');
            var removePw = new Button { Text = "&Remove the password..." };
            if (_hasPassword) { pw.AddRow("", removePw); removePw.AccessibleName = "Remove the password"; }
            pw.AddText("If you forget the password, nobody can open the journal, not even Fido. Keep it somewhere safe.");

            var ok = new Button { Text = "OK", DialogResult = DialogResult.OK, Bounds = new Rectangle(440, 320, 90, 30) };
            var cancel = new Button { Text = "Cancel", DialogResult = DialogResult.Cancel, Bounds = new Rectangle(540, 320, 90, 30) };
            Controls.Add(ok); Controls.Add(cancel); AcceptButton = ok; CancelButton = cancel;

            _defaultTime.Text = DateText.Time(DateTime.Today + app.DefaultImportTime());
            _updates.Checked = app.CheckUpdatesAtStart;
            _music.Checked = !app.MusicAutoOff;
            _fillers.Checked = !app.KeepFillers;
            _fillerWords.Text = string.Join(", ", app.Fillers());
            _backups.Checked = !app.BackupsOff;
            _backupFolder.Text = app.BackupFolder ?? "";
            _kept.Value = Math.Max(1, Math.Min(500, app.BackupsKept));
            _fillers.CheckedChanged += (s, e) => _fillerWords.Enabled = _fillers.Checked;
            _fillerWords.Enabled = _fillers.Checked;
            browse.Click += (s, e) => { using (var d = new FolderBrowserDialog { Description = "Choose a folder for backups, such as an external drive or a synced folder." }) if (d.ShowDialog(this) == DialogResult.OK) _backupFolder.Text = d.SelectedPath; };
            setPw.Click += (s, e) => { var p = FirstRun.NewPassword(this); if (p != null) { PasswordChange = p; Speech.Say("The new password will be used when you choose OK."); } };
            removePw.Click += (s, e) => { if (Ui.YesNo(this, "Remove the password? Your journal will be saved without a lock, and anyone who can open your files could read it.", false)) { PasswordChange = ""; Speech.Say("The password will be removed when you choose OK."); } };
        }

        RowLayout Page(string title)
        {
            var page = new TabPage(title) { UseVisualStyleBackColor = true };
            _tabs.TabPages.Add(page);
            var rows = new RowLayout(page);
            page.Layout += (s, e) => rows.Arrange(10, 12);
            return rows;
        }

        protected override AccessibleObject CreateAccessibilityInstance() { return new QuietWindowAccessible(this); }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (DialogResult == DialogResult.OK)
            {
                TimeSpan t;
                if (!DateText.TryTime(_defaultTime.Text, out t)) { _tabs.SelectedIndex = 0; Ui.Problem(this, "Fido couldn't read the time for imported entries. Try something like 12:00 PM."); _defaultTime.Focus(); e.Cancel = true; DialogResult = DialogResult.None; return; }
                string folder = _backupFolder.Text.Trim();
                if (folder.Length > 0) { try { Directory.CreateDirectory(folder); } catch { _tabs.SelectedIndex = 2; Ui.Problem(this, "Fido can't use that backup folder. Choose another, or leave it empty."); e.Cancel = true; DialogResult = DialogResult.None; return; } }
                _app.DefaultImportMinutes = (int)t.TotalMinutes;
                _app.CheckUpdatesAtStart = _updates.Checked;
                _app.MusicAutoOff = !_music.Checked;
                _app.KeepFillers = !_fillers.Checked;
                var words = _fillerWords.Text.Split(',').Select(w => w.Trim()).Where(w => w.Length > 0).ToList();
                _app.FillerWords = words.SequenceEqual(Fillers.Default) ? new System.Collections.Generic.List<string>() : words;
                _app.BackupsOff = !_backups.Checked;
                _app.BackupFolder = folder.Length == 0 ? null : folder;
                _app.BackupsKept = (int)_kept.Value;
            }
            base.OnFormClosing(e);
        }
    }

    public static class FirstRun
    {
        /// <summary>Welcome, the promise about advice, where to keep the journal, and an optional password.</summary>
        public static bool Run(IWin32Window owner, AppSettings app, out string password)
        {
            password = null;
            using (var d = new DialogForm("Welcome to Fido"))
            {
                string welcome = "Welcome to Fido. Your secrets are safe with me.\r\n\r\n" + Ui.NoAdvice;
                var intro = DialogForm.Reading(welcome, 170);
                d.AddRow("&Welcome:", intro);
                var file = new TextBox { Text = Storage.DefaultJournalFile, Width = DialogForm.TextWidth - 120 };
                d.AddRow("&Keep my journal here:", file);
                var browse = new Button { Text = "B&rowse..." };
                d.AddRow("", browse); browse.AccessibleName = "Browse for where to keep the journal";
                var usePw = new CheckBox { Text = "&Lock my journal with a password", AutoSize = true, Checked = true };
                d.AddWide(usePw);
                d.AddButton("Start", DialogResult.OK);
                d.AddButton("Exit", DialogResult.Cancel);
                browse.Click += (s, e) =>
                {
                    using (var sf = new SaveFileDialog { Filter = "Fido journals (*.fido)|*.fido", FileName = Path.GetFileName(file.Text), OverwritePrompt = false, Title = "Where should Fido keep your journal?" })
                        if (sf.ShowDialog(d) == DialogResult.OK) file.Text = sf.FileName;
                };
                d.Shown += (s, e) => { intro.Focus(); intro.Select(0, 0); Speech.Say(welcome.Replace("\r\n", " "), false); };
                while (true)
                {
                    if (d.ShowDialog(owner) != DialogResult.OK) return false;
                    string path = file.Text.Trim();
                    if (!path.EndsWith(".fido", StringComparison.OrdinalIgnoreCase)) path += ".fido";
                    try { Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))); }
                    catch { Ui.Problem(owner, "Fido can't keep the journal there. Choose another place."); continue; }
                    if (File.Exists(path) && !Ui.YesNo(owner, "There's already a journal there. Open it instead of starting a new one?", true)) continue;
                    if (usePw.Checked && !File.Exists(path))
                    {
                        password = NewPassword(owner);
                        if (password == null) continue;
                    }
                    app.JournalFile = path;
                    app.FirstRunDone = true;
                    return true;
                }
            }
        }

        /// <summary>Asks for a new password twice. Returns null if the user cancels.</summary>
        public static string NewPassword(IWin32Window owner)
        {
            using (var d = new DialogForm("Journal password"))
            {
                d.AddText("Choose a password for your journal. If it's forgotten, nobody can open the journal, not even Fido, so keep it somewhere safe.");
                var a = new TextBox { UseSystemPasswordChar = true }; var b = new TextBox { UseSystemPasswordChar = true };
                d.AddRow("&Password:", a);
                d.AddRow("Type it a&gain:", b);
                d.AddButton("OK", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => a.Focus();
                d.FormClosing += (s, e) =>
                {
                    if (d.DialogResult != DialogResult.OK) return;
                    if (a.Text.Length == 0) { Ui.Problem(d, "Type a password, or choose Cancel."); e.Cancel = true; d.DialogResult = DialogResult.None; a.Focus(); return; }
                    if (a.Text != b.Text) { Ui.Problem(d, "The two passwords aren't the same. Type them again."); a.Text = b.Text = ""; e.Cancel = true; d.DialogResult = DialogResult.None; a.Focus(); }
                };
                return d.ShowDialog(owner) == DialogResult.OK ? a.Text : null;
            }
        }
    }
}
