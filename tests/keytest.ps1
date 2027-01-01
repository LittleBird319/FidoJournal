# Presses keys in Fido's windows the way a person does, and checks which window is in front after
# each step. A window that comes back by itself (after OK, Save, Cancel or Escape) fails the test.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class K {
  [StructLayout(LayoutKind.Sequential)] public struct KI { public ushort vk; public ushort scan; public uint flags; public uint time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit, Size=40)] public struct IN { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KI ki; }
  [DllImport("user32.dll")] static extern uint SendInput(uint n, IN[] i, int size);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  static void Send(ushort vk, ushort scan, uint flags) { var i = new IN[1]; i[0].type = 1; i[0].ki.vk = vk; i[0].ki.scan = scan; i[0].ki.flags = flags; SendInput(1, i, Marshal.SizeOf(typeof(IN))); }
  public static void Down(ushort vk) { Send(vk, 0, 0); }
  public static void Up(ushort vk) { Send(vk, 0, 2); }
  public static void Char(char c) { Send(0, c, 4); Send(0, c, 6); }
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
  [StructLayout(LayoutKind.Sequential)] public struct GTI { public int cb; public uint flags; public IntPtr active, focus, capture, menuOwner, moveSize, caret; public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint tid, ref GTI g);
  static string T(IntPtr h) { var s = new StringBuilder(256); GetWindowText(h, s, 256); return s.ToString(); }
  public static string Windows(uint pid) {
    var sb = new StringBuilder(); IntPtr fg = GetForegroundWindow();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) { sb.AppendFormat("[{0}{1}{2}{3} owner='{4}'] ", T(h), IsWindowVisible(h) ? " visible" : " hidden", IsWindowEnabled(h) ? "" : " disabled", h == fg ? " FRONT" : "", T(GetWindow(h, 4))); } return true; }, IntPtr.Zero);
    uint fpid; uint tid = GetWindowThreadProcessId(fg, out fpid); var g = new GTI(); g.cb = Marshal.SizeOf(typeof(GTI));
    if (GetGUIThreadInfo(tid, ref g)) sb.AppendFormat(" active='{0}' focus='{1}' (focus window's class may be a control)", T(g.active), T(g.focus));
    return sb.ToString();
  }
  public static string Title() { var s = new StringBuilder(256); GetWindowText(GetForegroundWindow(), s, 256); return s.ToString(); }
}
"@
$failures = 0
function Log($m) { Write-Host ("{0:HH:mm:ss.fff} {1}" -f (Get-Date), $m); if ($env:FIDO_TRACE) { try { Add-Content $env:FIDO_TRACE "---- test: $m" -ErrorAction Stop } catch {} } }
function Tap([int]$vk, [int]$holdMs = 60) { [K]::Down($vk); Start-Sleep -Milliseconds $holdMs; [K]::Up($vk) }
# Held like a slow press: Windows' own repeats, about 30 a second after the first half second.
function Hold([int]$vk, [int]$ms) {
  [K]::Down($vk); $t = 0; Start-Sleep -Milliseconds 500; $t = 500
  while ($t -lt $ms) { [K]::Down($vk); Start-Sleep -Milliseconds 33; $t += 33 }
  [K]::Up($vk)
}
function Ctrl([char]$c) { [K]::Down(0x11); Tap ([int][char]::ToUpper($c)); [K]::Up(0x11) }
function TypeText([string]$s) { foreach ($c in $s.ToCharArray()) { [K]::Char($c); Start-Sleep -Milliseconds 5 } }
function WaitFor([string]$title, [int]$ms = 5000) {
  $t = 0; while ($t -lt $ms) { if ([K]::Title() -eq $title) { return $true }; Start-Sleep -Milliseconds 50; $t += 50 }
  return $false
}
# The window must come up, then stay in front for the whole watch: nothing may open by itself.
function Expect([string]$step, [string]$title, [int]$watchMs = 2500) {
  if (-not (WaitFor $title)) { Log "FAIL $step : expected '$title', in front is '$([K]::Title())'"; Log "     windows: $([K]::Windows($script:fpid))"; $script:failures++; return }
  $seen = @(); $t = 0
  while ($t -lt $watchMs) { $now = [K]::Title(); if ($now -ne $title -and $seen -notcontains $now) { $seen += $now }; Start-Sleep -Milliseconds 25; $t += 25 }
  if ($seen.Count -gt 0 -or [K]::Title() -ne $title) { Log "FAIL $step : '$title' didn't stay; also came up: $($seen -join ', ')"; $script:failures++ }
  else { Log "ok   $step : '$title'" }
}
function Start-Fido([string]$which) {
  $env:FIDO_TRACE = "$env:RUNNER_TEMP\fido-trace-$which.txt"; Remove-Item $env:FIDO_TRACE -ErrorAction SilentlyContinue
  $p = Start-Process $Exe -ArgumentList "/keytest $which" -PassThru
  $script:fpid = [uint32]$p.Id
  if (-not (WaitFor 'Fido key test' 15000)) { Log "FAIL Fido's test window didn't open ($which)"; $script:failures++ }
  return $p
}

# --- Reminders (Control Shift K) ---
$p = Start-Fido reminders
Expect 'Reminders window opens' 'Reminders'
Ctrl 'n'; Expect 'Control N' 'New reminder'
TypeText 'in 20 minutes, check the laundry'; Tap 0x0D; Expect 'OK on the new reminder' 'Repeat the reminder?'
Tap 0x0D; Expect 'Enter on "just once"' 'Reminders'
Tap 0x0D; Expect 'Enter on a reminder' 'Repeat the reminder?'
Tap 0x1B; Expect 'Escape on how often' 'Reminders'
Tap 0x0D; Expect 'Enter on a reminder again' 'Repeat the reminder?'
Tap 0x09; Tap 0x09; Tap 0x0D; Expect 'Cancel on how often' 'Reminders'
Ctrl 'n'; Expect 'Control N again' 'New reminder'
TypeText 'in 30 minutes, feed the dog'; Hold 0x0D 900; Expect 'OK held down' 'Repeat the reminder?'
Hold 0x0D 900; Expect 'Enter held on "just once"' 'Reminders'
Ctrl 'n'; Expect 'Control N, to cancel' 'New reminder'
Tap 0x1B; Expect 'Escape on the new reminder' 'Reminders'
Ctrl 'n'; Expect 'Control N, for a reminder on a date' 'New reminder'
TypeText 'on December 20 at 3 PM, call for a ride'; Tap 0x0D; Expect 'OK on a reminder with a date' 'Repeat the reminder?'
Tap 0x0D; Expect 'Enter on "just once" for the dated one' 'Reminders'
Ctrl 'n'; Expect 'Control N, for words Fido can not read' 'New reminder'
TypeText 'blah'; Tap 0x0D; Expect 'OK on words Fido can not read: stays, to fix them' 'New reminder'
Tap 0x1B; Expect 'then Escape' 'Reminders'
Tap 0x1B; Expect 'Escape closes Reminders' 'Fido key test'
Stop-Process $p -Force -ErrorAction SilentlyContinue; Start-Sleep 1

# --- Calendar ---
$p = Start-Fido calendar
Expect 'Calendar opens' 'Calendar'
Ctrl 'n'; Expect 'Control N' 'New event'
TypeText 'Dentist'; Tap 0x0D; Expect 'Save on a new event' 'Calendar'
Tap 0x0D; Expect 'Enter on an event' 'Event'
Tap 0x0D; Expect 'Enter (Save) in the event' 'Calendar'
Tap 0x0D; Expect 'Enter on the event again' 'Event'
Tap 0x1B; Expect 'Escape in the event' 'Calendar'
Hold 0x0D 900; Expect 'Enter held on an event' 'Event'
Hold 0x0D 900; Expect 'Enter held in the event (Save)' 'Calendar'
Ctrl 'n'; Expect 'Control N, for an event with no name' 'New event'
Tap 0x0D; Expect 'Save with no name: a problem message' 'Fido'
Tap 0x0D; Expect 'OK on the message: back to the event' 'New event'
Tap 0x1B; Expect 'then Escape' 'Calendar'
Tap 0x1B; Expect 'Escape closes the Calendar' 'Fido key test'
Stop-Process $p -Force -ErrorAction SilentlyContinue

foreach ($w in 'reminders','calendar') { Write-Host "==== What Fido did ($w) ===="; Get-Content "$env:RUNNER_TEMP\fido-trace-$w.txt" -ErrorAction SilentlyContinue | Select-Object -First 200 | ForEach-Object { Write-Host $_ } }
Log "$failures failed"
if ($failures -gt 0) { exit 1 }
