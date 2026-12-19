// Fido - recordings and audio files kept with entries.
// They live in a folder beside the journal ("My Journal Media"). When the journal has a password, they're locked
// with it too, so nobody can listen to them without the password.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Fido
{
    public static class Media
    {
        public static string Folder(string journalFile)
        {
            string full = Path.GetFullPath(journalFile);
            return Path.Combine(Path.GetDirectoryName(full), Path.GetFileNameWithoutExtension(full) + " Media");
        }

        /// <summary>Copies a file into the media folder (locked if there's a password) and returns its attachment.</summary>
        public static Attachment Add(string journalFile, string password, string source, string name)
        {
            string folder = Folder(journalFile);
            Directory.CreateDirectory(folder);
            var a = new Attachment { Name = name, Locked = !string.IsNullOrEmpty(password) };
            a.File = a.Id + Path.GetExtension(source).ToLowerInvariant();
            File.WriteAllBytes(Path.Combine(folder, a.File), Storage.LockBytes(File.ReadAllBytes(source), password));
            return a;
        }

        /// <summary>The attachment as a plain file that can be played: unlocked into a temporary file if needed.</summary>
        public static string Playable(string journalFile, string password, Attachment a, out bool temporary)
        {
            string path = Path.Combine(Folder(journalFile), a.File);
            temporary = false;
            if (!File.Exists(path)) throw new FileNotFoundException("The recording is missing from " + Folder(journalFile) + ".");
            var bytes = File.ReadAllBytes(path);
            if (!Storage.IsLockedBytes(bytes)) return path;
            string temp = Path.Combine(Path.GetTempPath(), "Fido " + Guid.NewGuid().ToString("N") + Path.GetExtension(a.File));
            File.WriteAllBytes(temp, Storage.UnlockBytes(bytes, password));
            temporary = true;
            return temp;
        }

        public static void Delete(string journalFile, Attachment a)
        {
            try { File.Delete(Path.Combine(Folder(journalFile), a.File)); } catch { }
        }

        /// <summary>After the password changes: locks every attachment with the new one (or unlocks them all for none).</summary>
        public static int Relock(string journalFile, Journal j, string oldPassword, string newPassword)
        {
            int n = 0;
            foreach (var a in j.Entries.SelectMany(e => e.Attachments))
            {
                string path = Path.Combine(Folder(journalFile), a.File);
                if (!File.Exists(path)) continue;
                var plain = Storage.UnlockBytes(File.ReadAllBytes(path), oldPassword);
                string temp = path + ".saving";
                File.WriteAllBytes(temp, Storage.LockBytes(plain, newPassword));
                File.Delete(path); File.Move(temp, path);
                a.Locked = !string.IsNullOrEmpty(newPassword);
                n++;
            }
            return n;
        }

        /// <summary>Attachments whose file is gone, so the user hears about it instead of finding out later.</summary>
        public static List<Attachment> Missing(string journalFile, Journal j)
        {
            string folder = Folder(journalFile);
            return j.Entries.SelectMany(e => e.Attachments).Where(a => !File.Exists(Path.Combine(folder, a.File))).ToList();
        }
    }
}
