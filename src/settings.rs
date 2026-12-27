//! User settings, stored as JSON in `%APPDATA%\U92Knob\settings.json`.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Position {
    pub const ALL: [Position; 6] = [
        Position::TopLeft,
        Position::TopCenter,
        Position::TopRight,
        Position::BottomLeft,
        Position::BottomCenter,
        Position::BottomRight,
    ];

    pub fn is_top(self) -> bool {
        matches!(self, Position::TopLeft | Position::TopCenter | Position::TopRight)
    }

    /// 0 = left, 1 = centre, 2 = right.
    pub fn column(self) -> usize {
        match self {
            Position::TopLeft | Position::BottomLeft => 0,
            Position::TopCenter | Position::BottomCenter => 1,
            Position::TopRight | Position::BottomRight => 2,
        }
    }
}

/// What to draw while a fullscreen or borderless app is in front.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum GameMode {
    Compact,
    Full,
    Off,
}

/// What pressing the knob does. Windows cannot tell it from any other mute key.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Press {
    Mute,
    PlayPause,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// Volume change per knob detent. 2 uses Windows' own stepping.
    pub step_percent: u32,
    pub press: Press,
    pub show_overlay: bool,
    pub duration_ms: u32,
    pub position: Position,
    pub show_device_name: bool,
    /// Endpoint id to control. `None` follows Sonar.
    pub device_id: Option<String>,
    pub game_mode: GameMode,
    pub game_position: Position,
    /// Screen for the in-game overlay, a `Monitor::id`. `None` is the screen the game is on.
    pub game_monitor: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            step_percent: 2,
            press: Press::Mute,
            show_overlay: true,
            duration_ms: 2000,
            position: Position::BottomCenter,
            show_device_name: false,
            device_id: None,
            game_mode: GameMode::Compact,
            game_position: Position::BottomCenter,
            game_monitor: None,
        }
    }
}

/// Settings written by the C# versions of SonarKnob.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Legacy {
    step_percent: u32,
    show_osd: bool,
    osd_duration_ms: u32,
    osd_position: u32,
    show_device_name_in_osd: bool,
    manual_device_id: Option<String>,
}

impl Default for Legacy {
    fn default() -> Self {
        Self {
            step_percent: 2,
            show_osd: true,
            osd_duration_ms: 2000,
            osd_position: 0,
            show_device_name_in_osd: false,
            manual_device_id: None,
        }
    }
}

impl From<Legacy> for Settings {
    fn from(l: Legacy) -> Self {
        Settings {
            step_percent: l.step_percent,
            show_overlay: l.show_osd,
            duration_ms: l.osd_duration_ms,
            position: match l.osd_position {
                1 => Position::TopCenter,
                2 => Position::BottomRight,
                3 => Position::TopRight,
                _ => Position::BottomCenter,
            },
            show_device_name: l.show_device_name_in_osd,
            device_id: l.manual_device_id.filter(|s| !s.trim().is_empty()),
            ..Default::default()
        }
    }
}

fn app_data(app: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join(app)
        .join("settings.json")
}

impl Settings {
    /// Reads the settings, importing SonarKnob's on first run.
    pub fn load() -> Self {
        let mut s = match fs::read_to_string(app_data("U92Knob")) {
            Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
            Err(_) => {
                let s = fs::read_to_string(app_data("SonarKnob"))
                    .ok()
                    .and_then(|j| serde_json::from_str::<Legacy>(j.trim_start_matches('\u{feff}')).ok())
                    .map(Settings::from)
                    .unwrap_or_default();
                s.save();
                s
            }
        };
        s.clamp();
        s
    }

    /// Writes to a temporary file first, so a reader never sees half a file.
    pub fn save(&self) {
        let path = app_data("U92Knob");
        let Some(dir) = path.parent() else { return };
        let _ = fs::create_dir_all(dir);
        let tmp = path.with_extension("tmp");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    fn clamp(&mut self) {
        self.step_percent = self.step_percent.clamp(1, 10);
        self.duration_ms = self.duration_ms.clamp(500, 5000);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_sonarknob_settings() {
        let json = r#"{"StepPercent":2,"ShowOsd":true,"OsdDurationMs":1500,"OsdPosition":3,"ShowDeviceNameInOsd":true,"ManualDeviceId":null}"#;
        let s = Settings::from(serde_json::from_str::<Legacy>(json).unwrap());
        assert_eq!((s.step_percent, s.duration_ms, s.position), (2, 1500, Position::TopRight));
        assert!(s.show_device_name && s.device_id.is_none());
        assert_eq!((s.game_mode, s.game_position), (GameMode::Compact, Position::BottomCenter));
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"game_position":"top-left"}"#).unwrap();
        assert_eq!(s, Settings { game_position: Position::TopLeft, ..Default::default() });
        assert_eq!(s.press, Press::Mute);
    }

    #[test]
    fn reads_the_press_action() {
        let s: Settings = serde_json::from_str(r#"{"press":"play-pause"}"#).unwrap();
        assert_eq!(s, Settings { press: Press::PlayPause, ..Default::default() });
    }
}
