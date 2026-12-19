// Fido - its own sounds, built into Fido.exe. Each plays before Fido speaks, so they never talk over each other.

using System;
using System.IO;
using System.Media;

namespace Fido
{
    public enum Sound { Startup, RecordStart, RecordStop, Saved, Words, Event, Reminder, Problem }

    public static class Sounds
    {
        /// <summary>Turned off in Settings.</summary>
        public static bool Off;

        static Stream Resource(Sound s)
        {
            return typeof(Sounds).Assembly.GetManifestResourceStream("Fido.Sounds." + s.ToString().ToLowerInvariant() + ".wav");
        }

        /// <summary>Plays a sound and waits for it to finish (they're all short).</summary>
        public static void Play(Sound s) { Play(s, true); }

        public static void Play(Sound s, bool wait)
        {
            if (Off) return;
            try
            {
                var stream = Resource(s);
                if (stream == null) return;
                var p = new SoundPlayer(stream);
                if (wait) { p.PlaySync(); p.Dispose(); stream.Dispose(); }
                else p.Play();
            }
            catch { }
        }

        public static bool Has(Sound s) { using (var st = Resource(s)) return st != null && st.Length > 1000; }
    }
}
