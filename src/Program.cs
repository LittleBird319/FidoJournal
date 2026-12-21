// Fido - your secrets are safe with me.
// Program start.

using System;
using System.Windows.Forms;

[assembly: System.Reflection.AssemblyTitle("Fido")]
[assembly: System.Reflection.AssemblyProduct("Fido")]
[assembly: System.Reflection.AssemblyDescription("A private journal that stays on your computer. Your secrets are safe with me.")]
[assembly: System.Reflection.AssemblyVersion("3.5.0.0")]
[assembly: System.Reflection.AssemblyFileVersion("3.5.0.0")]

namespace Fido
{
    static class Program
    {
        // Version numbers go 0.1, 0.2 ... 0.9, then 1.0, 1.1 ... 1.9, then 2.0, and so on.
        // Keep AssemblyVersion above in step (0.2 is written 0.2.0.0 there).
        public const string VersionNumber = "3.5";

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        static extern bool SetProcessDPIAware();

        [STAThread]
        static void Main(string[] args)
        {
            bool tray = Array.Exists(args ?? new string[0], a => a.Equals("/tray", StringComparison.OrdinalIgnoreCase));
            try { if (Environment.OSVersion.Platform == PlatformID.Win32NT) SetProcessDPIAware(); } catch { }
            Application.EnableVisualStyles();
            Application.AddMessageFilter(new SelectAllFilter());
            Application.SetCompatibleTextRenderingDefault(false);
            Application.ThreadException += (s, e) => ShowCrash(e.Exception);
            AppDomain.CurrentDomain.UnhandledException += (s, e) => ShowCrash(e.ExceptionObject as Exception);
            bool first;
            var running = new System.Threading.Mutex(true, @"Local\Fido.Running", out first);
            // Opening Fido while it's already running (maybe in the notification area) brings that one forward.
            var showSignal = new System.Threading.EventWaitHandle(false, System.Threading.EventResetMode.AutoReset, @"Local\Fido.Show");
            if (!first)
            {
                if (!tray) showSignal.Set();
                return;
            }
            Attachments.CleanTemporary();
            var app = Storage.LoadAppSettings();
            Sounds.Off = app.SoundsOff;
            Speech.SetSayAs(app.SayAs);
            Emojis.Recent = app.RecentEmoji;
            var form = new MainForm(app, tray);
            new System.Threading.Thread(() =>
            {
                while (true)
                {
                    showSignal.WaitOne();
                    try { form.BeginInvoke((Action)form.ShowFromTray); } catch { return; }
                }
            }) { IsBackground = true }.Start();
            Application.Run(form);
            Audio.StopPlaying();
            Attachments.CleanTemporary();
            GC.KeepAlive(running);
        }

        static void ShowCrash(Exception ex)
        {
            try
            {
                string log = System.IO.Path.Combine(Storage.AppFolder, "crash.txt");
                System.IO.File.AppendAllText(log, DateTime.Now + "\r\n" + ex + "\r\n\r\n");
                MessageBox.Show("Something went wrong in Fido: " + (ex == null ? "unknown problem" : ex.Message) + "\r\n\r\nYour journal was saved after your last change. Details are in " + log + ".", "Fido", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            }
            catch { }
        }
    }

    /// <summary>Ctrl+A selects all the text in any text box (Windows leaves it out of multi-line ones).</summary>
    class SelectAllFilter : IMessageFilter
    {
        const int WM_KEYDOWN = 0x100;
        public bool PreFilterMessage(ref Message m)
        {
            if (m.Msg != WM_KEYDOWN || (Keys)(int)m.WParam != Keys.A || Control.ModifierKeys != Keys.Control) return false;
            var box = Control.FromHandle(m.HWnd) as TextBoxBase;
            if (box == null) return false;
            box.SelectAll();
            return true;
        }
    }
}
