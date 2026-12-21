// Fido - building blocks for windows.
// Only standard Windows controls are used. Every field has a visible label with an Alt access key, placed just
// before it in tab order and also set as its accessible name, so screen readers name each field.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace Fido
{
    /// <summary>A window's accessibility object with no name: JAWS already reads the title, and would say it twice.</summary>
    public class QuietWindowAccessible : Control.ControlAccessibleObject
    {
        public QuietWindowAccessible(Control owner) : base(owner) { }
        public override string Name { get { return null; } set { } }
    }

    /// <summary>Labeled fields top to bottom: labels on the left, fields on the right.</summary>
    public class RowLayout
    {
        public const int FieldWidth = 320;
        public const int TextWidth = 560;
        const int Gap = 8;

        class Row { public Label Label; public Control Field; public bool Wide; public bool Hidden; }
        readonly List<Row> _rows = new List<Row>();
        readonly Control _host;
        public Action Changed;

        public RowLayout(Control host) { _host = host; }

        public static string NoMnemonic(string s) { return s.Replace("&&", "\u0001").Replace("&", "").Replace("\u0001", "&"); }

        public Label AddRow(string labelText, Control field)
        {
            var label = new Label { Text = labelText, AutoSize = true, UseMnemonic = true };
            field.AccessibleName = NoMnemonic(labelText).TrimEnd(':');
            if (field.Width < FieldWidth && !(field is CheckBox) && !(field is Button)) field.Width = FieldWidth;
            _host.Controls.Add(label);
            _host.Controls.Add(field);
            _rows.Add(new Row { Label = label, Field = field });
            return label;
        }

        public void AddWide(Control c)
        {
            _host.Controls.Add(c);
            _rows.Add(new Row { Field = c, Wide = true });
        }

        public Label AddText(string text)
        {
            var l = new Label { Text = text, AutoSize = false, UseMnemonic = false };
            AddWide(l);
            return l;
        }

        public void SetRowVisible(Control field, bool visible)
        {
            foreach (var r in _rows) if (r.Field == field) r.Hidden = !visible;
            if (Changed != null) Changed();
        }

        public bool IsRowVisible(Control field) { return _rows.Any(r => r.Field == field && !r.Hidden); }

        public Size Arrange(int left, int top)
        {
            var font = _host.Font;
            int labelCol = 0;
            foreach (var r in _rows) if (r.Label != null && !r.Hidden) labelCol = Math.Max(labelCol, r.Label.PreferredSize.Width);
            int y = top, right = left + TextWidth;
            foreach (var r in _rows)
            {
                r.Field.Visible = !r.Hidden;
                if (r.Label != null) r.Label.Visible = !r.Hidden;
                if (r.Hidden) continue;
                if (r.Wide)
                {
                    var text = r.Field as Label;
                    if (text != null && !text.AutoSize)
                    {
                        var m = TextRenderer.MeasureText(text.Text, font, new Size(TextWidth, 0), TextFormatFlags.WordBreak);
                        text.Size = new Size(TextWidth, m.Height + 4);
                    }
                    r.Field.Location = new Point(left, y);
                    var size = r.Field.AutoSize ? r.Field.PreferredSize : r.Field.Size;
                    if (r.Field.AutoSize) r.Field.Size = size;
                    right = Math.Max(right, left + size.Width);
                    y += size.Height + Gap;
                }
                else
                {
                    if (r.Field is Button && r.Field.Text.Length > 0) r.Field.Size = new Size(Math.Max(110, r.Field.PreferredSize.Width), r.Field.PreferredSize.Height);
                    int h = Math.Max(r.Field.Height, r.Label.PreferredSize.Height);
                    r.Label.Location = new Point(left, y + Math.Min(4, (h - r.Label.PreferredSize.Height) / 2));
                    r.Field.Location = new Point(left + labelCol + 12, y);
                    right = Math.Max(right, r.Field.Right);
                    y += h + Gap;
                }
            }
            return new Size(right, y);
        }
    }

    public class DialogForm : Form
    {
        public const int FieldWidth = RowLayout.FieldWidth;
        public const int TextWidth = RowLayout.TextWidth;
        const int Gap = 8, Edge = 14;

        public readonly RowLayout Rows;
        readonly List<Button> _buttons = new List<Button>();

        public DialogForm(string title)
        {
            Text = title;
            Font = SystemFonts.MessageBoxFont;
            AutoScaleMode = AutoScaleMode.None;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;
            KeyPreview = true;
            Rows = new RowLayout(this);
            Rows.Changed = () => { if (IsHandleCreated) Relayout(); };
            Load += (s, e) => Relayout();
        }

        protected override AccessibleObject CreateAccessibilityInstance() { return new QuietWindowAccessible(this); }

        public Label AddRow(string labelText, Control field) { return Rows.AddRow(labelText, field); }
        public void AddWide(Control c) { Rows.AddWide(c); }
        public Label AddText(string text) { return Rows.AddText(text); }
        public void SetRowVisible(Control field, bool visible) { Rows.SetRowVisible(field, visible); }

        public Button AddButton(string text, DialogResult result)
        {
            var b = new Button { Text = text, DialogResult = result, AutoSize = true, MinimumSize = new Size(90, 0) };
            Controls.Add(b);
            _buttons.Add(b);
            if (result == DialogResult.OK && AcceptButton == null) AcceptButton = b;
            if (result == DialogResult.Cancel) CancelButton = b;
            return b;
        }

        public void Relayout()
        {
            SuspendLayout();
            var end = Rows.Arrange(Edge, Edge);
            int right = end.Width, y = end.Height + Gap;
            int x = right, bh = 0;
            for (int i = _buttons.Count - 1; i >= 0; i--)
            {
                var b = _buttons[i];
                var sz = b.PreferredSize;
                b.Size = new Size(Math.Max(90, sz.Width), sz.Height);
                x -= b.Width;
                b.Location = new Point(x, y);
                x -= Gap;
                bh = Math.Max(bh, b.Height);
            }
            ClientSize = new Size(right + Edge, y + bh + Edge);
            ResumeLayout();
        }

        /// <summary>A read-only box of text that a screen reader can arrow through line by line.</summary>
        public static TextBox Reading(string text, int height)
        {
            return new TextBox { Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical, Text = (text ?? "").Replace("\r\n", "\n").Replace("\n", "\r\n"), Size = new Size(TextWidth, height), TabStop = true, BackColor = SystemColors.Window };
        }
    }

    public static class Ui
    {
        [System.Runtime.InteropServices.DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [System.Runtime.InteropServices.DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hWnd, IntPtr pid);
        [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
        [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool AttachThreadInput(uint attach, uint to, bool on);
        [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hWnd);
        [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool BringWindowToTop(IntPtr hWnd);
        [System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(int processId);

        public static IntPtr Foreground() { try { return Environment.OSVersion.Platform == PlatformID.Win32NT ? GetForegroundWindow() : IntPtr.Zero; } catch { return IntPtr.Zero; } }

        /// <summary>Gives the focus back to a window that had it before (another program, after a reminder is answered).</summary>
        public static void RestoreForeground(IntPtr window)
        {
            if (window == IntPtr.Zero || Environment.OSVersion.Platform != PlatformID.Win32NT) return;
            try
            {
                var fg = GetForegroundWindow();
                uint fgThread = GetWindowThreadProcessId(fg, IntPtr.Zero), me = GetCurrentThreadId();
                bool attached = fgThread != 0 && fgThread != me && AttachThreadInput(me, fgThread, true);
                try { BringWindowToTop(window); SetForegroundWindow(window); }
                finally { if (attached) AttachThreadInput(me, fgThread, false); }
            }
            catch { }
        }

        /// <summary>
        /// Brings a Fido window to the front with the keyboard focus, even when Windows would rather not (after an
        /// update, or when Fido starts in the background), so the screen reader lands in it.
        /// </summary>
        public static void ForceForeground(Form f)
        {
            if (Environment.OSVersion.Platform != PlatformID.Win32NT || f == null || !f.IsHandleCreated) return;
            try
            {
                var fg = GetForegroundWindow();
                if (fg == f.Handle) return;
                uint fgThread = GetWindowThreadProcessId(fg, IntPtr.Zero), me = GetCurrentThreadId();
                bool attached = fgThread != 0 && fgThread != me && AttachThreadInput(me, fgThread, true);
                try
                {
                    if (f.WindowState == FormWindowState.Minimized) f.WindowState = FormWindowState.Normal;
                    bool top = f.TopMost;
                    f.TopMost = true;
                    BringWindowToTop(f.Handle);
                    SetForegroundWindow(f.Handle);
                    f.Activate();
                    f.TopMost = top;
                }
                finally { if (attached) AttachThreadInput(me, fgThread, false); }
            }
            catch { }
        }

        /// <summary>For automatic tests: messages are collected here instead of shown.</summary>
        public static List<string> TestMessages;
        public static void Info(IWin32Window owner, string text) { if (TestMessages != null) { TestMessages.Add(text); return; } MessageBox.Show(owner, text, "Fido", MessageBoxButtons.OK, MessageBoxIcon.Information); }
        public static void Problem(IWin32Window owner, string text) { if (TestMessages != null) { TestMessages.Add(text); return; } Sounds.Play(Sound.Problem); MessageBox.Show(owner, text, "Fido", MessageBoxButtons.OK, MessageBoxIcon.Warning); }
        public static bool YesNo(IWin32Window owner, string text, bool defaultYes)
        {
            if (TestMessages != null) { TestMessages.Add(text); return TestChoices != null && TestChoices.Count > 0 ? TestChoices.Dequeue() == 0 : defaultYes; }
            return MessageBox.Show(owner, text, "Fido", MessageBoxButtons.YesNo, MessageBoxIcon.Question, defaultYes ? MessageBoxDefaultButton.Button1 : MessageBoxDefaultButton.Button2) == DialogResult.Yes;
        }

        /// <summary>A question with several answers, as buttons. Returns the index chosen, or -1 for Escape.</summary>
        /// <summary>For automatic tests: answers given to Choose instead of asking.</summary>
        public static Queue<int> TestChoices;

        public static int Choose(IWin32Window owner, string title, string question, params string[] answers)
        {
            if (TestChoices != null && TestChoices.Count > 0) return TestChoices.Dequeue();
            using (var d = new DialogForm(title))
            {
                d.AddText(question);
                int chosen = -1;
                for (int i = 0; i < answers.Length; i++)
                {
                    int n = i;
                    var b = d.AddButton(answers[i], DialogResult.None);
                    b.Click += (s, e) => { chosen = n; d.DialogResult = DialogResult.OK; };
                }
                var cancel = new Button { DialogResult = DialogResult.Cancel, Size = new Size(0, 0), TabStop = false };
                d.Controls.Add(cancel); d.CancelButton = cancel;
                return d.ShowDialog(owner) == DialogResult.OK ? chosen : -1;
            }
        }

        /// <summary>Choose one from a list (any length). Returns its position, or -1 if the user cancels.</summary>
        public static int Pick(IWin32Window owner, string title, string label, List<string> items)
        {
            if (TestChoices != null && TestChoices.Count > 0) return TestChoices.Dequeue();
            using (var d = new DialogForm(title))
            {
                var list = new ListBox { Size = new Size(DialogForm.TextWidth, 200), IntegralHeight = false };
                foreach (var i in items) list.Items.Add(i);
                list.SelectedIndex = 0;
                d.AddRow(label, list);
                d.AddButton("OK", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                list.DoubleClick += (s, e) => d.DialogResult = DialogResult.OK;
                d.Shown += (s, e) => { ForceForeground(d); list.Focus(); if (items.Count > 0) Speech.Say(label.Replace("&", "") + " " + items[0]); };
                return d.ShowDialog(owner) == DialogResult.OK ? list.SelectedIndex : -1;
            }
        }

        /// <summary>Shows the list of links (even for one), then opens the chosen one in the browser and says which site.</summary>
        public static void OpenLinks(IWin32Window owner, List<string> links)
        {
            if (links.Count == 0) { Speech.Say("There are no links here. Fido looked in the entry, its quotes, and the conversation under it."); return; }
            int c = Pick(owner, "Open a link", "&Which link? " + (links.Count == 1 ? "One link was found." : DateText.Count(links.Count, "link", "links") + " were found.") + " Enter opens the one you're on.", links);
            if (c < 0) return;
            string address = Links.Address(links[c]);
            string site = address;
            try { site = new Uri(address).Host; } catch { }
            try
            {
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(address) { UseShellExecute = true });
                Speech.Say("Opening the link to " + site + " in your browser.");
            }
            catch (Exception ex) { Problem(owner, "The link couldn't be opened: " + ex.Message); }
        }

        /// <summary>Asks for a password. Returns null if the user cancels.</summary>
        public static string AskPassword(IWin32Window owner, string title, string question)
        {
            using (var d = new DialogForm(title))
            {
                d.AddText(question);
                var box = new TextBox { UseSystemPasswordChar = true };
                d.AddRow("&Password:", box);
                d.AddButton("OK", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => { ForceForeground(d); box.Focus(); };
                return d.ShowDialog(owner) == DialogResult.OK ? box.Text : null;
            }
        }

        public const string NoAdvice =
            "Fido is a diary. It is not a doctor, therapist, counselor, lawyer, financial adviser or any other professional, " +
            "and it is not allowed to act like one. Fido may share opinions based on what you've written, but it never gives medical, " +
            "mental health, legal, financial or other professional advice, and like any AI it can make mistakes. " +
            "If you need that kind of help, please reach out to a qualified person.\r\n\r\n" +
            "Everything you write stays on this computer. Fido doesn't send your journal anywhere.";
    }
}
