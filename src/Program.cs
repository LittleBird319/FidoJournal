// Fido - your secrets are safe with me.
// Program start.

using System;
using System.Windows.Forms;

[assembly: System.Reflection.AssemblyTitle("Fido")]
[assembly: System.Reflection.AssemblyProduct("Fido")]
[assembly: System.Reflection.AssemblyDescription("A private journal that stays on your computer. Your secrets are safe with me.")]
[assembly: System.Reflection.AssemblyVersion("0.3.0.0")]
[assembly: System.Reflection.AssemblyFileVersion("0.3.0.0")]

namespace Fido
{
    static class Program
    {
        // Version numbers go 0.1, 0.2 ... 0.9, then 1.0, 1.1 ... 1.9, then 2.0, and so on.
        // Keep AssemblyVersion above in step (0.2 is written 0.2.0.0 there).
        public const string VersionNumber = "0.3";

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        static extern bool SetProcessDPIAware();

        [STAThread]
        static void Main()
        {
            try { if (Environment.OSVersion.Platform == PlatformID.Win32NT) SetProcessDPIAware(); } catch { }
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.ThreadException += (s, e) => ShowCrash(e.Exception);
            AppDomain.CurrentDomain.UnhandledException += (s, e) => ShowCrash(e.ExceptionObject as Exception);
            bool first;
            var running = new System.Threading.Mutex(true, @"Local\Fido.Running", out first);
            if (!first)
            {
                MessageBox.Show("Fido is already open.", "Fido", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return;
            }
            var app = Storage.LoadAppSettings();
            Application.Run(new MainForm(app));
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
}
