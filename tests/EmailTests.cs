using System; using System.IO; using System.Linq; using System.Text; using System.Collections.Generic; using System.Net; using System.Net.Sockets; using System.Threading; using Fido;
static class EmailTests {
  static int fails = 0;
  static void Check(bool ok, string what){ Console.WriteLine((ok?"PASS ":"FAIL ")+what); if(!ok) fails++; }
  static byte[] B(string s){ return Encoding.UTF8.GetBytes(s.Replace("\n","\r\n")); }
  public static int Run(){
    var plain = Mime.Parse(B("From: Sam Smith <Sam@Example.com>\nTo: fido@gmail.com\nSubject: Entry\nDate: Sat, 19 Dec 2026 14:05:33 -0500\nMessage-ID: <abc@mail>\n\nWalked the dog in the snow.\n\nSent from my iPhone\n"));
    Check(plain.FromAddress == "sam@example.com" && plain.Subject == "Entry" && plain.MessageId == "<abc@mail>", "plain email headers");
    Check(plain.Date == new DateTimeOffset(2026,12,19,14,5,0,TimeSpan.FromHours(-5)).LocalDateTime, "date read with its time zone, to the minute: " + plain.Date);
    Check(plain.Body == "Walked the dog in the snow.", "phone signature dropped: [" + plain.Body + "]");
    Check(Gmail.EntryText(plain) == "Walked the dog in the snow.", "a subject of just Entry isn't repeated");
    var alt = Mime.Parse(B("From: =?UTF-8?B?U8OpYm4=?= <s@x.com>\nSubject: =?utf-8?Q?Caf=C3=A9_day?=\nDate: Fri, 18 Dec 2026 09:00:00 +0000\nMIME-Version: 1.0\nContent-Type: multipart/alternative; boundary=\"XYZ\"\n\n--XYZ\nContent-Type: text/plain; charset=\"utf-8\"\nContent-Transfer-Encoding: quoted-printable\n\nWe had caf=C3=A9 au lait. It was a long, long line that goes on and on and =\nkeeps going.\n\nOn Fri, Dec 18, 2026 at 8:00 AM Bob <b@y.com> wrote:\n> old stuff\n--XYZ\nContent-Type: text/html; charset=utf-8\n\n<p>HTML version</p>\n--XYZ--\n"));
    Check(alt.Subject == "Café day" && alt.From.StartsWith("Sébn"), "encoded subject and name: " + alt.Subject + " / " + alt.From);
    Check(alt.Body == "We had café au lait. It was a long, long line that goes on and on and keeps going.", "plain part chosen, quoted text and old mail dropped: [" + alt.Body + "]");
    Check(Gmail.EntryText(alt) == "Café day\n\nWe had café au lait. It was a long, long line that goes on and on and keeps going.", "subject heads the entry");
    string memo = Convert.ToBase64String(new byte[] { 0, 0, 0, 32, 102, 116, 121, 112, 77, 52, 65 });
    var withAudio = Mime.Parse(B("From: s@x.com\nSubject: Voice memo\nDate: Fri, 18 Dec 2026 10:00:00 -0500\nContent-Type: multipart/mixed; boundary=b1\n\n--b1\nContent-Type: text/plain\n\nListen to this.\n--b1\nContent-Type: audio/x-m4a; name=\"New Recording 3.m4a\"\nContent-Disposition: attachment; filename=\"New Recording 3.m4a\"\nContent-Transfer-Encoding: base64\n\n" + memo + "\n--b1--\n"));
    Check(withAudio.Attachments.Count == 1 && Mime.IsAudio(withAudio.Attachments[0]) && withAudio.Attachments[0].FileName == "New Recording 3.m4a" && withAudio.Attachments[0].Data.Length == 11, "voice memo attachment found and decoded");
    var html = Mime.Parse(B("From: s@x.com\nSubject: Hi\nContent-Type: text/html; charset=utf-8\n\n<html><style>p{}</style><p>Line &amp; one</p><p>Two<br>Three</p></html>"));
    Check(html.Body == "Line & one\nTwo\nThree", "HTML-only mail becomes plain words: [" + html.Body.Replace("\n","|") + "]");
    var fwd = Mime.Parse(B("From: s@x.com\nSubject: Fwd: Your appointment\nContent-Type: multipart/mixed; boundary=q\n\n--q\nContent-Type: text/plain\n\nFor the journal.\n--q\nContent-Type: message/rfc822\n\nFrom: Vet <vet@clinic.com>\nSubject: Your appointment\n\nSee you December 30 at 10 AM.\n--q--\n"));
    Check(fwd.Body.StartsWith("For the journal.") && fwd.Body.Contains("Forwarded message from Vet <vet@clinic.com>, subject: Your appointment") && fwd.Body.EndsWith("See you December 30 at 10 AM."), "your note and the forwarded mail both kept: [" + fwd.Body.Replace("\n","|") + "]");
    Check(Gmail.EntryText(fwd).StartsWith("Your appointment"), "Fwd: taken off the subject");
    Check(Gmail.Addresses("Me <Me@Home.com>, work@job.org; me@home.com").SequenceEqual(new[] { "me@home.com", "work@job.org" }), "allowed addresses read");
    Check(Gmail.Allowed(plain, new[] { "sam@example.com" }) && !Gmail.Allowed(plain, new[] { "other@x.com" }), "only mail from your addresses");
    Check(Mime.ParseDate("19 Dec 2026 14:05:00 GMT") == new DateTime(2026,12,19,14,5,0,DateTimeKind.Utc).ToLocalTime(), "GMT dates");
    // A pretend mail server, to test the conversation with Gmail.
    var listener = new TcpListener(IPAddress.Loopback, 0); listener.Start(); int port = ((IPEndPoint)listener.LocalEndpoint).Port;
    var log = new List<string>();
    string message = "From: sam@example.com\r\nSubject: Hello\r\nDate: Sat, 19 Dec 2026 15:00:00 -0500\r\n\r\nFrom the server.\r\n";
    var server = new Thread(() => {
      using (var c = listener.AcceptTcpClient()) using (var s = c.GetStream()) {
        var r = new StreamReader(s, Encoding.ASCII); var w = new StreamWriter(s, Encoding.ASCII) { NewLine = "\r\n", AutoFlush = true };
        w.WriteLine("* OK Gimap ready");
        string line;
        while ((line = r.ReadLine()) != null) {
          log.Add(line); var tag = line.Split(' ')[0]; var cmd = line.Substring(tag.Length + 1);
          if (cmd.StartsWith("LOGIN")) { if (cmd.Contains("\"right password\"")) w.WriteLine(tag + " OK logged in"); else w.WriteLine(tag + " NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)"); }
          else if (cmd.StartsWith("SELECT")) { w.WriteLine("* 2 EXISTS"); w.WriteLine(tag + " OK [READ-WRITE] Selected"); }
          else if (cmd.StartsWith("UID SEARCH")) { w.WriteLine("* SEARCH 7 9"); w.WriteLine(tag + " OK done"); }
          else if (cmd.StartsWith("UID FETCH")) { var bytes = Encoding.ASCII.GetBytes(message); w.Write("* 1 FETCH (UID 7 BODY[] {" + bytes.Length + "}\r\n"); w.Write(message); w.WriteLine(")"); w.WriteLine(tag + " OK fetched"); }
          else if (cmd.StartsWith("UID STORE")) { w.WriteLine(tag + " OK stored"); }
          else if (cmd.StartsWith("LOGOUT")) { w.WriteLine("* BYE"); w.WriteLine(tag + " OK"); break; }
          else w.WriteLine(tag + " BAD unknown");
        } } }) { IsBackground = true };
    server.Start();
    try {
      using (var imap = new Imap("127.0.0.1", port, false)) {
        try { imap.Login("fido@gmail.com", "wrong"); Check(false, "wrong password refused"); } catch (ImapException ex) { Check(ex.Message.Contains("Invalid credentials"), "wrong password refused with Gmail's words"); }
        imap.Login("fido@gmail.com", "right password"); imap.Select("INBOX");
        var ids = imap.Unseen(); Check(ids.SequenceEqual(new long[] { 7, 9 }), "new mail found");
        var m = Mime.Parse(imap.Fetch(7)); Check(m.Body == "From the server." && m.Subject == "Hello", "mail read from the server");
        imap.MarkRead(7);
      }
      Thread.Sleep(200);
      Check(log.Any(l => l.Contains("UID FETCH 7 (BODY.PEEK[])")) && log.Any(l => l.Contains("UID STORE 7 +FLAGS (\\Seen)")), "read without marking, then marked read");
    } catch (Exception ex) { Check(false, "talking to the mail server: " + ex.Message); }
    listener.Stop();
    return fails;
  }
}
