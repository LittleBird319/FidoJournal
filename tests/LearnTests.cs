using System; using System.Linq; using System.Collections.Generic; using Fido;
static class LearnTests {
  static int fails = 0;
  static void Check(bool ok, string what){ Console.WriteLine((ok?"PASS ":"FAIL ")+what); if(!ok) fails++; }
  public static int Run(){
    var j = new Journal();
    var start = new DateTime(2020,1,1,20,0,0);
    for (int i = 0; i < 60; i++) j.Entries.Add(new Entry{ When=start.AddDays(i*7), Text="Week " + i + ". Walked Biscuit by the lake with Sam. " + new string('x', 400), Feeling = i % 2 == 0 ? "Happy" : "" });
    j.Entries.Add(new Entry{ When=start.AddDays(3), Text="" });
    var answer = new Entry{ When=new DateTime(2026,12,1), Text="Actually Sam is my cousin, not my brother.", Tags=new List<string>{"To Fido"} };
    j.Entries.Add(answer);
    j.Entries.Add(new Entry{ When=new DateTime(2026,12,2), Text="What Fido has learned about you...", Source=Learn.Source });
    Check(Learn.Unread(j).Count == 60, "unread: everything except empty entries, Fido's own and answers to Fido");
    Check(Learn.Unread(j)[0].When == start, "oldest first");
    Check(Learn.UnreadChunksGuess(j) == 2, "about two readings (big bites): " + Learn.UnreadChunksGuess(j));
    j.Learning = new Learning();
    var c1 = Learn.NextChunk(j);
    Check(c1.Text.Length <= Learn.ChunkChars && c1.Ids.Count > 10 && c1.From == start, "first reading fits: " + c1.Ids.Count + " entries, " + c1.Text.Length + " letters");
    Check(c1.Text.StartsWith("Wednesday, January 1, 2020 (feeling happy): Week 0."), "entry line: " + c1.Text.Substring(0, 60));
    int n = 0; var seen = new HashSet<string>();
    for (var c = Learn.NextChunk(j); c != null; c = Learn.NextChunk(j)) { n++; foreach (var id in c.Ids) seen.Add(id); j.Learning.Read.AddRange(c.Ids); j.Learning.Parts.Add(new LearnedPart{ From=c.From, To=c.To, Text=new string('n', 5000), Entries=c.Ids.Count }); if (n > 10) break; }
    Check(seen.Count == 60 && n <= 4, "every entry read exactly once, in " + n + " readings");
    Check(Learn.NextChunk(j) == null, "nothing left to read");
    var huge = new Entry{ When=start.AddYears(5), Text=new string('y', 30000) }; j.Entries.Add(huge);
    var ch = Learn.NextChunk(j); Check(ch.Ids.Count == 1 && ch.Text.Length < Learn.ChunkChars, "a very long entry is read on its own, shortened");
    j.Learning.Read.Add(huge.Id);
    j.Learning.Parts = Enumerable.Range(0, 4).Select(i => new LearnedPart{ From = start.AddYears(i), Text = new string('n', 5000) }).ToList();
    var g = Learn.ToCondense(j.Learning);
    Check(g != null && g.Count == 2 && g[0].From == start, "notes too long to combine: the oldest ones are condensed: " + (g == null ? 0 : g.Count));
    Check(Learn.PercentRead(j) == 100, "all read: 100 percent");
    Check(Learn.ReadPrompt(c1)[0].Value.Contains("at most 8 lines"), "short notes asked for");
    Check(Learn.MinutesGuess(new Journal(), false) == 0, "nothing to read: no time");
    j.Learning.Parts = new List<LearnedPart>{ new LearnedPart{ Text="- short" }, new LearnedPart{ Text="- short too" } };
    Check(Learn.ToCondense(j.Learning) == null, "short notes need no condensing");
    var ans = Learn.Answers(j);
    Check(ans.Count == 1 && ans[0].Text == answer.Text && ans[0].FromUser, "answers to Fido found");
    var sp = Learn.SummaryPrompt(j.Learning, ans, new DateTime(2026,12,19));
    Check(sp[0].Value.Contains("Things I'm not sure about") && sp[0].Value.Contains("never give advice") && sp[1].Value.Contains("Sam is my cousin"), "summary prompt has the rules and the answers");
    Check(Learn.ReadPrompt(c1)[0].Value.Contains("Never diagnose"), "reading never diagnoses");
    Check(Learn.TidyNotes("Here are my notes:\n**People:**\n* You walk Biscuit often.\n2. Sam is family.") == "- You walk Biscuit often.\n- Sam is family.", "notes tidied: [" + Learn.TidyNotes("Here are my notes:\n**People:**\n* You walk Biscuit often.\n2. Sam is family.") + "]");
    Check(Learn.TidySummary("## People and pets\n**Biscuit** is your dog.\n\n\n\n- What you enjoy") == "People and pets\nBiscuit is your dog.\n\nWhat you enjoy", "summary tidied");
    Check(Learn.EntryText("Hi.").StartsWith("What Fido has learned about you\n\nHi.") && Learn.EntryText("Hi.").Contains("Ctrl+Shift+F"), "Fido's entry says how to answer");
    j.Learning.Summary = "You love the lake.";
    var known = Learn.Known(j);
    Check(known.Contains("You love the lake.") && known.Contains("cousin"), "Fido's thoughts know the summary and the answers");
    var p = Thoughts.Prompt(new Entry{ When=DateTime.Now, Text="Lake today." }, new List<Related>(), new List<Lookup>(), DateTime.Now, known);
    Check(p[1].Value.Contains("What you've learned about the user") && p[1].Value.Contains("You love the lake."), "the thought prompt includes it");
    Check(!Thoughts.Relevant(j, new Entry{ When=DateTime.Now, Text="What Fido has learned about you" }, 5).Any(r => Learn.IsFidos(r.Entry)), "Fido's own entry is never brought up as a past entry");
    var back = Storage.Decode(Storage.Encode(j, null), null);
    Check(back.Learning != null && back.Learning.Read.Count == j.Learning.Read.Count && back.Learning.Summary == "You love the lake.", "what Fido learned is saved in the journal");
    var old = Storage.Decode(Storage.Encode(new Journal(), null), null); Check(old.Learning == null, "a journal Fido hasn't read has nothing learned");
    Check(Brain.RequestJson(sp, 900).Replace(" ","").Contains("\"max_tokens\":900"), "longer answers allowed for the summary");
    // The conversation under an entry.
    var tj = new Journal();
    var fe = new Entry{ When=new DateTime(2026,12,2,9,0,0), Text="What Fido has learned about you\n\nYou love the lake.", Source=Learn.Source };
    var o1 = new Entry{ When=new DateTime(2026,12,3,10,0,0), Text="Sam is my cousin.", Tags=new List<string>{"To Fido"} };
    var o2 = new Entry{ When=new DateTime(2026,12,4,10,0,0), Text="Recorded one.", Tags=new List<string>{"To Fido"}, Attachments=new List<Attachment>{ new Attachment() } };
    var o3 = new Entry{ When=new DateTime(2026,12,5,10,0,0), Text="Not to Fido." };
    tj.Entries.AddRange(new[]{ fe, o1, o2, o3 });
    Check(Learn.FoldableReplies(tj).Count == 1 && Learn.FoldableReplies(tj)[0] == o1, "only plain entries to Fido can move into the thread");
    Check(Learn.FoldReplies(tj) == 1 && !tj.Entries.Contains(o1) && tj.Entries.Contains(o2) && tj.Entries.Contains(o3), "moved one, kept the rest");
    Check(fe.FidoNotes.Count == 1 && fe.FidoNotes[0].FromUser && fe.FidoNotes[0].Text == "Sam is my cousin." && fe.FidoNotes[0].When == o1.When, "the reply keeps its text, date and time");
    fe.FidoNotes.Add(new FidoNote{ When=new DateTime(2026,12,3,10,5,0), Text="Thanks, Sam is your cousin. Noted.", Sources=new List<string>() });
    fe.FidoNotes.Insert(0, new FidoNote{ When=new DateTime(2026,12,3,11,0,0), Text="Later thought.", FromUser=false });
    var th = Thoughts.Thread(fe);
    Check(th.Count == 3 && th[0].FromUser && !th[1].FromUser && th[2].Text == "Later thought.", "thread is in time order");
    Check(Thoughts.Heading(th[0]) == "Your reply, Thursday, December 3, 2026, 10:00 AM" && Thoughts.Heading(th[1]) == "Fido's thoughts, Thursday, December 3, 2026, 10:05 AM", "headings say who and when: " + Thoughts.Heading(th[0]) + " | " + Thoughts.Heading(th[1]));
    Check(Thoughts.ThreadText(fe).StartsWith("Your reply, Thursday, December 3, 2026, 10:00 AM:\r\nSam is my cousin.\r\n\r\nFido's thoughts, "), "thread text");
    Check(Thoughts.ThreadText(new Entry()) == "", "no conversation: no text");
    var tp = Thoughts.Prompt(fe, new List<Related>(), new List<Lookup>(), DateTime.Now);
    Check(tp[1].Value.Contains("The conversation under this entry so far") && !tp[1].Value.Contains("Answer what they said"), "thread in the prompt; Fido spoke last");
    fe.FidoNotes.Add(new FidoNote{ When=new DateTime(2026,12,6,8,0,0), Text="Actually Sam moved.", FromUser=true });
    var rp = Thoughts.Prompt(fe, new List<Related>{ new Related{ Entry = new Entry{ When = new DateTime(2020,1,1), Text = "OLDRELATED" } } }, new List<Lookup>(), DateTime.Now, null, "- Monday: Romeo isn't my dog.", "Jodie");
    bool alternates = true; for (int ri = 2; ri < rp.Count; ri++) if (rp[ri].Key == rp[ri - 1].Key) alternates = false;
    Check(rp[0].Key == "system" && rp[0].Value.Contains("The user's name is Jodie.") && rp[0].Value.Contains("never call the user Fido") && alternates
        && rp[rp.Count - 1].Key == "user" && rp[rp.Count - 1].Value.StartsWith("Actually Sam moved.") && rp[rp.Count - 1].Value.Contains("Answer this message")
        && rp.Any(m => m.Key == "assistant") && rp[1].Value.Contains("Romeo isn't my dog") && !string.Join(" ", rp.Select(m => m.Value)).Contains("OLDRELATED"),
        "a reply is a real back-and-forth: " + string.Join(" || ", rp.Select(m => m.Key + ": " + m.Value.Replace("\n", " "))));
    Check(Learn.Answers(tj).Count == 3 && Learn.Answers(tj)[0].Text == "Actually Sam moved.", "replies in the thread count as what the user told Fido, newest first");
    // Links in every part of an entry, and in more than one way of writing them.
    var li = Links.In("Read https://en.wikipedia.org/wiki/Cat_(band). Also (https://b.org/x?y=1), www.example.com/a, example.org, and mail me at jo@example.com or see notes.txt and Dr.Smith.");
    Check(li.SequenceEqual(new[]{ "https://en.wikipedia.org/wiki/Cat_(band)", "https://b.org/x?y=1", "www.example.com/a", "example.org" }), "links found: " + string.Join(" | ", li));
    Check(Links.Address("www.example.com/a") == "https://www.example.com/a" && Links.Address("http://x.org") == "http://x.org", "addresses made openable");
    var le = new Entry{ When=DateTime.Now, Text="Save for later: https://saved.example.net/page" };
    le.FidoNotes.Add(new FidoNote{ When=DateTime.Now, Text="That's about cats.", Sources=new List<string>{ "Wikipedia, Cat: https://en.wikipedia.org/wiki/Cat" } });
    le.FidoNotes.Add(new FidoNote{ When=DateTime.Now.AddMinutes(1), Text="Also see mysite.com/me", FromUser=true });
    var ll = Links.InEntry(le, new Journal());
    Check(ll.Count == 3 && ll[0] == "https://saved.example.net/page" && ll.Contains("https://en.wikipedia.org/wiki/Cat") && ll.Contains("mysite.com/me"), "links in the entry, Fido's sources and your replies: " + string.Join(" | ", ll));
    // Moving an entry into a conversation by hand.
    var mj = new Journal();
    var host = new Entry{ When=new DateTime(2026,12,2,9,0,0), Text="Host entry" };
    var lone = new Entry{ When=new DateTime(2026,12,3,10,0,0), Text="  A reply that stood alone.  ", Feeling="Happy" };
    var withAtt = new Entry{ When=new DateTime(2026,12,4,10,0,0), Text="Has a recording", Attachments=new List<Attachment>{ new Attachment() } };
    var withQuote = new Entry{ When=new DateTime(2026,12,5,10,0,0), Text="Has a quote", QuoteIds=new List<string>{ "q" } };
    var fidos = new Entry{ When=new DateTime(2026,12,6,10,0,0), Text="Summary", Source=Learn.Source };
    mj.Entries.AddRange(new[]{ host, lone, withAtt, withQuote, fidos });
    Check(Thoughts.CannotMove(withAtt) != null && Thoughts.CannotMove(withQuote) != null && Thoughts.CannotMove(fidos) != null && Thoughts.CannotMove(new Entry()) != null && Thoughts.CannotMove(lone) == null, "entries that would lose something can't move");
    Check(Thoughts.MoveIntoThread(mj, lone, lone, false) != null && Thoughts.MoveIntoThread(mj, withAtt, host, false) != null && mj.Entries.Count == 5, "refusals change nothing");
    Check(Thoughts.LeftBehind(lone) == "how you were feeling", "says what stays behind");
    Check(Thoughts.MoveIntoThread(mj, lone, host, false) == null && !mj.Entries.Contains(lone) && host.FidoNotes.Count == 1, "moved into the conversation");
    Check(host.FidoNotes[0].FromUser && host.FidoNotes[0].Text == "A reply that stood alone." && host.FidoNotes[0].When == lone.When, "keeps its words, date and time, as your reply");
    var fi2 = new Entry{ When=new DateTime(2026,12,7,9,0,0), Text="Said by Fido" }; mj.Entries.Add(fi2);
    Thoughts.MoveIntoThread(mj, fi2, host, true);
    Check(!host.FidoNotes.Last().FromUser, "can be moved in as Fido's thought");
    var rt = Storage.Decode(Storage.Encode(tj, null), null);
    Check(rt.Entries.First(e => Learn.IsFidos(e)).FidoNotes.Count(m => m.FromUser) == 2, "who wrote each message is saved");
    return fails;
  }
}
