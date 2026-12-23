using System.Text.Json;

namespace SonarKnob;

public enum OsdPosition
{
    BottomCenter = 0,
    TopCenter = 1,
    BottomRight = 2,
    TopRight = 3
}

public sealed class AppSettings
{
    public int StepPercent { get; set; } = 5; // 1% to 20%
    public bool ShowOsd { get; set; } = true;
    public int OsdDurationMs { get; set; } = 1500; // 500ms to 4000ms
    public OsdPosition OsdPosition { get; set; } = OsdPosition.BottomCenter;
    public bool ShowDeviceNameInOsd { get; set; } = false;
    public string? ManualDeviceId { get; set; } = null; // null = auto Sonar

    private static readonly string SettingsDir = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "SonarKnob");

    private static readonly string SettingsFile = Path.Combine(SettingsDir, "settings.json");

    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        WriteIndented = true,
        PropertyNameCaseInsensitive = true
    };

    public static AppSettings Load()
    {
        try
        {
            if (File.Exists(SettingsFile))
            {
                string json = File.ReadAllText(SettingsFile);
                var loaded = JsonSerializer.Deserialize<AppSettings>(json, JsonOpts);
                if (loaded != null)
                {
                    loaded.Validate();
                    return loaded;
                }
            }
        }
        catch
        {
            // fallback to defaults on error
        }

        var def = new AppSettings();
        def.Save();
        return def;
    }

    public void Save()
    {
        try
        {
            Validate();
            Directory.CreateDirectory(SettingsDir);
            string json = JsonSerializer.Serialize(this, JsonOpts);
            File.WriteAllText(SettingsFile, json);
        }
        catch
        {
            // ignore save errors
        }
    }

    private void Validate()
    {
        StepPercent = Math.Clamp(StepPercent, 1, 20);
        OsdDurationMs = Math.Clamp(OsdDurationMs, 500, 5000);
    }
}
