// Fido - settings, in tabs: General, Recordings, Backups, Password.

using System;
using System.Drawing;
using System.IO;
using System.Collections.Generic;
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
        readonly CheckBox _sounds = new CheckBox { Text = "Play Fido's &sounds", AutoSize = true };
        readonly TextBox _sites = new TextBox { Multiline = true, AcceptsReturn = true, ScrollBars = ScrollBars.Vertical, Height = 70 };
        readonly TextBox _sayAs = new TextBox { Multiline = true, AcceptsReturn = true, ScrollBars = ScrollBars.Vertical, Height = 70 };
        readonly TextBox _town = new TextBox();
        readonly CheckBox _celsius = new CheckBox { Text = "Use &Celsius", AutoSize = true };
        readonly CheckBox _weatherAuto = new CheckBox { Text = "Add the weather to &every new entry (otherwise, only when you press Alt+N)", AutoSize = true };
        readonly Label _townNow = new Label { AutoSize = false };
        Place _pickedPlace; bool _clearPlace;
        readonly Label _mastoNow = new Label { AutoSize = false }, _tgNow = new Label { AutoSize = false };
        readonly TextBox _mastoServer = new TextBox();
        readonly CheckBox _mastoBookmarks = new CheckBox { Text = "Bring in my &bookmarks", AutoSize = true };
        readonly CheckBox _mastoFavorites = new CheckBox { Text = "Bring in my fa&vorites", AutoSize = true };
        readonly CheckBox _tgReminders = new CheckBox { Text = "Send my &reminders to Telegram too", AutoSize = true };
        public bool TelegramChanged, MastodonConnected, EmailConnected;
        readonly Label _emailNow = new Label { AutoSize = false };
        readonly ComboBox _brain = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList };
        string ChosenBrain { get { return _brain.SelectedIndex > 0 ? Brain.Models[_brain.SelectedIndex - 1].Id : Brain.Auto; } }
        readonly CheckBox _offer = new CheckBox { Text = "Fido may &offer a thought after I save an entry", AutoSize = true };
        readonly TextBox _yourName = new TextBox { Width = 200 };
        readonly CheckBox _lookUp = new CheckBox { Text = "&Look things up on Wikipedia and my sites when I ask Fido to (only the question is sent)", AutoSize = true };
        readonly ComboBox _voice = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList };
        readonly CheckBox _updates = new CheckBox { Text = "Check for &updates when Fido opens", AutoSize = true };
        readonly CheckBox _fillers = new CheckBox { Text = "&Remove filler words (um, uh) from recordings", AutoSize = true };
        readonly TextBox _fillerWords = new TextBox();
        readonly CheckBox _backups = new CheckBox { Text = "Make a &backup automatically each day", AutoSize = true };
        readonly TextBox _backupFolder = new TextBox();
        readonly NumericUpDown _kept = new NumericUpDown { Minimum = 1, Maximum = 500, Width = 80 };
        readonly CheckBox _keepRecordings = new CheckBox { Text = "&Keep recordings with their entries", AutoSize = true };
        readonly ComboBox _model = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList };
        readonly TextBox _morning = new TextBox(), _nag = new TextBox();
        readonly CheckBox _startWindows = new CheckBox { Text = "Start Fido when &Windows starts (quietly, in the notification area)", AutoSize = true };
        readonly CheckBox _toTray = new CheckBox { Text = "Closing the window keeps Fido running in the &notification area for reminders", AutoSize = true };
        readonly CheckBox _askPassword = new CheckBox { Text = "Ask for the journal's &password when Fido is opened from the notification area", AutoSize = true };
        readonly CheckBox _events = new CheckBox { Text = "Offer to add &plans I write about to the calendar", AutoSize = true };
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
            ClientSize = new Size(760, 460);
            _tabs.Bounds = new Rectangle(10, 10, 740, 400);
            Controls.Add(_tabs);

            var general = Page("General");
            general.AddRow("&Time for imported entries that have none:", _defaultTime);
            general.AddWide(_music);
            general.AddWide(_sounds);
            general.AddRow("Words Fido should &say differently, one per line, like Siobhan = Shivawn:", _sayAs);
            general.AddWide(_updates);
            var rec = Page("Recordings");
            rec.AddWide(_fillers);
            rec.AddRow("Filler &words, separated by commas:", _fillerWords);
            rec.AddText("Recorded and transcribed entries always open for you to check before they're saved.");
            rec.AddWide(_keepRecordings);
            rec.AddRow("Speech &model:", _model);
            var getModel = new Button { Text = "&Download the model now" };
            rec.AddRow("", getModel); getModel.AccessibleName = "Download the model now";
            var remind = Page("Reminders");
            remind.AddRow("&Morning reminders come at:", _morning);
            remind.AddRow("Repeat an unanswered reminder every this many minu&tes:", _nag);
            remind.AddWide(_startWindows);
            remind.AddWide(_toTray);
            remind.AddWide(_askPassword);
            remind.AddWide(_events);
            var wx = Page("Weather");
            wx.AddText("Fido can add the weather to new entries. It asks a free weather service (Open-Meteo) for your town's weather; only your town's position is sent, never anything from your journal.");
            wx.AddWide(_townNow);
            wx.AddRow("&Town (and state, if you like):", _town);
            var findTown = new Button { Text = "&Find the town" };
            wx.AddRow("", findTown); findTown.AccessibleName = "Find the town";
            var noWeather = new Button { Text = "&No weather" };
            wx.AddRow("", noWeather); noWeather.AccessibleName = "No weather";
            wx.AddWide(_weatherAuto);
            wx.AddWide(_celsius);
            var con = Page("Connections");
            con.AddWide(_mastoNow);
            con.AddRow("Your &Mastodon server or address:", _mastoServer);
            var mConnect = new Button { Text = "&Connect to Mastodon..." };
            con.AddRow("", mConnect); mConnect.AccessibleName = "Connect to Mastodon";
            var mOff = new Button { Text = "&Disconnect Mastodon" };
            con.AddRow("", mOff); mOff.AccessibleName = "Disconnect Mastodon";
            con.AddWide(_mastoBookmarks);
            con.AddWide(_mastoFavorites);
            con.AddWide(_tgNow);
            var tConnect = new Button { Text = "Set up &Telegram..." };
            con.AddRow("", tConnect); tConnect.AccessibleName = "Set up Telegram";
            var tOff = new Button { Text = "Disconnect Tele&gram" };
            con.AddRow("", tOff); tOff.AccessibleName = "Disconnect Telegram";
            con.AddWide(_tgReminders);
            con.AddWide(_emailNow);
            var eConnect = new Button { Text = "Set up &email..." };
            con.AddRow("", eConnect); eConnect.AccessibleName = "Set up email";
            var eOff = new Button { Text = "Disconnect emai&l" };
            con.AddRow("", eOff); eOff.AccessibleName = "Disconnect email";
            var th = Page("Fido's thoughts");
            th.AddRow("Your name, so Fido knows what to call &you:", _yourName);
            th.AddRow("Fido's &brain:", _brain);
            var getBrain = new Button { Text = "&Download the brain now" };
            th.AddRow("", getBrain); getBrain.AccessibleName = "Download the brain now";
            th.AddWide(_offer);
            th.AddWide(_lookUp);
            th.AddRow("Sites Fido can &search when you ask, one per line, like allrecipes.com or a Bible Gateway version page (up to three):", _sites);
            _sites.AccessibleName = "Sites Fido can search";
            th.AddRow("Fido speaks &through:", _voice);
            var notice = new Button { Text = "&About Fido's opinions" };
            th.AddRow("", notice); notice.AccessibleName = "About Fido's opinions";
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

            var ok = new Button { Text = "OK", DialogResult = DialogResult.OK, Bounds = new Rectangle(560, 420, 90, 30) };
            var cancel = new Button { Text = "Cancel", DialogResult = DialogResult.Cancel, Bounds = new Rectangle(660, 420, 90, 30) };
            Controls.Add(ok); Controls.Add(cancel); AcceptButton = ok; CancelButton = cancel;

            _defaultTime.Text = DateText.Time(DateTime.Today + app.DefaultImportTime());
            _updates.Checked = app.CheckUpdatesAtStart;
            _music.Checked = !app.MusicAutoOff;
            _celsius.Checked = app.Celsius;
            _brain.Items.Add("Automatic: Fido picks Quicker or Smarter for each job.");
            foreach (var m in Brain.Models) _brain.Items.Add(m.Name + ": " + m.Description + (Brain.HasModel(m.Id) ? " Downloaded." : ""));
            _brain.SelectedIndex = Array.FindIndex(Brain.Models, m => m.Id == app.BrainModel) + 1;   // 0 is Automatic
            _offer.Checked = !app.ThoughtsOfferOff; _lookUp.Checked = !app.LookUpOff; _yourName.Text = app.YourName ?? "";
            _sites.Text = string.Join("\r\n", app.SearchSites);
            _voice.Items.Add("My screen reader");
            foreach (var v in FidoVoice.Voices()) _voice.Items.Add(v);
            _voice.SelectedIndex = Math.Max(0, string.IsNullOrEmpty(app.FidoVoiceName) ? 0 : _voice.Items.IndexOf(app.FidoVoiceName));
            getBrain.Click += (s, e) => { app.BrainModel = ChosenBrain; if (Brain.Ready(app.BrainModel)) Speech.Say("That brain is already downloaded."); else ThoughtsUi.Ensure(this, app); };
            notice.Click += (s, e) => ThoughtsUi.ShowNotice(this);
            _mastoNow.Width = _tgNow.Width = RowLayout.TextWidth; _mastoNow.Height = _tgNow.Height = 22;
            _mastoServer.Text = app.MastodonServer ?? "";
            _mastoBookmarks.Checked = !app.MastodonBookmarksOff; _mastoFavorites.Checked = !app.MastodonFavoritesOff;
            _tgReminders.Checked = !app.TelegramRemindersOff;
            _emailNow.Width = RowLayout.TextWidth; _emailNow.Height = 22;
            ShowConnections();
            eConnect.Click += (s, e) => { if (EmailUi.Connect(this, _app)) { EmailConnected = true; ShowConnections(); } };
            eOff.Click += (s, e) => { if (Ui.YesNo(this, "Disconnect email? What's already in your journal stays.", false)) { EmailUi.Disconnect(_app); ShowConnections(); } };
            mConnect.Click += (s, e) => { if (MastodonUi.Connect(this, _app, _mastoServer.Text)) { MastodonConnected = true; ShowConnections(); } };
            mOff.Click += (s, e) => { if (Ui.YesNo(this, "Disconnect Mastodon? What's already in your journal stays.", false)) { MastodonUi.Disconnect(_app); ShowConnections(); } };
            tConnect.Click += (s, e) => { if (TelegramUi.Connect(this, _app)) { TelegramChanged = true; ShowConnections(); } };
            tOff.Click += (s, e) => { if (Ui.YesNo(this, "Disconnect Telegram? What's already in your journal stays.", false)) { TelegramUi.Disconnect(_app); TelegramChanged = true; ShowConnections(); } };
            _weatherAuto.Checked = app.WeatherAuto;
            _townNow.Text = string.IsNullOrEmpty(app.WeatherPlace) ? "Weather is off: no town chosen." : "Weather for: " + app.WeatherPlace + ".";
            _townNow.Width = RowLayout.TextWidth; _townNow.Height = 22;
            findTown.Click += (s, e) => FindTown();
            noWeather.Click += (s, e) => { _pickedPlace = null; _clearPlace = true; _townNow.Text = "Weather is off: no town chosen."; Speech.Say("Weather will be off when you choose OK."); };
            _sounds.Checked = !app.SoundsOff;
            _sayAs.Text = string.Join("\r\n", app.SayAs.Select(x => x.Replace("=", " = ")));
            _fillers.Checked = !app.KeepFillers;
            _fillerWords.Text = string.Join(", ", app.Fillers());
            _backups.Checked = !app.BackupsOff;
            _backupFolder.Text = app.BackupFolder ?? "";
            _kept.Value = Math.Max(1, Math.Min(500, app.BackupsKept));
            _keepRecordings.Checked = !app.DiscardRecordings;
            foreach (var m in SpeechToText.Models) _model.Items.Add(m.Name + ": " + m.Description + (SpeechToText.HasModel(m.Id) ? " Downloaded." : ""));
            _model.SelectedIndex = Math.Max(0, Array.FindIndex(SpeechToText.Models, m => m.Id == app.SpeechModel));
            getModel.Click += (s, e) =>
            {
                var id = SpeechToText.Models[Math.Max(0, _model.SelectedIndex)].Id;
                if (SpeechToText.HasModel(id)) { Speech.Say("That model is already downloaded."); return; }
                SpeechUi.Download(this, id);
            };
            _morning.Text = DateText.Time(DateTime.Today.AddMinutes(app.MorningMinutes));
            _nag.Text = app.NagMinutes.ToString();
            _startWindows.Checked = StartWithWindows.IsOn;
            _toTray.Checked = !app.CloseToTrayOff;
            _askPassword.Checked = !app.TrayOpensWithoutPassword;
            _events.Checked = !app.EventsFromEntriesOff;
            _fillers.CheckedChanged += (s, e) => _fillerWords.Enabled = _fillers.Checked;
            _fillerWords.Enabled = _fillers.Checked;
            browse.Click += (s, e) => { using (var d = new FolderBrowserDialog { Description = "Choose a folder for backups, such as an external drive or a synced folder." }) if (d.ShowDialog(this) == DialogResult.OK) _backupFolder.Text = d.SelectedPath; };
            setPw.Click += (s, e) => { var p = FirstRun.NewPassword(this); if (p != null) { PasswordChange = p; Speech.Say("The new password will be used when you choose OK."); } };
            removePw.Click += (s, e) => { if (Ui.YesNo(this, "Remove the password? Your journal will be saved without a lock, and anyone who can open your files could read it.", false)) { PasswordChange = ""; Speech.Say("The password will be removed when you choose OK."); } };
        }

        void ShowConnections()
        {
            _mastoNow.Text = MastodonSync.Connected(_app) ? "Mastodon: connected as " + _app.MastodonAccount + "." : "Mastodon: not connected.";
            _emailNow.Text = EmailUi.Connected(_app) ? "Email: reading " + _app.EmailAddress + ", taking mail from " + string.Join(", ", _app.EmailFrom) + "." : "Email: not set up.";
            _tgNow.Text = !TelegramUi.Connected(_app) ? "Telegram: not set up." : "Telegram: connected to " + _app.TelegramBotName + (_app.TelegramOwnerId != 0 ? ", taking messages from " + _app.TelegramOwnerName + "." : ". Send it a message from your phone to finish.");
        }

        void FindTown()
        {
            List<Place> places;
            Cursor.Current = Cursors.WaitCursor;
            try { places = Weather.FindPlaces(_town.Text); }
            catch (Exception ex) { Ui.Problem(this, "Fido couldn't look up the town: " + ex.Message); return; }
            finally { Cursor.Current = Cursors.Default; }
            if (places.Count == 0) { Ui.Problem(this, "No town by that name was found. Try just the town's name."); _town.Focus(); return; }
            int c = 0;
            if (places.Count > 1)
            {
                c = Ui.Choose(this, "Which town?", "Choose your town:", places.Take(8).Select(p => p.ToString()).ToArray());
                if (c < 0) return;
            }
            _pickedPlace = places[c]; _clearPlace = false;
            _townNow.Text = "Weather for: " + _pickedPlace + ".";
            Speech.Say("Weather for " + _pickedPlace + ". Choose OK to keep it.");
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
                if (folder.Length > 0) { try { Directory.CreateDirectory(folder); } catch { _tabs.SelectedIndex = 6; Ui.Problem(this, "Fido can't use that backup folder. Choose another, or leave it empty."); e.Cancel = true; DialogResult = DialogResult.None; return; } }
                TimeSpan morning; int nag;
                if (!DateText.TryTime(_morning.Text, out morning)) { _tabs.SelectedIndex = 2; Ui.Problem(this, "Fido couldn't read the time for morning reminders. Try something like 8:00 AM."); _morning.Focus(); e.Cancel = true; DialogResult = DialogResult.None; return; }
                if (!int.TryParse(_nag.Text.Trim(), out nag) || nag < 1 || nag > 120) { _tabs.SelectedIndex = 2; Ui.Problem(this, "Choose a number of minutes from 1 to 120."); _nag.Focus(); e.Cancel = true; DialogResult = DialogResult.None; return; }
                _app.MorningMinutes = (int)morning.TotalMinutes;
                _app.NagMinutes = nag;
                if (_startWindows.Checked != StartWithWindows.IsOn) StartWithWindows.Set(_startWindows.Checked);
                _app.StartWithWindowsAsked = true;
                _app.CloseToTrayOff = !_toTray.Checked;
                _app.TrayOpensWithoutPassword = !_askPassword.Checked;
                _app.EventsFromEntriesOff = !_events.Checked;
                _app.DiscardRecordings = !_keepRecordings.Checked;
                _app.SpeechModel = SpeechToText.Models[Math.Max(0, _model.SelectedIndex)].Id;
                _app.DefaultImportMinutes = (int)t.TotalMinutes;
                _app.CheckUpdatesAtStart = _updates.Checked;
                _app.MusicAutoOff = !_music.Checked;
                _app.Celsius = _celsius.Checked;
                _app.BrainModel = ChosenBrain;
                _app.AutoBrainSet = true;
                _app.ThoughtsOfferOff = !_offer.Checked; _app.LookUpOff = !_lookUp.Checked; _app.YourName = _yourName.Text.Trim();
                _app.SearchSites = Brain.CleanSiteLines(_sites.Text.Replace("\r\n", "\n").Split('\n'));
                _app.FidoVoiceName = _voice.SelectedIndex <= 0 ? null : (string)_voice.SelectedItem;
                FidoVoice.VoiceName = _app.FidoVoiceName;
                _app.MastodonBookmarksOff = !_mastoBookmarks.Checked; _app.MastodonFavoritesOff = !_mastoFavorites.Checked;
                _app.TelegramRemindersOff = !_tgReminders.Checked;
                _app.WeatherAuto = _weatherAuto.Checked;
                if (_pickedPlace != null) { _app.WeatherPlace = _pickedPlace.ToString(); _app.WeatherLatitude = _pickedPlace.Latitude; _app.WeatherLongitude = _pickedPlace.Longitude; }
                else if (_clearPlace) _app.WeatherPlace = null;
                _app.SoundsOff = !_sounds.Checked;
                Sounds.Off = _app.SoundsOff;
                _app.SayAs = _sayAs.Text.Replace("\r\n", "\n").Split('\n').Select(l => l.Trim()).Where(l => l.Contains("=")).Select(l => { int i = l.IndexOf('='); return l.Substring(0, i).Trim() + "=" + l.Substring(i + 1).Trim(); }).ToList();
                Speech.SetSayAs(_app.SayAs);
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
