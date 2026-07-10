<p align="center"><img src="assets/icon.png" width="112" alt="SonarKnob"></p>

# SonarKnob

[![Release](https://github.com/hartmanfrost/SonarKnob/actions/workflows/release.yml/badge.svg)](https://github.com/hartmanfrost/SonarKnob/actions/workflows/release.yml)

Makes your keyboard's **media volume keys / volume knob** control the **physical
output device that SteelSeries Sonar (GG) is currently routing to** — instead of
the Sonar *Game* channel.

## Download

Grab a zip from [Releases](https://github.com/hartmanfrost/SonarKnob/releases)
(win-x64), unzip anywhere, then run `Install-SonarKnobService.ps1` (see below):

- **`SonarKnob-v*-win-x64.zip`** (~1.3 MB) — needs the
  [.NET 8 Desktop Runtime](https://dotnet.microsoft.com/download/dotnet/8.0).
- **`SonarKnob-v*-win-x64-standalone.zip`** (~65 MB) — single-file exe with the
  runtime bundled; nothing to install. (WinForms apps can't be trimmed, hence
  the size.)

Or build from source.

## Why this is needed

When SteelSeries Sonar is on, it sets its own virtual device
`SteelSeries Sonar - Gaming` as the Windows **default** output. Your volume keys
send standard `Volume Up/Down/Mute` to the default device, so they end up
controlling the Sonar *Game* channel. SteelSeries does not allow binding the knob
to the Master / output device
([support article](https://support.steelseries.com/hc/en-us/articles/26333237457421-Can-I-control-Master-volume)).

SonarKnob fixes this in the background:

1. A global low-level keyboard hook intercepts `Volume Up/Down/Mute` and
   **swallows** them (so the Sonar Game channel is never touched).
2. It finds the device Sonar outputs to (see below) and changes **that** device's
   volume (±5% per detent) / toggles mute, showing a small on-screen indicator.

### How the output device is detected

- **Primary — Sonar's own config.** Sonar persists its settings in a SQLite database
  at `%ProgramData%\SteelSeries\GG\apps\sonar\db\database.db`. The `key_value` table
  holds the selected output endpoint per channel: `LAST_SELECTED_GAME` (and, with
  "link all" on, the other render channels) is a Windows endpoint id like
  `{0.0.0.00000000}.{guid}`. SonarKnob reads this **read-only** while GG is running
  and maps the id to the device. This is authoritative and known even when the device
  is offline (e.g. Bluetooth headphones in standby — the tray shows it as `(offline)`).
- **Fallback — live audio session.** If the config can't be read, it scans active,
  **non-virtual** render endpoints for one hosting a session owned by a SteelSeries
  process (`SteelSeriesSonar` / `SteelSeriesEngine` / `SteelSeriesGG`).

Detection is dynamic: change Sonar's output device and SonarKnob follows within a few
seconds. If the device is offline or no output is found, the keys fall back to normal
Windows behavior.

> Note: this controls the **device's Windows volume** (the endpoint level of e.g. your
> headphones). Sonar additionally has its own internal out-gain
> (`HEADPHONE_OUT_VOLUME` / the Sonar UI slider) which is a separate stage.

## Run as a background service (autostart)

> **Why not a real Windows Service?** A session‑0 Windows Service **cannot** install a
> low-level keyboard hook for the interactive desktop — input events never reach
> session 0, so the knob would do nothing. The supported equivalent for an input‑hook
> app is a **logon Scheduled Task** that runs in your interactive session with highest
> privileges. The scripts below register exactly that: it auto-starts at logon, runs
> hidden, and restarts on failure — i.e. it behaves like a service while actually
> working.

Install (registers + starts; self-elevates via UAC):

```powershell
powershell -ExecutionPolicy Bypass -File .\Install-SonarKnobService.ps1
```

Uninstall (stops + removes the task; self-elevates via UAC):

```powershell
powershell -ExecutionPolicy Bypass -File .\Uninstall-SonarKnobService.ps1
```

The install script publishes the app first if `publish\SonarKnob.exe` is missing.
The task is named **SonarKnob** (visible in Task Scheduler).

## Manual usage (without the service)

Run `publish\SonarKnob.exe`. It sits in the system tray. Right-click for:

- **Sonar output: …** — shows the currently detected device.
- **Start with Windows** — simple per-user autostart (`HKCU\…\Run\SonarKnob`).
  Not needed if you installed the service; the install/uninstall scripts manage this
  entry for you.
- **Exit**.

Only one instance runs at a time (single-instance mutex), so the service task and a
manual launch won't double up.

### Diagnostics

```
SonarKnob.exe --probe                 # console: endpoints, sessions, config, resolver pick
SonarKnob.exe --probe-file report.txt # same report written to a file (no console)
SonarKnob.exe --apply 0 result.txt    # resolve + write volume back (0 = non-destructive self-test)
```

`--probe` lists every active render endpoint, its audio sessions/processes, the value
read from Sonar's config (`LAST_SELECTED_GAME`) and the device it maps to, and the
resolver's final pick. `--apply <delta> <file>` exercises the real resolve + volume
path without keyboard injection (use `0` to verify detection without changing volume).

## Build

```
dotnet build -c Release
dotnet publish -c Release -o publish        # framework-dependent (needs .NET 8 Desktop runtime)

# standalone single-file exe (no .NET needed on the target machine, ~70 MB):
dotnet publish -c Release -r win-x64 --self-contained true -o publish `
  -p:PublishSingleFile=true -p:EnableCompressionInSingleFile=true `
  -p:IncludeNativeLibrariesForSelfExtract=true
```

Target: `net8.0-windows`, WinForms, NAudio 2.2.1, Microsoft.Data.Sqlite 8.0.8.

## Tuning

- **Step size:** `StepAmount` in `TrayContext.cs` (default `0.05` = 5%).
- **Sonar config:** key/DB path in `SonarConfigReader.cs` (`LAST_SELECTED_GAME`,
  `apps\sonar\db\database.db`).
- **Fallback processes:** `SonarProcessNames` in `SonarOutputResolver.cs`.
- **Cache refresh:** device/config TTLs in `SonarOutputResolver.cs` / warm-up interval
  in `TrayContext.cs`.

## Limitations

- If Sonar routes different channels to *different* physical devices (link-all off),
  SonarKnob follows the `GAME` channel's device.
- Controls the endpoint (Windows) volume of the output device — for some headsets a
  separate hardware/EU volume limiter may still cap loudness.
