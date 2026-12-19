// Fido - the calendar window, the event window, and reminders that keep asking until they're answered.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace Fido
{
    public class EventDialog : DialogForm
    {
        readonly CalendarEvent _e;
        readonly TextBox _title = new TextBox(), _date = new TextBox(), _time = new TextBox { Width = 120 };
        readonly ComboBox _repeat = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList };
        readonly Dictionary<string, CheckBox> _remind = new Dictionary<string, CheckBox>();
        readonly TextBox _notes = new TextBox { Multiline = true, AcceptsReturn = true, ScrollBars = ScrollBars.Vertical, Size = new Size(TextWidth, 70) };
        public bool DeleteChosen;

        public EventDialog(CalendarEvent e, AppSettings app, bool isNew) : base(isNew ? "New event" : "Event")
        {
            _e = e;
            AddRow("&What:", _title);
            AddRow("&Date:", _date);
            AddRow("&Time (leave empty for all day):", _time);
            AddRow("&Repeats:", _repeat);
            AddText("Remind me:");
            string keys = "wybmhfa";
            int k = 0;
            foreach (var w in RemindWhen.All)
            {
                var cb = new CheckBox { Text = InsertKey(RemindWhen.Name(w, app), keys[k++]), AutoSize = true, Checked = e.Reminders.Contains(w) };
                _remind[w] = cb;
                AddWide(cb);
            }
            AddRow("N&otes:", _notes);
            AddButton("Sa&ve", DialogResult.OK);
            if (!isNew) { var del = AddButton("De&lete", DialogResult.None); del.Click += (s, ev) => { if (Ui.YesNo(this, "Delete this event?", false)) { DeleteChosen = true; DialogResult = DialogResult.OK; } }; }
            AddButton("Cancel", DialogResult.Cancel);
            foreach (var r in Repeats.All) _repeat.Items.Add(Repeats.Name(r));
            _repeat.SelectedIndex = Math.Max(0, Array.IndexOf(Repeats.All, e.Repeat ?? ""));
            _title.Text = e.Title;
            _date.Text = DateText.Date(e.Start == default(DateTime) ? DateTime.Today : e.Start);
            _time.Text = e.AllDay || e.Start == default(DateTime) ? "" : DateText.Time(e.Start);
            _notes.Text = (e.Notes ?? "").Replace("\r\n", "\n").Replace("\n", "\r\n");
            Shown += (s, ev) => _title.Focus();
        }

        /// <summary>Puts an access key (&) on the first letter that matches, so each reminder check box has one.</summary>
        static string InsertKey(string text, char key)
        {
            int i = text.IndexOf(key.ToString(), StringComparison.OrdinalIgnoreCase);
            return i < 0 ? text : text.Insert(i, "&");
        }

        protected override void OnFormClosing(FormClosingEventArgs ev)
        {
            if (DialogResult == DialogResult.OK && !DeleteChosen)
            {
                DateTime day; TimeSpan t = TimeSpan.Zero;
                string title = _title.Text.Trim();
                if (title.Length == 0) { Ui.Problem(this, "Say what the event is."); _title.Focus(); ev.Cancel = true; DialogResult = DialogResult.None; return; }
                if (!DateText.TryDate(_date.Text, DateTime.Today, out day)) { Ui.Problem(this, "Fido couldn't read the date. Try something like December 30, or 12/30/2026."); _date.Focus(); ev.Cancel = true; DialogResult = DialogResult.None; return; }
                bool allDay = _time.Text.Trim().Length == 0;
                if (!allDay && !DateText.TryTime(_time.Text, out t)) { Ui.Problem(this, "Fido couldn't read the time. Try something like 10:00 AM, or leave it empty for all day."); _time.Focus(); ev.Cancel = true; DialogResult = DialogResult.None; return; }
                _e.Title = title;
                _e.AllDay = allDay;
                _e.Start = day.Date + (allDay ? TimeSpan.Zero : t);
                _e.Repeat = Repeats.All[Math.Max(0, _repeat.SelectedIndex)];
                _e.Reminders = _remind.Where(x => x.Value.Checked).Select(x => x.Key).ToList();
                _e.Notes = _notes.Text.Replace("\r\n", "\n").Trim();
            }
            base.OnFormClosing(ev);
        }
    }

    public class CalendarWindow : DialogForm
    {
        readonly Reminders _rem; readonly Journal _journal;
        readonly ListBox _list = new ListBox { Size = new Size(TextWidth + 160, 300), IntegralHeight = false };
        readonly CheckBox _past = new CheckBox { Text = "Show &past events", AutoSize = true };
        List<KeyValuePair<CalendarEvent, DateTime>> _shown = new List<KeyValuePair<CalendarEvent, DateTime>>();
        public Entry GoToEntry;

        public CalendarWindow(Reminders rem, Journal journal) : base("Calendar")
        {
            _rem = rem; _journal = journal;
            AddRow("&Events:", _list);
            AddWide(_past);
            var add = AddButton("&New event", DialogResult.None);
            var edit = AddButton("&Edit", DialogResult.None);
            var del = AddButton("&Delete", DialogResult.None);
            var entry = AddButton("&Go to its entry", DialogResult.None);
            AddButton("Close", DialogResult.Cancel);
            add.Click += (s, e) => New();
            edit.Click += (s, e) => Edit();
            del.Click += (s, e) => Delete();
            entry.Click += (s, e) => ToEntry();
            _past.CheckedChanged += (s, e) => Fill(null);
            _list.KeyDown += (s, e) =>
            {
                if (e.KeyCode == Keys.Enter) { Edit(); e.Handled = e.SuppressKeyPress = true; }
                else if (e.KeyCode == Keys.Delete) { Delete(); e.Handled = true; }
                else if (e.KeyCode == Keys.N && e.Control) { New(); e.Handled = true; }
            };
            Fill(null);
            Shown += (s, e) => { _list.Focus(); Speech.Say(Summary(_rem.Data, DateTime.Now), false); };
        }

        /// <summary>What's on today and coming up, said briefly.</summary>
        public static string Summary(CalendarData d, DateTime now)
        {
            var up = Calendar.Upcoming(d, now);
            int today = up.Count(x => x.Value.Date == now.Date);
            if (up.Count == 0) return "No events coming up.";
            return (today == 0 ? "Nothing today. " : "Today: " + DateText.Count(today, "event", "events") + ". ") + DateText.Count(up.Count, "event", "events") + " coming up.";
        }

        public static string Line(CalendarEvent e, DateTime when, AppSettings app)
        {
            var parts = new List<string> { e.WhenText(when), e.Title };
            if (!string.IsNullOrEmpty(e.Repeat)) parts.Add(Repeats.Name(e.Repeat));
            parts.Add(e.Reminders.Count == 0 ? "No reminders" : "Reminders: " + string.Join(", ", e.Reminders.Select(RemindWhen.Short)));
            if (e.Done.Contains(when)) parts.Add("Done");
            if (!string.IsNullOrWhiteSpace(e.Notes)) parts.Add("Notes: " + e.Notes.Replace("\n", " "));
            return string.Join(". ", parts) + ".";
        }

        void Fill(CalendarEvent select)
        {
            var now = DateTime.Now;
            _shown = _past.Checked ? Calendar.Past(_rem.Data, now).Select(e => new KeyValuePair<CalendarEvent, DateTime>(e, e.Start)).ToList() : Calendar.Upcoming(_rem.Data, now);
            _list.BeginUpdate();
            _list.Items.Clear();
            foreach (var x in _shown) _list.Items.Add(Line(x.Key, x.Value, _rem.App));
            if (_shown.Count == 0) _list.Items.Add(_past.Checked ? "No past events" : "No events coming up. Press Control N to add one.");
            _list.EndUpdate();
            int i = select == null ? 0 : _shown.FindIndex(x => x.Key == select);
            _list.SelectedIndex = Math.Max(0, i);
        }

        CalendarEvent Sel { get { int i = _list.SelectedIndex; return i >= 0 && i < _shown.Count ? _shown[i].Key : null; } }

        void New()
        {
            var e = new CalendarEvent { Start = DateTime.Today, Reminders = new List<string> { RemindWhen.MorningOf, RemindWhen.HourBefore } };
            using (var d = new EventDialog(e, _rem.App, true))
            {
                if (d.ShowDialog(this) != DialogResult.OK) return;
                _rem.Add(e, this);
                Fill(e);
                Speech.Say("Event saved.");
            }
        }

        void Edit()
        {
            var e = Sel; if (e == null) return;
            using (var d = new EventDialog(e, _rem.App, false))
            {
                if (d.ShowDialog(this) != DialogResult.OK) return;
                if (d.DeleteChosen) { _rem.Data.Events.Remove(e); _rem.Save(); Fill(null); Speech.Say("Event deleted."); return; }
                _rem.Save(); Fill(e); Speech.Say("Event saved.");
            }
        }

        void Delete()
        {
            var e = Sel; if (e == null) return;
            if (!Ui.YesNo(this, "Delete " + e.Title + "?", false)) return;
            _rem.Data.Events.Remove(e); _rem.Save(); Fill(null); Speech.Say("Event deleted.");
        }

        void ToEntry()
        {
            var e = Sel; if (e == null) return;
            var entry = e.EntryId == null ? null : _journal.Entries.FirstOrDefault(x => x.Id == e.EntryId);
            if (entry == null) { Speech.Say("This event didn't come from an entry."); return; }
            GoToEntry = entry; DialogResult = DialogResult.Cancel;
        }
    }

    /// <summary>A reminder: stays until it's answered, and repeats its sound and words every few minutes.</summary>
    public class ReminderDialog : DialogForm
    {
        public enum Answer { None, Done, Snooze, Skip }
        public Answer Chosen = Answer.None;
        public TimeSpan SnoozeFor = TimeSpan.FromMinutes(10);
        readonly Timer _nag = new Timer();
        readonly string _words;
        readonly Action _sound;

        public ReminderDialog(DueReminder r, AppSettings app, Action sound) : base("Reminder")
        {
            _sound = sound;
            TopMost = true;
            Shown += (s, e) => Ui.ForceForeground(this);
            ShowInTaskbar = true;
            StartPosition = FormStartPosition.CenterScreen;
            string lead = r.Occurrence > DateTime.Now ? (r.Event.AllDay && r.Occurrence.Date == DateTime.Today ? "Today: " : "Coming up: ") : r.Occurrence.AddMinutes(-1) < DateTime.Now && DateTime.Now < r.Occurrence.AddMinutes(5) ? "Now: " : "";
            _words = "Reminder. " + lead + r.Event.Title + ", " + r.Event.WhenText(r.Occurrence) + "." + (string.IsNullOrWhiteSpace(r.Event.Notes) ? "" : " Notes: " + r.Event.Notes.Replace("\n", " "));
            var box = Reading(_words, 80);
            AddRow("&Reminder:", box);
            var done = AddButton("&Done", DialogResult.OK);
            var snooze = AddButton("&Snooze 10 minutes", DialogResult.OK);
            var longer = AddButton("Snooze &longer...", DialogResult.None);
            var skip = AddButton("S&kip this reminder", DialogResult.OK);
            done.Click += (s, e) => Chosen = Answer.Done;
            snooze.Click += (s, e) => { Chosen = Answer.Snooze; SnoozeFor = TimeSpan.FromMinutes(10); };
            skip.Click += (s, e) => Chosen = Answer.Skip;
            longer.Click += (s, e) =>
            {
                int c = Ui.Choose(this, "Snooze", "Remind me again in:", "30 minutes", "1 hour", "3 hours", "Tomorrow morning");
                if (c < 0) return;
                SnoozeFor = c == 0 ? TimeSpan.FromMinutes(30) : c == 1 ? TimeSpan.FromHours(1) : c == 2 ? TimeSpan.FromHours(3) : DateTime.Today.AddDays(1).AddMinutes(app.MorningMinutes) - DateTime.Now;
                Chosen = Answer.Snooze; DialogResult = DialogResult.OK;
            };
            AcceptButton = done;
            // Escape doesn't make a reminder go away silently: it has to be answered.
            _nag.Interval = Math.Max(1, app.NagMinutes) * 60000;
            _nag.Tick += (s, e) => { Announce(); Activate(); };
            Shown += (s, e) => { Activate(); done.Focus(); Announce(); _nag.Start(); };
            FormClosed += (s, e) => _nag.Dispose();
        }

        void Announce()
        {
            if (_sound != null) _sound();
            Speech.Say(_words);
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (Chosen == Answer.None && e.CloseReason == CloseReason.UserClosing) { e.Cancel = true; Speech.Say("Choose Done, Snooze, or Skip."); return; }
            base.OnFormClosing(e);
        }
    }

    /// <summary>
    /// Watches the calendar while Fido runs (also in the notification area) and shows reminders as they come due.
    /// </summary>
    public class Reminders
    {
        public readonly AppSettings App;
        public CalendarData Data;
        readonly string _file;
        readonly Timer _timer = new Timer { Interval = 20000 };
        readonly Func<Form> _owner;
        bool _showing;
        public Func<DateTime> Now = () => DateTime.Now;
        /// <summary>Called after reminders are answered, so the main window can take the focus back.</summary>
        public Action AfterReminders;

        public Reminders(AppSettings app, Func<Form> owner)
        {
            App = app; _owner = owner;
            _file = Calendar.FileFor(Storage.AppFolder);
            try { Data = Calendar.Load(_file); } catch { Data = new CalendarData(); }
            _timer.Tick += (s, e) => CheckNow();
        }

        public void Start() { _timer.Start(); CheckNow(); }

        [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "IsWindow")] static extern bool IsWindowNative(IntPtr hWnd);
        static bool IsWindow(IntPtr h) { try { return Environment.OSVersion.Platform == PlatformID.Win32NT && IsWindowNative(h); } catch { return false; } }
        public void Stop() { _timer.Stop(); }

        public void Save()
        {
            try { Calendar.Save(Data, _file); }
            catch (Exception ex) { Ui.Problem(_owner(), "Fido couldn't save the calendar: " + ex.Message); }
        }

        public string File { get { return _file; } }

        /// <summary>Adds an event. The first time, offers to start Fido with Windows so reminders work after a restart.</summary>
        public void Add(CalendarEvent e, IWin32Window owner)
        {
            Data.Events.Add(e);
            Save();
            Sounds.Play(Sound.Event);
            if (!App.StartWithWindowsAsked)
            {
                App.StartWithWindowsAsked = true;
                if (Ui.YesNo(owner, "To remind you, Fido needs to be running. Should Fido start when Windows starts, quietly in the notification area? It won't ask for your journal's password until you open it. You can change this in Settings.", true))
                    StartWithWindows.Set(true);
                Storage.SaveAppSettings(App);
            }
        }

        public void PlaySound()
        {
            if (!string.IsNullOrEmpty(App.ReminderSound)) Audio.PlaySound(App.ReminderSound, System.Media.SystemSounds.Exclamation);
            else if (!Sounds.Off) Sounds.Play(Sound.Reminder);
            else Audio.PlaySound(Audio.DefaultReminderSound(), System.Media.SystemSounds.Exclamation);
        }

        public void CheckNow()
        {
            if (_showing) return;
            var now = Now();
            var due = Calendar.Due(Data, App, now);
            if (due.Count == 0) return;
            _showing = true;
            // Where the focus was before the reminder came up: in Fido, or in another program.
            var before = Ui.Foreground();
            var owner = _owner();
            bool wasInFido = owner != null && before == owner.Handle;
            try
            {
                foreach (var r in due)
                {
                    TelegramListener.SendReminder(App, "Reminder: " + r.Event.Title + ", " + r.Event.WhenText(r.Occurrence) + ".");
                    using (var d = new ReminderDialog(r, App, PlaySound))
                    {
                        d.ShowDialog(_owner());
                        var at = Now();
                        if (d.Chosen == ReminderDialog.Answer.Done) { Calendar.MarkDone(Data, r, App, at); Speech.Say(r.Event.Title + ": done."); }
                        else if (d.Chosen == ReminderDialog.Answer.Snooze) { Calendar.Snooze(Data, r, d.SnoozeFor, at); Speech.Say("I'll remind you again at " + DateText.Time(at + d.SnoozeFor) + "."); }
                        else Calendar.Answer(Data, r, App, at);
                        Save();
                    }
                }
            }
            finally
            {
                _showing = false;
                // Put the focus back where it was. Otherwise Windows can leave it nowhere, and the screen reader says
                // "unavailable" until the user clicks somewhere.
                owner = _owner();
                if (owner != null && (wasInFido || before == IntPtr.Zero || !IsWindow(before))) { if (AfterReminders != null) AfterReminders(); }
                else Ui.RestoreForeground(before);
            }
        }
    }

    public static class StartWithWindows
    {
        const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

        public static bool IsOn
        {
            get
            {
                try { using (var k = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(RunKey)) return k != null && k.GetValue("Fido") != null; }
                catch { return false; }
            }
        }

        public static void Set(bool on)
        {
            try
            {
                using (var k = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(RunKey))
                {
                    if (on) k.SetValue("Fido", "\"" + Application.ExecutablePath + "\" /tray");
                    else if (k.GetValue("Fido") != null) k.DeleteValue("Fido");
                }
            }
            catch { }
        }
    }
}
