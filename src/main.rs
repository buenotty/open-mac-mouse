// Open Mac Mouse: the background agent. The settings window is a separate SwiftUI program (settings/).
mod agent;
mod buttons;
mod engine;
mod i18n;
mod swipe;
mod system;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Remap {
    pub button: u8,
    pub kind: String, // click | double | hold | drag | scroll
    pub effect: String,
}

/// Overrides for one app, applied while it is in front.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Profile {
    pub app: String, // bundle identifier
    pub name: String,
    pub scroll_on: bool,
    pub buttons_on: bool,
    pub reverse_direction: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Profile { app: String::new(), name: String::new(), scroll_on: true, buttons_on: true, reverse_direction: false }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub language: String, // auto | en | pt
    pub menu_bar_icon: bool,
    pub open_at_login: bool,
    pub buttons_on: bool,
    pub scroll_on: bool,
    pub check_for_updates: bool,
    pub lock_pointer_during_drag: bool,
    pub smoothness: f32,  // 0 (off) ..= 100
    pub speed_level: f32, // 0 ..= 100
    pub system_speed: bool,
    pub reverse_direction: bool,
    pub precise: bool,
    pub mod_horizontal: usize,
    pub mod_swift: usize,
    pub mod_precise: usize,
    pub mod_zoom: usize,
    pub custom_pointer: bool,
    pub tracking_speed: f32, // 0 ..= 3, the macOS "tracking speed" scale
    pub no_acceleration: bool,
    pub remaps: Vec<Remap>,
    pub profiles: Vec<Profile>,
}

pub fn remap(button: u8, kind: &str, effect: &str) -> Remap {
    Remap { button, kind: kind.into(), effect: effect.into() }
}

pub fn default_remaps(five: bool) -> Vec<Remap> {
    if five {
        vec![
            remap(4, "click", "Back"),
            remap(4, "drag", "Spaces & Mission Control"),
            remap(4, "scroll", "Desktop & Apps"),
            remap(5, "click", "Forward"),
            remap(5, "drag", "Scroll & Navigate"),
            remap(5, "scroll", "Zoom In or Out"),
        ]
    } else {
        vec![
            remap(3, "click", "Mission Control"),
            remap(3, "double", "Apps"),
            remap(3, "hold", "Show Desktop"),
            remap(3, "drag", "Spaces & Mission Control"),
        ]
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: true,
            language: "auto".into(),
            menu_bar_icon: true,
            open_at_login: true,
            buttons_on: true,
            scroll_on: true,
            check_for_updates: true,
            lock_pointer_during_drag: false,
            smoothness: 20.0,
            speed_level: 40.0,
            system_speed: false,
            reverse_direction: false,
            precise: false,
            mod_horizontal: 0,
            mod_swift: 1,
            mod_precise: 2,
            mod_zoom: 3,
            custom_pointer: false,
            tracking_speed: 1.0,
            no_acceleration: false,
            remaps: default_remaps(true),
            profiles: Vec::new(),
        }
    }
}

// Remote desktops turn every scroll event into wheel notches on the other machine, so the glide's
// many small pixel events run away there. They get the wheel untouched unless a rule says otherwise.
const RAW_WHEEL_APPS: [&str; 5] = [
    "com.carriez.rustdesk",
    "com.microsoft.rdc.macos",
    "com.philandro.anydesk",
    "com.teamviewer.TeamViewer",
    "tv.parsec.www",
];

impl Config {
    /// The settings in force while the app `bundle_id` is in front.
    pub fn for_app(&self, bundle_id: &str) -> Config {
        let mut c = self.clone();
        if let Some(p) = self.profiles.iter().find(|p| p.app == bundle_id) {
            c.scroll_on &= p.scroll_on;
            c.buttons_on &= p.buttons_on;
            c.reverse_direction = p.reverse_direction;
        } else if RAW_WHEEL_APPS.contains(&bundle_id) {
            c.scroll_on = false;
        }
        c
    }

    // The file can be edited by hand: keep every number inside what the code expects.
    fn sanitize(&mut self) {
        let fix = |v: f32, max: f32, fallback: f32| if v.is_finite() { v.clamp(0.0, max) } else { fallback };
        self.smoothness = fix(self.smoothness, 100.0, 20.0);
        self.speed_level = fix(self.speed_level, 100.0, 40.0);
        self.tracking_speed = fix(self.tracking_speed, 3.0, 1.0);
        for m in [&mut self.mod_horizontal, &mut self.mod_swift, &mut self.mod_precise, &mut self.mod_zoom] {
            *m = (*m).min(3);
        }
        self.remaps.retain(|m| (3..=31).contains(&m.button) && buttons::effects_for(&m.kind).contains(&m.effect.as_str()));
        self.remaps.truncate(64);
        self.profiles.truncate(64);
    }
}

pub fn config_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config/open-mac-mouse/config.json")
}

// Also reads 0.1 files, which stored "smooth" and "speed" as words.
pub fn parse_config(text: &str) -> Option<Config> {
    let old: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut cfg: Config = serde_json::from_str(text).ok()?;
    if let Some(s) = old["smooth"].as_str() {
        cfg.smoothness = match s {
            "off" => 0.0,
            "low" => 25.0,
            "regular" => 45.0,
            _ => 66.0,
        };
        cfg.remaps = default_remaps(true); // 0.1 button actions never worked
    }
    if let Some(s) = old["speed"].as_str() {
        cfg.system_speed = s == "system";
        cfg.speed_level = match s {
            "low" => 25.0,
            "high" => 75.0,
            _ => 50.0,
        };
    }
    cfg.sanitize();
    Some(cfg)
}

pub fn try_load() -> Option<Config> {
    parse_config(&std::fs::read_to_string(config_path()).ok()?)
}

pub fn load() -> Config {
    let path = config_path();
    if path.exists() && try_load().is_none() {
        if let Err(e) = std::fs::copy(&path, path.with_extension("json.bak")) {
            eprintln!("could not back up the unreadable settings: {e}");
        }
    }
    try_load()
        .or_else(|| {
            let legacy = config_path().parent()?.parent()?.join("free-mouse-fix/config.json");
            parse_config(&std::fs::read_to_string(legacy).ok()?)
        })
        .unwrap_or_default()
}

fn main() {
    agent::run(std::env::args().any(|a| a == "--background"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_0_1_files_and_repairs_bad_values() {
        let old = parse_config(r#"{"enabled":false,"smooth":"off","speed":"high"}"#).unwrap();
        assert_eq!((old.enabled, old.smoothness, old.speed_level), (false, 0.0, 75.0));
        let bad = parse_config(r#"{"mod_zoom":99,"speed_level":1e9,"remaps":[{"button":0,"kind":"click","effect":"Back"},{"button":4,"kind":"click","effect":"rm -rf"}]}"#).unwrap();
        assert_eq!((bad.mod_zoom, bad.speed_level, bad.remaps.len()), (3, 100.0, 0));
        assert!(parse_config("not json").is_none());
    }

    #[test]
    fn profiles_apply_only_to_their_app() {
        let mut c = Config::default();
        c.profiles.push(Profile { app: "com.example.game".into(), scroll_on: false, reverse_direction: false, ..Profile::default() });
        assert!(!c.for_app("com.example.game").scroll_on);
        assert_eq!(c.for_app("com.apple.Safari"), c);
        assert!(!c.for_app("com.carriez.rustdesk").scroll_on);
        c.profiles.push(Profile { app: "com.carriez.rustdesk".into(), ..Profile::default() });
        assert!(c.for_app("com.carriez.rustdesk").scroll_on);
    }

    #[test]
    fn default_remaps_survive_sanitize() {
        for five in [true, false] {
            let mut c = Config { remaps: default_remaps(five), ..Config::default() };
            c.sanitize();
            assert_eq!(c.remaps, default_remaps(five));
        }
    }
}
