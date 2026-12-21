// Fido - speaking through the user's screen reader.
// JAWS is spoken to directly through its own interface when it is running.
// Otherwise a standard Windows (UI Automation) notification is raised, which NVDA, Narrator and newer JAWS read.
// Every message is also shown in the status line at the bottom of the window, so nothing is speech-only.

using System;
using System.Diagnostics;
using System.Reflection;
using System.Windows.Forms;
using System.Windows.Forms.Automation;

namespace Fido
{
    public static class Speech
    {
        static Label _status;
        static object _jaws;
        static bool _jawsChecked;
        static DateTime _jawsCheckedAt;

        public static void Attach(Label statusLabel) { _status = statusLabel; }

        public static void Say(string text) { Say(text, true); }

        /// <param name="interrupt">true stops what the screen reader is saying first; false waits its turn.</param>
        /// <summary>Words Fido says differently from how they're written (from Settings): written word, spoken word.</summary>
        public static System.Collections.Generic.List<System.Collections.Generic.KeyValuePair<string, string>> SayAs = new System.Collections.Generic.List<System.Collections.Generic.KeyValuePair<string, string>>();

        public static void SetSayAs(System.Collections.Generic.IEnumerable<string> lines)
        {
            SayAs.Clear();
            foreach (var l in lines ?? new string[0])
            {
                int i = l.IndexOf('=');
                if (i <= 0) continue;
                string a = l.Substring(0, i).Trim(), b = l.Substring(i + 1).Trim();
                if (a.Length > 0 && b.Length > 0) SayAs.Add(new System.Collections.Generic.KeyValuePair<string, string>(a, b));
            }
        }

        /// <summary>The words as Fido should say them. The status line still shows them as written.</summary>
        public static string Spoken(string text)
        {
            foreach (var p in SayAs)
                text = System.Text.RegularExpressions.Regex.Replace(text, @"\b" + System.Text.RegularExpressions.Regex.Escape(p.Key) + @"\b", p.Value, System.Text.RegularExpressions.RegexOptions.IgnoreCase);
            return text;
        }

        public static void Say(string text, bool interrupt)
        {
            if (string.IsNullOrEmpty(text)) return;
            if (_status != null && !_status.IsDisposed) _status.Text = text;
            text = Spoken(text);
            if (TryJaws(text, interrupt)) return;
            TryUia(text, interrupt);
        }

        /// <summary>Stops whatever Fido has sent to be spoken: JAWS keeps talking from its own queue after the app is gone unless it is told to stop.</summary>
        public static void Stop()
        {
            try { if (_jaws != null) _jaws.GetType().InvokeMember("StopSpeech", BindingFlags.InvokeMethod, null, _jaws, null); } catch { }
        }

        static bool TryJaws(string text, bool interrupt)
        {
            try
            {
                if (!_jawsChecked || (DateTime.Now - _jawsCheckedAt).TotalSeconds > 30)
                {
                    _jawsChecked = true;
                    _jawsCheckedAt = DateTime.Now;
                    _jaws = null;
                    if (Process.GetProcessesByName("jfw").Length > 0)
                    {
                        var t = Type.GetTypeFromProgID("FreedomSci.JawsApi");
                        if (t != null) _jaws = Activator.CreateInstance(t);
                    }
                }
                if (_jaws == null) return false;
                _jaws.GetType().InvokeMember("SayString", BindingFlags.InvokeMethod, null, _jaws, new object[] { text, interrupt });
                // JAWS took it: never send it a second way too, or the user hears it twice.
                return true;
            }
            catch { _jaws = null; return false; }
        }

        static bool _uiaMissing;

        static void TryUia(string text, bool interrupt)
        {
            if (_uiaMissing) return;
            try
            {
                if (_status == null || _status.IsDisposed || !_status.IsHandleCreated) return;
                RaiseUia(text, interrupt);
            }
            catch (TypeLoadException) { _uiaMissing = true; }
            catch (MissingMethodException) { _uiaMissing = true; }
            catch { }
        }

        [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
        static void RaiseUia(string text, bool interrupt)
        {
            _status.AccessibilityObject.RaiseAutomationNotification(
                AutomationNotificationKind.Other,
                interrupt ? AutomationNotificationProcessing.ImportantMostRecent : AutomationNotificationProcessing.All,
                text);
        }
    }
}
