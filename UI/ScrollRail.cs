namespace VoiceIsolateTray.UI;

// The viewport still owns scrolling, tab navigation and the native accessibility interface.
internal sealed class ScrollRail : Panel
{
    public ScrollRail(Panel viewport)
    {
        Dock = DockStyle.Fill;
        var rail = new Rail(viewport);
        Controls.Add(viewport);
        Controls.Add(rail);
        rail.BringToFront();
        viewport.Layout += (_, _) => rail.Sync();
        viewport.SizeChanged += (_, _) => rail.Sync();
        viewport.ClientSizeChanged += (_, _) => rail.Sync();
        viewport.VisibleChanged += (_, _) => rail.Sync();
        viewport.Scroll += (_, _) => rail.Invalidate();
        viewport.Controls[0].LocationChanged += (_, _) => rail.Invalidate();
        rail.Sync();
    }

    protected override void OnLayout(LayoutEventArgs e)
    {
        base.OnLayout(e);
        Controls.OfType<Rail>().FirstOrDefault()?.Sync();
    }

    private sealed class Rail(Panel viewport) : Control
    {
        private int grab;
        private int Range => Math.Max(0, viewport.DisplayRectangle.Height - viewport.ClientSize.Height);
        private int ThumbHeight => Math.Clamp(
            (int)(Height * (double)viewport.ClientSize.Height / Math.Max(1, viewport.DisplayRectangle.Height)), Math.Min(24, Height), Height);
        private int ThumbTop => Range == 0 ? 0 : (int)((Height - ThumbHeight) * (double)-viewport.AutoScrollPosition.Y / Range);

        internal void Sync()
        {
            var bounds = new Rectangle(viewport.ClientSize.Width, 0, viewport.Width - viewport.ClientSize.Width, viewport.ClientSize.Height);
            if (Bounds != bounds) Bounds = bounds;
            Visible = viewport.VerticalScroll.Visible && !SystemInformation.HighContrast;
            Invalidate();
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.Clear(BackColor);
            using var brush = new SolidBrush(BackColor.GetBrightness() < .5f
                ? Color.FromArgb(164, 146, 217) : Color.FromArgb(105, 82, 155));
            int inset = Math.Max(1, Width / 4);
            if (Width > 2 * inset) e.Graphics.FillRectangle(brush, inset, ThumbTop, Width - 2 * inset, ThumbHeight);
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) return;
            int top = ThumbTop, height = ThumbHeight;
            grab = e.Y >= top && e.Y < top + height ? e.Y - top : height / 2;
            Capture = true;
            ScrollTo(e.Y);
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            if (Capture) ScrollTo(e.Y);
        }

        protected override void OnMouseUp(MouseEventArgs e) => Capture = false;

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            int lines = SystemInformation.MouseWheelScrollLines;
            int step = lines < 0 ? Height : lines * Font.Height;
            SetPosition(-viewport.AutoScrollPosition.Y - (int)(step * (e.Delta / 120.0)));
            if (e is HandledMouseEventArgs handled) handled.Handled = true;
        }

        private void ScrollTo(int y)
        {
            int travel = Height - ThumbHeight;
            if (travel > 0) SetPosition((int)((y - grab) * (double)Range / travel));
        }

        private void SetPosition(int y)
        {
            viewport.AutoScrollPosition = new Point(-viewport.AutoScrollPosition.X, Math.Clamp(y, 0, Range));
            Invalidate();
        }
    }
}

internal sealed class ReadableDisabledButton : Button
{
    internal Color DisabledText;

    protected override void OnPaint(PaintEventArgs e)
    {
        if (Enabled) { base.OnPaint(e); return; }
        e.Graphics.Clear(BackColor);
        using var border = new Pen(FlatAppearance.BorderColor);
        e.Graphics.DrawRectangle(border, 0, 0, Width - 1, Height - 1);
        TextRenderer.DrawText(e.Graphics, Text, Font, ClientRectangle, DisabledText,
            TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
    }
}
