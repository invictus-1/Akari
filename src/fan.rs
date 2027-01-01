//! Temperature-driven fan control. One thread reads CPU (Tctl) and GPU temperatures once a second,
//! smooths them, maps each through its curve, takes the higher demand and eases the fan level
//! toward it. Hubs with fans on them are told the level by their worker (`engine`).

use crate::hardware::Machine;
use crate::problem_list::Problem;
use crate::problems::Detail;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Default (°C, fan %) points; linear between points, flat outside them.
pub const DEFAULT_CPU_CURVE: &[(f32, f32)] = &[(45.0, 30.0), (60.0, 40.0), (70.0, 55.0), (80.0, 75.0), (88.0, 100.0)];
pub const DEFAULT_GPU_CURVE: &[(f32, f32)] = &[(50.0, 30.0), (65.0, 45.0), (75.0, 70.0), (83.0, 100.0)];
/// The AIO_PUMP header, against CPU temperature.
pub const DEFAULT_PUMP_CURVE: &[(f32, f32)] = &[(40.0, 35.0), (60.0, 50.0), (75.0, 80.0), (85.0, 100.0)];

/// That header never runs slower than this, and runs at 100 % from PUMP_FULL_SPEED_C.
pub const PUMP_MIN_PCT: f32 = 30.0;
pub const PUMP_FULL_SPEED_C: f32 = 85.0;

/// Hard limits that apply whatever curve is saved: never below MIN_PCT, and full speed at or
/// above these temperatures.
const MIN_PCT: f32 = 20.0;
const CPU_FULL_SPEED_C: f32 = 90.0;
const GPU_FULL_SPEED_C: f32 = 85.0;

/// The CPU and GPU curves fans follow (the higher demand wins).
#[derive(Debug, Clone, PartialEq)]
pub struct Curves {
    pub cpu: Vec<(f32, f32)>,
    pub gpu: Vec<(f32, f32)>,
    pub pump: Vec<(f32, f32)>,
}

impl Default for Curves {
    fn default() -> Self {
        Self { cpu: DEFAULT_CPU_CURVE.to_vec(), gpu: DEFAULT_GPU_CURVE.to_vec(), pump: DEFAULT_PUMP_CURVE.to_vec() }
    }
}

impl Curves {
    /// Sorted by temperature, temperatures 20–110 °C, speeds MIN_PCT–100 % and never falling as
    /// temperature rises. An empty or broken curve falls back to the default.
    pub fn sanitized(&self) -> Self {
        let fix = |pts: &[(f32, f32)], default: &[(f32, f32)], floor: f32| {
            let mut p: Vec<(f32, f32)> = pts
                .iter()
                .filter(|(t, v)| t.is_finite() && v.is_finite())
                .map(|&(t, v)| (t.clamp(20.0, 110.0), v.clamp(floor, 100.0)))
                .collect();
            if p.is_empty() {
                return default.to_vec();
            }
            p.sort_by(|a, b| a.0.total_cmp(&b.0));
            p.dedup_by(|b, a| (a.0 - b.0).abs() < 0.5);
            for i in 1..p.len() {
                p[i].1 = p[i].1.max(p[i - 1].1);
            }
            p
        };
        Self {
            cpu: fix(&self.cpu, DEFAULT_CPU_CURVE, MIN_PCT),
            gpu: fix(&self.gpu, DEFAULT_GPU_CURVE, MIN_PCT),
            pump: fix(&self.pump, DEFAULT_PUMP_CURVE, PUMP_MIN_PCT),
        }
    }

    /// Pump % for this CPU temperature: never below PUMP_MIN_PCT, 100 % when hot.
    pub fn pump_demand(&self, cpu_c: f32) -> f32 {
        if cpu_c >= PUMP_FULL_SPEED_C {
            return 100.0;
        }
        curve(&self.pump, cpu_c).clamp(PUMP_MIN_PCT, 100.0)
    }

    /// Fan % for these temperatures, with the hard limits applied.
    pub fn demand(&self, cpu_c: f32, gpu_c: Option<f32>) -> f32 {
        if cpu_c >= CPU_FULL_SPEED_C || gpu_c.is_some_and(|g| g >= GPU_FULL_SPEED_C) {
            return 100.0;
        }
        let gpu = gpu_c.map_or(0.0, |g| curve(&self.gpu, g));
        curve(&self.cpu, cpu_c).max(gpu).clamp(MIN_PCT, 100.0)
    }
}

/// Temperature smoothing time constants: react faster to heat than to cooling.
const TAU_RISING: f32 = 4.0;
const TAU_FALLING: f32 = 15.0;
/// Fan level slew limits, % per second.
const RAMP_UP: f32 = 3.0;
const RAMP_DOWN: f32 = 1.0;
/// Consecutive failed CPU reads before failing safe to full speed.
const MAX_SENSOR_FAILURES: u32 = 3;
/// The same for a GPU that was readable before (driver updates take a few seconds).
const MAX_GPU_FAILURES: u32 = 10;
/// Readings outside these are a broken read, not a temperature.
const CPU_PLAUSIBLE: std::ops::RangeInclusive<f32> = 5.0..=125.0;
const GPU_PLAUSIBLE: std::ops::RangeInclusive<f32> = 0.0..=130.0;

/// The level every fan follows, plus the speeds they report back.
pub struct FanShared {
    level_bits: AtomicU32,
    rpms: Mutex<BTreeMap<String, u32>>,
    status: Mutex<FanStatus>,
    curves: Mutex<Curves>,
    /// On stop: hand the pump header back to the BIOS (exit, sleep, shutdown) or hold it (restart).
    restore_bios: AtomicBool,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

/// The latest smoothed readings and fan level, for display.
#[derive(Clone, Debug, Default)]
pub struct FanStatus {
    pub cpu_c: f32,
    pub gpu_c: Option<f32>,
    pub level_pct: f32,
    /// The AIO pump header's duty, when Akari controls it.
    pub pump_pct: Option<f32>,
    pub rpms: Vec<(String, u32)>,
}

/// How often the fan thread logs a status line.
pub static LOG_EVERY: Mutex<Duration> = Mutex::new(Duration::from_secs(10));

impl FanShared {
    /// 0..1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level_bits.load(Ordering::Relaxed))
    }

    fn set_level(&self, pct: f32) {
        self.level_bits.store((pct / 100.0).clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn curves(&self) -> Curves {
        self.curves.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Replaces the curves (sanitized); the fan level eases toward the new demand.
    pub fn set_curves(&self, c: &Curves) {
        *self.curves.lock().unwrap_or_else(|e| e.into_inner()) = c.sanitized();
    }

    pub fn status(&self) -> FanStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Ends the fan thread (the caller has set the stop flag) and waits for it, so the pump
    /// header is handed back before the process exits. `restore_bios` = give it to the BIOS.
    pub fn finish(&self, restore_bios: bool) {
        self.restore_bios.store(restore_bios, Ordering::SeqCst);
        if let Some(t) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }

    /// Fan control at this speed, without a processor.
    #[cfg(test)]
    pub fn made(percent: f32) -> Arc<Self> {
        let s = Self {
            level_bits: AtomicU32::new(0),
            rpms: Mutex::default(),
            status: Mutex::default(),
            curves: Mutex::new(Curves::default()),
            restore_bios: AtomicBool::new(false),
            thread: Mutex::new(None),
        };
        s.set_level(percent);
        Arc::new(s)
    }

    pub fn report_rpm(&self, fan: String, rpm: u32) {
        self.rpms.lock().unwrap_or_else(|e| e.into_inner()).insert(fan, rpm);
    }
}

fn curve(points: &[(f32, f32)], t: f32) -> f32 {
    // No curve at all can't happen after `sanitized`, but if it did: full speed, not a panic.
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else { return 100.0 };
    if t <= first.0 {
        return first.1;
    }
    if t >= last.0 {
        return last.1;
    }
    let i = points.iter().position(|p| p.0 > t).unwrap_or(points.len() - 1);
    let (a, b) = (points[i - 1], points[i]);
    a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)
}

fn smooth(prev: f32, now: f32, dt: f32) -> f32 {
    let tau = if now > prev { TAU_RISING } else { TAU_FALLING };
    prev + (now - prev) * (1.0 - (-dt / tau).exp())
}

/// Current readings, for `akari-cli temps`.
pub fn read_temps() -> (Result<f32, String>, Vec<f32>) {
    let cpu = crate::hardware::connect().and_then(|mut m| m.cpu().ok_or_else(|| "read failed".to_string()));
    (cpu, crate::gpu::gpu_temps())
}

/// Whether `start` would find a temperature now.
pub fn can_start() -> bool {
    crate::hardware::connect().ok().and_then(|mut m| m.cpu()).is_some_and(|t| CPU_PLAUSIBLE.contains(&t))
}

/// Starts fan control. `None` (and fans left alone) without a CPU temperature: driving fans
/// from the GPU alone could leave a hot CPU on a slow fan.
pub fn start(stop: Arc<AtomicBool>, curves: &Curves, pump_control: bool) -> Option<Arc<FanShared>> {
    let mut machine = match crate::hardware::connect() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("note: fan control off — no CPU temperature ({e})");
            return None;
        }
    };
    let Some(first_cpu) = machine.cpu().filter(|t| CPU_PLAUSIBLE.contains(t)) else {
        eprintln!("note: fan control off — the CPU temperature could not be read");
        return None;
    };
    let first_gpu = gpu_now().unwrap_or(f32::MIN);
    let shared = Arc::new(FanShared {
        level_bits: AtomicU32::new(0),
        rpms: Mutex::new(BTreeMap::new()),
        status: Mutex::new(FanStatus::default()),
        curves: Mutex::new(curves.sanitized()),
        restore_bios: AtomicBool::new(false),
        thread: Mutex::new(None),
    });
    let level = shared.curves().demand(first_cpu, (first_gpu > f32::MIN).then_some(first_gpu));
    shared.set_level(level);
    println!("Fan control on: CPU {first_cpu:.1}°C, GPU {first_gpu:.0}°C → {level:.0}%");

    let s = shared.clone();
    let handle = std::thread::Builder::new()
        .name("fan control".into())
        .spawn(move || {
            let m = &mut *machine;
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| control(&s, &stop, m, pump_control, first_cpu, first_gpu, level)));
            if run.is_err() {
                // A bug, not a sensor: nothing follows the temperatures any more, so nothing may
                // stay at a slow speed. Hub fans to full, the header back to the BIOS's own curve.
                eprintln!("[fans] fan control stopped unexpectedly: fans to 100%, the AIO_PUMP header back to the BIOS");
                s.set_level(100.0);
                s.status.lock().unwrap_or_else(|e| e.into_inner()).level_pct = 100.0;
                // On a thread of its own, here and below: the fans never wait for a slow drive.
                std::thread::spawn(|| crate::trouble::note(Problem::FansStopped, Detail::None));
            }
            // Without this the service gives it back by itself a few seconds later.
            if pump_control && (run.is_err() || s.restore_bios.load(Ordering::SeqCst)) {
                machine.pump_release();
            }
        })
        .expect("spawn fan thread");
    *shared.thread.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
    Some(shared)
}

/// The hottest GPU right now, if any can be read.
fn gpu_now() -> Option<f32> {
    crate::gpu::gpu_temps().into_iter().filter(|g| GPU_PLAUSIBLE.contains(g)).reduce(f32::max)
}

/// The fan thread's loop: once a second until `stop`.
fn control(
    s: &FanShared,
    stop: &AtomicBool,
    machine: &mut dyn Machine,
    pump_control: bool,
    first_cpu: f32,
    first_gpu: f32,
    mut level: f32,
) {
    let (mut cpu_t, mut gpu_t) = (first_cpu, first_gpu);
    let (mut cpu_fails, mut gpu_fails) = (0u32, 0u32);
    let mut failsafe: Option<&str> = None;
    let mut last = Instant::now();
    let mut last_print = Instant::now();
    let mut pump_level = s.curves().pump_demand(first_cpu);
    // Whether the service steers the pump for us, and what it last said against it.
    let (mut pump, mut pump_why) = (false, String::new());
    loop {
        std::thread::park_timeout(Duration::from_secs(1));
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        match machine.cpu().filter(|t| CPU_PLAUSIBLE.contains(t)) {
            Some(t) => {
                cpu_fails = 0;
                cpu_t = smooth(cpu_t, t, dt);
            }
            None => cpu_fails += 1,
        }
        match gpu_now() {
            Some(g) => {
                gpu_fails = 0;
                gpu_t = if gpu_t > f32::MIN { smooth(gpu_t, g, dt) } else { g };
            }
            // A GPU that was there and stopped answering: its last reading must not be trusted.
            None if gpu_t > f32::MIN => gpu_fails += 1,
            None => {}
        }
        let blind = if cpu_fails >= MAX_SENSOR_FAILURES {
            Some("CPU")
        } else if gpu_fails >= MAX_GPU_FAILURES {
            Some("GPU")
        } else {
            None
        };
        if blind != failsafe {
            match blind {
                Some(what) => {
                    eprintln!("[fans] the {what} temperature can't be read: fans to 100% until it can");
                    std::thread::spawn(|| crate::trouble::note(Problem::Blind, Detail::None));
                }
                None => println!("[fans] temperatures are readable again: back to the curves"),
            }
            failsafe = blind;
        }
        let curves = s.curves();
        let target = if blind.is_some() { 100.0 } else { curves.demand(cpu_t, (gpu_t > f32::MIN).then_some(gpu_t)) };
        level = if target > level { (level + RAMP_UP * dt).min(target) } else { (level - RAMP_DOWN * dt).max(target) };
        s.set_level(level);
        if pump_control {
            let target = if cpu_fails >= MAX_SENSOR_FAILURES { 100.0 } else { curves.pump_demand(cpu_t) };
            pump_level = if target > pump_level { (pump_level + RAMP_UP * 2.0 * dt).min(target) } else { (pump_level - RAMP_DOWN * dt).max(target) };
            let why = machine.pump(pump_level).err().unwrap_or_default();
            if why != pump_why {
                match why.as_str() {
                    "" => println!("AIO fan control on: {pump_level:.0}%"),
                    w => eprintln!("note: AIO fan control unavailable ({w}); the BIOS keeps it"),
                }
            }
            (pump, pump_why) = (why.is_empty(), why);
        }
        let rpms: Vec<(String, u32)> = s.rpms.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, v)| (k.clone(), *v)).collect();
        if last_print.elapsed() >= *LOG_EVERY.lock().unwrap_or_else(|e| e.into_inner()) {
            let list: Vec<String> = rpms.iter().map(|(k, v)| format!("{k} {v} rpm")).collect();
            let pump_note = if pump { format!(", AIO fans {pump_level:.0}%") } else { String::new() };
            println!("[fans] CPU {cpu_t:.1}°C GPU {gpu_t:.0}°C → {level:.0}% (target {target:.0}%){pump_note} {}", list.join(", "));
            last_print = Instant::now();
        }
        *s.status.lock().unwrap_or_else(|e| e.into_inner()) = FanStatus {
            cpu_c: cpu_t,
            gpu_c: (gpu_t > f32::MIN).then_some(gpu_t),
            level_pct: level,
            pump_pct: pump.then_some(pump_level),
            rpms,
        };
    }
}
