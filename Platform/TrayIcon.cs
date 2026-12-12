using System.ComponentModel;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;

namespace VoiceIsolateTray.Platform;

internal sealed class TrayIcon : NativeWindow, IDisposable
{
    private const int Callback = 0x8001;
    private static readonly int ShowPanelMessage = (int)RegisterWindowMessage("VoiceIsolateTray.ShowPanel");
    private readonly int taskbarCreated = (int)RegisterWindowMessage("TaskbarCreated");
    private readonly HookProc hookProc;
    private nint hook;
    private NotifyIconData data;
    private nint currentIcon;
    private readonly Dictionary<int, nint> icons = [];
    private bool added;
    private int lastVisual = -1;
    private string lastTip = "";
    private Rectangle cachedBounds;
    private long boundsTimestamp;
    private int shortcutId = 1;
    public event Action? LeftClick, MiddleClick, RightClick, Hotkey;
    public event Action? ShowRequested;
    public event Action<int>? Wheel;
    public bool WheelAvailable => hook != 0;
    public Keys Shortcut { get; private set; }

    public TrayIcon()
    {
        CreateHandle(new CreateParams { Caption = "VoiceIsolateTray.MessageWindow" });
        data = new NotifyIconData
        {
            Size = (uint)Marshal.SizeOf<NotifyIconData>(), Window = Handle, Id = 1,
            Flags = 1 | 2 | 4 | 0x20 | 0x80, CallbackMessage = Callback,
            Guid = new Guid("33403EB8-4BD9-4494-B5EF-C8719CE60FE3"),
            Tip = "VoiceIsolate Tray", Info = "", InfoTitle = ""
        };
        Update(false, false, false, 0, 0, "VoiceIsolate Tray");
        hookProc = MouseHook;
        hook = SetWindowsHookEx(14, hookProc, GetModuleHandle(null), 0);
        if (hook == 0) Core.Log.Write("Tray wheel hook unavailable; panel slider remains usable.");
    }

    public Rectangle Bounds
    {
        get
        {
            var id = new IconIdentifier { Size = (uint)Marshal.SizeOf<IconIdentifier>(), Window = Handle, Id = 1, Guid = data.Guid };
            return Shell_NotifyIconGetRect(ref id, out var rect) == 0
                ? Rectangle.FromLTRB(rect.Left, rect.Top, rect.Right, rect.Bottom) : Rectangle.Empty;
        }
    }

    internal static void RequestShowPanel()
    {
        nint window = FindWindow(null, "VoiceIsolateTray.MessageWindow");
        if (window == 0) return;
        GetWindowThreadProcessId(window, out uint processId);
        AllowSetForegroundWindow(processId);
        PostMessage(window, (uint)ShowPanelMessage, 0, 0);
    }

    public bool RegisterShortcut(Keys keys)
    {
        var key = keys & Keys.KeyCode;
        var mods = keys & Keys.Modifiers;
        if (key is Keys.None or Keys.ControlKey or Keys.Menu or Keys.ShiftKey || mods == Keys.None) return false;
        if (Shortcut == keys) return true;
        uint modifiers = 0x4000;
        if ((mods & Keys.Alt) != 0) modifiers |= 1;
        if ((mods & Keys.Control) != 0) modifiers |= 2;
        if ((mods & Keys.Shift) != 0) modifiers |= 4;
        // Register the replacement before removing the old shortcut, preserving a working binding on failure.
        int nextId = shortcutId == 1 ? 2 : 1;
        if (!RegisterHotKey(Handle, nextId, modifiers, (uint)key)) return false;
        UnregisterHotKey(Handle, shortcutId);
        shortcutId = nextId;
        Shortcut = keys;
        return true;
    }

    public void Notify(string message)
    {
        data.Flags |= 0x10;
        data.InfoTitle = "VoiceIsolate Tray";
        data.Info = message.Length > 255 ? message[..255] : message;
        data.InfoFlags = 2;
        Shell_NotifyIcon(1, ref data);
        data.Flags &= ~0x10u;
        data.Info = "";
    }

    public void Update(bool running, bool enabled, bool muted, float level, float reduction, string tooltip)
    {
        int bars = Math.Clamp((int)(Math.Sqrt(level) * 24), 0, 24);
        int state = !running ? 0 : muted ? 1 : !enabled ? 2 : reduction >= 10 ? 4 : 3;
        int visual = state * 100 + bars;
        if (visual == lastVisual && tooltip == lastTip && added) return;
        if (visual != lastVisual || currentIcon == 0 || !added)
        {
            if (!icons.TryGetValue(visual, out nint icon))
            {
                using var bitmap = new Bitmap(32, 32);
                using var g = Graphics.FromImage(bitmap);
                g.SmoothingMode = SmoothingMode.AntiAlias;
                Color color = state switch { 0 => Color.FromArgb(148, 163, 184), 1 => Color.FromArgb(248, 113, 113), 2 => Color.FromArgb(251, 191, 36), 4 => Color.FromArgb(56, 189, 248), _ => Color.FromArgb(74, 222, 128) };
                using var pen = new Pen(color, 2.5f) { StartCap = LineCap.Round, EndCap = LineCap.Round };
                g.DrawRoundedRectangle(pen, new Rectangle(7, 3, 10, 16), new Size(5, 5));
                g.DrawArc(pen, 3, 9, 18, 15, 0, 180);
                g.DrawLine(pen, 12, 24, 12, 28);
                g.DrawLine(pen, 7, 28, 17, 28);
                using var dim = new SolidBrush(Color.FromArgb(70, 148, 163, 184));
                using var bright = new SolidBrush(color);
                g.FillRectangle(dim, 26, 4, 4, 24);
                if (running && !muted) g.FillRectangle(bright, 26, 28 - bars, 4, bars);
                if (muted) g.DrawLine(pen, 3, 28, 21, 3);
                icon = bitmap.GetHicon();
                icons.Add(visual, icon); // At most 5 states × 25 levels; reused until shutdown.
            }
            currentIcon = icon;
            data.Icon = icon;
            data.Tip = tooltip.Length > 127 ? tooltip[..127] : tooltip;
            bool success = Shell_NotifyIcon(added ? 1u : 0u, ref data);
            if (!added && success)
            {
                added = true;
                data.Version = 4;
                Shell_NotifyIcon(4, ref data);
            }
        }
        else
        {
            data.Tip = tooltip.Length > 127 ? tooltip[..127] : tooltip;
            Shell_NotifyIcon(1, ref data);
        }
        lastVisual = visual;
        lastTip = tooltip;
    }

    private nint MouseHook(int code, nint wParam, nint lParam)
    {
        if (code >= 0 && (int)wParam == 0x020A)
        {
            var mouse = Marshal.PtrToStructure<MouseInfo>(lParam);
            // Only query Explorer on wheel events; never record cursor movements or consume the event.
            if (Environment.TickCount64 - boundsTimestamp > 250)
            {
                cachedBounds = Bounds;
                boundsTimestamp = Environment.TickCount64;
            }
            if (cachedBounds.Contains(mouse.Position))
                PostMessage(Handle, 0x8002, (nint)(short)(mouse.MouseData >> 16), 0);
        }
        return CallNextHookEx(hook, code, wParam, lParam);
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == ShowPanelMessage) ShowRequested?.Invoke();
        else if (m.Msg == taskbarCreated)
        {
            added = false;
            if (Shell_NotifyIcon(0, ref data))
            {
                added = true;
                data.Version = 4;
                Shell_NotifyIcon(4, ref data);
            }
        }
        else if (m.Msg == Callback)
        {
            int notification = (int)((long)m.LParam & 0xffff);
            if (notification is 0x400 or 0x401) LeftClick?.Invoke(); // NIN_SELECT / NIN_KEYSELECT
            else if (notification == 0x0208) MiddleClick?.Invoke();
            else if (notification == 0x007B) RightClick?.Invoke();
        }
        else if (m.Msg == 0x8002) Wheel?.Invoke((int)m.WParam);
        else if (m.Msg == 0x0312) Hotkey?.Invoke();
        base.WndProc(ref m);
    }

    public void Dispose()
    {
        if (hook != 0) UnhookWindowsHookEx(hook);
        UnregisterHotKey(Handle, 1);
        UnregisterHotKey(Handle, 2);
        Shell_NotifyIcon(2, ref data);
        foreach (nint icon in icons.Values) DestroyIcon(icon);
        icons.Clear();
        DestroyHandle();
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NotifyIconData
    {
        public uint Size; public nint Window; public uint Id, Flags, CallbackMessage; public nint Icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Tip;
        public uint State, StateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Info;
        public uint Version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string InfoTitle;
        public uint InfoFlags; public Guid Guid; public nint BalloonIcon;
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct IconIdentifier { public uint Size; public nint Window; public uint Id; public Guid Guid; }
    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    private struct MouseInfo { public Point Position; public uint MouseData, Flags, Time; public nuint Extra; }
    private delegate nint HookProc(int code, nint wParam, nint lParam);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool Shell_NotifyIcon(uint message, ref NotifyIconData data);
    [DllImport("shell32.dll")] private static extern int Shell_NotifyIconGetRect(ref IconIdentifier id, out Rect rect);
    [DllImport("user32.dll")] private static extern bool DestroyIcon(nint icon);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern uint RegisterWindowMessage(string name);
    [DllImport("user32.dll")] private static extern bool RegisterHotKey(nint window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] private static extern bool UnregisterHotKey(nint window, int id);
    [DllImport("user32.dll")] private static extern nint SetWindowsHookEx(int id, HookProc procedure, nint module, uint thread);
    [DllImport("user32.dll")] private static extern bool UnhookWindowsHookEx(nint handle);
    [DllImport("user32.dll")] private static extern nint CallNextHookEx(nint hook, int code, nint wParam, nint lParam);
    [DllImport("user32.dll")] private static extern bool PostMessage(nint window, uint msg, nint wParam, nint lParam);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern nint GetModuleHandle(string? name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern nint FindWindow(string? className, string title);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(nint window, out uint processId);
    [DllImport("user32.dll")] private static extern bool AllowSetForegroundWindow(uint processId);
}
