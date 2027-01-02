//! The app window, native (Slint, software-rendered): src/ui/app.slint draws, this file feeds it.
//! It talks to the service over the pipe on a worker thread, so the window never blocks. Timers
//! run only while needed: the preview animates only for moving effects on the Lighting page,
//! sensors are polled only on the Fans and Sensors pages, and nothing runs while minimized.

#![windows_subsystem = "windows"]

slint::include_modules!();

#[path = "../repaint.rs"]
mod repaint;
#[path = "../setup_window.rs"]
mod setup_window;
#[path = "../updates.rs"]
mod updates;

use akari_core::words::{self, Lang, again, key, tr};
use akari_core::{count, fill};
use akari_core::effects::{Clock, Effect, Kind, parse_hex, to_hex};
use akari_core::ipc::Client;
use serde_json::{Value, json};
use slint::{Color, ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const TITLE: &str = "Akari";
const PREVIEW_LEDS: usize = 40;
const PRESETS: [&str; 8] = ["#9B30FF", "#FF3B4E", "#FF8A00", "#FFD400", "#2FE07A", "#00D1FF", "#3B82FF", "#FFFFFF"];
const DEFAULT_CURVES: [&[(f32, f32)]; 3] = [akari_core::fan::DEFAULT_CPU_CURVE, akari_core::fan::DEFAULT_GPU_CURVE, akari_core::fan::DEFAULT_PUMP_CURVE];
const CURVE_KEYS: [&str; 3] = ["fan_curve_cpu", "fan_curve_gpu", "pump_curve"];
const FULL_SPEED_C: [f32; 3] = [90.0, 85.0, 85.0];
/// Lowest speed each curve may ask for (the service enforces the same).
const CURVE_FLOOR: [f32; 3] = [20.0, 20.0, akari_core::fan::PUMP_MIN_PCT];
const CURVE_CAPTIONS: [&str; 3] = [
    key("Case fans. Drag points to shape the curve; double-click to add a point, right-click to remove one. Fans never go below 20%, and run at 100% from 90 °C on the CPU or 85 °C on the GPU, whatever the curve says."),
    key("Case fans, against GPU temperature. Fans follow whichever of the CPU and GPU curves asks for more."),
    key("The AIO's radiator fans (AIO_PUMP header), against CPU temperature. They never go below 30%, run at 100% from 85 °C, and go back to the BIOS's curve on exit, sleep and shutdown. The pump runs at full speed from SATA power."),
];

/// What a reply is for.
#[derive(Clone, Copy)]
enum Tag {
    State,
    Sensors,
    Problems,
    /// Nobody waits for the answer.
    Quiet,
}

#[derive(Default)]
struct App {
    connected: bool,
    error: String,
    state: Value,
    /// Edits not yet acknowledged by the service; they win over incoming state.
    pending: serde_json::Map<String, Value>,
    curves: [Vec<(f32, f32)>; 3],
    curves_dirty: bool,
    tab: usize,
    drag: Option<usize>,
    readings: Vec<Value>,
    minmax: BTreeMap<String, (f32, f32)>,
    /// Effect time for the preview strip.
    clock: Option<Clock>,
    /// The device the Lighting page is editing (its label), or None for the main look.
    target: Option<String>,
    /// The device labels offered under "Applies to", after "All devices".
    targets: Vec<String>,
    /// A refused request's message stays up until then.
    error_until: Option<Instant>,
    /// The chart's plot area in pixels (paths are drawn in these units).
    plot: (f32, f32),
    /// Fingerprint of each list last pushed to the window: replacing a list rebuilds and
    /// repaints its rows, so unchanged lists are left alone.
    shown: std::collections::HashMap<&'static str, u64>,
}

impl App {
    /// True (and remembered) when `v` differs from what the window shows for `key`.
    fn changed<T: std::fmt::Debug>(&mut self, key: &'static str, v: &T) -> bool {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{v:?}").hash(&mut h);
        let fp = h.finish();
        self.shown.insert(key, fp) != Some(fp)
    }
}

thread_local! {
    static APP: RefCell<App> = RefCell::new(App::default());
    static WORKER: RefCell<Option<mpsc::Sender<(Value, Tag)>>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(&mut a.borrow_mut()))
}

fn send(req: Value, tag: Tag) {
    WORKER.with(|w| {
        if let Some(tx) = w.borrow().as_ref() {
            let _ = tx.send((req, tag));
        }
    });
}

fn color(hex: &str) -> Color {
    let c = parse_hex(hex).unwrap_or([0, 0, 0]);
    Color::from_rgb_u8(c[0], c[1], c[2])
}

fn hsv_of(hex: &str) -> (f32, f32) {
    let c = parse_hex(hex).unwrap_or([0, 0, 0]).map(|x| x as f32 / 255.0);
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == c[0] {
        60.0 * (((c[1] - c[2]) / d).rem_euclid(6.0))
    } else if max == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max * 100.0 })
}

fn hex_from_hsv(h: f32, s: f32) -> String {
    let (s, v) = (s / 100.0, 1.0f32);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as i32 % 6 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    to_hex([r, g, b].map(|v| ((v + m) * 255.0).round() as u8))
}

// Speed slider 0–100 maps to 0.1×–5× on a log scale, so slow speeds get fine control.
fn speed_from_slider(v: f32) -> f32 {
    ((0.1 * 50f32.powf(v / 100.0)) * 100.0).round() / 100.0
}
fn slider_from_speed(s: f32) -> f32 {
    (100.0 * (s.max(0.1) / 0.1).ln() / 50f32.ln()).round()
}

fn cfg(a: &App) -> Value {
    let mut c = a.state["config"].clone();
    if let Some(o) = c.as_object_mut() {
        for (k, v) in &a.pending {
            o.insert(k.clone(), v.clone());
        }
    }
    c
}

const LOOK_KEYS: [&str; 5] = ["effect", "color", "color2", "speed", "brightness"];

/// A device label without its product part.
fn short(label: &str) -> &str {
    label.split_once(" — ").map_or(label, |(name, _)| name)
}

/// The look the Lighting page is editing: the target device's own one when it has one (true),
/// else the main look.
fn look_of(c: &Value, target: Option<&str>) -> (Value, bool) {
    if let Some(own) = target.and_then(|t| c["device_effects"].get(t)).filter(|l| l.is_object()) {
        return (own.clone(), true);
    }
    (Value::Object(LOOK_KEYS.iter().map(|k| (k.to_string(), c[*k].clone())).collect()), false)
}

/// A look as an effect; `dark` (or the effect "off") switches it off, `dim` scales brightness.
fn effect_of(look: &Value, dark: bool, dim: f32) -> Effect {
    let d = akari_core::config::Config::default();
    let name = look["effect"].as_str().unwrap_or("static");
    let dark = dark || name.eq_ignore_ascii_case("off");
    Effect {
        kind: if dark { Kind::Static } else { Kind::parse(name).unwrap_or(Kind::Static) },
        color: parse_hex(look["color"].as_str().unwrap_or(&d.color)).unwrap_or([0, 0, 0]),
        color2: parse_hex(look["color2"].as_str().unwrap_or(&d.color2)).unwrap_or([0, 0, 0]),
        speed: look["speed"].as_f64().unwrap_or(1.0) as f32,
        brightness: if dark { 0.0 } else { look["brightness"].as_f64().unwrap_or(100.0) as f32 / 100.0 * dim },
    }
}

/// What the preview shows: the look being edited, the way the devices show it right now.
fn shown_effect(a: &App, c: &Value) -> Effect {
    let (look, _) = look_of(c, a.target.as_deref());
    let night = a.state["night_active"].as_bool().unwrap_or(false);
    let dim = if night { (c["night_brightness"].as_f64().unwrap_or(100.0) as f32 / 100.0).clamp(0.0, 1.0) } else { 1.0 };
    effect_of(&look, a.state["lights_off"].as_bool().unwrap_or(false), dim)
}

/// Minutes after midnight as "HH:MM".
fn hm(minutes: f32) -> String {
    let m = (minutes.round().max(0.0) as u32) % 1440;
    format!("{:02}:{:02}", m / 60, m % 60)
}

fn curve_at(pts: &[(f32, f32)], t: f32) -> f32 {
    if pts.is_empty() {
        return 0.0;
    }
    if t <= pts[0].0 {
        return pts[0].1;
    }
    for w in pts.windows(2) {
        if t < w[1].0 {
            return w[0].1 + (w[1].1 - w[0].1) * (t - w[0].0) / (w[1].0 - w[0].0);
        }
    }
    pts[pts.len() - 1].1
}

/// Path commands in the plot's pixels (20–100 °C across, 0–100 % up), flat to both edges.
fn curve_path(pts: &[(f32, f32)], (w, h): (f32, f32)) -> String {
    let Some(first) = pts.first() else { return String::new() };
    let last = pts[pts.len() - 1];
    let x = |t: f32| (t.clamp(20.0, 100.0) - 20.0) / 80.0 * w;
    let y = |p: f32| (1.0 - p / 100.0) * h;
    let mut s = format!("M 0 {:.1}", y(first.1));
    for &(t, p) in pts.iter().chain(std::iter::once(&(100.0, last.1))) {
        s += &format!(" L {:.1} {:.1}", x(t), y(p));
    }
    s
}

fn tidy(pts: &mut Vec<(f32, f32)>, floor: f32) {
    for p in pts.iter_mut() {
        *p = (p.0.clamp(20.0, 100.0).round(), p.1.clamp(floor, 100.0).round());
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    for i in 1..pts.len() {
        pts[i].1 = pts[i].1.max(pts[i - 1].1);
    }
}

/// Moves point `i` by degrees and percent, never past its neighbours; says whether anything changed.
fn nudge(pts: &mut Vec<(f32, f32)>, i: usize, dt: f32, dp: f32, floor: f32) -> bool {
    let Some(&(t, p)) = pts.get(i) else { return false };
    let before = pts.clone();
    let lo = if i > 0 { pts[i - 1].0 + 1.0 } else { 20.0 };
    let hi = if i + 1 < pts.len() { pts[i + 1].0 - 1.0 } else { 100.0 };
    pts[i] = ((t + dt).clamp(lo, hi.max(lo)), p + dp);
    tidy(pts, floor);
    *pts != before
}

/// A new point halfway to the next one (or from the one before, at the end); its place, or nothing where there is no room.
fn between(pts: &mut Vec<(f32, f32)>, i: usize) -> Option<usize> {
    let i = i.min(pts.len().checked_sub(2)?);
    let (a, b) = (pts[i], pts[i + 1]);
    if b.0 - a.0 < 4.0 {
        return None;
    }
    pts.insert(i + 1, (((a.0 + b.0) / 2.0).round(), ((a.1 + b.1) / 2.0).round()));
    Some(i + 1)
}

fn fmt(v: f64, unit: &str) -> String {
    if unit == "rpm" || unit == "%" { format!("{v:.0}") } else { format!("{v:.1}") }
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// Puts `rows` into a list that is already on the page, row by row. A new list would make every row anew, and a screen reader or the
/// keyboard would lose its place in it each time a number changes.
fn refill<T: Clone + PartialEq + 'static>(old: ModelRc<T>, rows: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    let Some(list) = old.as_any().downcast_ref::<VecModel<T>>() else { return set(model(rows)) };
    while list.row_count() > rows.len() {
        list.remove(list.row_count() - 1);
    }
    for (i, row) in rows.into_iter().enumerate() {
        match list.row_data(i) {
            None => list.push(row),
            Some(now) if now != row => list.set_row_data(i, row),
            Some(_) => {}
        }
    }
}

fn strings(v: &[String]) -> ModelRc<slint::SharedString> {
    model(v.iter().map(|s| s.as_str().into()).collect())
}

/// The pages' own sentences in the person's language.
fn speak(t: &T) {
    t.on_find(|k, _| words::again(&k).into());
    t.on_fill(|k, v, _| words::again(&k).replace("{v}", &v).into());
    // Chinese, Japanese and Korean share signs that are drawn differently.
    t.set_font(match words::lang() {
        Lang::Zh => "Microsoft YaHei UI",
        Lang::Ja => "Yu Gothic UI",
        Lang::Ko => "Malgun Gothic",
        _ => "Segoe UI Variable Text",
    }.into());
    t.set_now(words::lang() as i32 + 1);
}

/// The same for the window, with the lists that come from here.
fn say_all(ui: &AppWindow) {
    speak(&ui.global::<T>());
    ui.set_languages(model(std::iter::once(tr("Like Windows")).chain(Lang::ALL.iter().map(|l| l.name())).map(Into::into).collect()));
    ui.set_language(words::chosen().map_or(0, |l| l as i32 + 1));
    ui.set_effects(model(Kind::ALL.iter().map(|k| tr(k.label()).into()).collect()));
}

/// Pushes everything into the window.
fn render(ui: &AppWindow) {
    with(|a| {
        let c = cfg(a);
        let lights_off = a.state["lights_off"].as_bool().unwrap_or(false);

        // Status
        if !a.connected {
            ui.set_svc_text(tr("Not connected").into());
            ui.set_svc_tone(2);
            ui.set_svc_sub(again(&a.error).into());
        } else if a.state["running"].as_bool().unwrap_or(false) {
            ui.set_svc_text(tr("Running").into());
            ui.set_svc_tone(0);
            let devices = a.state["devices"].as_array().map_or(0, |d| d.len());
            let fans = a.state["fan"]["level_pct"].as_f64().map(|l| format!("\n{}", fill!("fans {p}%", p = format!("{l:.0}")))).unwrap_or_default();
            ui.set_svc_sub(format!("{}{fans}", count!("{n} devices", devices)).into());
        } else {
            ui.set_svc_text(tr("Stopped").into());
            ui.set_svc_tone(1);
            ui.set_svc_sub(again(a.state["status"].as_str().unwrap_or("")).into());
        }
        ui.set_error_text(again(&a.error).into());
        ui.set_crashed(a.state["crashed"].as_bool().unwrap_or(false));
        if !a.connected || c.is_null() {
            return;
        }
        // Chosen in another window or in the file.
        if Lang::from_tag(c["language"].as_str().unwrap_or("")) != words::chosen() {
            words::choose(Lang::from_tag(c["language"].as_str().unwrap_or("")));
            let w = ui.as_weak();
            slint::Timer::single_shot(Duration::ZERO, move || {
                let ui = w.unwrap();
                say_all(&ui);
                updates::speak(&ui);
                render(&ui);
            });
        }

        // Lighting: the controls edit the main look, or one device's own look once a device is
        // picked under "Applies to".
        let devices: Vec<String> = a.state["devices"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(str::to_string)).collect();
        let own = c["device_effects"].as_object().cloned().unwrap_or_default();
        let mut targets = devices.clone();
        targets.extend(own.keys().filter(|k| !devices.contains(k)).cloned());
        if let Some(t) = &a.target
            && !targets.contains(t)
        {
            // Mid-restart, or unplugged: it stays selectable while it is being edited.
            targets.push(t.clone());
        }
        let mut names = vec![tr("All devices").to_string()];
        for t in &targets {
            let n = if targets.iter().filter(|o| short(o) == short(t)).count() > 1 { t.as_str() } else { short(t) };
            names.push(if own.contains_key(t) { format!("● {n}") } else { n.to_string() });
        }
        if a.changed("targets", &names) {
            ui.set_targets(strings(&names));
        }
        ui.set_target_index(a.target.as_ref().and_then(|t| targets.iter().position(|x| x == t)).map_or(0, |i| i as i32 + 1));
        a.targets = targets;

        let (look, own_look) = look_of(&c, a.target.as_deref());
        let who = a.target.as_deref().map(short).unwrap_or("").to_string();
        let effect = look["effect"].as_str().unwrap_or("static");
        let off = effect.eq_ignore_ascii_case("off");
        let kind = Kind::parse(effect).unwrap_or(Kind::Static);
        let thermal = kind == Kind::Thermal && !off;
        ui.set_effect_index(if off { -1 } else { Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0) as i32 });
        ui.set_lights_off(lights_off);
        ui.set_target_own(own_look);
        ui.set_target_off(off);
        ui.set_target_note(
            if own_look {
                fill!("{who} has a look of its own.", who = who)
            } else {
                fill!("{who} follows All devices. Change anything below to give it a look of its own.", who = who)
            }
            .into(),
        );
        for (i, key) in ["color", "color2"].into_iter().enumerate() {
            let hex = look[key].as_str().unwrap_or("#000000").to_uppercase();
            let (h, s) = hsv_of(&hex);
            // The sliders only move when the color isn't the one they already describe: a hue
            // dragged at zero saturation (white) stays put, and rounding can't make them jitter.
            let follows = |sh: f32, ss: f32| !hex_from_hsv(sh, ss).eq_ignore_ascii_case(&hex);
            if i == 0 {
                ui.set_color1(color(&hex));
                if !ui.get_hex1_editing() {
                    ui.set_hex1(hex.as_str().into());
                }
                if follows(ui.get_hue1(), ui.get_sat1()) {
                    ui.set_hue1(h);
                    ui.set_sat1(s);
                }
            } else {
                ui.set_color2(color(&hex));
                if !ui.get_hex2_editing() {
                    ui.set_hex2(hex.as_str().into());
                }
                if follows(ui.get_hue2(), ui.get_sat2()) {
                    ui.set_hue2(h);
                    ui.set_sat2(s);
                }
            }
        }
        ui.set_uses_color1(!off && kind.colors() >= 1);
        ui.set_uses_color2(!off && kind.colors() >= 2);
        ui.set_uses_speed(!off && !matches!(kind, Kind::Static | Kind::Thermal));
        ui.set_effect_about(if lights_off { "" } else if off { tr("This device stays dark.") } else { tr(kind.about()) }.into());
        let speed = look["speed"].as_f64().unwrap_or(1.0) as f32;
        let bright = look["brightness"].as_f64().unwrap_or(100.0) as f32;
        ui.set_speed_slider(slider_from_speed(speed));
        ui.set_speed_text(format!("{speed:.2}×").into());
        ui.set_brightness(bright);

        // The temperature effect's range (shared by every look that uses it)
        ui.set_thermal(thermal);
        ui.set_thermal_low(c["thermal_low"].as_f64().unwrap_or(40.0) as f32);
        ui.set_thermal_high(c["thermal_high"].as_f64().unwrap_or(80.0) as f32);
        ui.set_thermal_source(match c["thermal_source"].as_str().unwrap_or("") {
            "cpu" => 1,
            "gpu" => 2,
            _ => 0,
        });
        if thermal {
            let mut now = String::new();
            let fan = &a.state["fan"];
            if let Some(cpu) = fan["cpu_c"].as_f64().filter(|t| *t > 0.0) {
                now = format!(" CPU {cpu:.0} °C");
                if let Some(gpu) = fan["gpu_c"].as_f64() {
                    now += &format!(", GPU {gpu:.0} °C");
                }
                now += ".";
            }
            ui.set_heat_text((fill!("Right now: {p}% of the way from cool to hot.", p = format!("{:.0}", a.state["heat"].as_f64().unwrap_or(0.0) * 100.0)) + &now + " " + tr("The lights only update when the temperature moves, so holding steady costs nothing.")).into());
        }

        let e = shown_effect(a, &c);
        let prefix = if who.is_empty() { tr("Preview").to_string() } else { format!("{} · {who}", tr("Preview")) };
        let dimmed = if a.state["night_active"].as_bool().unwrap_or(false) { format!(" · {}", tr("dimmed for the night")) } else { String::new() };
        let bright = fill!("{p}% brightness", p = format!("{bright:.0}"));
        ui.set_preview_caption(
            if lights_off {
                tr("Lights off").to_string()
            } else if off {
                format!("{prefix} · {}", tr("off"))
            } else if kind == Kind::Static {
                format!("{prefix} · {} {} · {bright}{dimmed}", tr(kind.label()), to_hex(e.color))
            } else if thermal {
                format!("{prefix} · {} · {bright}{dimmed}", tr(kind.label()))
            } else {
                format!("{prefix} · {} · {} · {bright}{dimmed}", tr(kind.label()), fill!("{v}× speed", v = format!("{speed:.2}")))
            }
            .into(),
        );

        // Profiles
        let profiles: Vec<String> = c["profiles"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str().map(str::to_string)).collect();
        let active = a.state["profile"].as_str().and_then(|n| profiles.iter().position(|p| p == n));
        ui.set_profile_index(active.map_or(-1, |i| i as i32));
        if a.changed("profiles", &profiles) {
            ui.set_profiles(strings(&profiles));
        }

        // Fans
        let fan = &a.state["fan"];
        ui.set_fans_enabled(c["fans"].as_bool().unwrap_or(true));
        ui.set_pump_enabled(c["pump_control"].as_bool().unwrap_or(false));
        let mut temps = vec![];
        let mut rpms = vec![];
        if !fan.is_null() {
            temps.push(Tile { label: "CPU".into(), value: format!("{:.1}", fan["cpu_c"].as_f64().unwrap_or(0.0)).into(), unit: "°C".into() });
            if let Some(g) = fan["gpu_c"].as_f64() {
                temps.push(Tile { label: "GPU".into(), value: format!("{g:.0}").into(), unit: "°C".into() });
            }
            let some = a.state["fans_on"].as_array().is_some_and(|f| !f.is_empty());
            if some {
                temps.push(Tile { label: tr("CASE FANS").into(), value: format!("{:.0}", fan["level_pct"].as_f64().unwrap_or(0.0)).into(), unit: "%".into() });
            }
            if let Some(p) = fan["pump_pct"].as_f64() {
                temps.push(Tile { label: tr("AIO FANS").into(), value: format!("{p:.0}").into(), unit: "%".into() });
            }
            for r in fan["rpms"].as_array().into_iter().flatten() {
                rpms.push(Tile {
                    label: format!("LIAN LI {}", r["name"].as_str().unwrap_or("").to_uppercase()).into(),
                    value: r["rpm"].as_u64().unwrap_or(0).to_string().into(),
                    unit: "rpm".into(),
                });
            }
            ui.set_fan_note(if some || fan["pump_pct"].is_number() { "" } else { tr("None of the devices here has fans that Akari can steer.") }.into());
        } else {
            ui.set_fan_note(
                if c["fans"].as_bool().unwrap_or(true) {
                    tr("Waiting for the processor's temperature. It needs PawnIO and Akari's temperature service: Settings, Change the setup. So far only AMD Ryzen processors can be read.")
                } else {
                    tr("Fan control is off: fans follow the motherboard.")
                }
                .into(),
            );
        }
        for r in &a.readings {
            let label = r["label"].as_str().unwrap_or("");
            if r["unit"] == "rpm" && label.starts_with("AIO_PUMP") {
                rpms.push(Tile { label: tr("AIO FANS").into(), value: format!("{:.0}", r["value"].as_f64().unwrap_or(0.0)).into(), unit: "rpm".into() });
            }
            if r["unit"] == "rpm" && r["group"] != "Fans" && label.starts_with("Fan ") {
                rpms.push(Tile {
                    label: format!("GPU {}", again(label).to_uppercase()).into(),
                    value: format!("{:.0}", r["value"].as_f64().unwrap_or(0.0)).into(),
                    unit: "rpm".into(),
                });
            }
        }
        if a.changed("tiles_temp", &temps) {
            refill(ui.get_tiles_temp(), temps, |m| ui.set_tiles_temp(m));
        }
        if a.changed("tiles_rpm", &rpms) {
            refill(ui.get_tiles_rpm(), rpms, |m| ui.set_tiles_rpm(m));
        }
        if !a.curves_dirty {
            for (i, key) in CURVE_KEYS.iter().enumerate() {
                a.curves[i] = c[*key]
                    .as_array()
                    .map(|v| v.iter().filter_map(|p| Some((p[0].as_f64()? as f32, p[1].as_f64()? as f32))).collect())
                    .filter(|v: &Vec<(f32, f32)>| !v.is_empty())
                    .unwrap_or_else(|| DEFAULT_CURVES[i].to_vec());
            }
        }
        render_curve(ui, a);

        // Sensors
        let mut rows = vec![];
        let mut group = String::new();
        for r in &a.readings {
            let g = r["group"].as_str().unwrap_or("").to_string();
            if g != group {
                rows.push(SensorRow { group: true, label: again(&g).into(), current: "".into(), min: "".into(), max: "".into() });
                group = g;
            }
            let (label, unit, v) = (r["label"].as_str().unwrap_or(""), r["unit"].as_str().unwrap_or(""), r["value"].as_f64().unwrap_or(0.0));
            let (lo, hi) = a.minmax.get(&format!("{group}|{label}")).copied().unwrap_or((v as f32, v as f32));
            rows.push(SensorRow {
                group: false,
                label: again(label).into(),
                current: format!("{} {unit}", fmt(v, unit)).into(),
                min: fmt(lo as f64, unit).into(),
                max: fmt(hi as f64, unit).into(),
            });
        }
        ui.set_sensors_empty(
            if rows.is_empty() { tr("No sensors yet. The processor needs PawnIO and Akari's temperature service: Settings, Change the setup.") } else { "" }.into(),
        );
        if a.changed("sensor_rows", &rows) {
            refill(ui.get_sensor_rows(), rows, |m| ui.set_sensor_rows(m));
        }

        // Devices
        let all = |list: &str| a.state[list].as_array().into_iter().flatten().filter_map(|d| d.as_str()).collect::<Vec<_>>();
        let left = all("left_alone");
        // By name, so that a row stays where it is when its switch is pressed.
        let mut there = all("devices");
        there.extend(&left);
        there.sort_by_key(|d| d.to_lowercase());
        let devices: Vec<Device> = there
            .into_iter()
            .map(|d| {
                let (name, detail) = d.split_once(" — ").unwrap_or((d, ""));
                let own = own.get(d).map_or(String::new(), |look| {
                    let e = effect_of(look, false, 1.0);
                    if e.brightness <= 0.0 {
                        fill!("Own look: {look}", look = tr("off"))
                    } else if e.kind == Kind::Static {
                        fill!("Own look: {look}", look = format!("{} {}", tr(e.kind.label()), to_hex(e.color)))
                    } else {
                        fill!("Own look: {look}", look = tr(e.kind.label()))
                    }
                });
                let untried = a.state["untried"].as_array().is_some_and(|u| u.iter().any(|n| n == d));
                let detail = if untried && detail.is_empty() { tr("New: nobody has tried this one with Akari yet") } else { detail };
                let trouble = a.state["troubles"][d].as_str().map_or(String::new(), |why| if why == akari_core::engine::STOPPED { again(why) } else { fill!("Akari couldn't start it: {why}", why = again(why)) });
                Device { id: d.into(), used: !left.contains(&d), name: name.into(), detail: detail.into(), own: own.into(), trouble: trouble.into() }
            })
            .collect();
        ui.set_devices_empty(
            if devices.is_empty() { format!("{} {}", tr("No devices running."), again(a.state["status"].as_str().unwrap_or(""))).trim_end().to_string() } else { String::new() }.into(),
        );
        if a.changed("devices", &devices) {
            refill(ui.get_devices(), devices, |m| ui.set_devices(m));
        }
        let unknown: Vec<&str> = a.state["unknown"].as_array().into_iter().flatten().filter_map(|d| d.as_str()).collect();
        ui.set_theme_lit(c["effect"].as_str() == Some(theme(ui)) && !lights_off);
        ui.set_pump_known(a.state["pump_known"].as_bool().unwrap_or(false));
        ui.set_unknown(unknown.join(", ").into());
        let parts: Vec<Part> = a.state["zones"]
            .as_object()
            .into_iter()
            .flatten()
            .flat_map(|(device, zones)| {
                let set = &c["zones"][device];
                zones.as_array().into_iter().flatten().enumerate().filter(|(_, z)| z["most"] != z["count"] || z["group"] != 1 || z["name"] != "Board").map(move |(i, z)| {
                    let n = |k: &str| z[k].as_u64().unwrap_or(1).max(1);
                    let lights = set[i].as_u64().or(z["count"].as_u64()).unwrap_or(0).min(n("most"));
                    let count = lights.div_ceil(n("group"));
                    Part {
                        device: device.into(),
                        index: i as i32,
                        label: format!("{device}, {}", again(z["name"].as_str().unwrap_or(""))).into(),
                        readout: if n("group") > 1 { count!("{n} fans", count) } else { count!("{n} lights", count) }.into(),
                        value: count as f32,
                        most: (n("most") / n("group")) as f32,
                    }
                })
            })
            .collect();
        if a.changed("parts", &parts) {
            refill(ui.get_parts(), parts, |m| ui.set_parts(m));
        }

        // Settings
        ui.set_fps(c["fps"].as_f64().unwrap_or(30.0) as f32);
        ui.set_step(c["step"].as_f64().unwrap_or(3.0) as f32);
        let minutes = |key: &str, default: u32| akari_core::config::parse_hm(c[key].as_str().unwrap_or("")).unwrap_or(default) as f32;
        let (from, to) = (minutes("night_from", 23 * 60), minutes("night_to", 7 * 60));
        ui.set_night(c["night"].as_bool().unwrap_or(false));
        ui.set_night_from(from);
        ui.set_night_to(to);
        ui.set_night_from_text(hm(from).into());
        ui.set_night_to_text(hm(to).into());
        ui.set_night_brightness(c["night_brightness"].as_f64().unwrap_or(20.0) as f32);
        ui.set_night_active(a.state["night_active"].as_bool().unwrap_or(false));
        ui.set_version(a.state["version"].as_str().unwrap_or("").into());
    });
    update_preview(ui);
}

fn render_curve(ui: &AppWindow, a: &mut App) {
    let pts = a.curves[a.tab].clone();
    let pts = &pts;
    ui.set_curve_tab(a.tab as i32);
    let points: Vec<CurvePoint> = pts.iter().map(|&(t, p)| CurvePoint { t, p }).collect();
    if a.changed("curve_points", &points) {
        refill(ui.get_curve_points(), points, |m| ui.set_curve_points(m));
    }
    let plot = if a.plot.0 > 0.0 { a.plot } else { (800.0, 284.0) };
    ui.set_plot_w(plot.0);
    ui.set_plot_h(plot.1);
    ui.set_curve_path(curve_path(pts, plot).into());
    // The faint reference line: the GPU curve on the CPU tab, the CPU curve otherwise.
    let other = if a.tab == 0 { 1 } else { 0 };
    ui.set_other_path(curve_path(&a.curves[other], plot).into());
    ui.set_curve_caption(tr(CURVE_CAPTIONS[a.tab]).into());
    ui.set_full_temp(FULL_SPEED_C[a.tab]);
    ui.set_drag_index(a.drag.map_or(-1, |i| i as i32));
    ui.set_curve_dirty(a.curves_dirty);
    let now = if a.tab == 1 { a.state["fan"]["gpu_c"].as_f64() } else { a.state["fan"]["cpu_c"].as_f64() };
    ui.set_now_valid(now.is_some());
    if let Some(t) = now {
        let t = (t as f32).clamp(20.0, 100.0);
        ui.set_now_t(t);
        ui.set_now_p(curve_at(pts, t));
    }
}

/// Draws the preview strip once; returns whether it is animating (needs more frames).
fn draw_preview(ui: &AppWindow) -> bool {
    with(|a| {
        let c = cfg(a);
        if c.is_null() {
            return false;
        }
        let e = shown_effect(a, &c);
        let clock = a.clock.get_or_insert_with(|| Clock::new(e.speed));
        clock.set_speed(e.speed);
        let t = clock.now();
        let off = ui.global::<Theme>().get_led_off();
        let leds: Vec<Color> = (0..PREVIEW_LEDS)
            .map(|i| {
                let [r, g, b] = e.sample((i as f32 + 0.5) / PREVIEW_LEDS as f32, 0.5, t);
                if r as u16 + g as u16 + b as u16 > 6 { Color::from_rgb_u8(r, g, b) } else { off }
            })
            .collect();
        if a.changed("preview", &leds) {
            ui.set_preview(model(leds));
        }
        // The temperature effect only moves with the readings, which arrive with the state.
        e.timed()
    })
}

thread_local! {
    static PREVIEW_TIMER: Timer = Timer::default();
}

/// Runs the preview timer only while the Lighting page shows a moving effect.
fn update_preview(ui: &AppWindow) {
    let animating = draw_preview(ui) && ui.get_page() == 0 && !ui.window().is_minimized();
    PREVIEW_TIMER.with(|t| {
        if animating && !t.running() {
            let w = ui.as_weak();
            t.start(TimerMode::Repeated, Duration::from_millis(40), move || {
                if let Some(ui) = w.upgrade() {
                    if ui.get_page() != 0 || ui.window().is_minimized() || !draw_preview(&ui) {
                        PREVIEW_TIMER.with(|t| t.stop());
                    }
                }
            });
        } else if !animating {
            t.stop();
        }
    });
}

thread_local! {
    static APPLY_TIMER: Timer = Timer::default();
}

/// Records an edit locally (shown at once) and sends it after a short pause in the edits.
fn edit(ui: &AppWindow, part: Value) {
    with(|a| {
        if let Some(o) = part.as_object() {
            for (k, v) in o {
                a.pending.insert(k.clone(), v.clone());
            }
        }
    });
    render(ui);
    APPLY_TIMER.with(|t| t.start(TimerMode::SingleShot, Duration::from_millis(120), flush));
}

/// Sends the edits made so far. They stay pending until the reply lands, so a state poll can't
/// undo them.
fn flush() {
    APPLY_TIMER.with(|t| t.stop());
    let cfg = with(|a| a.pending.clone());
    if !cfg.is_empty() {
        send(json!({ "cmd": "set_config", "config": cfg }), Tag::State);
    }
}

/// An edit to the look on screen: the main look, or the picked device's own look (which starts
/// as a copy of the main one).
fn edit_look(ui: &AppWindow, part: Value) {
    let Some(target) = with(|a| a.target.clone()) else { return edit(ui, part) };
    let map = with(|a| {
        let c = cfg(a);
        if c.is_null() {
            return None;
        }
        let (mut look, _) = look_of(&c, Some(&target));
        if let (Some(look), Some(part)) = (look.as_object_mut(), part.as_object()) {
            for (k, v) in part {
                look.insert(k.clone(), v.clone());
            }
        }
        let mut map = c["device_effects"].as_object().cloned().unwrap_or_default();
        map.insert(target, look);
        Some(map)
    });
    if let Some(map) = map {
        edit(ui, json!({ "device_effects": map }));
    }
}

/// Saves, switches to or deletes a profile, after anything still waiting to be sent.
fn profile_cmd(cmd: &str, name: &str) {
    flush();
    send(json!({ "cmd": cmd, "name": name }), Tag::State);
}

fn on_reply(ui: &AppWindow, tag: Tag, reply: Value) {
    match tag {
        Tag::Problems => return updates::problems(ui, &reply),
        Tag::Quiet => return,
        _ => {}
    }
    // A refused request (a profile limit, say) still carries the state; only a reply without it
    // means the service isn't there.
    let error = reply["error"].as_str().map(str::to_string);
    let ok = error.is_none() || reply.get("config").is_some();
    let back = with(|a| ok && !a.connected);
    if back && ui.get_page() == 5 {
        send(json!({ "cmd": "problems" }), Tag::Problems);
    }
    with(|a| {
        a.connected = ok;
        match error {
            Some(e) => {
                a.error = e;
                a.error_until = ok.then(|| Instant::now() + Duration::from_secs(6));
            }
            None if a.error_until.is_none_or(|t| Instant::now() >= t) => {
                a.error.clear();
                a.error_until = None;
            }
            None => {}
        }
        if !ok {
            return;
        }
        match tag {
            Tag::State => {
                // A reply to set_config acknowledges what was pending at send time.
                if let Some(c) = reply["config"].as_object() {
                    a.pending.retain(|k, v| c.get(k) != Some(v));
                }
                // The preview's temperature effect follows the service's reading.
                akari_core::effects::set_heat(reply["heat"].as_f64().unwrap_or(0.0) as f32);
                a.state = reply;
            }
            Tag::Sensors => {
                a.readings = reply["readings"].as_array().cloned().unwrap_or_default();
                for r in &a.readings {
                    let key = format!("{}|{}", r["group"].as_str().unwrap_or(""), r["label"].as_str().unwrap_or(""));
                    let v = r["value"].as_f64().unwrap_or(0.0) as f32;
                    let e = a.minmax.entry(key).or_insert((v, v));
                    *e = (e.0.min(v), e.1.max(v));
                }
            }
            Tag::Problems | Tag::Quiet => {}
        }
    });
    // What was changed while the helper was away hasn't reached it yet.
    if back {
        flush();
    }
    render(ui);
}

/// UI preferences that belong to this window, not the service: theme and last page.
fn prefs_path() -> std::path::PathBuf {
    akari_core::config::dir().join("ui.json")
}

/// The themes in the order of `Theme.all`. From the third on, each has a light effect of the same name.
const THEMES: [&str; 10] = ["dark", "light", "hotaru", "yoake", "tsukiyo", "momiji", "shinkai", "hanabi", "sakura", "chochin"];

fn theme(ui: &AppWindow) -> &'static str {
    THEMES.get(ui.global::<Theme>().get_picked() as usize).copied().unwrap_or(THEMES[0])
}

fn save_prefs(ui: &AppWindow) {
    let mut v = json!({ "theme": theme(ui), "page": ui.get_page() });
    updates::prefs(ui, &mut v);
    let _ = std::fs::create_dir_all(akari_core::config::dir());
    let _ = akari_core::config::write_atomic(&prefs_path(), &v.to_string());
}

/// The icon for the corner of the window, 32 units wide, in the size that needs no scaling.
fn icon(scale: f32) -> slint::Image {
    let n = [32, 40, 48, 64, 96, 128].into_iter().find(|&n| n as f32 >= 32.0 * scale - 0.5).unwrap_or(128);
    let rgba = akari_core::icon::pixels(n).unwrap_or_default();
    if rgba.is_empty() {
        return Default::default();
    }
    slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, n, n))
}

/// The Settings page.
const SETTINGS: i32 = 4;

fn find_window() -> Option<windows_sys::Win32::Foundation::HWND> {
    find_titled(TITLE)
}

fn find_titled(title: &str) -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // Winit's class: a folder that is open in Explorer can be called Akari too.
    let (class, title) = (wide("Window Class"), wide(title));
    let hwnd = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    (!hwnd.is_null() && unsafe { IsWindowVisible(hwnd) } != 0).then_some(hwnd)
}

/// The title bar in the theme's colors (Windows 11; older ones only know dark and light), and the icons.
fn title_bar(ui: &AppWindow) {
    ui.set_app_icon(icon(ui.window().scale_factor()));
    let t = ui.global::<Theme>();
    paint_title_bar(TITLE, t.get_dark(), t.get_surface_0(), t.get_ink());
}

fn paint_title_bar(title: &str, dark: bool, back: Color, ink: Color) {
    let Some(hwnd) = find_titled(title) else { return };
    let raw = |c: Color| i32::from_le_bytes([c.red(), c.green(), c.blue(), 0]);
    for (what, v) in [(20u32, dark as i32), (35, raw(back)), (36, raw(ink))] {
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, what, &v as *const i32 as *const _, 4);
        }
    }
    set_icon(hwnd);
}

/// The program's own icon for the title bar and the taskbar. Slint leaves out one that is drawn at
/// run time, and Windows knows the right size.
fn set_icon(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON};
    for (which, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        unsafe {
            let n = GetSystemMetricsForDpi(metric, GetDpiForWindow(hwnd));
            let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as _, IMAGE_ICON, n, n, LR_SHARED);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    // Before anything else: also what is loaded later comes from System32 only, never from beside this
    // file, which as a setup lies among downloads and runs as administrator.
    unsafe { windows_sys::Win32::System::LibraryLoader::SetDefaultDllDirectories(windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32) };
    // Akari is one file. Windows starts it as the service, the setup and the clock's helper with a
    // word of their own; without one it is the window.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    if has("--service") {
        akari_core::service::run();
        return Ok(());
    }
    akari_core::config::speak();
    if let Some(code) = akari_core::setup::from_args(&args) {
        std::process::exit(code as i32);
    }
    if let Some(mode) = std::env::current_exe().ok().and_then(|e| akari_core::setup::mode(&args, &e)) {
        std::process::exit(setup_window::run(mode, has("--quiet")));
    }
    if has("--helper") || has("--logon") {
        akari_core::helper::run();
        return Ok(());
    }
    // One window at a time: a second launch brings the first forward.
    // A test with its own pipe counts on its own.
    let own = std::env::var("AKARI_PIPE").map(|p| p.replace('\\', ".")).unwrap_or_default();
    let name: Vec<u16> = format!("Local\\Akari.UI{own}").encode_utf16().chain([0]).collect();
    let _instance = unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    let second = unsafe { windows_sys::Win32::Foundation::GetLastError() } == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
    // `--settings`, how the hub opens them: here, or in the window that is open already.
    let settings = has("--settings");
    let bell: Vec<u16> = format!("Local\\Akari.Settings{own}").encode_utf16().chain([0]).collect();
    let bell = unsafe { windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 0, 0, bell.as_ptr()) } as isize;
    if second {
        if settings {
            unsafe { windows_sys::Win32::System::Threading::SetEvent(bell as _) };
        }
        if let Some(hwnd) = find_window() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{SW_RESTORE, SetForegroundWindow, ShowWindow};
            unsafe {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
        return Ok(());
    }

    updates::watch_crashes();
    let ui = AppWindow::new()?;
    ui.set_app_icon(icon(1.0));
    ui.set_presets(model(PRESETS.iter().map(|h| color(h)).collect()));
    ui.set_targets(strings(&[String::new()]));
    say_all(&ui);
    let p = std::fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
    {
        let saved = THEMES.iter().position(|t| p["theme"].as_str() == Some(t));
        ui.global::<Theme>().set_picked(saved.unwrap_or(0) as i32);
        ui.set_page(if settings { SETTINGS } else { p["page"].as_i64().unwrap_or(0).clamp(0, 5) as i32 });
    }
    if bell != 0 {
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            while unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(bell as _, u32::MAX) } == 0 {
                if weak.upgrade_in_event_loop(|ui| ui.invoke_navigate(SETTINGS)).is_err() {
                    break;
                }
            }
        });
    }
    updates::start(&ui, &p);

    // Pipe worker: requests in order, replies delivered back on the UI thread.
    let (tx, rx) = mpsc::channel::<(Value, Tag)>();
    WORKER.with(|w| *w.borrow_mut() = Some(tx));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let mut client: Option<Client> = None;
        for (req, tag) in rx {
            let mut reply = None;
            for _ in 0..2 {
                if client.is_none() {
                    client = Client::connect().ok();
                }
                match client.as_mut().map(|c| c.request(&req)) {
                    Some(Ok(v)) => {
                        reply = Some(v);
                        break;
                    }
                    _ => client = None,
                }
            }
            let reply = reply.unwrap_or_else(|| json!({ "error": key("Akari's helper isn't running.") }));
            let _ = weak.upgrade_in_event_loop(move |ui| on_reply(&ui, tag, reply));
        }
    });

    // Start the helper when it isn't running. The 2-second state poll
    // reconnects by itself.
    let w = ui.as_weak();
    ui.on_start_service(move || {
        let ui = w.unwrap();
        ui.set_starting_service(true);
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let data = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Akari");
            let _ = std::fs::remove_file(data.join("paused"));
            let ok = std::env::current_exe().is_ok_and(|me| std::process::Command::new(me).arg("--helper").spawn().is_ok());
            if !ok {
                let _ = weak.upgrade_in_event_loop(|ui| {
                    ui.set_starting_service(false);
                    with(|a| a.error = key("Akari's helper couldn't be started. Install Akari again to repair it.").into());
                    render(&ui);
                });
                return;
            }
            // Detection takes a few seconds; check right away and then let the poll take over.
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(750));
                if Client::connect().is_ok() {
                    break;
                }
            }
            let _ = weak.upgrade_in_event_loop(|ui| {
                ui.set_starting_service(false);
                send(json!({ "cmd": "state" }), Tag::State);
            });
        });
    });

    // Starting with Windows, and the setup
    ui.set_installed(akari_core::setup::is_installed());
    ui.set_with_windows(akari_core::setup::starts_with_windows());
    let w = ui.as_weak();
    ui.on_set_with_windows(move |on| {
        // With the stand-in helper of a test it is only shown: the real switch belongs to the person at this PC.
        if std::env::var_os("AKARI_PIPE").is_some() {
            return w.unwrap().set_with_windows(on);
        }
        if !akari_core::setup::start_with_windows(on) {
            updates::tell(akari_core::problem_list::Problem::Autostart, 0);
        }
        w.unwrap().set_with_windows(akari_core::setup::starts_with_windows());
    });
    ui.on_open_licences(|| {
        // A file of its own, for whatever program opens texts here.
        let to = std::env::temp_dir().join("Akari licences.txt");
        let all = [include_str!("../../LICENSE"), include_str!("../../ADDITIONAL-TERMS.md"), include_str!("../../licenses/THIRD-PARTY.txt")];
        if std::fs::write(&to, all.join("\n\n")).is_ok() {
            let _ = std::process::Command::new("notepad.exe").arg(&to).spawn();
        }
    });
    ui.on_open_setup(|| {
        akari_core::setup::start("--setup");
    });

    // Navigation and lighting
    let w = ui.as_weak();
    ui.on_navigate(move |p| {
        let ui = w.unwrap();
        ui.set_page(p);
        save_prefs(&ui);
        if p == 1 || p == 2 {
            send(json!({ "cmd": "sensors" }), Tag::Sensors);
        }
        if p == 5 {
            send(json!({ "cmd": "problems" }), Tag::Problems);
        }
        render(&ui);
    });
    let w = ui.as_weak();
    ui.on_set_effect(move |i| {
        let ui = w.unwrap();
        if ui.get_lights_off() {
            send(json!({ "cmd": "lights_off", "value": false }), Tag::State);
        }
        edit_look(&ui, json!({ "effect": Kind::ALL[i.clamp(0, Kind::ALL.len() as i32 - 1) as usize].name() }));
    });
    ui.on_set_lights_off(move |v| send(json!({ "cmd": "lights_off", "value": v }), Tag::State));
    let w = ui.as_weak();
    ui.on_pick_color(move |which, c| {
        let hex = to_hex([c.red(), c.green(), c.blue()]);
        edit_look(&w.unwrap(), json!({ if which == 0 { "color" } else { "color2" }: hex }));
    });
    let w = ui.as_weak();
    ui.on_hex_edited(move |which, s| {
        let s = s.trim().to_string();
        let s = if s.starts_with('#') { s } else { format!("#{s}") };
        if parse_hex(&s).is_some() {
            edit_look(&w.unwrap(), json!({ if which == 0 { "color" } else { "color2" }: s.to_uppercase() }));
        }
    });
    let w = ui.as_weak();
    ui.on_hue_sat(move |which, h, s| edit_look(&w.unwrap(), json!({ if which == 0 { "color" } else { "color2" }: hex_from_hsv(h, s) })));
    let w = ui.as_weak();
    ui.on_set_speed(move |v| edit_look(&w.unwrap(), json!({ "speed": speed_from_slider(v) })));
    let w = ui.as_weak();
    ui.on_set_brightness(move |v| edit_look(&w.unwrap(), json!({ "brightness": v.round() })));

    // Which look the page edits, and the picked device's own look
    let w = ui.as_weak();
    ui.on_set_target(move |i| {
        with(|a| a.target = if i <= 0 { None } else { a.targets.get(i as usize - 1).cloned() });
        render(&w.unwrap());
    });
    let w = ui.as_weak();
    ui.on_customize_device(move |id| {
        with(|a| a.target = Some(id.to_string()));
        w.unwrap().invoke_navigate(0);
    });
    let w = ui.as_weak();
    ui.on_use_device(move |id, on| {
        let mut left: Vec<String> = with(|a| serde_json::from_value(cfg(a)["left_alone"].clone()).unwrap_or_default());
        left.retain(|d| *d != id.as_str());
        if !on {
            left.push(id.into());
        }
        edit(&w.unwrap(), json!({ "left_alone": left }));
    });
    let w = ui.as_weak();
    ui.on_clear_target_look(move || {
        let map = with(|a| {
            let target = a.target.clone()?;
            let mut map = cfg(a)["device_effects"].as_object().cloned()?;
            map.remove(&target);
            Some(map)
        });
        if let Some(map) = map {
            edit(&w.unwrap(), json!({ "device_effects": map }));
        }
    });
    let w = ui.as_weak();
    ui.on_set_target_off(move |off| {
        // Back on: with the main look's effect; its own colors, speed and brightness were kept.
        let on = with(|a| cfg(a)["effect"].as_str().filter(|e| Kind::parse(e).is_some()).unwrap_or("static").to_string());
        edit_look(&w.unwrap(), json!({ "effect": if off { "off".to_string() } else { on } }));
    });

    // Profiles
    ui.on_apply_profile(|name| profile_cmd("profile_apply", &name));
    ui.on_save_profile(|name| profile_cmd("profile_save", name.trim()));
    ui.on_delete_profile(|name| profile_cmd("profile_delete", &name));

    // The temperature effect's range
    let w = ui.as_weak();
    ui.on_set_thermal_low(move |v| {
        let ui = w.unwrap();
        edit(&ui, json!({ "thermal_low": v.round(), "thermal_high": ui.get_thermal_high().max(v + 5.0).round() }));
    });
    let w = ui.as_weak();
    ui.on_set_thermal_high(move |v| {
        let ui = w.unwrap();
        edit(&ui, json!({ "thermal_high": v.round(), "thermal_low": ui.get_thermal_low().min(v - 5.0).round() }));
    });
    let w = ui.as_weak();
    ui.on_set_thermal_source(move |i| {
        let source = ["hottest", "cpu", "gpu"][i.clamp(0, 2) as usize];
        edit(&w.unwrap(), json!({ "thermal_source": source }));
    });

    // Night schedule
    let w = ui.as_weak();
    ui.on_set_language(move |i| {
        let ui = w.unwrap();
        let l = usize::try_from(i - 1).ok().and_then(|i| Lang::ALL.get(i)).copied();
        words::choose(l);
        say_all(&ui);
        updates::speak(&ui);
        edit(&ui, json!({ "language": l.map_or("", |l| l.tag()) }));
        render(&ui);
    });
    let w = ui.as_weak();
    ui.on_set_night(move |v| edit(&w.unwrap(), json!({ "night": v })));
    let w = ui.as_weak();
    ui.on_set_night_from(move |v| edit(&w.unwrap(), json!({ "night_from": hm(v) })));
    let w = ui.as_weak();
    ui.on_set_night_to(move |v| edit(&w.unwrap(), json!({ "night_to": hm(v) })));
    let w = ui.as_weak();
    ui.on_set_night_brightness(move |v| edit(&w.unwrap(), json!({ "night_brightness": v.round() })));

    // Fans and the curve editor
    let w = ui.as_weak();
    ui.on_set_fans(move |v| edit(&w.unwrap(), json!({ "fans": v })));
    let w = ui.as_weak();
    ui.on_set_pump(move |v| edit(&w.unwrap(), json!({ "pump_control": v })));
    let w = ui.as_weak();
    ui.on_set_curve_tab(move |i| {
        with(|a| a.tab = i.clamp(0, 2) as usize);
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    let w = ui.as_weak();
    ui.on_plot_resized(move |pw, ph| {
        if pw > 0.0 && ph > 0.0 {
            with(|a| a.plot = (pw, ph));
            if let Some(ui) = w.upgrade() {
                with(|a| render_curve(&ui, a));
            }
        }
    });
    let w = ui.as_weak();
    ui.on_curve_press(move |fx, fy, wpx, hpx| {
        with(|a| {
            let pts = &a.curves[a.tab];
            a.drag = pts
                .iter()
                .enumerate()
                .map(|(i, &(t, p))| (i, ((t - 20.0) / 80.0 * wpx - fx * wpx).hypot((1.0 - p / 100.0) * hpx - fy * hpx)))
                .filter(|(_, d)| *d < 14.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    let w = ui.as_weak();
    ui.on_curve_move(move |fx, fy| {
        with(|a| {
            let Some(i) = a.drag else { return };
            let tab = a.tab;
            let pts = &mut a.curves[tab];
            let lo = if i > 0 { pts[i - 1].0 + 1.0 } else { 20.0 };
            let hi = if i + 1 < pts.len() { pts[i + 1].0 - 1.0 } else { 100.0 };
            pts[i] = ((20.0 + fx * 80.0).clamp(lo, hi.max(lo)).round(), ((1.0 - fy) * 100.0).clamp(CURVE_FLOOR[tab], 100.0).round());
            a.curves_dirty = true;
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    let w = ui.as_weak();
    ui.on_curve_release(move || {
        with(|a| {
            if a.drag.take().is_some() {
                let tab = a.tab;
                tidy(&mut a.curves[tab], CURVE_FLOOR[tab]);
            }
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    let w = ui.as_weak();
    ui.on_curve_add(move |fx, fy| {
        with(|a| {
            let (t, p) = ((20.0 + fx * 80.0).round(), ((1.0 - fy) * 100.0).round());
            let tab = a.tab;
            let pts = &mut a.curves[tab];
            if (20.0..=100.0).contains(&t) && !pts.iter().any(|q| (q.0 - t).abs() < 2.0) {
                pts.push((t, p));
                tidy(pts, CURVE_FLOOR[tab]);
                a.curves_dirty = true;
            }
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    let w = ui.as_weak();
    ui.on_curve_remove(move |fx, fy, wpx, hpx| {
        with(|a| {
            let tab = a.tab;
            let pts = &mut a.curves[tab];
            let hit = pts
                .iter()
                .enumerate()
                .map(|(i, &(t, p))| (i, ((t - 20.0) / 80.0 * wpx - fx * wpx).hypot((1.0 - p / 100.0) * hpx - fy * hpx)))
                .filter(|(_, d)| *d < 14.0)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = hit
                && pts.len() > 2
            {
                pts.remove(i);
                a.curves_dirty = true;
            }
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    // The same with the keyboard or a screen reader, one step at a time.
    let w = ui.as_weak();
    ui.on_curve_nudge(move |i, dt, dp| {
        with(|a| {
            let (tab, i) = (a.tab, i as usize);
            a.curves_dirty |= nudge(&mut a.curves[tab], i, dt, dp, CURVE_FLOOR[tab]);
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    let w = ui.as_weak();
    ui.on_curve_insert(move |i| {
        let at = with(|a| {
            let tab = a.tab;
            let new = between(&mut a.curves[tab], i as usize);
            a.curves_dirty |= new.is_some();
            new.map_or(i, |n| n as i32)
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
        at
    });
    let w = ui.as_weak();
    ui.on_curve_drop(move |i| {
        let at = with(|a| {
            let tab = a.tab;
            let pts = &mut a.curves[tab];
            if pts.len() > 2 && (i as usize) < pts.len() {
                pts.remove(i as usize);
                a.curves_dirty = true;
            }
            i.min(a.curves[tab].len() as i32 - 1)
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
        at
    });
    let w = ui.as_weak();
    ui.on_curve_reset(move || {
        with(|a| {
            let tab = a.tab;
            a.curves[tab] = DEFAULT_CURVES[tab].to_vec();
            a.curves_dirty = true;
        });
        let ui = w.unwrap();
        with(|a| render_curve(&ui, a));
    });
    ui.on_curve_save(move || {
        let curves = with(|a| {
            a.curves_dirty = false;
            a.curves.clone()
        });
        let pts = |v: &[(f32, f32)]| v.iter().map(|&(t, p)| json!([t, p])).collect::<Vec<_>>();
        send(
            json!({ "cmd": "set_config", "config": { CURVE_KEYS[0]: pts(&curves[0]), CURVE_KEYS[1]: pts(&curves[1]), CURVE_KEYS[2]: pts(&curves[2]) } }),
            Tag::State,
        );
    });

    // Sensors, devices, settings
    let w = ui.as_weak();
    ui.on_reset_minmax(move || {
        with(|a| a.minmax.clear());
        render(&w.unwrap());
    });
    let w = ui.as_weak();
    ui.on_set_part(move |device, index, value| {
        let zones = with(|a| {
            let parts = a.state["zones"][device.as_str()].as_array().cloned().unwrap_or_default();
            let mut all = cfg(a)["zones"].as_object().cloned().unwrap_or_default();
            let mut counts: Vec<u64> = parts.iter().enumerate().map(|(i, z)| all.get(device.as_str()).and_then(|c| c[i].as_u64()).or(z["count"].as_u64()).unwrap_or(0)).collect();
            if let (Some(c), Some(z)) = (counts.get_mut(index as usize), parts.get(index as usize)) {
                *c = value.max(0.0).round() as u64 * z["group"].as_u64().unwrap_or(1).max(1);
            }
            all.insert(device.to_string(), json!(counts));
            all
        });
        edit(&w.unwrap(), json!({ "zones": zones }));
    });
    ui.on_restart_devices(move || send(json!({ "cmd": "restart" }), Tag::State));
    let w = ui.as_weak();
    ui.on_set_fps(move |v| edit(&w.unwrap(), json!({ "fps": v })));
    let w = ui.as_weak();
    ui.on_set_step(move |v| edit(&w.unwrap(), json!({ "step": v as u8 })));
    let w = ui.as_weak();
    ui.on_set_theme(move |i| {
        let ui = w.unwrap();
        ui.global::<Theme>().set_picked(i.clamp(0, THEMES.len() as i32 - 1));
        title_bar(&ui);
        save_prefs(&ui);
        render(&ui);
        draw_preview(&ui);
    });
    let w = ui.as_weak();
    ui.on_light_theme(move || {
        let ui = w.unwrap();
        edit(&ui, json!({ "effect": theme(&ui) }));
    });

    // Polling: state every 2 s, sensors every second on the pages that show them; nothing while
    // minimized. Restoring the window wakes the preview again.
    let poll = Timer::default();
    let w = ui.as_weak();
    let ticks = Rc::new(RefCell::new(0u32));
    poll.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        let Some(ui) = w.upgrade() else { return };
        if ui.window().is_minimized() {
            return;
        }
        let mut n = ticks.borrow_mut();
        *n += 1;
        if *n % 2 == 0 {
            send(json!({ "cmd": "state" }), Tag::State);
            updates::daily(&ui);
        }
        if matches!(ui.get_page(), 1 | 2) {
            send(json!({ "cmd": "sensors" }), Tag::Sensors);
        }
        if ui.get_page() == 0 && !PREVIEW_TIMER.with(|t| t.running()) {
            update_preview(&ui);
        }
    });

    send(json!({ "cmd": "state" }), Tag::State);
    send(json!({ "cmd": "sensors" }), Tag::Sensors);
    send(json!({ "cmd": "problems" }), Tag::Problems);
    render(&ui);
    ui.show()?;
    // The real window exists only once the event loop runs, so this waits for it.
    let opened = Rc::new(Timer::default());
    let (w, me, mut tries) = (ui.as_weak(), Rc::downgrade(&opened), 0);
    opened.start(TimerMode::Repeated, Duration::from_millis(30), move || {
        tries += 1;
        let Some(ui) = w.upgrade() else { return };
        let w = w.clone();
        let watched = find_window().is_some_and(|hwnd| {
            repaint::watch(hwnd, move || {
                let _ = w.upgrade_in_event_loop(|ui| ui.set_repaint(!ui.get_repaint()));
            })
        });
        if watched {
            title_bar(&ui);
        }
        if (watched || tries > 1000) && let Some(me) = me.upgrade() {
            me.stop();
        }
    });
    slint::run_event_loop()?;
    drop((poll, opened));
    Ok(())
}
