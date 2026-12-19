//! hw_customize configuration (TOML at `~/.config/hw_customize/config.toml`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const DEFAULT_TOML: &str = r##"# hw_customize configuration
version = 1

[keyboard.lighting]
# effect: "static" (one colour) or "off" (dark base; per-key colours still apply)
effect = "static"
color = "#ff3ea5"
# brightness = 25      # 0..100; leave unset to keep the keyboard's own level
# Turn the backlight off after this many seconds without typing (saves battery).
# Any key restores it. 0 = never turn off.
idle_off_after_secs = 60

# Per-key colours override the base colour (names: see docs/lighting.md):
# [keyboard.lighting.keys]
# Esc = "#ff0000"

# Mouse buttons (MX Master 4). Buttons: gesture, haptic, smart_shift, middle, back, forward.
# A button is only taken over when it has an action here; others keep their normal behaviour.
# [mouse.buttons.haptic]
# on_press = { type = "command", cmd = "notify-send 'haptic panel'" }
# [mouse.buttons.gesture]
# on_press = { type = "command", cmd = "hyprctl dispatch workspace e+1" }
# A button can also vibrate: on_press = { type = "haptic", waveform = "completed" }

# Haptic feedback of the mouse. Events map a name to a vibration; trigger one from
# anywhere with:  hwd event <name>
[haptic]
# level = 60           # 0..100; leave unset to keep the mouse's own level
[haptic.events]
notification = "happy_alert"
error = "angry_alert"
success = "completed"
warning = "knock"
# Waveforms: sharp_state_change damp_state_change sharp_collision damp_collision
#   subtle_collision happy_alert angry_alert completed square wave firework mad
#   knock jingle ringing whisper_collision
"##;

/// Button names accepted in `[mouse.buttons.<name>]`.
pub const BUTTONS: &[&str] = &[
    "gesture",
    "haptic",
    "smart_shift",
    "middle",
    "back",
    "forward",
];

#[derive(Debug, Error)]
pub enum Error {
    #[error("cannot read {0}: {1}")]
    Read(PathBuf, std::io::Error),
    #[error("cannot write {0}: {1}")]
    Write(PathBuf, std::io::Error),
    #[error("invalid config {0}: {1}")]
    Parse(PathBuf, toml::de::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
    #[error("cannot serialize config: {0}")]
    Serialize(toml::ser::Error),
}

/// RGB colour, written as "#rrggbb" in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub [u8; 3]);

impl Color {
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.strip_prefix('#')?;
        if h.len() != 6 || !h.is_ascii() {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Color([(v >> 16) as u8, (v >> 8) as u8, v as u8]))
    }
}

impl std::fmt::Display for Color {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2])
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s)
            .ok_or_else(|| serde::de::Error::custom(format!("expected \"#rrggbb\", got {s:?}")))
    }
}

/// What the keyboard backlight does. Firmware effects run on the keyboard itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// One colour.
    #[default]
    Static,
    /// All keys dark (per-key colours still apply).
    Off,
    /// Pulsing colour.
    Breathe,
    /// Colour cycling through the whole hue circle.
    Cycle,
    /// A colour wave running across the keys.
    Wave,
    /// A ripple spreading from every pressed key.
    Ripple,
}

/// Brightness curve of the breathing effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    #[default]
    Sine,
    Square,
    Triangle,
    Sawtooth,
    SharkFin,
    Exponential,
}

impl Form {
    /// Firmware value of the form parameter.
    pub fn code(self) -> u8 {
        match self {
            Form::Sine => 1,
            Form::Square => 2,
            Form::Triangle => 3,
            Form::Sawtooth => 4,
            Form::SharkFin => 5,
            Form::Exponential => 6,
        }
    }
}

/// Travel direction of the wave effect (those the G515 can draw).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Right,
    Left,
    Up,
    Down,
    CenterOut,
    CenterIn,
}

impl Direction {
    /// Firmware value of the direction parameter.
    pub fn code(self) -> u8 {
        match self {
            Direction::Right => 1,
            Direction::Down => 2,
            Direction::CenterOut => 3,
            Direction::Left => 6,
            Direction::Up => 7,
            Direction::CenterIn => 8,
        }
    }
}

fn default_tick() -> String {
    "sharp_state_change".into()
}

fn default_choose() -> String {
    "completed".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lighting {
    #[serde(default)]
    pub effect: Effect,
    #[serde(default = "default_color")]
    pub color: Color,
    /// 0..=100; `None` leaves the keyboard's own brightness alone.
    #[serde(default)]
    pub brightness: Option<u16>,
    /// Backlight off after this many idle seconds; 0 = never.
    #[serde(default = "default_idle")]
    pub idle_off_after_secs: u16,
    /// Per-key overrides by key name.
    #[serde(default)]
    pub keys: BTreeMap<String, Color>,
    /// Effect cycle length in milliseconds (200..=5000); `None` = the effect's default.
    #[serde(default)]
    pub period_ms: Option<u16>,
    /// How strong the effect is, 0..=100 percent.
    #[serde(default = "full")]
    pub intensity: u8,
    /// Colour saturation of cycle/wave/ripple, 0..=100 percent.
    #[serde(default = "full")]
    pub saturation: u8,
    /// Breathing curve.
    #[serde(default)]
    pub form: Form,
    /// Wave direction.
    #[serde(default)]
    pub direction: Direction,
}

fn full() -> u8 {
    100
}

fn default_idle() -> u16 {
    60
}

fn default_color() -> Color {
    Color([0xff, 0x3e, 0xa5])
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            effect: Effect::Static,
            color: default_color(),
            brightness: None,
            idle_off_after_secs: default_idle(),
            keys: BTreeMap::new(),
            period_ms: None,
            intensity: 100,
            saturation: 100,
            form: Form::default(),
            direction: Direction::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Keyboard {
    #[serde(default)]
    pub lighting: Lighting,
    #[serde(default)]
    pub battery: BatteryDisplay,
}

/// Show the battery charge of the keyboard and the mouse on rows of keys:
/// each key is one step of the charge (10 keys = 10 % per key, 4 keys = 25 %).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatteryDisplay {
    #[serde(default)]
    pub enabled: bool,
    /// Show the keyboard's own charge.
    #[serde(default = "yes")]
    pub show_keyboard: bool,
    /// Show the mouse's charge.
    #[serde(default = "yes")]
    pub show_mouse: bool,
    #[serde(default = "default_kb_keys")]
    pub keyboard_keys: Vec<String>,
    #[serde(default = "default_mouse_keys")]
    pub mouse_keys: Vec<String>,
    /// Above 50 %.
    #[serde(default = "good_color")]
    pub good: Color,
    /// 21..=50 %.
    #[serde(default = "mid_color")]
    pub mid: Color,
    /// 20 % and below.
    #[serde(default = "low_color")]
    pub low: Color,
    /// While charging.
    #[serde(default = "charging_color")]
    pub charging: Color,
    /// Unfilled keys (and everything while the device is offline).
    #[serde(default = "empty_color")]
    pub empty: Color,
}

fn yes() -> bool {
    true
}
fn default_kb_keys() -> Vec<String> {
    "1234567890".chars().map(|c| c.to_string()).collect()
}
fn default_mouse_keys() -> Vec<String> {
    (1..=4).map(|n| format!("F{n}")).collect()
}
fn good_color() -> Color {
    Color([0x22, 0xc5, 0x5e])
}
fn mid_color() -> Color {
    Color([0xfb, 0xbf, 0x24])
}
fn low_color() -> Color {
    Color([0xef, 0x44, 0x44])
}
fn charging_color() -> Color {
    Color([0x00, 0xe5, 0xff])
}
fn empty_color() -> Color {
    Color([0x20, 0x20, 0x30])
}

impl Default for BatteryDisplay {
    fn default() -> Self {
        BatteryDisplay {
            enabled: false,
            show_keyboard: true,
            show_mouse: true,
            keyboard_keys: default_kb_keys(),
            mouse_keys: default_mouse_keys(),
            good: good_color(),
            mid: mid_color(),
            low: low_color(),
            charging: charging_color(),
            empty: empty_color(),
        }
    }
}

impl BatteryDisplay {
    /// Colours for one gauge. `percent = None` (device offline) leaves every key empty.
    /// A key is filled when the charge covers its whole step; the boundary key is blended.
    pub fn gauge(
        &self,
        keys: &[String],
        percent: Option<u8>,
        charging: bool,
    ) -> Vec<(String, Color)> {
        let fill = match percent {
            _ if charging => self.charging,
            Some(p) if p <= 20 => self.low,
            Some(p) if p <= 50 => self.mid,
            _ => self.good,
        };
        let n = keys.len() as f32;
        keys.iter()
            .enumerate()
            .map(|(i, k)| {
                let share = percent.map_or(0.0, |p| {
                    (f32::from(p.min(100)) * n / 100.0 - i as f32).clamp(0.0, 1.0)
                });
                let mix = |a: u8, b: u8| {
                    (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8
                };
                let c = Color([
                    mix(self.empty.0[0], fill.0[0]),
                    mix(self.empty.0[1], fill.0[1]),
                    mix(self.empty.0[2], fill.0[2]),
                ]);
                (k.clone(), c)
            })
            .collect()
    }
}

/// What a button does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Action {
    /// Run a shell command (`sh -c`).
    Command { cmd: String },
    /// Vibrate the mouse with a named waveform.
    Haptic { waveform: String },
    /// Hold the button to show a radial menu (plugin `henaniomu.radial`), flick, release to choose.
    Radial {
        menu: String,
        /// Waveform when the highlighted sector changes; empty = no vibration.
        #[serde(default = "default_tick")]
        tick: String,
        /// Waveform when a sector is chosen; empty = no vibration.
        #[serde(default = "default_choose")]
        choose: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Button {
    #[serde(default)]
    pub on_press: Option<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Mouse {
    #[serde(default)]
    pub buttons: BTreeMap<String, Button>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Haptic {
    /// 0..=100; `None` leaves the mouse's own level alone.
    #[serde(default)]
    pub level: Option<u8>,
    /// Event name -> waveform name.
    #[serde(default)]
    pub events: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub keyboard: Keyboard,
    #[serde(default)]
    pub mouse: Mouse,
    #[serde(default)]
    pub haptic: Haptic,
}

fn one() -> u32 {
    1
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: 1,
            keyboard: Keyboard::default(),
            mouse: Mouse::default(),
            haptic: Haptic::default(),
        }
    }
}

impl Config {
    pub fn from_toml(s: &str, path: &Path) -> Result<Config, Error> {
        let c: Config = toml::from_str(s).map_err(|e| Error::Parse(path.to_owned(), e))?;
        c.validate()?;
        Ok(c)
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.version != 1 {
            return Err(Error::Invalid(format!(
                "unsupported version {}",
                self.version
            )));
        }
        if let Some(b) = self.keyboard.lighting.brightness {
            if b > 100 {
                return Err(Error::Invalid(format!(
                    "brightness {b} out of range 0..=100"
                )));
            }
        }
        let l = &self.keyboard.lighting;
        if let Some(p) = l.period_ms {
            if !(200..=5000).contains(&p) {
                return Err(Error::Invalid(format!(
                    "period_ms {p} out of range 200..=5000"
                )));
            }
        }
        if l.intensity > 100 || l.saturation > 100 {
            return Err(Error::Invalid(
                "intensity and saturation must be 0..=100".into(),
            ));
        }
        let b = &self.keyboard.battery;
        for (what, keys) in [
            ("keyboard_keys", &b.keyboard_keys),
            ("mouse_keys", &b.mouse_keys),
        ] {
            if keys.is_empty() || keys.len() > 12 {
                return Err(Error::Invalid(format!(
                    "battery {what}: 1..=12 keys expected"
                )));
            }
            if let Some(bad) = keys.iter().find(|k| hidpp::keymap::by_name(k).is_none()) {
                return Err(Error::Invalid(format!(
                    "battery {what}: unknown key {bad:?}"
                )));
            }
        }
        if let Some(l) = self.haptic.level {
            if l > 100 {
                return Err(Error::Invalid(format!(
                    "haptic level {l} out of range 0..=100"
                )));
            }
        }
        for (event, wave) in &self.haptic.events {
            if hidpp::haptic::waveform_id(wave).is_none() {
                return Err(Error::Invalid(format!(
                    "haptic event {event:?}: unknown waveform {wave:?}"
                )));
            }
        }
        for (name, b) in &self.mouse.buttons {
            if let Some(Action::Haptic { waveform }) = &b.on_press {
                if hidpp::haptic::waveform_id(waveform).is_none() {
                    return Err(Error::Invalid(format!(
                        "button {name:?}: unknown waveform {waveform:?}"
                    )));
                }
            }
        }
        for (name, b) in &self.mouse.buttons {
            if let Some(Action::Radial { menu, .. }) = &b.on_press {
                if menu.is_empty()
                    || menu.len() > 40
                    || !menu
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    return Err(Error::Invalid(format!(
                        "button {name:?}: bad radial menu name {menu:?}"
                    )));
                }
            }
        }
        for name in self.mouse.buttons.keys() {
            if !BUTTONS.contains(&name.as_str()) {
                return Err(Error::Invalid(format!(
                    "unknown mouse button {name:?} (expected one of {})",
                    BUTTONS.join(", ")
                )));
            }
        }
        Ok(())
    }

    /// `$XDG_CONFIG_HOME/hw_customize/config.toml` (or `~/.config/...`).
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("hw_customize").join("config.toml")
    }

    pub fn load(path: &Path) -> Result<Config, Error> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::Read(path.to_owned(), e))?;
        Config::from_toml(&text, path)
    }

    /// Serialize to TOML (comments of a hand-edited file are not preserved).
    pub fn to_toml(&self) -> Result<String, Error> {
        let body = toml::to_string_pretty(self).map_err(Error::Serialize)?;
        Ok(format!(
            "# hw_customize configuration (saved by the web UI; see README.md for the options)\n{body}"
        ))
    }

    /// Validate, then replace the file atomically (temp file + rename), keeping the
    /// previous version as `<file>.bak`.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        self.validate()?;
        let text = self.to_toml()?;
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(dir).map_err(|e| Error::Write(dir.to_owned(), e))?;
        if path.exists() {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            std::fs::copy(path, PathBuf::from(bak))
                .map_err(|e| Error::Write(path.to_owned(), e))?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, text).map_err(|e| Error::Write(tmp.clone(), e))?;
        std::fs::rename(&tmp, path).map_err(|e| Error::Write(path.to_owned(), e))
    }

    /// Load the file, creating it with defaults when it does not exist.
    pub fn load_or_create(path: &Path) -> Result<Config, Error> {
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| Error::Write(dir.to_owned(), e))?;
            }
            std::fs::write(path, DEFAULT_TOML).map_err(|e| Error::Write(path.to_owned(), e))?;
        }
        Config::load(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> PathBuf {
        PathBuf::from("test.toml")
    }

    #[test]
    fn default_file_parses_to_pink_static() {
        let c = Config::from_toml(DEFAULT_TOML, &p()).unwrap();
        assert_eq!(c.keyboard.lighting.effect, Effect::Static);
        assert_eq!(c.keyboard.lighting.color, Color([0xff, 0x3e, 0xa5]));
        assert_eq!(c.keyboard.lighting.brightness, None);
        assert_eq!(c.keyboard.lighting.idle_off_after_secs, 60);
        assert_eq!(c.keyboard, Config::default().keyboard);
        assert_eq!(c.mouse, Config::default().mouse);
        // The shipped file maps four example events; the in-code default has none.
        assert_eq!(c.haptic.events.len(), 4);
        assert_eq!(c.haptic.events["notification"], "happy_alert");
    }

    #[test]
    fn per_key_and_brightness() {
        let t = "[keyboard.lighting]\neffect = \"off\"\nbrightness = 40\n[keyboard.lighting.keys]\nEsc = \"#ff0000\"\n";
        let c = Config::from_toml(t, &p()).unwrap();
        assert_eq!(c.keyboard.lighting.effect, Effect::Off);
        assert_eq!(c.keyboard.lighting.brightness, Some(40));
        assert_eq!(c.keyboard.lighting.keys["Esc"], Color([255, 0, 0]));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Config::from_toml("[keyboard.lighting]\ncolor = \"red\"\n", &p()).is_err());
        assert!(Config::from_toml("[keyboard.lighting]\nbrightness = 101\n", &p()).is_err());
        assert!(Config::from_toml("[keyboard.lighting]\nefect = \"static\"\n", &p()).is_err());
        assert!(Config::from_toml("version = 2\n", &p()).is_err());
    }

    #[test]
    fn idle_setting() {
        let c = Config::from_toml("[keyboard.lighting]\nidle_off_after_secs = 0\n", &p()).unwrap();
        assert_eq!(c.keyboard.lighting.idle_off_after_secs, 0);
        assert!(
            Config::from_toml("[keyboard.lighting]\nidle_off_after_secs = 70000\n", &p()).is_err()
        );
    }

    #[test]
    fn button_actions() {
        let t = "[mouse.buttons.haptic]\non_press = { type = \"command\", cmd = \"echo hi\" }\n";
        let c = Config::from_toml(t, &p()).unwrap();
        assert_eq!(
            c.mouse.buttons["haptic"].on_press,
            Some(Action::Command {
                cmd: "echo hi".into()
            })
        );
        assert!(Config::from_toml("[mouse.buttons.nope]\n", &p()).is_err());
        assert!(Config::from_toml(
            "[mouse.buttons.haptic]\non_press = { type = \"teleport\" }\n",
            &p()
        )
        .is_err());
    }

    #[test]
    fn haptic_events_and_actions() {
        let t = "[haptic]\nlevel = 50\n[haptic.events]\nnotification = \"happy_alert\"\n[mouse.buttons.haptic]\non_press = { type = \"haptic\", waveform = \"completed\" }\n";
        let c = Config::from_toml(t, &p()).unwrap();
        assert_eq!(c.haptic.level, Some(50));
        assert_eq!(c.haptic.events["notification"], "happy_alert");
        assert!(Config::from_toml("[haptic.events]\nx = \"bogus\"\n", &p()).is_err());
        assert!(Config::from_toml("[haptic]\nlevel = 101\n", &p()).is_err());
        assert!(Config::from_toml(
            "[mouse.buttons.haptic]\non_press = { type = \"haptic\", waveform = \"x\" }\n",
            &p()
        )
        .is_err());
    }

    #[test]
    fn color_roundtrip() {
        let c = Color::parse("#0a1B2c").unwrap();
        assert_eq!(c.to_string(), "#0a1b2c");
        assert_eq!(Color::parse("0a1b2c"), None);
        assert_eq!(Color::parse("#12345"), None);
    }

    #[test]
    fn empty_file_is_default() {
        assert_eq!(Config::from_toml("", &p()).unwrap(), Config::default());
    }

    #[test]
    fn battery_gauge_steps() {
        let b = BatteryDisplay::default();
        let g = b.gauge(&b.keyboard_keys, Some(85), false);
        assert_eq!(g.len(), 10);
        assert_eq!(g[7].1, b.good); // 8 full keys
        assert_eq!(g[9].1, b.empty); // 85 % does not reach key 10
        assert_ne!(g[8].1, b.good); // boundary key is blended
        assert_ne!(g[8].1, b.empty);
        let low = b.gauge(&b.mouse_keys, Some(10), false);
        assert_ne!(low[0].1, b.empty);
        assert_eq!(low[3].1, b.empty);
        let charging = b.gauge(&b.mouse_keys, Some(100), true);
        assert!(charging.iter().all(|(_, c)| *c == b.charging));
        let off = b.gauge(&b.mouse_keys, None, false);
        assert!(off.iter().all(|(_, c)| *c == b.empty));
    }

    #[test]
    fn effects_and_battery_validate() {
        let t = |extra: &str| Config::from_toml(&format!("version = 1\n{extra}"), &p());
        assert!(t("[keyboard.lighting]\neffect = \"breathe\"\nperiod_ms = 2000\nform = \"shark_fin\"\ndirection = \"center_out\"").is_ok());
        assert!(t("[keyboard.lighting]\nperiod_ms = 50").is_err());
        assert!(t("[keyboard.battery]\nenabled = true\nmouse_keys = [\"F1\", \"nope\"]").is_err());
        assert!(t("[keyboard.battery]\nkeyboard_keys = []").is_err());
        assert!(t("[keyboard.battery]\nenabled = true").is_ok());
    }

    #[test]
    fn radial_action_parses() {
        let c = Config::from_toml(
            "version = 1\n[mouse.buttons.haptic]\non_press = { type = \"radial\", menu = \"actions\" }",
            &p(),
        )
        .unwrap();
        assert_eq!(
            c.mouse.buttons["haptic"].on_press,
            Some(Action::Radial {
                menu: "actions".into(),
                tick: default_tick(),
                choose: default_choose()
            })
        );
        assert!(Config::from_toml(
            "version = 1\n[mouse.buttons.haptic]\non_press = { type = \"radial\", menu = \"a b;\" }",
            &p()
        )
        .is_err());
    }
}
