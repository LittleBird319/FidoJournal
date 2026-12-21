using System; using System.Linq; using System.Collections.Generic; using Fido;
static class ThoughtTests {
  static int fails = 0;
  static void Check(bool ok, string what){ Console.WriteLine((ok?"PASS ":"FAIL ")+what); if(!ok) fails++; }
  public static int Run(){
    Check(Thoughts.Words("Walking the dogs, walked, walks!").Distinct().SequenceEqual(new[]{ "walk", "dog" }), "words simplified: " + string.Join(",", Thoughts.Words("Walking the dogs, walked, walks!")));
    var j = new Journal();
    Func<int,int,string,string,Entry> E = (m,d,text,feel) => { var e = new Entry{ When=new DateTime(2026,m,d,20,0,0), Text=text, Feeling=feel }; j.Entries.Add(e); return e; };
    E(3,2,"Tried the new coffee shop downtown. The coffee upset my stomach all night. Never again.","Sick");
    E(5,9,"Biscuit chewed my shoe. Bad dog, but cute.","Annoyed");
    E(7,14,"Went to the lake and swam. Wonderful day in the sun.","Happy");
    E(9,1,"Coffee from home is so much better than the downtown coffee shop.","Content");
    for (int i = 0; i < 20; i++) E(10, i+1, "Ordinary day number " + i + ". Laundry, dishes, a nap.", "");
    var now = new Entry{ When=new DateTime(2026,12,19,9,0,0), Text="Thinking about trying the downtown coffee shop again for their new latte. I wonder if caffeine affects sleep." };
    var rel = Thoughts.Relevant(j, now, 6);
    Check(rel.Count >= 2 && rel[0].Entry.When.Month == 3 || rel[0].Entry.When.Month == 9, "the coffee entries come first: " + string.Join(", ", rel.Take(3).Select(r => r.Entry.When.Month + ":" + r.Score.ToString("0.0"))));
    Check(rel.Take(2).All(r => r.Entry.Text.Contains("coffee")), "both coffee entries in the top two");
    Check(!rel.Take(2).Any(r => r.Entry.Text.Contains("Laundry")), "ordinary days aren't brought up");
    var wonders = Thoughts.Requests(now.Text + " Fido, look up whether caffeine affects sleep.");
    Check(wonders.Count == 1 && wonders[0] == "whether caffeine affects sleep", "an ask found: " + string.Join("|", wonders));
    Check(Thoughts.Requests(now.Text).Count == 0, "I wonder is not an ask");
    Check(Thoughts.Requests("Why do cats purr? Why is this happening to me? I'm looking for a new job.").Count == 0, "rhetorical questions and diary lines are not asks");
    Check(Thoughts.Requests("Fido, why do cats purr?").SequenceEqual(new[]{ "why do cats purr" }), "a question to Fido");
    Check(Thoughts.Requests("Can you look up how tall Everest is? Thanks.").SequenceEqual(new[]{ "how tall Everest is" }), "can you look up");
    Check(Thoughts.Requests("Hard day. Look up the opening hours for the vet.").Count == 1, "an order");
    Check(Thoughts.SearchWords("Why do cats purr") == "cats purr" && Thoughts.SearchWords("caffeine affects sleep") == "caffeine affects sleep", "search words: " + Thoughts.SearchWords("Why do cats purr"));
    Check(Thoughts.WorthOffering(rel, wonders) && !Thoughts.WorthOffering(new List<Related>(), new List<string>()), "Fido speaks up only when there's something to say");

    // sites the user adds
    Check(Brain.NormalizeSite("https://www.AllRecipes.com/recipes/") == "allrecipes.com" && Brain.NormalizeSite("bbc.co.uk") == "bbc.co.uk" && Brain.NormalizeSite("not a site") == "" && Brain.NormalizeSite("") == "", "site lines tidied");
    Check(Brain.NormalizeSites(new[]{ "allrecipes.com", "https://allrecipes.com/x", "", "junk" }).SequenceEqual(new[]{ "allrecipes.com" }), "sites deduplicated");
    Check(Brain.NamesSite("how to make bread on allrecipes", "allrecipes.com") && !Brain.NamesSite("how to make bread", "allrecipes.com"), "a named site is noticed");
    var ddg = "<a rel=\"nofollow\" class=\"result__a\" href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.example.com%2Fads&amp;rut=1\">Ad</a><a rel=\"nofollow\" class=\"result__a\" href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.allrecipes.com%2Frecipe%2F1%2Fbread%2F&amp;rut=2\">Bread</a>";
    Check(Brain.FirstResultLink(ddg, "allrecipes.com") == "https://www.allrecipes.com/recipe/1/bread/", "DuckDuckGo result read: " + Brain.FirstResultLink(ddg, "allrecipes.com"));
    var bing = "<li class=\"b_algo\"><h2><a href=\"https://www.allrecipes.com/recipe/2/rolls/\">Rolls</a></h2></li>";
    Check(Brain.FirstResultLink(bing, "allrecipes.com") == "https://www.allrecipes.com/recipe/2/rolls/" && Brain.FirstResultLink(bing, "other.org") == null && Brain.FirstResultLink("", "a.com") == null, "Bing result read, other sites skipped");
    string pt; var ptext = Brain.PageText("<html><head><title>Bread &amp; Rolls</title><script>var x=1;</script></head><body><nav><p>Menu menu menu menu menu menu menu menu menu menu</p></nav><p>Mix the flour and water, then let it rest for an hour before baking.</p><p>Short.</p></body></html>", out pt);
    Check(pt == "Bread & Rolls" && ptext == "Mix the flour and water, then let it rest for an hour before baking.", "page words read: " + ptext);
    // Bible Gateway version page
    var erv = Brain.ParseSite("https://www.biblegateway.com/versions/Easy-to-Read-Version-ERV-Bible/");
    Check(erv != null && erv.IsBible && erv.Version == "ERV" && erv.Host == "biblegateway.com" && erv.Name == "Bible Gateway (ERV)", "ERV page understood");
    Check(!Brain.ParseSite("allrecipes.com").IsBible && Brain.ParseSite("nonsense") == null, "plain sites aren't Bibles");
    var pageJunk = "<html><div class=\"footnotes\">old</div><div class=\"passage-resources\">resources</div>" + new string('x', 200) +
      "<div class=\"passage-text\"><div class=\"passage-content passage-class-0\"><div class=\"version-ERV result-text-style-normal text-html\"><p><span class=\"text Luke-1-35\"><sup class=\"versenum\">35&nbsp;</sup>The angel said to Mary, &ldquo;The Holy Spirit will come to you.&rdquo;</span></p></div></div>" +
      "<a class=\"full-chap-link\" href=\"/passage/?search=Luke+1\">Read full chapter</a><div class=\"passage-other-trans\"><a href=\"/passage/?search=Luke 1:35\">Luke 1:35 in all English translations</a></div></div>" +
      "<div class=\"publisher-info-bottom\"><a href=\"http://ad.example\">Buy our Bible app now</a> Copyright notice and other links and ads</div></html>";
    Check(Brain.BibleText(pageJunk) == "The angel said to Mary, \u201cThe Holy Spirit will come to you.\u201d", "only the verse, not the rest of the page: [" + Brain.BibleText(pageJunk) + "]");
    var longSay = Thoughts.SpokenText(new FidoNote{ Text = string.Join(" ", Enumerable.Repeat("This is a sentence.", 100)) });
    Check(longSay.Length < 800 && longSay.EndsWith("The rest is in the entry."), "a long thought is spoken only in part: " + longSay.Length);
    var bareBg = Brain.ParseSite("biblegateway.com");
    Check(bareBg != null && bareBg.IsBible && bareBg.Version == "ERV" && Brain.Wants("Fido, look up Luke 1:35", bareBg), "plain biblegateway.com reads the ERV, never a web search that lands on another version");
    Check(Brain.ParseSite("https://www.biblegateway.com/versions/New-International-Version-NIV-Bible/").Version == "NIV" && Brain.CleanSiteLines(new[]{ "biblegateway.com", "https://www.biblegateway.com/versions/Easy-to-Read-Version-ERV-Bible/" }).Count == 1, "an explicit version is kept, and a bare line doesn't double an ERV line");
    Check(Brain.CleanSiteLines(new[]{ "https://www.biblegateway.com/versions/Easy-to-Read-Version-ERV-Bible/", "junk", "allrecipes.com", "allrecipes.com/x" }).Count == 2, "settings lines cleaned");
    Check(Brain.BibleRef("what does John 3:16 say") == "John 3:16" && Brain.BibleRef("read Psalm 23") == "Psalm 23" && Brain.BibleRef("1 Corinthians 13:4-7 please") == "1 Corinthians 13:4-7" && Brain.BibleRef("John chapter 3 verse 16") == "John 3:16" && Brain.BibleRef("why do cats purr") == null && Brain.BibleRef("I walked 3 miles") == null, "Bible references found");
    Check(!Brain.Wants("I saw John 3 times", erv) && !Brain.Wants("John 3", erv) && Brain.Wants("John 3 on Bible Gateway", erv), "a bare chapter number is not a Bible ask unless the site is named");
    Check(Brain.Wants("John 3:16", erv) && Brain.Wants("love on Bible Gateway", erv) && !Brain.Wants("why do cats purr", erv), "when the Bible site is wanted");
    var bg = "<html><head><title>John 3:16 ERV - Bible Gateway</title></head><body><div class=\"passage-text\"><div class=\"passage-content\"><p><span class=\"text\"><sup class=\"versenum\">16 </sup>God loved the world so much that he gave his only Son.<sup class=\"footnote\">[a]</sup></span></p></div></div><div class=\"passage-resources\">Related</div></body></html>";
    Check(Brain.BibleText(bg).Contains("God loved the world so much") && !Brain.BibleText(bg).Contains("Related") && !Brain.BibleText(bg).Contains("[a]"), "passage words read: " + Brain.BibleText(bg));
    var bgReal = "<html><head><title>Luke 1:35 ERV - The angel said to Mary - Bible Gateway</title></head><body><select><option>ERV</option></select><div class=\"passage-text\"> <div class='passage-content passage-class-0'><div class=\"version-ERV result-text-style-normal text-html\"> <p><span id=\"en-ERV-24608\" class=\"text Luke-1-35\"><sup class=\"versenum\">35 </sup>The angel said to Mary, \u201cThe Holy Spirit will come to you.\u201d</span> </p><a class=\"full-chap-link\" href=\"/passage/?search=Luke+1\" title=\"View Full Chapter\">Read full chapter</a> </div> <div class=\"passage-other-trans\"><a href=\"/x\">Luke 1:35 in all English translations</a></div> </div> </div> <div class=\"passage-scroller no-sidebar\"><a class=\"prev-link\" href=\"/p\"><div class=\"nav\"><svg><title>Next</title></svg></div></a></div></body></html>";
    Check(Brain.BibleText(bgReal).StartsWith("The angel said to Mary") && Brain.BibleText(bgReal).Contains("Holy Spirit"), "a real passage page read: " + Brain.BibleText(bgReal));
    Check(!Brain.BibleText(bgReal).Contains("Read full chapter") && !Brain.BibleText(bgReal).Contains("all English translations"), "page furniture left out: " + Brain.BibleText(bgReal));
    var verse = new List<Lookup>{ new Lookup{ Question="Luke 1:35 on Bible Gateway", Site="Bible Gateway (ERV)", Title="x", Extract="The angel said to Mary, the Holy Spirit will come to you.", Url="https://www.biblegateway.com/passage/?search=Luke%201%3A35&version=ERV" } };
    var direct = Thoughts.DirectAnswer(verse);
    Check(direct != null && direct.Text == "Luke 1:35 in the ERV: The angel said to Mary, the Holy Spirit will come to you." && direct.Sources.Count == 1 && direct.Sources[0].StartsWith("Bible Gateway (ERV), Luke 1:35: https://"), "a verse is read out directly: " + (direct == null ? "null" : direct.Text));
    var failed = Thoughts.DirectAnswer(new List<Lookup>{ new Lookup{ Question="Luke 1:35", Site="Bible Gateway (ERV)", Problem="the site answered with error 403" } });
    Check(failed != null && failed.Text == "I couldn't get Luke 1:35 from Bible Gateway (ERV): the site answered with error 403." && failed.Sources.Count == 0, "a failed verse is said plainly: " + (failed == null ? "null" : failed.Text));
    Check(Thoughts.DirectAnswer(new List<Lookup>()) == null && Thoughts.DirectAnswer(new List<Lookup>{ new Lookup{ Question="why cats purr", Site=null } }) == null && Thoughts.DirectAnswer(new List<Lookup>{ new Lookup{ Question="love on Bible Gateway", Site="Bible Gateway (ERV)" } }) == null, "only verse lookups skip the brain");
    var leanMsgs = Thoughts.Prompt(now, rel, verse, now.When, "KNOWNSTUFF");
    Check(!leanMsgs[1].Value.Contains("KNOWNSTUFF") && !leanMsgs[1].Value.Contains("may be related"), "a lookup's prompt is short");
    Check(Thoughts.SpokenText(direct) == "Luke 1:35 in the ERV: The angel said to Mary, the Holy Spirit will come to you. Source: Bible Gateway (ERV), Luke 1:35. Control L opens the link." && Thoughts.SpokenText(new FidoNote{ Text="Hi." }) == "Hi.", "addresses are not read aloud: " + Thoughts.SpokenText(direct));
    var bs = "<div class=\"bible-item-text col1\">For God so loved the world.</div><div class=\"bible-item-text col1\">Love is patient.</div>";
    Check(Brain.BibleText(bs) == "For God so loved the world. Love is patient.", "search results read: " + Brain.BibleText(bs));
    var sl = new List<Lookup>{ new Lookup{ Question="bread", Site="allrecipes.com", Title="Bread", Extract="Mix flour and water.", Url="https://www.allrecipes.com/recipe/1/bread/" } };
    Check(Thoughts.Prompt(now, rel, sl, now.When)[1].Value.Contains("allrecipes.com") && Thoughts.Note("Mix it.", sl).Sources[0] == "allrecipes.com, Bread: https://www.allrecipes.com/recipe/1/bread/", "the site is named as the source");
    var lookups = new List<Lookup>{ new Lookup{ Question="caffeine affects sleep", Title="Caffeine", Extract="Caffeine is a stimulant. It can disrupt sleep.", Url="https://en.wikipedia.org/wiki/Caffeine" } };
    var msgs = Thoughts.Prompt(now, rel, new List<Lookup>(), now.When);
    var msgsL = Thoughts.Prompt(now, rel, lookups, now.When);
    Check(msgs.Count == 2 && msgs[0].Key == "system" && msgs[0].Value.Contains("never act like one") && msgs[1].Value.Contains("Monday, March 2, 2026") && msgsL[1].Value.Contains("Wikipedia (\"Caffeine\")"), "the prompt has the rules, the dates and the source");
    Check(msgs[1].Value.IndexOf("Monday, March 2") < msgs[1].Value.IndexOf("Tuesday, September 1"), "earlier entries oldest first");
    var note = Thoughts.Note("\"**Fido:** Last time, on March 2, the downtown coffee upset your stomach.\n- Maybe try a small one?\"", lookups);
    Check(note.Text == "Last time, on March 2, the downtown coffee upset your stomach. Maybe try a small one?", "reply tidied: [" + note.Text + "]");
    Check(Thoughts.NoteText(note).EndsWith("Source: Wikipedia, Caffeine: https://en.wikipedia.org/wiki/Caffeine."), "source named");
    // Talking to the brain and to Wikipedia.
    var json = System.Text.RegularExpressions.Regex.Replace(Brain.RequestJson(msgs), @"\s*([:,{}\[\]])\s*", "$1");
    Check(json.Contains("\"role\":\"system\"") && json.Contains("\"max_tokens\":320") && json.Contains("\"stream\":false"), "request to the brain");
    Check(Brain.ReplyFrom("{\"id\":\"x\",\"choices\":[{\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":\"Hello there.\"},\"finish_reason\":\"stop\"}]}") == "Hello there.", "reply from the brain read");
    Check(Brain.FirstTitle("{\"batchcomplete\":\"\",\"query\":{\"searchinfo\":{\"totalhits\":5},\"search\":[{\"ns\":0,\"title\":\"Purr\",\"pageid\":1},{\"ns\":0,\"title\":\"Cat\"}]}}") == "Purr", "Wikipedia search read");
    var l = new Lookup{ Question="Why do cats purr" };
    Brain.FillSummary(l, "Purr", "{\"type\":\"standard\",\"title\":\"Purr\",\"extract\":\"A purr is a tonal fluttering sound made by cats.\",\"content_urls\":{\"desktop\":{\"page\":\"https://en.wikipedia.org/wiki/Purr\"}}}");
    Check(l.Extract.StartsWith("A purr") && l.Url == "https://en.wikipedia.org/wiki/Purr", "Wikipedia summary read");
    var dis = new Lookup(); Brain.FillSummary(dis, "Mercury", "{\"type\":\"disambiguation\",\"title\":\"Mercury\",\"extract\":\"Mercury may refer to...\"}");
    Check(dis.Extract == null, "a 'may refer to' page isn't used");
    var saved = Storage.Decode(Storage.Encode(new Journal{ Entries = new List<Entry>{ new Entry{ Text="x", FidoNotes = new List<FidoNote>{ note } } } }, null), null);
    Check(saved.Entries[0].FidoNotes.Count == 1 && saved.Entries[0].FidoNotes[0].Sources.Count == 1, "Fido's notes saved with the entry");
    // 3.1: thanks, Automatic brain, pictures.
    var th = new Entry{ Text="x", FidoNotes = new List<FidoNote>{ new FidoNote{ Text="Old answer.", Sources = new List<string>{ "Wikipedia, X: https://x" } }, new FidoNote{ FromUser=true, Text="Thank you, Fido. We fixed your searches." } } };
    Check(Thoughts.Welcome(th) != null && Thoughts.Requests(th.FidoNotes[1].Text).Count == 0, "thanks gets a you're welcome");
    var thp = string.Join(" ", Thoughts.Prompt(th, new List<Related>(), new List<Lookup>(), DateTime.Now).Select(m => m.Value));
    Check(!thp.Contains("Old answer.") && thp.Contains("I looked that up"), "an old looked-up answer isn't shown to be repeated");
    th.FidoNotes[1].Text = "Thanks! Can you look up how tall Everest is?"; Check(Thoughts.Welcome(th) == null, "thanks with a request is answered");
    th.FidoNotes[1].Text = "Thanks, but why?"; Check(Thoughts.Welcome(th) == null, "thanks with a question is answered");
    Func<string,bool> all = id => true, onlyQuick = id => id == "qwen2.5-3b";
    Check(Brain.Pick("auto", Brain.Job.Reply, "That was fun.", all) == "qwen2.5-3b" && Brain.Pick("auto", Brain.Job.Thought, "Short.", all) == "qwen2.5-3b", "automatic: quick for small jobs");
    Check(Brain.Pick("auto", Brain.Job.Reading, "", all) == "qwen2.5-7b" && Brain.Pick("auto", Brain.Job.Reply, "What do you think I should do?", all) == "qwen2.5-7b" && Brain.Pick("auto", Brain.Job.Thought, new string('a', 700), all) == "qwen2.5-7b", "automatic: smart for big jobs");
    Check(Brain.Pick("auto", Brain.Job.Reading, "", onlyQuick) == "qwen2.5-3b" && Brain.Pick("qwen2.5-7b", Brain.Job.Reply, "", all) == "qwen2.5-7b", "automatic never picks a missing brain, and a choice is kept");
    var lj = Brain.LookJson(new byte[]{ 1, 2, 3 }, "a \"good\" dog\\nap\n");
    Check(lj.Contains("data:image/jpeg;base64,AQID") && lj.Contains("a \\\"good\\\" dog\\\\nap\\u000a"), "picture request is escaped: " + lj);
    System.IO.File.WriteAllText("build/look.json", lj);
    // 3.4: when did I, you means Fido, Word export.
    var wj = new Journal();
    wj.Entries.Add(new Entry{ When = new DateTime(2025,3,2,10,0,0), Text = "Took the dog to the groomer today. He came back fluffy." });
    wj.Entries.Add(new Entry{ When = new DateTime(2026,11,20,9,0,0), Text = "Long day. The dog had his grooming appointment and smelled great." });
    wj.Entries.Add(new Entry{ When = new DateTime(2026,12,1,9,0,0), Text = "Made pancakes for breakfast." });
    var wq = WhenAsk.Find("Fido, when did I last take the dog to the groomer?");
    Check(wq != null && wq.Kind == WhenAsk.Kind.Last && wq.About == "take the dog to the groomer", "when question found: " + (wq == null ? "" : wq.About));
    var wa = WhenAsk.Ask(wj, wq, new DateTime(2026,12,21));
    Check(wa.Found.Count == 2 && wa.Text.StartsWith("The last time you wrote about it was Friday, November 20, 2026 (one month ago)") || wa.Text.Contains("November 20, 2026"), "when answered: " + wa.Text);
    var wf = WhenAsk.Ask(wj, WhenAsk.Find("When was the first time I went to the groomer"), new DateTime(2026,12,21));
    Check(wf.Text.Contains("March 2, 2025") && wf.Text.Contains("groomer today"), "first time: " + wf.Text);
    var wc = WhenAsk.Ask(wj, WhenAsk.Find("how many times did I make pancakes"), new DateTime(2026,12,21)); Check(wc.Text == "You wrote about that once, on Tuesday, December 1, 2026.", "count: " + wc.Text);
    Check(WhenAsk.Ask(wj, WhenAsk.Find("when did I go skydiving"), DateTime.Now).Found.Count == 0, "nothing found is said");
    Check(Thoughts.Requests("Fido, when did I last go to the vet?").Count == 0 && Thoughts.Requests("Fido, what do you think about it?").Count == 0 && Thoughts.Requests("Fido, why do cats purr?").Count == 1, "journal and you-questions aren't looked up");
    Check(Thoughts.Rules.Contains("mean you, Fido") && Thoughts.Rules.Contains("you're, you'll"), "you means Fido");
    Check(Thoughts.Requests("Fido, do you're thinking it's fine?").Count == 0 && Thoughts.Requests("Fido, what'll you’ll do?").Count == 0 && Thoughts.Requests("Fido, how will you'll know?").Count == 0, "contractions are about Fido too");
    var paras = WordExport.Paragraphs(wj, 2026, true);
    Check(paras[0].Value == "Fido Journal, 2026" && paras[1].Key == "Heading1" && paras[1].Value == "Friday, November 20, 2026" && paras[2].Key == "Heading2" && paras[2].Value == "9:00 AM", "export layout");
    var docx = WordExport.Docx(paras);
    var back = WordReader.FromParagraphs(WordReader.Paragraphs(docx), TimeSpan.Zero);
    Check(back.Entries.Count == 2 && back.Entries[0].When == new DateTime(2026,11,20,9,0,0) && back.Entries[1].Text.StartsWith("Made pancakes"), "export reads back as a Word diary: " + back.Entries.Count);
    var lockedDoc = WordExport.Year(wj, 2025, true, "secret pw");
    Check(OfficeCrypto.IsLocked(lockedDoc), "locked document is a locked Office file");
    var unlocked = OfficeCrypto.Unlock(lockedDoc, "secret pw");
    Check(WordReader.FromParagraphs(WordReader.Paragraphs(unlocked), TimeSpan.Zero).Entries.Count == 1, "Fido opens his own locked document");
    try { OfficeCrypto.Unlock(lockedDoc, "wrong"); Check(false, "wrong password refused"); } catch (WrongPasswordException) { }
    System.IO.Directory.CreateDirectory("build/export"); System.IO.File.WriteAllBytes("build/export/locked.docx", lockedDoc); System.IO.File.WriteAllBytes("build/export/plain.docx", docx);
    var bj = new Journal(); var rnd = new Random(5);
    for (int k = 0; k < 3000; k++) bj.Entries.Add(new Entry{ When = new DateTime(2024,1,1).AddHours(k * 2.9), Text = string.Join(" ", Enumerable.Range(0, 80).Select(x => "word" + rnd.Next(100000))) + " & <done> \u201Cquoted\u201D" });
    var big = WordExport.Year(bj, 2024, true, "pw");
    Check(WordReader.FromParagraphs(WordReader.Paragraphs(OfficeCrypto.Unlock(big, "pw")), TimeSpan.Zero).Entries.Count == bj.Entries.Count(e => e.When.Year == 2024), "a big locked year reads back whole");
    System.IO.File.WriteAllBytes("build/export/big.docx", big);
    return fails;
  }
}
