using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.Runtime.InteropServices;

namespace SonarKnob;

/// <summary>
/// On-screen display styled strictly after the native Windows 11 volume flyout:
/// - Pixel-perfect native Segoe Fluent Icons glyph for speaker states (Mute, 0%, Low, Med, High)
/// - Interactive: click icon to mute/unmute, click & drag slider to adjust volume
/// - Fixed-width numeric container to prevent slider shrinking at 100%
/// - Spacious two-tier layout when device name is enabled (no overlap)
/// - Pure monochrome scheme matching Windows 11 dark mode
/// </summary>
internal sealed class VolumeOsd : Form
{
    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int attrValue, int attrSize);

    [DllImport("gdi32.dll")]
    private static extern IntPtr CreateRoundRectRgn(int x1, int y1, int x2, int y2, int cx, int cy);

    [DllImport("user32.dll")]
    private static extern int SetWindowRgn(IntPtr hWnd, IntPtr hRgn, bool bRedraw);

    private const int DWMWA_WINDOW_CORNER_PREFERENCE = 33;
    private const int DWMWCP_ROUND = 2;

    public Action<float>? OnVolumeChanged;
    public Action? OnMuteToggled;

    private readonly System.Windows.Forms.Timer _hideTimer;
    private AppSettings _settings;
    private string _device = string.Empty;
    private float _level;
    private bool _muted;

    private bool _isDragging;
    private Rectangle _speakerHitRect;
    private Rectangle _trackHitRect;
    private int _barLeft;
    private int _barWidth;

    public VolumeOsd(AppSettings settings)
    {
        _settings = settings;

        FormBorderStyle = FormBorderStyle.None;
        ShowInTaskbar = false;
        TopMost = true;
        StartPosition = FormStartPosition.Manual;
        DoubleBuffered = true;

        UpdateDimensions();

        BackColor = Color.FromArgb(43, 44, 44);
        ForeColor = Color.FromArgb(240, 240, 240);

        _hideTimer = new System.Windows.Forms.Timer { Interval = _settings.OsdDurationMs };
        _hideTimer.Tick += (_, _) => { _hideTimer.Stop(); Hide(); };
    }

    private void UpdateDimensions()
    {
        var targetSize = _settings.ShowDeviceNameInOsd ? new Size(240, 68) : new Size(205, 52);
        if (Size != targetSize)
            Size = targetSize;
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        ApplyWindowCorners();
    }

    private void ApplyWindowCorners()
    {
        if (IsHandleCreated)
        {
            try
            {
                int preference = DWMWCP_ROUND;
                DwmSetWindowAttribute(Handle, DWMWA_WINDOW_CORNER_PREFERENCE, ref preference, sizeof(int));
            }
            catch { }
        }
    }

    public void UpdateSettings(AppSettings settings)
    {
        _settings = settings;
        _hideTimer.Interval = _settings.OsdDurationMs;
        UpdateDimensions();
    }

    protected override bool ShowWithoutActivation => true;

    protected override CreateParams CreateParams
    {
        get
        {
            const int WS_EX_NOACTIVATE = 0x08000000;
            const int WS_EX_TOOLWINDOW = 0x00000080;
            const int WS_EX_TOPMOST = 0x00000008;
            var cp = base.CreateParams;
            cp.ExStyle |= WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            return cp;
        }
    }

    public void ShowVolume(string device, float level, bool muted)
    {
        if (!_settings.ShowOsd)
            return;

        _device = device;
        _level = Math.Clamp(level, 0f, 1f);
        _muted = muted;

        UpdateDimensions();
        PositionWindow();

        Invalidate();
        if (!Visible)
            Show();
        Invalidate();

        if (!_isDragging)
        {
            _hideTimer.Stop();
            _hideTimer.Interval = _settings.OsdDurationMs;
            _hideTimer.Start();
        }
    }

    private void PositionWindow()
    {
        Screen screen = Screen.PrimaryScreen ?? (Screen.AllScreens.Length > 0 ? Screen.AllScreens[0] : null)
                        ?? Screen.FromPoint(Cursor.Position);
        Rectangle wa = screen.WorkingArea;

        int x, y;
        switch (_settings.OsdPosition)
        {
            case OsdPosition.TopCenter:
                x = wa.Left + (wa.Width - Width) / 2;
                y = wa.Top + 48;
                break;
            case OsdPosition.BottomRight:
                x = wa.Right - Width - 32;
                y = wa.Bottom - Height - 48;
                break;
            case OsdPosition.TopRight:
                x = wa.Right - Width - 32;
                y = wa.Top + 48;
                break;
            case OsdPosition.BottomCenter:
            default:
                x = wa.Left + (wa.Width - Width) / 2;
                y = wa.Bottom - Height - 52;
                break;
        }

        Location = new Point(x, y);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        base.OnMouseDown(e);

        if (_speakerHitRect.Contains(e.Location))
        {
            OnMuteToggled?.Invoke();
            _hideTimer.Stop();
            _hideTimer.Start();
            return;
        }

        if (_trackHitRect.Contains(e.Location))
        {
            _isDragging = true;
            _hideTimer.Stop();
            ApplySliderPosition(e.X);
        }
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);

        if (_isDragging)
        {
            ApplySliderPosition(e.X);
            return;
        }

        if (_speakerHitRect.Contains(e.Location) || _trackHitRect.Contains(e.Location))
        {
            Cursor = Cursors.Hand;
        }
        else
        {
            Cursor = Cursors.Default;
        }
    }

    protected override void OnMouseUp(MouseEventArgs e)
    {
        base.OnMouseUp(e);

        if (_isDragging)
        {
            _isDragging = false;
            _hideTimer.Stop();
            _hideTimer.Start();
        }
    }

    protected override void OnMouseEnter(EventArgs e)
    {
        base.OnMouseEnter(e);
        _hideTimer.Stop(); // Don't hide while mouse is interacting
    }

    protected override void OnMouseLeave(EventArgs e)
    {
        base.OnMouseLeave(e);
        if (!_isDragging)
        {
            _hideTimer.Stop();
            _hideTimer.Start();
        }
    }

    private void ApplySliderPosition(int mouseX)
    {
        if (_barWidth <= 0) return;

        float newLevel = Math.Clamp((float)(mouseX - _barLeft) / _barWidth, 0f, 1f);
        _level = newLevel;
        _muted = false;

        OnVolumeChanged?.Invoke(newLevel);
        Invalidate();
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        Graphics g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;

        // Subtle 1px dark border
        using var borderPen = new Pen(Color.FromArgb(52, 53, 53), 1f);
        using var borderPath = CreateRoundedRectanglePath(0, 0, Width - 1, Height - 1, 8);
        g.DrawPath(borderPen, borderPath);

        bool hasDeviceRow = _settings.ShowDeviceNameInOsd && !string.IsNullOrWhiteSpace(_device);

        int iconY, barY, textY;
        if (hasDeviceRow)
        {
            // Device name in its own top row with full breathing room
            using var devFont = GetModernFont(8f, FontStyle.Regular);
            using var devBrush = new SolidBrush(Color.FromArgb(170, 170, 175));
            var devFormat = new StringFormat
            {
                Trimming = StringTrimming.EllipsisCharacter,
                FormatFlags = StringFormatFlags.NoWrap
            };
            g.DrawString(ShortenDeviceName(_device), devFont, devBrush, new RectangleF(14, 8, Width - 28, 16), devFormat);

            // Lower row controls
            iconY = 32;
            barY = 43;
            textY = 34;
        }
        else
        {
            // Single row centered
            iconY = (Height - 20) / 2;
            barY = (Height - 4) / 2 + 1;
            textY = (Height - 16) / 2 + 1;
        }

        // 1. Left: Speaker Icon (Native Segoe Fluent Icon glyph)
        int iconX = 13;
        int iconSize = 20;
        DrawFluentSpeakerIcon(g, iconX, iconY, iconSize, _muted, _level);
        _speakerHitRect = new Rectangle(iconX - 4, iconY - 4, iconSize + 8, iconSize + 8);

        // 2. Right: Numeric Volume Text (FIXED width container so 100 doesn't shrink the slider)
        const int numberAreaWidth = 32;
        const int rightMargin = 12;
        int textLeft = Width - rightMargin - numberAreaWidth;

        string text = _muted ? "0" : $"{(int)Math.Round(_level * 100)}";
        using var textFont = GetModernFont(10.5f, FontStyle.Bold);
        using var textBrush = new SolidBrush(Color.FromArgb(235, 235, 235));

        var textRect = new RectangleF(textLeft, textY - 2, numberAreaWidth, 20);
        var textFormat = new StringFormat
        {
            Alignment = StringAlignment.Far,
            LineAlignment = StringAlignment.Center
        };
        g.DrawString(text, textFont, textBrush, textRect, textFormat);

        // 3. Middle: Slider Track (Constant fixed width)
        _barLeft = 40;
        int barRight = textLeft - 8;
        _barWidth = Math.Max(10, barRight - _barLeft);
        const int barHeight = 4;

        _trackHitRect = new Rectangle(_barLeft - 4, barY - 8, _barWidth + 8, barHeight + 16);

        // Background track
        using var trackBrush = new SolidBrush(Color.FromArgb(62, 62, 64));
        using var trackPath = CreateRoundedRectanglePath(_barLeft, barY, _barWidth, barHeight, 2);
        g.FillPath(trackBrush, trackPath);

        // Active fill
        int fillWidth = (int)Math.Round(_barWidth * (_muted ? 0f : _level));
        if (fillWidth > 0)
        {
            Color fillColor = _muted ? Color.FromArgb(75, 75, 77) : Color.FromArgb(145, 145, 148);
            using var fillBrush = new SolidBrush(fillColor);
            using var fillPath = CreateRoundedRectanglePath(_barLeft, barY, fillWidth, barHeight, 2);
            g.FillPath(fillBrush, fillPath);
        }
    }

    private static void DrawFluentSpeakerIcon(Graphics g, int x, int y, int size, bool muted, float level)
    {
        string glyph;
        if (muted)
            glyph = "\uE74F"; // Mute (Speaker with X)
        else if (level <= 0.001f)
            glyph = "\uE992"; // 0% (Speaker with no waves)
        else if (level <= 0.33f)
            glyph = "\uE993"; // 1% - 33% (Speaker with 1 wave)
        else if (level <= 0.66f)
            glyph = "\uE994"; // 34% - 66% (Speaker with 2 waves)
        else
            glyph = "\uE995"; // 67% - 100% (Speaker with 3 waves)

        using var font = GetFluentFont(13f);
        using var brush = new SolidBrush(Color.FromArgb(240, 240, 240));

        var sf = new StringFormat
        {
            Alignment = StringAlignment.Center,
            LineAlignment = StringAlignment.Center
        };

        g.DrawString(glyph, font, brush, new RectangleF(x, y, size, size), sf);
    }

    private static Font GetFluentFont(float emSize)
    {
        string[] fontNames = { "Segoe Fluent Icons", "Segoe MDL2 Assets" };
        foreach (string name in fontNames)
        {
            try
            {
                using var test = new FontFamily(name);
                return new Font(name, emSize, FontStyle.Regular);
            }
            catch { }
        }
        return new Font(FontFamily.GenericSansSerif, emSize, FontStyle.Regular);
    }

    private static GraphicsPath CreateRoundedRectanglePath(int x, int y, int width, int height, int radius)
    {
        var path = new GraphicsPath();
        int d = radius * 2;
        if (width < d) d = width;
        if (height < d) d = height;

        path.AddArc(x, y, d, d, 180, 90);
        path.AddArc(x + width - d, y, d, d, 270, 90);
        path.AddArc(x + width - d, y + height - d, d, d, 0, 90);
        path.AddArc(x, y + height - d, d, d, 90, 90);
        path.CloseFigure();
        return path;
    }

    private static Font GetModernFont(float emSize, FontStyle style)
    {
        string[] fontNames = { "Segoe UI Variable Text", "Segoe UI", "Arial" };
        foreach (string name in fontNames)
        {
            try
            {
                using var test = new FontFamily(name);
                return new Font(name, emSize, style);
            }
            catch { }
        }
        return new Font(FontFamily.GenericSansSerif, emSize, style);
    }

    private static string ShortenDeviceName(string friendlyName)
    {
        int i = friendlyName.LastIndexOf(" (", StringComparison.Ordinal);
        return i > 0 ? friendlyName[..i] : friendlyName;
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
            _hideTimer.Dispose();
        base.Dispose(disposing);
    }
}
