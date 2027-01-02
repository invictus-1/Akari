//! One worker for each device, shared by the command line and the helper beside the clock.
//!
//! A worker parks between frames (no polling), wakes for its next frame, a keepalive, a settings
//! change or a stop, and sends a frame only when some light would visibly change. Settings apply
//! live: no device restarts.

use crate::effects::{Clock, Effect, Kind};
use crate::fan::{self, FanShared};
use crate::lights::{self, Color, Light, Zone, known};
use crate::words::key;
use anyhow::Result;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

/// A device that refuses this many pictures in a row counts as unplugged.
const LOST_AFTER: u32 = if cfg!(test) { 3 } else { 30 };
/// How long between two tries while a device refuses.
const TRY_AGAIN: Duration = Duration::from_millis(100);

/// What the devices show and how often they may update. Changes apply live via `Engine::apply`.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// What every device shows, unless it has a look of its own.
    pub effect: Effect,
    /// Devices with a look of their own, by name.
    pub overrides: BTreeMap<String, Effect>,
    /// The temperature effect's range and source.
    pub thermal: Thermal,
    /// Frame cap for USB devices while animating.
    pub fps: f32,
    /// Pacing threshold: a frame is sent only when some LED would change by at least this much (0–255).
    pub step: u8,
    /// How many lights are on each part of a device, by name, where the person has said so.
    pub zones: BTreeMap<String, Vec<usize>>,
}

/// What the temperature effect follows: the first color at `low` °C, the second at `high` °C.
#[derive(Clone, Debug, PartialEq)]
pub struct Thermal {
    pub low: f32,
    pub high: f32,
    pub source: HeatSource,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HeatSource {
    Cpu,
    Gpu,
    Hottest,
}

/// How often the temperature effect reads the temperature.
const HEAT_READ: Duration = Duration::from_secs(1);
/// How often the heat value steps while it is moving, and how fast it follows (seconds).
const HEAT_TICK: Duration = Duration::from_millis(33);
const HEAT_TAU: f32 = 3.0;

struct Shared {
    settings: Mutex<Settings>,
    /// Effect time, shared by every device so they stay in step.
    clock: Mutex<Clock>,
    version: AtomicU64,
    stop: AtomicBool,
    /// How the engine is stopping (a StopMode as u8).
    stop_mode: std::sync::atomic::AtomicU8,
    initializing: AtomicBool,
    threads: Mutex<Vec<Thread>>,
    fine_timer: Mutex<bool>,
    /// The parts of each device whose size can be set, by the device's name.
    zones: Mutex<BTreeMap<String, Vec<Zone>>>,
    /// Counts up each time the heat value (see `effects::heat`) has moved.
    heat_version: AtomicU64,
    /// Devices whose worker is (still) running.
    live: AtomicUsize,
    /// A device stopped answering.
    lost: AtomicBool,
    /// A device couldn't be started (often: not awake yet right after a resume).
    init_failed: AtomicBool,
    /// Why, by the device's name.
    troubles: Mutex<BTreeMap<String, String>>,
    /// The devices that have fans on them.
    fans_on: Mutex<Vec<String>>,
    /// An earlier run may have left fans at a speed of ours: without fan control now, they go back first.
    give_back: bool,
    /// Some device's fans couldn't be handed back.
    fans_kept: AtomicBool,
}

/// What `troubles` says about a device that went silent later on.
pub const STOPPED: &str = key("It stopped answering. Plug it in again, or choose Restart devices beside the clock.");

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn wake_all(&self) {
        for t in held(&self.threads).iter() {
            t.unpark();
        }
    }

    /// Sleeps round up to the 15.6 ms system tick. Ask for 1 ms while devices start and while
    /// something moves. On Windows 11 this applies to this program only. Decided under the timer's
    /// lock, so two callers can't apply stale answers.
    fn refresh_fine_timer(&self) {
        let mut cur = held(&self.fine_timer);
        let moving = || {
            let s = held(&self.settings);
            self.live.load(Ordering::SeqCst) > 0 && (s.effect.timed() || s.overrides.values().any(|e| e.timed()))
        };
        let on = !self.stop.load(Ordering::SeqCst) && (self.initializing.load(Ordering::SeqCst) || moving());
        if *cur != on {
            unsafe {
                if on {
                    windows_sys::Win32::Media::timeBeginPeriod(1);
                } else {
                    windows_sys::Win32::Media::timeEndPeriod(1);
                }
            }
            *cur = on;
        }
    }
}

/// What devices are left showing when the engine stops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StopMode {
    /// Restart or update: lights keep their color and fans hold their speed, so nothing flickers or ramps in between.
    Leave = 0,
    /// Exit or uninstall: each device gets its own lighting back, where it has a way to do that, and
    /// fans go back to the motherboard header (`fans_on_exit: "motherboard"`).
    LeaveFansToBoard = 1,
    /// The PC is going to sleep: lights dark.
    Sleep = 2,
    /// Windows is shutting down: lights dark.
    PowerOff = 3,
    /// Like LeaveFansToBoard, but fans hold their speed.
    LeaveFans = 4,
    /// Fan control is switched on, off or over: lights keep their color, fans go back to the mainboard.
    HandFans = 5,
}

impl StopMode {
    /// Whether fans follow the mainboard after this. Nobody looks after them while the PC sleeps or
    /// after Windows has signed the person out, so then they do as well.
    fn hands_fans_back(self) -> bool {
        !matches!(self, StopMode::Leave | StopMode::LeaveFans)
    }
}

/// A device that is there, and how to start it.
pub struct Job {
    pub name: String,
    pub open: Box<dyn FnOnce() -> Result<Box<dyn Light>, String> + Send>,
}

pub struct Engine {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
    fan: Option<Arc<FanShared>>,
    fan_stop: Arc<AtomicBool>,
    devices: Vec<String>,
    unknown: Vec<String>,
    left: Vec<String>,
    started: Instant,
    cpu_start: f64,
    /// What was plugged in at the start.
    present: Vec<known::Found>,
}

/// What is plugged in: the devices we drive and the names of those we only recognise.
pub fn look() -> Result<(hidapi::HidApi, Vec<known::Found>, Vec<String>)> {
    let api = hidapi::HidApi::new()?;
    let (found, unknown) = known::sort(&known::look(&api));
    Ok((api, found, unknown))
}

/// Whether the app Akari grew out of is running. Two programs on the same lights and fans must not be.
pub fn old_app_runs() -> bool {
    let class: Vec<u16> = "RGBLightingSystemTray\0".encode_utf16().collect();
    !unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(class.as_ptr(), std::ptr::null()) }.is_null()
}

/// The devices to open, and the names of those that are left alone.
fn choose<'a>(present: &'a [known::Found], filter: Option<&str>, leave: &[String]) -> (Vec<&'a known::Found>, Vec<String>) {
    let (left, mine): (Vec<_>, Vec<_>) = present.iter().partition(|f| leave.contains(&f.name));
    (mine.into_iter().filter(|f| filter.is_none_or(|w| f.name.to_lowercase().contains(w))).collect(), left.into_iter().map(|f| f.name.clone()).collect())
}

/// How to start a real device. This is the only place where one is opened.
fn real(found: &known::Found) -> Job {
    let f = found.clone();
    let open = move || {
        let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
        let line = lights::Line::open(&api, &f.seen)?;
        let about = line.about();
        known::open(&f, Box::new(line), &about)
    };
    Job { name: found.name.clone(), open: Box::new(open) }
}

impl Engine {
    /// Finds the devices and starts a worker for each, and fan control when `fans` is given and the
    /// processor's temperature can be read. `filter` keeps only devices whose name contains it;
    /// those in `leave` are never opened. `give_back`: fans may still be at a speed of ours, so hand
    /// them to the mainboard if fan control doesn't start.
    pub fn start(settings: Settings, filter: Option<&str>, leave: &[String], fans: Option<&fan::Curves>, pump_control: bool, give_back: bool) -> Result<Self> {
        if old_app_runs() {
            anyhow::bail!("RGB Lighting System is still running. Exit it beside the clock first.");
        }
        let (_, present, unknown) = look()?;
        let (mine, left) = choose(&present, filter, leave);
        let jobs = mine.into_iter().map(real).collect();
        let fan_stop = Arc::new(AtomicBool::new(false));
        let fan = fans.and_then(|c| fan::start(fan_stop.clone(), c, pump_control));
        let mut me = Self::run(settings, jobs, fan, give_back)?;
        (me.fan_stop, me.present, me.unknown, me.left) = (fan_stop, present, unknown, left);
        Ok(me)
    }

    /// The same with these devices, whatever they are.
    pub fn with(settings: Settings, jobs: Vec<Job>, fan: Option<Arc<FanShared>>) -> Result<Self> {
        Self::run(settings, jobs, fan, false)
    }

    fn run(settings: Settings, jobs: Vec<Job>, fan: Option<Arc<FanShared>>, give_back: bool) -> Result<Self> {
        let shared = Arc::new(Shared {
            clock: Mutex::new(Clock::new(settings.effect.speed)),
            settings: Mutex::new(settings),
            version: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            stop_mode: std::sync::atomic::AtomicU8::new(StopMode::Leave as u8),
            initializing: AtomicBool::new(true),
            threads: Mutex::new(vec![]),
            fine_timer: Mutex::new(false),
            zones: Mutex::new(BTreeMap::new()),
            heat_version: AtomicU64::new(0),
            live: AtomicUsize::new(jobs.len()),
            lost: AtomicBool::new(false),
            init_failed: AtomicBool::new(false),
            troubles: Mutex::default(),
            fans_on: Mutex::default(),
            give_back,
            fans_kept: AtomicBool::new(false),
        });
        shared.refresh_fine_timer();
        let (started, cpu_start) = (Instant::now(), process_cpu_seconds());
        let devices: Vec<String> = jobs.iter().map(|j| j.name.clone()).collect();
        let starting = Arc::new(AtomicUsize::new(jobs.len()));
        let mut workers = vec![];
        for job in jobs {
            let (s, n, f) = (shared.clone(), starting.clone(), fan.clone());
            workers.push(std::thread::Builder::new().name(job.name.clone()).spawn(move || {
                let name = job.name.clone();
                // One broken driver must not take the others, or the fans, with it.
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| worker(job, &s, &n, f.as_deref()))).is_err() {
                    eprintln!("[{name}] stopped by a fault of ours");
                    // Nobody looks after it or its fans now, so it needs a fresh start.
                    held(&s.troubles).insert(name, STOPPED.into());
                    s.lost.store(true, Ordering::SeqCst);
                }
                s.live.fetch_sub(1, Ordering::SeqCst);
                s.refresh_fine_timer();
            })?);
        }
        if workers.is_empty() {
            shared.initializing.store(false, Ordering::SeqCst);
            shared.refresh_fine_timer();
        }
        let (s, f) = (shared.clone(), fan.clone());
        workers.push(std::thread::Builder::new().name("heat".into()).spawn(move || heat_thread(s, f))?);
        Ok(Self { shared, workers, fan, fan_stop: Arc::default(), devices, unknown: vec![], left: vec![], started, cpu_start, present: vec![] })
    }

    /// A device has refused everything for a while (unplugged, or its hub went away). The worker
    /// keeps trying, but a replugged device needs a fresh start to be opened again.
    pub fn lost_device(&self) -> bool {
        self.shared.lost.load(Ordering::SeqCst)
    }

    /// The devices that couldn't be started, and why.
    pub fn troubles(&self) -> BTreeMap<String, String> {
        held(&self.shared.troubles).clone()
    }

    /// The devices that have fans we can steer.
    pub fn fans_on(&self) -> Vec<String> {
        held(&self.shared.fans_on).clone()
    }

    /// The devices whose driver nobody has tried on a real one yet.
    pub fn untried(&self) -> Vec<&str> {
        self.present.iter().filter(|f| !f.driver.tried()).map(|f| f.name.as_str()).collect()
    }

    /// A device couldn't be started.
    pub fn init_failed(&self) -> bool {
        self.shared.init_failed.load(Ordering::SeqCst)
    }

    /// Whether other devices of ours are plugged in now than at the start.
    pub fn usb_changed(&self) -> bool {
        look().is_ok_and(|(_, now, _)| now != self.present)
    }

    pub fn settings(&self) -> Settings {
        held(&self.shared.settings).clone()
    }

    /// Applies new settings to every device at once. Unchanged settings do nothing.
    pub fn apply(&self, settings: Settings) {
        {
            let mut current = held(&self.shared.settings);
            if *current == settings {
                return;
            }
            held(&self.shared.clock).set_speed(settings.effect.speed);
            *current = settings;
        }
        self.shared.version.fetch_add(1, Ordering::SeqCst);
        self.shared.refresh_fine_timer();
        self.shared.wake_all();
    }

    pub fn fan(&self) -> Option<&Arc<FanShared>> {
        self.fan.as_ref()
    }

    pub fn devices(&self) -> &[String] {
        &self.devices
    }

    /// Devices of makers we know that we can't drive yet.
    pub fn unknown(&self) -> &[String] {
        &self.unknown
    }

    /// Devices that are there and left alone.
    pub fn left(&self) -> &[String] {
        &self.left
    }

    /// The parts of each device whose size can be set.
    pub fn zones(&self) -> BTreeMap<String, Vec<Zone>> {
        held(&self.shared.zones).clone()
    }

    /// Stops every worker, then fan control. What the devices are left showing depends on `mode`.
    /// Returns (CPU seconds, wall seconds) used since start, and whether every fan is the mainboard's now.
    pub fn stop(self, mode: StopMode) -> (f64, f64, bool) {
        self.shared.stop_mode.store(mode as u8, Ordering::SeqCst);
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.wake_all();
        for w in self.workers {
            let _ = w.join();
        }
        self.fan_stop.store(true, Ordering::SeqCst);
        // Restarts and updates keep the pump at its speed; exit, sleep and shutdown give it back.
        if let Some(f) = &self.fan {
            f.finish(mode.hands_fans_back());
        }
        self.shared.refresh_fine_timer();
        let asked = if self.fan.is_some() { mode.hands_fans_back() } else { self.shared.give_back };
        let failed = self.shared.fans_kept.load(Ordering::SeqCst) || self.shared.init_failed.load(Ordering::SeqCst);
        (process_cpu_seconds() - self.cpu_start, self.started.elapsed().as_secs_f64(), asked && !failed)
    }
}

/// The largest difference any light shows between two pictures.
fn change(a: &[Color], b: &[Color]) -> u8 {
    if a.len() != b.len() {
        return u8::MAX;
    }
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |i| a[i].abs_diff(b[i]))).max().unwrap_or(0)
}

/// Starts one device and shows the effect on it until told to stop.
fn worker(job: Job, shared: &Shared, starting: &AtomicUsize, fan: Option<&FanShared>) {
    // Counts this worker as started however that goes, so the fine timer is given back.
    struct Started<'a>(&'a Shared, &'a AtomicUsize);
    impl Drop for Started<'_> {
        fn drop(&mut self) {
            if self.1.fetch_sub(1, Ordering::SeqCst) == 1 {
                self.0.initializing.store(false, Ordering::SeqCst);
                self.0.refresh_fine_timer();
            }
        }
    }
    let started = Started(shared, starting);
    held(&shared.threads).push(std::thread::current());
    let name = job.name;
    let t = Instant::now();
    let mut light = match (job.open)() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[{name}] couldn't be started: {e}");
            held(&shared.troubles).insert(name, e);
            // Last: whoever sees this looks for the reason at once.
            shared.init_failed.store(true, Ordering::SeqCst);
            return;
        }
    };
    println!("[{name}] ready in {:?}", t.elapsed());
    drop(started);
    let hand_back = |light: &mut Box<dyn Light>| {
        if let Err(e) = light.fans_to_board() {
            eprintln!("[{name}] fans not handed back: {e}");
            shared.fans_kept.store(true, Ordering::SeqCst);
        }
    };
    if light.has_fans() {
        held(&shared.fans_on).push(name.clone());
        if fan.is_none() && shared.give_back {
            println!("[{name}] no fan control: its fans follow the mainboard");
            hand_back(&mut light);
        }
    }

    let (mut effect, mut spots) = (held(&shared.settings).effect.clone(), light.spots());
    let again = light.again();
    let (mut version, mut period, mut step) = (u64::MAX, again, 1u8);
    // A device with a look of its own keeps its own effect time, at that look's speed.
    let mut own_clock: Option<Clock> = None;
    let mut heat_seen = u64::MAX;
    let (mut shown, mut shown_at): (Option<Vec<Color>>, Instant) = (None, Instant::now());
    let (mut next, mut refused) = (Instant::now(), 0u32);
    while !shared.stop.load(Ordering::SeqCst) {
        let v = shared.version.load(Ordering::SeqCst);
        if v != version {
            let s = held(&shared.settings).clone();
            let own = s.overrides.get(&name);
            own_clock = own.map(|e| {
                let mut c = own_clock.take().unwrap_or_else(|| Clock::new(e.speed));
                c.set_speed(e.speed);
                c
            });
            effect = own.unwrap_or(&s.effect).clone();
            period = if effect.timed() { Duration::from_secs_f32(1.0 / s.fps.clamp(1.0, 240.0)) } else { again };
            step = s.step.max(1);
            if let Some(counts) = s.zones.get(&name) {
                lights::set_counts(&mut *light, counts);
            }
            held(&shared.zones).insert(name.clone(), light.zones().to_vec());
            spots = light.spots();
            (shown, version, next) = (None, v, Instant::now());
        }
        // The temperature effect is due when the heat value has moved.
        let heat = shared.heat_version.load(Ordering::SeqCst);
        if effect.kind == Kind::Thermal && heat != heat_seen {
            next = Instant::now();
        }
        heat_seen = heat;
        let now = Instant::now();
        // Fans are looked after in between, at least once a second.
        if let Some(f) = fan
            && let Err(e) = light.fans(f.level() * 100.0)
        {
            eprintln!("[{name}] fan speed not taken: {e}");
        }
        if now < next {
            let nap = next - now;
            std::thread::park_timeout(if fan.is_some() { nap.min(Duration::from_secs(1)) } else { nap });
            continue;
        }
        next = (next + period).max(now);
        let t = own_clock.as_ref().map_or_else(|| held(&shared.clock).now(), |c| c.now());
        let picture: Vec<Color> = spots.iter().map(|&(u, v)| effect.sample(u, v, t)).collect();
        let due = shown_at.elapsed() >= again || shown.as_ref().is_none_or(|s| change(s, &picture) >= step);
        if !due {
            continue;
        }
        if !light.ready() {
            next = now + Duration::from_millis(5);
            continue;
        }
        match light.show(&picture) {
            Ok(()) => {
                if refused > 0 {
                    println!("[{name}] answers again after {refused} tries");
                    held(&shared.troubles).remove(&name);
                }
                (shown, shown_at, refused) = (Some(picture), Instant::now(), 0);
            }
            Err(e) => {
                refused += 1;
                if refused == 1 {
                    eprintln!("[{name}] didn't take the picture: {e}");
                }
                if refused == LOST_AFTER {
                    held(&shared.troubles).insert(name.clone(), STOPPED.into());
                    shared.lost.store(true, Ordering::SeqCst);
                }
                (shown, next) = (None, Instant::now() + TRY_AGAIN * refused.min(50));
            }
        }
    }
    let mode = shared.stop_mode.load(Ordering::SeqCst);
    // First of all: Windows may not wait for the rest.
    if fan.is_some() && light.has_fans() && mode != StopMode::Leave as u8 && mode != StopMode::LeaveFans as u8 {
        hand_back(&mut light);
    }
    if mode == StopMode::Sleep as u8 || mode == StopMode::PowerOff as u8 {
        let _ = light.show(&vec![[0; 3]; spots.len()]);
    }
    if (mode == StopMode::LeaveFansToBoard as u8 || mode == StopMode::LeaveFans as u8) && let Err(e) = light.release() {
        eprintln!("[{name}] its own lighting didn't come back: {e}");
    }
}

/// Feeds the temperature effect. While some device shows it: reads the chosen temperature once a
/// second, eases the heat value (0 at the cool end of the range, 1 at the hot end) toward it and
/// wakes the workers each time it has moved. Otherwise it sleeps until the settings change.
fn heat_thread(shared: Arc<Shared>, fan: Option<Arc<FanShared>>) {
    shared.threads.lock().unwrap_or_else(|e| e.into_inner()).push(std::thread::current());
    // Without fan control running, this thread reads the temperatures itself.
    let mut cpu: Option<Box<dyn crate::hardware::Machine>> = None;
    let mut cpu_tried: Option<Instant> = None;
    let mut read_at: Option<Instant> = None;
    // The temperature in use: it follows a reading only once that is a degree away, so sensor
    // jitter doesn't keep the lights (and this thread) busy.
    let mut held: Option<f32> = None;
    let (mut eased, mut told): (Option<f32>, Option<f32>) = (None, None);
    let mut last = Instant::now();
    while !shared.stop.load(Ordering::SeqCst) {
        let range = {
            let s = shared.settings.lock().unwrap_or_else(|e| e.into_inner());
            let used = s.effect.kind == Kind::Thermal || s.overrides.values().any(|e| e.kind == Kind::Thermal);
            used.then(|| s.thermal.clone())
        };
        let Some(range) = range else {
            (read_at, held, eased) = (None, None, None);
            std::thread::park_timeout(Duration::from_secs(3600));
            continue;
        };
        if read_at.is_none_or(|t| t.elapsed() >= HEAT_READ) {
            read_at = Some(Instant::now());
            let (c, g) = match &fan {
                Some(f) => {
                    let st = f.status();
                    (Some(st.cpu_c).filter(|c| *c > 0.0), st.gpu_c)
                }
                None => {
                    if cpu.is_none() && cpu_tried.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                        cpu_tried = Some(Instant::now());
                        cpu = crate::hardware::connect().ok();
                    }
                    (cpu.as_mut().and_then(|c| c.cpu()).or_else(crate::zone::cpu), crate::gpu::gpu_temps().into_iter().reduce(f32::max))
                }
            };
            let reading = match range.source {
                HeatSource::Cpu => c.or(g),
                HeatSource::Gpu => g.or(c),
                HeatSource::Hottest => c.zip(g).map(|(c, g)| c.max(g)).or(c).or(g),
            };
            if let Some(r) = reading
                && held.is_none_or(|h| (r - h).abs() >= 1.0)
            {
                held = Some(r);
            }
        }
        // No temperature at all (not elevated, no NVIDIA GPU): the cool color.
        let target = held.map_or(0.0, |h| ((h - range.low) / (range.high - range.low).max(1.0)).clamp(0.0, 1.0));
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        let now = match eased {
            // The first value is shown as it is; later ones are eased toward.
            None => target,
            Some(e) => {
                let n = e + (target - e) * (1.0 - (-dt / HEAT_TAU).exp());
                if (target - n).abs() < 0.002 { target } else { n }
            }
        };
        eased = Some(now);
        if told.is_none_or(|t| (now - t).abs() >= 0.002 || (now == target && t != target)) {
            told = Some(now);
            crate::effects::set_heat(now);
            shared.heat_version.fetch_add(1, Ordering::SeqCst);
            shared.wake_all();
        }
        std::thread::park_timeout(if now == target { HEAT_READ } else { HEAT_TICK });
    }
}

/// Kernel + user CPU time this process has used so far.
pub fn process_cpu_seconds() -> f64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let z = || FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (z(), z(), z(), z());
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    let secs = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    secs(k) + secs(u)
}

#[cfg(test)]
#[path = "engine_test.rs"]
mod tests;
