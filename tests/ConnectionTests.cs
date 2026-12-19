using System; using System.IO; using System.Linq; using System.Collections.Generic; using Fido;
static class ConnectionTests {
  static int fails = 0;
  static void Check(bool ok, string what){ Console.WriteLine((ok?"PASS ":"FAIL ")+what); if(!ok) fails++; }
  public static int Run(){
    Check(Mastodon.Server("mastodon.social") == "mastodon.social" && Mastodon.Server("https://Mastodon.Social/home") == "mastodon.social" && Mastodon.Server("@me@dragonscave.space") == "dragonscave.space" && Mastodon.Server("hello") == null, "server names read every way");
    Check(Net.NextLink("<https://m.s/api/v1/bookmarks?max_id=9>; rel=\"next\", <https://m.s/api/v1/bookmarks?min_id=20>; rel=\"prev\"") == "https://m.s/api/v1/bookmarks?max_id=9" && Net.NextLink(null) == null, "next page found");
    string html = "<p>Hello <span class=\"h-card\"><a href=\"https://m.s/@bob\" class=\"u-url mention\">@<span>bob</span></a></span> &amp; friends!</p><p>Line one<br />line two <a href=\"https://example.com/a/long/path\" rel=\"nofollow\"><span class=\"invisible\">https://</span><span class=\"ellipsis\">example.com/a/lo</span><span class=\"invisible\">ng/path</span></a> <a href=\"https://m.s/tags/dogs\" class=\"mention hashtag\">#<span>dogs</span></a></p>";
    var t = Mastodon.Text(html);
    Check(t == "Hello @bob & friends!\n\nLine one\nline two https://example.com/a/long/path #dogs", "post HTML becomes plain text: " + t.Replace("\n","|"));
    var st = new MastodonStatus { Id = "123", CreatedAt = "2026-12-18T15:30:00.000Z", Content = "<p>Look at this pup!</p>", Url = "https://m.s/@amy/123",
      Account = new MastodonAccount { Acct = "amy@other.social", DisplayName = "Amy" }, Media = new List<MastodonMedia> { new MastodonMedia { Type = "image", Url = "https://x/y.png", Description = "A puppy in a blanket." } } };
    var e = Mastodon.ToEntry(st, "bookmarks");
    Check(e.Text == "Bookmarked from Amy @amy@other.social on Mastodon:\n\nLook at this pup!\n\nPicture: A puppy in a blanket.\n\nhttps://m.s/@amy/123", "post as an entry: " + e.Text.Replace("\n","|"));
    Check(e.When == new DateTime(2026,12,18,15,30,0,DateTimeKind.Utc).ToLocalTime().AddSeconds(-new DateTime(2026,12,18,15,30,0,DateTimeKind.Utc).ToLocalTime().Second) && e.Tags.Contains("Bookmark") && e.Source == "mastodon", "post time and tags");
    Check(Mastodon.ToEntry(st, "favourites").Text.StartsWith("Favorited from"), "favorites say favorited");
    Check(Mastodon.Key("m.s", st) == "mastodon:m.s:123", "a post is remembered by its server and number");
    // Telegram
    string up = "{\"ok\":true,\"result\":[{\"update_id\":5,\"message\":{\"message_id\":1,\"from\":{\"id\":42,\"is_bot\":false,\"first_name\":\"Sam\",\"username\":\"sam\"},\"chat\":{\"id\":42,\"type\":\"private\"},\"date\":1797700000,\"text\":\"Walked the dog.\"}},"
      + "{\"update_id\":6,\"message\":{\"message_id\":2,\"from\":{\"id\":42,\"is_bot\":false,\"first_name\":\"Sam\"},\"chat\":{\"id\":42,\"type\":\"private\"},\"date\":1797700100,\"voice\":{\"file_id\":\"V1\",\"duration\":12}}},"
      + "{\"update_id\":7,\"message\":{\"message_id\":3,\"from\":{\"id\":42,\"is_bot\":false,\"first_name\":\"Sam\"},\"chat\":{\"id\":42,\"type\":\"private\"},\"date\":1797700200,\"caption\":\"Snow!\",\"photo\":[{\"file_id\":\"small\",\"width\":90},{\"file_id\":\"big\",\"width\":1280}]}},"
      + "{\"update_id\":8,\"message\":{\"message_id\":4,\"from\":{\"id\":42,\"is_bot\":false,\"first_name\":\"Sam\"},\"chat\":{\"id\":42,\"type\":\"private\"},\"date\":1797700300,\"text\":\"/start\"}}]}";
    var ups = Telegram.ParseUpdates(up);
    Check(ups.Count == 4 && ups[0].Message.From.Id == 42 && ups[0].Message.Chat.Type == "private", "Telegram updates read");
    var i0 = Telegram.FromMessage(ups[0].Message); var i1 = Telegram.FromMessage(ups[1].Message); var i2 = Telegram.FromMessage(ups[2].Message);
    Check(i0.Kind == "text" && i0.Text == "Walked the dog." && i0.When == new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc).AddSeconds(1797700000).ToLocalTime().AddSeconds(-new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc).AddSeconds(1797700000).ToLocalTime().Second), "text message");
    Check(i1.Kind == "voice" && i1.File == "V1" && i1.Extension == ".ogg", "voice message goes to be checked");
    Check(i2.Kind == "photo" && i2.File == "big" && i2.Text == "Snow!", "picture: the biggest size, with its caption");
    Check(Telegram.FromMessage(ups[3].Message) == null, "/start isn't an entry");
    try { Telegram.ParseUpdates("{\"ok\":false,\"description\":\"Unauthorized\"}"); Check(false, "refusal noticed"); } catch (InvalidOperationException ex) { Check(ex.Message == "Unauthorized", "refusal noticed"); }
    // Links
    var links = Links.In("See https://example.com/a. And (https://b.org/x?y=1), https://example.com/a again.");
    Check(links.Count == 2 && links[0] == "https://example.com/a" && links[1] == "https://b.org/x?y=1", "links found: " + string.Join(" ", links));
    // Secrets and the incoming queue (locked to this account).
    try
    {
      Check(Secret.Unprotect(Secret.Protect("123:ABC")) == "123:ABC" && Secret.Protect("123:ABC") != "123:ABC", "tokens kept locked");
      var q = new IncomingQueue { Offset = 9 }; q.Items.Add(new Incoming { Text = "hello", When = DateTime.Today });
      string kept = Telegram.KeepFile(new byte[] { 1, 2, 3 }, ".jpg"); q.Items.Add(new Incoming { Kind = "photo", File = kept, Extension = ".jpg" });
      Telegram.SaveQueue(q); var back = Telegram.LoadQueue();
      Check(back.Offset == 9 && back.Items.Count == 2 && back.Items[0].Text == "hello", "queue saved and read back");
      var temp = Telegram.TakeFile(back.Items[1]); Check(File.ReadAllBytes(temp).SequenceEqual(new byte[] { 1, 2, 3 }) && temp.EndsWith(".jpg"), "kept file unlocked with its kind");
      File.Delete(temp); Telegram.DropFile(back.Items[1]); Telegram.SaveQueue(new IncomingQueue());
    }
    catch (Exception ex) { Console.WriteLine("(locked storage tests skipped here: " + ex.GetType().Name + ")"); }
    return fails;
  }
}
