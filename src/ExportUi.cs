// Fido - saving the journal as Word documents (one per year), and asking "when did I...?".

using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;

namespace Fido
{
    public static class ExportUi
    {
        public static void Run(IWin32Window owner, Journal j, string password)
        {
            var years = WordExport.Years(j);
            if (years.Count == 0) { Speech.Say("Your journal is empty, so there's nothing to save yet."); return; }
            using (var d = new DialogForm("Save as Word documents"))
            {
                d.AddText("Fido saves each year as its own Word document, like Fido Journal 2025. Dates and times are headings, so H jumps between days in Word.");
                var which = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Width = DialogForm.TextWidth };
                which.Items.Add("Every year (" + DateText.Count(years.Count, "document", "documents") + ")");
                foreach (var y in years.AsEnumerable().Reverse()) which.Items.Add(y + " (" + DateText.Count(j.Entries.Count(e => e.When.Year == y), "entry", "entries") + ")");
                which.SelectedIndex = 0;
                d.AddRow("&Which years:", which);
                var folder = new TextBox { Width = DialogForm.TextWidth, Text = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "Fido Journal in Word") };
                d.AddRow("Save in &folder:", folder);
                var browse = new Button { Text = "&Browse...", AutoSize = true };
                d.AddRow("", browse); browse.AccessibleName = "Browse for a folder";
                browse.Click += (s, e) => { using (var f = new FolderBrowserDialog { Description = "Where should Fido save the Word documents?", SelectedPath = folder.Text }) if (f.ShowDialog(d) == DialogResult.OK) folder.Text = f.SelectedPath; };
                var fido = new CheckBox { Text = "Include &Fido's thoughts and my replies", AutoSize = true, Checked = true };
                d.AddWide(fido);
                bool hasPassword = !string.IsNullOrEmpty(password);
                var locked = new CheckBox { Text = "&Lock the documents with my journal's password", AutoSize = true, Checked = hasPassword, Enabled = hasPassword };
                d.AddWide(locked);
                if (!hasPassword) d.AddText("Your journal has no password, so the documents won't be locked.");
                d.AddButton("Save", DialogResult.OK); d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => which.Focus();
                if (d.ShowDialog(owner) != DialogResult.OK) return;
                var chosen = which.SelectedIndex == 0 ? years : new List<int> { years[years.Count - which.SelectedIndex] };
                string dir = folder.Text.Trim();
                try { Directory.CreateDirectory(dir); }
                catch (Exception ex) { Ui.Problem(owner, "Fido couldn't use that folder: " + ex.Message); return; }
                var existing = chosen.Where(y => File.Exists(Path.Combine(dir, WordExport.FileName(y)))).ToList();
                if (existing.Count > 0 && !Ui.YesNo(owner, (existing.Count == 1 ? WordExport.FileName(existing[0]) + " is already there." : DateText.Count(existing.Count, "of these documents is", "of these documents are") + " already there.") + " Replace with the journal as it is now?", true)) return;
                Speech.Say("Saving. " + (locked.Checked ? "Locking takes a moment for each year." : ""), false);
                Cursor.Current = Cursors.WaitCursor;
                int saved = 0;
                foreach (var y in chosen)
                {
                    try
                    {
                        var bytes = WordExport.Year(j, y, fido.Checked, locked.Checked ? password : null);
                        string path = Path.Combine(dir, WordExport.FileName(y)), temp = path + ".saving";
                        File.WriteAllBytes(temp, bytes);
                        if (File.Exists(path)) File.Delete(path);
                        File.Move(temp, path);
                        saved++;
                    }
                    catch (Exception ex) { Ui.Problem(owner, WordExport.FileName(y) + " couldn't be saved: " + ex.Message); }
                }
                Cursor.Current = Cursors.Default;
                if (saved > 0) { Sounds.Play(Sound.Saved); Speech.Say(DateText.Count(saved, "Word document", "Word documents") + " saved in " + dir + "." + (locked.Checked ? " Word will ask for your journal's password to open them." : "")); }
            }
        }
    }

    /// <summary>Ctrl+Shift+W: "When did I last...?" answered from the journal, with the entries it found.</summary>
    public class WhenWindow : DialogForm
    {
        readonly Journal _j;
        readonly TextBox _ask = new TextBox { Width = TextWidth, Text = "When did I last " };
        readonly TextBox _answer = Reading("", 90);
        readonly ListBox _found = new ListBox { Size = new Size(TextWidth + 120, 180), IntegralHeight = false };
        List<Entry> _shown = new List<Entry>();
        public Entry GoToEntry;

        public WhenWindow(Journal j) : base("When did I...?")
        {
            _j = j;
            AddText("Ask about something in your journal, like: When did I last take the dog to the groomer? When did I first go to the lake? How many times did I make pancakes?");
            AddRow("&Ask:", _ask);
            AddRow("&Answer:", _answer);
            AddRow("&Entries about it, newest first:", _found);
            var ask = AddButton("&Ask", DialogResult.None);
            var go = AddButton("&Go to the entry", DialogResult.None);
            AddButton("Close", DialogResult.Cancel);
            AcceptButton = ask;
            ask.Click += (s, e) => Ask();
            go.Click += (s, e) => Go();
            _found.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { Go(); e.Handled = e.SuppressKeyPress = true; } };
            Shown += (s, e) => { _ask.Focus(); _ask.Select(_ask.TextLength, 0); };
        }

        void Ask()
        {
            string t = _ask.Text.Trim();
            var q = WhenAsk.Find(t) ?? WhenAsk.Find("when did I " + t);
            if (q == null) { Speech.Say("Ask it like: when did I last go to the vet?"); _ask.Focus(); return; }
            var a = WhenAsk.Ask(_j, q, DateTime.Now);
            _answer.Text = a.Text;
            _shown = a.Found.AsEnumerable().Reverse().ToList();
            _found.BeginUpdate(); _found.Items.Clear();
            foreach (var e in _shown) _found.Items.Add(MainForm.Line(e, _j));
            if (_shown.Count == 0) _found.Items.Add("None found");
            _found.EndUpdate();
            _found.SelectedIndex = 0;
            Speech.Say(a.Text + (_shown.Count > 0 ? " Tab to the entries; Enter goes to one." : ""));
        }

        void Go()
        {
            int i = _found.SelectedIndex;
            if (i < 0 || i >= _shown.Count) return;
            GoToEntry = _shown[i]; DialogResult = DialogResult.OK;
        }
    }
}
