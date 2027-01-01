//! Saved settings: %APPDATA%\Akari\config.json. Missing or invalid fields fall back
//! to defaults, so a hand-edited file never stops the service from starting.

use crate::effects::{Effect, Kind, parse_hex, to_hex};
use crate::engine::Settings;
use crate::problem_list::Problem;
use crate::words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// One look: what the Lighting page edits. The main look lives in `Config` itself; this form is
/// used for a device with a look of its own and inside saved profiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// An effect name, or "off" for a device that stays dark.
    pub effect: String,
    pub color: String,
    pub color2: String,
    pub speed: f32,
    /// 0–100.
    pub brightness: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self { effect: "static".into(), color: "#9B30FF".into(), color2: "#3B82FF".into(), speed: 1.0, brightness: 100.0 }
    }
}

impl Look {
    /// The look as an effect, with anything invalid replaced by its default.
    pub fn effect(&self) -> Effect {
        let d = Look::default();
        let off = self.effect.eq_ignore_ascii_case("off");
        Effect {
            kind: Kind::parse(&self.effect).unwrap_or(Kind::Static),
            color: parse_hex(&self.color).or_else(|| parse_hex(&d.color)).unwrap(),
            color2: parse_hex(&self.color2).or_else(|| parse_hex(&d.color2)).unwrap(),
            speed: if self.speed.is_finite() { self.speed.clamp(0.01, 20.0) } else { 1.0 },
            brightness: if off || !self.brightness.is_finite() { 0.0 } else { (self.brightness / 100.0).clamp(0.0, 1.0) },
        }
    }
}

/// A saved look with a name: the main look plus every device's own look.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    #[serde(flatten)]
    pub look: Look,
    pub device_effects: BTreeMap<String, Look>,
}

/// More profiles than this don't fit the tray menu.
pub const MAX_PROFILES: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "de", "ja" and so on; empty: as Windows.
    pub language: String,
    /// static | breathing | spectrum | rainbow | gradient | aurora | ripple | ember | comet |
    /// starlight | thermal | hotaru | yoake | tsukiyo | momiji | shinkai | hanabi | sakura | chochin
    pub effect: String,
    pub color: String,
    pub color2: String,
    pub speed: f32,
    /// 0–100.
    pub brightness: f32,
    pub fps: f32,
    pub step: u8,
    /// Temperature-driven fan control (needs the service to run as administrator). Off until the
    /// person wants it: on a PC we know nothing about, the fans are the mainboard's business.
    pub fans: bool,
    /// [[°C, fan %], ...] for the CPU and the GPU; fans follow whichever asks for more.
    pub fan_curve_cpu: Vec<[f32; 2]>,
    pub fan_curve_gpu: Vec<[f32; 2]>,
    /// When the service is exited from the tray: "motherboard" (default) hands fans back to the
    /// hub's PWM header as a safeguard; "hold" keeps their current speed. Updates, restarts and
    /// crashes always hold; whoever starts next looks after them or gives them back.
    pub fans_on_exit: String,
    /// Akari drives the AIO_PUMP header with `pump_curve`
    /// (never below 30 %, 100 % at 85 °C; back to the BIOS on exit, sleep and shutdown).
    pub pump_control: bool,
    pub pump_curve: Vec<[f32; 2]>,
    /// Every device dark until switched back on; kept across restarts and reboots.
    pub lights_off: bool,
    /// The temperature effect: the first color at or below `thermal_low` °C, the second at or
    /// above `thermal_high` °C. `thermal_source`: "cpu", "gpu" or "hottest" (of the two).
    pub thermal_low: f32,
    pub thermal_high: f32,
    pub thermal_source: String,
    /// Devices with a look of their own, by the name the app shows. Every
    /// other device shows the main look.
    pub device_effects: BTreeMap<String, Look>,
    /// Night schedule: between `night_from` and `night_to` ("HH:MM", local time, may run past
    /// midnight) the lights run at `night_brightness` percent of their set brightness (0 = off).
    pub night: bool,
    pub night_from: String,
    pub night_to: String,
    pub night_brightness: f32,
    /// Saved looks, switchable from the tray and the app.
    pub profiles: Vec<Profile>,
    /// How many lights are on each part of a device (a header for strips, a port for fans), by the
    /// device's name.
    pub zones: BTreeMap<String, Vec<usize>>,
    /// Devices Akari never opens, by the name the app shows.
    pub left_alone: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: String::new(),
            effect: "static".into(),
            color: "#9B30FF".into(),
            color2: "#3B82FF".into(),
            speed: 1.0,
            brightness: 100.0,
            fps: 30.0,
            step: 3,
            fans: false,
            fan_curve_cpu: crate::fan::DEFAULT_CPU_CURVE.iter().map(|&(t, p)| [t, p]).collect(),
            fan_curve_gpu: crate::fan::DEFAULT_GPU_CURVE.iter().map(|&(t, p)| [t, p]).collect(),
            fans_on_exit: "motherboard".into(),
            pump_control: false,
            pump_curve: crate::fan::DEFAULT_PUMP_CURVE.iter().map(|&(t, p)| [t, p]).collect(),
            lights_off: false,
            thermal_low: 40.0,
            thermal_high: 80.0,
            thermal_source: "hottest".into(),
            device_effects: BTreeMap::new(),
            night: false,
            night_from: "23:00".into(),
            night_to: "07:00".into(),
            night_brightness: 20.0,
            profiles: vec![],
            zones: BTreeMap::new(),
            left_alone: vec![],
        }
    }
}

/// "HH:MM" as minutes after midnight.
pub fn parse_hm(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Whether `now` is inside `from..to`, all in minutes after midnight. A window whose end is
/// before its start runs past midnight; one that starts and ends at the same time is never on.
pub fn in_window(from: u32, to: u32, now: u32) -> bool {
    if from <= to { from <= now && now < to } else { now >= from || now < to }
}

/// The local time of day, in minutes after midnight.
/// Today as "2026-12-31".
pub fn today() -> String {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

pub fn local_minute() -> u32 {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    t.wHour as u32 * 60 + t.wMinute as u32
}

impl Config {
    pub fn settings(&self) -> Settings {
        let low = if self.thermal_low.is_finite() { self.thermal_low.clamp(0.0, 105.0) } else { 40.0 };
        let high = if self.thermal_high.is_finite() { self.thermal_high.clamp(low + 5.0, 110.0) } else { low + 40.0 };
        Settings {
            effect: self.look().effect(),
            overrides: self.device_effects.iter().map(|(device, look)| (device.clone(), look.effect())).collect(),
            thermal: crate::engine::Thermal {
                low,
                high,
                source: match self.thermal_source.to_ascii_lowercase().as_str() {
                    "cpu" => crate::engine::HeatSource::Cpu,
                    "gpu" => crate::engine::HeatSource::Gpu,
                    _ => crate::engine::HeatSource::Hottest,
                },
            },
            fps: self.fps.clamp(1.0, 120.0),
            step: self.step.max(1),
            zones: self.zones.clone(),
        }
    }

    /// What the devices should show right now: the saved looks, dimmed inside the night window
    /// (`night`) and dark while the lights are off. A look dimmed to nothing becomes plain black,
    /// so nothing animates in the dark.
    pub fn live_settings(&self, night: bool) -> Settings {
        let mut s = self.settings();
        let dim = if self.lights_off {
            0.0
        } else if night && self.night_brightness.is_finite() {
            (self.night_brightness / 100.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if self.lights_off {
            s.overrides.clear();
        }
        for e in std::iter::once(&mut s.effect).chain(s.overrides.values_mut()) {
            e.brightness *= dim;
            if e.brightness <= 0.0 {
                e.kind = Kind::Static;
            }
        }
        s
    }

    /// Whether the night schedule is on and `minute` (after midnight, local) is inside it.
    pub fn night_at(&self, minute: u32) -> bool {
        self.night && in_window(parse_hm(&self.night_from).unwrap_or(23 * 60), parse_hm(&self.night_to).unwrap_or(7 * 60), minute)
    }

    /// The main look.
    pub fn look(&self) -> Look {
        Look { effect: self.effect.clone(), color: self.color.clone(), color2: self.color2.clone(), speed: self.speed, brightness: self.brightness }
    }

    /// Saves the current looks (main and per device) under `name`, replacing a profile of the
    /// same name.
    pub fn profile_save(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a profile needs a name".into());
        }
        let p = Profile { name: name.chars().take(40).collect(), look: self.look(), device_effects: self.device_effects.clone() };
        match self.profiles.iter().position(|q| q.name.eq_ignore_ascii_case(&p.name)) {
            Some(i) => self.profiles[i] = p,
            None if self.profiles.len() >= MAX_PROFILES => return Err(format!("{MAX_PROFILES} profiles is the limit; delete one first")),
            None => self.profiles.push(p),
        }
        Ok(())
    }

    /// Switches to the profile `name` (and turns the lights back on). False if there is none.
    pub fn profile_apply(&mut self, name: &str) -> bool {
        let Some(p) = self.profiles.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim())).cloned() else { return false };
        self.effect = p.look.effect;
        self.color = p.look.color;
        self.color2 = p.look.color2;
        self.speed = p.look.speed;
        self.brightness = p.look.brightness;
        self.device_effects = p.device_effects;
        self.lights_off = false;
        true
    }

    pub fn profile_delete(&mut self, name: &str) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| !p.name.eq_ignore_ascii_case(name.trim()));
        self.profiles.len() != before
    }

    /// The profile the current looks match exactly, if any.
    pub fn active_profile(&self) -> Option<&str> {
        let look = self.look();
        self.profiles.iter().find(|p| p.look == look && p.device_effects == self.device_effects).map(|p| p.name.as_str())
    }

    /// How to stop for an exit.
    pub fn exit_mode(&self) -> crate::engine::StopMode {
        if self.fans_on_exit.eq_ignore_ascii_case("motherboard") {
            crate::engine::StopMode::LeaveFansToBoard
        } else {
            crate::engine::StopMode::LeaveFans
        }
    }

    pub fn curves(&self) -> crate::fan::Curves {
        let pts = |v: &[[f32; 2]]| v.iter().map(|p| (p[0], p[1])).collect();
        crate::fan::Curves { cpu: pts(&self.fan_curve_cpu), gpu: pts(&self.fan_curve_gpu), pump: pts(&self.pump_curve) }.sanitized()
    }

    /// Writes the effect part of `s` back into the config (fans and paths stay as they are).
    pub fn set_effect(&mut self, e: &Effect) {
        self.effect = e.kind.name().into();
        self.color = to_hex(e.color);
        self.color2 = to_hex(e.color2);
        self.speed = e.speed;
        self.brightness = (e.brightness * 100.0).round();
    }
}

/// %APPDATA%\Akari
pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("Akari")
}

pub fn path() -> PathBuf {
    dir().join("config.json")
}

impl Config {
    /// The chosen language, for everything Akari says from now on.
    pub fn speak(&self) {
        words::choose(words::Lang::from_tag(&self.language));
    }

    /// `base` with every field of `patch` that fits applied one at a time, plus the names of the
    /// fields that didn't fit (wrong type). One bad field never costs the others.
    pub fn merged(base: &Config, patch: &serde_json::Value) -> (Config, Vec<String>) {
        let (mut good, mut bad) = (base.clone(), vec![]);
        let Some(patch) = patch.as_object() else { return (good, bad) };
        let Ok(serde_json::Value::Object(mut json)) = serde_json::to_value(base) else { return (good, bad) };
        for (key, value) in patch {
            if !json.contains_key(key) {
                continue;
            }
            let before = json.insert(key.clone(), value.clone());
            match serde_json::from_value::<Config>(serde_json::Value::Object(json.clone())) {
                Ok(c) => good = c,
                Err(_) => {
                    bad.push(key.clone());
                    if let Some(b) = before {
                        json.insert(key.clone(), b);
                    }
                }
            }
        }
        (good, bad)
    }
}

/// The language that was chosen, for the window and the setup, which don't read or write the rest.
pub fn speak() {
    let v = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).unwrap_or_default();
    words::choose(v["language"].as_str().and_then(words::Lang::from_tag));
}

/// The saved config, or defaults (written out so there's a file to edit). What can't be used is
/// kept as config.bad.json, because the next change writes the file anew.
pub fn load() -> Config {
    match read(&path()) {
        Ok(Some(c)) => c,
        Ok(None) => {
            let c = Config::default();
            let _ = save(&c);
            c
        }
        Err(e) => {
            eprintln!("config.json can't be used ({e}); using defaults");
            crate::trouble::note(Problem::SettingsRead, &e);
            Config::default()
        }
    }
}

/// What the person changed in the file by hand. `None`: nothing to take over.
pub fn reload() -> Option<Config> {
    read(&path()).unwrap_or_else(|e| {
        eprintln!("config.json can't be used ({e}); going on with the settings in use");
        crate::trouble::note(Problem::SettingsReload, &e);
        None
    })
}

/// The file's settings; `None` if there is no file. A field of the wrong type costs only that
/// field. Whenever something is lost, a copy of the file stays beside it as config.bad.json.
fn read(path: &std::path::Path) -> std::io::Result<Option<Config>> {
    let keep = || {
        let kept = path.with_extension("bad.json");
        let done = std::fs::copy(path, &kept);
        eprintln!("config.json: {} {}", if done.is_ok() { "a copy is in" } else { "no copy could be made in" }, kept.display());
    };
    let mut tries = 0;
    let text = loop {
        match std::fs::read_to_string(path) {
            Ok(t) => break t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            // Not text, or something that lasts. Another program may also only have it open for a moment.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData || tries == 10 => {
                keep();
                return Err(e);
            }
            Err(_) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    };
    // Notepad and PowerShell 5.1 like to put a byte-order mark first.
    let v = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')).map_err(std::io::Error::from).and_then(|v| if v.is_object() { Ok(v) } else { Err(std::io::ErrorKind::InvalidData.into()) });
    let v = v.inspect_err(|_| keep())?;
    let (c, bad) = Config::merged(&Config::default(), &v);
    if !bad.is_empty() {
        eprintln!("config.json: ignoring {} (wrong type); the default is used", bad.join(", "));
        keep();
    }
    Ok(Some(c))
}

pub fn save(c: &Config) -> std::io::Result<()> {
    let r = std::fs::create_dir_all(dir()).and_then(|()| write_atomic(&path(), &serde_json::to_string_pretty(c).unwrap_or_default()));
    if let Err(e) = &r {
        crate::trouble::note(Problem::SettingsSave, e);
    }
    r
}

/// Writes a whole file or nothing: a temp file beside it, flushed, then renamed over it. A crash
/// or power cut mid-write can't leave a half-written settings file.
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_bad_field_costs_only_itself() {
        let (c, bad) = Config::merged(&Config::default(), &json!({ "effect": "aurora", "speed": "fast", "brightness": 40, "unknown": 1 }));
        assert_eq!(bad, ["speed"]);
        assert_eq!((c.effect.as_str(), c.speed, c.brightness), ("aurora", 1.0, 40.0));
    }

    #[test]
    fn a_damaged_file_costs_nothing_without_a_copy() {
        let dir = std::env::temp_dir().join(format!("akari-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, kept) = (dir.join("config.json"), dir.join("config.bad.json"));
        assert!(read(&file).unwrap().is_none() && !kept.exists());
        std::fs::write(&file, "\u{feff}{ \"effect\": \"aurora\" }").unwrap();
        assert_eq!(read(&file).unwrap().unwrap().effect, "aurora");
        assert!(!kept.exists());
        // A missing comma, not text at all, something else, and one field that isn't what it should be.
        for (what, usable) in [(&b"{ \"speed\": 2 \"effect\": \"aurora\" }"[..], false), (b"{ \"effect\": \"\xff\" }", false), (b"[1]", false), (b"", false), (b"{ \"effect\": \"aurora\", \"profiles\": [1] }", true)] {
            std::fs::write(&file, what).unwrap();
            let got = read(&file);
            assert_eq!(got.is_ok(), usable);
            assert!(got.is_err() || got.unwrap().unwrap().effect == "aurora");
            assert_eq!((std::fs::read(&kept).unwrap(), std::fs::read(&file).unwrap()), (what.to_vec(), what.to_vec()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_survive_nonsense_values() {
        let c = Config { effect: "nope".into(), color: "purple".into(), speed: f32::NAN, brightness: 900.0, fps: 0.0, step: 0, ..Config::default() };
        let s = c.settings();
        assert_eq!(s.effect.kind, Kind::Static);
        assert_eq!(to_hex(s.effect.color), Config::default().color);
        assert_eq!((s.effect.speed, s.effect.brightness, s.fps, s.step), (1.0, 1.0, 1.0, 1));
    }

    #[test]
    fn night_window_wraps_past_midnight() {
        assert_eq!((parse_hm("23:00"), parse_hm(" 7:05 "), parse_hm("24:00"), parse_hm("7")), (Some(1380), Some(425), None, None));
        let c = Config { night: true, ..Config::default() };
        assert!(c.night_at(23 * 60) && c.night_at(0) && c.night_at(6 * 60 + 59));
        assert!(!c.night_at(7 * 60) && !c.night_at(12 * 60) && !c.night_at(22 * 60 + 59));
        let day = Config { night: true, night_from: "09:00".into(), night_to: "17:00".into(), ..Config::default() };
        assert!(day.night_at(9 * 60) && !day.night_at(17 * 60) && !day.night_at(3 * 60));
        let empty = Config { night: true, night_from: "08:00".into(), night_to: "08:00".into(), ..Config::default() };
        assert!(!empty.night_at(8 * 60) && !Config::default().night_at(0));
    }

    #[test]
    fn night_and_lights_off_dim_every_look() {
        let mut c = Config { effect: "aurora".into(), brightness: 80.0, night_brightness: 25.0, ..Config::default() };
        c.device_effects.insert("Fans — Hub".into(), Look { effect: "rainbow".into(), brightness: 50.0, ..Look::default() });
        c.device_effects.insert("RAM — Kit".into(), Look { effect: "off".into(), ..Look::default() });
        let day = c.live_settings(false);
        assert_eq!((day.effect.kind, day.effect.brightness), (Kind::Aurora, 0.8));
        assert_eq!((day.overrides["Fans — Hub"].kind, day.overrides["Fans — Hub"].brightness), (Kind::Rainbow, 0.5));
        assert_eq!((day.overrides["RAM — Kit"].kind, day.overrides["RAM — Kit"].brightness), (Kind::Static, 0.0));
        let night = c.live_settings(true);
        assert!((night.effect.brightness - 0.2).abs() < 1e-6 && (night.overrides["Fans — Hub"].brightness - 0.125).abs() < 1e-6);
        assert_eq!(night.effect.kind, Kind::Aurora);
        c.night_brightness = 0.0;
        assert_eq!(c.live_settings(true).effect.kind, Kind::Static);
        c.lights_off = true;
        let off = c.live_settings(false);
        assert_eq!((off.effect.kind, off.effect.brightness, off.overrides.len()), (Kind::Static, 0.0, 0));
    }

    #[test]
    fn profiles_save_switch_and_survive_the_file() {
        let mut c = Config { effect: "ember".into(), color: "#FF4000".into(), ..Config::default() };
        c.device_effects.insert("RAM — Kit".into(), Look { effect: "static".into(), color: "#00FF00".into(), ..Look::default() });
        c.profile_save(" Warm ").unwrap();
        assert_eq!(c.active_profile(), Some("Warm"));
        c.effect = "comet".into();
        c.device_effects.clear();
        c.lights_off = true;
        assert_eq!(c.active_profile(), None);
        c.profile_save("Cool").unwrap();
        assert!(c.profile_save("  ").is_err() && !c.profile_apply("nope"));
        assert!(c.profile_apply("warm"));
        assert_eq!((c.effect.as_str(), c.color.as_str(), c.device_effects.len(), c.lights_off), ("ember", "#FF4000", 1, false));
        // Through the file format and back, and through a patch the way the app sends one.
        let text = serde_json::to_string(&c).unwrap();
        let (back, bad) = Config::merged(&Config::default(), &serde_json::from_str(&text).unwrap());
        assert!(bad.is_empty());
        assert_eq!((back.profiles.len(), back.active_profile()), (2, Some("Warm")));
        assert_eq!(back.profiles[0].device_effects["RAM — Kit"].color, "#00FF00");
        let (patched, bad) = Config::merged(&back, &json!({ "device_effects": { "Fans — Hub": { "effect": "aurora" } }, "night": true }));
        assert!(bad.is_empty() && patched.night);
        assert_eq!(patched.settings().overrides["Fans — Hub"].kind, Kind::Aurora);
        assert!(c.profile_delete("WARM") && !c.profile_delete("warm"));
        assert_eq!(c.profiles.len(), 1);
    }
}
