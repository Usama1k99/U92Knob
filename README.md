<p align="center"><img src="assets/icon.png" width="112" alt="U92Knob icon"></p>

# U92Knob

**Your keyboard's volume knob, controlling the device you actually hear, even with SteelSeries Sonar on.**

> U92Knob is a fork of [SonarKnob](https://github.com/hartmanfrost/SonarKnob) by Vladyslav Kovalenko ([@hartmanfrost](https://github.com/hartmanfrost)).
> The original idea and the way Sonar's output device is found come from there. U92Knob is a rewrite in Rust with Windows-style volume steps, a new overlay that is safe in fullscreen games, and a new settings window.

When SteelSeries Sonar is on, Windows sends the volume keys to Sonar's virtual *Gaming* device instead of your headphones or speakers. U92Knob catches those keys and changes the volume of the real device behind Sonar.

![The overlay on the desktop and the compact overlay in a game](assets/overlay.png)

## Download

1. Get **`U92Knob.exe`** from the [latest release](https://github.com/Usama1k99/U92Knob/releases/latest).
2. Run it. There is nothing to install.
3. Click the tray icon for settings, and turn on **Start with Windows** if you want it.

The file is not code-signed, so Windows may show "Windows protected your PC" the first time. Choose **More info**, then **Run anyway**. Needs 64-bit Windows 10 or 11.

## What it does

- **Steps like Windows.** Each detent moves along the same 2% grid Windows uses: from 31% up goes to 34, down goes to 30. Turning up unmutes, turning down does not. You can pick another step from 1% to 10%.
- **Press to mute, or to play and pause.** Choose what pressing the knob does. Play/pause works with whatever Windows is playing: Spotify, a browser, a video player.
- **Looks and moves like the Windows 11 flyout.** Position, size, timing and curves were measured from the real one. It runs at your screen's refresh rate.
- **Small in games.** Over a borderless game it becomes a slim pill close to the screen edge. Choose any corner or centre edge, use the full-size overlay, or turn it off.
- **On your other monitor, if you like.** With two or more screens you can send the in-game overlay to any of them. It then shows even in exclusive fullscreen.
- **Follows Sonar.** Change Sonar's output device and the knob follows. Streamer mode is supported. With Sonar off, it controls the Windows default device.
- **Light.** One 0.6 MB file, 25 to 30 MB of memory (only about 4 MB of it its own), and no CPU use while idle.

![Settings window](assets/settings.png)

## Games

| Display mode | Knob | Overlay on the game's screen | Overlay on another screen |
|---|---|---|---|
| Borderless, windowed fullscreen | Works | Visible | Visible |
| Exclusive fullscreen | Works | Not visible | Visible |

In exclusive fullscreen, Windows either hides another program's window or ends the game's fullscreen mode, which drops you on the desktop. U92Knob always takes the first option, so the game is never interrupted. To see the overlay, set the game to borderless, or pick another monitor for it: the list next to **In borderless games** in the settings appears when more than one screen is connected. Screens can be plugged in and out at any time. While the chosen one is missing, the overlay uses the game's screen.

U92Knob does not inject anything into games.

**The knob does nothing in one particular game?** The game probably runs as administrator, and Windows hides its key presses from normal programs. Run [`scripts/Install-ElevatedTask.ps1`](scripts/Install-ElevatedTask.ps1) to start U92Knob as administrator at sign-in. [`Uninstall-ElevatedTask.ps1`](scripts/Uninstall-ElevatedTask.ps1) undoes it.

## Coming from SonarKnob

Exit SonarKnob first. On its first start, U92Knob imports SonarKnob's settings. If you installed SonarKnob's scheduled task, remove it with SonarKnob's own uninstall script.

## How it works

- A low-level keyboard hook catches the three volume keys (up, down and mute, which is the knob press). It only posts a message and returns, so typing is never delayed. If there is no device to control, the keys go to Windows untouched.
- A second thread changes the volume through Windows' own `IAudioEndpointVolume` interface and draws the overlay with Direct2D.
- The device comes from Sonar's settings database, opened read-only: `%ProgramData%\SteelSeries\GG\apps\sonar\db\database.db`. It is read again only when the file changes. If it cannot be read, U92Knob looks for the device a SteelSeries process is playing to.
- The overlay window is layered and click-through while a game is in front. That combination matters: any other topmost window ends exclusive fullscreen, even one that never takes focus.

Settings are stored in `%APPDATA%\U92Knob\settings.json`.

## Command line

| Command | |
|---|---|
| `U92Knob.exe` | Start, or open settings if it is already running |
| `U92Knob.exe --settings` | Open settings |
| `U92Knob.exe --probe` | Print devices, Sonar's choice and the device being controlled |
| `U92Knob.exe --quit` | Exit the running copy |

## Limits

- Windows sees a knob press as the ordinary mute key. If you set it to play/pause, every mute key on the PC does the same, including a separate one on your keyboard. You can still mute from the settings window or by clicking the speaker on the desktop overlay.
- If Sonar sends its channels to different devices, the knob controls the *Game* channel's device.
- The settings window works with the keyboard, but does not describe itself to screen readers yet.

## Build

Needs [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```
cargo build --release
```

The result is `target\release\U92Knob.exe`. Pushing a tag such as `v2.0.0` builds and publishes a release.

## Licence

[MIT](LICENSE). Copyright 2026 Vladyslav Kovalenko (SonarKnob) and Syed Usama (U92Knob).
