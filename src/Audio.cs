// Fido - recording from the microphone and playing recordings, with Windows' own sound system (MCI).
// Recordings are 16,000 samples a second, mono: exactly what the speech engine wants, and small (about 2 MB a minute).

using System;
using System.IO;
using System.Media;
using System.Runtime.InteropServices;
using System.Text;

namespace Fido
{
    public static class Audio
    {
        [DllImport("winmm.dll", CharSet = CharSet.Unicode)]
        static extern int mciSendString(string command, StringBuilder returnValue, int returnLength, IntPtr callback);
        [DllImport("winmm.dll", CharSet = CharSet.Unicode)]
        static extern bool mciGetErrorString(int error, StringBuilder text, int length);

        static void Mci(string command)
        {
            int r = mciSendString(command, null, 0, IntPtr.Zero);
            if (r != 0)
            {
                var sb = new StringBuilder(256);
                mciGetErrorString(r, sb, sb.Capacity);
                throw new InvalidOperationException(sb.Length > 0 ? sb.ToString() : "Windows sound error " + r);
            }
        }

        static string MciQuery(string command)
        {
            var sb = new StringBuilder(256);
            return mciSendString(command, sb, sb.Capacity, IntPtr.Zero) == 0 ? sb.ToString() : "";
        }

        public static bool Recording { get; private set; }
        static DateTime _started;

        public static void StartRecording()
        {
            if (Recording) return;
            try { mciSendString("close fidorec", null, 0, IntPtr.Zero); } catch { }
            Mci("open new type waveaudio alias fidorec");
            try
            {
                // The speech format; if this microphone won't take it, the normal format is used and converted later.
                try { Mci("set fidorec bitspersample 16 samplespersec 16000 channels 1 bytespersec 32000 alignment 2"); } catch { }
                Mci("record fidorec");
            }
            catch { try { mciSendString("close fidorec", null, 0, IntPtr.Zero); } catch { } throw; }
            Recording = true;
            _started = DateTime.Now;
        }

        /// <summary>Stops recording and saves it as a WAV file. Returns the file, and how long it was.</summary>
        public static string StopRecording(out TimeSpan length)
        {
            length = DateTime.Now - _started;
            if (!Recording) return null;
            Recording = false;
            // MCI can't save to some long or unusual paths, so it saves to a short temporary name first.
            string temp = Path.Combine(Path.GetTempPath(), "fido" + Guid.NewGuid().ToString("N").Substring(0, 8) + ".wav");
            try
            {
                Mci("stop fidorec");
                Mci("save fidorec \"" + temp + "\"");
            }
            finally { try { mciSendString("close fidorec", null, 0, IntPtr.Zero); } catch { } }
            return temp;
        }

        public static void CancelRecording()
        {
            if (!Recording) return;
            Recording = false;
            try { mciSendString("stop fidorec", null, 0, IntPtr.Zero); mciSendString("close fidorec", null, 0, IntPtr.Zero); } catch { }
        }

        // ---- playing ----

        static string _playingTemp;
        public static bool Playing { get { return MciQuery("status fidoplay mode") == "playing"; } }

        /// <summary>Plays a recording or audio file. Falls back to the file's own program if Windows' player can't open it.</summary>
        public static void Play(string file, bool temporary)
        {
            StopPlaying();
            try
            {
                Mci("open \"" + file + "\" type mpegvideo alias fidoplay");
                Mci("play fidoplay");
                if (temporary) _playingTemp = file;
            }
            catch
            {
                try { mciSendString("close fidoplay", null, 0, IntPtr.Zero); } catch { }
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(file) { UseShellExecute = true });
            }
        }

        public static void StopPlaying()
        {
            try { mciSendString("stop fidoplay", null, 0, IntPtr.Zero); mciSendString("close fidoplay", null, 0, IntPtr.Zero); } catch { }
            if (_playingTemp != null) { try { File.Delete(_playingTemp); } catch { } _playingTemp = null; }
        }

        // ---- little sounds, from Windows' own sound folder ----

        static string WindowsSound(string name)
        {
            string p = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "Media", name);
            return File.Exists(p) ? p : null;
        }

        public static void PlaySound(string fileOrNull, SystemSound fallback)
        {
            try
            {
                if (fileOrNull != null && File.Exists(fileOrNull)) { using (var p = new SoundPlayer(fileOrNull)) p.PlaySync(); return; }
            }
            catch { }
            try { if (fallback != null) fallback.Play(); } catch { }
        }

        /// <summary>The "listening" sound Windows uses for speech: played before recording starts.</summary>
        public static void StartBeep() { if (Sounds.Off) PlaySound(WindowsSound("Speech On.wav"), SystemSounds.Asterisk); else Sounds.Play(Sound.RecordStart); }
        public static void StopBeep() { if (Sounds.Off) PlaySound(WindowsSound("Speech Off.wav"), SystemSounds.Exclamation); else Sounds.Play(Sound.RecordStop); }

        public static string DefaultReminderSound()
        {
            return WindowsSound("Windows Notify Calendar.wav") ?? WindowsSound("Alarm01.wav") ?? WindowsSound("Windows Notify.wav");
        }
    }
}
