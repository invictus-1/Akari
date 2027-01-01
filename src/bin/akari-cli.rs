//! Akari on the command line: what is connected, one effect without the helper, and questions to the
//! helper that runs beside the clock.

use akari_core::effects::{Effect, Kind, parse_hex};
use akari_core::engine::{self, Engine, Settings, StopMode};
use akari_core::lights::{self, Light};
use akari_core::{config, fan, gate, memory, pawnio, sensors};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const USAGE: &str = "usage:
  akari-cli scan          what is connected (only looks; opens nothing)
  akari-cli about TEXT    how the devices with TEXT in their name describe their messages (sends nothing)
  akari-cli memory look   where light chips answer on the memory (needs administrator; writes nothing)
  akari-cli memory try    the memory in red for ten seconds, then its own effect again
  akari-cli known         every device Akari knows by name
  akari-cli temps         processor (needs administrator) and graphics card temperatures
  akari-cli sensors [--watch]
  akari-cli run [effect] [options]   show one effect without the helper
  akari-cli status        what the helper is doing
  akari-cli profile [list | apply NAME | save NAME | delete NAME]
  akari-cli lights on|off
run options (the rest comes from the saved settings):
  #RRGGBB, --color, --color2, --speed N, --brightness 0-100, --fps N, --step N
  --only TEXT             only devices whose name contains TEXT
  --for N                 stop after N seconds (Ctrl+C otherwise)
  --fans                  steer the fans too";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("scan") => scan(),
        Some("known") => {
            let names: std::collections::BTreeSet<_> = akari_core::lights::known::FAMILIES.iter().flat_map(|f| f.models).map(|m| m.name).collect();
            names.iter().for_each(|n| println!("{n}"));
            Ok(())
        }
        Some("about") if args.len() == 2 => about(&args[1].to_lowercase()),
        Some("memory") => try_memory(args.get(1).map_or("", |a| a)),
        Some("temps") => temps(),
        Some("sensors") => read_sensors(args.get(1).is_some_and(|a| a == "--watch")),
        Some("run") => run(&args[1..]),
        Some("status") => {
            println!("{}", serde_json::to_string_pretty(&helper(&json!({ "cmd": "state" }))?)?);
            Ok(())
        }
        Some("profile") => profile(&args[1..]),
        Some("lights") => {
            let off = match args.get(1).map(String::as_str) {
                Some("on") => false,
                Some("off") => true,
                _ => bail!("{USAGE}"),
            };
            helper(&json!({ "cmd": "lights_off", "value": off }))?;
            println!("Lights {}.", if off { "off" } else { "on" });
            Ok(())
        }
        _ => {
            eprintln!("{USAGE}");
            Ok(())
        }
    }
}

/// One request to the running helper.
fn helper(req: &Value) -> Result<Value> {
    let mut c = akari_core::ipc::Client::connect().map_err(|e| anyhow!("Akari's helper doesn't answer: {e}"))?;
    let v = c.request(req)?;
    if let Some(e) = v["error"].as_str() {
        bail!("{e}");
    }
    Ok(v)
}

fn scan() -> Result<()> {
    let (_, found, unknown) = engine::look()?;
    for f in &found {
        println!("{:04X}:{:04X}  {}  [{:?}]", f.seen.vendor, f.seen.product, f.name, f.driver);
    }
    if found.is_empty() {
        println!("Nothing Akari can drive.");
    }
    if !unknown.is_empty() {
        println!("Not supported yet: {}", unknown.join(", "));
    }
    Ok(())
}

fn about(name: &str) -> Result<()> {
    let (api, found, _) = engine::look()?;
    for f in found.iter().filter(|f| f.name.to_lowercase().contains(name)) {
        println!("{}  interface {}  {:04X}:{:04X}", f.name, f.seen.interface, f.seen.page, f.seen.usage);
        match lights::Line::open(&api, &f.seen) {
            Ok(line) => {
                let mut sizes = std::collections::BTreeMap::<(String, u8), usize>::new();
                for f in lights::descriptor::parse(&line.about()) {
                    let size = sizes.entry((format!("{:?}", f.kind), f.report)).or_default();
                    *size = (*size).max((f.at + f.bits).div_ceil(8));
                }
                sizes.iter().for_each(|((kind, n), size)| println!("  {kind} {n}: {size} bytes"));
            }
            Err(e) => println!("  {e}"),
        }
    }
    Ok(())
}

fn try_memory(what: &str) -> Result<()> {
    if !matches!(what, "look" | "try") {
        bail!("{USAGE}");
    }
    if engine::old_app_runs() {
        bail!("RGB Lighting System is still running. Exit it beside the clock first.");
    }
    let mut gate = pawnio::memory_gate().map_err(|e| anyhow!("the memory's bus can't be reached: {e}"))?;
    if what == "look" {
        let found = memory::look(&mut gate).map_err(|e| anyhow!("stopped: {e}. Nothing was written to them."))?;
        println!("Light chips at {found:02X?}; expected at {:02X?}. Nothing was written to them.", gate::PLACES);
        return Ok(());
    }
    // Windows ends the program as soon as this returns when its window is closed, so it waits for the end.
    unsafe extern "system" fn ended(_: u32) -> i32 {
        STOP.store(true, Ordering::SeqCst);
        let from = Instant::now();
        while !DONE.load(Ordering::SeqCst) && from.elapsed() < Duration::from_millis(4500) {
            std::thread::sleep(Duration::from_millis(20));
        }
        1
    }
    static STOP: AtomicBool = AtomicBool::new(false);
    static DONE: AtomicBool = AtomicBool::new(false);
    if unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(ended), 1) } == 0 {
        bail!("Windows wouldn't tell when this is closed. Nothing was sent.");
    }
    // One stick first.
    let at = gate::PLACES[0];
    let mut m = memory::Memory::open(gate, &[at]).map_err(|e| anyhow!("No color was sent: {e}"))?;
    println!("The light chip at {at:02X} is the kind we know.");
    let shown = if STOP.load(Ordering::SeqCst) { Ok(()) } else { m.show(&vec![[255, 0, 0]; m.spots().len()]) };
    if shown.is_ok() {
        println!("One stick is red for ten seconds.");
        let from = Instant::now();
        while from.elapsed() < Duration::from_secs(10) && !STOP.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let back = m.release();
    println!("{}", if back.is_ok() { "The stick was told to show its own effect again. If it stays red, that goes when the PC has been switched off completely." } else { "The stick could not be told to show its own effect again. It does when the PC has been switched off completely." });
    DONE.store(true, Ordering::SeqCst);
    shown.and(back).map_err(|e| anyhow!(e))
}

fn temps() -> Result<()> {
    let (cpu, gpus) = fan::read_temps();
    match cpu {
        Ok(t) => println!("Processor: {t:.1} °C"),
        Err(e) => println!("Processor: {e}"),
    }
    for g in gpus {
        println!("Graphics card: {g:.0} °C");
    }
    Ok(())
}

fn read_sensors(watch: bool) -> Result<()> {
    let s = sensors::Sensors::new();
    loop {
        let table = sensors::table(&s.read(None));
        if !watch {
            println!("{table}");
            return Ok(());
        }
        // Clear and draw again once a second.
        print!("\x1b[2J\x1b[H{table}\n(Ctrl+C to stop)");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn profile(args: &[String]) -> Result<()> {
    let name = args.get(1..).unwrap_or_default().join(" ");
    let v = match args.first().map(String::as_str) {
        None | Some("list") => helper(&json!({ "cmd": "state" }))?,
        Some(verb @ ("apply" | "save" | "delete")) if !name.is_empty() => helper(&json!({ "cmd": format!("profile_{verb}"), "name": name }))?,
        _ => bail!("{USAGE}"),
    };
    let active = v["profile"].as_str();
    for n in v["config"]["profiles"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()) {
        println!("{} {n}", if active == Some(n) { "*" } else { " " });
    }
    Ok(())
}

fn run(args: &[String]) -> Result<()> {
    let cfg = config::load();
    let (mut settings, mut filter, mut until, mut fans): (Settings, Option<String>, Option<f32>, bool) = (cfg.settings(), None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| anyhow!("{a} needs a value\n{USAGE}"));
        let color = |s: &str| parse_hex(s).ok_or_else(|| anyhow!("{s} is no color"));
        let e: &mut Effect = &mut settings.effect;
        match a.as_str() {
            "--color" => e.color = color(val()?)?,
            "--color2" => e.color2 = color(val()?)?,
            "--speed" => e.speed = val()?.parse()?,
            "--brightness" => e.brightness = (val()?.parse::<f32>()? / 100.0).clamp(0.0, 1.0),
            "--fps" => settings.fps = val()?.parse::<f32>()?.clamp(1.0, 120.0),
            "--step" => settings.step = val()?.parse::<u8>()?.max(1),
            "--only" => filter = Some(val()?.to_lowercase()),
            "--for" => until = Some(val()?.parse()?),
            "--fans" => fans = true,
            s if s.starts_with('#') => (e.color, e.kind) = (color(s)?, Kind::Static),
            s => e.kind = Kind::parse(s).ok_or_else(|| anyhow!("unknown effect or option '{s}'\n{USAGE}"))?,
        }
    }
    settings.overrides.clear();
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    ctrlc::set_handler(move || s.store(true, Ordering::SeqCst))?;
    println!("{:?}, at most {} pictures a second. Ctrl+C to stop.", settings.effect.kind, settings.fps);
    let curves = cfg.curves();
    let engine = Engine::start(settings, filter.as_deref(), &cfg.left_alone, fans.then_some(&curves), false)?;
    println!("{}", engine.devices().join(", "));
    let end = until.map(|d| Instant::now() + Duration::from_secs_f32(d.clamp(0.0, 1e6)));
    while !stop.load(Ordering::SeqCst) && end.is_none_or(|d| Instant::now() < d) {
        std::thread::sleep(Duration::from_millis(100));
    }
    // Nothing looks after the fans any more once this ends.
    let (cpu, wall) = engine.stop(StopMode::LeaveFansToBoard);
    println!("Stopped. {:.2}% of one core.", 100.0 * cpu / wall);
    Ok(())
}
