// Fido - files: the journal, its backups, and Fido's own settings.
// The journal is JSON. With a password, it's locked with AES-256 (key made from the password with PBKDF2),
// and checked with HMAC-SHA256 so a damaged or tampered file is noticed instead of read wrongly.
// Saving writes a temporary file first and then swaps it in, so a power cut never leaves a half-written journal.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.Serialization;
using System.Runtime.Serialization.Json;
using System.Security.Cryptography;
using System.Text;

namespace Fido
{
    public class JournalFileException : Exception { public JournalFileException(string m) : base(m) { } }

    [DataContract]
    public class AppSettings
    {
        [DataMember(Order = 1)] public bool FirstRunDone;
        /// <summary>The journal file. Empty until first run picks a place.</summary>
        [DataMember(Order = 2)] public string JournalFile;
        /// <summary>Take filler words (um, uh) out of recordings and transcribed files. On by default.</summary>
        [DataMember(Order = 3)] public bool KeepFillers;
        /// <summary>The filler words to take out. Empty means Fido's own list.</summary>
        [DataMember(Order = 4)] public List<string> FillerWords = new List<string>();
        /// <summary>Time given to imported entries that have none, in minutes after midnight (720 = 12:00 PM).</summary>
        [DataMember(Order = 5)] public int DefaultImportMinutes = 720;
        [DataMember(Order = 6)] public bool BackupsOff;
        /// <summary>A second place for backups (an external drive or a synced folder). Empty: beside the journal.</summary>
        [DataMember(Order = 7)] public string BackupFolder;
        [DataMember(Order = 8)] public int BackupsKept = 20;
        [DataMember(Order = 9)] public bool CheckUpdatesAtStart = true;
        [DataMember(Order = 10)] public string SkippedVersion;
        [DataMember(Order = 11)] public string UpdateFeedUrl;
        [DataMember(Order = 12)] public string LastVersion;
        [DataMember(Order = 13)] public string LastImportFolder;
        [DataMember(Order = 14)] public DateTime LastBackup;
        /// <summary>Don't look for music playing when a new entry opens (looking is on by default).</summary>
        [DataMember(Order = 15)] public bool MusicAutoOff;
        /// <summary>Delete the recording after the words are saved (recordings are kept by default).</summary>
        [DataMember(Order = 16)] public bool DiscardRecordings;
        /// <summary>The speech model: "base.en" (faster) or "small.en" (more accurate).</summary>
        [DataMember(Order = 17)] public string SpeechModel = "base.en";
        // Reminders.
        [DataMember(Order = 18)] public int MorningMinutes = 480;       // 8:00 AM
        [DataMember(Order = 19)] public int NagMinutes = 5;             // repeat an unanswered reminder this often
        [DataMember(Order = 20)] public string ReminderSound;           // empty: Fido's choice from Windows' sounds
        [DataMember(Order = 21)] public bool CloseToTrayOff;            // closing the window keeps Fido running, unless this is set
        [DataMember(Order = 22)] public bool StartWithWindowsAsked;
        [DataMember(Order = 23)] public bool TrayOpensWithoutPassword;  // the password is asked again when opened from the tray, unless set
        [DataMember(Order = 24)] public bool TrayExplained;
        [DataMember(Order = 25)] public bool EventsFromEntriesOff;
        [DataMember(Order = 26)] public bool SoundsOff;
        /// <summary>How Fido should say some words, like "Shivawn" for the name Siobhan: "written=spoken".</summary>
        [DataMember(Order = 27)] public List<string> SayAs = new List<string>();
        /// <summary>The town for the weather. Empty: no weather.</summary>
        [DataMember(Order = 28)] public string WeatherPlace;
        [DataMember(Order = 29)] public double WeatherLatitude;
        [DataMember(Order = 30)] public double WeatherLongitude;
        [DataMember(Order = 31)] public bool Celsius;
        /// <summary>Add the weather to every new entry. Off: only when asked (Alt+N).</summary>
        [DataMember(Order = 32)] public bool WeatherAuto;
        [DataMember(Order = 33)] public List<string> RecentEmoji = new List<string>();
        // Mastodon.
        [DataMember(Order = 34)] public string MastodonServer;
        [DataMember(Order = 35)] public string MastodonToken;          // locked to this Windows account
        [DataMember(Order = 36)] public string MastodonAccount;
        [DataMember(Order = 37)] public bool MastodonBookmarksOff;
        [DataMember(Order = 38)] public bool MastodonFavoritesOff;
        /// <summary>Posts from before this date aren't brought in (the user chose "only new ones").</summary>
        [DataMember(Order = 39)] public DateTime MastodonSince;
        [DataMember(Order = 40)] public bool MastodonFirstDone;
        // Telegram.
        [DataMember(Order = 41)] public string TelegramToken;          // locked to this Windows account
        [DataMember(Order = 42)] public string TelegramBotName;
        [DataMember(Order = 43)] public long TelegramOwnerId;
        [DataMember(Order = 44)] public long TelegramChatId;
        [DataMember(Order = 45)] public string TelegramOwnerName;
        [DataMember(Order = 46)] public bool TelegramRemindersOff;
        // Email (Gmail).
        [DataMember(Order = 47)] public string EmailAddress;
        [DataMember(Order = 48)] public string EmailPassword;          // locked to this Windows account
        [DataMember(Order = 49)] public List<string> EmailFrom = new List<string>();
        // Fido's thoughts.
        [DataMember(Order = 50)] public string BrainModel = "auto";
        /// <summary>Set once Automatic has been chosen for someone updating from before it existed.</summary>
        [DataMember(Order = 95)] public bool AutoBrainSet = true;
        /// <summary>What Fido calls the user.</summary>
        [DataMember(Order = 96)] public string YourName = "";
        [DataMember(Order = 51)] public bool ThoughtsOfferOff;
        [DataMember(Order = 52)] public bool LookUpOff;
        [DataMember(Order = 53)] public string FidoVoiceName;
        [DataMember(Order = 54)] public bool OpinionNoticeShown;
        /// <summary>The user said no to moving older entries written to Fido into the thread under Fido's entry.</summary>
        [DataMember(Order = 55)] public bool RepliesFoldDeclined;
        [DataMember(Order = 56)] public List<string> SearchSites = new List<string>();

        public IEnumerable<string> Fillers() { return FillerWords != null && FillerWords.Count > 0 ? (IEnumerable<string>)FillerWords : Fido.Fillers.Default; }
        public TimeSpan DefaultImportTime() { return TimeSpan.FromMinutes(Math.Max(0, Math.Min(1439, DefaultImportMinutes))); }
    }

    public static class Storage
    {
        static readonly byte[] LockedMark = Encoding.ASCII.GetBytes("FIDOLOCK1");
        const int Iterations = 200000;

        public static string AppFolder
        {
            get { var f = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Fido"); Directory.CreateDirectory(f); return f; }
        }

        public static string DefaultJournalFile
        {
            get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "Fido", "My Journal.fido"); }
        }

        public static string ToJson<T>(T value)
        {
            var ser = new DataContractJsonSerializer(typeof(T), new DataContractJsonSerializerSettings { DateTimeFormat = new DateTimeFormat("yyyy-MM-dd'T'HH:mm:ss") });
            using (var ms = new MemoryStream())
            {
                using (var w = JsonReaderWriterFactory.CreateJsonWriter(ms, Encoding.UTF8, false, true, "  ")) ser.WriteObject(w, value);
                return Encoding.UTF8.GetString(ms.ToArray());
            }
        }

        public static T FromJson<T>(string json)
        {
            var ser = new DataContractJsonSerializer(typeof(T), new DataContractJsonSerializerSettings { DateTimeFormat = new DateTimeFormat("yyyy-MM-dd'T'HH:mm:ss") });
            using (var ms = new MemoryStream(Encoding.UTF8.GetBytes(json))) return (T)ser.ReadObject(ms);
        }

        // ---- the journal ----

        public static bool IsLocked(string file)
        {
            if (!File.Exists(file)) return false;
            var head = new byte[LockedMark.Length];
            using (var f = File.OpenRead(file)) { if (f.Read(head, 0, head.Length) < head.Length) return false; }
            return head.SequenceEqual(LockedMark);
        }

        public static byte[] Encode(Journal j, string password)
        {
            var plain = Encoding.UTF8.GetBytes(ToJson(j));
            return string.IsNullOrEmpty(password) ? plain : Lock(plain, password);
        }

        public static Journal Decode(byte[] data, string password)
        {
            byte[] plain = data;
            if (data.Length >= LockedMark.Length && data.Take(LockedMark.Length).SequenceEqual(LockedMark))
            {
                if (string.IsNullOrEmpty(password)) throw new PasswordNeededException();
                plain = Unlock(data, password);
            }
            try
            {
                var j = FromJson<Journal>(Encoding.UTF8.GetString(plain).TrimStart('\uFEFF'));
                if (j.Version > Journal.FileVersion) throw new JournalFileException("This journal was saved by a newer Fido. Update Fido to open it.");
                if (j.Entries == null) j.Entries = new List<Entry>();
                if (j.Quotes == null) j.Quotes = new List<Quote>();
                if (j.ExtraFeelings == null) j.ExtraFeelings = new List<string>();
                if (j.ExtraDoings == null) j.ExtraDoings = new List<string>();
                if (j.Dictionary == null) j.Dictionary = new List<string>();
                if (j.ImportedIds == null) j.ImportedIds = new List<string>();
                if (j.Inbox == null) j.Inbox = new List<Entry>();
                if (j.Learning != null) j.Learning.Tidy();
                foreach (var e in j.Inbox) { if (e.Attachments == null) e.Attachments = new List<Attachment>(); if (e.Tags == null) e.Tags = new List<string>(); if (e.QuoteIds == null) e.QuoteIds = new List<string>(); }
                foreach (var e in j.Entries)
                {
                    if (e.Attachments == null) e.Attachments = new List<Attachment>();
                    if (e.FidoNotes == null) e.FidoNotes = new List<FidoNote>();
                    if (e.Tags == null) e.Tags = new List<string>();
                    if (e.QuoteIds == null) e.QuoteIds = new List<string>();
                    if (string.IsNullOrEmpty(e.Fingerprint)) e.Fingerprint = Fingerprint.Of(e.When, e.Text);
                }
                return j;
            }
            catch (SerializationException) { throw new JournalFileException("The journal file couldn't be read. It may be damaged; a backup can be opened instead."); }
        }

        /// <summary>Locks any bytes (a recording) the same way as the journal. Without a password, they're returned as they are.</summary>
        public static byte[] LockBytes(byte[] plain, string password) { return string.IsNullOrEmpty(password) ? plain : Lock(plain, password); }

        public static bool IsLockedBytes(byte[] data) { return data.Length >= LockedMark.Length && data.Take(LockedMark.Length).SequenceEqual(LockedMark); }

        public static byte[] UnlockBytes(byte[] data, string password)
        {
            if (!IsLockedBytes(data)) return data;
            if (string.IsNullOrEmpty(password)) throw new PasswordNeededException();
            return Unlock(data, password);
        }

        public static Journal Load(string file, string password)
        {
            return Decode(File.ReadAllBytes(file), password);
        }

        /// <summary>Saves through a temporary file, so the journal is never left half written.</summary>
        public static void Save(Journal j, string file, string password)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(file)));
            var data = Encode(j, password);
            string temp = file + ".saving";
            File.WriteAllBytes(temp, data);
            SwapIn(temp, file);
        }

        // Making the keys from the password is slow on purpose (it makes guessing passwords slow), so the keys are
        // kept for this session and the same salt is reused while the password stays the same. Every save still
        // gets a fresh random IV.
        static string _cachedPassword; static byte[] _cachedSalt, _cachedAes, _cachedMac;

        /// <summary>Puts the newly written file in place of the old one. Some drives and synced folders refuse
        /// File.Replace, so then the old file is kept aside until the new one is in place.</summary>
        static void SwapIn(string temp, string file)
        {
            if (!File.Exists(file)) { File.Move(temp, file); return; }
            try { File.Replace(temp, file, null); }
            catch (Exception ex) when (ex is IOException || ex is PlatformNotSupportedException || ex is UnauthorizedAccessException)
            {
                string old = file + ".old";
                if (File.Exists(old)) File.Delete(old);
                File.Move(file, old);
                File.Move(temp, file);
                File.Delete(old);
            }
        }

        static void Keys(string password, byte[] salt, out byte[] aesKey, out byte[] macKey)
        {
            if (_cachedPassword == password && _cachedSalt != null && _cachedSalt.SequenceEqual(salt)) { aesKey = _cachedAes; macKey = _cachedMac; return; }
            using (var kdf = new Rfc2898DeriveBytes(password, salt, Iterations, HashAlgorithmName.SHA256))
            {
                var both = kdf.GetBytes(64);
                aesKey = both.Take(32).ToArray();
                macKey = both.Skip(32).ToArray();
            }
            _cachedPassword = password; _cachedSalt = (byte[])salt.Clone(); _cachedAes = aesKey; _cachedMac = macKey;
        }

        // Layout: FIDOLOCK1 | salt (16) | iv (16) | cipher text | HMAC (32) over everything before it.
        static byte[] Lock(byte[] plain, string password)
        {
            var salt = new byte[16]; var iv = new byte[16];
            using (var rng = RandomNumberGenerator.Create())
            {
                if (_cachedPassword == password && _cachedSalt != null) salt = (byte[])_cachedSalt.Clone(); else rng.GetBytes(salt);
                rng.GetBytes(iv);
            }
            byte[] key, mac;
            Keys(password, salt, out key, out mac);
            byte[] cipher;
            using (var aes = Aes.Create())
            {
                aes.Key = key; aes.IV = iv; aes.Mode = CipherMode.CBC; aes.Padding = PaddingMode.PKCS7;
                using (var enc = aes.CreateEncryptor()) cipher = enc.TransformFinalBlock(plain, 0, plain.Length);
            }
            var body = LockedMark.Concat(salt).Concat(iv).Concat(cipher).ToArray();
            using (var h = new HMACSHA256(mac)) return body.Concat(h.ComputeHash(body)).ToArray();
        }

        static byte[] Unlock(byte[] data, string password)
        {
            int head = LockedMark.Length;
            if (data.Length < head + 32 + 16 + 32) throw new JournalFileException("The journal file is damaged.");
            var salt = data.Skip(head).Take(16).ToArray();
            var iv = data.Skip(head + 16).Take(16).ToArray();
            byte[] key, mac;
            Keys(password, salt, out key, out mac);
            var body = data.Take(data.Length - 32).ToArray();
            var tag = data.Skip(data.Length - 32).ToArray();
            using (var h = new HMACSHA256(mac))
            {
                var expect = h.ComputeHash(body);
                int diff = 0;
                for (int i = 0; i < 32; i++) diff |= expect[i] ^ tag[i];
                if (diff != 0) throw new WrongPasswordException();
            }
            using (var aes = Aes.Create())
            {
                aes.Key = key; aes.IV = iv; aes.Mode = CipherMode.CBC; aes.Padding = PaddingMode.PKCS7;
                using (var dec = aes.CreateDecryptor()) return dec.TransformFinalBlock(body, head + 32, body.Length - head - 32);
            }
        }

        // ---- backups ----

        public static string BackupFolderFor(AppSettings app, string journalFile)
        {
            if (!string.IsNullOrWhiteSpace(app.BackupFolder)) return app.BackupFolder;
            return Path.Combine(Path.GetDirectoryName(Path.GetFullPath(journalFile)), "Backups");
        }

        /// <summary>Copies the journal (still locked, if it has a password) into the backup folder, keeping the newest few.</summary>
        public static string Backup(AppSettings app, string journalFile)
        {
            if (!File.Exists(journalFile)) return null;
            string folder = BackupFolderFor(app, journalFile);
            Directory.CreateDirectory(folder);
            string name = Path.GetFileNameWithoutExtension(journalFile);
            string target = Path.Combine(folder, name + " " + DateTime.Now.ToString("yyyy-MM-dd HH-mm-ss") + Path.GetExtension(journalFile));
            File.Copy(journalFile, target, true);
            var old = Directory.GetFiles(folder, name + " ????-??-?? ??-??-??" + Path.GetExtension(journalFile)).OrderByDescending(f => f).Skip(Math.Max(1, app.BackupsKept)).ToList();
            foreach (var f in old) { try { File.Delete(f); } catch { } }
            app.LastBackup = DateTime.Now;
            return target;
        }

        // ---- settings ----

        static string SettingsFile { get { return Path.Combine(AppFolder, "settings.json"); } }

        public static AppSettings LoadAppSettings()
        {
            try
            {
                if (File.Exists(SettingsFile))
                {
                    var s = FromJson<AppSettings>(File.ReadAllText(SettingsFile, Encoding.UTF8));
                    if (s.FillerWords == null) s.FillerWords = new List<string>();
                    if (s.SayAs == null) s.SayAs = new List<string>();
                    if (s.SearchSites == null) s.SearchSites = new List<string>();
                    if (s.RecentEmoji == null) s.RecentEmoji = new List<string>();
                    if (s.EmailFrom == null) s.EmailFrom = new List<string>();
                    if (string.IsNullOrEmpty(s.BrainModel) || !s.AutoBrainSet) { s.BrainModel = "auto"; s.AutoBrainSet = true; }
                    if (string.IsNullOrEmpty(s.SpeechModel)) s.SpeechModel = "base.en";
                    if (s.MorningMinutes <= 0) s.MorningMinutes = 480;
                    if (s.NagMinutes <= 0) s.NagMinutes = 5;
                    return s;
                }
            }
            catch { }
            return new AppSettings();
        }

        public static void SaveAppSettings(AppSettings s)
        {
            try
            {
                string temp = SettingsFile + ".saving";
                File.WriteAllText(temp, ToJson(s), Encoding.UTF8);
                SwapIn(temp, SettingsFile);
            }
            catch { }
        }
    }
}
