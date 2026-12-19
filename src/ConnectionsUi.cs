// Fido - connecting Mastodon and Telegram, and bringing in what arrives.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Forms;

namespace Fido
{
    public static class MastodonUi
    {
        /// <summary>Connects: registers Fido with the server, opens the sign-in page in the browser, and takes the code it shows.</summary>
        public static bool Connect(IWin32Window owner, AppSettings app, string typedServer)
        {
            string server = Mastodon.Server(typedServer);
            if (server == null) { Ui.Problem(owner, "Type your Mastodon server, like mastodon.social, or your full address like @you@mastodon.social."); return false; }
            string clientId, clientSecret, page;
            try { page = Mastodon.Begin(server, out clientId, out clientSecret); }
            catch (Exception ex) { Ui.Problem(owner, "Fido couldn't reach " + server + ": " + ex.Message); return false; }
            try { Process.Start(new ProcessStartInfo(page) { UseShellExecute = true }); } catch { }
            string code;
            using (var d = new DialogForm("Connect to Mastodon"))
            {
                d.AddText("Fido opened " + server + " in your web browser. Sign in there if it asks, and choose Authorize. Fido can only read your bookmarks and favorites; it can't post or change anything. The page then shows a code: copy it, come back here, and paste it below.");
                var box = new TextBox();
                d.AddRow("&Code:", box);
                var again = new Button { Text = "&Open the page again" };
                d.AddRow("", again); again.AccessibleName = "Open the page again";
                again.Click += (s, e) => { try { Process.Start(new ProcessStartInfo(page) { UseShellExecute = true }); } catch { } };
                d.AddButton("Connect", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => { Ui.ForceForeground(d); box.Focus(); };
                if (d.ShowDialog(owner) != DialogResult.OK || box.Text.Trim().Length == 0) return false;
                code = box.Text.Trim();
            }
            try
            {
                string token = Mastodon.Finish(server, clientId, clientSecret, code);
                var me = Mastodon.Me(server, token);
                app.MastodonServer = server;
                app.MastodonToken = Secret.Protect(token);
                app.MastodonAccount = "@" + me.Acct + "@" + server;
                app.MastodonFirstDone = false;
                Storage.SaveAppSettings(app);
                Speech.Say("Connected to Mastodon as " + app.MastodonAccount + ".");
                return true;
            }
            catch (Exception ex) { Ui.Problem(owner, "That code didn't work: " + ex.Message + " Try connecting again."); return false; }
        }

        public static void Disconnect(AppSettings app)
        {
            app.MastodonToken = null; app.MastodonAccount = null; app.MastodonFirstDone = false;
            Storage.SaveAppSettings(app);
        }
    }

    /// <summary>Fetches bookmarks and favorites in the background, then adds the new ones as entries.</summary>
    public class MastodonSync
    {
        class Found { public MastodonStatus Status; public string Kind; public List<KeyValuePair<string, string>> Files = new List<KeyValuePair<string, string>>(); }

        public static bool Connected(AppSettings app) { return !string.IsNullOrEmpty(app.MastodonServer) && Secret.Unprotect(app.MastodonToken) != null; }

        bool _running;

        /// <summary>Checks for new posts. The first time, asks what to do with the ones already there.</summary>
        public void Run(MainForm form, AppSettings app, Journal journal, bool quiet)
        {
            if (_running || !Connected(app)) return;
            _running = true;
            string server = app.MastodonServer, token = Secret.Unprotect(app.MastodonToken);
            var known = new HashSet<string>(journal.ImportedIds);
            if (!quiet) Speech.Say("Checking Mastodon.");
            new Thread(() =>
            {
                var found = new List<Found>(); Exception failed = null;
                try
                {
                    if (!app.MastodonBookmarksOff) foreach (var st in Mastodon.All(server, token, "bookmarks")) found.Add(new Found { Status = st, Kind = "bookmarks" });
                    if (!app.MastodonFavoritesOff) foreach (var st in Mastodon.All(server, token, "favourites")) found.Add(new Found { Status = st, Kind = "favourites" });
                    found = found.Where(f => !known.Contains(Mastodon.Key(server, f.Status))).GroupBy(f => f.Status.Id).Select(g => g.First()).ToList();
                }
                catch (Exception ex) { failed = ex; }
                try { form.BeginInvoke((Action)(() => Arrived(form, app, journal, server, found, failed, quiet))); } catch { _running = false; }
            }) { IsBackground = true }.Start();
        }

        void Arrived(MainForm form, AppSettings app, Journal journal, string server, List<Found> found, Exception failed, bool quiet)
        {
            try
            {
                if (failed != null) { if (!quiet) Ui.Problem(form, "Fido couldn't check Mastodon: " + failed.Message); return; }
                if (!app.MastodonFirstDone)
                {
                    app.MastodonFirstDone = true;
                    int b = found.Count(f => f.Kind == "bookmarks"), fav = found.Count(f => f.Kind == "favourites");
                    if (found.Count > 0)
                    {
                        int c = Ui.Choose(form, "Mastodon", "Fido found " + DateText.Count(b, "bookmark", "bookmarks") + " and " + DateText.Count(fav, "favorite", "favorites") + " already on Mastodon. What should come into your journal?",
                            "All of them", "Only ones from a date I choose", "None of these; only new ones from now on");
                        if (c == 2 || c < 0) { foreach (var f in found) journal.ImportedIds.Add(Mastodon.Key(server, f.Status)); form.Save(); Storage.SaveAppSettings(app); Speech.Say("From now on, new bookmarks and favorites will come into your journal."); return; }
                        if (c == 1)
                        {
                            var day = AskDate(form);
                            if (day == null) { app.MastodonFirstDone = false; return; }
                            app.MastodonSince = day.Value;
                        }
                    }
                    Storage.SaveAppSettings(app);
                }
                var take = found.Where(f => Mastodon.When(f.Status) >= app.MastodonSince).OrderBy(f => Mastodon.When(f.Status)).ToList();
                if (take.Count == 0) { if (!quiet) Speech.Say("No new Mastodon posts."); return; }
                if (take.Count > 20) Speech.Say("Bringing in " + DateText.Count(take.Count, "post", "posts") + " from Mastodon. The pictures may take a moment.", false);
                Cursor.Current = Cursors.WaitCursor;
                int added = 0;
                foreach (var f in take)
                {
                    var e = Mastodon.ToEntry(f.Status, f.Kind);
                    if (journal.Entries.Any(x => x.Fingerprint == e.Fingerprint)) { journal.ImportedIds.Add(Mastodon.Key(server, f.Status)); continue; }
                    int n = 0;
                    foreach (var m in (f.Status.Media ?? new List<MastodonMedia>()).Where(x => x.Type == "image" && !string.IsNullOrEmpty(x.Url)))
                    {
                        try
                        {
                            string ext = Path.GetExtension(new Uri(m.Url).AbsolutePath);
                            if (string.IsNullOrEmpty(ext) || ext.Length > 5) ext = ".jpg";
                            string temp = Path.Combine(Path.GetTempPath(), "Fido " + Guid.NewGuid().ToString("N") + ext);
                            File.WriteAllBytes(temp, Net.Download(m.Url, 15 * 1024 * 1024));
                            e.Attachments.Add(Media.Add(form.JournalFile, form.Password, temp, "Picture" + (++n > 1 ? " " + n : "") + (string.IsNullOrWhiteSpace(m.Description) ? "" : ": " + m.Description.Trim())));
                            File.Delete(temp);
                        }
                        catch { }
                    }
                    journal.Entries.Add(e);
                    journal.ImportedIds.Add(Mastodon.Key(server, f.Status));
                    added++;
                }
                Cursor.Current = Cursors.Default;
                form.Save();
                form.RefillKeep();
                if (added > 0) { Sounds.Play(Sound.Saved); Speech.Say(DateText.Count(added, "post", "posts") + " from Mastodon added to your journal.", false); }
                else if (!quiet) Speech.Say("No new Mastodon posts.");
            }
            finally { _running = false; Cursor.Current = Cursors.Default; }
        }

        static DateTime? AskDate(IWin32Window owner)
        {
            using (var d = new DialogForm("From which date?"))
            {
                d.AddText("Bookmarks and favorites of posts from this date on will come in. Type a date like January 1, 2026.");
                var box = new TextBox();
                d.AddRow("&Date:", box);
                d.AddButton("OK", DialogResult.OK); d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => box.Focus();
                while (d.ShowDialog(owner) == DialogResult.OK)
                {
                    DateTime t;
                    if (DateText.TryDate(box.Text, DateTime.Today, out t)) return t.Date;
                    Ui.Problem(owner, "Fido couldn't read that date.");
                }
                return null;
            }
        }
    }

    public static class EmailUi
    {
        public static bool Connected(AppSettings app) { return !string.IsNullOrEmpty(app.EmailAddress) && Secret.Unprotect(app.EmailPassword) != null; }

        public static bool Connect(IWin32Window owner, AppSettings app)
        {
            using (var d = new DialogForm("Set up email"))
            {
                var steps = DialogForm.Reading(
                    "Fido reads mail sent to a Gmail address of its own, and turns mail from your addresses into entries. Mail from anyone else is never added.\n\n" +
                    "1. Make a new Gmail account just for Fido, or use one you don't use for anything else.\n" +
                    "2. In that Google account, turn on 2-Step Verification (Google requires it for the next step). It's under Security in the account's settings.\n" +
                    "3. Go to myaccount.google.com/apppasswords, signed in to that account. Type Fido as the app name and choose Create. Google shows a password of 16 letters: copy it.\n" +
                    "4. Fill in the fields below: the Gmail address, the 16-letter app password, and the address or addresses you'll send from (your own email).\n\n" +
                    "The app password is only for Fido. Fido keeps it locked to your Windows account, and you can remove it in your Google account any time. Voice memos attached to an email wait in the inbox for you to check.", 220);
                d.AddRow("&How to:", steps);
                var addr = new TextBox { Text = app.EmailAddress ?? "" };
                var pass = new TextBox { UseSystemPasswordChar = true };
                var from = new TextBox { Text = string.Join(", ", app.EmailFrom) };
                d.AddRow("Fido's &Gmail address:", addr);
                d.AddRow("&App password:", pass);
                d.AddRow("Accept mail &from (your addresses):", from);
                d.AddButton("Connect", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => steps.Focus();
                while (d.ShowDialog(owner) == DialogResult.OK)
                {
                    var allowed = Gmail.Addresses(from.Text);
                    string a = addr.Text.Trim(), p = Regex.Replace(pass.Text, @"\s", "");
                    if (!Regex.IsMatch(a, @"^[\w.+-]+@[\w.-]+\.\w+$")) { Ui.Problem(owner, "Type Fido's Gmail address."); continue; }
                    if (allowed.Count == 0) { Ui.Problem(owner, "Type at least one address you'll send from, so Fido knows which mail is yours."); continue; }
                    Cursor.Current = Cursors.WaitCursor;
                    try { using (var imap = new Imap(Gmail.Host, Gmail.Port)) { imap.Login(a, p); imap.Select("INBOX"); } }
                    catch (Exception ex) { Cursor.Current = Cursors.Default; Ui.Problem(owner, "Gmail didn't accept that: " + ex.Message + " Check the address and the app password."); continue; }
                    Cursor.Current = Cursors.Default;
                    app.EmailAddress = a; app.EmailPassword = Secret.Protect(p); app.EmailFrom = allowed;
                    Storage.SaveAppSettings(app);
                    Ui.Info(owner, "Connected to " + a + ". Mail from " + string.Join(", ", allowed) + " will come into your journal. Fido checks every half hour, and Control Shift E checks now.");
                    return true;
                }
                return false;
            }
        }

        public static void Disconnect(AppSettings app) { app.EmailAddress = null; app.EmailPassword = null; Storage.SaveAppSettings(app); }
    }

    /// <summary>Reads new mail in the background, then adds mail from the user's addresses as entries.</summary>
    public class EmailSync
    {
        class Got { public long Uid; public MailMessage Mail; }
        bool _running;

        public void Run(MainForm form, AppSettings app, Journal journal, bool quiet)
        {
            if (_running || !EmailUi.Connected(app)) return;
            _running = true;
            string address = app.EmailAddress, password = Secret.Unprotect(app.EmailPassword);
            if (!quiet) Speech.Say("Checking email.");
            new Thread(() =>
            {
                var got = new List<Got>(); Exception failed = null;
                try
                {
                    using (var imap = new Imap(Gmail.Host, Gmail.Port))
                    {
                        imap.Login(address, password);
                        imap.Select("INBOX");
                        foreach (var uid in imap.Unseen().Take(200)) got.Add(new Got { Uid = uid, Mail = Mime.Parse(imap.Fetch(uid)) });
                    }
                }
                catch (Exception ex) { failed = ex; }
                try { form.BeginInvoke((Action)(() => Arrived(form, app, journal, got, failed, quiet, address, password))); } catch { _running = false; }
            }) { IsBackground = true }.Start();
        }

        void Arrived(MainForm form, AppSettings app, Journal journal, List<Got> got, Exception failed, bool quiet, string address, string password)
        {
            try
            {
                if (failed != null) { if (!quiet) Ui.Problem(form, "Fido couldn't check email: " + failed.Message); return; }
                int entries = 0, toCheck = 0, skipped = 0;
                foreach (var g in got)
                {
                    var m = g.Mail;
                    string key = Gmail.Key(m);
                    if (!Gmail.Allowed(m, app.EmailFrom)) { skipped++; continue; }
                    if (journal.ImportedIds.Contains(key)) continue;
                    var e = new Entry { When = m.Date, Text = Gmail.EntryText(m), Source = "email", Tags = new List<string> { "Email" } };
                    bool hasAudio = false; int pics = 0;
                    foreach (var a in m.Attachments)
                    {
                        try
                        {
                            string ext = Path.GetExtension(a.FileName ?? "");
                            if (string.IsNullOrEmpty(ext)) ext = Mime.Extension(a.ContentType);
                            string temp = Path.Combine(Path.GetTempPath(), "Fido " + Guid.NewGuid().ToString("N") + ext);
                            File.WriteAllBytes(temp, a.Data);
                            bool audio = Mime.IsAudio(a);
                            e.Attachments.Add(Media.Add(form.JournalFile, form.Password, temp, audio ? (a.FileName ?? "Voice memo") : "Picture" + (++pics > 1 ? " " + pics : "")));
                            File.Delete(temp);
                            hasAudio |= audio;
                        }
                        catch { }
                    }
                    e.Fingerprint = Fingerprint.Of(e.When, e.Text);
                    if (e.Text.Length == 0 && e.Attachments.Count == 0) { journal.ImportedIds.Add(key); continue; }
                    if (hasAudio) { journal.Inbox.Add(e); toCheck++; } else { journal.Entries.Add(e); entries++; }
                    journal.ImportedIds.Add(key);
                }
                if (entries + toCheck > 0) { form.Save(); form.RefillKeep(); }
                // Mark what was read as read on Gmail, in the background.
                var uids = got.Select(g => g.Uid).ToList();
                if (uids.Count > 0)
                    new Thread(() => { try { using (var imap = new Imap(Gmail.Host, Gmail.Port)) { imap.Login(address, password); imap.Select("INBOX"); foreach (var u in uids) imap.MarkRead(u); } } catch { } }) { IsBackground = true }.Start();
                var words = new List<string>();
                if (entries > 0) words.Add(DateText.Count(entries, "entry", "entries") + " from email added");
                if (toCheck > 0) words.Add(DateText.Count(toCheck, "email with a voice memo is", "emails with voice memos are") + " waiting in the inbox, Control Shift I");
                if (skipped > 0 && !quiet) words.Add(DateText.Count(skipped, "email", "emails") + " from other addresses skipped");
                if (words.Count > 0) { if (entries + toCheck > 0) Sounds.Play(Sound.Saved); Speech.Say(string.Join(". ", words) + ".", false); }
                else if (!quiet) Speech.Say("No new email.");
            }
            finally { _running = false; }
        }
    }

    public static class TelegramUi
    {
        public static bool Connected(AppSettings app) { return Secret.Unprotect(app.TelegramToken) != null; }

        /// <summary>Walks through making Fido's own bot with BotFather, and takes its token.</summary>
        public static bool Connect(IWin32Window owner, AppSettings app)
        {
            using (var d = new DialogForm("Set up Telegram"))
            {
                var steps = DialogForm.Reading(
                    "Fido needs its own Telegram bot, separate from any other bot you have, because only one program can listen to a bot at a time. Making one takes a minute:\n\n" +
                    "1. In Telegram, open a chat with BotFather (its user name is @BotFather).\n" +
                    "2. Send it: /newbot\n" +
                    "3. It asks for a name. Send something like: Fido journal\n" +
                    "4. It asks for a user name, which must end in bot. Send something like: MyFidoJournalBot (it has to be one nobody has used).\n" +
                    "5. BotFather answers with a token: a long line of numbers and letters with a colon in it. Copy that whole line and paste it below.\n\n" +
                    "Keep the token private: anyone with it could use the bot. Fido keeps it locked to your Windows account. After connecting, send your bot any message from your phone, and Fido will ask whether it's you. Only you will be able to send to your journal.", 220);
                d.AddRow("&How to:", steps);
                var token = new TextBox { UseSystemPasswordChar = true };
                d.AddRow("Bot &token:", token);
                d.AddButton("Connect", DialogResult.OK);
                d.AddButton("Cancel", DialogResult.Cancel);
                d.Shown += (s, e) => steps.Focus();
                while (d.ShowDialog(owner) == DialogResult.OK)
                {
                    string t = token.Text.Trim();
                    try
                    {
                        var me = Telegram.Me(t);
                        app.TelegramToken = Secret.Protect(t);
                        app.TelegramBotName = "@" + me.Username;
                        app.TelegramOwnerId = 0; app.TelegramChatId = 0; app.TelegramOwnerName = null;
                        Storage.SaveAppSettings(app);
                        Ui.Info(owner, "Connected to your bot, " + app.TelegramBotName + ". Now send it any message from your phone, like hello. Fido will ask whether it's you.");
                        return true;
                    }
                    catch (Exception ex) { Ui.Problem(owner, "That token didn't work: " + ex.Message + " Check that you copied the whole line."); }
                }
                return false;
            }
        }

        public static void Disconnect(AppSettings app)
        {
            app.TelegramToken = null; app.TelegramBotName = null; app.TelegramOwnerId = 0; app.TelegramChatId = 0; app.TelegramOwnerName = null;
            Storage.SaveAppSettings(app);
        }
    }

    /// <summary>
    /// Listens to Fido's Telegram bot in the background, also while the journal is locked. What arrives is kept,
    /// locked to the Windows account, until the journal is open.
    /// </summary>
    public class TelegramListener
    {
        readonly AppSettings _app; readonly MainForm _form;
        Thread _thread; volatile bool _stop;
        public static readonly object QueueLock = new object();
        bool _toldConflict;

        public TelegramListener(AppSettings app, MainForm form) { _app = app; _form = form; }

        public void Start()
        {
            if (_thread != null || !TelegramUi.Connected(_app)) return;
            _stop = false;
            _thread = new Thread(Loop) { IsBackground = true };
            _thread.Start();
        }

        public void Stop() { _stop = true; _thread = null; }

        public void Restart() { Stop(); Thread.Sleep(50); Start(); }

        void Loop()
        {
            while (!_stop)
            {
                string token = Secret.Unprotect(_app.TelegramToken);
                if (token == null) return;
                try
                {
                    long offset; lock (QueueLock) offset = Telegram.LoadQueue().Offset;
                    var updates = Telegram.Updates(token, offset, 50);
                    foreach (var u in updates)
                    {
                        if (_stop) return;
                        Handle(token, u);
                        lock (QueueLock) { var q = Telegram.LoadQueue(); q.Offset = u.UpdateId + 1; Telegram.SaveQueue(q); }
                    }
                }
                catch (WebException ex) when (ex.Response is HttpWebResponse && (int)((HttpWebResponse)ex.Response).StatusCode == 409)
                {
                    if (!_toldConflict) { _toldConflict = true; Ui_Say("Another program is reading Fido's Telegram bot, so Fido can't. Use a bot just for Fido."); }
                    Sleep(60);
                }
                catch { Sleep(30); }
            }
        }

        void Sleep(int seconds) { for (int i = 0; i < seconds * 4 && !_stop; i++) Thread.Sleep(250); }

        void Ui_Say(string words) { try { _form.BeginInvoke((Action)(() => Speech.Say(words, false))); } catch { } }

        void Handle(string token, TgUpdate u)
        {
            var m = u.Message;
            if (m == null || m.From == null || m.Chat == null || m.Chat.Type != "private" || m.From.IsBot) return;
            if (_app.TelegramOwnerId == 0)
            {
                // The first person to write: ask on the computer whether it's the journal's owner.
                bool yes = false;
                string who = (m.From.FirstName ?? "") + (string.IsNullOrEmpty(m.From.Username) ? "" : " (@" + m.From.Username + ")");
                var done = new ManualResetEvent(false);
                try
                {
                    _form.BeginInvoke((Action)(() =>
                    {
                        try { yes = Ui.YesNo(_form.Visible ? _form : null, "A Telegram message came to Fido's bot from " + who.Trim() + ". Is that you? Only you will be able to send things to your journal.", false); }
                        finally { done.Set(); }
                    }));
                }
                catch { return; }
                done.WaitOne();
                if (!yes) { try { Telegram.Send(token, m.Chat.Id, "This journal is private."); } catch { } return; }
                _app.TelegramOwnerId = m.From.Id; _app.TelegramChatId = m.Chat.Id; _app.TelegramOwnerName = who.Trim();
                try { _form.BeginInvoke((Action)(() => Storage.SaveAppSettings(_app))); } catch { }
                try { Telegram.Send(token, m.Chat.Id, "Hi! Anything you send me now goes into your Fido journal: words, pictures, and voice messages (those wait for you to check them). Fido can also send your reminders here."); } catch { }
                if ((m.Text ?? "").StartsWith("/start")) return;
            }
            if (m.From.Id != _app.TelegramOwnerId) { try { Telegram.Send(token, m.Chat.Id, "This journal is private."); } catch { } return; }
            var inc = Telegram.FromMessage(m);
            if (inc == null) return;
            if (inc.File != null)
            {
                try { inc.File = Telegram.KeepFile(Telegram.DownloadFile(token, inc.File), inc.Extension); }
                catch { try { Telegram.Send(token, m.Chat.Id, "Fido couldn't get that file from Telegram. Try sending it again."); } catch { } return; }
            }
            lock (QueueLock) { var q = Telegram.LoadQueue(); q.Items.Add(inc); Telegram.SaveQueue(q); }
            try { Telegram.Send(token, m.Chat.Id, inc.Kind == "voice" ? "Got it. It's waiting in Fido's inbox for you to check the words." : "Got it. ✓"); } catch { }
            try { _form.BeginInvoke((Action)_form.TakeIncoming); } catch { }
        }

        /// <summary>Sends a reminder to the owner's phone too, if that's turned on.</summary>
        public static void SendReminder(AppSettings app, string words)
        {
            if (app.TelegramRemindersOff || app.TelegramChatId == 0) return;
            string token = Secret.Unprotect(app.TelegramToken);
            if (token == null) return;
            new Thread(() => { try { Telegram.Send(token, app.TelegramChatId, "⏰ " + words); } catch { } }) { IsBackground = true }.Start();
        }
    }

    /// <summary>Voice messages waiting to be checked. Enter opens one; it's turned into words, and saved when you choose.</summary>
    public class InboxWindow : DialogForm
    {
        readonly Journal _j;
        readonly ListBox _list = new ListBox { Size = new Size(TextWidth + 120, 220), IntegralHeight = false };
        public Entry Open;

        public InboxWindow(Journal j) : base("Inbox: to check")
        {
            _j = j;
            AddRow("&Waiting to be checked:", _list);
            var open = AddButton("&Open", DialogResult.None);
            var del = AddButton("&Delete", DialogResult.None);
            AddButton("Close", DialogResult.Cancel);
            open.Click += (s, e) => Choose();
            del.Click += (s, e) => Delete();
            _list.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { Choose(); e.Handled = e.SuppressKeyPress = true; } else if (e.KeyCode == Keys.Delete) { Delete(); e.Handled = true; } };
            Fill();
            Shown += (s, e) => { _list.Focus(); Speech.Say(_j.Inbox.Count == 0 ? "Nothing to check." : DateText.Count(_j.Inbox.Count, "item", "items") + " to check.", false); };
        }

        void Fill()
        {
            _list.Items.Clear();
            foreach (var e in _j.Inbox) _list.Items.Add(DateText.DateAndTime(e.When) + ". " + (e.Attachments.Count > 0 ? e.Attachments[0].Name : "Message") + (string.IsNullOrWhiteSpace(e.Text) ? "" : ". " + e.Text));
            if (_j.Inbox.Count == 0) _list.Items.Add("Nothing to check");
            _list.SelectedIndex = 0;
        }

        void Choose()
        {
            int i = _list.SelectedIndex;
            if (i < 0 || i >= _j.Inbox.Count) return;
            Open = _j.Inbox[i];
            DialogResult = DialogResult.OK;
        }

        void Delete()
        {
            int i = _list.SelectedIndex;
            if (i < 0 || i >= _j.Inbox.Count) return;
            if (!Ui.YesNo(this, "Delete this voice message without saving it?", false)) return;
            _j.Inbox.RemoveAt(i);
            Fill();
            Speech.Say("Deleted.");
            DeletedAny = true;
        }

        public bool DeletedAny;
    }
}
