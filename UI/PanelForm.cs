using System.Runtime.InteropServices;
using Microsoft.Win32;
using VoiceIsolateTray.Core;

namespace VoiceIsolateTray.UI;

internal sealed class PanelForm : Form
{
    private readonly Settings settings;
    private readonly Strings text;
    private readonly Action save, toggleAudio, toggleMonitor;
    private readonly Func<Keys, bool> setHotkey;
    private readonly ToolTip tips = new() { AutoPopDelay = 15000 };
    private readonly Icon windowIcon;
    private readonly Panel scroll = new() { Dock = DockStyle.Fill, AutoScroll = true };
    private readonly FlowLayoutPanel stack = new() { Dock = DockStyle.Top, FlowDirection = FlowDirection.TopDown, WrapContents = false, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, Padding = new Padding(22, 15, 22, 14) };
    private readonly Label status = new(), metrics = new(), strengthText = new(), route = new();
    private readonly ComboBox input = Combo(), output = Combo(), headphones = Combo();
    private readonly CheckBox enabled = Check(), focus = Check(), share = Check(), autoStart = Check(), resume = Check();
    private readonly ReadableDisabledCheckBox monitor = new() { AutoSize = true, Margin = new Padding(0, 2, 0, 3) };
    private readonly Button start = Button(), advancedButton = Button(), mute = Button(new ReadableDisabledButton());
    private readonly TrackBar strength = new() { Minimum = 0, Maximum = 100, TickFrequency = 25, TickStyle = TickStyle.BottomRight, Height = 44, Width = 376, SmallChange = 5, LargeChange = 10 };
    private readonly FlowLayoutPanel advanced = new() { FlowDirection = FlowDirection.TopDown, WrapContents = false, AutoSize = true, Width = 376, Visible = false, Margin = Padding.Empty };
    private readonly ComboBox theme = Combo(), language = Combo(), buffer = Combo();
    private readonly TextBox shortcut = new() { ReadOnly = true, Width = 376, ShortcutsEnabled = false };
    private readonly LevelMeter meter = new() { Width = 376, Height = 14, Margin = new Padding(0, 4, 0, 12) };
    private readonly List<(Control Control, string Key)> labels = [];
    private bool binding;
    private bool dark;
    private long nextMetricsUpdate;
    private bool wasRunning;
    private string? lastError;
    public event Action? MuteRequested;

    public PanelForm(Settings settings, Strings text, Action save, Action toggleAudio, Action toggleMonitor, Func<Keys, bool> setHotkey)
    {
        this.settings = settings; this.text = text; this.save = save;
        this.toggleAudio = toggleAudio; this.toggleMonitor = toggleMonitor; this.setHotkey = setHotkey;
        Text = "VoiceIsolate Tray";
        Font = new Font("Segoe UI", 9.5f);
        FormBorderStyle = FormBorderStyle.Sizable;
        ShowInTaskbar = true;
        MinimizeBox = MaximizeBox = true;
        MinimumSize = new Size(360, 440);
        StartPosition = FormStartPosition.Manual;
        TopMost = false;
        AutoScaleMode = AutoScaleMode.Dpi;
        ClientSize = new Size(440, 725);
        KeyPreview = true;
        DoubleBuffered = true;
        using (var stream = typeof(PanelForm).Assembly.GetManifestResourceStream("app.ico")!)
            windowIcon = new Icon(stream);
        Icon = windowIcon;
        scroll.Controls.Add(stack);
        Controls.Add(new ScrollRail(scroll));

        AddLabel(stack, "studio", 20);
        var heading = new Label { Text = "VoiceIsolate", Font = new Font("Segoe UI Semibold", 26), AutoSize = true, Margin = Padding.Empty };
        stack.Controls.Add(heading);
        AddLabel(stack, "tagline", 21);
        status.Size = new Size(376, 29); status.Padding = new Padding(10, 0, 0, 0);
        status.TextAlign = ContentAlignment.MiddleLeft; status.Margin = new Padding(0, 2, 0, 4); stack.Controls.Add(status);
        stack.Controls.Add(meter);
        AddLabel(stack, "input"); stack.Controls.Add(input);
        AddLabel(stack, "output"); stack.Controls.Add(output);
        route.AutoSize = true; route.Margin = new Padding(0, 3, 0, 5); stack.Controls.Add(route);
        start.Height = 40; start.Margin = new Padding(0, 2, 0, 10);
        stack.Controls.Add(start);
        var quickActions = new FlowLayoutPanel { Width = 376, Height = 33, Margin = Padding.Empty, WrapContents = false };
        mute.Height = advancedButton.Height = 29;
        mute.Margin = new Padding(0, 0, 8, 0);
        advancedButton.Margin = Padding.Empty;
        BindLabel(advancedButton, "advanced");
        quickActions.Controls.Add(mute); quickActions.Controls.Add(advancedButton); stack.Controls.Add(quickActions);
        AddLabel(stack, "filters");
        BindLabel(enabled, "suppression"); stack.Controls.Add(enabled);
        strengthText.AutoSize = true; strengthText.Margin = new Padding(0, 4, 0, 0); stack.Controls.Add(strengthText);
        stack.Controls.Add(strength);
        BindLabel(focus, "focus"); stack.Controls.Add(focus);
        BindLabel(share, "share"); stack.Controls.Add(share);
        BindLabel(monitor, "monitor"); stack.Controls.Add(monitor);
        metrics.Size = new Size(376, 53); metrics.Margin = new Padding(0, 5, 0, 4); stack.Controls.Add(metrics);
        stack.Controls.Add(advanced);

        AddLabel(advanced, "monitorDevice"); advanced.Controls.Add(headphones);
        BindLabel(autoStart, "autostart"); advanced.Controls.Add(autoStart);
        BindLabel(resume, "resume"); advanced.Controls.Add(resume);
        AddLabel(advanced, "theme"); advanced.Controls.Add(theme);
        AddLabel(advanced, "language"); advanced.Controls.Add(language);
        AddLabel(advanced, "buffer"); advanced.Controls.Add(buffer);
        AddLabel(advanced, "hotkey"); advanced.Controls.Add(shortcut);
        AddLabel(advanced, "hotkeyHint", 34);
        var refresh = Button(); BindLabel(refresh, "refresh"); advanced.Controls.Add(refresh);
        var sharingHelp = Button(); BindLabel(sharingHelp, "sharingHelp"); advanced.Controls.Add(sharingHelp);
        sharingHelp.Click += (_, _) => MessageBox.Show(this, text["sharingHelpBody"], "VoiceIsolate Tray", MessageBoxButtons.OK, MessageBoxIcon.Information);
        AddLabel(advanced, "noSpeakerIsolation", 38);
        AddLabel(advanced, "privacy", 44);
        AddLabel(stack, "local", 25);

        start.Click += (_, _) => toggleAudio();
        mute.Click += (_, _) => MuteRequested?.Invoke();
        advancedButton.Click += (_, _) =>
        {
            advanced.Visible = !advanced.Visible;
            if (advanced.Visible) scroll.ScrollControlIntoView(headphones);
            else scroll.ScrollControlIntoView(quickActions);
        };
        enabled.CheckedChanged += (_, _) => { if (!binding) { settings.Enabled = enabled.Checked; save(); } };
        focus.CheckedChanged += (_, _) => { if (!binding) { settings.SpeechFocus = focus.Checked; save(); } };
        share.CheckedChanged += (_, _) => { if (!binding) { settings.ScreenShareSafe = share.Checked; save(); } };
        strength.ValueChanged += (_, _) => { if (!binding) { settings.Strength = strength.Value; save(); UpdateStrength(); } };
        monitor.Click += (_, _) => toggleMonitor();
        input.SelectionChangeCommitted += (_, _) => { settings.InputId = (input.SelectedItem as AudioDevice)?.Id; save(); route.Text = BuildRoute(); };
        output.SelectionChangeCommitted += (_, _) => { settings.OutputId = (output.SelectedItem as AudioDevice)?.Id; save(); route.Text = BuildRoute(); };
        headphones.SelectionChangeCommitted += (_, _) => { settings.MonitorId = (headphones.SelectedItem as AudioDevice)?.Id; save(); };
        autoStart.CheckedChanged += (_, _) =>
        {
            if (binding) return;
            try { Settings.AutoStart = autoStart.Checked; }
            catch (Exception ex) { ShowError(ex); binding = true; autoStart.Checked = Settings.AutoStart; binding = false; }
        };
        resume.CheckedChanged += (_, _) => { if (!binding) { settings.ResumeAudio = resume.Checked; save(); } };
        theme.SelectionChangeCommitted += (_, _) => { settings.Theme = new[] { "auto", "light", "dark" }[theme.SelectedIndex]; ApplyTheme(); save(); };
        language.SelectionChangeCommitted += (_, _) => { settings.Language = new[] { "auto", "pt", "en" }[language.SelectedIndex]; Localize(); save(); };
        buffer.SelectionChangeCommitted += (_, _) => { settings.BufferMs = new[] { 10, 20, 40 }[buffer.SelectedIndex]; save(); };
        shortcut.KeyDown += (_, e) =>
        {
            e.SuppressKeyPress = true;
            if (e.KeyCode is Keys.ControlKey or Keys.Menu or Keys.ShiftKey) return;
            if (setHotkey(e.KeyData)) { settings.Hotkey = (int)e.KeyData; shortcut.Text = KeyName(e.KeyData); save(); }
            else MessageBox.Show(this, text["hotkeyError"], Text, MessageBoxButtons.OK, MessageBoxIcon.Information);
        };
        refresh.Click += (_, _) => RefreshDevices();
        KeyDown += (_, e) => { if (e.KeyCode == Keys.Escape) { Hide(); e.Handled = true; } };
        FormClosing += (_, e) => { if (e.CloseReason == CloseReason.UserClosing) { e.Cancel = true; Hide(); } };
        void FitWidth()
        {
            int width = Math.Max(200, scroll.Width - stack.Padding.Horizontal - SystemInformation.VerticalScrollBarWidth);
            foreach (Control control in stack.Controls)
            {
                int available = Math.Max(100, width - control.Margin.Horizontal);
                if (control.AutoSize && control is not TrackBar) control.MaximumSize = new Size(available, 0);
                else control.Width = available;
            }
            advanced.Width = width;
            foreach (Control control in advanced.Controls)
            {
                int available = Math.Max(100, width - control.Margin.Horizontal);
                if (control.AutoSize) control.MaximumSize = new Size(available, 0);
                else control.Width = available;
            }
            mute.Width = (width - 8) * 44 / 100;
            advancedButton.Width = width - mute.Width - 8;
        }
        scroll.SizeChanged += (_, _) => FitWidth();
        FitWidth();
        Localize();
        Synchronize();
        RefreshDevices();
    }

    private static ComboBox Combo() => new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 376, Margin = new Padding(0, 1, 0, 6), IntegralHeight = false, DropDownHeight = 220 };
    private static CheckBox Check() => new() { AutoSize = true, Margin = new Padding(0, 2, 0, 3) };
    private static Button Button(Button? button = null)
    {
        button ??= new Button();
        button.Width = 376; button.Height = 31; button.FlatStyle = FlatStyle.Flat;
        button.Cursor = Cursors.Hand; button.Margin = new Padding(0, 3, 0, 5);
        button.UseVisualStyleBackColor = false;
        return button;
    }
    private void BindLabel(Control control, string key) => labels.Add((control, key));
    private void AddLabel(Control parent, string key, int height = 22)
    {
        var label = new Label { Width = 376, Height = height, Margin = new Padding(0, 5, 0, 0) };
        BindLabel(label, key); parent.Controls.Add(label);
    }

    public void Localize()
    {
        binding = true;
        foreach (var (control, key) in labels) { control.Text = text[key]; control.AccessibleName = text[key]; }
        FillOptions(theme, [text["automatic"], text["light"], text["dark"]], Array.IndexOf(new[] { "auto", "light", "dark" }, settings.Theme));
        FillOptions(language, [text["automatic"], "Português", "English"], Array.IndexOf(new[] { "auto", "pt", "en" }, settings.Language));
        FillOptions(buffer, ["10 ms", "20 ms", "40 ms"], Array.IndexOf(new[] { 10, 20, 40 }, settings.BufferMs));
        input.AccessibleName = text["input"]; output.AccessibleName = text["output"]; headphones.AccessibleName = text["monitorDevice"];
        route.AccessibleName = text["route"];
        strength.AccessibleName = text["strength"]; shortcut.AccessibleName = text["hotkey"];
        meter.AccessibleName = text["meter"];
        tips.SetToolTip(focus, text["focusTip"]); tips.SetToolTip(share, text["shareTip"]); tips.SetToolTip(metrics, text["statsTip"]);
        binding = false;
        UpdateStrength(); ApplyTheme();
    }

    private static void FillOptions(ComboBox combo, object[] items, int index)
    {
        combo.Items.Clear(); combo.Items.AddRange(items); combo.SelectedIndex = Math.Max(0, index);
    }

    internal bool DeviceListOpen => input.DroppedDown || output.DroppedDown || headphones.DroppedDown;

    public void RefreshDevices(bool automatic = false)
    {
        try
        {
            var inputs = AudioDevices.List(NAudio.CoreAudioApi.DataFlow.Capture).Where(d => !d.Virtual).ToArray();
            var outputs = AudioDevices.List(NAudio.CoreAudioApi.DataFlow.Render);
            BindDevices(input, inputs, settings.InputId, !automatic);
            BindDevices(output, outputs.OrderByDescending(d => d.Virtual)
                .ThenByDescending(d => d.Name.StartsWith("CABLE Input", StringComparison.OrdinalIgnoreCase)).ToArray(), settings.OutputId, !automatic);
            BindDevices(headphones, outputs.Where(d => !d.Virtual).ToArray(), settings.MonitorId, !automatic);
            // Never silently route to another microphone when a saved device disappears.
            if (settings.InputId == null) settings.InputId = (input.SelectedItem as AudioDevice)?.Id;
            if (settings.OutputId == null && output.SelectedItem is AudioDevice { Virtual: true } selected) settings.OutputId = selected.Id;
            else if (settings.OutputId == null) output.SelectedIndex = -1;
            if (settings.MonitorId == null) settings.MonitorId = (headphones.SelectedItem as AudioDevice)?.Id;
            route.Text = BuildRoute();
        }
        catch (Exception ex)
        {
            if (automatic) Log.Write("Automatic audio device refresh failed", ex);
            else ShowError(ex);
        }
    }

    private static void BindDevices(ComboBox control, AudioDevice[] devices, string? selectedId, bool chooseInitial)
    {
        int selected = selectedId == null ? (chooseInitial && devices.Length > 0 ? 0 : -1) : Array.FindIndex(devices, d => d.Id == selectedId);
        if (control.SelectedIndex == selected && control.Items.Cast<AudioDevice>().SequenceEqual(devices)) return;
        control.Items.Clear(); control.Items.AddRange(devices);
        control.SelectedIndex = selected;
    }

    public void Synchronize()
    {
        binding = true;
        enabled.Checked = settings.Enabled; strength.Value = settings.Strength;
        focus.Checked = settings.SpeechFocus; share.Checked = settings.ScreenShareSafe;
        resume.Checked = settings.ResumeAudio; autoStart.Checked = Settings.AutoStart;
        shortcut.Text = KeyName((Keys)settings.Hotkey);
        binding = false; UpdateStrength();
    }

    private void UpdateStrength()
    {
        var key = settings.Strength switch { 0 => "off", <= 30 => "low", <= 60 => "medium", <= 85 => "high", _ => "ultra" };
        strengthText.Text = $"{text["strength"]} · {settings.Strength}% · {text[key]}";
    }

    public void UpdateState(AudioEngine engine, double cpu, string? error, bool reconnecting = false)
    {
        status.Text = reconnecting ? text["reconnectWaiting"] : error != null ? text["error"] : !engine.Running ? text["ready"] : engine.Muted ? text["muted"] : text[settings.Enabled ? "active" : "bypass"];
        status.ForeColor = SystemInformation.HighContrast ? SystemColors.WindowText
            : error != null ? (dark ? Color.LightSalmon : Color.DarkRed)
            : engine.Running && !engine.Muted ? (dark ? Color.MediumAquamarine : Color.FromArgb(0, 105, 78)) : ForeColor;
        start.Text = text[reconnecting ? "reconnectCancel" : engine.Running ? "stop" : "start"];
        mute.Text = text[engine.Muted ? "unmute" : "mute"]; mute.Enabled = engine.Running;
        input.Enabled = output.Enabled = buffer.Enabled = !engine.Running && !reconnecting;
        headphones.Enabled = !engine.Monitoring;
        monitor.Enabled = engine.Running && !settings.ScreenShareSafe && headphones.SelectedItem != null;
        monitor.Checked = engine.Monitoring;
        int previousWidth = (int)(meter.Width * Math.Clamp(MathF.Sqrt(meter.Level) * 2, 0, 1));
        meter.Level = engine.Running ? meter.Level + (engine.Level - meter.Level) * 0.35f : 0;
        int nextWidth = (int)(meter.Width * Math.Clamp(MathF.Sqrt(meter.Level) * 2, 0, 1));
        bool suppressed = engine.ReductionDb >= 10;
        if (previousWidth != nextWidth || meter.Suppressed != suppressed)
        {
            meter.Suppressed = suppressed;
            meter.Invalidate();
        }
        string? detail = reconnecting ? text["reconnectDetail"] : error;
        if (Environment.TickCount64 < nextMetricsUpdate && wasRunning == engine.Running && lastError == detail) return;
        nextMetricsUpdate = Environment.TickCount64 + 500;
        wasRunning = engine.Running;
        lastError = detail;
        metrics.Text = engine.Running
            ? $"{text["latency"]} ≈ {engine.EstimatedLatencyMs:F0} ms  ·  CPU {cpu:F1}%\nDSP {engine.DspMs:F2} ms/callback  ·  −{engine.ReductionDb:F0} dB  ·  ↓{engine.Underruns} / ↑{engine.DroppedSamples}{(engine.ReductionDb >= 10 && !engine.Muted && settings.Enabled ? "\n" + text["strongSuppression"] : "")}"
            : detail ?? text["privacy"];
        tips.SetToolTip(status, error);
    }

    private string BuildRoute()
    {
        string microphone = (input.SelectedItem as AudioDevice)?.Name ?? text["deviceMissing"];
        string cable = (output.SelectedItem as AudioDevice)?.Name ?? text["deviceMissing"];
        string destination = cable.StartsWith("CABLE Input", StringComparison.OrdinalIgnoreCase) ? "CABLE Output" : text["routeOtherEnd"];
        return $"{microphone} → VoiceIsolate → {cable}\n{text["routeDestination"]}: {destination}\n{text["routeWarning"]}";
    }

    public void ShowNear(Rectangle anchor)
    {
        ApplyTheme();
        if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
        if (!Visible && WindowState == FormWindowState.Normal)
        {
            var screen = Screen.FromPoint(anchor.IsEmpty ? Cursor.Position : anchor.Location).WorkingArea;
            Size = new Size(Math.Min(Width, screen.Width - 16), Math.Min(Height, screen.Height - 16));
            var point = anchor.IsEmpty ? Cursor.Position : new Point(anchor.Right, anchor.Top);
            Location = new Point(Math.Clamp(point.X - Width, screen.Left + 8, Math.Max(screen.Left + 8, screen.Right - Width - 8)),
                Math.Clamp(point.Y - Height - 8, screen.Top + 8, Math.Max(screen.Top + 8, screen.Bottom - Height - 8)));
        }
        Show(); Activate();
    }

    public void ApplyTheme()
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        dark = settings.Theme == "dark" || settings.Theme == "auto" && (int?)key?.GetValue("AppsUseLightTheme") == 0;
        bool highContrast = SystemInformation.HighContrast;
        var background = highContrast ? SystemColors.Window : dark ? Color.FromArgb(17, 20, 29) : Color.FromArgb(245, 245, 252);
        var foreground = highContrast ? SystemColors.WindowText : dark ? Color.FromArgb(235, 235, 250) : Color.FromArgb(31, 28, 54);
        ApplyColors(this, background, foreground);
        var surface = highContrast ? background : dark ? Color.FromArgb(34, 31, 52) : Color.FromArgb(233, 229, 251);
        var accent = highContrast ? SystemColors.Highlight : dark ? Color.FromArgb(88, 62, 184) : Color.FromArgb(83, 54, 174);
        status.BackColor = surface;
        mute.BackColor = surface;
        var disabledText = highContrast ? SystemColors.WindowText : dark ? Color.FromArgb(177, 170, 199) : Color.FromArgb(87, 76, 112);
        if (mute is ReadableDisabledButton readable)
            readable.DisabledText = disabledText;
        monitor.DisabledText = disabledText;
        start.BackColor = start.FlatAppearance.BorderColor = accent;
        start.ForeColor = highContrast ? SystemColors.HighlightText : Color.White;
        foreach (var (control, label) in labels)
            if (label is "studio" or "filters" or "input" or "output")
                control.ForeColor = highContrast ? foreground : dark ? Color.FromArgb(195, 179, 251) : Color.FromArgb(83, 54, 174);
        if (IsHandleCreated)
        {
            int darkValue = dark && !highContrast ? 1 : 0, round = 2, backdrop = highContrast ? 1 : 3;
            DwmSetWindowAttribute(Handle, 20, ref darkValue, 4);
            DwmSetWindowAttribute(Handle, 33, ref round, 4);
            // System backdrop on supported Windows 11 builds; solid accessible fallback on Windows 10.
            DwmSetWindowAttribute(Handle, 38, ref backdrop, 4);
        }
    }

    private static void ApplyColors(Control parent, Color background, Color foreground)
    {
        parent.BackColor = background; parent.ForeColor = foreground;
        foreach (Control child in parent.Controls)
        {
            ApplyColors(child, background, foreground);
            if (child is Button button) button.FlatAppearance.BorderColor = SystemInformation.HighContrast ? SystemColors.WindowText : Color.FromArgb(122, 109, 155);
        }
    }

    public void ShowError(Exception exception)
    {
        Log.Write("UI operation failed", exception);
        MessageBox.Show(this, exception.Message, "VoiceIsolate Tray", MessageBoxButtons.OK, MessageBoxIcon.Warning);
    }

    public static string KeyName(Keys keys) => new KeysConverter().ConvertToString(keys) ?? keys.ToString();
    protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); ApplyTheme(); }
    protected override void Dispose(bool disposing)
    {
        base.Dispose(disposing);
        if (disposing) { tips.Dispose(); windowIcon.Dispose(); }
    }
    [DllImport("dwmapi.dll")] private static extern int DwmSetWindowAttribute(nint hwnd, int attribute, ref int value, int size);
}

internal sealed class LevelMeter : Control
{
    [System.ComponentModel.DesignerSerializationVisibility(System.ComponentModel.DesignerSerializationVisibility.Hidden)]
    public float Level { get; set; }
    [System.ComponentModel.DesignerSerializationVisibility(System.ComponentModel.DesignerSerializationVisibility.Hidden)]
    public bool Suppressed { get; set; }
    public LevelMeter() { DoubleBuffered = true; AccessibleName = "Microphone input level"; }
    protected override void OnPaint(PaintEventArgs e)
    {
        e.Graphics.Clear(BackColor);
        using var dim = new SolidBrush(SystemInformation.HighContrast ? SystemColors.GrayText : Color.FromArgb(80, 133, 117, 174));
        using var live = new SolidBrush(SystemInformation.HighContrast ? SystemColors.Highlight :
            Suppressed ? Color.FromArgb(74, 151, 232) : Color.FromArgb(19, 167, 121));
        float fill = Width * Math.Clamp(MathF.Sqrt(Level) * 2, 0, 1);
        for (int i = 0; i < 24; i++)
        {
            int x = i * Width / 24;
            int size = Math.Max(0, (i + 1) * Width / 24 - x - 2);
            e.Graphics.FillRectangle(dim, x, 0, size, Height);
            e.Graphics.FillRectangle(live, x, 0, Math.Clamp(fill - x, 0, size), Height);
        }
    }
}
