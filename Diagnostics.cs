using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using NAudio.CoreAudioApi;

namespace SonarKnob;

/// <summary>
/// Diagnostics that dump the render endpoints, their sessions/processes, Sonar's
/// configured output device, and the resolver's final decision.
/// <list type="bullet">
/// <item><c>--probe</c> opens a console window and waits for Enter.</item>
/// <item><c>--probe-file &lt;path&gt;</c> writes the same report to a file.</item>
/// </list>
/// </summary>
internal static class Diagnostics
{
    [DllImport("kernel32.dll")]
    private static extern bool AllocConsole();

    public static void RunProbe()
    {
        AllocConsole();
        Console.WriteLine(BuildReport());
        Console.WriteLine();
        Console.WriteLine("Press Enter to close.");
        Console.ReadLine();
    }

    public static void RunProbeToFile(string path)
    {
        File.WriteAllText(path, BuildReport());
    }

    /// <summary>
    /// Resolves the Sonar output device and applies <paramref name="delta"/> to its
    /// volume (use 0 for a non-destructive no-op), writing the result to a file. This
    /// exercises the real resolve + volume-apply path without keyboard injection.
    /// </summary>
    public static void ApplyStep(double delta, string outPath)
    {
        var sb = new StringBuilder();
        try
        {
            using var resolver = new SonarOutputResolver();
            MMDevice? dev = resolver.Resolve(DateTime.UtcNow);
            if (dev == null)
            {
                sb.AppendLine("No Sonar output device resolved.");
            }
            else
            {
                var v = dev.AudioEndpointVolume;
                float before = v.MasterVolumeLevelScalar;
                float after = Math.Clamp(before + (float)delta, 0f, 1f);
                v.MasterVolumeLevelScalar = after;
                float readback = v.MasterVolumeLevelScalar;
                sb.AppendLine($"device   = {dev.FriendlyName}");
                sb.AppendLine($"before   = {before:0.000}");
                sb.AppendLine($"target   = {after:0.000}");
                sb.AppendLine($"readback = {readback:0.000}");
                sb.AppendLine($"muted    = {v.Mute}");
            }
        }
        catch (Exception ex)
        {
            sb.AppendLine("ERROR: " + ex);
        }

        File.WriteAllText(outPath, sb.ToString());
    }

    private static string BuildReport()
    {
        var sb = new StringBuilder();
        var enumerator = new MMDeviceEnumerator();

        try
        {
            MMDevice def = enumerator.GetDefaultAudioEndpoint(DataFlow.Render, Role.Multimedia);
            sb.AppendLine($"Windows default render (Multimedia): {def.FriendlyName}");
        }
        catch { }

        sb.AppendLine(new string('-', 72));

        foreach (var device in enumerator.EnumerateAudioEndPoints(DataFlow.Render, DeviceState.Active))
        {
            string vol;
            try { vol = device.AudioEndpointVolume.MasterVolumeLevelScalar.ToString("P0"); }
            catch { vol = "n/a"; }

            sb.AppendLine($"== {device.FriendlyName}   [vol={vol}]");

            SessionCollection sessions;
            try { sessions = device.AudioSessionManager.Sessions; }
            catch (Exception ex) { sb.AppendLine($"     (sessions error: {ex.Message})"); continue; }

            for (int i = 0; i < sessions.Count; i++)
            {
                uint pid = 0;
                string name = "?";
                try { pid = sessions[i].GetProcessID; } catch { }
                try { if (pid != 0) name = Process.GetProcessById((int)pid).ProcessName; } catch { }
                sb.AppendLine($"     pid={pid,-6} {name,-22} state={sessions[i].State}");
            }
        }

        sb.AppendLine(new string('-', 72));

        string? configId = new SonarConfigReader().ReadOutputEndpointId();
        sb.AppendLine($"Sonar config (LAST_SELECTED_GAME): {configId ?? "<unreadable>"}");
        if (configId != null)
        {
            try
            {
                MMDevice cfgDev = enumerator.GetDevice(configId);
                sb.AppendLine($"   -> maps to: {cfgDev.FriendlyName}  (state={cfgDev.State})");
            }
            catch (Exception ex) { sb.AppendLine($"   -> could not map id: {ex.Message}"); }
        }

        sb.AppendLine(new string('-', 72));

        using var resolver = new SonarOutputResolver();
        MMDevice? target = resolver.Resolve(DateTime.UtcNow);
        sb.AppendLine(target == null
            ? ">> Resolver: no Sonar output device detected."
            : $">> Resolver picked: {target.FriendlyName}  (vol={target.AudioEndpointVolume.MasterVolumeLevelScalar:P0})");

        return sb.ToString();
    }
}
