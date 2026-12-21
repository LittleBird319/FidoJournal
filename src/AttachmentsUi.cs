// Fido - an entry's attachments: pictures, recordings, documents, anything. Add, open, describe and remove them.
// Every attachment has a description, so pictures make sense when read with a screen reader years later.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;

namespace Fido
{
    /// <summary>An attachment already kept with the entry, or a file chosen in this window that's kept when the entry is saved.</summary>
    public class AttachmentItem
    {
        public Attachment Saved; public string PendingPath; public string Name;
        public bool IsPending { get { return Saved == null; } }
        public string Extension { get { return Path.GetExtension(Saved != null ? Saved.File : PendingPath ?? "").ToLowerInvariant(); } }
    }

    public static class Attachments
    {
        static readonly string[] AudioKinds = { ".wav", ".mp3", ".m4a", ".aac", ".wma", ".ogg", ".opus", ".flac", ".amr", ".3gp" };
        static readonly string[] PictureKinds = { ".jpg", ".jpeg", ".png", ".gif", ".bmp", ".heic", ".webp", ".tif", ".tiff" };

        public static bool IsAudio(string ext) { return AudioKinds.Contains(ext); }
        public static bool IsPicture(string ext) { return PictureKinds.Contains(ext); }

        public static string Kind(string ext)
        {
            if (IsAudio(ext)) return "audio";
            if (IsPicture(ext)) return "picture";
            switch (ext) { case ".pdf": return "PDF"; case ".doc": case ".docx": return "Word document"; case ".txt": return "text file"; case ".mp4": case ".mov": return "video"; default: return ext.Length > 1 ? ext.Substring(1).ToUpperInvariant() + " file" : "file"; }
        }

        /// <summary>A name for a newly attached file: its file name without the extension, tidied.</summary>
        public static string NameFor(string path)
        {
            string n = Path.GetFileNameWithoutExtension(path).Replace('_', ' ').Trim();
            return n.Length == 0 ? "Attachment" : n;
        }

        /// <summary>Opens an attachment: audio plays in Fido (the same key stops it); anything else opens in its usual program.</summary>
        public static void Open(IWin32Window owner, AttachmentItem item, string journalFile, string password)
        {
            string file; bool temp = false;
            try { file = item.IsPending ? item.PendingPath : Media.Playable(journalFile, password, item.Saved, out temp); }
            catch (Exception ex) { Ui.Problem(owner, "The attachment couldn't be opened: " + ex.Message); return; }
            if (IsAudio(item.Extension))
            {
                if (Audio.Playing) { Audio.StopPlaying(); Speech.Say("Stopped."); return; }
                Audio.Play(file, temp);
                Speech.Say("Playing " + item.Name + ". The same key stops it.", false);
                return;
            }
            try { Process.Start(new ProcessStartInfo(file) { UseShellExecute = true }); Speech.Say("Opening " + item.Name + ".", false); }
            catch (Exception ex) { Ui.Problem(owner, "Windows has no program to open this kind of file: " + ex.Message); }
        }

        /// <summary>The Windows file picker for attachments. Null if nothing was chosen; big files are checked with the user.</summary>
        public static List<string> PickFiles(IWin32Window owner)
        {
            using (var d = new OpenFileDialog { Title = "Attach files", Multiselect = true, Filter = "All files|*.*|Pictures|*.jpg;*.jpeg;*.png;*.gif;*.heic;*.bmp|Audio|*.wav;*.mp3;*.m4a;*.wma;*.ogg|Documents|*.pdf;*.docx;*.doc;*.txt" })
            {
                if (d.ShowDialog(owner) != DialogResult.OK) return null;
                var list = new List<string>();
                foreach (var f in d.FileNames)
                {
                    long len = 0; try { len = new FileInfo(f).Length; } catch { }
                    if (len > 200L * 1024 * 1024 && !Ui.YesNo(owner, Path.GetFileName(f) + " is very big (" + (len / 1024 / 1024) + " MB). Attach it anyway?", false)) continue;
                    list.Add(f);
                }
                return list.Count > 0 ? list : null;
            }
        }

        /// <summary>Fido's leftover unlocked copies (made to open attachments) are deleted when Fido starts and closes.</summary>
        public static void CleanTemporary()
        {
            try { foreach (var f in Directory.GetFiles(Path.GetTempPath(), "Fido *")) { try { File.Delete(f); } catch { } } } catch { }
        }
    }

    public class AttachmentsWindow : DialogForm
    {
        readonly List<AttachmentItem> _items;
        public readonly List<Attachment> Removed = new List<Attachment>();
        readonly string _journalFile, _password;
        readonly ListBox _list = new ListBox { Size = new Size(TextWidth + 120, 220), IntegralHeight = false };
        public bool Changed;

        public AttachmentsWindow(List<AttachmentItem> items, string journalFile, string password, string title) : base(title)
        {
            _items = items; _journalFile = journalFile; _password = password;
            AddRow("&Attachments:", _list);
            var add = AddButton("A&dd files...", DialogResult.None);
            var open = AddButton("&Open", DialogResult.None);
            var describe = AddButton("Des&cribe...", DialogResult.None);
            var remove = AddButton("&Remove", DialogResult.None);
            AddButton("Done", DialogResult.OK);
            CancelButton = AcceptButton;
            add.Click += (s, e) => AddFiles();
            open.Click += (s, e) => OpenSelected();
            describe.Click += (s, e) => Describe();
            remove.Click += (s, e) => Remove();
            _list.KeyDown += (s, e) =>
            {
                if (e.KeyCode == Keys.Enter) { OpenSelected(); e.Handled = e.SuppressKeyPress = true; }
                else if (e.KeyCode == Keys.Delete) { Remove(); e.Handled = true; }
                else if (e.KeyCode == Keys.F2) { Describe(); e.Handled = true; }
                else if (e.KeyCode == Keys.Insert || (e.Control && e.KeyCode == Keys.O)) { AddFiles(); e.Handled = true; }
            };
            Fill(0);
            Shown += (s, e) => { if (AddWhenShown) { _list.Focus(); BeginInvoke((Action)AddFiles); return; } _list.Focus(); Speech.Say(_items.Count == 0 ? "No attachments. Choose Add files to attach some." : DateText.Count(_items.Count, "attachment", "attachments") + ". Enter opens, F2 describes, Delete removes.", false); };
            FormClosing += (s, e) => Audio.StopPlaying();
        }

        void Fill(int select)
        {
            _list.BeginUpdate();
            _list.Items.Clear();
            foreach (var it in _items)
            {
                string size = "";
                try { var p = it.IsPending ? it.PendingPath : Path.Combine(Media.Folder(_journalFile), it.Saved.File); size = ", " + SizeText(new FileInfo(p).Length); } catch { }
                _list.Items.Add(it.Name + ". " + Attachments.Kind(it.Extension) + size + (it.IsPending ? ", added now" : "") + (it.Saved != null && !string.IsNullOrEmpty(it.Saved.Seen) ? ". Fido sees: " + it.Saved.Seen : ""));
                _list.HorizontalScrollbar = true;
            }
            if (_items.Count == 0) _list.Items.Add("No attachments");
            _list.EndUpdate();
            _list.SelectedIndex = Math.Max(0, Math.Min(select, _list.Items.Count - 1));
        }

        static string SizeText(long bytes)
        {
            if (bytes < 1024 * 1024) return Math.Max(1, bytes / 1024) + " KB";
            return (bytes / 1024.0 / 1024.0).ToString("0.#") + " MB";
        }

        AttachmentItem Sel { get { int i = _list.SelectedIndex; return i >= 0 && i < _items.Count ? _items[i] : null; } }

        public void AddFiles()
        {
            var files = Attachments.PickFiles(this);
            if (files == null) return;
            foreach (var f in files) _items.Add(new AttachmentItem { PendingPath = f, Name = Attachments.NameFor(f) });
            Changed = true;
            Fill(_items.Count - 1);
            Speech.Say(DateText.Count(files.Count, "file", "files") + " attached. Fido describes pictures by himself once the entry is saved; F2 lets you add a name of your own.");
        }

        /// <summary>Opens the file picker as soon as the window shows (Ctrl+Shift+D in the entry window).</summary>
        public bool AddWhenShown;

        void OpenSelected() { var it = Sel; if (it != null) Attachments.Open(this, it, _journalFile, _password); }

        void Describe()
        {
            var it = Sel; if (it == null) return;
            using (var d = new DialogForm("Describe the attachment"))
            {
                var box = new TextBox { Multiline = true, AcceptsReturn = false, ScrollBars = ScrollBars.Vertical, Size = new Size(TextWidth, 70), Text = it.Name };
                d.AddText(Attachments.IsPicture(it.Extension) ? "Say what's in the picture, so it makes sense when you come back to it." : "A name or description for this attachment.");
                d.AddRow("&Description:", box);
                d.AddButton("OK", DialogResult.OK); d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => { box.Focus(); box.SelectAll(); };
                if (d.ShowDialog(this) != DialogResult.OK || box.Text.Trim().Length == 0) return;
                it.Name = box.Text.Trim().Replace("\r\n", " ");
                Changed = true;
                Fill(_list.SelectedIndex);
                Speech.Say("Described.");
            }
        }

        void Remove()
        {
            var it = Sel; if (it == null) return;
            if (!Ui.YesNo(this, "Remove " + it.Name + " from this entry?" + (it.IsPending ? "" : " It stays in your backups until they're replaced."), false)) return;
            int i = _list.SelectedIndex;
            _items.Remove(it);
            if (!it.IsPending) Removed.Add(it.Saved);
            Changed = true;
            Fill(i);
            Speech.Say("Removed.");
        }
    }
}
