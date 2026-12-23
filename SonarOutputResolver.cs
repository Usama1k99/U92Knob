using System.Diagnostics;
using NAudio.CoreAudioApi;

namespace SonarKnob;

/// <summary>
/// Resolves the physical render endpoint that SteelSeries Sonar outputs to.
///
/// Primary source: Sonar's persisted config (<see cref="SonarConfigReader"/>) gives
/// the configured output endpoint id directly — authoritative and independent of
/// whatever app happens to be playing.
///
/// Fallback: if the config can't be read, scan active non-virtual endpoints for one
/// that hosts an audio session owned by a SteelSeries process.
///
/// Results are cached briefly so the hot path (a key press) stays fast.
/// </summary>
internal sealed class SonarOutputResolver : IDisposable
{
    private static readonly string[] SonarProcessNames =
    {
        "SteelSeriesSonar",
        "SteelSeriesEngine",
        "SteelSeriesGG",
    };

    private const string VirtualPrefix = "SteelSeries Sonar -";

    private readonly MMDeviceEnumerator _enumerator = new();
    private readonly SonarConfigReader _config = new();
    private readonly TimeSpan _deviceTtl = TimeSpan.FromSeconds(3);
    private readonly TimeSpan _configTtl = TimeSpan.FromSeconds(10);

    private MMDevice? _cached;
    private DateTime _cachedAtUtc = DateTime.MinValue;

    private string? _configEndpointId;
    private DateTime _configReadAtUtc = DateTime.MinValue;

    /// <summary>Optional manual device override id.</summary>
    public string? ManualDeviceId { get; set; }

    /// <summary>Last successfully resolved endpoint, or null. Does not trigger a scan.</summary>
    public MMDevice? Current => _cached;

    /// <summary>
    /// The active, controllable device Sonar outputs to (manual override first, config second,
    /// session scan as fallback), scanning at most once per TTL.
    /// </summary>
    public MMDevice? Resolve(DateTime nowUtc)
    {
        if (!string.IsNullOrWhiteSpace(ManualDeviceId))
        {
            try
            {
                MMDevice manualDev = _enumerator.GetDevice(ManualDeviceId);
                if (manualDev.State == DeviceState.Active)
                    return manualDev;
            }
            catch { }
        }

        if (_cached != null && (nowUtc - _cachedAtUtc) < _deviceTtl)
        {
            try { if (_cached.State == DeviceState.Active) return _cached; }
            catch { /* fall through to re-resolve */ }
            Invalidate();
        }

        MMDevice? found = ResolveFromConfig(nowUtc) ?? ScanForSonarSession();
        if (found != null)
        {
            _cached = found;
            _cachedAtUtc = nowUtc;
        }
        else
        {
            Invalidate();
        }

        return found;
    }

    /// <summary>
    /// Friendly name + active state of Sonar's configured output device, even when it
    /// is offline. For the tray status line. Null if the config can't be read/mapped.
    /// </summary>
    public (string Name, bool Active)? DescribeConfiguredDevice(DateTime nowUtc)
    {
        if (!string.IsNullOrWhiteSpace(ManualDeviceId))
        {
            try
            {
                MMDevice dev = _enumerator.GetDevice(ManualDeviceId);
                return (dev.FriendlyName, dev.State == DeviceState.Active);
            }
            catch { }
        }

        string? id = GetConfigEndpointId(nowUtc);
        if (id == null)
            return null;

        try
        {
            MMDevice dev = _enumerator.GetDevice(id);
            return (dev.FriendlyName, dev.State == DeviceState.Active);
        }
        catch
        {
            return null;
        }
    }

    private MMDevice? ResolveFromConfig(DateTime nowUtc)
    {
        string? id = GetConfigEndpointId(nowUtc);
        if (id == null)
            return null;

        try
        {
            MMDevice dev = _enumerator.GetDevice(id);
            if (dev.State == DeviceState.Active)
                return dev;
        }
        catch
        {
            // unknown id (device removed) -> fall back to session scan
        }

        return null;
    }

    private string? GetConfigEndpointId(DateTime nowUtc)
    {
        if (_configEndpointId != null && (nowUtc - _configReadAtUtc) < _configTtl)
            return _configEndpointId;

        string? id = _config.ReadOutputEndpointId();
        if (id != null)
        {
            _configEndpointId = id;
            _configReadAtUtc = nowUtc;
        }

        return id ?? _configEndpointId; // keep last known id if the read transiently failed
    }

    private MMDevice? ScanForSonarSession()
    {
        foreach (var device in _enumerator.EnumerateAudioEndPoints(DataFlow.Render, DeviceState.Active))
        {
            if (device.FriendlyName.StartsWith(VirtualPrefix, StringComparison.OrdinalIgnoreCase))
                continue; // never control a Sonar virtual device

            if (HasSonarSession(device))
                return device;
        }

        return null;
    }

    private static bool HasSonarSession(MMDevice device)
    {
        try
        {
            SessionCollection sessions = device.AudioSessionManager.Sessions;
            for (int i = 0; i < sessions.Count; i++)
            {
                uint pid;
                try { pid = sessions[i].GetProcessID; }
                catch { continue; }

                if (pid == 0)
                    continue;

                string name;
                try
                {
                    using Process p = Process.GetProcessById((int)pid);
                    name = p.ProcessName;
                }
                catch { continue; }

                foreach (string sonar in SonarProcessNames)
                {
                    if (string.Equals(name, sonar, StringComparison.OrdinalIgnoreCase))
                        return true;
                }
            }
        }
        catch
        {
            // Some endpoints refuse session activation; treat as no match.
        }

        return false;
    }

    public void Invalidate()
    {
        _cached = null;
        _cachedAtUtc = DateTime.MinValue;
    }

    public void Dispose() => _enumerator.Dispose();
}
