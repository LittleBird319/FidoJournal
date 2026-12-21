// Fido - looking at pictures with the picture brain, on this computer, so they can be read out and searched.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows.Forms;

namespace Fido
{
    public static class Pictures
    {
        /// <summary>A kept picture as a small upright JPEG (the picture brain is much slower with a big one).</summary>
        public static byte[] SmallJpeg(string journalFile, string password, Attachment a)
        {
            var bytes = File.ReadAllBytes(Path.Combine(Media.Folder(journalFile), a.File));
            if (Storage.IsLockedBytes(bytes)) bytes = Storage.UnlockBytes(bytes, password);
            using (var input = new MemoryStream(bytes))
            using (var image = Image.FromStream(input))
            {
                Turn(image);
                double scale = Math.Min(1.0, 768.0 / Math.Max(image.Width, image.Height));
                using (var small = new Bitmap(Math.Max(1, (int)(image.Width * scale)), Math.Max(1, (int)(image.Height * scale))))
                {
                    using (var g = Graphics.FromImage(small))
                    {
                        g.Clear(Color.White);
                        g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                        g.DrawImage(image, 0, 0, small.Width, small.Height);
                    }
                    using (var output = new MemoryStream()) { small.Save(output, ImageFormat.Jpeg); return output.ToArray(); }
                }
            }
        }

        /// <summary>Phones note which way up a picture was taken instead of turning it.</summary>
        static void Turn(Image image)
        {
            const int Orientation = 0x112;
            if (Array.IndexOf(image.PropertyIdList, Orientation) < 0) return;
            switch ((int)image.GetPropertyItem(Orientation).Value[0])
            {
                case 3: image.RotateFlip(RotateFlipType.Rotate180FlipNone); break;
                case 6: image.RotateFlip(RotateFlipType.Rotate90FlipNone); break;
                case 8: image.RotateFlip(RotateFlipType.Rotate270FlipNone); break;
            }
        }

        public static List<Attachment> In(Entry e) { return e.Attachments.Where(a => Attachments.IsPicture(Path.GetExtension(a.File).ToLowerInvariant())).ToList(); }

        /// <summary>Fido's thought about a picture he has just looked at.</summary>
        public static FidoNote Note(Attachment a)
        {
            return new FidoNote { When = DateText.ToMinute(DateTime.Now), Text = "I looked at your picture \"" + a.Name + "\". " + a.Seen };
        }

        public static string Said(IEnumerable<Attachment> pictures)
        {
            return string.Join(" ", pictures.Where(a => !string.IsNullOrEmpty(a.Seen)).Select(a => a.Name + ": " + a.Seen));
        }
    }

    public partial class MainForm
    {
        bool _looking;

        /// <summary>After saving: looks at any new pictures (when the picture brain is here), then lets Fido have his say.</summary>
        void LookThenThink(Entry entry)
        {
            var unseen = Pictures.In(entry).Where(a => string.IsNullOrEmpty(a.Seen)).ToList();
            if (unseen.Count == 0 || _looking || !Brain.Ready(Brain.Eyes.Id)) { Think(entry, false); return; }
            Look(unseen, false, () => { string said = Pictures.Said(unseen); if (said.Length > 0) SayThought("Fido looked at your " + (unseen.Count == 1 ? "picture" : "pictures") + ". " + said); Think(entry, false); });
        }

        /// <summary>Ctrl+Shift+P: says what's in the selected entry's pictures, looking first if Fido hasn't yet.</summary>
        void LookAtEntry()
        {
            var e = Selected;
            if (e == null) { Speech.Say("Select an entry first."); return; }
            var all = Pictures.In(e);
            if (all.Count == 0) { Speech.Say("This entry has no pictures."); return; }
            var unseen = all.Where(a => string.IsNullOrEmpty(a.Seen)).ToList();
            if (unseen.Count == 0) { SayThought(Pictures.Said(all)); return; }
            if (_looking) { Speech.Say("Fido is still looking at pictures."); return; }
            if (!ThoughtsUi.EnsureEyes(this)) return;
            Look(unseen, true, () => SayThought(Pictures.Said(all) + " It's in the entry, under Fido's thoughts. Control Shift F replies."));
        }

        /// <summary>Ctrl+Shift+D: attaches files to the selected entry straight away; Fido then looks at any pictures.</summary>
        void AddFilesToEntry()
        {
            var e = Selected;
            if (e == null) { Speech.Say("Select an entry first."); return; }
            if (Learn.IsFidos(e)) { Speech.Say("That's Fido's own entry, so files can't be attached to it."); return; }
            var files = Attachments.PickFiles(this);
            if (files == null) return;
            int added = 0;
            foreach (var f in files)
                try { e.Attachments.Add(Media.Add(_app.JournalFile, _password, f, Attachments.NameFor(f))); added++; }
                catch (Exception ex) { Ui.Problem(this, System.IO.Path.GetFileName(f) + " couldn't be attached: " + ex.Message); }
            if (added == 0) return;
            e.Changed = DateTime.Now;
            Save(); Refill(e);
            Sounds.Play(Sound.Saved);
            var unseen = Pictures.In(e).Where(a => string.IsNullOrEmpty(a.Seen)).ToList();
            bool look = unseen.Count > 0 && !_looking && Brain.Ready(Brain.Eyes.Id);
            Speech.Say(DateText.Count(added, "file", "files") + " attached." + (look ? " Fido is looking at the " + (unseen.Count == 1 ? "picture." : "pictures.") : unseen.Count > 0 ? " Control Shift P has Fido look at it." : ""), false);
            if (look) Look(unseen, false, () => { string said = Pictures.Said(unseen); if (said.Length > 0) SayThought(said + " It's in the entry, under Fido's thoughts."); else Speech.Say("Fido couldn't look at the " + (unseen.Count == 1 ? "picture." : "pictures."), false); });
        }

        /// <summary>Looks at every picture Fido hasn't seen yet, so searching can find them.</summary>
        void LookAtAll()
        {
            if (_looking) { Speech.Say("Fido is still looking at pictures."); return; }
            var unseen = _journal.Entries.SelectMany(Pictures.In).Where(a => string.IsNullOrEmpty(a.Seen)).ToList();
            if (unseen.Count == 0) { Speech.Say("There are no new pictures to look at."); return; }
            if (!ThoughtsUi.EnsureEyes(this)) return;
            if (!Ui.YesNo(this, "Fido has " + DateText.Count(unseen.Count, "picture", "pictures") + " to look at. This can take a while, and you can keep using Fido. Start?", true)) return;
            Look(unseen, true, () => Speech.Say("Fido has finished looking. Control F finds pictures by what's in them.", false));
        }

        void Look(List<Attachment> unseen, bool asked, Action done)
        {
            _looking = true;
            if (_learnCancel != null) try { _learnCancel.Cancel(); } catch { }
            if (asked) Speech.Say("Fido is looking. This can take a few minutes.", false);
            var journal = _journal; string file = _app.JournalFile, password = _password;
            new Thread(() =>
            {
                int failed = 0; string why = null;
                foreach (var a in unseen)
                {
                    if (IsDisposed || !ReferenceEquals(journal, _journal) || !_unlocked) break;
                    try
                    {
                        var seen = Brain.Look(Pictures.SmallJpeg(file, password, a), a.Name, CancellationToken.None);
                        var picture = a;
                        Invoke((Action)(() =>
                        {
                            if (!ReferenceEquals(journal, _journal) || !_unlocked) return;
                            picture.Seen = seen.Replace("\r", " ").Replace("\n", " ");
                            // What Fido saw goes into the conversation under the entry too, so it reads as one of his thoughts and he remembers it when you reply.
                            var owner = journal.Entries.FirstOrDefault(x => x.Attachments.Contains(picture));
                            if (owner != null) { owner.FidoNotes.Add(Pictures.Note(picture)); RefillLater(owner); }
                            Save();
                        }));
                    }
                    catch (ArgumentException) { failed++; why = "this kind of picture can't be opened (HEIC pictures, for one)."; }
                    catch (Exception ex) { failed += unseen.Count - unseen.IndexOf(a); why = ex.Message; break; }   // the brain itself failed: the rest would too
                }
                try
                {
                    BeginInvoke((Action)(() =>
                    {
                        _looking = false;
                        if (failed > 0 && asked) Speech.Say("Fido couldn't look at " + DateText.Count(failed, "picture", "pictures") + ": " + why, false);
                        if (ReferenceEquals(journal, _journal) && _unlocked && (failed < unseen.Count || !asked)) done();
                    }));
                }
                catch { _looking = false; }
            }) { IsBackground = true }.Start();
        }
    }
}
