using Microsoft.Data.Sqlite;

namespace SonarKnob;

/// <summary>
/// Reads SteelSeries Sonar's persisted configuration to learn the physical output
/// endpoint it is set to render to. Sonar stores this in a SQLite database at
/// <c>%ProgramData%\SteelSeries\GG\apps\sonar\db\database.db</c>, table
/// <c>key_value</c>.
/// Supports:
/// - Stream Mode: uses MONITORING_STREAM_MODE_DEVICE_ID (monitoring/headphone device)
///   or STREAMING_STREAM_MODE_DEVICE_ID
/// - Classic Mode: uses LAST_SELECTED_GAME (or other channel fallbacks)
/// </summary>
internal sealed class SonarConfigReader
{
    private static readonly string DbPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
        "SteelSeries", "GG", "apps", "sonar", "db", "database.db");

    private const string ModeKey = "MODE";
    private const string StreamMonitoringKey = "MONITORING_STREAM_MODE_DEVICE_ID";
    private const string StreamingKey = "STREAMING_STREAM_MODE_DEVICE_ID";
    private const string ClassicGameKey = "LAST_SELECTED_GAME";
    private const string ClassicMediaKey = "LAST_SELECTED_MEDIA";
    private const string ClassicChatKey = "LAST_SELECTED_CHAT_RENDER";
    private const string ClassicAuxKey = "LAST_SELECTED_AUX";

    public string? ReadOutputEndpointId()
    {
        if (!File.Exists(DbPath))
            return null;

        try
        {
            var builder = new SqliteConnectionStringBuilder
            {
                DataSource = DbPath,
                Mode = SqliteOpenMode.ReadOnly,
            };

            using var connection = new SqliteConnection(builder.ToString());
            connection.Open();

            string? mode = GetValue(connection, ModeKey);
            if (string.Equals(mode, "Stream", StringComparison.OrdinalIgnoreCase))
            {
                // In Streamer mode, the user's headphones/speakers are the Monitoring device.
                string? monitoringId = GetValue(connection, StreamMonitoringKey);
                if (!string.IsNullOrWhiteSpace(monitoringId))
                    return monitoringId;

                string? streamingId = GetValue(connection, StreamingKey);
                if (!string.IsNullOrWhiteSpace(streamingId))
                    return streamingId;
            }

            // Classic mode or fallback
            string? gameId = GetValue(connection, ClassicGameKey);
            if (!string.IsNullOrWhiteSpace(gameId))
                return gameId;

            foreach (string fallbackKey in new[] { ClassicMediaKey, ClassicChatKey, ClassicAuxKey })
            {
                string? fallbackId = GetValue(connection, fallbackKey);
                if (!string.IsNullOrWhiteSpace(fallbackId))
                    return fallbackId;
            }

            return null;
        }
        catch
        {
            return null; // locked / schema change / IO error -> caller falls back
        }
    }

    private static string? GetValue(SqliteConnection connection, string key)
    {
        using var cmd = connection.CreateCommand();
        cmd.CommandText = "SELECT value FROM key_value WHERE key = $key LIMIT 1";
        cmd.Parameters.AddWithValue("$key", key);

        string? value = cmd.ExecuteScalar() as string;
        return string.IsNullOrWhiteSpace(value) ? null : value.Trim();
    }
}
