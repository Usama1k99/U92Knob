using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using NAudio.CoreAudioApi;

namespace SonarKnob;

/// <summary>
/// Modern Windows 11 Fluent styled settings window for SonarKnob.
/// Features dark mode title bar, elevated card surfaces, synced sliders & inputs,
/// live audio device status, and interactive overlay preview.
/// </summary>
internal sealed class SettingsForm : Form
{
    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int attrValue, int attrSize);

    private const int DWMWA_USE_IMMERSIVE_DARK_MODE = 20;

    private readonly AppSettings _settings;
    private readonly Action<AppSettings> _onSaved;
    private readonly Action _onTestOsd;
    private readonly Func<bool> _isAutostartEnabled;
    private readonly Action<bool> _setAutostart;

    private TrackBar _stepSlider = null!;
    private TextBox _stepTextBox = null!;
    private TrackBar _durationSlider = null!;
    private TextBox _durationTextBox = null!;
    private ComboBox _deviceComboBox = null!;
    private Label _activeDeviceBadge = null!;
    private CheckBox _showOsdCheckBox = null!;
    private ComboBox _positionComboBox = null!;
    private CheckBox _showDevNameCheckBox = null!;
    private CheckBox _autostartCheckBox = null!;

    private bool _isSyncingStep;
    private bool _isSyncingDuration;

    private class DeviceItem
    {
        public string? Id { get; set; }
        public string Name { get; set; } = string.Empty;
        public override string ToString() => Name;
    }

    public SettingsForm(
        AppSettings settings,
        Action<AppSettings> onSaved,
        Action onTestOsd,
        Func<bool> isAutostartEnabled,
        Action<bool> setAutostart)
    {
        _settings = settings;
        _onSaved = onSaved;
        _onTestOsd = onTestOsd;
        _isAutostartEnabled = isAutostartEnabled;
        _setAutostart = setAutostart;

        InitializeComponent();
        LoadValues();
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        try
        {
            // Enable native Windows 11 immersive dark mode on title bar
            int darkMode = 1;
            DwmSetWindowAttribute(Handle, DWMWA_USE_IMMERSIVE_DARK_MODE, ref darkMode, sizeof(int));
        }
        catch { }
    }

    private void InitializeComponent()
    {
        Text = "SonarKnob Configuration";
        Size = new Size(530, 755);
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        MinimizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = Color.FromArgb(32, 32, 34);
        ForeColor = Color.FromArgb(240, 240, 240);
        Font = GetFluentFont(9.5f, FontStyle.Regular);

        var rootLayout = new Panel { Dock = DockStyle.Fill, AutoScroll = true, Padding = new Padding(22, 16, 22, 16) };

        // 1. Header
        var headerPanel = new Panel { Location = new Point(22, 12), Size = new Size(470, 56) };
        var titleLabel = new Label
        {
            Text = "SonarKnob Settings",
            Font = GetFluentFont(14.5f, FontStyle.Bold),
            ForeColor = Color.White,
            Location = new Point(0, 0),
            AutoSize = true
        };
        var subtitleLabel = new Label
        {
            Text = "Hardware volume key router • Native Windows 11 flyout overlay",
            ForeColor = Color.FromArgb(160, 160, 168),
            Font = GetFluentFont(9f, FontStyle.Regular),
            Location = new Point(0, 26),
            AutoSize = true
        };
        headerPanel.Controls.Add(titleLabel);
        headerPanel.Controls.Add(subtitleLabel);
        rootLayout.Controls.Add(headerPanel);

        int currentY = 74;

        // 2. Volume Step Increment Card
        var stepCard = CreateFluentCard("Volume Increment", "Percentage adjusted per knob turn or key press", ref currentY, 96);
        _stepSlider = new TrackBar
        {
            Location = new Point(14, 50),
            Size = new Size(350, 32),
            Minimum = 1,
            Maximum = 20,
            TickFrequency = 1,
            SmallChange = 1,
            LargeChange = 5,
            BackColor = Color.FromArgb(40, 40, 44)
        };

        _stepTextBox = new TextBox
        {
            Location = new Point(374, 52),
            Size = new Size(46, 26),
            TextAlign = HorizontalAlignment.Center,
            BackColor = Color.FromArgb(50, 50, 56),
            ForeColor = Color.White,
            BorderStyle = BorderStyle.FixedSingle,
            Font = GetFluentFont(10f, FontStyle.Bold)
        };

        var stepUnit = new Label
        {
            Text = "%",
            Location = new Point(426, 54),
            AutoSize = true,
            Font = GetFluentFont(10f, FontStyle.Bold),
            ForeColor = Color.FromArgb(180, 180, 185)
        };

        _stepSlider.Scroll += (_, _) =>
        {
            if (_isSyncingStep) return;
            _isSyncingStep = true;
            _stepTextBox.Text = _stepSlider.Value.ToString();
            _isSyncingStep = false;
        };

        _stepTextBox.TextChanged += (_, _) =>
        {
            if (_isSyncingStep) return;
            if (int.TryParse(_stepTextBox.Text, out int val))
            {
                _isSyncingStep = true;
                _stepSlider.Value = Math.Clamp(val, 1, 20);
                _isSyncingStep = false;
            }
        };

        stepCard.Controls.Add(_stepSlider);
        stepCard.Controls.Add(_stepTextBox);
        stepCard.Controls.Add(stepUnit);
        rootLayout.Controls.Add(stepCard);

        // 3. Audio Device Output Card
        var devCard = CreateFluentCard("Target Audio Output", "Physical audio endpoint to control", ref currentY, 106);
        _deviceComboBox = new ComboBox
        {
            Location = new Point(16, 46),
            Size = new Size(436, 30),
            DropDownStyle = ComboBoxStyle.DropDownList
        };
        SetupModernComboBox(_deviceComboBox);

        _activeDeviceBadge = new Label
        {
            Text = "● Active Device: Resolving...",
            Location = new Point(16, 82),
            AutoSize = true,
            ForeColor = Color.FromArgb(120, 220, 140),
            Font = GetFluentFont(8.5f, FontStyle.Regular)
        };

        devCard.Controls.Add(_deviceComboBox);
        devCard.Controls.Add(_activeDeviceBadge);
        rootLayout.Controls.Add(devCard);

        // 4. Volume Overlay Card
        var osdCard = CreateFluentCard("Windows 11 Volume Overlay", "On-screen volume indicator flyout", ref currentY, 232);

        _showOsdCheckBox = new CheckBox
        {
            Text = "Show volume overlay when keys are pressed",
            Location = new Point(16, 44),
            AutoSize = true,
            Checked = true,
            ForeColor = Color.White
        };

        var durLabel = new Label
        {
            Text = "Display Duration:",
            Location = new Point(16, 84),
            AutoSize = true,
            ForeColor = Color.FromArgb(190, 190, 195)
        };
        _durationSlider = new TrackBar
        {
            Location = new Point(134, 80),
            Size = new Size(196, 32),
            Minimum = 500,
            Maximum = 4000,
            TickFrequency = 250,
            SmallChange = 100,
            LargeChange = 500,
            BackColor = Color.FromArgb(40, 40, 44)
        };
        _durationTextBox = new TextBox
        {
            Location = new Point(340, 82),
            Size = new Size(48, 26),
            TextAlign = HorizontalAlignment.Center,
            BackColor = Color.FromArgb(50, 50, 56),
            ForeColor = Color.White,
            BorderStyle = BorderStyle.FixedSingle,
            Font = GetFluentFont(9.5f, FontStyle.Regular)
        };
        var durUnit = new Label
        {
            Text = "ms",
            Location = new Point(392, 84),
            AutoSize = true,
            ForeColor = Color.FromArgb(180, 180, 185)
        };

        _durationSlider.Scroll += (_, _) =>
        {
            if (_isSyncingDuration) return;
            _isSyncingDuration = true;
            _durationTextBox.Text = _durationSlider.Value.ToString();
            _isSyncingDuration = false;
        };

        _durationTextBox.TextChanged += (_, _) =>
        {
            if (_isSyncingDuration) return;
            if (int.TryParse(_durationTextBox.Text, out int val))
            {
                _isSyncingDuration = true;
                _durationSlider.Value = Math.Clamp(val, 500, 4000);
                _isSyncingDuration = false;
            }
        };

        var posLabel = new Label
        {
            Text = "Screen Position:",
            Location = new Point(16, 134),
            AutoSize = true,
            ForeColor = Color.FromArgb(190, 190, 195)
        };
        _positionComboBox = new ComboBox
        {
            Location = new Point(116, 130),
            Size = new Size(224, 30),
            DropDownStyle = ComboBoxStyle.DropDownList
        };
        _positionComboBox.Items.AddRange(new object[]
        {
            "Bottom Center (Windows 11)",
            "Top Center",
            "Bottom Right",
            "Top Right"
        });
        SetupModernComboBox(_positionComboBox);

        var previewBtn = new Button
        {
            Text = "Preview Flyout",
            Location = new Point(346, 129),
            Size = new Size(108, 30),
            BackColor = Color.FromArgb(52, 52, 60),
            ForeColor = Color.White,
            FlatStyle = FlatStyle.Flat,
            Font = GetFluentFont(9f, FontStyle.Bold),
            Cursor = Cursors.Hand
        };
        previewBtn.FlatAppearance.BorderColor = Color.FromArgb(80, 80, 92);
        previewBtn.Click += (_, _) =>
        {
            ApplyTempSettingsToOsd();
            _onTestOsd();
        };

        _showDevNameCheckBox = new CheckBox
        {
            Text = "Show audio device name on flyout (two-row layout)",
            Location = new Point(16, 186),
            AutoSize = true,
            ForeColor = Color.FromArgb(190, 190, 195)
        };

        osdCard.Controls.Add(_showOsdCheckBox);
        osdCard.Controls.Add(durLabel);
        osdCard.Controls.Add(_durationSlider);
        osdCard.Controls.Add(_durationTextBox);
        osdCard.Controls.Add(durUnit);
        osdCard.Controls.Add(posLabel);
        osdCard.Controls.Add(_positionComboBox);
        osdCard.Controls.Add(previewBtn);
        osdCard.Controls.Add(_showDevNameCheckBox);
        rootLayout.Controls.Add(osdCard);

        // 5. System Card
        var sysCard = CreateFluentCard("System Integration", "Autostart settings", ref currentY, 78);
        _autostartCheckBox = new CheckBox
        {
            Text = "Launch SonarKnob automatically when you sign in",
            Location = new Point(16, 44),
            AutoSize = true,
            Checked = true,
            ForeColor = Color.White
        };
        sysCard.Controls.Add(_autostartCheckBox);
        rootLayout.Controls.Add(sysCard);

        // 6. Bottom Bar
        var bottomBar = new Panel
        {
            Location = new Point(22, currentY + 4),
            Size = new Size(470, 48)
        };

        var resetBtn = new Button
        {
            Text = "Reset Defaults",
            Location = new Point(0, 6),
            Size = new Size(116, 34),
            BackColor = Color.FromArgb(44, 44, 48),
            ForeColor = Color.FromArgb(210, 210, 215),
            FlatStyle = FlatStyle.Flat,
            Cursor = Cursors.Hand
        };
        resetBtn.FlatAppearance.BorderColor = Color.FromArgb(70, 70, 78);
        resetBtn.Click += (_, _) => ResetToDefaults();

        var cancelBtn = new Button
        {
            Text = "Cancel",
            Location = new Point(252, 6),
            Size = new Size(95, 34),
            BackColor = Color.FromArgb(44, 44, 48),
            ForeColor = Color.White,
            FlatStyle = FlatStyle.Flat,
            DialogResult = DialogResult.Cancel,
            Cursor = Cursors.Hand
        };
        cancelBtn.FlatAppearance.BorderColor = Color.FromArgb(70, 70, 78);

        var saveBtn = new Button
        {
            Text = "Save Changes",
            Location = new Point(356, 6),
            Size = new Size(114, 34),
            BackColor = Color.FromArgb(0, 120, 212), // Windows 11 Accent
            ForeColor = Color.White,
            FlatStyle = FlatStyle.Flat,
            Font = GetFluentFont(9.5f, FontStyle.Bold),
            Cursor = Cursors.Hand
        };
        saveBtn.FlatAppearance.BorderSize = 0;
        saveBtn.Click += (_, _) => SaveAndClose();

        bottomBar.Controls.Add(resetBtn);
        bottomBar.Controls.Add(cancelBtn);
        bottomBar.Controls.Add(saveBtn);
        rootLayout.Controls.Add(bottomBar);

        Controls.Add(rootLayout);
    }

    private static void SetupModernComboBox(ComboBox cb)
    {
        cb.DrawMode = DrawMode.OwnerDrawFixed;
        cb.ItemHeight = 22;
        cb.BackColor = Color.FromArgb(50, 50, 56);
        cb.ForeColor = Color.FromArgb(80, 80, 92); // Matching outline color
        cb.FlatStyle = FlatStyle.Flat;

        cb.DrawItem += (s, e) =>
        {
            if (e.Index < 0 || e.Index >= cb.Items.Count) return;
            bool selected = (e.State & DrawItemState.Selected) == DrawItemState.Selected;
            using var bgBrush = new SolidBrush(selected ? Color.FromArgb(0, 120, 212) : Color.FromArgb(50, 50, 56));
            e.Graphics.FillRectangle(bgBrush, e.Bounds);

            using var textBrush = new SolidBrush(Color.White);
            string itemText = cb.Items[e.Index]?.ToString() ?? "";
            using var sf = new StringFormat
            {
                LineAlignment = StringAlignment.Center,
                Alignment = StringAlignment.Near,
                FormatFlags = StringFormatFlags.NoWrap,
                Trimming = StringTrimming.EllipsisCharacter
            };
            var textRect = new Rectangle(e.Bounds.X + 4, e.Bounds.Y, Math.Max(0, e.Bounds.Width - 4), e.Bounds.Height);
            e.Graphics.DrawString(itemText, cb.Font, textBrush, textRect, sf);
        };
    }

    private static Panel CreateFluentCard(string title, string subtitle, ref int currentY, int height)
    {
        var panel = new Panel
        {
            Location = new Point(22, currentY),
            Size = new Size(470, height),
            BackColor = Color.FromArgb(40, 40, 44),
            Padding = new Padding(16, 12, 16, 12)
        };

        var titleLabel = new Label
        {
            Text = title,
            Font = GetFluentFont(10f, FontStyle.Bold),
            ForeColor = Color.FromArgb(96, 205, 255), // Fluent light cyan
            Location = new Point(14, 8),
            AutoSize = true
        };

        var subLabel = new Label
        {
            Text = subtitle,
            Font = GetFluentFont(8.5f, FontStyle.Regular),
            ForeColor = Color.FromArgb(160, 160, 168),
            Location = new Point(14, 26),
            AutoSize = true
        };

        panel.Controls.Add(titleLabel);
        panel.Controls.Add(subLabel);

        currentY += height + 12;
        return panel;
    }

    private void LoadValues()
    {
        _isSyncingStep = true;
        _stepSlider.Value = _settings.StepPercent;
        _stepTextBox.Text = _settings.StepPercent.ToString();
        _isSyncingStep = false;

        _isSyncingDuration = true;
        _durationSlider.Value = _settings.OsdDurationMs;
        _durationTextBox.Text = _settings.OsdDurationMs.ToString();
        _isSyncingDuration = false;

        _showOsdCheckBox.Checked = _settings.ShowOsd;
        _positionComboBox.SelectedIndex = (int)_settings.OsdPosition;
        _showDevNameCheckBox.Checked = _settings.ShowDeviceNameInOsd;

        _autostartCheckBox.Checked = _isAutostartEnabled();

        // Enumerate devices
        _deviceComboBox.Items.Clear();
        _deviceComboBox.Items.Add(new DeviceItem { Id = null, Name = "Auto-detect from SteelSeries Sonar (Default)" });

        string activeDeviceName = "Auto-detect";
        try
        {
            using var enumerator = new MMDeviceEnumerator();
            foreach (var dev in enumerator.EnumerateAudioEndPoints(DataFlow.Render, DeviceState.Active))
            {
                if (dev.FriendlyName.StartsWith("SteelSeries Sonar -", StringComparison.OrdinalIgnoreCase))
                    continue;

                _deviceComboBox.Items.Add(new DeviceItem { Id = dev.ID, Name = dev.FriendlyName });
            }

            using var resolver = new SonarOutputResolver();
            resolver.ManualDeviceId = _settings.ManualDeviceId;
            var picked = resolver.Resolve(DateTime.UtcNow);
            if (picked != null)
            {
                activeDeviceName = picked.FriendlyName;
                int volPct = (int)Math.Round(picked.AudioEndpointVolume.MasterVolumeLevelScalar * 100);
                _activeDeviceBadge.Text = $"● Active Device: {activeDeviceName} ({volPct}%)";
            }
        }
        catch { }

        int selectedIdx = 0;
        if (!string.IsNullOrWhiteSpace(_settings.ManualDeviceId))
        {
            for (int i = 1; i < _deviceComboBox.Items.Count; i++)
            {
                if (_deviceComboBox.Items[i] is DeviceItem item && string.Equals(item.Id, _settings.ManualDeviceId, StringComparison.OrdinalIgnoreCase))
                {
                    selectedIdx = i;
                    break;
                }
            }
        }
        _deviceComboBox.SelectedIndex = selectedIdx;
    }

    private void ApplyTempSettingsToOsd()
    {
        _settings.ShowOsd = _showOsdCheckBox.Checked;
        _settings.OsdDurationMs = _durationSlider.Value;
        _settings.OsdPosition = (OsdPosition)Math.Max(0, _positionComboBox.SelectedIndex);
        _settings.ShowDeviceNameInOsd = _showDevNameCheckBox.Checked;
    }

    private void ResetToDefaults()
    {
        _stepSlider.Value = 5;
        _durationSlider.Value = 1500;
        _showOsdCheckBox.Checked = true;
        _positionComboBox.SelectedIndex = (int)OsdPosition.BottomCenter;
        _showDevNameCheckBox.Checked = false;
        _deviceComboBox.SelectedIndex = 0;
    }

    private void SaveAndClose()
    {
        _settings.StepPercent = _stepSlider.Value;
        _settings.OsdDurationMs = _durationSlider.Value;
        _settings.ShowOsd = _showOsdCheckBox.Checked;
        _settings.OsdPosition = (OsdPosition)Math.Max(0, _positionComboBox.SelectedIndex);
        _settings.ShowDeviceNameInOsd = _showDevNameCheckBox.Checked;

        if (_deviceComboBox.SelectedItem is DeviceItem dev)
            _settings.ManualDeviceId = dev.Id;
        else
            _settings.ManualDeviceId = null;

        _settings.Save();
        _setAutostart(_autostartCheckBox.Checked);

        _onSaved(_settings);
        Close();
    }

    private static Font GetFluentFont(float emSize, FontStyle style)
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
}
