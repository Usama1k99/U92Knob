using System.Drawing.Drawing2D;

namespace SonarKnob;

/// <summary>
/// A small, non-activating on-screen display that shows the target device name,
/// a volume bar and the percentage. Auto-hides after a short delay. Because the
/// real volume keys are swallowed, this replaces the system volume flyout.
/// </summary>
internal sealed class VolumeOsd : Form
{
    private readonly System.Windows.Forms.Timer _hideTimer;
    private string _device = string.Empty;
    private float _level;
    private bool _muted;

    public VolumeOsd()
    {
        FormBorderStyle = FormBorderStyle.None;
        ShowInTaskbar = false;
        TopMost = true;
        StartPosition = FormStartPosition.Manual;
        Size = new Size(380, 86);
        BackColor = Color.FromArgb(24, 24, 27);
        Opacity = 0.93;
        DoubleBuffered = true;

        _hideTimer = new System.Windows.Forms.Timer { Interval = 1300 };
        _hideTimer.Tick += (_, _) => { _hideTimer.Stop(); Hide(); };
    }

    // Keep the OSD from stealing focus from games/apps.
    protected override bool ShowWithoutActivation => true;

    protected override CreateParams CreateParams
    {
        get
        {
            const int WS_EX_NOACTIVATE = 0x08000000;
            const int WS_EX_TOOLWINDOW = 0x00000080;
            var cp = base.CreateParams;
            cp.ExStyle |= WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            return cp;
        }
    }

    public void ShowVolume(string device, float level, bool muted)
    {
        _device = device;
        _level = Math.Clamp(level, 0f, 1f);
        _muted = muted;

        Rectangle wa = Screen.PrimaryScreen!.WorkingArea;
        Location = new Point(wa.Left + (wa.Width - Width) / 2, wa.Bottom - Height - 80);

        Invalidate();
        if (!Visible)
            Show();
        Invalidate();

        _hideTimer.Stop();
        _hideTimer.Start();
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        Graphics g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;

        const int pad = 16;

        using var deviceFont = new Font("Segoe UI", 9.5f, FontStyle.Regular);
        using var valueFont = new Font("Segoe UI Semibold", 12f, FontStyle.Bold);
        using var white = new SolidBrush(Color.White);
        using var grey = new SolidBrush(Color.FromArgb(165, 165, 170));

        g.DrawString(_device, deviceFont, grey, pad, 12);

        string value = _muted ? "Muted" : $"{(int)Math.Round(_level * 100)}%";
        SizeF vs = g.MeasureString(value, valueFont);
        g.DrawString(value, valueFont, white, Width - pad - vs.Width, 10);

        int barX = pad;
        int barY = 52;
        int barW = Width - pad * 2;
        int barH = 12;

        using var track = new SolidBrush(Color.FromArgb(58, 58, 64));
        using var fill = new SolidBrush(_muted ? Color.FromArgb(120, 120, 128) : Color.FromArgb(0, 153, 255));

        FillRounded(g, track, barX, barY, barW, barH, 6);
        int fillW = (int)Math.Round(barW * (_muted ? 0f : _level));
        if (fillW > 0)
            FillRounded(g, fill, barX, barY, fillW, barH, 6);
    }

    private static void FillRounded(Graphics g, Brush brush, int x, int y, int w, int h, int radius)
    {
        if (w <= 0)
            return;
        int d = Math.Min(radius * 2, Math.Min(w, h));
        using var path = new GraphicsPath();
        path.AddArc(x, y, d, d, 180, 90);
        path.AddArc(x + w - d, y, d, d, 270, 90);
        path.AddArc(x + w - d, y + h - d, d, d, 0, 90);
        path.AddArc(x, y + h - d, d, d, 90, 90);
        path.CloseFigure();
        g.FillPath(brush, path);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
            _hideTimer.Dispose();
        base.Dispose(disposing);
    }
}
