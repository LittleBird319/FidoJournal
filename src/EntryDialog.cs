// Fido - writing or changing an entry.
// Tab order: date, time, what are you doing (then its own field when one is needed), how are you feeling
// (then the Other field and Add to list), music, tags, the entry itself, Save.
// Quotes are attached from the main window (Ctrl+Shift+A), so they never get in the way of writing.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Windows.Forms;

namespace Fido
{
    public class EntryDialog : DialogForm
    {
        const string NothingChosen = "(Nothing chosen)";
        readonly Journal _journal;
        readonly Entry _entry;
        readonly TextBox _date = new TextBox(), _time = new TextBox { Width = 120 };
        readonly ComboBox _doing = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList };
        readonly TextBox _doingDetail = new TextBox();
        readonly Button _addDoing = new Button { Text = "Add to the &list" };
        readonly Button _findMusic = new Button { Text = "Find music &playing" };
        readonly bool _lookForMusic;
        readonly ComboBox _feeling = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList };
        readonly TextBox _otherFeeling = new TextBox();
        readonly Button _addFeeling = new Button { Text = "Add to the li&st" };
        readonly TextBox _music = new TextBox();
        readonly TextBox _tags = new TextBox();
        readonly TextBox _weather = new TextBox();
        readonly Button _getWeather = new Button { Text = "Get the weather &now" };
        readonly TextBox _text = new TextBox { Multiline = true, AcceptsReturn = true, AcceptsTab = false, ScrollBars = ScrollBars.Vertical, Size = new Size(TextWidth, 220) };
        readonly TextBox _thread = new TextBox { Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical, BackColor = SystemColors.Window, Size = new Size(TextWidth, 130) };
        readonly Label _detailLabel;
        readonly string _original;
        public bool JournalListsChanged;
        readonly EntryContext _ctx;
        readonly Button _record = new Button { Text = "Re&cord (Ctrl+R)" };
        readonly Button _transcribeFile = new Button { Text = "Transcribe audio fro&m a file" };
        readonly Button _spell = new Button { Text = "Chec&k spelling (F7)" };
        readonly Button _emoji = new Button { Text = "Insert an emo&ji (Ctrl+J)" };
        TextBox _lastBox;
        /// <summary>The entry's attachments as they'll be when it's saved: kept ones, and files added in this window.</summary>
        List<AttachmentItem> _attachments;
        readonly List<Attachment> _removedAttachments = new List<Attachment>();
        readonly Button _attach = new Button { Text = "Attachments (F8)" };
        int PendingCount { get { return _attachments.Count(a => a.IsPending); } }
        readonly List<string> _temporary = new List<string>();
        CancellationTokenSource _transcribing;
        public bool StartRecordingWhenShown;
        /// <summary>An audio file to turn into words as soon as the window opens (a voice message from the inbox).</summary>
        public string TranscribeWhenShown;

        public EntryDialog(Journal journal, Entry entry, bool isNew, EntryContext ctx = null) : base(isNew ? "New entry" : "Entry")
        {
            _journal = journal;
            _entry = entry;
            _ctx = ctx ?? new EntryContext();
            _attachments = entry.Attachments.Select(a => new AttachmentItem { Saved = a, Name = a.Name }).ToList();
            _lookForMusic = isNew && !_ctx.App.MusicAutoOff;
            AddRow("&Date:", _date);
            AddRow("T&ime:", _time);
            AddRow("&What are you doing?", _doing);
            _detailLabel = AddRow("Which &game?", _doingDetail);
            AddRow("", _addDoing); _addDoing.AccessibleName = "Add to the list";
            AddRow("How are you &feeling?", _feeling);
            AddRow("&Other feeling:", _otherFeeling);
            AddRow("", _addFeeling); _addFeeling.AccessibleName = "Add to the list";
            AddRow("Listening to (m&usic):", _music);
            AddRow("", _findMusic); _findMusic.AccessibleName = "Find music playing";
            AddRow("&Tags, separated by commas:", _tags);
            AddRow("Weathe&r:", _weather);
            AddRow("", _getWeather); _getWeather.AccessibleName = "Get the weather";
            AddRow("&Entry:", _text);
            AddRow("Fido's thoughts and your replies:", _thread);
            _thread.AccessibleName = "Fido's thoughts and your replies";
            AddRow("", _record); _record.AccessibleName = "Record";
            AddRow("", _transcribeFile); _transcribeFile.AccessibleName = "Transcribe an audio file";
            AddRow("", _spell); _spell.AccessibleName = "Check spelling";
            AddRow("", _emoji); _emoji.AccessibleName = "Insert an emoji";
            AddRow("", _attach); _attach.AccessibleName = "Attachments";
            AddButton("Sa&ve", DialogResult.OK);
            AddButton("Cancel", DialogResult.Cancel);
            AcceptButton = null; // Enter makes a new line in the entry; Ctrl+S or Save saves.

            var when = entry.When == default(DateTime) ? DateText.ToMinute(DateTime.Now) : entry.When;
            _date.Text = DateText.Date(when);
            _time.Text = DateText.Time(when);
            FillDoing(entry.Doing);
            _doingDetail.Text = entry.DoingDetail;
            FillFeeling(entry.Feeling);
            _music.Text = entry.Music;
            _tags.Text = string.Join(", ", entry.Tags);
            _weather.Text = entry.Weather ?? "";
            _text.Text = (entry.Text ?? "").Replace("\r\n", "\n").Replace("\n", "\r\n");
            _thread.Text = Thoughts.ThreadText(entry);
            SetRowVisible(_thread, _thread.Text.Length > 0);
            _doing.SelectedIndexChanged += (s, e) => DoingChanged();
            _feeling.SelectedIndexChanged += (s, e) => FeelingChanged();
            _addDoing.Click += (s, e) => AddToList(_doingDetail.Text, _journal.ExtraDoings, Journal.BuiltInDoings, _doing, "What are you doing");
            _addFeeling.Click += (s, e) => AddToList(_otherFeeling.Text, _journal.ExtraFeelings, Journal.BuiltInFeelings, _feeling, "How are you feeling");
            _findMusic.Click += (s, e) => FindMusicNow();
            _getWeather.Click += (s, e) => GetWeatherNow();
            _record.Click += (s, e) => ToggleRecording();
            _transcribeFile.Click += (s, e) => TranscribeFile();
            _spell.Click += (s, e) => CheckSpelling();
            _emoji.Click += (s, e) => EmojiPicker.InsertInto(this, _lastBox ?? _text);
            _attach.Click += (s, e) => EditAttachments();
            foreach (var tb in new[] { _text, _tags, _doingDetail, _otherFeeling, _music, _weather }) { var box = tb; box.Enter += (s, e) => _lastBox = box; }
            FormClosed += (s, e) => { if (Audio.Recording) Audio.CancelRecording(); if (_transcribing != null) _transcribing.Cancel(); foreach (var f in _temporary) { try { System.IO.File.Delete(f); } catch { } } };
            DoingChanged(); FeelingChanged();
            UpdateAttachButton();
            _original = Snapshot();
            // A new entry starts in the writing field; an existing one at the date. Set before the window appears, and again
            // once it's shown, because Windows otherwise puts the focus on the first field.
            ActiveControl = isNew ? (Control)_text : _date;
            Load += (s, e) => { ActiveControl = isNew ? (Control)_text : _date; };
            Shown += (s, e) =>
            {
                BeginInvoke((Action)(() => { var f = isNew ? (Control)_text : _date; f.Focus(); if (isNew) _text.Select(_text.TextLength, 0); }));
                if (_lookForMusic && _music.Text.Length == 0) LookQuietly();
                if (isNew && _weather.Text.Length == 0 && _ctx.App.WeatherAuto && !string.IsNullOrEmpty(_ctx.App.WeatherPlace)) WeatherQuietly();
                if (StartRecordingWhenShown) BeginInvoke((Action)ToggleRecording);
                if (TranscribeWhenShown != null) BeginInvoke((Action)(() => { if (SpeechUi.Ensure(this, _ctx.App)) Transcribe(TranscribeWhenShown, true); }));
            };
        }

        void FillDoing(string current)
        {
            _doing.Items.Clear();
            _doing.Items.Add(NothingChosen);
            foreach (var c in _journal.DoingChoices()) _doing.Items.Add(c);
            if (string.IsNullOrEmpty(current)) _doing.SelectedIndex = 0;
            else if (_doing.Items.Contains(current)) _doing.SelectedItem = current;
            else { _doing.SelectedItem = Journal.Other; _doingDetail.Text = current; }
        }

        void FillFeeling(string current)
        {
            _feeling.Items.Clear();
            _feeling.Items.Add(NothingChosen);
            foreach (var c in _journal.FeelingChoices()) _feeling.Items.Add(c);
            if (string.IsNullOrEmpty(current)) _feeling.SelectedIndex = 0;
            else
            {
                var match = _journal.FeelingChoices().FirstOrDefault(f => string.Equals(f, current, StringComparison.OrdinalIgnoreCase));
                if (match != null && match != Journal.Other) _feeling.SelectedItem = match;
                else { _feeling.SelectedItem = Journal.Other; _otherFeeling.Text = current; }
            }
        }

        /// <summary>The question for the field after "What are you doing?", or null when that choice needs none.</summary>
        public static string DetailQuestion(string doing)
        {
            switch (doing)
            {
                case "Playing a game": return "Which &game?";
                case "Listening to music": return "W&hat are you listening to?";
                case "Reading a book": return "&Book title and author:";
                case "Watching TV": return "What are &you watching?";
                case Journal.Other: return "Your &activity:";
                case NothingChosen: case null: case "": return null;
                default: return "&Notes about it (optional):";
            }
        }

        void DoingChanged()
        {
            string choice = _doing.SelectedItem as string;
            string q = DetailQuestion(choice);
            if (q != null) { _detailLabel.Text = q; _doingDetail.AccessibleName = RowLayout.NoMnemonic(q).TrimEnd(':'); }
            SetRowVisible(_doingDetail, q != null);
            SetRowVisible(_addDoing, choice == Journal.Other);
        }

        void FeelingChanged()
        {
            bool other = (_feeling.SelectedItem as string) == Journal.Other;
            SetRowVisible(_otherFeeling, other);
            SetRowVisible(_addFeeling, other);
        }

        void AddToList(string typed, List<string> extras, string[] builtIn, ComboBox box, string listName)
        {
            string t = (typed ?? "").Trim();
            if (t.Length == 0) { Speech.Say("Type it first, then choose Add to the list."); return; }
            t = char.ToUpper(t[0]) + t.Substring(1);
            if (builtIn.Concat(extras).Any(x => string.Equals(x, t, StringComparison.OrdinalIgnoreCase)))
            {
                Speech.Say(t + " is already in the list.");
            }
            else
            {
                extras.Add(t);
                JournalListsChanged = true;
                Speech.Say(t + " added to the " + listName + " list.");
            }
            if (box == _feeling) { FillFeeling(t); _otherFeeling.Text = ""; FeelingChanged(); box.Focus(); }
            else { FillDoing(t); _doingDetail.Text = ""; DoingChanged(); box.Focus(); }
        }

        /// <summary>Looks for music in the background when a new entry opens, and fills in Music if it's still empty.</summary>
        void LookQuietly()
        {
            new System.Threading.Thread(() =>
            {
                var found = MusicFinder.Find();
                if (found == null) return;
                try
                {
                    BeginInvoke((Action)(() =>
                    {
                        if (IsDisposed || _music.Text.Length > 0) return;
                        _music.Text = found;
                        Speech.Say("Listening to " + found, false);
                    }));
                }
                catch { }
            }) { IsBackground = true }.Start();
        }

        void WeatherQuietly()
        {
            var app = _ctx.App;
            new Thread(() =>
            {
                string w = null;
                try { w = Weather.Now(app.WeatherLatitude, app.WeatherLongitude, app.Celsius); } catch { }
                if (w == null) return;
                try { BeginInvoke((Action)(() => { if (!IsDisposed && _weather.Text.Length == 0) _weather.Text = w; })); } catch { }
            }) { IsBackground = true }.Start();
        }

        void GetWeatherNow()
        {
            var app = _ctx.App;
            if (string.IsNullOrEmpty(app.WeatherPlace)) { Ui.Problem(this, "Choose your town first, in Settings, on the Weather tab."); return; }
            Speech.Say("Getting the weather.");
            string w = null;
            Cursor.Current = Cursors.WaitCursor;
            try { w = Weather.Now(app.WeatherLatitude, app.WeatherLongitude, app.Celsius); }
            catch (Exception ex) { Ui.Problem(this, "Fido couldn't get the weather: " + ex.Message); return; }
            finally { Cursor.Current = Cursors.Default; }
            if (w == null) { Speech.Say("The weather wasn't available."); return; }
            _weather.Text = w;
            _weather.Focus();
            Speech.Say(w);
        }

        void FindMusicNow()
        {
            Speech.Say("Looking for music.");
            string found;
            Cursor.Current = Cursors.WaitCursor;
            try { found = MusicFinder.Find(); } finally { Cursor.Current = Cursors.Default; }
            if (found == null) { Speech.Say("Fido didn't find any music playing. You can type it in the Listening to field."); _music.Focus(); return; }
            _music.Text = found;
            _music.Focus();
            Speech.Say("Listening to " + found);
        }

        // ---- recording and transcribing ----

        void ToggleRecording()
        {
            if (_transcribing != null) { Speech.Say("Fido is still turning the last recording into words."); return; }
            if (Audio.Recording)
            {
                TimeSpan length;
                string file;
                try { file = Audio.StopRecording(out length); }
                catch (Exception ex) { Ui.Problem(this, "The recording couldn't be saved: " + ex.Message); return; }
                Audio.StopBeep();
                _record.Text = "Re&cord (Ctrl+R)";
                if (file == null || length.TotalSeconds < 0.7) { Speech.Say("That recording was too short."); return; }
                _temporary.Add(file);
                _attachments.Add(new AttachmentItem { PendingPath = file, Name = "Recording, " + DateText.DateAndTime(DateTime.Now) });
                Transcribe(file, length.TotalSeconds > 45);
                return;
            }
            if (!SpeechUi.Ensure(this, _ctx.App)) return;
            try
            {
                Audio.StartBeep();
                Audio.StartRecording();
                _record.Text = "Stop re&cording (Ctrl+R)";
            }
            catch (Exception ex) { Ui.Problem(this, "Fido couldn't start recording. Is a microphone connected and allowed in Windows' privacy settings? (" + ex.Message + ")"); }
        }

        void TranscribeFile()
        {
            if (_transcribing != null) { Speech.Say("Fido is still turning the last recording into words."); return; }
            string file;
            using (var d = new OpenFileDialog { Title = "Choose an audio file to turn into words", Filter = "Audio files|*.wav;*.mp3;*.m4a;*.aac;*.wma;*.flac;*.ogg;*.opus;*.mp4|All files|*.*" })
            {
                if (d.ShowDialog(this) != DialogResult.OK) return;
                file = d.FileName;
            }
            if (!SpeechUi.Ensure(this, _ctx.App)) return;
            _attachments.Add(new AttachmentItem { PendingPath = file, Name = Attachments.NameFor(file) });
            Transcribe(file, true);
        }

        void Transcribe(string file, bool sayProgress)
        {
            var cancel = new CancellationTokenSource();
            _transcribing = cancel;
            Speech.Say(sayProgress ? "Turning it into words. This may take a few minutes; Fido will say how far along it is." : "Turning it into words.", false);
            int lastSaid = 0;
            new Thread(() =>
            {
                string words = null; Exception failed = null;
                try
                {
                    words = SpeechToText.Transcribe(file, _ctx.App, p =>
                    {
                        if (!sayProgress || p < lastSaid + 25 || p >= 100) return;
                        lastSaid = p / 25 * 25;
                        try { BeginInvoke((Action)(() => Speech.Say(lastSaid + " percent.", false))); } catch { }
                    }, cancel.Token);
                }
                catch (OperationCanceledException) { return; }
                catch (Exception ex) { failed = ex; }
                try { BeginInvoke((Action)(() => Finished(words, failed))); } catch { }
            }) { IsBackground = true }.Start();
        }

        void Finished(string words, Exception failed)
        {
            _transcribing = null;
            if (IsDisposed) return;
            if (failed != null) { SpeechUi.Problem(this, failed); return; }
            if (string.IsNullOrWhiteSpace(words)) { Speech.Say("Fido didn't hear any words in that recording. It's still kept with the entry."); _text.Focus(); return; }
            int at = _text.SelectionStart;
            string before = _text.Text.Substring(0, at);
            if (before.Length > 0 && !char.IsWhiteSpace(before[before.Length - 1])) words = " " + words;
            _text.Select(at, 0);
            _text.SelectedText = words;
            _text.Focus();
            Sounds.Play(Sound.Words);
            Speech.Say("The words are in your entry at the cursor. Check them, then save.");
        }

        void PlayNewest()
        {
            string file = null; bool temp = false;
            try
            {
                var last = _attachments.LastOrDefault(a => Attachments.IsAudio(a.Extension));
                if (last != null) file = last.IsPending ? last.PendingPath : Media.Playable(_ctx.JournalFile, _ctx.Password, last.Saved, out temp);
            }
            catch (Exception ex) { Ui.Problem(this, ex.Message); return; }
            if (file == null) { Speech.Say("This entry has no recording."); return; }
            if (Audio.Playing) { Audio.StopPlaying(); return; }
            Audio.Play(file, temp);
        }

        void EditAttachments() { EditAttachments(false); }

        void EditAttachments(bool addNow)
        {
            using (var w = new AttachmentsWindow(_attachments, _ctx.JournalFile, _ctx.Password, "Attachments for this entry") { AddWhenShown = addNow })
            {
                w.ShowDialog(this);
                _removedAttachments.AddRange(w.Removed);
            }
            UpdateAttachButton();
        }

        void UpdateAttachButton() { _attach.Text = "Attachments (F8)" + (_attachments.Count > 0 ? ": " + _attachments.Count : ""); }

        void CheckSpelling()
        {
            if (!Spelling.Available) { Ui.Problem(this, "Windows' spell checker isn't available on this computer."); return; }
            using (var d = new SpellDialog(_text, _journal))
            {
                d.ShowDialog(this);
                if (d.DictionaryChanged) JournalListsChanged = true;
            }
            _text.Focus();
        }

        string Snapshot()
        {
            return string.Join("\u0001", string.Join("|", _attachments.Select(a => a.Name)) + _removedAttachments.Count, _date.Text, _time.Text, _doing.SelectedIndex.ToString(), _doingDetail.Text, _feeling.SelectedIndex.ToString(), _otherFeeling.Text, _music.Text, _tags.Text, _weather.Text, _text.Text);
        }

        bool Changed { get { return Snapshot() != _original; } }

        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            if (keyData == (Keys.Control | Keys.S) || keyData == (Keys.Control | Keys.Enter)) { DialogResult = DialogResult.OK; return true; }
            if (keyData == (Keys.Control | Keys.R)) { ToggleRecording(); return true; }
            // Ctrl+1 to Ctrl+8 go straight to a field.
            var fields = new Control[] { _date, _time, _doing, _feeling, _music, _tags, _weather, _text };
            for (int i = 0; i < fields.Length; i++)
                if (keyData == (Keys.Control | (Keys.D1 + i)) || keyData == (Keys.Control | (Keys.NumPad1 + i))) { fields[i].Focus(); return true; }
            // Ctrl+9 goes to Fido's thoughts and your replies under the entry.
            if (keyData == (Keys.Control | Keys.D9) || keyData == (Keys.Control | Keys.NumPad9))
            {
                if (_thread.Text.Length > 0) _thread.Focus(); else Speech.Say("Nothing has been said under this entry yet.");
                return true;
            }
            // Ctrl+L or Alt+L lists the links in this entry and the conversation under it, and opens the one you choose.
            if (keyData == (Keys.Control | Keys.L) || keyData == (Keys.Alt | Keys.L))
            {
                var found = Links.In(_text.Text + "\n" + _thread.Text);
                foreach (var l in Links.InEntry(_entry, _journal)) if (!found.Contains(l, StringComparer.OrdinalIgnoreCase)) found.Add(l);
                Ui.OpenLinks(this, found);
                return true;
            }
            if (keyData == Keys.Escape && Audio.Recording) { ToggleRecording(); return true; }
            if (keyData == Keys.F7) { CheckSpelling(); return true; }
            if (keyData == Keys.F8) { EditAttachments(); return true; }
            if (keyData == (Keys.Control | Keys.Shift | Keys.D)) { EditAttachments(true); return true; }
            if (keyData == (Keys.Control | Keys.J)) { EmojiPicker.InsertInto(this, ActiveControl as TextBox ?? _lastBox ?? _text); return true; }
            if (keyData == (Keys.Control | Keys.P)) { PlayNewest(); return true; }
            return base.ProcessCmdKey(ref msg, keyData);
        }

        /// <summary>Checks the fields and copies them into the entry. False, with the problem said, when something can't be read.</summary>
        bool Apply()
        {
            if (Audio.Recording) { Ui.Problem(this, "Fido is still recording. Press Control R to stop first."); return false; }
            if (_transcribing != null) { Ui.Problem(this, "Fido is still turning your recording into words. Wait a moment, then save."); return false; }
            DateTime day; TimeSpan time;
            if (!DateText.TryDate(_date.Text, DateTime.Today, out day)) { Ui.Problem(this, "Fido couldn't read the date. Try something like " + DateText.Date(DateTime.Today) + ", or 12/19/2026."); _date.Focus(); return false; }
            if (!DateText.TryTime(_time.Text, out time)) { Ui.Problem(this, "Fido couldn't read the time. Try something like 9:30 AM."); _time.Focus(); return false; }
            string doing = _doing.SelectedIndex <= 0 ? "" : (string)_doing.SelectedItem;
            string feeling = _feeling.SelectedIndex <= 0 ? "" : (string)_feeling.SelectedItem;
            if (feeling == Journal.Other) feeling = _otherFeeling.Text.Trim();
            if (_text.Text.Trim().Length == 0 && doing.Length == 0 && feeling.Length == 0 && _entry.QuoteIds.Count == 0)
            {
                Ui.Problem(this, "This entry is empty. Write something, or choose Cancel.");
                _text.Focus(); return false;
            }
            _entry.When = DateText.ToMinute(day.Date + time);
            if (_entry.TimeGuessed && _time.Text != _original.Split('\u0001')[2]) _entry.TimeGuessed = false;
            _entry.Doing = doing;
            _entry.DoingDetail = DetailQuestion(doing) != null ? _doingDetail.Text.Trim() : "";
            _entry.Feeling = feeling;
            _entry.Music = _music.Text.Trim();
            _entry.Weather = _weather.Text.Trim();
            if (_entry.Music.Length == 0 && doing == "Listening to music") _entry.Music = _entry.DoingDetail;
            _entry.Tags = _tags.Text.Split(',').Select(x => x.Trim()).Where(x => x.Length > 0).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
            _entry.Text = _text.Text.Replace("\r\n", "\n").TrimEnd();
            _entry.Changed = DateTime.Now;
            _entry.Fingerprint = Fingerprint.Of(_entry.When, _entry.Text);
            var kept = new List<Attachment>();
            foreach (var a in _attachments)
            {
                if (!a.IsPending) { a.Saved.Name = a.Name; kept.Add(a.Saved); continue; }
                if (a.Name.StartsWith("Recording, ") && _ctx.App.DiscardRecordings) continue;
                try { var added = Media.Add(_ctx.JournalFile, _ctx.Password, a.PendingPath, a.Name); kept.Add(added); a.Saved = added; a.PendingPath = null; }
                catch (Exception ex) { Ui.Problem(this, a.Name + " couldn't be kept with the entry: " + ex.Message + " Your words are saved."); }
            }
            _entry.Attachments = kept;
            foreach (var r in _removedAttachments) Media.Delete(_ctx.JournalFile, r);
            _removedAttachments.Clear();
            return true;
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (DialogResult == DialogResult.OK)
            {
                if (!Apply()) { e.Cancel = true; DialogResult = DialogResult.None; return; }
            }
            else if (Changed)
            {
                int c = Ui.Choose(this, "Unsaved changes", "This entry has changes that aren't saved.", "Save", "Don't save", "Keep writing");
                if (c == 0) { if (!Apply()) { e.Cancel = true; DialogResult = DialogResult.None; return; } DialogResult = DialogResult.OK; }
                else if (c != 1) { e.Cancel = true; DialogResult = DialogResult.None; return; }
            }
            base.OnFormClosing(e);
        }
    }

    /// <summary>What the entry window needs to know about where things are kept.</summary>
    public class EntryContext
    {
        public AppSettings App = new AppSettings();
        public string JournalFile = "";
        public string Password;
    }

    public class QuoteDialog : DialogForm
    {
        readonly Quote _q;
        readonly TextBox _text = new TextBox { Multiline = true, AcceptsReturn = false, ScrollBars = ScrollBars.Vertical, Size = new Size(TextWidth, 90) };
        readonly TextBox _author = new TextBox(), _source = new TextBox(), _date = new TextBox();

        public static string Line(Quote q)
        {
            string s = "\u201c" + q.Text + "\u201d";
            if (!string.IsNullOrWhiteSpace(q.Author)) s += " " + q.Author;
            if (!string.IsNullOrWhiteSpace(q.Source)) s += ", " + q.Source;
            return s;
        }

        public QuoteDialog(Quote q, bool isNew) : base(isNew ? "New quote" : "Quote")
        {
            _q = q;
            AddRow("&Quote:", _text);
            AddRow("&Who said it:", _author);
            AddRow("Where you &found it:", _source);
            AddRow("&Date added:", _date);
            AddButton("Sa&ve", DialogResult.OK);
            AddButton("Cancel", DialogResult.Cancel);
            _text.Text = q.Text; _author.Text = q.Author; _source.Text = q.Source;
            _date.Text = DateText.Date(q.Added == default(DateTime) ? DateTime.Today : q.Added);
            Shown += (s, e) => _text.Focus();
        }

        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            if (keyData == (Keys.Control | Keys.J)) { EmojiPicker.InsertInto(this, ActiveControl as TextBox ?? _text); return true; }
            return base.ProcessCmdKey(ref msg, keyData);
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (DialogResult == DialogResult.OK)
            {
                string t = _text.Text.Trim().Trim('"', '\u201c', '\u201d').Trim();
                if (t.Length == 0) { Ui.Problem(this, "Type the quote first, or choose Cancel."); _text.Focus(); e.Cancel = true; DialogResult = DialogResult.None; return; }
                DateTime d;
                if (!DateText.TryDate(_date.Text, DateTime.Today, out d)) { Ui.Problem(this, "Fido couldn't read the date."); _date.Focus(); e.Cancel = true; DialogResult = DialogResult.None; return; }
                _q.Text = t; _q.Author = _author.Text.Trim(); _q.Source = _source.Text.Trim();
                _q.Added = d.Date + (_q.Added == default(DateTime) ? DateTime.Now.TimeOfDay : _q.Added.TimeOfDay);
                _q.Added = DateText.ToMinute(_q.Added);
            }
            base.OnFormClosing(e);
        }
    }

    /// <summary>Writing a reply to Fido, for the conversation under an entry.</summary>
    public class ReplyDialog : DialogForm
    {
        readonly FidoNote _note;
        readonly TextBox _text = new TextBox { Multiline = true, AcceptsReturn = true, ScrollBars = ScrollBars.Vertical, Size = new Size(TextWidth, 160) };

        public ReplyDialog(FidoNote note) : base("Reply to Fido")
        {
            _note = note;
            AddRow("Your &reply:", _text);
            AddButton("Sa&ve", DialogResult.OK);
            AddButton("Cancel", DialogResult.Cancel);
            AcceptButton = null; // Enter makes a new line; Ctrl+S or Save saves.
            Shown += (s, e) => _text.Focus();
        }

        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            if (keyData == (Keys.Control | Keys.S) || keyData == (Keys.Control | Keys.Enter)) { DialogResult = DialogResult.OK; return true; }
            if (keyData == (Keys.Control | Keys.J)) { EmojiPicker.InsertInto(this, _text); return true; }
            return base.ProcessCmdKey(ref msg, keyData);
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (DialogResult == DialogResult.OK)
            {
                string t = _text.Text.Replace("\r\n", "\n").Trim();
                if (t.Length == 0) { Ui.Problem(this, "Write your reply first, or choose Cancel."); _text.Focus(); e.Cancel = true; DialogResult = DialogResult.None; return; }
                _note.Text = t;
            }
            base.OnFormClosing(e);
        }
    }
}
