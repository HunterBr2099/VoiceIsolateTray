using System.Windows.Forms.VisualStyles;

namespace VoiceIsolateTray.UI;

internal sealed class ReadableDisabledCheckBox : CheckBox
{
    internal Color DisabledText;

    protected override void OnPaint(PaintEventArgs e)
    {
        if (Enabled) { base.OnPaint(e); return; }

        // Keep the disabled glyph while drawing its label in the panel's readable palette.
        var state = Checked ? CheckBoxState.CheckedDisabled : CheckBoxState.UncheckedDisabled;
        var glyph = CheckBoxRenderer.GetGlyphSize(e.Graphics, state);
        e.Graphics.Clear(BackColor);
        CheckBoxRenderer.DrawCheckBox(e.Graphics, new Point(0, (Height - glyph.Height) / 2), state);
        int textStart = glyph.Width + LogicalToDeviceUnits(4);
        var bounds = new Rectangle(textStart, 0, Math.Max(0, Width - textStart), Height);
        TextRenderer.DrawText(e.Graphics, Text, Font, bounds, DisabledText,
            TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPadding);
    }
}
