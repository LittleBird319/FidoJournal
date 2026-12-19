// Fido - finding out what music is playing.
// Windows knows what's playing in apps that use its media controls (Spotify, browsers and YouTube, Media Player,
// Apple Music and many more). iTunes doesn't, so it's asked directly when it's open. Fido asks Windows through a small PowerShell script, so no extra parts are needed.
// Nothing is sent anywhere: the question goes to Windows on this computer only.

using System;
using System.Diagnostics;
using System.Text;

namespace Fido
{
    public static class MusicFinder
    {
        const string Script = @"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, $type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); $t.Wait(4000) | Out-Null; $t.Result }
$null = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType=WindowsRuntime]
$mgr = Await ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager])
foreach ($s in $mgr.GetSessions()) {
  if ($s.GetPlaybackInfo().PlaybackStatus -ne 'Playing') { continue }
  $p = Await ($s.TryGetMediaPropertiesAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties])
  Write-Output ($p.Title + [char]9 + $p.Artist + [char]9 + $s.SourceAppUserModelId)
  break
}";

        /// <summary>What's playing, written like "Dreams by Fleetwood Mac", or null when nothing is playing.</summary>
        public static string Find(int timeoutMs = 8000)
        {
            return FromWindows(timeoutMs) ?? FromITunes();
        }

        /// <summary>
        /// iTunes for Windows doesn't tell Windows what it's playing, but it answers programs that ask it directly.
        /// Only asked when iTunes is already open, so Fido never starts it.
        /// </summary>
        public static string FromITunes()
        {
            try
            {
                if (Environment.OSVersion.Platform != PlatformID.Win32NT || Process.GetProcessesByName("iTunes").Length == 0) return null;
                string result = null;
                var t = new System.Threading.Thread(() =>
                {
                    try
                    {
                        var type = Type.GetTypeFromProgID("iTunes.Application");
                        if (type == null) return;
                        object app = Activator.CreateInstance(type);
                        try
                        {
                            var flags = System.Reflection.BindingFlags.GetProperty;
                            int state = Convert.ToInt32(type.InvokeMember("PlayerState", flags, null, app, null));
                            if (state != 1) return;   // 1: playing
                            object track = type.InvokeMember("CurrentTrack", flags, null, app, null);
                            if (track == null) return;
                            var tt = track.GetType();
                            string name = (tt.InvokeMember("Name", flags, null, track, null) as string ?? "").Trim();
                            string artist = (tt.InvokeMember("Artist", flags, null, track, null) as string ?? "").Trim();
                            if (name.Length > 0) result = artist.Length > 0 ? name + " by " + artist : name;
                            System.Runtime.InteropServices.Marshal.ReleaseComObject(track);
                        }
                        finally { System.Runtime.InteropServices.Marshal.ReleaseComObject(app); }
                    }
                    catch { }
                });
                t.SetApartmentState(System.Threading.ApartmentState.STA);
                t.IsBackground = true;
                t.Start();
                t.Join(5000);
                return result;
            }
            catch { return null; }
        }

        static string FromWindows(int timeoutMs)
        {
            try
            {
                if (Environment.OSVersion.Platform != PlatformID.Win32NT) return null;
                string encoded = Convert.ToBase64String(Encoding.Unicode.GetBytes(Script));
                var psi = new ProcessStartInfo("powershell.exe", "-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand " + encoded)
                {
                    UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true,
                    StandardOutputEncoding = Encoding.UTF8, WindowStyle = ProcessWindowStyle.Hidden
                };
                using (var p = Process.Start(psi))
                {
                    var read = p.StandardOutput.ReadToEndAsync();
                    if (!p.WaitForExit(timeoutMs)) { try { p.Kill(); } catch { } return null; }
                    return Describe(read.Result);
                }
            }
            catch { return null; }
        }

        /// <summary>Turns "title, tab, artist, tab, app" into words. Public for tests.</summary>
        public static string Describe(string output)
        {
            if (string.IsNullOrWhiteSpace(output)) return null;
            var line = output.Trim().Split('\n')[0].Trim('\r', ' ');
            var parts = line.Split('\t');
            string title = parts.Length > 0 ? parts[0].Trim() : "", artist = parts.Length > 1 ? parts[1].Trim() : "";
            if (title.Length == 0) return null;
            return artist.Length > 0 ? title + " by " + artist : title;
        }
    }
}
