using VoiceIsolateTray.Core;
using VoiceIsolateTray.Platform;

namespace VoiceIsolateTray;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        try
        {
            ApplicationConfiguration.Initialize();
            if (args.Length == 2 && args[0] == "--diagnostics")
            {
                Diagnostics.Save(Path.GetFullPath(args[1]));
                return 0;
            }
            bool smoke = args.Length >= 1 && args[0] == "--smoke-test";
            bool startInTray = args.Contains("--tray");
            using var mutex = new Mutex(true, @"Local\VoiceIsolateTray-33403EB8", out bool first);
            if (!first)
            {
                if (!smoke && !startInTray) TrayIcon.RequestShowPanel();
                return 0;
            }
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            using var app = new TrayApplication(smoke, smoke && args.Length == 2 ? Path.GetFullPath(args[1]) : null, startInTray);
            Application.Run(app);
            return 0;
        }
        catch (Exception ex)
        {
            Log.Write("Fatal application error", ex);
            if (args.Length == 0) MessageBox.Show(ex.Message, "VoiceIsolate Tray", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1;
        }
    }
}
