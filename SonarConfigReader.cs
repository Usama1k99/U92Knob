using Microsoft.Data.Sqlite;

namespace SonarKnob;

/// <summary>
/// Reads SteelSeries Sonar's persisted configuration to learn the physical output
/// endpoint it is set to render to. Sonar stores this in a SQLite database at
/// <c>%ProgramData%\SteelSeries\GG\apps\sonar\db\database.db</c>, table
/// <c>key_value</c>. The key <c>LAST_SELECTED_GAME</c> holds a Windows endpoint id
/// like <c>{0.0.0.00000000}.{guid}</c>; with "link all" rendering enabled every
/// channel shares that device. Reading the config means we know the target device
/// even when it is offline (e.g. Bluetooth headphones in standby).
/// </summary>
internal sealed class SonarConfigReader
{
    private static readonly string DbPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
        "SteelSeries", "GG", "apps", "sonar", "db", "database.db");

    // The render channels are linked to one device; GAME is the representative one.
    private const string OutputKey = "LAST_SELECTED_GAME";

    /// <summary>
    /// Windows endpoint id of Sonar's configured output device, or null if the DB is
    /// missing, momentarily locked, or the key is absent. The DB is opened read-only,
    /// which coexists with the running GG client.
    /// </summary>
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

            using var cmd = connection.CreateCommand();
            cmd.CommandText = "SELECT value FROM key_value WHERE key = $key LIMIT 1";
            cmd.Parameters.AddWithValue("$key", OutputKey);

            string? value = cmd.ExecuteScalar() as string;
            return string.IsNullOrWhiteSpace(value) ? null : value.Trim();
        }
        catch
        {
            return null; // locked / schema change / IO error -> caller falls back
        }
    }
}
