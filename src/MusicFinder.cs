// Fido - finding out what music is playing.
// Windows knows what's playing in apps that use its media controls (Spotify, browsers and YouTube, Media Player,
// Apple Music and many more). Fido asks Windows through a small PowerShell script, so no extra parts are needed.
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
