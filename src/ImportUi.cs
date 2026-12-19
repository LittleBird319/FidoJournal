// Fido - importing a diary: pick the file, give its password if it has one, then hear what happened.
// A backup is made first. Nothing already in the journal is changed. Exact copies are skipped;
// near copies are shown to the user, who decides.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows.Forms;

namespace Fido
{
    public static class ImportUi
    {
        public static MergeResult Run(IWin32Window owner, AppSettings app, Journal journal, Action backUp, Action save)
        {
            string file;
            using (var d = new OpenFileDialog
            {
                Title = "Import a diary",
                Filter = "Word documents (*.docx)|*.docx|Momento export (*.txt)|*.txt|All files|*.*",
                InitialDirectory = Directory.Exists(app.LastImportFolder ?? "") ? app.LastImportFolder : Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments)
            })
            {
                if (d.ShowDialog(owner) != DialogResult.OK) return null;
                file = d.FileName;
                app.LastImportFolder = Path.GetDirectoryName(file);
            }

            ReadResult read;
            try { read = ReadFile(owner, app, file); }
            catch (Exception ex) { Ui.Problem(owner, "Fido couldn't read " + Path.GetFileName(file) + ": " + ex.Message); return null; }
            if (read == null) return null;
            if (read.Entries.Count == 0) { Ui.Problem(owner, "Fido didn't find any entries in " + Path.GetFileName(file) + ". Each entry should start with a date on its own line."); return null; }

            backUp();
            var result = Importer.Merge(journal, read.Entries);

            // Entries that are only a quotation: offer to keep them as quotes instead.
            string q, a;
            var quoteLike = result.AddedEntries.Where(e => Quotes.TrySplit(e.Text, out q, out a)).ToList();
            int madeQuotes = 0;
            if (quoteLike.Count > 0)
            {
                string example = quoteLike[0].Text.Length > 120 ? quoteLike[0].Text.Substring(0, 120) + "..." : quoteLike[0].Text;
                bool one = quoteLike.Count == 1;
                if (Ui.YesNo(owner, (one ? "One entry is" : quoteLike.Count + " entries are") + " only a quotation, like:\r\n\r\n" + example + "\r\n\r\nSave " + (one ? "it as a quote" : "them as quotes") + " instead, so " + (one ? "it doesn't" : "they don't") + " take up an entry?", true))
                    foreach (var e in quoteLike) if (Importer.MakeQuote(journal, e) != null) { madeQuotes++; result.AddedEntries.Remove(e); }
            }

            int keptSimilar = 0;
            if (result.Similar.Count > 0) keptSimilar = ReviewSimilar(owner, journal, result.Similar);
            save();

            var sb = new StringBuilder();
            int entries = result.AddedEntries.Count + keptSimilar;
            sb.AppendLine("Imported " + DateText.Count(entries, "entry", "entries") + " from " + Path.GetFileName(file) + ".");
            if (madeQuotes > 0) sb.AppendLine("Saved " + DateText.Count(madeQuotes, "quote", "quotes") + ".");
            if (result.Duplicates > 0) sb.AppendLine("Skipped " + DateText.Count(result.Duplicates, "entry", "entries") + " already in your journal.");
            if (result.Similar.Count > 0) sb.AppendLine("Of " + DateText.Count(result.Similar.Count, "entry that was", "entries that were") + " nearly the same as one already there, you kept " + keptSimilar + ".");
            int guessed = result.AddedEntries.Count(e => e.TimeGuessed);
            if (guessed > 0) sb.AppendLine(DateText.Count(guessed, "entry had", "entries had") + " no time, so " + (guessed == 1 ? "it was" : "they were") + " given " + DateText.Time(DateTime.Today + app.DefaultImportTime()) + ". Ctrl+Shift+T lists them so you can fix them.");
            if (read.PossibleStarts.Count > 0)
            {
                sb.AppendLine();
                sb.AppendLine("In " + DateText.Count(read.PossibleStarts.Count, "place", "places") + ", a time sits right under a line of writing, with no blank line before it. Fido kept " + (read.PossibleStarts.Count == 1 ? "it" : "them") + " as part of the writing, but " + (read.PossibleStarts.Count == 1 ? "it" : "each") + " might be the start of a separate entry. You may want to check:");
                foreach (var w in read.PossibleStarts.OrderBy(x => x)) sb.AppendLine("  " + DateText.DateAndTime(w));
            }
            using (var d = new DialogForm("Import finished"))
            {
                var box = DialogForm.Reading(sb.ToString(), 220);
                d.AddRow("&Summary:", box);
                d.AddButton("OK", DialogResult.OK);
                d.Shown += (s, e) => { box.Focus(); Speech.Say(sb.ToString().Split('\n')[0].Trim(), false); };
                d.ShowDialog(owner);
            }
            return result;
        }

        static ReadResult ReadFile(IWin32Window owner, AppSettings app, string file)
        {
            var bytes = File.ReadAllBytes(file);
            if (file.EndsWith(".txt", StringComparison.OrdinalIgnoreCase))
            {
                string text = Encoding.UTF8.GetString(bytes).TrimStart('\uFEFF');
                return MomentoReader.Read(text);
            }
            string password = null;
            if (OfficeCrypto.IsLocked(bytes))
            {
                for (int tries = 0; ; tries++)
                {
                    password = Ui.AskPassword(owner, "Document password", tries == 0
                        ? Path.GetFileName(file) + " has a password. Type it so Fido can import it. Fido uses it only to open this file, and never saves it."
                        : "That password didn't open " + Path.GetFileName(file) + ". Try again.");
                    if (password == null) return null;
                    try { return WordReader.Read(bytes, password, app.DefaultImportTime()); }
                    catch (WrongPasswordException) { }
                }
            }
            return WordReader.Read(bytes, null, app.DefaultImportTime());
        }

        /// <summary>Shows each near copy beside the entry already there. Returns how many the user kept.</summary>
        static int ReviewSimilar(IWin32Window owner, Journal journal, List<SimilarPair> pairs)
        {
            bool one = pairs.Count == 1;
            int how = Ui.Choose(owner, "Nearly the same entries",
                (one ? "One entry is" : pairs.Count + " entries are") + " nearly, but not exactly, the same as " + (one ? "an entry" : "entries") + " already in your journal on the same day. Fido didn't add " + (one ? "it" : "them") + " yet.",
                one ? "Review it" : "Review them one by one", one ? "Keep it" : "Keep them all", one ? "Skip it" : "Skip them all");
            if (how == 1) return pairs.Count(p => Importer.KeepSimilar(journal, p) != null);
            if (how != 0) return 0;
            int kept = 0;
            for (int i = 0; i < pairs.Count; i++)
            {
                var p = pairs[i];
                using (var d = new DialogForm("Nearly the same, " + (i + 1) + " of " + pairs.Count))
                {
                    var already = DialogForm.Reading(DateText.DateAndTime(p.Existing.When) + "\n\n" + p.Existing.Text, 120);
                    var incoming = DialogForm.Reading(DateText.DateAndTime(p.New.When) + "\n\n" + p.New.Text, 120);
                    d.AddRow("&Already in your journal:", already);
                    d.AddRow("&From the file:", incoming);
                    d.AddButton("&Keep both", DialogResult.Yes);
                    d.AddButton("&Skip this one", DialogResult.No);
                    d.AddButton("Stop reviewing", DialogResult.Cancel);
                    d.Shown += (s, e) => already.Focus();
                    var r = d.ShowDialog(owner);
                    if (r == DialogResult.Yes && Importer.KeepSimilar(journal, p) != null) kept++;
                    if (r == DialogResult.Cancel) break;
                }
            }
            return kept;
        }
    }
}
