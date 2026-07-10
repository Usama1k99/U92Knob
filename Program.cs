namespace SonarKnob;

internal static class Program
{
    [STAThread]
    private static void Main(string[] args)
    {
        // Diagnostic mode: prints the device <-> session/process map and exits.
        if (args.Any(a => a.Equals("--probe", StringComparison.OrdinalIgnoreCase)))
        {
            Diagnostics.RunProbe();
            return;
        }

        // Diagnostic mode that writes the report to a file (no console).
        int pf = Array.FindIndex(args, a => a.Equals("--probe-file", StringComparison.OrdinalIgnoreCase));
        if (pf >= 0 && pf + 1 < args.Length)
        {
            Diagnostics.RunProbeToFile(args[pf + 1]);
            return;
        }

        // Self-test: resolve the Sonar output device and apply <delta> (e.g. 0 for a
        // no-op), writing before/after to <outfile>. Exercises the real resolve+apply
        // path without keyboard injection. Usage: --apply <delta> <outfile>
        int ap = Array.FindIndex(args, a => a.Equals("--apply", StringComparison.OrdinalIgnoreCase));
        if (ap >= 0 && ap + 2 < args.Length
            && double.TryParse(args[ap + 1], System.Globalization.NumberStyles.Float,
                               System.Globalization.CultureInfo.InvariantCulture, out double delta))
        {
            Diagnostics.ApplyStep(delta, args[ap + 2]);
            return;
        }

        // Single instance.
        using var mutex = new Mutex(initiallyOwned: true, "SonarKnob_SingleInstance_8E2F", out bool created);
        if (!created)
            return;

        Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.Run(new TrayContext());

        GC.KeepAlive(mutex);
    }
}
