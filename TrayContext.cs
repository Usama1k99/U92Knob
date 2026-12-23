using Microsoft.Win32;
using NAudio.CoreAudioApi;

namespace SonarKnob;

/// <summary>
/// Owns the tray icon, the keyboard hook, the settings and the resolver.
/// A warm-up timer keeps the resolver cache fresh so the key-press path is a cheap cache hit.
/// </summary>
internal sealed class TrayContext : ApplicationContext
{
    private const string RunSubKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string RunValueName = "SonarKnob";

    private AppSettings _settings;
    private readonly KeyboardHook _hook = new();
    private readonly SonarOutputResolver _resolver = new();
    private readonly VolumeOsd _osd;
    private readonly NotifyIcon _tray;
    private readonly System.Windows.Forms.Timer _warmup;
    private readonly ToolStripMenuItem _statusItem;
    private SettingsForm? _settingsForm;

    public TrayContext()
    {
        _settings = AppSettings.Load();
        _resolver.ManualDeviceId = _settings.ManualDeviceId;
        _osd = new VolumeOsd(_settings);

        _osd.OnVolumeChanged = (newLevel) =>
        {
            MMDevice? dev = _resolver.Resolve(DateTime.UtcNow);
            if (dev != null)
            {
                dev.AudioEndpointVolume.MasterVolumeLevelScalar = newLevel;
                if (newLevel > 0f && dev.AudioEndpointVolume.Mute)
                    dev.AudioEndpointVolume.Mute = false;
            }
        };

        _osd.OnMuteToggled = () =>
        {
            MMDevice? dev = _resolver.Resolve(DateTime.UtcNow);
            if (dev != null)
            {
                dev.AudioEndpointVolume.Mute = !dev.AudioEndpointVolume.Mute;
                _osd.ShowVolume(ShortName(dev.FriendlyName), dev.AudioEndpointVolume.MasterVolumeLevelScalar, dev.AudioEndpointVolume.Mute);
            }
        };

        _statusItem = new ToolStripMenuItem("Detecting Sonar output…") { Enabled = false };

        var menu = new ContextMenuStrip();
        menu.Items.Add(_statusItem);
        menu.Items.Add(new ToolStripSeparator());

        var settingsItem = new ToolStripMenuItem("Settings…", null, (_, _) => OpenSettings())
        {
            Font = new Font(menu.Font, FontStyle.Bold)
        };
        menu.Items.Add(settingsItem);

        var startup = new ToolStripMenuItem("Start with Windows")
        {
            Checked = IsAutostartEnabled(),
            CheckOnClick = true,
        };
        startup.CheckedChanged += (_, _) => SetAutostart(startup.Checked);
        menu.Items.Add(startup);

        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Exit", null, (_, _) => ExitThread());
        menu.Opening += (_, _) => UpdateStatusText();

        _tray = new NotifyIcon
        {
            Icon = LoadAppIcon(),
            Visible = true,
            Text = "SonarKnob",
            ContextMenuStrip = menu,
        };

        _tray.DoubleClick += (_, _) => OpenSettings();
        _tray.MouseClick += (s, e) =>
        {
            if (e.Button == MouseButtons.Left)
                OpenSettings();
        };

        _hook.OnVolumeKeyDown = HandleVolumeKey;
        _hook.Install();

        // Keep the resolver cache warm (TTL is 3s, refresh every 2s).
        _warmup = new System.Windows.Forms.Timer { Interval = 2000 };
        _warmup.Tick += (_, _) => { try { _resolver.Resolve(DateTime.UtcNow); } catch { } };
        _warmup.Start();
        try { _resolver.Resolve(DateTime.UtcNow); } catch { }
    }

    private void OpenSettings()
    {
        if (_settingsForm != null && !_settingsForm.IsDisposed)
        {
            _settingsForm.BringToFront();
            _settingsForm.Activate();
            return;
        }

        _settingsForm = new SettingsForm(
            _settings,
            OnSettingsSaved,
            OnTestOsd,
            IsAutostartEnabled,
            SetAutostart);

        _settingsForm.FormClosed += (_, _) => _settingsForm = null;
        _settingsForm.Show();
    }

    private void OnSettingsSaved(AppSettings newSettings)
    {
        _settings = newSettings;
        _resolver.ManualDeviceId = _settings.ManualDeviceId;
        _resolver.Invalidate();
        _osd.UpdateSettings(_settings);
        UpdateStatusText();
    }

    private void OnTestOsd()
    {
        MMDevice? device = _resolver.Resolve(DateTime.UtcNow);
        string name = device != null ? ShortName(device.FriendlyName) : "Realtek Audio";
        float vol = device != null ? device.AudioEndpointVolume.MasterVolumeLevelScalar : 0.65f;
        bool mute = device != null && device.AudioEndpointVolume.Mute;
        _osd.ShowVolume(name, vol, mute);
    }

    /// <summary>Returns true if we changed Sonar's output device (=> swallow the key).</summary>
    private bool HandleVolumeKey(int vk)
    {
        try
        {
            MMDevice? device = _resolver.Resolve(DateTime.UtcNow);
            if (device == null)
                return false; // No Sonar output found -> let the key work normally.

            float stepAmount = Math.Clamp(_settings.StepPercent / 100f, 0.01f, 0.20f);
            AudioEndpointVolume volume = device.AudioEndpointVolume;
            switch (vk)
            {
                case KeyboardHook.VK_VOLUME_UP:
                    SetScalar(volume, volume.MasterVolumeLevelScalar + stepAmount);
                    break;
                case KeyboardHook.VK_VOLUME_DOWN:
                    SetScalar(volume, volume.MasterVolumeLevelScalar - stepAmount);
                    break;
                case KeyboardHook.VK_VOLUME_MUTE:
                    volume.Mute = !volume.Mute;
                    break;
                default:
                    return false;
            }

            _osd.ShowVolume(ShortName(device.FriendlyName), volume.MasterVolumeLevelScalar, volume.Mute);
            return true;
        }
        catch (Exception ex)
        {
            try { File.WriteAllText(Path.Combine(AppContext.BaseDirectory, "debug.log"), ex.ToString()); } catch { }
            return false;
        }
    }

    private static void SetScalar(AudioEndpointVolume volume, float target)
    {
        float next = Math.Clamp(target, 0f, 1f);
        volume.MasterVolumeLevelScalar = next;
        if (next > 0f && volume.Mute)
            volume.Mute = false;
    }

    private void UpdateStatusText()
    {
        DateTime now = DateTime.UtcNow;

        MMDevice? active;
        try { active = _resolver.Resolve(now); }
        catch { active = null; }

        if (active != null)
        {
            _statusItem.Text = (!string.IsNullOrWhiteSpace(_settings.ManualDeviceId) ? "Manual output: " : "Sonar output: ") + ShortName(active.FriendlyName);
            return;
        }

        // Not controllable right now: show the configured device (e.g. offline) if known.
        (string Name, bool Active)? configured = null;
        try { configured = _resolver.DescribeConfiguredDevice(now); }
        catch { configured = null; }

        _statusItem.Text = configured == null
            ? "Output: not detected"
            : $"Output: {ShortName(configured.Value.Name)} (offline)";
    }

    /// <summary>"Наушники (2- WH-1000XM5)" -> "Наушники".</summary>
    private static string ShortName(string friendlyName)
    {
        int i = friendlyName.LastIndexOf(" (", StringComparison.Ordinal);
        return i > 0 ? friendlyName[..i] : friendlyName;
    }

    private static Icon LoadAppIcon()
    {
        try
        {
            return Icon.ExtractAssociatedIcon(Application.ExecutablePath) ?? SystemIcons.Application;
        }
        catch
        {
            return SystemIcons.Application;
        }
    }

    private static bool IsAutostartEnabled()
    {
        using RegistryKey? key = Registry.CurrentUser.OpenSubKey(RunSubKey);
        return key?.GetValue(RunValueName) != null;
    }

    private static void SetAutostart(bool enabled)
    {
        using RegistryKey key = Registry.CurrentUser.CreateSubKey(RunSubKey);
        if (enabled)
            key.SetValue(RunValueName, $"\"{Application.ExecutablePath}\"");
        else
            key.DeleteValue(RunValueName, throwOnMissingValue: false);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            _warmup.Dispose();
            _hook.Dispose();
            _resolver.Dispose();
            _osd.Dispose();
            _settingsForm?.Dispose();
            _tray.Visible = false;
            _tray.Dispose();
        }
        base.Dispose(disposing);
    }
}
