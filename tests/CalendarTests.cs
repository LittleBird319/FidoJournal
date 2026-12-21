using System; using System.IO; using System.Linq; using System.Collections.Generic; using Fido;
static class CalendarTests {
  static int fails = 0;
  static void Check(bool ok, string what){ Console.WriteLine((ok?"PASS ":"FAIL ")+what); if(!ok) fails++; }
  static FoundEvent One(string text, DateTime w){ var f = EventFinder.Find(text, w, w); return f.Count == 1 ? f[0] : null; }
  public static int Run(){
    var w = new DateTime(2026,12,19,9,0,0);
    var f = One("Biscuit has a grooming appointment at 10:00 AM on December 30.", w);
    Check(f != null && f.Title == "Biscuit has a grooming appointment" && f.When == new DateTime(2026,12,30,10,0,0), "grooming appointment found");
    f = One("I have a dentist appointment on the 23rd at 2:30 pm.", w);
    Check(f != null && f.When == new DateTime(2026,12,23,14,30,0) && f.Title == "I have a dentist appointment", "the 23rd at 2:30 pm");
    f = One("Mom is coming tomorrow at noon.", w); Check(f != null && f.When == new DateTime(2026,12,20,12,0,0), "tomorrow at noon");
    f = One("The party is on Saturday, December 26 at 6:30 p.m. at Mom's house.", w);
    Check(f != null && f.When == new DateTime(2026,12,26,18,30,0) && f.Title == "The party is at Mom's house", "p.m. with dots: " + (f == null ? "none" : f.Title));
    f = One("The concert is 1/8 at 7 PM.", w); Check(f != null && f.When == new DateTime(2027,1,8,19,0,0), "1/8 next year");
    f = One("Tournament in two weeks.", w); Check(f != null && f.Date == new DateTime(2027,1,2) && f.Time == null, "in two weeks, no time");
    f = One("I'm going to the store next Tuesday.", w); Check(f != null && f.Date == new DateTime(2026,12,22), "next Tuesday");
    Check(EventFinder.Find("We went to the vet on Friday.", w, w).Count == 0, "the past isn't a plan");
    Check(EventFinder.Find("I played Stardew Valley for 3 hours today.", w, w).Count == 0, "today with no time isn't a plan");
    Check(EventFinder.Find("I saw Mom on March 3.", w, w).Count == 0, "a date more than half a year off with no year is skipped");
    Check(EventFinder.Find("Dinner was at 6 PM on December 18.", w, w).Count == 0, "yesterday's dinner isn't offered");
    Check(EventFinder.Find("Remember to call the bank by 5pm today.", w, new DateTime(2026,12,19,18,0,0)).Count == 0, "already passed today isn't offered");
    Check(EventFinder.Find("Dr. Smith on December 28 at 9 AM.", w, w).Count == 1, "Dr. doesn't split the sentence");
    // Repeating.
    var weekly = new CalendarEvent { Start = new DateTime(2026,12,1,18,0,0), Repeat = Repeats.Weekly };
    Check(weekly.NextOccurrence(new DateTime(2026,12,19)) == new DateTime(2026,12,22,18,0,0), "every week: next Tuesday");
    var monthly = new CalendarEvent { Start = new DateTime(2026,1,31,9,0,0), Repeat = Repeats.Monthly };
    Check(monthly.NextOccurrence(new DateTime(2026,2,1)) == new DateTime(2026,2,28,9,0,0) && monthly.NextOccurrence(new DateTime(2026,3,1)) == new DateTime(2026,3,31,9,0,0), "the 31st in short months, and back to the 31st");
    var yearly = new CalendarEvent { Start = new DateTime(2024,2,29), AllDay = true, Repeat = Repeats.Yearly };
    Check(yearly.NextOccurrence(new DateTime(2025,1,1)) == new DateTime(2025,2,28) && yearly.NextOccurrence(new DateTime(2027,6,1)) == new DateTime(2028,2,29), "February 29th every year");
    var weekdays = new CalendarEvent { Start = new DateTime(2026,12,14,7,0,0), Repeat = Repeats.Weekdays };
    Check(weekdays.NextOccurrence(new DateTime(2026,12,19,8,0,0)) == new DateTime(2026,12,21,7,0,0), "weekdays skip the weekend");
    var once = new CalendarEvent { Start = new DateTime(2026,12,1,9,0,0) };
    Check(once.NextOccurrence(new DateTime(2026,12,19)) == null, "a past one-time event has no next time");
    var allDay = new CalendarEvent { Start = new DateTime(2026,12,19), AllDay = true };
    Check(allDay.NextOccurrence(new DateTime(2026,12,19,15,0,0)) == new DateTime(2026,12,19), "an all-day event counts all day");
    // Reminders that keep asking until answered.
    var app = new AppSettings();
    var d = new CalendarData();
    var groom = new CalendarEvent { Title = "Grooming", Start = new DateTime(2026,12,30,10,0,0), Reminders = new List<string>{ RemindWhen.MorningOf, RemindWhen.HourBefore } };
    d.Events.Add(groom);
    Check(Calendar.Due(d, app, new DateTime(2026,12,30,7,59,0)).Count == 0, "nothing before the morning reminder");
    var due = Calendar.Due(d, app, new DateTime(2026,12,30,8,0,0));
    Check(due.Count == 1 && due[0].When == RemindWhen.MorningOf, "morning reminder at 8:00 AM");
    Check(Calendar.Due(d, app, new DateTime(2026,12,30,8,30,0)).Count == 1, "still there until it's answered");
    Calendar.Answer(d, due[0], app, new DateTime(2026,12,30,8,30,0));
    Check(Calendar.Due(d, app, new DateTime(2026,12,30,8,45,0)).Count == 0, "answered");
    due = Calendar.Due(d, app, new DateTime(2026,12,30,9,0,0));
    Check(due.Count == 1 && due[0].When == RemindWhen.HourBefore, "one hour before");
    Calendar.Snooze(d, due[0], TimeSpan.FromMinutes(10), new DateTime(2026,12,30,9,0,0));
    Check(Calendar.Due(d, app, new DateTime(2026,12,30,9,5,0)).Count == 0 && Calendar.Due(d, app, new DateTime(2026,12,30,9,10,0)).Count == 1, "snooze ten minutes");
    Calendar.MarkDone(d, Calendar.Due(d, app, new DateTime(2026,12,30,9,10,0))[0], app, new DateTime(2026,12,30,9,10,0));
    Check(Calendar.Due(d, app, new DateTime(2026,12,30,11,0,0)).Count == 0 && groom.Done.Count == 1, "done means no more reminders for it");
    // A week and two days before, in the morning (for setting up rides).
    var ride = new CalendarData(); var concert = new CalendarEvent { Title = "Concert", Start = new DateTime(2027,1,15,19,0,0), Reminders = new List<string>{ RemindWhen.WeekBefore, RemindWhen.TwoDaysBefore } };
    ride.Events.Add(concert);
    Check(concert.AlertTime(concert.Start, RemindWhen.WeekBefore, app) == new DateTime(2027,1,8,8,0,0) && concert.AlertTime(concert.Start, RemindWhen.TwoDaysBefore, app) == new DateTime(2027,1,13,8,0,0), "a week before and two days before, at 8:00 AM");
    Check(Calendar.Due(ride, app, new DateTime(2027,1,8,7,59,0)).Count == 0, "not before a week ahead");
    var wk = Calendar.Due(ride, app, new DateTime(2027,1,8,8,0,0)); Check(wk.Count == 1 && wk[0].When == RemindWhen.WeekBefore, "a week ahead it reminds");
    Calendar.Answer(ride, wk[0], app, new DateTime(2027,1,8,8,1,0));
    Check(Calendar.Due(ride, app, new DateTime(2027,1,12,9,0,0)).Count == 0, "quiet in between");
    var two = Calendar.Due(ride, app, new DateTime(2027,1,13,8,0,0)); Check(two.Count == 1 && two[0].When == RemindWhen.TwoDaysBefore, "and again two days ahead");
    // Missed while Fido was closed: shown when it opens, up to a day after.
    var missed = new CalendarData(); missed.Events.Add(new CalendarEvent { Title = "Call", Start = new DateTime(2026,12,30,10,0,0), Reminders = new List<string>{ RemindWhen.MorningOf, RemindWhen.AtTime } });
    var late = Calendar.Due(missed, app, new DateTime(2026,12,30,15,0,0));
    Check(late.Count == 1 && late[0].When == RemindWhen.AtTime, "a missed reminder shows once, the latest one");
    Check(Calendar.Due(missed, app, new DateTime(2027,1,2,9,0,0)).Count == 0, "days late, it's let go");
    // A repeating reminder comes back next time.
    var pills = new CalendarData(); pills.Events.Add(new CalendarEvent { Title = "Feed Biscuit", Start = new DateTime(2026,12,1,8,0,0), Repeat = Repeats.Daily, Reminders = new List<string>{ RemindWhen.AtTime } });
    var p1 = Calendar.Due(pills, app, new DateTime(2026,12,19,8,0,0)); Check(p1.Count == 1 && p1[0].Occurrence == new DateTime(2026,12,19,8,0,0), "today's daily reminder");
    Calendar.MarkDone(pills, p1[0], app, new DateTime(2026,12,19,8,1,0));
    Check(Calendar.Due(pills, app, new DateTime(2026,12,19,20,0,0)).Count == 0 && Calendar.Due(pills, app, new DateTime(2026,12,20,8,0,0)).Count == 1, "and tomorrow's comes");
    Check(Calendar.Upcoming(d, new DateTime(2026,12,20)).Count == 1 && Calendar.Upcoming(d, new DateTime(2026,12,31)).Count == 0, "upcoming list");
    // The calendar file is locked to this Windows account.
    try
    {
      string cf = Path.Combine(Path.GetTempPath(), "fido-cal-" + Guid.NewGuid().ToString("N") + ".dat");
      Calendar.Save(d, cf);
      Check(!File.ReadAllText(cf).Contains("Grooming") && Calendar.Load(cf).Events[0].Title == "Grooming", "calendar file saved locked and read back");
      File.Delete(cf);
    }
    catch (Exception ex) { Console.WriteLine("(calendar file test skipped here: " + ex.GetType().Name + ")"); }
    // Weather.
    string wj = "{\"latitude\":43.4,\"current_units\":{\"temperature_2m\":\"°F\"},\"current\":{\"time\":\"2026-12-19T13:15\",\"interval\":900,\"temperature_2m\":34.4,\"apparent_temperature\":27.1,\"weather_code\":71,\"wind_speed_10m\":8.2,\"relative_humidity_2m\":80}}";
    Check(Weather.Describe(wj, false) == "34 degrees and light snow, feels like 27 degrees", "weather said simply: " + Weather.Describe(wj, false));
    string wj2 = "{\"current\":{\"temperature_2m\":1.2,\"apparent_temperature\":0.5,\"weather_code\":3,\"wind_speed_10m\":22}}";
    Check(Weather.Describe(wj2, true) == "1 degree Celsius and cloudy, windy (22 kilometers an hour)", "one degree, not one degrees: " + Weather.Describe(wj2, true));
    var places = Weather.ParsePlaces("{\"results\":[{\"id\":1,\"name\":\"Springfield\",\"latitude\":39.8,\"longitude\":-89.6,\"country\":\"United States\",\"admin1\":\"Illinois\"},{\"id\":2,\"name\":\"Springfield\",\"latitude\":37.2,\"longitude\":-93.3,\"country\":\"United States\",\"admin1\":\"Missouri\"}],\"generationtime_ms\":0.5}");
    Check(places.Count == 2 && places[1].ToString() == "Springfield, Missouri, United States" && places[0].Latitude == 39.8, "towns found");
    Check(Weather.ParsePlaces("{\"generationtime_ms\":0.3}").Count == 0, "no towns found");
    // Speech engine text tidying.
    Check(SpeechToText.Tidy(" Hello there.\n [BLANK_AUDIO]\n How are you?\n") == "Hello there. How are you?", "speech lines joined, noise markers dropped");
    // Recordings locked with the journal's password.
    string jf = Path.Combine(Path.GetTempPath(), "fido-media-" + Guid.NewGuid().ToString("N") + ".fido");
    string src = Path.GetTempFileName(); File.WriteAllBytes(src, System.Text.Encoding.ASCII.GetBytes("RIFF....WAVEfake audio"));
    var a = Media.Add(jf, "bone", src, "Recording");
    var stored = File.ReadAllBytes(Path.Combine(Media.Folder(jf), a.File));
    bool temp; var play = Media.Playable(jf, "bone", a, out temp);
    Check(a.Locked && !System.Text.Encoding.ASCII.GetString(stored).Contains("fake audio") && temp && File.ReadAllText(play).Contains("fake audio"), "recording locked, and unlocked only to play");
    File.Delete(play);
    var j = new Journal(); j.Entries.Add(new Entry { Attachments = new List<Attachment>{ a } });
    Media.Relock(jf, j, "bone", null);
    Check(!a.Locked && File.ReadAllText(Path.Combine(Media.Folder(jf), a.File)).Contains("fake audio"), "password removed: recording unlocked too");
    Check(Media.Missing(jf, j).Count == 0, "nothing missing");
    File.Delete(Path.Combine(Media.Folder(jf), a.File));
    Check(Media.Missing(jf, j).Count == 1, "a missing recording is noticed");
    Directory.Delete(Media.Folder(jf), true);
    var back = Storage.Decode(Storage.Encode(j, null), null);
    Check(back.Entries[0].Attachments.Count == 1 && back.Entries[0].Attachments[0].Name == "Recording", "attachments saved with the entry");
    // 3.2: reminders on their own.
    var qnow = new DateTime(2026, 12, 21, 10, 0, 0);
    Func<string, string> Q = text => { string qw; DateTime t; return QuickReminder.Parse(text, qnow, out qw, out t) ? qw + " @ " + t.ToString("yyyy-MM-dd HH:mm") : "none"; };
    Check(Q("in 20 minutes, check the laundry") == "Check the laundry @ 2026-12-21 10:20", Q("in 20 minutes, check the laundry"));
    Check(Q("Check the laundry in twenty minutes") == "Check the laundry @ 2026-12-21 10:20", Q("Check the laundry in twenty minutes"));
    Check(Q("remind me to feed the dog in an hour and a half") == "Feed the dog @ 2026-12-21 11:30", Q("remind me to feed the dog in an hour and a half"));
    Check(Q("in half an hour stretch") == "Stretch @ 2026-12-21 10:30", Q("in half an hour stretch"));
    Check(Q("in 2 hours call Chris") == "Call Chris @ 2026-12-21 12:00", Q("in 2 hours call Chris"));
    Check(Q("take dinner out at 4") == "Take dinner out @ 2026-12-21 16:00", Q("take dinner out at 4"));
    Check(Q("take pills at 9 am") == "Take pills @ 2026-12-22 09:00", Q("take pills at 9 am"));
    Check(Q("tomorrow at 9 AM, call the vet") == "Call the vet @ 2026-12-22 09:00", Q("tomorrow at 9 AM, call the vet"));
    Check(Q("tonight at 8 watch the show") == "Watch the show @ 2026-12-21 20:00", Q("tonight at 8 watch the show"));
    Check(Q("Friday at 2:30 pm haircut") == "Haircut @ 2026-12-25 14:30", Q("Friday at 2:30 pm haircut"));
    Check(Q("call the vet") == "none" && Q("in 20 minutes") == "none" && Q("") == "none", "no time, or nothing to remember, is refused");
    Check(QuickReminder.WhenSaid(new DateTime(2026,12,21,16,0,0), qnow) == "at 4:00 PM today" && QuickReminder.WhenSaid(new DateTime(2026,12,22,9,0,0), qnow) == "at 9:00 AM tomorrow", "when said");
    var hr = new CalendarEvent { Title = "Drink water", Start = new DateTime(2026,12,20,8,0,0), Repeat = Repeats.Hourly, JustReminder = true, Reminders = new List<string>{ RemindWhen.AtTime } };
    Check(hr.NextOccurrence(qnow.AddMinutes(5)) == new DateTime(2026,12,21,11,0,0), "hourly next");
    var qd = new CalendarData(); qd.Events.Add(hr);
    var qapp = new AppSettings();
    var qdue = Calendar.Due(qd, qapp, qnow.AddMinutes(2));
    Check(qdue.Count == 1 && qdue[0].Occurrence == qnow, "hourly reminder due now");
    Calendar.Answer(qd, qdue[0], qapp, qnow.AddMinutes(2));
    Check(Calendar.Due(qd, qapp, qnow.AddMinutes(30)).Count == 0 && Calendar.Due(qd, qapp, qnow.AddMinutes(61)).Count == 1, "answered, then due again the next hour");
    Check(Calendar.Upcoming(qd, qnow).Count == 0 && Calendar.Upcoming(qd, qnow, true).Count == 1, "reminders stay out of the calendar");
    return fails;
  }
}
