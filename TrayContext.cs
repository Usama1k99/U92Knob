using Microsoft.Win32;
using NAudio.CoreAudioApi;

namespace SonarKnob;

/// <summary>
/// Owns the tray icon, the keyboard hook and the resolver. A warm-up timer keeps
/// the resolver cache fresh so the key-press path is a cheap cache hit.
/// </summary>
internal sealed class TrayContext : ApplicationContext
{
    private const float StepAmount = 0.05f; // 5% per knob detent.
    private const string RunSubKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string RunValueName = "SonarKnob";

    private readonly KeyboardHook _hook = new();
    private readonly SonarOutputResolver _resolver = new();
    private readonly VolumeOsd _osd = new();
    private readonly NotifyIcon _tray;
    private readonly System.Windows.Forms.Timer _warmup;
    private readonly ToolStripMenuItem _statusItem;

    public TrayContext()
    {
        _statusItem = new ToolStripMenuItem("Detecting Sonar output…") { Enabled = false };

        var menu = new ContextMenuStrip();
        menu.Items.Add(_statusItem);
        menu.Items.Add(new ToolStripSeparator());

        var startup = new ToolStripMenuItem("Start with Windows")
        {
            Checked = IsAutostartEnabled(),
            CheckOnClick = true,
        };
        startup.CheckedChanged += (_, _) => SetAutostart(startup.Checked);
        menu.Items.Add(startup);
        menu.Items.Add("Exit", null, (_, _) => ExitThread());
        menu.Opening += (_, _) => UpdateStatusText();

        _tray = new NotifyIcon
        {
            Icon = LoadAppIcon(),
            Visible = true,
            Text = "SonarKnob",
            ContextMenuStrip = menu,
        };

        _hook.OnVolumeKeyDown = HandleVolumeKey;
        _hook.Install();

        // Keep the resolver cache warm (TTL is 3s, refresh every 2s).
        _warmup = new System.Windows.Forms.Timer { Interval = 2000 };
        _warmup.Tick += (_, _) => { try { _resolver.Resolve(DateTime.UtcNow); } catch { } };
        _warmup.Start();
        try { _resolver.Resolve(DateTime.UtcNow); } catch { }
    }

    /// <summary>Returns true if we changed Sonar's output device (=> swallow the key).</summary>
    private bool HandleVolumeKey(int vk)
    {
        MMDevice? device = _resolver.Resolve(DateTime.UtcNow);
        if (device == null)
            return false; // No Sonar output found -> let the key work normally.

        AudioEndpointVolume volume = device.AudioEndpointVolume;
        switch (vk)
        {
            case KeyboardHook.VK_VOLUME_UP:
                SetScalar(volume, volume.MasterVolumeLevelScalar + StepAmount);
                break;
            case KeyboardHook.VK_VOLUME_DOWN:
                SetScalar(volume, volume.MasterVolumeLevelScalar - StepAmount);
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
            _statusItem.Text = "Sonar output: " + ShortName(active.FriendlyName);
            return;
        }

        // Not controllable right now: show the configured device (e.g. offline) if known.
        (string Name, bool Active)? configured = null;
        try { configured = _resolver.DescribeConfiguredDevice(now); }
        catch { configured = null; }

        _statusItem.Text = configured == null
            ? "Sonar output: not detected"
            : $"Sonar output: {ShortName(configured.Value.Name)} (offline)";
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
            _tray.Visible = false;
            _tray.Dispose();
        }
        base.Dispose(disposing);
    }
}
