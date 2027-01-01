//! A stand-in for the service, for trying the app without touching any hardware or the saved
//! settings: it answers the app's requests from a config kept in memory, with made-up devices
//! and temperatures.
//!
//! Both ends need AKARI_PIPE set to the same spare pipe name, so the real service is left alone:
//!
//!   $env:AKARI_PIPE = '\\.\pipe\AkariDemo'
//!   cargo run --release --example mock_service      (one terminal)
//!   target\release\akari.exe                        (another, same variable)

use akari_core::config::{self, Config};
use serde_json::json;
use std::sync::Mutex;
use std::time::Instant;

const DEVICES: [&str; 3] = ["ASUS Aura mainboard", "Lian Li SL Infinity hub", "Wooting 80HE"];

fn main() {
    if std::env::var("AKARI_PIPE").is_err() {
        eprintln!(r"Set AKARI_PIPE first (for example \\.\pipe\AkariDemo), or this would take the real service's place.");
        std::process::exit(2);
    }
    let cfg = Mutex::new(Config::default());
    let started = Instant::now();
    // A problem log of its own, only where a test says so.
    if let Some(dir) = std::env::var_os("AKARI_PROBLEMS") {
        akari_core::trouble::start(dir.as_ref());
    }
    akari_core::ipc::serve(move |req| {
        if let Some(said) = akari_core::trouble::answer(&req) {
            return said;
        }
        let mut cfg = cfg.lock().unwrap_or_else(|e| e.into_inner());
        let mut error = None;
        let mut rejected = Vec::new();
        match req["cmd"].as_str().unwrap_or("") {
            "sensors" => {
                let t = started.elapsed().as_secs_f32();
                let r = |group: &str, label: &str, value: f32, unit: &str| json!({ "group": group, "label": label, "value": value, "unit": unit });
                return json!({ "readings": [
                    r("CPU", "CPU (Tctl)", 58.0 + 4.0 * (t / 6.0).sin(), "°C"), r("CPU", "CCD 1", 52.5, "°C"),
                    r("GeForce RTX 5080", "Core", 47.0, "°C"), r("GeForce RTX 5080", "Memory junction", 58.0, "°C"), r("GeForce RTX 5080", "Fan 1", 980.0, "rpm"), r("GeForce RTX 5080", "Load", 23.0, "%"),
                    r("Motherboard", "CMOS battery", 3.1, "V"), r("Motherboard fans", "CPU_FAN", 890.0, "rpm"), r("Motherboard fans", "Header 2", 760.0, "rpm"),
                    r("Memory", "DIMM 1", 41.5, "°C"), r("Drives", "NVMe SSD", 44.0, "°C"),
                ] });
            }
            "set_config" => {
                let (merged, bad) = Config::merged(&cfg, &req["config"]);
                *cfg = merged;
                rejected = bad;
            }
            "lights_off" => cfg.lights_off = req["value"].as_bool().unwrap_or(!cfg.lights_off),
            cmd @ ("profile_save" | "profile_apply" | "profile_delete") => {
                let name = req["name"].as_str().unwrap_or("");
                let missing = || format!("no profile named '{name}'");
                error = match cmd {
                    "profile_save" => cfg.profile_save(name).err(),
                    "profile_apply" => (!cfg.profile_apply(name)).then(missing),
                    _ => (!cfg.profile_delete(name)).then(missing),
                };
            }
            _ => {}
        }
        // Temperatures drift up and down so the Temperature effect has something to follow.
        let t = started.elapsed().as_secs_f32();
        let cpu = 60.0 + 22.0 * (t / 6.0).sin();
        let gpu = 55.0 + 15.0 * (t / 9.0).cos();
        let source = match cfg.thermal_source.as_str() {
            "cpu" => cpu,
            "gpu" => gpu,
            _ => cpu.max(gpu),
        };
        let heat = ((source - cfg.thermal_low) / (cfg.thermal_high - cfg.thermal_low).max(1.0)).clamp(0.0, 1.0);
        let night = cfg.night_at(config::local_minute());
        let mut state = json!({
            "running": true,
            "status": format!("{} devices (stand-in service)", DEVICES.len()),
            "lights_off": cfg.lights_off,
            "night_active": night && !cfg.lights_off,
            "profile": cfg.active_profile(),
            "heat": heat,
            "config": *cfg,
            "devices": DEVICES.iter().filter(|d| !cfg.left_alone.iter().any(|l| l == *d)).collect::<Vec<_>>(),
            "left_alone": cfg.left_alone,
            "pump_known": true,
            "crashed": akari_core::trouble::crashed(),
            "unknown": ["Logitech G502 X"],
            "zones": {
                DEVICES[0]: [{ "name": "Board", "count": 5, "most": 5, "group": 1 }, { "name": "Header 1", "count": 60, "most": 120, "group": 1 }],
                DEVICES[1]: [{ "name": "Port 1", "count": 96, "most": 192, "group": 32 }, { "name": "Port 2", "count": 0, "most": 192, "group": 32 }],
            },
            "fan": {
                "cpu_c": cpu, "gpu_c": gpu, "level_pct": 42.0, "pump_pct": 70.0,
                "rpms": [{ "name": "CPU fan", "rpm": 880 }, { "name": "Pump", "rpm": 2400 }],
            },
            "version": env!("CARGO_PKG_VERSION"),
        });
        // What a page says when something is wrong, for the pictures in every language.
        if std::env::var_os("AKARI_ODD").is_some() {
            state["troubles"] = json!({ "Razer Huntsman": "says it has 7 lamps", "Corsair K70": "unplugged" });
            state["devices"] = json!([DEVICES[0], DEVICES[1], DEVICES[2], "Razer Huntsman", "Corsair K70"]);
            state["untried"] = json!([DEVICES[2]]);
            state["left_alone"] = json!(["Keychron Q1"]);
        }
        if let Some(e) = error {
            state["error"] = e.into();
        }
        if !rejected.is_empty() {
            state["rejected"] = rejected.into();
        }
        state
    });
    println!("Stand-in service running on {}. Ctrl+C to stop.", std::env::var("AKARI_PIPE").unwrap_or_default());
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
