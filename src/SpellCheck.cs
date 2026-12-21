// Fido - spell checking with Windows' own spell checker (Windows 8 and later), in the user's language.
// F7 in an entry goes through each word Windows doesn't know, one at a time. Suggestions are also spelled out
// letter by letter, so similar-sounding words are easy to tell apart with a screen reader.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Windows.Forms;

namespace Fido
{
    [ComImport, Guid("8e018a9d-2415-4677-bf08-794ea61f94bb"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface ISpellCheckerFactory
    {
        IEnumString SupportedLanguages { get; }
        [return: MarshalAs(UnmanagedType.Bool)] bool IsSupported([MarshalAs(UnmanagedType.LPWStr)] string languageTag);
        ISpellChecker CreateSpellChecker([MarshalAs(UnmanagedType.LPWStr)] string languageTag);
    }

    [ComImport, Guid("b6fd0b71-e2bc-4653-8d05-f197e412770b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface ISpellChecker
    {
        string LanguageTag { [return: MarshalAs(UnmanagedType.LPWStr)] get; }
        IEnumSpellingError Check([MarshalAs(UnmanagedType.LPWStr)] string text);
        IEnumString Suggest([MarshalAs(UnmanagedType.LPWStr)] string word);
        void Add([MarshalAs(UnmanagedType.LPWStr)] string word);
        void Ignore([MarshalAs(UnmanagedType.LPWStr)] string word);
    }

    [ComImport, Guid("803e3bd4-2828-4410-8290-418d1d73c762"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IEnumSpellingError
    {
        [PreserveSig] int Next(out ISpellingError value);
    }

    [ComImport, Guid("b7c82d61-fbe8-4b47-9b27-6c0d2e0de0a3"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface ISpellingError
    {
        uint StartIndex { get; }
        uint Length { get; }
        int CorrectiveAction { get; }
        string Replacement { [return: MarshalAs(UnmanagedType.LPWStr)] get; }
    }

    [ComImport, Guid("7ab36653-1796-484b-bdfa-e74f1db7c1dc")]
    class SpellCheckerFactoryClass { }

    public class Misspelling { public int Start, Length; public string Word; public List<string> Suggestions = new List<string>(); public bool Repeated; }

    public static class Spelling
    {
        static ISpellChecker _checker;
        static bool _tried;

        static ISpellChecker Checker()
        {
            if (_tried) return _checker;
            _tried = true;
            try
            {
                var factory = (ISpellCheckerFactory)new SpellCheckerFactoryClass();
                foreach (var tag in new[] { System.Globalization.CultureInfo.CurrentUICulture.Name, "en-US" })
                    if (!string.IsNullOrEmpty(tag) && factory.IsSupported(tag)) { _checker = factory.CreateSpellChecker(tag); break; }
            }
            catch { _checker = null; }
            return _checker;
        }

        public static bool Available { get { return Checker() != null; } }

        static List<string> Strings(IEnumString e, int max)
        {
            var list = new List<string>();
            if (e == null) return list;
            var one = new string[1];
            while (list.Count < max && e.Next(1, one, IntPtr.Zero) == 0) list.Add(one[0]);
            return list;
        }

        /// <summary>Words Windows doesn't know, skipping the journal's own dictionary and words ignored for now.</summary>
        public static List<Misspelling> Check(string text, ICollection<string> dictionary, ICollection<string> ignored)
        {
            var list = new List<Misspelling>();
            var c = Checker();
            if (c == null || string.IsNullOrEmpty(text)) return list;
            var errors = c.Check(text);
            ISpellingError err;
            while (errors.Next(out err) == 0 && err != null)
            {
                int start = (int)err.StartIndex, len = (int)err.Length;
                if (start < 0 || start + len > text.Length) continue;
                string word = text.Substring(start, len);
                if (dictionary.Any(d => string.Equals(d, word, StringComparison.OrdinalIgnoreCase)) || ignored.Contains(word.ToLowerInvariant())) continue;
                var m = new Misspelling { Start = start, Length = len, Word = word, Repeated = err.CorrectiveAction == 3 };
                if (!m.Repeated) m.Suggestions = Strings(c.Suggest(word), 8);
                list.Add(m);
            }
            return list;
        }

        /// <summary>"Ellie" becomes "E, l, l, i, e": each letter, so the screen reader spells it.</summary>
        public static string Spelled(string word) { return string.Join(" ", word.Select(ch => ch.ToString())); }
    }

    /// <summary>Goes through the misspelled words in a text box, one at a time.</summary>
    public class SpellDialog : DialogForm
    {
        readonly TextBox _box; readonly Journal _journal;
        readonly TextBox _context = Reading("", 60);
        readonly TextBox _change = new TextBox();
        readonly ListBox _suggestions = new ListBox { Height = 140 };
        readonly HashSet<string> _ignored = new HashSet<string>();
        /// <summary>Where the words ignored once are (Ignore skips just that one), so going round again never stops on them.</summary>
        readonly List<int> _skipped = new List<int>();
        Misspelling _current;
        int _from;
        public int Changed;
        public bool DictionaryChanged;

        public SpellDialog(TextBox box, Journal journal) : base("Spelling")
        {
            _box = box; _journal = journal;
            AddRow("&Not in the dictionary:", _context);
            AddRow("&Suggestions:", _suggestions);
            AddRow("Change &to:", _change);
            var change = AddButton("&Change", DialogResult.None);
            var ignore = AddButton("&Ignore", DialogResult.None);
            var ignoreAll = AddButton("Ignore &all", DialogResult.None);
            var add = AddButton("A&dd to dictionary", DialogResult.None);
            AddButton("Close", DialogResult.Cancel);
            AcceptButton = change;
            change.Click += (s, e) => DoChange();
            ignore.Click += (s, e) => { _skipped.Add(_current.Start); _from = _current.Start + _current.Length; Next(); };
            ignoreAll.Click += (s, e) => { _ignored.Add(_current.Word.ToLowerInvariant()); Next(); };
            add.Click += (s, e) => { _journal.Dictionary.Add(_current.Word); DictionaryChanged = true; Speech.Say(_current.Word + " added to Fido's dictionary."); Next(); };
            _suggestions.SelectedIndexChanged += (s, e) =>
            {
                int i = _suggestions.SelectedIndex;
                if (_current != null && i >= 0 && i < _current.Suggestions.Count) _change.Text = _current.Suggestions[i];
            };
            _from = box.SelectionStart >= box.TextLength ? 0 : box.SelectionStart;
            Shown += (s, e) => Next();
        }

        void Next()
        {
            var all = Spelling.Check(_box.Text, _journal.Dictionary, _ignored).Where(m => !_skipped.Contains(m.Start)).ToList();
            _current = all.FirstOrDefault(m => m.Start >= _from) ?? (_from > 0 ? all.FirstOrDefault() : null);
            if (_current == null)
            {
                Speech.Say(Changed == 0 ? "The spelling check is finished. No problems found." : "The spelling check is finished. " + DateText.Count(Changed, "word", "words") + " changed.");
                DialogResult = DialogResult.OK;
                return;
            }
            _from = _current.Start;
            _box.Select(_current.Start, _current.Length);
            int a = Math.Max(0, _current.Start - 60), b = Math.Min(_box.TextLength, _current.Start + _current.Length + 60);
            string before = _box.Text.Substring(a, _current.Start - a), after = _box.Text.Substring(_current.Start + _current.Length, b - _current.Start - _current.Length);
            _context.Text = (_current.Repeated ? "Repeated word: " : "") + _current.Word + "\r\n" + (a > 0 ? "..." : "") + before + _current.Word + after + (b < _box.TextLength ? "..." : "");
            _suggestions.Items.Clear();
            foreach (var sug in _current.Suggestions) _suggestions.Items.Add(sug + ", spelled " + Spelling.Spelled(sug));
            if (_current.Repeated) { _change.Text = ""; _suggestions.Items.Add("Choose Change to remove the repeated word"); }
            else if (_current.Suggestions.Count == 0) { _suggestions.Items.Add("No suggestions"); _change.Text = _current.Word; }
            else _suggestions.SelectedIndex = 0;
            Speech.Say((_current.Repeated ? "Repeated word: " : "Not in the dictionary: ") + _current.Word + ", spelled " + Spelling.Spelled(_current.Word) + "." +
                (_current.Suggestions.Count > 0 ? " Suggestion: " + _current.Suggestions[0] + "." : ""));
            _suggestions.Focus();
        }

        void DoChange()
        {
            if (_current == null) return;
            string replacement = _change.Text;
            int start = _current.Start, len = _current.Length;
            if (_current.Repeated)
            {
                // Take out the second copy and the space before it.
                while (start > 0 && char.IsWhiteSpace(_box.Text[start - 1])) { start--; len++; }
                replacement = "";
            }
            _box.Select(start, len);
            _box.SelectedText = replacement;
            // Words ignored further on have moved.
            int moved = replacement.Length - len;
            for (int i = 0; i < _skipped.Count; i++) if (_skipped[i] > start) _skipped[i] += moved;
            Changed++;
            _from = start + replacement.Length;
            Next();
        }
    }
}
