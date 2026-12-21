// Fido - the main window: every entry, newest first.
// Arrow through the list; the entry's full text is in the box after it. Enter opens an entry.
// Nothing needs scrolling: Ctrl+G goes straight to a date, Ctrl+F finds words, Ctrl+Page Up and Page Down move by month.

using System;
using System.Text.RegularExpressions;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;

namespace Fido
{
    public class Command
    {
        public string Name, Menu; public Keys Keys; public string KeyText; public Action Run;
    }

    public partial class MainForm : Form
    {
        readonly AppSettings _app;
        Journal _journal = new Journal();
        string _password;
        readonly ListBox _list = new ListBox { IntegralHeight = false, HorizontalScrollbar = false };
        readonly TextBox _view = new TextBox { Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical, BackColor = SystemColors.Window };
        readonly Label _listLabel = new Label { Text = "&Entries:", AutoSize = true, UseMnemonic = true };
        readonly Label _viewLabel = new Label { Text = "Entry te&xt:", AutoSize = true, UseMnemonic = true };
        readonly Label _status = new Label { AutoSize = false, Dock = DockStyle.Bottom, Height = 24, TextAlign = ContentAlignment.MiddleLeft };
        List<Entry> _shown = new List<Entry>();
        public readonly List<Command> Commands = new List<Command>();

        public readonly Reminders Reminders;
        public string JournalFile { get { return _app.JournalFile; } }
        public string Password { get { return _password; } }
        readonly MastodonSync _mastodon = new MastodonSync();
        readonly EmailSync _email = new EmailSync();
        TelegramListener _telegram;
        readonly System.Windows.Forms.Timer _idleTimer = new System.Windows.Forms.Timer { Interval = 60000 };
        bool _thinking;
        readonly System.Windows.Forms.Timer _syncTimer = new System.Windows.Forms.Timer { Interval = 30 * 60 * 1000 };
        readonly NotifyIcon _tray = new NotifyIcon();
        bool _unlocked, _exiting, _startHidden, _trayMode;

        public MainForm(AppSettings app) : this(app, false) { }

        /// <param name="inTray">Started with Windows: stay in the notification area, keeping reminders, until opened.</param>
        public MainForm(AppSettings app, bool inTray)
        {
            _app = app;
            _startHidden = inTray;
            _trayMode = inTray;
            Reminders = new Reminders(app, () => Visible ? (Form)this : null);
            Reminders.AfterReminders = () =>
            {
                if (!Visible) return;
                Ui.ForceForeground(this);
                var f = ActiveControl ?? _list;
                if (f is ContainerControl || !f.CanFocus) f = _list;
                f.Focus();
            };
            Text = "Fido";
            Font = SystemFonts.MessageBoxFont;
            Size = new Size(900, 640);
            StartPosition = FormStartPosition.CenterScreen;
            KeyPreview = true;
            _list.AccessibleName = "Entries";
            _view.AccessibleName = "Entry text";
            Controls.Add(_listLabel); Controls.Add(_list); Controls.Add(_viewLabel); Controls.Add(_view);
            Controls.Add(_status);
            Speech.Attach(_status);
            BuildCommands();
            MainMenuStrip = BuildMenu();
            Controls.Add(MainMenuStrip);
            Layout += (s, e) => Arrange();
            _list.SelectedIndexChanged += (s, e) => ShowSelected();
            _list.KeyDown += ListKeyDown;
            _view.Enter += (s, e) => { if (_viewStale) { _viewStale = false; var cur = Selected; _view.Text = cur == null ? "" : FullText(cur, _journal); } };
            _view.Leave += (s, e) => { if (_viewStale) ShowSelected(); };
            _list.Leave += (s, e) => FlushPending();
            Deactivate += (s, e) => FlushPending();
            _list.DoubleClick += (s, e) => EditSelected();
            Shown += (s, e) => { if (!_trayMode) { Ui.ForceForeground(this); Start(); } };
            _telegram = new TelegramListener(app, this);
            FidoVoice.VoiceName = app.FidoVoiceName;
            Microsoft.Win32.SystemEvents.PowerModeChanged += (s, e) => { if (e.Mode == Microsoft.Win32.PowerModes.Resume) try { BeginInvoke((Action)ResumeLearningSoon); } catch { } };
            _idleTimer.Tick += (s, e) => { if (!_thinking && !_looking) Brain.StopIfIdle(TimeSpan.FromMinutes(15)); };
            _idleTimer.Start();
            _syncTimer.Tick += (s, e) => { if (_unlocked) { _mastodon.Run(this, _app, _journal, true); _email.Run(this, _app, _journal, true); } };
            SetUpTray();
        }

        // ---- the notification area ----

        void SetUpTray()
        {
            try { _tray.Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { _tray.Icon = SystemIcons.Application; }
            _tray.Text = "Fido";
            var menu = new ContextMenuStrip();
            menu.Items.Add("Open Fido", null, (s, e) => ShowFromTray());
            menu.Items.Add("New entry", null, (s, e) => { ShowFromTray(); if (_unlocked) NewEntry(); });
            menu.Items.Add("Calendar", null, (s, e) => { ShowFromTray(); if (_unlocked) OpenCalendar(); });
            menu.Items.Add("Exit Fido", null, (s, e) => ExitFully());
            _tray.ContextMenuStrip = menu;
            _tray.DoubleClick += (s, e) => ShowFromTray();
            _tray.MouseClick += (s, e) => { if (e.Button == MouseButtons.Left) ShowFromTray(); };
            _tray.Visible = true;
        }

        protected override void SetVisibleCore(bool value)
        {
            if (_startHidden)
            {
                _startHidden = false;
                value = false;
                if (!IsHandleCreated) CreateHandle();
                Reminders.Start();
                _telegram.Start();
            }
            base.SetVisibleCore(value);
        }

        /// <summary>Shows the window again, asking for the password first if the journal was locked.</summary>
        public void ShowFromTray()
        {
            if (!_unlocked)
            {
                Show(); WindowState = FormWindowState.Normal; Ui.ForceForeground(this);
                if (!Unlock()) { Hide(); return; }
                AfterUnlock();
            }
            else { Show(); WindowState = FormWindowState.Normal; Ui.ForceForeground(this); _list.Focus(); }
        }

        void HideToTray()
        {
            Hide();
            if (!_app.TrayExplained)
            {
                _app.TrayExplained = true;
                Storage.SaveAppSettings(_app);
                const string words = "Fido is still running in the notification area, so it can remind you. To open it, choose Fido there. To close it completely, use File, Exit Fido.";
                Speech.Say(words);
                try { _tray.ShowBalloonTip(8000, "Fido", words, ToolTipIcon.Info); } catch { }
            }
            // Lock the journal again, so it asks for the password when it's opened.
            if (_password != null && !_app.TrayOpensWithoutPassword) { StopLearning(false); _journal = new Journal(); _password = null; _unlocked = false; _shown.Clear(); _list.Items.Clear(); _view.Text = ""; }
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (!_exiting && e.CloseReason == CloseReason.UserClosing && !_app.CloseToTrayOff && _unlocked)
            {
                e.Cancel = true;
                HideToTray();
                return;
            }
            base.OnFormClosing(e);
        }

        void ExitFully()
        {
            _exiting = true;
            StopLearning(false);
            Brain.Stop();
            FidoVoice.Stop();
            _telegram.Stop();
            Audio.StopPlaying();
            _tray.Visible = false;
            Close();
            Application.Exit();
        }

        protected override AccessibleObject CreateAccessibilityInstance() { return new QuietWindowAccessible(this); }

        void Arrange()
        {
            int top = MainMenuStrip.Bottom + 8, w = ClientSize.Width - 24, bottom = _status.Top - 8;
            int half = Math.Max(120, (bottom - top) / 2);
            _listLabel.Location = new Point(12, top);
            _list.Bounds = new Rectangle(12, _listLabel.Bottom + 4, w, half - _listLabel.Height - 8);
            _viewLabel.Location = new Point(12, _list.Bottom + 8);
            _view.Bounds = new Rectangle(12, _viewLabel.Bottom + 4, w, Math.Max(60, bottom - _viewLabel.Bottom - 4));
        }

        void Add(string menu, string name, Keys keys, string keyText, Action run)
        {
            Commands.Add(new Command { Menu = menu, Name = name, Keys = keys, KeyText = keyText, Run = run });
        }

        void BuildCommands()
        {
            Add("&File", "&New entry", Keys.Control | Keys.N, "Ctrl+N", NewEntry);
            Add("&File", "Add a &quote", Keys.Control | Keys.Q, "Ctrl+Q", () => QuotesWindow.NewQuote(this, _journal, Save));
            Add("&File", "New entry by &voice", Keys.Control | Keys.R, "Ctrl+R", () => NewEntry(true));
            Add("&File", "&Open this entry's attachments", Keys.Control | Keys.P, "Ctrl+P", PlayRecording);
            Add("&File", "New &event", Keys.Control | Keys.E, "Ctrl+E", NewEvent);
            Add("&File", "New &reminder (in 20 minutes, check the laundry)", Keys.Control | Keys.Shift | Keys.R, "Ctrl+Shift+R", () => QuickReminderUi.New(this, Reminders));
            Add("&File", "&Attach a quote to this entry", Keys.Control | Keys.Shift | Keys.A, "Ctrl+Shift+A", AttachQuote);
            Add("&File", "&Import a diary", Keys.Control | Keys.I, "Ctrl+I", Import);
            Add("&File", "&Back up now", Keys.Control | Keys.B, "Ctrl+B", () => BackUp(true));
            Add("&File", "&Settings", Keys.Control | Keys.Shift | Keys.S, "Ctrl+Shift+S", OpenSettings);
            Add("&File", "E&xit Fido", Keys.None, "", ExitFully);
            Add("&Go", "Go to a &date", Keys.Control | Keys.G, "Ctrl+G", GoToDate);
            Add("&Go", "&Find words", Keys.Control | Keys.F, "Ctrl+F", Find);
            Add("&Go", "&Calendar", Keys.Control | Keys.K, "Ctrl+K", OpenCalendar);
            Add("&Go", "&When did I...? (ask your journal)", Keys.Control | Keys.Shift | Keys.W, "Ctrl+Shift+W", () => { using (var w = new WhenWindow(_journal)) { w.ShowDialog(this); if (w.GoToEntry != null) { Select(w.GoToEntry); Speech.Say(DateText.DateAndTime(w.GoToEntry.When), false); } } });
            Add("&Go", "&Reminders", Keys.Control | Keys.Shift | Keys.K, "Ctrl+Shift+K", () => { using (var w = new RemindersWindow(Reminders)) w.ShowDialog(this); });
            Add("Fi&do", "&What do you think? (Fido's thoughts on this entry)", Keys.Control | Keys.T, "Ctrl+T", () => { var e = Selected; if (e != null) Think(e, true); });
            Add("Fi&do", "&Remove the last message in this entry's conversation with Fido", Keys.Control | Keys.Shift | Keys.T, "Ctrl+Shift+T", RemoveThought);
            Add("Fi&do", "&Learn about me, or how far along Fido's reading is", Keys.Control | Keys.Shift | Keys.L, "Ctrl+Shift+L", LearnCommand);
            Add("Fi&do", "Reply to &Fido (in the conversation under the entry)", Keys.Control | Keys.Shift | Keys.F, "Ctrl+Shift+F", ReplyToFido);
            Add("Fi&do", "&Move this entry into another entry's conversation", Keys.Control | Keys.Shift | Keys.O, "Ctrl+Shift+O", MoveEntry);
            Add("&File", "Save as Word documents by year (ex&port)", Keys.Control | Keys.Shift | Keys.X, "Ctrl+Shift+X", () => ExportUi.Run(this, _journal, _password));
            Add("&File", "Add &files to this entry", Keys.Control | Keys.Shift | Keys.D, "Ctrl+Shift+D", AddFilesToEntry);
            Add("Fi&do", "What's in this entry's &pictures?", Keys.Control | Keys.Shift | Keys.P, "Ctrl+Shift+P", LookAtEntry);
            Add("Fi&do", "Look at all my pictures, so they can be &found", Keys.None, "", LookAtAll);
            Add("Fi&do", "&About Fido's opinions", Keys.None, "", () => ThoughtsUi.ShowNotice(this));
            Add("&Go", "&Inbox (voice messages to check)", Keys.Control | Keys.Shift | Keys.I, "Ctrl+Shift+I", OpenInbox);
            Add("&Go", "Open a &link in this entry", Keys.Control | Keys.L, "Ctrl+L", OpenLink);
            Add("&Go", "Check &email now", Keys.Control | Keys.Shift | Keys.E, "Ctrl+Shift+E", () => { if (!EmailUi.Connected(_app)) Speech.Say("Email isn't set up. Set it up in Settings, Connections."); else _email.Run(this, _app, _journal, false); });
            Add("&Go", "Check Mastodon &now", Keys.Control | Keys.Shift | Keys.M, "Ctrl+Shift+M", () => { if (!MastodonSync.Connected(_app)) Speech.Say("Mastodon isn't connected. Connect it in Settings, Connections."); else _mastodon.Run(this, _app, _journal, false); });
            Add("&Go", "On &this day", Keys.Control | Keys.D, "Ctrl+D", OnThisDay);
            Add("&Go", "View &quotes", Keys.Control | Keys.Shift | Keys.Q, "Ctrl+Shift+Q", ViewQuotes);
            Add("&Go", "Entries &missing a time", Keys.Control | Keys.Shift | Keys.Y, "Ctrl+Shift+Y", MissingTimes);
            Add("&Go", "&Newest entry", Keys.Control | Keys.Home, "Ctrl+Home", () => Select(0));
            Add("&Go", "&Oldest entry", Keys.Control | Keys.End, "Ctrl+End", () => Select(_shown.Count - 1));
            Add("&Go", "Previous mont&h", Keys.Control | Keys.PageDown, "Ctrl+Page Down", () => JumpMonth(-1));
            Add("&Go", "Next mon&th", Keys.Control | Keys.PageUp, "Ctrl+Page Up", () => JumpMonth(1));
            Add("&Help", "&Keyboard shortcuts", Keys.F1, "F1", ShowShortcuts);
            Add("&Help", "What Fido &will and won't do", Keys.None, "", () => Ui.Info(this, Ui.NoAdvice));
            Add("&Help", "Check for &updates", Keys.None, "", () => UpdateUi.Check(this, _app, false));
            Add("&Help", "&About Fido", Keys.None, "", () => Ui.Info(this, "Fido " + Program.VersionNumber + "\r\nYour secrets are safe with me.\r\n\r\nFido is Latin for \"I trust.\""));
        }

        MenuStrip BuildMenu()
        {
            var strip = new MenuStrip();
            foreach (var group in Commands.GroupBy(c => c.Menu))
            {
                var top = new ToolStripMenuItem(group.Key);
                foreach (var c in group)
                {
                    var cmd = c;
                    var item = new ToolStripMenuItem(c.Name) { ShortcutKeyDisplayString = c.KeyText };
                    item.Click += (s, e) => cmd.Run();
                    top.DropDownItems.Add(item);
                }
                strip.Items.Add(top);
            }
            return strip;
        }

        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            var c = Commands.FirstOrDefault(x => x.Keys != Keys.None && x.Keys == keyData && x.Keys != (Keys.Alt | Keys.F4));
            if (c != null && (ActiveControl == _list || !(keyData == (Keys.Control | Keys.Home) || keyData == (Keys.Control | Keys.End)))) { c.Run(); return true; }
            return base.ProcessCmdKey(ref msg, keyData);
        }

        // ---- opening and saving ----

        void Start()
        {
            Sounds.Play(Sound.Startup, false);
            if (!Unlock()) { ExitFully(); return; }
            AfterUnlock();
            Reminders.Start();
            _telegram.Start();
            if (_app.CheckUpdatesAtStart) UpdateUi.CheckQuietly(this, _app);
        }

        /// <summary>First run, or opening the journal (with its password). False if the user gave up.</summary>
        bool Unlock()
        {
            if (!_app.FirstRunDone || string.IsNullOrEmpty(_app.JournalFile))
            {
                if (!FirstRun.Run(this, _app, out _password)) return false;
                Storage.SaveAppSettings(_app);
                if (File.Exists(_app.JournalFile)) { if (!Open()) return false; }
                else { _journal = new Journal(); Save(); }
            }
            else if (!Open()) return false;
            _unlocked = true;
            return true;
        }

        void AfterUnlock()
        {
            Refill(null);
            BackUpDaily();
            var words = _journal.Entries.Count == 0 ? "Fido is ready. Your journal is empty. Press Control N to write your first entry." : "Fido is ready. " + DateText.Count(_journal.Entries.Count, "entry", "entries") + ".";
            int today = Calendar.Upcoming(Reminders.Data, DateTime.Now).Count(x => x.Value.Date == DateTime.Today);
            if (today > 0) words += " Today's calendar has " + DateText.Count(today, "event", "events") + ". Control K opens it.";
            int missing = Media.Missing(_app.JournalFile, _journal).Count;
            if (missing > 0) words += " " + DateText.Count(missing, "recording is", "recordings are") + " missing from the folder " + Media.Folder(_app.JournalFile) + ".";
            Speech.Say(words, false);
            _list.Focus();
            TakeIncoming();
            if (_journal.Inbox.Count > 0) Speech.Say(DateText.Count(_journal.Inbox.Count, "voice message is", "voice messages are") + " waiting to be checked. Control Shift I opens the inbox.", false);
            _mastodon.Run(this, _app, _journal, true);
            _email.Run(this, _app, _journal, true);
            ResumeLearningSoon();
            OfferFoldReplies();
            _syncTimer.Start();
        }

        /// <summary>The list again, staying on the same entry.</summary>
        public void RefillKeep() { Refill(Selected); }

        /// <summary>
        /// Brings in what came from Telegram: words and pictures become entries; voice messages go to the inbox,
        /// to be checked before they're saved. Waits while the journal is locked.
        /// </summary>
        public void TakeIncoming()
        {
            if (!_unlocked) return;
            List<Incoming> items;
            lock (TelegramListener.QueueLock) { var q = Telegram.LoadQueue(); items = q.Items; q.Items = new List<Incoming>(); Telegram.SaveQueue(q); }
            if (items.Count == 0) return;
            int entries = 0, toCheck = 0;
            foreach (var inc in items)
            {
                var e = new Entry { When = inc.When, Text = inc.Text ?? "", Source = "telegram", Tags = new List<string> { "Telegram" } };
                if (inc.File != null)
                {
                    try
                    {
                        string temp = Telegram.TakeFile(inc);
                        e.Attachments.Add(Media.Add(_app.JournalFile, _password, temp, inc.Name ?? "Attachment"));
                        File.Delete(temp);
                    }
                    catch { }
                    Telegram.DropFile(inc);
                }
                e.Fingerprint = Fingerprint.Of(e.When, e.Text);
                if (inc.Kind == "voice") { _journal.Inbox.Add(e); toCheck++; }
                else { _journal.Entries.Add(e); entries++; }
            }
            Save();
            Refill(Selected);
            var words = new List<string>();
            if (entries > 0) words.Add(DateText.Count(entries, "entry", "entries") + " from Telegram added");
            if (toCheck > 0) words.Add(DateText.Count(toCheck, "voice message", "voice messages") + " waiting in the inbox, Control Shift I");
            Sounds.Play(Sound.Saved);
            Speech.Say(string.Join(". ", words) + ".", false);
        }

        void OpenInbox()
        {
            while (true)
            {
                Entry chosen;
                using (var w = new InboxWindow(_journal))
                {
                    var r = w.ShowDialog(this);
                    if (w.DeletedAny) Save();
                    if (r != DialogResult.OK || w.Open == null) return;
                    chosen = w.Open;
                }
                // Turn the voice message into words in the entry window, where they can be checked before saving.
                string audio = null; bool temp = false;
                try { if (chosen.Attachments.Count > 0) audio = Media.Playable(_app.JournalFile, _password, chosen.Attachments[0], out temp); } catch { }
                using (var d = new EntryDialog(_journal, chosen, true, Context()) { TranscribeWhenShown = audio })
                {
                    var r = d.ShowDialog(this);
                    if (temp) { try { File.Delete(audio); } catch { } }
                    if (d.JournalListsChanged) Save();
                    if (r != DialogResult.OK) return;
                    _journal.Inbox.Remove(chosen);
                    _journal.Entries.Add(chosen);
                    Save();
                    Refill(chosen);
                    Sounds.Play(Sound.Saved);
                    Speech.Say("Entry saved." + (_journal.Inbox.Count > 0 ? " " + DateText.Count(_journal.Inbox.Count, "more is", "more are") + " waiting." : ""));
                    OfferEvents(chosen);
                    LookThenThink(chosen);
                }
                if (_journal.Inbox.Count == 0) return;
            }
        }

        void OpenLink()
        {
            var e = Selected;
            if (e == null) return;
            Ui.OpenLinks(this, Links.InEntry(e, _journal));
        }

        /// <summary>Moves the selected entry into the conversation under another entry (as your reply, or as Fido's thought).</summary>
        void MoveEntry()
        {
            var src = Selected;
            if (src == null) return;
            string why = Thoughts.CannotMove(src);
            if (why != null) { Ui.Problem(this, why); return; }
            Entry target = null;
            var fido = Learn.FidosEntry(_journal);
            int where = fido == null ? 1 : Ui.Choose(this, "Move into a conversation", "Which entry's conversation should this entry join?", "Fido's entry about you", "Another entry (search for it)", "Cancel");
            if (where == 0) target = fido;
            else if (where == 1)
                using (var w = new FindWindow(_journal, "Find the entry to move it under", "Move it here"))
                    if (w.ShowDialog(this) == DialogResult.OK) target = w.Chosen;
            if (target == null) return;
            if (ReferenceEquals(target, src)) { Ui.Problem(this, "An entry can't be moved into itself."); return; }
            int who = Ui.Choose(this, "Whose words are these?", "Is this entry something you said, or something Fido said?", "My reply", "Fido's thought", "Cancel");
            if (who < 0 || who > 1) return;
            string left = Thoughts.LeftBehind(src);
            string preview = Regex.Replace(src.Text ?? "", @"\s+", " ").Trim(); if (preview.Length > 100) preview = preview.Substring(0, 100) + "...";
            if (!Ui.YesNo(this, "Move the entry from " + DateText.DateAndTime(src.When) + " (\"" + preview + "\") into the conversation under the entry from " + DateText.DateAndTime(target.When) + "? " +
                "It will show there as " + (who == 0 ? "your reply" : "Fido's thoughts") + ", with its own date and time, and the entry itself goes away." +
                (left.Length > 0 ? " The details that don't come along: " + left + "." : "") + " Your journal is backed up first.", true)) return;
            try { Storage.Backup(_app, _app.JournalFile); } catch (Exception ex) { Ui.Problem(this, "The backup didn't work, so nothing was moved: " + ex.Message); return; }
            string problem = Thoughts.MoveIntoThread(_journal, src, target, who == 1);
            if (problem != null) { Ui.Problem(this, problem); return; }
            if (who == 0 && _journal.Learning != null && _journal.Learning.Summary != null) _journal.Learning.Stale = true;
            Save();
            Refill(target);
            Sounds.Play(Sound.Saved);
            Speech.Say("Moved into the conversation under the entry from " + DateText.DateAndTime(target.When) + ".");
        }

        bool Open()
        {
            string file = _app.JournalFile;
            if (!File.Exists(file))
            {
                int c = Ui.Choose(this, "Journal not found", "Fido couldn't find your journal at " + file + ".", "Find it", "Start a new journal there", "Exit");
                if (c == 0)
                {
                    using (var d = new OpenFileDialog { Filter = "Fido journals (*.fido)|*.fido|All files|*.*", Title = "Find your journal" })
                    {
                        if (d.ShowDialog(this) != DialogResult.OK) return false;
                        _app.JournalFile = d.FileName; Storage.SaveAppSettings(_app);
                        return Open();
                    }
                }
                if (c == 1) { _journal = new Journal(); Save(); return true; }
                return false;
            }
            string pw = null;
            for (int tries = 0; ; tries++)
            {
                if (Storage.IsLocked(file))
                {
                    pw = Ui.AskPassword(this, "Fido", tries == 0 ? "Type your journal's password." : "That password didn't open your journal. Try again.");
                    if (pw == null) return false;
                }
                try { _journal = Storage.Load(file, pw); _password = pw; return true; }
                catch (WrongPasswordException) { if (!Storage.IsLocked(file)) throw; }
                catch (JournalFileException ex) { Ui.Problem(this, ex.Message + "\r\n\r\nBackups are in " + Storage.BackupFolderFor(_app, file) + "."); return false; }
            }
        }

        public void Save()
        {
            try { Storage.Save(_journal, _app.JournalFile, _password); }
            catch (Exception ex) { Ui.Problem(this, "Fido couldn't save your journal: " + ex.Message + "\r\nYour last saved copy is still there."); }
        }

        void BackUpDaily()
        {
            if (_app.BackupsOff || (DateTime.Now - _app.LastBackup).TotalHours < 20) return;
            BackUp(false);
        }

        void BackUp(bool say)
        {
            try
            {
                Save();
                var f = Storage.Backup(_app, _app.JournalFile);
                Storage.SaveAppSettings(_app);
                if (say) Speech.Say("Backed up to " + Path.GetDirectoryName(f) + ".");
            }
            catch (Exception ex) { if (say) Ui.Problem(this, "The backup didn't work: " + ex.Message); }
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            _telegram.Stop();
            try { FidoVoice.Stop(); Speech.Stop(); } catch { }   // nothing Fido said keeps talking once he's closed
            Storage.SaveAppSettings(_app);
            Reminders.Stop();
            _tray.Visible = false;
            _tray.Dispose();
            base.OnFormClosed(e);
        }

        // ---- the list ----

        /// <summary>
        /// The whole entry on one line, for the list: nothing is cut off, so the screen reader reads all of it.
        /// </summary>
        public static string Line(Entry e, Journal j)
        {
            var parts = new List<string> { DateText.DateAndTime(e.When) + (e.TimeGuessed ? " (time missing)" : "") };
            parts.Add(e.DoingText());
            if (!string.IsNullOrEmpty(e.Feeling)) parts.Add("Feeling " + e.Feeling.ToLowerInvariant());
            if (e.MusicText().Length > 0) parts.Add("Listening to " + e.MusicText());
            if (!string.IsNullOrEmpty(e.Weather)) parts.Add("Weather: " + e.Weather);
            parts.Add(System.Text.RegularExpressions.Regex.Replace(e.Text ?? "", @"\s*\n\s*", " ").Trim());
            if (e.Tags.Count > 0) parts.Add("Tags: " + string.Join(", ", e.Tags));
            foreach (var id in e.QuoteIds) { var q = j.FindQuote(id); if (q != null) parts.Add("Quote: " + QuoteDialog.Line(q)); }
            foreach (var n in Thoughts.Thread(e)) parts.Add(Thoughts.Heading(n) + ": " + Thoughts.NoteText(n));
            if (e.Attachments.Count > 0) parts.Add((e.Attachments.Count == 1 ? "Attachment: " + e.Attachments[0].Name : DateText.Count(e.Attachments.Count, "attachment", "attachments")) + ", Control P opens");
            return string.Join(". ", parts.Where(p => !string.IsNullOrEmpty(p)).Select(p => p.TrimEnd('.', ' ')).Where(p => p.Length > 0)) + ".";
        }

        public static string FullText(Entry e, Journal j)
        {
            var lines = new List<string> { DateText.DateAndTime(e.When) + (e.TimeGuessed ? " (no time was written; this is a placeholder)" : "") };
            if (e.DoingText().Length > 0) lines.Add(e.DoingText());
            if (!string.IsNullOrEmpty(e.Feeling)) lines.Add("Feeling " + e.Feeling.ToLowerInvariant());
            if (e.MusicText().Length > 0) lines.Add("Listening to " + e.MusicText());
            if (!string.IsNullOrEmpty(e.Weather)) lines.Add("Weather: " + e.Weather);
            if (e.Tags.Count > 0) lines.Add("Tags: " + string.Join(", ", e.Tags));
            lines.Add("");
            lines.Add(e.Text ?? "");
            foreach (var id in e.QuoteIds)
            {
                var q = j.FindQuote(id);
                if (q != null) { lines.Add(""); lines.Add("Quote: " + QuoteDialog.Line(q)); }
            }
            foreach (var n in Thoughts.Thread(e)) { lines.Add(""); lines.Add(Thoughts.Heading(n) + ":"); lines.Add(Thoughts.NoteText(n)); }
            return string.Join("\r\n", lines).Replace("\r\n", "\n").Replace("\n", "\r\n");
        }

        void Refill(Entry select)
        {
            _listPending = false;
            _shown = _journal.Newest().ToList();
            _list.BeginUpdate();
            _list.Items.Clear();
            if (_shown.Count == 0) _list.Items.Add("No entries yet. Press Control N to write one.");
            foreach (var e in _shown) _list.Items.Add(Line(e, _journal));
            _list.EndUpdate();
            int i = select == null ? 0 : _shown.IndexOf(select);
            if (_list.Items.Count > 0) _list.SelectedIndex = Math.Max(0, i);
            ShowSelected();
            Text = "Fido - " + Path.GetFileNameWithoutExtension(_app.JournalFile ?? "Journal");
        }

        bool _quietView, _viewStale, _listPending;

        /// <summary>
        /// Brings in something Fido did in the background (a thought, a new entry). If you're on the list, it waits, because
        /// changing the list under you makes the screen reader read the entry out again over Fido's voice; it comes in when you
        /// leave the list, press a key in it, or switch windows. Anywhere else it comes in at once, without touching the entry
        /// text you're reading.
        /// </summary>
        void RefillLater(Entry changed)
        {
            if (ContainsFocus && ActiveControl == _list)
            {
                _listPending = true;
                if (ReferenceEquals(Selected, changed)) _viewStale = true;   // the entry text box updates when you go there
                return;
            }
            _quietView = true;
            try { Refill(Selected ?? changed); } finally { _quietView = false; }
        }

        void FlushPending()
        {
            if (!_listPending) return;
            Refill(Selected);
        }

        Entry Selected { get { int i = _list.SelectedIndex; return i >= 0 && i < _shown.Count ? _shown[i] : null; } }

        void ShowSelected()
        {
            if (_quietView && _view.Focused) { _viewStale = true; return; }   // not while you're reading it
            _viewStale = false;
            var e = Selected; _view.Text = e == null ? "" : FullText(e, _journal);
        }

        public void Select(Entry e) { int i = _shown.IndexOf(e); if (i >= 0) { _list.SelectedIndex = i; _list.Focus(); } }

        void Select(int i) { if (_shown.Count == 0) return; _list.SelectedIndex = Math.Max(0, Math.Min(_shown.Count - 1, i)); _list.Focus(); }

        void ListKeyDown(object sender, KeyEventArgs e)
        {
            FlushPending();
            if (e.KeyCode == Keys.Enter && e.Modifiers == Keys.None) { EditSelected(); e.Handled = e.SuppressKeyPress = true; }
            else if (e.KeyCode == Keys.Delete && e.Modifiers == Keys.None) { DeleteSelected(); e.Handled = e.SuppressKeyPress = true; }
        }

        void JumpMonth(int direction)
        {
            var cur = Selected;
            if (cur == null) return;
            var month = new DateTime(cur.When.Year, cur.When.Month, 1);
            Entry target = direction < 0
                ? _shown.FirstOrDefault(x => x.When < month)                                  // newest entry of an earlier month
                : _shown.LastOrDefault(x => x.When >= month.AddMonths(1));                    // oldest entry of a later month
            if (target == null) { Speech.Say(direction < 0 ? "No earlier months." : "No later months."); return; }
            if (direction > 0) target = _shown.Where(x => x.When.Year == target.When.Year && x.When.Month == target.When.Month).First();
            Select(target);
            Speech.Say(DateText.MonthYear(target.When) + ", " + DateText.Count(_shown.Count(x => x.When.Year == target.When.Year && x.When.Month == target.When.Month), "entry", "entries") + ".", false);
        }

        // ---- commands ----

        EntryContext Context() { return new EntryContext { App = _app, JournalFile = _app.JournalFile, Password = _password }; }

        void NewEntry() { NewEntry(false); }

        void NewEntry(bool byVoice)
        {
            var e = new Entry { When = DateText.ToMinute(DateTime.Now) };
            using (var d = new EntryDialog(_journal, e, true, Context()) { StartRecordingWhenShown = byVoice })
            {
                var r = d.ShowDialog(this);
                if (d.JournalListsChanged) Save();
                if (r != DialogResult.OK) return;
                _journal.Entries.Add(e);
                Save();
                Refill(e);
                Sounds.Play(Sound.Saved);
                Speech.Say("Entry saved.");
                OfferEvents(e);
                LookThenThink(e);
            }
        }

        void EditSelected()
        {
            var e = Selected;
            if (e == null) return;
            using (var d = new EntryDialog(_journal, e, false, Context()))
            {
                var r = d.ShowDialog(this);
                if (d.JournalListsChanged) Save();
                if (r != DialogResult.OK) return;
                Save();
                Refill(e);
                Sounds.Play(Sound.Saved);
                Speech.Say("Entry saved.");
                OfferEvents(e);
                LookThenThink(e);
            }
        }

        /// <summary>After an entry is saved: offers any future plans in it for the calendar, one at a time.</summary>
        void OfferEvents(Entry entry)
        {
            if (_app.EventsFromEntriesOff) return;
            var found = EventFinder.Find(entry.Text, entry.When, DateTime.Now);
            foreach (var f in found.Take(5))
            {
                bool already = Reminders.Data.Events.Any(x => x.EntryId == entry.Id && x.Start.Date == f.Date && string.Equals(x.Title, f.Title, StringComparison.OrdinalIgnoreCase));
                if (already) continue;
                string when = f.Time == null ? DateText.Date(f.Date) + " (no time was written; it would be all day)" : DateText.DateAndTime(f.When);
                int c = Ui.Choose(this, "Possible event", "Fido found something that might be an event:\r\n\r\n" + f.Title + ", " + when + ".\r\n\r\nAdd it to your calendar?", "Add it", "Change it first", "Not an event");
                if (c != 0 && c != 1) continue;
                var ev = new CalendarEvent { Title = f.Title, Start = f.When, AllDay = f.Time == null, EntryId = entry.Id,
                    Reminders = f.Time == null ? new List<string> { RemindWhen.MorningOf } : new List<string> { RemindWhen.MorningOf, RemindWhen.HourBefore } };
                if (c == 1) using (var d = new EventDialog(ev, _app, true)) if (d.ShowDialog(this) != DialogResult.OK) continue;
                Reminders.Add(ev, this);
                Speech.Say("Added to your calendar: " + ev.Title + ", " + ev.WhenText(ev.Start) + ".");
            }
        }

        /// <summary>
        /// Fido's thoughts on an entry, from its brain on this computer: an opinion based on earlier entries, and answers
        /// to things the user wondered about (from Wikipedia, with the source). Asked: always answers. Not asked (after
        /// saving): speaks up only when an earlier entry matches well or there's a question, and only if the brain is here.
        /// </summary>
        void Think(Entry entry, bool asked)
        {
            if (Learn.IsToFido(entry)) { if (!asked) AnsweredFido(); return; }
            if (Learn.IsFidos(entry))
            {
                // Fido's own entry: it only speaks again when the user has just replied to it.
                var last = Thoughts.Thread(entry).LastOrDefault();
                if (!asked || last == null || !last.FromUser) { if (asked) Speech.Say("That's Fido's own entry. To answer it, press Control Shift F."); return; }
            }
            // "When did I last...?" asked of Fido is answered from the journal itself: no brain, no web, and right away.
            {
                var lastU = Thoughts.Thread(entry).LastOrDefault();
                bool reply = lastU != null && lastU.FromUser;
                string said = reply ? lastU.Text : entry.Text;
                var wq = reply || System.Text.RegularExpressions.Regex.IsMatch(said ?? "", @"\bfido\b", System.Text.RegularExpressions.RegexOptions.IgnoreCase) ? WhenAsk.Find(said) : null;
                if (wq != null && (reply || asked || !entry.FidoNotes.Any(n => !n.FromUser)))
                {
                    var ans = WhenAsk.Ask(_journal, wq, DateTime.Now, entry);
                    var wn = new FidoNote { When = DateText.ToMinute(DateTime.Now), Text = ans.Text };
                    entry.FidoNotes.Add(wn); Save(); RefillLater(entry); Sounds.Play(Sound.Words);
                    SayThought("Fido says: " + ans.Text + " Control Shift W lists every entry about it.");
                    return;
                }
            }
            // Something you asked Fido outright ("Fido, look up Luke 1:35") is always answered, even in a short entry, and even if his unprompted thoughts are off.
            bool promoted = false;
            if (!asked && !_app.LookUpOff && Brain.Ready(_app.BrainModel))
            {
                var lastMsg = Thoughts.Thread(entry).LastOrDefault();
                if (Thoughts.Requests(lastMsg != null && lastMsg.FromUser ? lastMsg.Text : entry.Text).Count > 0) { asked = true; promoted = true; }
            }
            // Fido doesn't add a second thought on his own while his last one hasn't been answered.
            { var lastT = Thoughts.Thread(entry).LastOrDefault(); if (!asked && lastT != null && !lastT.FromUser) return; }
            if (!asked && (_app.ThoughtsOfferOff || !Brain.Ready(_app.BrainModel) || (entry.Text ?? "").Length < 60)) return;
            if (_thinking) { if (asked) Speech.Say("Fido is still thinking about another entry."); return; }
            if (asked && !ThoughtsUi.Ensure(this, _app)) return;
            var welcome = asked ? Thoughts.Welcome(entry) : null;
            if (welcome != null) { entry.FidoNotes.Add(welcome); Save(); RefillLater(entry); Sounds.Play(Sound.Words); SayThought("Fido says: " + welcome.Text); return; }
            if (!_app.OpinionNoticeShown) { _app.OpinionNoticeShown = true; Storage.SaveAppSettings(_app); ThoughtsUi.ShowNotice(this); }
            if (asked && !promoted && _journal.Learning == null && _journal.Entries.Count(x => !Learn.IsFidos(x)) >= 5) OfferLearning(true);
            var related = Thoughts.Relevant(_journal, entry, 6);
            // Fido only looks something up (and gives a link) when the user asks him to: in the entry, or in their latest reply.
            var lastNote = Thoughts.Thread(entry).LastOrDefault();
            string askText = lastNote != null && lastNote.FromUser ? lastNote.Text : entry.Text;
            var wonders = _app.LookUpOff ? new List<string>() : Thoughts.Requests(askText);
            if (!asked && !Thoughts.WorthOffering(related, wonders)) return;
            _thinking = true;
            if (_learnCancel != null) try { _learnCancel.Cancel(); } catch { }
            if (asked) Speech.Say("Fido is thinking. This can take a little while.", false);
            bool replying = lastNote != null && lastNote.FromUser;
            string model = Brain.Pick(_app.BrainModel, wonders.Count > 0 ? Brain.Job.LookUp : replying ? Brain.Job.Reply : Brain.Job.Thought, askText);
            string known = Learn.Known(_journal);
            string recent = Thoughts.Recent(_journal, entry, DateTime.Now), yourName = _app.YourName;
            var sites = Brain.ParseSites(_app.SearchSites).Take(3).ToList();
            new System.Threading.Thread(() =>
            {
                FidoNote note = null; Exception failed = null;
                try
                {
                    // Every lookup runs at once, and Fido waits for them no longer than a minute: a slow site can't keep him from answering.
                    var jobs = new List<System.Threading.Tasks.Task<Lookup>>();
                    foreach (var w in wonders)
                    {
                        string q = w;
                        var named = sites.Where(x => Brain.Wants(askText, x)).ToList();   // a site named anywhere in what you wrote, or a verse for a Bible
                        if (named.Count == 0) jobs.Add(System.Threading.Tasks.Task.Run(() => Brain.LookUp(q)));   // none named: Wikipedia, then the sites you added
                        foreach (var site in named.Count > 0 ? named : sites)
                        {
                            var st = site;
                            jobs.Add(System.Threading.Tasks.Task.Run(() => st.IsBible ? Brain.LookUpBible(q, st) : Brain.LookUpSite(q, st.Host)));
                        }
                    }
                    try { System.Threading.Tasks.Task.WaitAll(jobs.ToArray(), 60000); } catch { }
                    var lookups = jobs.Where(j => j.Status == System.Threading.Tasks.TaskStatus.RanToCompletion).Select(j => j.Result).ToList();
                    if (lookups.Count < jobs.Count) lookups.Add(new Lookup { Question = wonders[0], Problem = "it took too long" });
                    if (lookups.Any(x => x.Extract != null)) lookups = lookups.Where(x => x.Extract != null).ToList();   // leave out searches that found nothing
                    note = Thoughts.DirectAnswer(lookups);   // a Bible verse is read out as it is: no waiting for the brain
                    if (note == null)
                    {
                        bool lookup = lookups.Any(x => x.Extract != null);
                        bool fell;
                        var reply = Brain.Ask(model, Thoughts.Prompt(entry, related, lookups, DateTime.Now, known, recent, yourName), System.Threading.CancellationToken.None, lookup ? 220 : 320, true, out fell);
                        note = Thoughts.Note(reply, lookups);
                        if (fell) note.Text += " (The Smarter brain couldn't start, so the Quicker brain answered.)";
                    }
                }
                catch (Exception ex) { failed = ex; }
                try
                {
                    BeginInvoke((Action)(() =>
                    {
                        _thinking = false;
                        if (failed != null) { if (asked) SpeechUi.Problem(this, failed); return; }
                        if (note == null || note.Text.Length == 0) { if (asked) Speech.Say("Fido didn't have anything to say."); return; }
                        if (!_journal.Entries.Contains(entry)) return;
                        entry.FidoNotes.Add(note);
                        Save();
                        RefillLater(entry);
                        Sounds.Play(Sound.Words);
                        string words = (asked ? "Fido says: " : "Fido has a thought about your entry from " + DateText.DateAndTime(entry.When) + ": ") + Thoughts.SpokenText(note);
                        words += " It's in the entry, under Fido's thoughts. Control Shift F replies.";
                        SayThought(words);
                    }));
                }
                catch { _thinking = false; }
            }) { IsBackground = true }.Start();
        }

        void SayThought(string words) { if (!FidoVoice.Say(words)) Speech.Say(words, false); }

        // ---- Fido reads the whole journal and writes what it's learned ----

        System.Threading.Thread _learnThread;
        volatile bool _learnStop;
        System.Threading.CancellationTokenSource _learnCancel;
        int _learnDone, _learnSaid, _learnFailures;
        static int RetrySeconds = 30;
        long _learnCharsRead;

        /// <summary>Minutes left: from how fast Fido has really been reading, once it has read a couple of times; a guess before that.</summary>
        double MinutesLeft()
        {
            long unreadChars = Learn.Unread(_journal).Sum(e => (long)Math.Min(Learn.ChunkChars / 2, (e.Text ?? "").Length + 60));
            if (_learnDone >= 2 && _learnCharsRead > 0) return (DateTime.Now - _learnStarted).TotalMinutes / _learnCharsRead * unreadChars;
            return Learn.MinutesGuess(_journal, _app.BrainModel == "qwen2.5-3b");
        }

        [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern uint SetThreadExecutionState(uint flags);

        /// <summary>While Fido reads and the laptop is plugged in, the computer doesn't go to sleep by itself (the screen still can).</summary>
        void KeepAwake(bool on)
        {
            try
            {
                const uint Continuous = 0x80000000, SystemRequired = 0x1;
                if (on && SystemInformation.PowerStatus.PowerLineStatus == PowerLineStatus.Online) SetThreadExecutionState(Continuous | SystemRequired);
                else SetThreadExecutionState(Continuous);
            }
            catch { }
        }
        DateTime _learnStarted;

        bool IsLearning { get { return _learnThread != null && _learnThread.IsAlive; } }

        static string Duration(double minutes)
        {
            if (minutes < 2) return "a minute or two";
            if (minutes < 90) return "about " + DateText.Count((int)Math.Round(minutes), "minute", "minutes");
            return "about " + DateText.Count((int)Math.Round(minutes / 60), "hour", "hours");
        }


        void OfferLearning(bool first)
        {
            var l = _journal.Learning;
            if (l == null) { _journal.Learning = l = new Learning(); Save(); }
            int unread = Learn.Unread(_journal).Count;
            if (!first && unread == 0 && !l.Stale && l.Summary != null)
            {
                if (!Ui.YesNo(this, "Fido has read all of your journal and its entry about you is up to date. Write that entry again anyway?", false)) return;
                l.Stale = true;
            }
            else if (unread > 0)
            {
                string what = l.Read.Count == 0
                    ? "Would you like Fido to read your whole journal (" + DateText.Count(unread, "entry", "entries") + ") and write one entry about what it's learned about you? You can answer that entry to help Fido understand you better."
                    : "Fido has " + DateText.Count(unread, "entry", "entries") + " it hasn't read yet. Read them and update the entry about what Fido has learned?";
                int c = Ui.Choose(this, "Fido learns about you",
                    what + " Fido reads on this computer, in the background, while you keep using Fido and your computer. If you close Fido, it carries on where it left off next time. " +
                    "A rough guess: " + Duration(Learn.MinutesGuess(_journal, _app.BrainModel == "qwen2.5-3b") + 5) + ", and Fido gives a better one once it has read for a while. Fido will say how it's going, and Control Shift L tells you how far along it is.",
                    "Yes, start reading", "Not now");
                if (c != 0) return;
            }
            StartLearning();
            Speech.Say("Fido has started reading. It will let you know when it's done.", false);
        }

        void LearnCommand()
        {
            if (IsLearning)
            {
                int pct = Math.Min(99, Learn.PercentRead(_journal));
                string left = " " + Duration(MinutesLeft() + 3) + " to go" + (_learnDone >= 2 ? "." : ", but that's a rough guess until Fido has read for a while.");
                int c = Ui.Choose(this, "Fido is reading", "Fido has read about " + pct + " percent of your journal." + left, "Keep reading", "Stop for now");
                if (c == 1) { StopLearning(true); Speech.Say("Fido stopped reading. Control Shift L carries on from where it left off."); }
                return;
            }
            if (!ThoughtsUi.Ensure(this, _app)) return;
            if (_journal.Entries.Count(x => !Learn.IsFidos(x)) == 0) { Speech.Say("Your journal is empty, so there's nothing for Fido to read yet."); return; }
            OfferLearning(false);
        }

        void StartLearning()
        {
            if (IsLearning || !_unlocked) return;
            var l = _journal.Learning ?? (_journal.Learning = new Learning());
            l.Running = true;
            Save();
            _learnDone = 0; _learnSaid = Learn.PercentRead(_journal) / 25; _learnStarted = DateTime.Now; _learnStop = false;
            _learnCharsRead = 0;
            KeepAwake(true);
            var journal = _journal; string model = Brain.Pick(_app.BrainModel, Brain.Job.Reading, "");
            _learnThread = new System.Threading.Thread(() => LearnLoop(journal, model)) { IsBackground = true, Priority = System.Threading.ThreadPriority.BelowNormal };
            _learnThread.Start();
        }

        /// <summary>Stops reading. Remembered = true when the user stopped it (so it doesn't carry on by itself next time).</summary>
        void StopLearning(bool remembered)
        {
            _learnStop = true;
            if (_learnCancel != null) try { _learnCancel.Cancel(); } catch { }
            KeepAwake(false);
            if (remembered && _journal.Learning != null) { _journal.Learning.Running = false; Save(); }
        }

        void ResumeLearningSoon()
        {
            if (_journal.Learning == null || !_journal.Learning.Running || !Brain.Ready(_app.BrainModel)) return;
            var t = new System.Windows.Forms.Timer { Interval = 60000 };
            t.Tick += (s, e) => { t.Stop(); t.Dispose(); if (_unlocked && _journal.Learning != null && _journal.Learning.Running && !IsLearning) StartLearning(); };
            t.Start();
        }

        /// <summary>True when the journal Fido is reading is still the one that's open (it isn't when the journal was locked).</summary>
        bool StillOpen(Journal journal) { return !_learnStop && _unlocked && ReferenceEquals(journal, _journal) && journal.Learning != null; }

        void LearnLoop(Journal journal, string model)
        {
            while (!_learnStop)
            {
                while ((_thinking || _looking) && !_learnStop) System.Threading.Thread.Sleep(500);
                if (_learnStop) return;
                LearnChunk chunk = null; List<LearnedPart> group = null; List<KeyValuePair<string, string>> prompt = null; int maxTokens = Learn.NotesTokens; bool open = false;
                try
                {
                    Invoke((Action)(() =>
                    {
                        open = StillOpen(journal);
                        if (!open) return;
                        var l = journal.Learning;
                        chunk = Learn.NextChunk(journal);
                        if (chunk != null) { prompt = Learn.ReadPrompt(chunk); return; }
                        group = Learn.ToCondense(l);
                        if (group != null) { prompt = Learn.CondensePrompt(group); maxTokens = 700; return; }
                        if (l.Stale || l.Summary == null) { prompt = Learn.SummaryPrompt(l, Learn.Answers(journal), DateTime.Now); maxTokens = 900; }
                    }));
                }
                catch { return; }
                if (!open) return;
                if (prompt == null) { try { Invoke((Action)(() => { KeepAwake(false); if (StillOpen(journal)) { journal.Learning.Running = false; Save(); } })); } catch { } return; }
                string reply;
                _learnCancel = new System.Threading.CancellationTokenSource();
                try { bool fell; reply = Brain.Ask(model, prompt, _learnCancel.Token, maxTokens, true, out fell); }
                catch (OperationCanceledException) { continue; }
                catch (Exception ex)
                {
                    if (_learnStop || _thinking || _looking) continue;
                    // Often the computer slept, or the brain stopped: wait a little and try again (the brain restarts itself).
                    if (++_learnFailures <= 6)
                    {
                        for (int w = 0; w < RetrySeconds * _learnFailures && !_learnStop; w++) System.Threading.Thread.Sleep(1000);
                        continue;
                    }
                    try { BeginInvoke((Action)(() => { KeepAwake(false); Speech.Say("Fido had to stop reading your journal. " + ex.Message + " Control Shift L tries again.", false); })); } catch { }
                    return;
                }
                _learnFailures = 0;
                try
                {
                    Invoke((Action)(() =>
                    {
                        if (!StillOpen(journal)) return;
                        var l = journal.Learning;
                        if (chunk != null)
                        {
                            l.Parts.Add(new LearnedPart { From = chunk.From, To = chunk.To, Text = Learn.TidyNotes(reply), Entries = chunk.Ids.Count });
                            l.Read.AddRange(chunk.Ids);
                            l.Stale = true;
                            Save();
                            _learnDone++; _learnCharsRead += chunk.Text.Length;
                            int pct = Math.Min(99, Learn.PercentRead(journal));
                            if (pct / 25 > _learnSaid && pct < 100) { _learnSaid = pct / 25; Speech.Say("Fido has read about " + (_learnSaid * 25) + " percent of your journal.", false); }
                        }
                        else if (group != null)
                        {
                            var merged = new LearnedPart { From = group.Min(p => p.From), To = group.Max(p => p.To), Text = Learn.TidyNotes(reply), Entries = group.Sum(p => p.Entries) };
                            int at = l.Parts.IndexOf(group[0]);
                            foreach (var p in group) l.Parts.Remove(p);
                            l.Parts.Insert(Math.Max(0, Math.Min(at, l.Parts.Count)), merged);
                            Save();
                        }
                        else
                        {
                            string summary = Learn.TidySummary(reply);
                            if (summary.Length == 0) { l.Running = false; Save(); _learnStop = true; Speech.Say("Fido couldn't put into words what it learned. Control Shift L tries again.", false); return; }
                            l.Summary = summary; l.SummaryWhen = DateTime.Now; l.Stale = false; l.Running = false;
                            var e = new Entry { When = DateText.ToMinute(DateTime.Now), Text = Learn.EntryText(summary), Source = Learn.Source, Tags = new List<string> { "Fido" } };
                            journal.Entries.Add(e);
                            Save();
                            RefillLater(e);
                            Sounds.Play(Sound.Words);
                            KeepAwake(false);
                            Speech.Say("Fido finished reading your journal and wrote an entry about what it has learned about you. It's your newest entry. To answer it, press Control Shift F.", false);
                            _learnStop = true;
                        }
                    }));
                }
                catch { return; }
            }
        }

        /// <summary>The user wrote to Fido: Fido uses it in its thoughts right away, and offers to update its entry about them.</summary>
        void AnsweredFido()
        {
            if (_journal.Learning == null || _journal.Learning.Summary == null) { Speech.Say("Fido will remember what you told it.", false); return; }
            _journal.Learning.Stale = true; Save();
            if (IsLearning) { Speech.Say("Fido will remember, and use it when it finishes reading.", false); return; }
            if (!Brain.Ready(_app.BrainModel)) return;
            if (Ui.YesNo(this, "Fido will use what you told it in its thoughts right away. Update Fido's entry about what it has learned now, too? It takes a few minutes in the background.", true)) StartLearning();
        }

        void RemoveThought()
        {
            var e = Selected;
            if (e == null) return;
            var last = Thoughts.Thread(e).LastOrDefault();
            if (last == null) { Speech.Say("Nothing has been said under this entry."); return; }
            if (!Ui.YesNo(this, "Remove the last message in this entry's conversation? \r\n\r\n" + Thoughts.Heading(last) + ":\r\n" + Thoughts.NoteText(last), true)) return;
            e.FidoNotes.Remove(last);
            Save(); Refill(e);
            Speech.Say("Removed.");
        }

        /// <summary>
        /// Ctrl+Shift+F: the user's reply goes into the conversation under the selected entry (or under Fido's entry about
        /// the user, when Fido hasn't said anything about the selected one). Fido answers in the same conversation.
        /// </summary>
        void ReplyToFido()
        {
            var entry = Selected;
            if (entry == null) { Speech.Say("Select an entry first."); return; }
            var target = entry;
            bool moved = false;
            if (!Learn.IsFidos(entry) && !entry.FidoNotes.Any(n => !n.FromUser))
            {
                var f = Learn.FidosEntry(_journal);
                if (f != null) { target = f; moved = true; }
            }
            var note = new FidoNote { When = DateText.ToMinute(DateTime.Now), FromUser = true };
            using (var d = new ReplyDialog(note))
            {
                if (moved) Speech.Say("Fido hasn't said anything about this entry, so your reply goes under Fido's entry about you.", false);
                if (d.ShowDialog(this) != DialogResult.OK) return;
            }
            target.FidoNotes.Add(note);
            if (_journal.Learning != null && _journal.Learning.Summary != null) _journal.Learning.Stale = true;
            Save();
            Refill(target);
            Sounds.Play(Sound.Saved);
            if (IsLearning) { Speech.Say("Reply saved. Fido will use it, and can answer when it finishes reading. Control T then asks it to."); return; }
            if (!Brain.Ready(_app.BrainModel)) { Speech.Say("Reply saved. Fido will use what you said. Its brain isn't set up yet, so it can't answer."); return; }
            Speech.Say("Reply saved.", false);
            Think(target, true);
        }

        /// <summary>Entries written to Fido before replies became part of a conversation: offers to move them under Fido's entry.</summary>
        void OfferFoldReplies()
        {
            if (_app.RepliesFoldDeclined) return;
            int n = Learn.FoldableReplies(_journal).Count;
            if (n == 0) return;
            string them = n == 1 ? "it" : "them";
            if (!Ui.YesNo(this, "You wrote " + DateText.Count(n, "entry", "entries") + " to Fido as separate entries. Move " + them + " into the conversation under Fido's entry about you, each with its own date and time? Your journal is backed up first, and nothing you wrote is lost.", true))
            { _app.RepliesFoldDeclined = true; Storage.SaveAppSettings(_app); return; }
            try { Storage.Backup(_app, _app.JournalFile); } catch (Exception ex) { Ui.Problem(this, "The backup didn't work, so nothing was moved: " + ex.Message); return; }
            int moved = Learn.FoldReplies(_journal);
            Save(); Refill(Learn.FidosEntry(_journal));
            Speech.Say(DateText.Count(moved, "reply was", "replies were") + " moved into the conversation under Fido's entry.");
        }

        void NewEvent()
        {
            var ev = new CalendarEvent { Start = DateTime.Today, Reminders = new List<string> { RemindWhen.MorningOf, RemindWhen.HourBefore } };
            using (var d = new EventDialog(ev, _app, true))
            {
                if (d.ShowDialog(this) != DialogResult.OK) return;
                Reminders.Add(ev, this);
                Speech.Say("Event saved: " + ev.Title + ", " + ev.WhenText(ev.Start) + ".");
            }
        }

        void OpenCalendar()
        {
            using (var w = new CalendarWindow(Reminders, _journal))
            {
                w.ShowDialog(this);
                if (w.GoToEntry != null) { Select(w.GoToEntry); Speech.Say(DateText.DateAndTime(w.GoToEntry.When), false); }
            }
        }

        /// <summary>Ctrl+P: one attachment opens (or plays) straight away; several open the attachments window.</summary>
        void PlayRecording()
        {
            var e = Selected;
            if (e == null) return;
            if (Audio.Playing) { Audio.StopPlaying(); Speech.Say("Stopped."); return; }
            if (e.Attachments.Count == 0) { Speech.Say("This entry has no attachments. Control Shift D adds some."); return; }
            var items = e.Attachments.Select(a => new AttachmentItem { Saved = a, Name = a.Name }).ToList();
            if (items.Count == 1) { Attachments.Open(this, items[0], _app.JournalFile, _password); return; }
            using (var w = new AttachmentsWindow(items, _app.JournalFile, _password, "Attachments"))
            {
                w.ShowDialog(this);
                if (!w.Changed) return;
                var kept = new List<Attachment>();
                foreach (var it in items)
                {
                    if (!it.IsPending) { it.Saved.Name = it.Name; kept.Add(it.Saved); }
                    else try { kept.Add(Media.Add(_app.JournalFile, _password, it.PendingPath, it.Name)); } catch (Exception ex) { Ui.Problem(this, it.Name + " couldn't be attached: " + ex.Message); }
                }
                e.Attachments = kept;
                foreach (var r in w.Removed) Media.Delete(_app.JournalFile, r);
                Save(); Refill(e);
            }
        }

        void DeleteSelected()
        {
            var e = Selected;
            if (e == null) return;
            if (!Ui.YesNo(this, "Delete the entry from " + DateText.DateAndTime(e.When) + "? A copy stays in your backups.", false)) return;
            int i = _list.SelectedIndex;
            _journal.Entries.Remove(e);
            Save();
            Refill(null);
            Select(Math.Min(i, _shown.Count - 1));
            Speech.Say("Entry deleted.");
        }

        void GoToDate()
        {
            using (var d = new DialogForm("Go to a date"))
            {
                var box = new TextBox();
                d.AddText("Type a date any way you like: July 4, 2019, or 7/4/2019, or yesterday. If you don't remember everything, July 4 shows that day in every year, July 2019 goes to that month, and 2019 goes to that year.");
                d.AddRow("&Date:", box);
                d.AddButton("Go", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => box.Focus();
                if (d.ShowDialog(this) != DialogResult.OK) return;
                GoToTyped(box.Text);
            }
        }

        /// <summary>Goes where the typed words say: a whole date, a day without a year, a month, or a year.</summary>
        public void GoToTyped(string typed)
        {
            if (_shown.Count == 0) { Speech.Say("There are no entries yet."); return; }
            int y, m, day;
            switch (DateText.TryPartial(typed, out y, out m, out day))
            {
                case DateText.Partial.MonthDay:
                    var onDay = _shown.Where(x => x.When.Month == m && x.When.Day == day).OrderByDescending(x => x.When.Year).ThenBy(x => x.When).ToList();
                    string name = new DateTime(2000, m, day).ToString("MMMM d", System.Globalization.CultureInfo.GetCultureInfo("en-US"));
                    if (onDay.Count == 0) { Speech.Say("No entries on " + name + " in any year."); return; }
                    if (onDay.Select(x => x.When.Year).Distinct().Count() == 1) { GoTo(onDay[0].When.Date); return; }
                    using (var w = new FindWindow(_journal, onDay, "Entries on " + name + ", every year"))
                        if (w.ShowDialog(this) == DialogResult.OK && w.Chosen != null) Select(w.Chosen);
                    return;
                case DateText.Partial.MonthYear:
                    GoToRange(new DateTime(y, m, 1), new DateTime(y, m, 1).AddMonths(1), DateText.MonthYear(new DateTime(y, m, 1)));
                    return;
                case DateText.Partial.Month:
                    var latest = _shown.FirstOrDefault(x => x.When.Month == m);
                    if (latest == null) { Speech.Say("No entries in " + new DateTime(2000, m, 1).ToString("MMMM", System.Globalization.CultureInfo.GetCultureInfo("en-US")) + " in any year."); return; }
                    GoToRange(new DateTime(latest.When.Year, m, 1), new DateTime(latest.When.Year, m, 1).AddMonths(1), DateText.MonthYear(latest.When));
                    Speech.Say("That's the most recent " + new DateTime(2000, m, 1).ToString("MMMM", System.Globalization.CultureInfo.GetCultureInfo("en-US")) + ". Type a year too for another.", false);
                    return;
                case DateText.Partial.Year:
                    GoToRange(new DateTime(y, 1, 1), new DateTime(y + 1, 1, 1), y.ToString());
                    return;
            }
            DateTime date;
            if (!DateText.TryDate(typed, DateTime.Today, out date)) { Speech.Say("Fido couldn't read that date. Try something like July 4, 2019, or just July 4."); return; }
            GoTo(date);
        }

        /// <summary>Goes to the first entry in a stretch of time, or the nearest one if it has none.</summary>
        void GoToRange(DateTime from, DateTime to, string name)
        {
            var inside = _shown.Where(x => x.When >= from && x.When < to).ToList();
            if (inside.Count == 0)
            {
                var nearest = _shown.OrderBy(x => Math.Abs((x.When - from).TotalDays)).First();
                Select(nearest);
                Speech.Say("No entries in " + name + ". The nearest is " + DateText.Date(nearest.When) + ".", false);
                return;
            }
            Select(inside.Last());
            Speech.Say(name + ": " + DateText.Count(inside.Count, "entry", "entries") + ". This is the first one.", false);
        }

        public void GoTo(DateTime day)
        {
            if (_shown.Count == 0) return;
            var onDay = _shown.Where(x => x.When.Date == day.Date).ToList();
            if (onDay.Count > 0)
            {
                Select(onDay.Last());   // the first entry of that day
                Speech.Say(DateText.Date(day) + ": " + DateText.Count(onDay.Count, "entry", "entries") + ".", false);
                return;
            }
            var nearest = _shown.OrderBy(x => Math.Abs((x.When.Date - day.Date).TotalDays)).First();
            Select(nearest);
            Speech.Say("No entries on " + DateText.Date(day) + ". The nearest is " + DateText.Date(nearest.When) + ".", false);
        }

        void ViewQuotes()
        {
            using (var w = new QuotesWindow(_journal, Save))
            {
                w.ShowDialog(this);
                Refill(Selected);
                if (w.GoToEntry != null) { var e = _shown.FirstOrDefault(x => x.Id == w.GoToEntry.Id); if (e != null) { Select(e); Speech.Say(DateText.DateAndTime(e.When), false); } }
            }
        }

        void AttachQuote()
        {
            var e = Selected;
            if (e == null) { Speech.Say("Choose an entry first."); return; }
            var choices = new List<string> { "A new quote" };
            var saved = _journal.Quotes.Where(x => !e.QuoteIds.Contains(x.Id)).OrderByDescending(x => x.Added).ToList();
            if (saved.Count > 0) choices.Add("A saved quote");
            if (e.QuoteIds.Count > 0) choices.Add("Take a quote off this entry");
            int c = choices.Count == 1 ? 0 : Ui.Choose(this, "Attach a quote", "The quote stays separate from what you wrote in the entry from " + DateText.DateAndTime(e.When) + ".", choices.ToArray());
            if (c < 0) return;
            string pick = choices[c];
            if (pick == "A new quote")
            {
                var q = QuotesWindow.NewQuote(this, _journal, () => { });
                if (q == null) return;
                e.QuoteIds.Add(q.Id);
            }
            else if (pick == "A saved quote")
            {
                var q = PickQuote("Attach a saved quote", saved);
                if (q == null) return;
                e.QuoteIds.Add(q.Id);
            }
            else
            {
                var on = e.QuoteIds.Select(id => _journal.FindQuote(id)).Where(x => x != null).ToList();
                var q = PickQuote("Take a quote off this entry", on);
                if (q == null) return;
                e.QuoteIds.Remove(q.Id);
                Save(); Refill(e);
                Speech.Say("Quote taken off this entry. It's still in your quotes.");
                return;
            }
            Save(); Refill(e);
            Speech.Say("Quote attached.");
        }

        Quote PickQuote(string title, List<Quote> quotes)
        {
            if (quotes.Count == 1 && title.StartsWith("Take")) return quotes[0];
            using (var d = new DialogForm(title))
            {
                var list = new ListBox { Size = new Size(DialogForm.TextWidth, 220) };
                foreach (var q in quotes) list.Items.Add(QuoteDialog.Line(q));
                list.SelectedIndex = 0;
                d.AddRow("&Quotes:", list);
                d.AddButton("OK", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                list.DoubleClick += (s, ev) => d.DialogResult = DialogResult.OK;
                d.Shown += (s, ev) => list.Focus();
                return d.ShowDialog(this) == DialogResult.OK && list.SelectedIndex >= 0 ? quotes[list.SelectedIndex] : null;
            }
        }

        void Find()
        {
            using (var w = new FindWindow(_journal))
                if (w.ShowDialog(this) == DialogResult.OK && w.Chosen != null) Select(w.Chosen);
        }

        void OnThisDay()
        {
            var today = DateTime.Today;
            var hits = _journal.Entries.Where(e => e.When.Month == today.Month && e.When.Day == today.Day && e.When.Year != today.Year)
                .OrderByDescending(e => e.When.Year).ThenBy(e => e.When).ToList();
            using (var w = new FindWindow(_journal, hits, "On this day: " + today.ToString("MMMM d", System.Globalization.CultureInfo.GetCultureInfo("en-US"))))
                if (w.ShowDialog(this) == DialogResult.OK && w.Chosen != null) Select(w.Chosen);
        }

        void MissingTimes()
        {
            var hits = _journal.Entries.Where(e => e.TimeGuessed).OrderBy(e => e.When).ToList();
            using (var w = new FindWindow(_journal, hits, "Entries missing a time"))
                if (w.ShowDialog(this) == DialogResult.OK && w.Chosen != null) { Select(w.Chosen); EditSelected(); }
        }

        void Import()
        {
            var r = ImportUi.Run(this, _app, _journal, () => BackUp(false), Save);
            if (r != null) Refill(Selected);
        }

        void OpenSettings()
        {
            using (var d = new SettingsDialog(_app, _password != null))
            {
                var result = d.ShowDialog(this);
                if (d.TelegramChanged) _telegram.Restart();
                if (d.MastodonConnected) _mastodon.Run(this, _app, _journal, false);
                if (d.EmailConnected) _email.Run(this, _app, _journal, false);
                if (result != DialogResult.OK) return;
                if (d.PasswordChange != null)
                {
                    string old = _password;
                    _password = d.PasswordChange.Length == 0 ? null : d.PasswordChange;
                    try { Media.Relock(_app.JournalFile, _journal, old, _password); }
                    catch (Exception ex) { Ui.Problem(this, "Some recordings couldn't be locked with the new password: " + ex.Message); }
                    Save();
                    BackUp(false);
                    Speech.Say(_password == null ? "Your journal no longer has a password." : "Your journal's password is set.");
                }
                Storage.SaveAppSettings(_app);
            }
        }

        void ShowShortcuts()
        {
            var lines = new List<string> { "Keyboard shortcuts", "" };
            foreach (var g in Commands.GroupBy(c => RowLayout.NoMnemonic(c.Menu)))
            {
                lines.Add(g.Key + " menu:");
                foreach (var c in g.Where(c => c.KeyText.Length > 0)) lines.Add("  " + RowLayout.NoMnemonic(c.Name) + ": " + c.KeyText);
                lines.Add("");
            }
            lines.Add("In the list of entries:");
            lines.Add("  Open an entry: Enter");
            lines.Add("  Delete an entry: Delete");
            lines.Add("  Read the whole entry: Tab to the entry text");
            lines.Add("");
            lines.Add("While writing an entry:");
            lines.Add("  Save: Ctrl+S or Ctrl+Enter");
            lines.Add("  Start or stop recording: Ctrl+R (Escape also stops)");
            lines.Add("  Go to a field: Ctrl+1 date, Ctrl+2 time, Ctrl+3 what you're doing, Ctrl+4 how you're feeling,");
            lines.Add("    Ctrl+5 listening to, Ctrl+6 tags, Ctrl+7 weather, Ctrl+8 the entry itself,");
            lines.Add("    Ctrl+9 Fido's thoughts and your replies under the entry");
            lines.Add("  Or Alt with a field's letter: Alt+D date, Alt+I time, Alt+W doing, Alt+F feeling, Alt+U listening to,");
            lines.Add("    Alt+T tags, Alt+R weather, Alt+E the entry, Ctrl+9 Fido's thoughts and your replies, Ctrl+L or Alt+L the links");
            lines.Add("  Play the recording: Ctrl+P");
            lines.Add("  Check spelling: F7");
            lines.Add("  Insert an emoji: Ctrl+J (type a word, Down Arrow to the list, Enter to insert)");
            lines.Add("  Close without saving: Escape (Fido asks first if anything changed)");
            using (var d = new DialogForm("Keyboard shortcuts"))
            {
                var box = DialogForm.Reading(string.Join("\n", lines), 380);
                d.AddRow("&Shortcuts:", box);
                d.AddButton("Close", DialogResult.Cancel);
                d.Shown += (s, e) => box.Focus();
                d.ShowDialog(this);
            }
        }
    }

    /// <summary>Find words, or show a given list of entries (On this day, Entries missing a time). Enter goes to one.</summary>
    public class FindWindow : DialogForm
    {
        readonly Journal _j;
        readonly TextBox _words = new TextBox();
        readonly ListBox _results = new ListBox { Size = new Size(TextWidth + 200, 300), IntegralHeight = false };
        List<Entry> _hits = new List<Entry>();
        public Entry Chosen;

        public FindWindow(Journal j) : this(j, "Find words", "Go to entry") { }

        public FindWindow(Journal j, string title, string okText) : base(title)
        {
            _j = j;
            AddRow("&Words:", _words);
            AddRow("&Results:", _results);
            AddButton(okText, DialogResult.OK);
            AddButton("Close", DialogResult.Cancel);
            AcceptButton = null;
            _words.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { Search(); e.Handled = e.SuppressKeyPress = true; } };
            _words.TextChanged += (s, e) => { if (_words.Text.Trim().Length >= 3) Search(false); };
            Wire();
            Shown += (s, e) => _words.Focus();
        }

        public FindWindow(Journal j, List<Entry> entries, string title) : base(title)
        {
            _j = j;
            AddRow("&Entries:", _results);
            AddButton("Go to entry", DialogResult.OK);
            AddButton("Close", DialogResult.Cancel);
            AcceptButton = null;
            Wire();
            Show(entries);
            Shown += (s, e) => { _results.Focus(); Speech.Say(entries.Count == 0 ? "None found." : DateText.Count(entries.Count, "entry", "entries") + ".", false); };
        }

        void Wire()
        {
            _results.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { Go(); e.Handled = e.SuppressKeyPress = true; } };
            _results.DoubleClick += (s, e) => Go();
            FormClosing += (s, e) => { if (DialogResult == DialogResult.OK && Chosen == null) { int i = _results.SelectedIndex; if (i >= 0 && i < _hits.Count) Chosen = _hits[i]; } };
        }

        void Go()
        {
            int i = _results.SelectedIndex;
            if (i < 0 || i >= _hits.Count) return;
            Chosen = _hits[i];
            DialogResult = DialogResult.OK;
        }

        void Show(List<Entry> entries)
        {
            _hits = entries;
            _results.BeginUpdate();
            _results.Items.Clear();
            foreach (var e in entries) _results.Items.Add(MainForm.Line(e, _j));
            if (entries.Count == 0) _results.Items.Add("None found");
            _results.EndUpdate();
            _results.SelectedIndex = 0;
        }

        readonly Dictionary<Entry, string> _cache = new Dictionary<Entry, string>();

        static string Searchable(Journal j, Entry e)
        {
            return Fingerprint.Normal(e.Text + " " + string.Join(" ", e.FidoNotes.Select(n => n.Text)) + " " + string.Join(" ", e.Attachments.Select(a => a.Name + " " + a.Seen)) + " " + e.Feeling + " " + e.DoingText() + " " + e.Doing + " " + e.Music + " " + string.Join(" ", e.Tags)
                + " " + string.Join(" ", e.QuoteIds.Select(id => j.FindQuote(id)).Where(q => q != null).Select(q => q.Text + " " + q.Author)));
        }

        /// <summary>Entries holding every word typed (in any order), newest first. The cache speeds up searching as you type.</summary>
        public static List<Entry> Matches(Journal j, string words, Dictionary<Entry, string> cache = null)
        {
            var terms = Fingerprint.Normal(words).Split(' ').Where(t => t.Length > 0).ToList();
            if (terms.Count == 0) return new List<Entry>();
            return j.Newest().Where(e =>
            {
                string s;
                if (cache == null || !cache.TryGetValue(e, out s)) { s = Searchable(j, e); if (cache != null) cache[e] = s; }
                return terms.All(s.Contains);
            }).ToList();
        }

        void Search(bool speak = true)
        {
            Show(Matches(_j, _words.Text, _cache));
            if (speak) { Speech.Say(_hits.Count == 0 ? "No entries found." : DateText.Count(_hits.Count, "entry", "entries") + " found.", false); if (_hits.Count > 0) _results.Focus(); }
        }
    }

    /// <summary>Every quote, newest first, with the whole quote and the entries it's attached to.</summary>
    public class QuotesWindow : DialogForm
    {
        readonly Journal _j; readonly Action _save;
        readonly ListBox _list = new ListBox { Size = new Size(TextWidth + 120, 220), IntegralHeight = false };
        readonly TextBox _view = Reading("", 120);
        readonly Button _goTo;
        List<Quote> _shown;
        /// <summary>The entry the user chose to go to, if any.</summary>
        public Entry GoToEntry;

        public QuotesWindow(Journal j, Action save) : base("Quotes")
        {
            _j = j; _save = save;
            _view.Width = TextWidth + 120;
            AddRow("&Quotes:", _list);
            AddRow("&The whole quote:", _view);
            var add = AddButton("&New quote", DialogResult.None); var edit = AddButton("&Edit", DialogResult.None); var del = AddButton("&Delete", DialogResult.None);
            _goTo = AddButton("&Go to its entry", DialogResult.None);
            AddButton("Close", DialogResult.Cancel);
            add.Click += (s, e) => { var q = NewQuote(this, _j, _save); if (q != null) Fill(q); };
            edit.Click += (s, e) => Edit(); del.Click += (s, e) => Delete(); _goTo.Click += (s, e) => GoTo();
            _list.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { Edit(); e.Handled = e.SuppressKeyPress = true; } else if (e.KeyCode == Keys.Delete) { Delete(); e.Handled = true; } };
            _list.SelectedIndexChanged += (s, e) => ShowSelected();
            Fill(null);
            Shown += (s, e) => { _list.Focus(); Speech.Say(_shown.Count == 0 ? "No quotes yet. Choose New quote to add one." : DateText.Count(_shown.Count, "quote", "quotes") + ".", false); };
        }

        public static Quote NewQuote(IWin32Window owner, Journal j, Action save)
        {
            var q = new Quote();
            using (var d = new QuoteDialog(q, true))
            {
                if (d.ShowDialog(owner) != DialogResult.OK) return null;
                j.Quotes.Add(q); save();
                Speech.Say("Quote saved.");
                return q;
            }
        }

        List<Entry> UsedBy(Quote q) { return _j.Entries.Where(e => e.QuoteIds.Contains(q.Id)).OrderBy(e => e.When).ToList(); }

        /// <summary>A quote's line in the list: the quote, who said it, where it's from, when added, and how many entries it's on.</summary>
        public static string ListLine(Quote q, int used)
        {
            return QuoteDialog.Line(q) + ". Added " + DateText.Date(q.Added) + "." + (used > 0 ? " On " + DateText.Count(used, "entry", "entries") + "." : "");
        }

        void Fill(Quote select)
        {
            _shown = _j.Quotes.OrderByDescending(q => q.Added).ToList();
            _list.Items.Clear();
            foreach (var q in _shown) _list.Items.Add(ListLine(q, UsedBy(q).Count));
            if (_shown.Count == 0) _list.Items.Add("No quotes yet");
            _list.SelectedIndex = select == null ? 0 : Math.Max(0, _shown.IndexOf(select));
            ShowSelected();
        }

        void ShowSelected()
        {
            var q = Sel;
            if (q == null) { _view.Text = ""; _goTo.Enabled = false; return; }
            var used = UsedBy(q);
            var lines = new List<string> { "\u201c" + q.Text + "\u201d" };
            if (!string.IsNullOrWhiteSpace(q.Author)) lines.Add("Who said it: " + q.Author);
            if (!string.IsNullOrWhiteSpace(q.Source)) lines.Add("Where it's from: " + q.Source);
            lines.Add("Added " + DateText.Date(q.Added) + ".");
            if (used.Count > 0) lines.Add("Attached to the " + (used.Count == 1 ? "entry" : "entries") + " from " + string.Join("; ", used.Select(e => DateText.DateAndTime(e.When))) + ".");
            _view.Text = string.Join("\r\n", lines);
            _goTo.Enabled = used.Count > 0;
        }

        Quote Sel { get { int i = _list.SelectedIndex; return _shown != null && i >= 0 && i < _shown.Count ? _shown[i] : null; } }

        void GoTo()
        {
            var q = Sel; if (q == null) return;
            var used = UsedBy(q);
            if (used.Count == 0) { Speech.Say("This quote isn't attached to an entry."); return; }
            if (used.Count == 1) { GoToEntry = used[0]; DialogResult = DialogResult.Cancel; return; }
            using (var w = new FindWindow(_j, used, "Entries with this quote"))
                if (w.ShowDialog(this) == DialogResult.OK && w.Chosen != null) { GoToEntry = w.Chosen; DialogResult = DialogResult.Cancel; }
        }

        void Edit()
        {
            var q = Sel; if (q == null) return;
            using (var d = new QuoteDialog(q, false)) if (d.ShowDialog(this) == DialogResult.OK) { _save(); Fill(q); Speech.Say("Quote saved."); }
        }

        void Delete()
        {
            var q = Sel; if (q == null) return;
            int used = UsedBy(q).Count;
            if (!Ui.YesNo(this, "Delete this quote?" + (used > 0 ? " It's attached to " + DateText.Count(used, "entry", "entries") + "; it will be taken off " + (used == 1 ? "it" : "them") + ". The " + (used == 1 ? "entry stays" : "entries stay") + "." : ""), false)) return;
            foreach (var e in _j.Entries) e.QuoteIds.Remove(q.Id);
            _j.Quotes.Remove(q); _save(); Fill(null); Speech.Say("Quote deleted.");
        }
    }
}
