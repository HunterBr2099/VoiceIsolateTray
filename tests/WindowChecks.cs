using System.Text.Json;
using VoiceIsolateTray.Core;
using VoiceIsolateTray.Platform;
using VoiceIsolateTray.UI;

internal static class WindowChecks
{
    public static void Run(string screenshotPath)
    {
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                Application.EnableVisualStyles();
                var settings = new Settings { Theme = "dark", Language = "pt" };
                var text = new Strings(settings);
                int audioActions = 0;
                using var panel = new PanelForm(settings, text, () => { }, () => audioActions++, () => { }, _ => false);
                using var engine = new AudioEngine();
                Check(panel.ShowInTaskbar && panel.MinimizeBox && panel.MaximizeBox && panel.ControlBox, "Native window controls and taskbar button.");
                Check(panel.FormBorderStyle == FormBorderStyle.Sizable && !panel.TopMost, "Normal resizable window, without forced topmost.");
                bool closed = false;
                panel.FormClosed += (_, _) => closed = true;
                panel.ShowNear(Rectangle.Empty);
                panel.UpdateState(engine, 0, null);
                Application.DoEvents();
                using (var picture = new Bitmap(panel.Width, panel.Height))
                {
                    panel.DrawToBitmap(picture, new Rectangle(Point.Empty, picture.Size));
                    picture.Save(screenshotPath);
                }
                var scroll = panel.Controls[0].Controls.OfType<Panel>().Single();
                var controls = (FlowLayoutPanel)scroll.Controls[0];
                int normalWidth = panel.ClientSize.Width;
                int inputWidth = controls.Controls.OfType<ComboBox>().First().Width;
                panel.WindowState = FormWindowState.Maximized;
                Application.DoEvents();
                Check(panel.WindowState == FormWindowState.Maximized && panel.ClientSize.Width > normalWidth, "Maximize to the available display.");
                Check(controls.Controls.OfType<ComboBox>().First().Width > inputWidth, "Controls expand with the maximized window.");
                panel.Close();
                Application.DoEvents();
                Check(!panel.Visible && !panel.IsDisposed && !closed, "Close hides the window without disposing the running app.");
                panel.ShowNear(Rectangle.Empty);
                Application.DoEvents();
                Check(panel.Visible && panel.WindowState == FormWindowState.Maximized, "Tray reopen preserves maximized state.");
                panel.WindowState = FormWindowState.Minimized;
                Application.DoEvents();
                Check(panel.WindowState == FormWindowState.Minimized && panel.ShowInTaskbar, "Minimize retains a taskbar button.");
                panel.ShowNear(Rectangle.Empty);
                Application.DoEvents();
                Check(panel.Visible && panel.WindowState == FormWindowState.Normal, "Tray restores the minimized window.");
                panel.Close();
                Check(!panel.Visible && !panel.IsDisposed, "Normal close still hides to tray.");
                using var mutex = new Mutex(true, @"Local\VoiceIsolateTray-33403EB8", out bool isolated);
                if (isolated)
                {
                    using var tray = new TrayIcon();
                    int reopenRequests = 0;
                    tray.ShowRequested += () => { reopenRequests++; panel.ShowNear(tray.Bounds); };
                    TrayIcon.RequestShowPanel();
                    Application.DoEvents();
                    Check(reopenRequests == 1 && panel.Visible, "Single-instance activation reopens the hidden panel.");
                }
                else panel.ShowNear(Rectangle.Empty);
                settings.Theme = "light";
                panel.ApplyTheme();
                panel.ClientSize = new Size(360, 460);
                panel.UpdateState(engine, 0, null, reconnecting: true);
                Application.DoEvents();

                if (!SystemInformation.HighContrast)
                    Check(panel.BackColor.GetBrightness() > .8f, "Light theme must use a light background.");
                Check(scroll.VerticalScroll.Visible && !scroll.HorizontalScroll.Visible, "Short panel scrolls vertically without horizontal clipping.");
                if (!SystemInformation.HighContrast)
                    Check(scroll.Parent!.Controls.Cast<Control>().Any(c => c != scroll && c.Visible && c.Width > 0),
                        "The themed rail must cover the native scrollbar.");
                Check(controls.Controls.OfType<ComboBox>().All(c => !c.Enabled), "Reconnect must lock route selectors.");
                var cancel = controls.Controls.OfType<Button>().Single(c => c.Text == text["reconnectCancel"]);
                cancel.PerformClick();
                Check(audioActions == 1, "Cancel reconnect uses the same primary action as the tray.");
                using (var picture = new Bitmap(panel.Width, panel.Height))
                {
                    panel.DrawToBitmap(picture, new Rectangle(Point.Empty, picture.Size));
                    picture.Save(Path.ChangeExtension(screenshotPath, ".light.png"));
                }
                panel.Hide();
                Console.WriteLine(JsonSerializer.Serialize(new { Version = typeof(PanelForm).Assembly.GetName().Version?.ToString(), NativeControls = true,
                    CloseHidesWithoutDisposal = true, MaximizeRestore = true, MinimizeRestore = true,
                    ResponsiveWidth = true, ShortLayoutAndReconnect = true, SingleInstanceActivation = isolated, AudioStarted = false }));
            }
            catch (Exception ex) { failure = ex; }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start(); thread.Join();
        if (failure != null) throw failure;
        Console.WriteLine("PASS window controls, short layout, theme and reconnect UI");
    }

    private static void Check(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException(message);
    }
}



