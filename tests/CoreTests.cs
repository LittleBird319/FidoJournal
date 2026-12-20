using System; using System.IO; using System.Linq; using System.Collections.Generic; using Fido;
static class CoreTests {
  static int fails = 0;
  static void Check(bool ok, string what){ Console.WriteLine((ok?"PASS ":"FAIL ")+what); if(!ok) fails++; }
  static int Main(){
    // Dates and times, the user's way.
    Check(DateText.Date(new DateTime(2005,7,4)) == "Monday, July 4, 2005", "date written out");
    Check(DateText.Time(new DateTime(1,1,1,0,0,0)) == "12:00 AM" && DateText.Time(new DateTime(1,1,1,21,5,0)) == "9:05 PM", "times without seconds");
    TimeSpan t; DateTime d;
    Check(DateText.TryTime("6:15\u202fPM", out t) && t == new TimeSpan(18,15,0), "Momento's narrow space before PM");
    Check(DateText.TryTime("12:30 am", out t) && t == new TimeSpan(0,30,0), "12:30 AM is just after midnight");
    Check(!DateText.TryTime("13:00 PM", out t) && !DateText.TryTime("I left at 9:00 PM", out t), "not a time on its own");
    Check(DateText.TryDate("Monday, July 4, 2005", DateTime.Today, out d) && d == new DateTime(2005,7,4), "long date");
    Check(DateText.TryDate("31 December 2024", DateTime.Today, out d) && d == new DateTime(2024,12,31), "day-first date");
    Check(DateText.TryDate("7/4/2005", DateTime.Today, out d) && d == new DateTime(2005,7,4), "numeric date");
    Check(!DateText.TryDate("February 30, 2024", DateTime.Today, out d), "impossible date refused");
    Check(!DateText.TryWrittenDate("Yesterday", out d) && DateText.TryDate("yesterday", new DateTime(2026,12,19), out d) && d == new DateTime(2026,12,18), "words count when typed, not in files");
    Check(!DateText.TryWrittenDate("May the force be with you, 2024", out d), "a sentence isn't a date");
    Check(DateText.Count(1,"entry","entries") == "1 entry" && DateText.Count(2349,"entry","entries") == "2,349 entries", "no plural for one");
    // Going to a date with parts left out.
    int py, pm, pd;
    Check(DateText.TryPartial("March 19", out py, out pm, out pd) == DateText.Partial.MonthDay && pm == 3 && pd == 19, "March 19 is a day without a year");
    Check(DateText.TryPartial("3/19", out py, out pm, out pd) == DateText.Partial.MonthDay && pm == 3 && pd == 19, "3/19 is a day without a year");
    Check(DateText.TryPartial("19 March", out py, out pm, out pd) == DateText.Partial.MonthDay, "19 March too");
    Check(DateText.TryPartial("March 2019", out py, out pm, out pd) == DateText.Partial.MonthYear && py == 2019 && pm == 3, "March 2019 is a month");
    Check(DateText.TryPartial("2019", out py, out pm, out pd) == DateText.Partial.Year && py == 2019, "2019 is a year");
    Check(DateText.TryPartial("march", out py, out pm, out pd) == DateText.Partial.Month && pm == 3, "March alone is a month");
    Check(DateText.TryPartial("March 19, 2019", out py, out pm, out pd) == DateText.Partial.None, "a whole date isn't partial");
    Check(DateText.TryPartial("February 30", out py, out pm, out pd) == DateText.Partial.None && DateText.TryPartial("hello", out py, out pm, out pd) == DateText.Partial.None, "nonsense isn't a date");
    Check(DateText.TryDate("March 19", new DateTime(2026,12,19), out d) && d == new DateTime(2026,3,19), "typing a date without a year in an entry means this year");
    Check(!DateText.TryWrittenDate("March 19", out d), "but a file's line saying March 19 isn't a date heading");
    // Saying what you're doing.
    Check(new Entry{ Doing="Playing a game", DoingDetail="Stardew Valley" }.DoingText() == "Playing Stardew Valley", "Playing Stardew Valley");
    Check(new Entry{ Doing="Reading a book", DoingDetail="Wizard's First Rule by Terry Goodkind" }.DoingText() == "Reading Wizard's First Rule by Terry Goodkind", "Reading a book");
    Check(new Entry{ Doing="Watching TV", DoingDetail="The Twilight Zone" }.DoingText() == "Watching The Twilight Zone", "Watching TV");
    Check(new Entry{ Doing="Playing a game" }.DoingText() == "Playing a game", "no game typed");
    Check(new Entry{ Doing="Other", DoingDetail="Walking Biscuit" }.DoingText() == "Walking Biscuit", "Other says just what was typed");
    var lm = new Entry{ Doing="Listening to music", DoingDetail="Dreams by Fleetwood Mac", Music="Dreams by Fleetwood Mac" };
    Check(lm.DoingText() == "Listening to Dreams by Fleetwood Mac" && lm.MusicText() == "", "music isn't said twice");
    Check(new Entry{ Doing="Playing a game", DoingDetail="Package Hero", Music="Dreams" }.MusicText() == "Dreams", "music shown with other activities");
    Check(MusicFinder.Describe("Dreams\tFleetwood Mac\tSpotify.exe\r\n") == "Dreams by Fleetwood Mac" && MusicFinder.Describe("Some video\t\tchrome") == "Some video" && MusicFinder.Describe("") == null, "music found is written naturally");
    // Fingerprints.
    var w = new DateTime(2024,12,31,6,15,0);
    Check(Fingerprint.Of(w, "I\u2019m  here.\n") == Fingerprint.Of(w, "i'm here."), "same entry with different quote marks and spacing");
    Check(Fingerprint.Of(w, "a") != Fingerprint.Of(w.AddMinutes(1), "a"), "different time, different entry");
    Check(Fingerprint.Similar("Watching the Twilight Zone marathon today with Sam.", "Watching the Twilight Zone marathon today with Sam. It was fun."), "one copy holds the other");
    Check(!Fingerprint.Similar("I went to the store for milk.", "Biscuit ran out the door again this morning."), "different entries aren't similar");
    // Quotes.
    string q, a;
    Check(Quotes.TrySplit("\u201cOnly a fool walks into the future backward.\u201d Terry Goodkind", out q, out a) && q == "Only a fool walks into the future backward." && a == "Terry Goodkind", "quote and author split");
    Check(!Quotes.TrySplit("He said \u201chi\u201d to me.", out q, out a), "an entry with a quote in it isn't a quote");
    // Fillers.
    Check(Fillers.Remove("Um, I went to the, uh, store.", null) == "I went to the store.", "fillers removed: " + Fillers.Remove("Um, I went to the, uh, store.", null));
    Check(Fillers.Remove("So um I think her umbrella is here.", null) == "So I think her umbrella is here.", "whole words only: " + Fillers.Remove("So um I think her umbrella is here.", null));
    Check(Fillers.Remove("It was fine. Uh, then we left.", null) == "It was fine. Then we left.", "new sentence capitalized: " + Fillers.Remove("It was fine. Uh, then we left.", null));
    // A Word diary's paragraphs (made-up entries).
    var paras = new List<string>{ "Some title at the top", "Monday, July 4, 2005", "9:00 AM", "Fireworks tonight.", "", "Tuesday, July 5, 2005", "Rainy day.", "", "7:30 PM", "Later the same day.", "Wednesday, January 1, 2003", "11:00 PM", "\u201cOnly a fool walks into the future backward.\u201d Terry Goodkind" };
    var wr = WordReader.FromParagraphs(paras, new TimeSpan(12,0,0));
    Check(wr.Entries.Count == 4, "four made-up Word entries (" + wr.Entries.Count + ")");
    Check(wr.Entries[0].When == new DateTime(2005,7,4,9,0,0) && wr.Entries[0].Text == "Fireworks tonight.", "date, time and text");
    Check(wr.Entries[1].TimeGuessed && wr.Entries[1].When == new DateTime(2005,7,5,12,0,0), "no time: default used and marked");
    Check(wr.Entries[2].When == new DateTime(2005,7,5,19,30,0) && wr.Entries[2].Text == "Later the same day.", "a time after a blank line starts another entry that day");
    Check(wr.Entries[3].LooksLikeQuote && wr.Entries.Count(e => e.LooksLikeQuote) == 1, "quote found");
    // A Momento export (made up).
    string momText = "5 July 2005\n=========\n\n6:15\u202fAM\nMorning walk.\nTags: Walks, Biscuit\n\n8:00 PM\nDinner.\nI got home at\n9:00 PM\n\n4 July 2005\n=========\n\n12:02 PM\nPicnic.\n";
    var mom = MomentoReader.Read(momText);
    Check(mom.Entries.Count == 3, "three made-up Momento entries (" + mom.Entries.Count + ")");
    Check(mom.Entries[0].Tags.SequenceEqual(new[]{"Walks","Biscuit"}) && mom.Entries[0].Text == "Morning walk.", "tags taken off the text");
    Check(mom.Entries[1].Text == "Dinner.\nI got home at\n9:00 PM" && mom.PossibleStarts.Count == 1, "a time under writing stays writing and is flagged");
    var word = wr;
    // Merging: never duplicates.
    var j = new Journal();
    var r1 = Importer.Merge(j, word.Entries); var r2 = Importer.Merge(j, word.Entries);
    Check(r1.Added == 4 && r2.Added == 0 && r2.Duplicates == 4, "Word import twice adds nothing the second time");
    var m1 = Importer.Merge(j, mom.Entries); var m2 = Importer.Merge(j, mom.Entries);
    Check(m1.Added == 3 && m2.Added == 0 && m2.Duplicates == 3, "Momento import twice adds nothing the second time");
    var c0 = new Candidate { When = new DateTime(2005,7,6,10,0,0), Text = "We went to the lake and Biscuit swam after the ducks all afternoon." };
    Importer.Merge(j, new[]{ c0 });
    var copy = new Candidate { When = c0.When, Text = "  " + c0.Text + "  " };
    var longer = new Candidate { When = c0.When.AddMinutes(3), Text = c0.Text + " And one more line." };
    var r3 = Importer.Merge(j, new[]{ copy, longer });
    Check(r3.Duplicates == 1 && r3.Similar.Count == 1 && r3.Added == 0, "exact copy skipped, near copy held for the user");
    var qe = j.Entries.First(e => Quotes.TrySplit(e.Text, out q, out a));
    int before = j.Entries.Count; var made = Importer.MakeQuote(j, qe);
    Check(made != null && j.Quotes.Count == 1 && j.Entries.Count == before - 1 && made.Added.Year == 2003, "quote made from imported entry");
    // Saving, with and without a password.
    string tmp = Path.Combine(Path.GetTempPath(), "fido-test-" + Guid.NewGuid().ToString("N") + ".fido");
    Storage.Save(j, tmp, null);
    var back = Storage.Load(tmp, null);
    Check(back.Entries.Count == j.Entries.Count && back.Entries.Select(e=>e.Fingerprint).OrderBy(x=>x).SequenceEqual(j.Entries.Select(e=>e.Fingerprint).OrderBy(x=>x)), "saved and read back the same");
    Check(back.Entries.First(e => e.When == new DateTime(2005,7,4,9,0,0)).Text == "Fireworks tonight.", "text survives saving");
    Storage.Save(j, tmp, "dog biscuit");
    Check(Storage.IsLocked(tmp) && !File.ReadAllText(tmp).Contains("Fireworks"), "locked file hides the writing");
    try { Storage.Load(tmp, "cat"); Check(false, "wrong journal password refused"); } catch (WrongPasswordException) { Check(true, "wrong journal password refused"); }
    try { Storage.Load(tmp, null); Check(false, "journal password asked for"); } catch (PasswordNeededException) { Check(true, "journal password asked for"); }
    Check(Storage.Load(tmp, "dog biscuit").Entries.Count == j.Entries.Count, "right password opens it");
    var bytes = File.ReadAllBytes(tmp); bytes[bytes.Length/2] ^= 1; File.WriteAllBytes(tmp, bytes);
    try { Storage.Load(tmp, "dog biscuit"); Check(false, "damaged file noticed"); } catch (WrongPasswordException) { Check(true, "damaged file noticed, never read wrongly"); }
    // Saving again with the same password is quick (keys kept), and still opens; a new password still works.
    var sw = System.Diagnostics.Stopwatch.StartNew();
    for (int i = 0; i < 5; i++) Storage.Save(j, tmp, "dog biscuit");
    Check(sw.ElapsedMilliseconds < 3000 && Storage.Load(tmp, "dog biscuit").Entries.Count == j.Entries.Count, "five locked saves in " + sw.ElapsedMilliseconds + " ms, and it opens");
    var f1 = File.ReadAllBytes(tmp); Storage.Save(j, tmp, "dog biscuit"); var f2 = File.ReadAllBytes(tmp);
    Check(!f1.SequenceEqual(f2), "every save is locked differently (fresh IV)");
    Storage.Save(j, tmp, "new bone");
    Check(Storage.Load(tmp, "new bone").Entries.Count == j.Entries.Count, "changed password opens");
    try { Storage.Load(tmp, "dog biscuit"); Check(false, "old password no longer opens"); } catch (WrongPasswordException) { Check(true, "old password no longer opens"); }
    File.Delete(tmp);
    Check(!File.Exists(tmp + ".saving") && !File.Exists(tmp + ".old"), "no leftover temporary files");
    // Backups keep the newest few.
    var app = new AppSettings { BackupFolder = Path.Combine(Path.GetTempPath(), "fido-bk-" + Guid.NewGuid().ToString("N")), BackupsKept = 2 };
    string jf = Path.Combine(Path.GetTempPath(), "Bk Test.fido"); Storage.Save(j, jf, null);
    for (int i = 0; i < 3; i++) { Storage.Backup(app, jf); System.Threading.Thread.Sleep(1100); }
    Check(Directory.GetFiles(app.BackupFolder).Length == 2, "backups keep the newest " + app.BackupsKept);
    fails += SampleFiles.Run();
    fails += CalendarTests.Run();
    fails += ConnectionTests.Run();
    fails += EmailTests.Run();
    fails += ThoughtTests.Run();
    fails += LearnTests.Run();
    Console.WriteLine(fails == 0 ? "ALL PASSED" : fails + " FAILED");
    return fails;
  }
}
