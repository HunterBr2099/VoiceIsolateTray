using System.Diagnostics;
using Microsoft.Win32;
using NAudio.CoreAudioApi;
using VoiceIsolateTray.Core;
using VoiceIsolateTray.Platform;
using VoiceIsolateTray.UI;

namespace VoiceIsolateTray;

internal sealed class TrayApplication : ApplicationContext
{
    private readonly Settings settings = Settings.Load();
    private readonly Strings text;
    private readonly AudioEngine engine = new();
    private readonly TrayIcon tray = new();
    private readonly PanelForm panel;
    private readonly ContextMenuStrip menu = new();
    private readonly System.Windows.Forms.Timer timer = new() { Interval = 100 };
    private readonly Process process = Process.GetCurrentProcess();
    private long lastCpuTick = Stopwatch.GetTimestamp(), saveAfter;
    private TimeSpan previousCpu;
    private double cpu;
    private string? error;
    private bool dirty, disposing;
    private int wheelRemainder;
    private long nextTrayUpdate;
    private string? lastTrayState;
    private (string Input, string Output, bool Muted, long Deadline)? reconnect;
    private long nextReconnectAttempt;
    private MMDeviceEnumerator? deviceEnumerator;
    private AudioDeviceNotifications? deviceNotifications;
    private long deviceRefreshAfter;
    private string? connectedInput;

    public TrayApplication(bool smoke = false, string? previewPath = null, bool startInTray = false)
    {
        text = new Strings(settings);
        panel = new PanelForm(settings, text, SettingsChanged, ToggleAudio, ToggleMonitor, tray.RegisterShortcut);
        _ = panel.Handle; // Marshal all audio and power callbacks through the UI thread, including before first Show().
        panel.MuteRequested += () => engine.Muted = !engine.Muted;
        tray.LeftClick += () => panel.ShowNear(tray.Bounds);
        tray.ShowRequested += () => panel.ShowNear(tray.Bounds);
        tray.MiddleClick += ToggleSuppression;
        tray.Hotkey += ToggleSuppression;
        tray.RightClick += ShowMenu;
        tray.Wheel += delta =>
        {
            wheelRemainder += delta;
            int steps = wheelRemainder / 120;
            wheelRemainder %= 120;
            if (steps == 0) return;
            settings.Strength = Math.Clamp(settings.Strength + steps * 5, 0, 100);
            panel.Synchronize(); SettingsChanged();
        };
        engine.Failed += ex => Dispatch(() => AudioFailed(ex));
        engine.CaptureFailed += ex => Dispatch(() => CaptureFailed(ex));
        previousCpu = process.TotalProcessorTime;
        timer.Tick += (_, _) => Tick();
        timer.Start();
        if (!smoke)
        {
            try
            {
                deviceEnumerator = new MMDeviceEnumerator();
                deviceNotifications = new AudioDeviceNotifications(id =>
                {
                    if (id != null && id == settings.InputId) Interlocked.Exchange(ref connectedInput, id);
                    Interlocked.Exchange(ref deviceRefreshAfter, Environment.TickCount64 + 300);
                });
                System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(
                    deviceEnumerator.RegisterEndpointNotificationCallback(deviceNotifications));
            }
            catch (Exception ex)
            {
                Log.Write("Audio device notification registration failed", ex);
                deviceEnumerator?.Dispose();
                deviceEnumerator = null;
            }
            if (!tray.RegisterShortcut((Keys)settings.Hotkey)) tray.Notify(text["hotkeyUnavailable"]);
            SystemEvents.PowerModeChanged += PowerChanged;
            SystemEvents.UserPreferenceChanged += PreferencesChanged;
            if (settings.ResumeAudio) StartAutomatically(settings.InputId);
            if (!startInTray) panel.ShowNear(tray.Bounds);
        }
        else
        {
            // Smoke mode never starts capture, persists settings, or changes startup/shortcut preferences.
            panel.ShowNear(tray.Bounds);
            var finish = new System.Windows.Forms.Timer { Interval = 1000 };
            finish.Tick += (_, _) =>
            {
                finish.Stop();
                if (previewPath != null)
                {
                    using var bitmap = new Bitmap(panel.Width, panel.Height);
                    panel.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size));
                    bitmap.Save(previewPath);
                }
                finish.Dispose();
                ExitThread();
            };
            finish.Start();
        }
    }

    private void Dispatch(Action action)
    {
        if (!disposing && !panel.IsDisposed && panel.IsHandleCreated)
        {
            try { panel.BeginInvoke(() => { if (!disposing) action(); }); }
            catch (InvalidOperationException) { }
        }
    }

    private void Tick()
    {
        long refreshAfter = Interlocked.Read(ref deviceRefreshAfter);
        if (refreshAfter != 0 && Environment.TickCount64 >= refreshAfter && !panel.DeviceListOpen &&
            Interlocked.CompareExchange(ref deviceRefreshAfter, 0, refreshAfter) == refreshAfter)
        {
            string? arrived = Interlocked.Exchange(ref connectedInput, null);
            panel.RefreshDevices(automatic: true);
            if (settings.ResumeAudio && !engine.Running && reconnect == null) StartAutomatically(arrived);
        }
        if (reconnect != null && Environment.TickCount64 >= nextReconnectAttempt) TryReconnect();
        long now = Stopwatch.GetTimestamp();
        if (Stopwatch.GetElapsedTime(lastCpuTick, now).TotalSeconds >= 1)
        {
            var total = process.TotalProcessorTime;
            cpu = 100 * (total - previousCpu).TotalSeconds / Stopwatch.GetElapsedTime(lastCpuTick, now).TotalSeconds / Environment.ProcessorCount;
            previousCpu = total; lastCpuTick = now;
        }
        if (dirty && Environment.TickCount64 >= saveAfter) SaveSettings();
        var state = reconnect != null ? "reconnectWaiting" : error != null ? "error" : !engine.Running ? "ready" : engine.Muted ? "muted" : settings.Enabled ? "active" : "bypass";
        if (Environment.TickCount64 >= nextTrayUpdate || state != lastTrayState)
        {
            nextTrayUpdate = Environment.TickCount64 + 100;
            lastTrayState = state;
            tray.Update(engine.Running, settings.Enabled, engine.Muted, engine.Level, engine.ReductionDb,
                $"VoiceIsolate · {text[state]} · {settings.Strength}%");
        }
        bool panelVisible = panel.Visible && panel.WindowState != FormWindowState.Minimized;
        if (panelVisible) panel.UpdateState(engine, cpu, error, reconnect != null);
        timer.Interval = engine.Running ? (panelVisible ? 33 : 100) : 1000;
    }

    private void SettingsChanged()
    {
        nextTrayUpdate = 0;
        engine.Enabled = settings.Enabled;
        engine.Strength = settings.Strength;
        engine.SpeechFocus = settings.SpeechFocus;
        if (settings.ScreenShareSafe && engine.Monitoring) engine.StopMonitor();
        dirty = true; saveAfter = Environment.TickCount64 + 500;
    }

    private void SaveSettings()
    {
        dirty = false;
        try { settings.Save(); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            Log.Write("Settings save failed", ex); tray.Notify(text["settingsError"]);
        }
    }

    private void ToggleSuppression()
    {
        settings.Enabled = !settings.Enabled;
        panel.Synchronize(); SettingsChanged(); Tick();
    }

    private void ToggleAudio()
    {
        Interlocked.Exchange(ref connectedInput, null);
        if (reconnect != null) { reconnect = null; error = null; Tick(); return; }
        if (engine.Running) { engine.Stop(); Tick(); return; }
        if (settings.InputId == null || settings.OutputId == null)
        {
            tray.Notify(text["missing"]); panel.ShowNear(tray.Bounds); return;
        }
        try
        {
            var outputs = AudioDevices.List(NAudio.CoreAudioApi.DataFlow.Render);
            var selected = outputs.FirstOrDefault(d => d.Id == settings.OutputId);
            if (selected == null) throw new IOException(text["restart"]);
            if (!selected.Virtual && MessageBox.Show(panel, text["unknownRoute"], "VoiceIsolate Tray",
                MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
            if (Diagnostics.DefaultOutputs().Contains(settings.OutputId))
            {
                MessageBox.Show(panel, text["defaultCable"], "VoiceIsolate Tray", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }
            error = null;
            engine.Start(settings);
            SettingsChanged(); Tick();
        }
        catch (Exception ex) { AudioFailed(ex); }
    }

    private void StartAutomatically(string? arrived)
    {
        if (arrived == null || arrived != settings.InputId || settings.OutputId == null) return;
        try
        {
            var inputs = AudioDevices.List(DataFlow.Capture);
            var outputs = AudioDevices.List(DataFlow.Render);
            if (!AudioDevices.CanStartAutomatically(arrived, settings.OutputId, inputs, outputs, Diagnostics.DefaultOutputs())) return;
            engine.Start(settings);
            error = null;
        }
        catch (Exception ex) { AudioFailed(ex); }
    }

    private void ToggleMonitor()
    {
        if (engine.Monitoring) { engine.StopMonitor(); return; }
        if (!engine.Running || settings.ScreenShareSafe || settings.MonitorId == null) return;
        if (MessageBox.Show(panel, text["monitorConfirm"], "VoiceIsolate Tray", MessageBoxButtons.YesNo,
            MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
        try { engine.StartMonitor(settings.MonitorId); }
        catch (Exception ex) { panel.ShowError(ex); }
    }

    private void AudioFailed(Exception ex)
    {
        reconnect = null;
        engine.Stop();
        error = ex.Message;
        Log.Write("Audio stopped", ex);
        tray.Notify($"{text["error"]}: {ex.Message}");
        Tick();
    }

    private void CaptureFailed(Exception ex)
    {
        if (!engine.Running) return;
        const int deviceInvalidated = unchecked((int)0x88890004);
        if (ex.HResult != deviceInvalidated || settings.InputId is not string input || settings.OutputId is not string output)
        {
            AudioFailed(ex);
            return;
        }
        reconnect = (input, output, engine.Muted, Environment.TickCount64 + 120_000);
        nextReconnectAttempt = Environment.TickCount64 + 2_000;
        engine.Stop();
        error = null;
        Log.Write("Microphone invalidated; waiting for the saved endpoint", ex);
        tray.Notify(text["reconnectWaiting"]);
        Tick();
    }

    private void TryReconnect()
    {
        if (reconnect is not { } request) return;
        long now = Environment.TickCount64;
        nextReconnectAttempt = now + 2_000;
        if (now >= request.Deadline || request.Input != settings.InputId || request.Output != settings.OutputId)
        {
            reconnect = null;
            error = text["restart"];
            tray.Notify(error);
            return;
        }
        try
        {
            if (!AudioDevices.CanStartAutomatically(request.Input, request.Output, AudioDevices.List(DataFlow.Capture),
                AudioDevices.List(DataFlow.Render), Diagnostics.DefaultOutputs())) return;
            engine.Start(settings, request.Muted);
            reconnect = null;
            error = null;
            tray.Notify(text["reconnected"]);
        }
        catch (Exception ex) { Log.Write("Microphone reconnect attempt failed", ex); }
    }

    private void ShowMenu()
    {
        menu.Items.Clear();
        menu.Items.Add(text["open"], null, (_, _) => panel.ShowNear(tray.Bounds));
        var toggle = menu.Items.Add(text["suppression"], null, (_, _) => ToggleSuppression());
        ((ToolStripMenuItem)toggle).Checked = settings.Enabled;
        menu.Items.Add(text[reconnect != null ? "reconnectCancel" : engine.Running ? "stop" : "start"], null, (_, _) => ToggleAudio());
        var mute = menu.Items.Add(text[engine.Muted ? "unmute" : "mute"], null, (_, _) => engine.Muted = !engine.Muted);
        mute.Enabled = engine.Running;
        var share = (ToolStripMenuItem)menu.Items.Add(text["share"], null, (_, _) =>
        {
            settings.ScreenShareSafe = !settings.ScreenShareSafe; panel.Synchronize(); SettingsChanged();
        });
        share.Checked = settings.ScreenShareSafe;
        var strength = new ToolStripMenuItem(text["strength"]);
        foreach (var (key, value) in new[] { ("off", 0), ("low", 25), ("medium", 50), ("high", 80), ("ultra", 100) })
        {
            var item = new ToolStripMenuItem(text[key]) { Checked = settings.Strength == value };
            item.Click += (_, _) => { settings.Strength = value; panel.Synchronize(); SettingsChanged(); };
            strength.DropDownItems.Add(item);
        }
        menu.Items.Add(strength);
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add(text["diagnostics"], null, (_, _) => SaveDiagnostics());
        menu.Items.Add(text["licenses"], null, (_, _) => ShowLicenses());
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add(text["exit"], null, (_, _) => ExitThread());
        NativeSetForegroundWindow(tray.Handle);
        menu.Show(Cursor.Position);
    }

    private void SaveDiagnostics()
    {
        try
        {
            Directory.CreateDirectory(Settings.DirectoryPath);
            var path = Path.Combine(Settings.DirectoryPath, $"diagnostics-{DateTime.Now:yyyyMMdd-HHmmss}.json");
            Diagnostics.Save(path, engine, cpu);
            tray.Notify($"{text["saved"]}: {path}");
        }
        catch (Exception ex) { panel.ShowError(ex); }
    }

    private void ShowLicenses()
    {
        try
        {
            Directory.CreateDirectory(Settings.DirectoryPath);
            using var stream = typeof(TrayApplication).Assembly.GetManifestResourceStream("VoiceIsolateTray.THIRD_PARTY_NOTICES.txt")!;
            using var reader = new StreamReader(stream);
            var path = Path.Combine(Settings.DirectoryPath, "THIRD_PARTY_NOTICES.txt");
            File.WriteAllText(path, reader.ReadToEnd());
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch (Exception ex) { panel.ShowError(ex); }
    }

    private void PowerChanged(object sender, PowerModeChangedEventArgs e)
    {
        if (e.Mode == PowerModes.Suspend) Dispatch(() =>
        {
            if (engine.Running || reconnect != null) { reconnect = null; engine.Stop(); error = text["restart"]; Tick(); }
        });
    }
    private void PreferencesChanged(object sender, UserPreferenceChangedEventArgs e) => Dispatch(panel.ApplyTheme);

    protected override void ExitThreadCore()
    {
        if (disposing) return;
        disposing = true;
        timer.Stop();
        if (deviceEnumerator != null)
        {
            deviceEnumerator.UnregisterEndpointNotificationCallback(deviceNotifications!);
            deviceEnumerator.Dispose();
        }
        SystemEvents.PowerModeChanged -= PowerChanged;
        SystemEvents.UserPreferenceChanged -= PreferencesChanged;
        engine.Dispose();
        if (dirty) SaveSettings();
        tray.Dispose(); panel.Dispose(); menu.Dispose(); timer.Dispose(); process.Dispose();
        base.ExitThreadCore();
    }

    [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "SetForegroundWindow")]
    private static extern bool NativeSetForegroundWindow(nint window);
}
