// Fido - picking an emoji. Type a word ("dog", "laugh", "heart"), arrow to the one you want, press Enter:
// it goes in where you were typing and the picker closes straight away.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows.Forms;

namespace Fido
{
    public class EmojiInfo
    {
        public string Emoji, Name; public string[] Words;
        public string Line { get { return Name + "  " + Emoji; } }
    }

    public static class Emojis
    {
        static List<EmojiInfo> _all;
        /// <summary>Recently used emojis, newest first (kept in Fido's settings).</summary>
        public static List<string> Recent = new List<string>();

        // Everyday words that the official names don't include.
        static readonly Dictionary<string, string> Extra = new Dictionary<string, string>
        {
            { "😂", "laugh lol funny" }, { "🤣", "laugh lol funny" }, { "😆", "laugh" }, { "❤️", "love" }, { "😍", "love" }, { "🥰", "love" },
            { "😘", "love kiss" }, { "😊", "happy" }, { "😀", "happy" }, { "🙂", "happy" }, { "😄", "happy" }, { "😢", "sad cry" }, { "😭", "sad cry" },
            { "😞", "sad" }, { "☹️", "sad" }, { "😡", "angry mad" }, { "😠", "angry mad" }, { "😤", "angry mad" }, { "👍", "yes ok good like" },
            { "👎", "no bad" }, { "🎉", "party celebrate" }, { "🥳", "party celebrate birthday" }, { "🎂", "birthday" }, { "🙏", "thanks please pray" },
            { "😴", "tired sleep" }, { "🥱", "tired" }, { "🤒", "sick" }, { "🤢", "sick" }, { "🤧", "sick cold" }, { "🐾", "paw dog" },
            { "🦴", "bone dog" }, { "☕", "coffee" }, { "🎮", "game gaming" }, { "📖", "book read reading" }, { "🎵", "music song" },
            { "🎶", "music song" }, { "📺", "tv television watching" }, { "🌧️", "rain" }, { "❄️", "snow cold" }, { "☀️", "sun sunny" },
            { "😬", "awkward nervous" }, { "🤔", "think hmm" }, { "😱", "scared shock" }, { "🤗", "hug" }, { "💤", "sleep" }, { "🔥", "fire hot" },
        };

        public static List<EmojiInfo> All
        {
            get
            {
                if (_all != null) return _all;
                _all = new List<EmojiInfo>();
                try
                {
                    using (var s = typeof(Emojis).Assembly.GetManifestResourceStream("Fido.emoji.txt"))
                    using (var r = new StreamReader(s, Encoding.UTF8))
                    {
                        string line;
                        while ((line = r.ReadLine()) != null)
                        {
                            var p = line.Split('\t');
                            if (p.Length < 2) continue;
                            var words = new List<string>(p[1].ToLowerInvariant().Split(' '));
                            if (p.Length > 2) foreach (var a in p[2].Split('|')) if (!a.Any(char.IsDigit)) words.AddRange(a.Trim().ToLowerInvariant().Split(' '));
                            string more;
                            if (Extra.TryGetValue(p[0], out more)) words.AddRange(more.Split(' '));
                            _all.Add(new EmojiInfo { Emoji = p[0], Name = p[1], Words = words.Where(w => w.Length > 0).Distinct().ToArray() });
                        }
                    }
                }
                catch { }
                return _all;
            }
        }

        /// <summary>Emojis matching every word typed, best first: whole-word matches, then words starting with it.</summary>
        public static List<EmojiInfo> Search(string typed)
        {
            var terms = (typed ?? "").ToLowerInvariant().Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
            if (terms.Length == 0) return new List<EmojiInfo>();
            return All.Select(e => new { e, score = Score(e, terms) }).Where(x => x.score > 0).OrderByDescending(x => x.score).ThenBy(x => x.e.Name.Length).Select(x => x.e).ToList();
        }

        static int Score(EmojiInfo e, string[] terms)
        {
            int total = 0;
            foreach (var t in terms)
            {
                int best = 0;
                foreach (var w in e.Words) best = Math.Max(best, w == t ? 3 : w.StartsWith(t) ? 2 : w.Contains(t) && t.Length >= 3 ? 1 : 0);
                if (best == 0) return 0;
                total += best;
            }
            if (e.Name.Equals(string.Join(" ", terms), StringComparison.OrdinalIgnoreCase)) total += 5;
            return total;
        }

        public static void Used(string emoji)
        {
            Recent.Remove(emoji);
            Recent.Insert(0, emoji);
            while (Recent.Count > 24) Recent.RemoveAt(Recent.Count - 1);
        }
    }

    public class EmojiPicker : DialogForm
    {
        readonly TextBox _search = new TextBox();
        readonly ListBox _list = new ListBox { Size = new Size(TextWidth, 260), IntegralHeight = false };
        List<EmojiInfo> _shown = new List<EmojiInfo>();
        public string Chosen;

        public EmojiPicker() : base("Insert an emoji")
        {
            AddRow("&Search (like dog, laugh, heart):", _search);
            AddRow("&Emojis:", _list);
            AddButton("Insert", DialogResult.OK);
            AddButton("Cancel", DialogResult.Cancel);
            AcceptButton = null;
            _search.TextChanged += (s, e) => Fill();
            _search.KeyDown += (s, e) =>
            {
                if (e.KeyCode == Keys.Down && _shown.Count > 0) { _list.Focus(); _list.SelectedIndex = Math.Min(_list.Items.Count - 1, 0); e.Handled = true; }
                else if (e.KeyCode == Keys.Enter) { e.Handled = e.SuppressKeyPress = true; if (_shown.Count > 0) { _list.Focus(); _list.SelectedIndex = 0; Speech.Say(DateText.Count(_shown.Count, "emoji", "emojis") + " found.", false); } else Speech.Say("No emojis found."); }
            };
            _list.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { e.Handled = e.SuppressKeyPress = true; Pick(); } };
            _list.DoubleClick += (s, e) => Pick();
            FormClosing += (s, e) => { if (DialogResult == DialogResult.OK && Chosen == null) { int i = _list.SelectedIndex; if (i >= 0 && i < _shown.Count) Chosen = _shown[i].Emoji; else e.Cancel = true; } };
            Fill();
            Shown += (s, e) => _search.Focus();
        }

        void Fill()
        {
            string t = _search.Text.Trim();
            if (t.Length == 0)
            {
                var byEmoji = Emojis.All.ToDictionary(x => x.Emoji, x => x);
                _shown = Emojis.Recent.Where(byEmoji.ContainsKey).Select(x => byEmoji[x]).ToList();
            }
            else _shown = Emojis.Search(t).Take(300).ToList();
            _list.BeginUpdate();
            _list.Items.Clear();
            foreach (var e in _shown) _list.Items.Add(e.Line);
            if (_shown.Count == 0) _list.Items.Add(t.Length == 0 ? "Type a word to find emojis. Ones you use will be listed here." : "No emojis found");
            _list.EndUpdate();
            if (_list.Items.Count > 0) _list.SelectedIndex = 0;
        }

        void Pick()
        {
            int i = _list.SelectedIndex;
            if (i < 0 || i >= _shown.Count) return;
            Chosen = _shown[i].Emoji;
            DialogResult = DialogResult.OK;
        }

        /// <summary>Asks for an emoji and puts it into a text box at the cursor. The focus goes straight back there.</summary>
        public static void InsertInto(IWin32Window owner, TextBox box)
        {
            int at = box.SelectionStart, len = box.SelectionLength;
            string chosen;
            using (var p = new EmojiPicker())
            {
                if (p.ShowDialog(owner) != DialogResult.OK || p.Chosen == null) { box.Focus(); return; }
                chosen = p.Chosen;
            }
            Emojis.Used(chosen);
            box.Focus();
            box.Select(at, len);
            box.SelectedText = chosen;
            var info = Emojis.All.FirstOrDefault(x => x.Emoji == chosen);
            Speech.Say((info != null ? info.Name : "Emoji") + " inserted.");
        }
    }
}
