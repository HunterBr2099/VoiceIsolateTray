using System.Diagnostics;
using System.Text.Json;
using VoiceIsolateTray.Core;
using VoiceIsolateTray.Platform;
using VoiceIsolateTray.UI;

internal static class PerformanceChecks
{
    public static void Run(string reportPath)
    {
        object? report = null;
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                Application.EnableVisualStyles();
                var queue = new AudioQueue();
                var samples = new float[480];
                var bytes = new byte[1920];
                for (int i = 0; i < 2000; i++) { queue.Write(samples); queue.Read(bytes, 0, bytes.Length); }
                var watch = Stopwatch.StartNew();
                for (int i = 0; i < 100_000; i++) { queue.Write(samples); queue.Read(bytes, 0, bytes.Length); }
                double queueNs = watch.Elapsed.TotalNanoseconds / 100_000;
                using var tray = new TrayIcon();
                for (int i = 0; i < 100; i++) tray.Update(true, true, false, i % 25 / 24f, 0, "Performance check");
                long allocated = GC.GetAllocatedBytesForCurrentThread();
                watch.Restart();
                for (int i = 0; i < 1000; i++) tray.Update(true, true, false, i % 25 / 24f, 0, "Performance check");
                double trayMs = watch.Elapsed.TotalMilliseconds;
                long trayBytes = GC.GetAllocatedBytesForCurrentThread() - allocated;
                var settings = new Settings();
                using var engine = new AudioEngine();
                using var panel = new PanelForm(settings, new Strings(settings), () => { }, () => { }, () => { }, _ => false);
                _ = panel.Handle;
                for (int i = 0; i < 20; i++) panel.UpdateState(engine, 0, null);
                allocated = GC.GetAllocatedBytesForCurrentThread();
                watch.Restart();
                for (int i = 0; i < 1000; i++) panel.UpdateState(engine, 0, null);
                double panelMs = watch.Elapsed.TotalMilliseconds;
                long panelBytes = GC.GetAllocatedBytesForCurrentThread() - allocated;
                report = new { Timestamp = DateTimeOffset.Now, QueueNsPer480SampleWriteRead = queueNs,
                    Tray1000UpdatesMs = trayMs, Tray1000UpdatesAllocatedBytes = trayBytes,
                    Panel1000UnchangedUpdatesMs = panelMs, Panel1000UnchangedUpdatesAllocatedBytes = panelBytes,
                    Note = "Warmed synthetic component benchmark. No microphone capture, no live-call CPU comparison." };
            }
            catch (Exception ex) { failure = ex; }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start(); thread.Join();
        if (failure != null) throw failure;
        string json = JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true });
        File.WriteAllText(reportPath, json);
        Console.WriteLine(json);
    }
}
