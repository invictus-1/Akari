//! The background service: runs the engine with the saved settings and puts a menu in the tray.
//! No console, no polling: it waits on window messages (tray clicks, sleep/resume, shutdown, USB
//! devices coming and going) and a 10 s tick for the tooltip and a few cheap health checks.
//! Output goes to %LOCALAPPDATA%\Akari\akari.log.

use crate::config::{self, Config};
use crate::effects::{Kind, to_hex};
use crate::engine::{Engine, StopMode};
use crate::problem_list::Problem;
use crate::problems::{self, Detail};
use crate::sensors::Sensors;
use crate::words::{again, key, tr};
use crate::{board, count, fan, fill, trouble};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "AkariTray";
const WM_TRAY: u32 = WM_APP + 1;
const TIMER_RESUME: usize = 1;
const TIMER_TOOLTIP: usize = 2;
/// Fires once USB devices have stopped coming and going for a moment.
const TIMER_DEVICES: usize = 3;
/// A close request that arrived while the app was busy, tried again shortly after.
const TIMER_CLOSE: usize = 4;
/// WM_DEVICECHANGE: a device was added to or removed from the system.
const DBT_DEVNODES_CHANGED: usize = 7;
/// WM_CLOSE's wParam says why: 0 = back in seconds (update, install, restart), so devices hold;
/// CLOSE_EXIT = stopped until the next login (tray Exit, `akari-cli stop`), fans follow `fans_on_exit`;
/// CLOSE_UNINSTALL = going away, so every fan goes back to the motherboard.
const CLOSE_EXIT: usize = 1;
const CLOSE_UNINSTALL: usize = 2;
/// Automatic device restarts allowed per RESTART_WINDOW, so a device that misbehaves on every
/// start can't keep the others restarting forever.
const RESTART_BUDGET: usize = 6;
const RESTART_WINDOW: Duration = Duration::from_secs(600);
/// Posted by the pipe server: requests are waiting in IPC_QUEUE.
const WM_IPC: u32 = WM_APP + 2;

const ID_EFFECT: usize = 100; // + index into Kind::ALL
const ID_BRIGHTNESS: usize = 200; // + index into BRIGHTNESS
const ID_LIGHTS_OFF: usize = 300;
const ID_NIGHT: usize = 301;
const ID_PROFILE: usize = 600; // + index into the config's profiles
const ID_EDIT: usize = 400;
const ID_RELOAD: usize = 401;
const ID_RESTART: usize = 402;
const ID_LOG: usize = 403;
const ID_EXIT: usize = 499;
const ID_OPEN: usize = 500;

type IpcRequest = (serde_json::Value, std::sync::mpsc::Sender<serde_json::Value>);
/// Pipe requests travel to the UI thread (which owns the engine) through here.
static IPC_QUEUE: std::sync::Mutex<Option<std::sync::mpsc::Sender<IpcRequest>>> = std::sync::Mutex::new(None);
static HWND_VALUE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const BRIGHTNESS: [f32; 4] = [100.0, 75.0, 50.0, 25.0];

struct App {
    hwnd: HWND,
    icon: HICON,
    cfg: Config,
    engine: Option<Engine>,
    /// Inside the night schedule's hours right now (checked at every tick and settings change).
    night: bool,
    status: String,
    sensors: Option<Sensors>,
    /// Asleep, shutting down or exiting: nothing may start the engine by itself.
    halted: bool,
    /// The old app has the lights and fans; ours start when it has gone.
    waiting: bool,
    token: Token,
    /// Attempts to start the engine since the last resume.
    resume_tries: u32,
    /// Restarts made because a device stopped answering, since the USB devices last changed.
    lost_restarts: u32,
    /// One retry is allowed when a device fails to initialize after a start or a resume.
    retry_init: bool,
    /// When the engine was last restarted automatically (see RESTART_BUDGET).
    auto_restarts: Vec<Instant>,
    budget_warned: bool,
    /// Already noted since the devices last started.
    told: bool,
    ticks: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static CLOSE_CODE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static IPC_RX: RefCell<Option<std::sync::mpsc::Receiver<IpcRequest>>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into())).join("Akari")
}

/// Present after Exit from the tray: the setup leaves the service stopped until the next
/// login (the login task starts it with --logon, which clears this).
fn paused_marker() -> PathBuf {
    data_dir().join("paused")
}

/// There while fans may be at a speed of ours. Whoever starts next without fan control gives them
/// back, whatever became of this one.
fn fans_marker() -> PathBuf {
    data_dir().join("fans-held")
}

fn log_path() -> PathBuf {
    data_dir().join("akari.log")
}

const LOG_LIMIT: u64 = 1 << 20;

/// The open log file and the one before it. The older one is closed a rotation later, so a thread
/// in the middle of a write never has its handle pulled away.
static LOG_HANDLES: std::sync::Mutex<(usize, usize)> = std::sync::Mutex::new((0, 0));

/// Points stdout/stderr at the log file, so println! from anywhere lands there. Past 1 MB the file
/// becomes akari.old.log and a new one starts; called again while running to do just that.
fn redirect_output() {
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    let path = log_path();
    let _ = std::fs::create_dir_all(data_dir());
    let mut handles = LOG_HANDLES.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = std::fs::rename(&path, data_dir().join("akari.old.log"));
    }
    let w = wide(&path.to_string_lossy());
    // Shared for delete as well, so the file can be renamed away while this handle is open.
    let share = FILE_SHARE_READ | FILE_SHARE_DELETE;
    let h = unsafe { CreateFileW(w.as_ptr(), FILE_APPEND_DATA, share, std::ptr::null(), OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut()) };
    if h != INVALID_HANDLE_VALUE {
        unsafe {
            SetStdHandle(STD_OUTPUT_HANDLE, h);
            SetStdHandle(STD_ERROR_HANDLE, h);
            if handles.1 != 0 {
                CloseHandle(handles.1 as HANDLE);
            }
        }
        *handles = (h as usize, handles.0);
    }
}

/// The icon embedded in this .exe (resource 1), at the size the tray asks for.
fn load_icon(hinst: HINSTANCE) -> HICON {
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    let icon = unsafe { LoadImageW(hinst, 1 as _, IMAGE_ICON, w, h, LR_DEFAULTCOLOR) };
    if icon.is_null() { unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) } } else { icon as HICON }
}

fn tray_icon(hwnd: HWND, icon: HICON, op: NOTIFY_ICON_MESSAGE, tip: &str) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = icon;
        for (i, c) in tip.encode_utf16().take(127).enumerate() {
            nid.szTip[i] = c;
        }
        Shell_NotifyIconW(op, &nid);
    }
}

impl App {
    fn effect_label(&self) -> String {
        if self.cfg.lights_off {
            return tr("Lights off").into();
        }
        let s = self.cfg.settings();
        let mut label = tr(s.effect.kind.label()).to_string();
        if s.effect.kind == Kind::Static {
            label += &format!(" {}", to_hex(s.effect.color));
        }
        if let Some(p) = self.cfg.active_profile() {
            label = format!("{p} · {label}");
        }
        if self.night {
            label += &format!(" · {}", fill!("night {p}%", p = format!("{:.0}", self.cfg.night_brightness.clamp(0.0, 100.0))));
        }
        label
    }

    /// What the devices should show right now (see `Config::live_settings`), after a fresh look
    /// at the clock for the night schedule.
    fn live_settings(&mut self) -> crate::engine::Settings {
        let night = self.cfg.night_at(config::local_minute());
        if night != self.night {
            self.night = night;
            println!("Night schedule: {}", if night { "dimmed" } else { "back to normal" });
        }
        self.cfg.live_settings(night)
    }

    fn fan_line(&self) -> Option<String> {
        let f = self.engine.as_ref()?.fan()?.status();
        let gpu = f.gpu_c.map(|g| format!(" · GPU {g:.0}°C")).unwrap_or_default();
        Some(format!("CPU {:.0}°C{gpu} · {}", f.cpu_c, fill!("fans {p}%", p = format!("{:.0}", f.level_pct))))
    }

    fn refresh_tip(&self) {
        let mut tip = format!("Akari\n{}", self.effect_label());
        if let Some(f) = self.fan_line() {
            tip += &format!("\n{f}");
        } else if self.engine.is_none() {
            tip += &format!("\n{}", self.status_line());
        }
        tray_icon(self.hwnd, self.icon, NIM_MODIFY, &tip);
    }

    fn start_engine(&mut self) {
        if self.engine.is_some() {
            return;
        }
        // Two programs on the same lights only get in each other's way, and with fans it would be
        // worse than that.
        let old = crate::engine::old_app_runs();
        let other = !old && (somebody_else_is_here() || !self.token.take());
        self.waiting = old || other;
        if self.waiting {
            self.status = if old { "Not running: RGB Lighting System is still running. Exit it beside the clock first." } else { key("Not running: somebody else is using this PC now.") }.into();
            println!("{}", self.status);
            return self.refresh_tip();
        }
        self.told = false;
        let settings = self.live_settings();
        let curves = self.cfg.curves();
        match Engine::start(settings, None, &self.cfg.left_alone, self.cfg.fans.then_some(&curves), self.cfg.pump_control, fans_marker().exists()) {
            Ok(e) => {
                if e.fan().is_some() {
                    let _ = std::fs::write(fans_marker(), "");
                }
                println!("Started {} device(s): {}", e.devices().len(), e.devices().join("; "));
                self.status.clear();
                self.sensors = Some(Sensors::new());
                self.engine = Some(e);
            }
            Err(e) => {
                println!("Engine failed to start: {e}");
                trouble::note(Problem::NothingStarted, Detail::None);
                self.status = format!("Not running: {e}"); // key("Not running: {e}")
                self.token = Token::default();
            }
        }
        self.refresh_tip();
    }

    fn stop_engine(&mut self, mode: StopMode) {
        self.sensors = None;
        if let Some(e) = self.engine.take() {
            let (cpu, wall, fans_back) = e.stop(mode);
            if fans_back {
                let _ = std::fs::remove_file(fans_marker());
            }
            self.token = Token::default();
            println!("Stopped engine ({mode:?}); {cpu:.1} s CPU over {wall:.0} s");
        }
    }

    /// What the devices are doing, in a few words.
    fn status_line(&self) -> String {
        self.engine.as_ref().map_or_else(|| again(&self.status), |e| count!("{n} devices", e.devices().len()))
    }

    /// Stops and starts every device; lights and fans hold in between.
    fn restart_engine(&mut self) {
        self.stop_engine(StopMode::Leave);
        self.start_engine();
    }

    /// Restarts the devices for a reason the service found by itself, within RESTART_BUDGET.
    fn auto_restart(&mut self, why: &str) {
        self.auto_restarts.retain(|t| t.elapsed() < RESTART_WINDOW);
        if self.auto_restarts.len() >= RESTART_BUDGET {
            if !self.budget_warned {
                self.budget_warned = true;
                trouble::note(Problem::TooMany, Detail::None);
                println!("{why}, but the devices were restarted {RESTART_BUDGET} times in the last 10 minutes: leaving them as they are (Restart devices in the tray menu tries again)");
            }
            return;
        }
        self.budget_warned = false;
        self.auto_restarts.push(Instant::now());
        println!("{why}: restarting devices");
        self.restart_engine();
    }

    /// The 10 s tick: tooltip, log size, and devices that need another start.
    fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks % 6 == 0 && std::fs::metadata(log_path()).is_ok_and(|m| m.len() > LOG_LIMIT) {
            redirect_output();
        }
        // The old app doesn't notice Akari when it starts second, so Akari makes way, whoever came first.
        if !self.halted {
            let old = crate::engine::old_app_runs();
            if old && self.engine.is_some() {
                println!("RGB Lighting System was started: leaving lights and fans to it");
                self.stop_engine(StopMode::Leave);
                self.start_engine();
            } else if self.engine.is_some() && somebody_else_is_here() {
                println!("Somebody else has signed in: leaving lights and fans to them");
                self.stop_engine(StopMode::LeaveFansToBoard);
                self.start_engine();
            } else if self.waiting && !old && !somebody_else_is_here() {
                println!("Lights and fans are free again");
                self.start_engine();
            }
        }
        // The temperature service can be there later than the lights: at the PC's start, or when it was
        // only just installed.
        if !self.halted && self.ticks % 3 == 0 && self.cfg.fans && self.engine.as_ref().is_some_and(|e| e.fan().is_none()) && fan::can_start() {
            self.auto_restart("The temperature can be read now");
        }
        if !self.halted {
            let (lost, init_failed) = self.engine.as_ref().map_or((false, false), |e| (e.lost_device(), e.init_failed()));
            if lost && self.lost_restarts < 3 {
                self.lost_restarts += 1;
                self.auto_restart("A device stopped answering");
            } else if init_failed && self.retry_init {
                self.retry_init = false;
                self.auto_restart("A device failed to initialize");
            } else if (lost || init_failed) && !self.told {
                self.told = true;
                trouble::note(if lost { Problem::DeviceLost } else { Problem::DeviceStart }, Detail::None);
            }
            // The night schedule's hours begin or end.
            if self.cfg.night_at(config::local_minute()) != self.night {
                let s = self.live_settings();
                if let Some(e) = &self.engine {
                    e.apply(s);
                }
            }
        }
        self.refresh_tip();
    }

    /// USB devices were added or removed (debounced). Restart when it concerns a device Akari
    /// drives: a replugged device has to be opened again, a new one picked up, a pulled one dropped.
    fn devices_changed(&mut self) {
        if self.halted {
            return;
        }
        let Some(e) = &self.engine else {
            println!("Devices changed while nothing was running: trying to start");
            return self.start_engine();
        };
        if e.usb_changed() {
            self.lost_restarts = 0;
            self.retry_init = true;
            self.auto_restart("USB devices changed");
        } else if e.lost_device() && self.lost_restarts < 3 {
            self.lost_restarts += 1;
            self.auto_restart("A device stopped answering");
        }
    }

    /// After a resume: start the engine. Returns how long to wait before another try, when the
    /// devices weren't ready yet.
    fn resume(&mut self) -> Option<u32> {
        if self.resume_tries == 0 {
            println!("Resumed: restarting devices");
        }
        self.halted = false;
        self.lost_restarts = 0;
        self.retry_init = true;
        self.resume_tries += 1;
        self.start_engine();
        (self.engine.is_none() && self.resume_tries < 8).then_some(5000)
    }

    /// Puts a changed config into effect: switching fan or AIO control restarts the engine (the
    /// fan thread is set up at start), everything else applies live.
    fn adopt(&mut self, mut cfg: Config) {
        let curves = cfg.curves();
        cfg.fan_curve_cpu = curves.cpu.iter().map(|&(t, p)| [t, p]).collect();
        cfg.fan_curve_gpu = curves.gpu.iter().map(|&(t, p)| [t, p]).collect();
        cfg.pump_curve = curves.pump.iter().map(|&(t, p)| [t, p]).collect();
        let fan_setup_changed = (cfg.fans, cfg.pump_control) != (self.cfg.fans, self.cfg.pump_control);
        let others = cfg.left_alone != self.cfg.left_alone;
        self.cfg = cfg;
        self.cfg.speak();
        if others {
            // A device that is left alone from now on gets its own lighting back, and its fans go to
            // the mainboard. The others have them again in a moment.
            let _ = config::save(&self.cfg);
            self.stop_engine(StopMode::LeaveFansToBoard);
            self.start_engine();
        } else if fan_setup_changed {
            let _ = config::save(&self.cfg);
            self.stop_engine(StopMode::HandFans);
            self.start_engine();
        } else {
            if let Some(f) = self.engine.as_ref().and_then(|e| e.fan()) {
                f.set_curves(&curves);
            }
            self.apply();
        }
    }

    /// Saves the config and pushes the effect to the devices without restarting them.
    fn apply(&mut self) {
        let _ = config::save(&self.cfg);
        let s = self.live_settings();
        if let Some(e) = &self.engine {
            e.apply(s);
        }
        self.refresh_tip();
    }

    fn build_menu(&self) -> HMENU {
        unsafe {
            let m = CreatePopupMenu();
            let add = |menu: HMENU, flags: u32, id: usize, text: &str| {
                let w = wide(text);
                AppendMenuW(menu, flags, id, w.as_ptr());
            };
            let status = self.fan_line().unwrap_or_else(|| self.status_line());
            add(m, MF_STRING | MF_DEFAULT, ID_OPEN, tr("Open Akari"));
            add(m, MF_STRING | MF_GRAYED, 0, &status);
            add(m, MF_SEPARATOR, 0, "");
            let current = self.cfg.settings().effect;
            for (i, k) in Kind::ALL.iter().enumerate() {
                let mut label = tr(k.label()).to_string();
                if *k == Kind::Static {
                    label += &format!(" ({})", to_hex(current.color));
                }
                let checked = !self.cfg.lights_off && current.kind == *k;
                add(m, MF_STRING | if checked { MF_CHECKED } else { 0 }, ID_EFFECT + i, &label);
            }
            let sub = CreatePopupMenu();
            for (i, b) in BRIGHTNESS.iter().enumerate() {
                let checked = (current.brightness * 100.0 - b).abs() < 0.5;
                add(sub, MF_STRING | if checked { MF_CHECKED } else { 0 }, ID_BRIGHTNESS + i, &format!("{b:.0}%"));
            }
            add(m, MF_POPUP, sub as usize, tr("Brightness"));
            let profiles = CreatePopupMenu();
            let active = self.cfg.active_profile();
            if self.cfg.profiles.is_empty() {
                add(profiles, MF_STRING | MF_GRAYED, 0, tr("None saved yet (save one in the app)"));
            }
            for (i, p) in self.cfg.profiles.iter().enumerate() {
                let checked = !self.cfg.lights_off && active == Some(p.name.as_str());
                // "&" would underline the next letter in a menu.
                add(profiles, MF_STRING | if checked { MF_CHECKED } else { 0 }, ID_PROFILE + i, &p.name.replace('&', "&&"));
            }
            add(m, MF_POPUP, profiles as usize, tr("Profiles"));
            add(m, MF_SEPARATOR, 0, "");
            add(m, MF_STRING | if self.cfg.lights_off { MF_CHECKED } else { 0 }, ID_LIGHTS_OFF, tr("Lights off"));
            let night = fill!("Night schedule ({from}–{to}, {p}%)", from = self.cfg.night_from, to = self.cfg.night_to, p = format!("{:.0}", self.cfg.night_brightness.clamp(0.0, 100.0)));
            add(m, MF_STRING | if self.cfg.night { MF_CHECKED } else { 0 }, ID_NIGHT, &night);
            add(m, MF_SEPARATOR, 0, "");
            let devs = CreatePopupMenu();
            let names = self.engine.as_ref().map(|e| e.devices().to_vec()).unwrap_or_default();
            if names.is_empty() {
                add(devs, MF_STRING | MF_GRAYED, 0, tr("None running"));
            }
            for d in &names {
                add(devs, MF_STRING | MF_GRAYED, 0, d);
            }
            add(m, MF_POPUP, devs as usize, &fill!("Devices ({n})", n = names.len()));
            let sens = CreatePopupMenu();
            let readings = self.sensors.as_ref().map(|s| s.read(self.engine.as_ref().and_then(|e| e.fan()).map(|f| &**f))).unwrap_or_default();
            if readings.is_empty() {
                add(sens, MF_STRING | MF_GRAYED, 0, tr("No sensors"));
            }
            let mut group = String::new();
            for r in &readings {
                if r.group != group {
                    if !group.is_empty() {
                        add(sens, MF_SEPARATOR, 0, "");
                    }
                    group = r.group.clone();
                    add(sens, MF_STRING | MF_GRAYED, 0, &again(&group));
                }
                let v = if r.unit == "rpm" || r.unit == "%" { format!("{:.0}", r.value) } else { format!("{:.1}", r.value) };
                add(sens, MF_STRING, 0, &format!("    {}\t{v} {}", again(&r.label), r.unit));
            }
            add(m, MF_POPUP, sens as usize, tr("Sensors"));
            add(m, MF_STRING, ID_EDIT, tr("Edit settings…"));
            add(m, MF_STRING, ID_RELOAD, tr("Reload settings"));
            add(m, MF_STRING, ID_RESTART, tr("Restart devices"));
            add(m, MF_STRING, ID_LOG, tr("Open log"));
            add(m, MF_SEPARATOR, 0, "");
            add(m, MF_STRING, ID_EXIT, tr("Exit"));
            m
        }
    }

    fn state_json(&self) -> serde_json::Value {
        let fan = self.engine.as_ref().and_then(|e| e.fan()).map(|f| {
            let s = f.status();
            serde_json::json!({
                "cpu_c": s.cpu_c, "gpu_c": s.gpu_c, "level_pct": s.level_pct, "pump_pct": s.pump_pct,
                "rpms": s.rpms.iter().map(|(n, r)| serde_json::json!({"name": n, "rpm": r})).collect::<Vec<_>>(),
            })
        });
        serde_json::json!({
            "running": self.engine.is_some(),
            "status": self.status,
            "fans_on": self.engine.as_ref().map(|e| e.fans_on()).unwrap_or_default(),
            "lights_off": self.cfg.lights_off,
            "night_active": self.night && !self.cfg.lights_off,
            "profile": self.cfg.active_profile(),
            "heat": crate::effects::heat(),
            "config": self.cfg,
            "devices": self.engine.as_ref().map(|e| e.devices().to_vec()).unwrap_or_default(),
            "pump_known": board::pump_known(),
            "unknown": self.engine.as_ref().map(|e| e.unknown().to_vec()).unwrap_or_default(),
            "left_alone": self.engine.as_ref().map(|e| e.left().to_vec()).unwrap_or_default(),
            "troubles": self.engine.as_ref().map(|e| e.troubles()).unwrap_or_default(),
            "untried": self.engine.as_ref().map(|e| e.untried()).unwrap_or_default(),
            "zones": self.engine.as_ref().map(|e| e.zones()).unwrap_or_default(),
            "fan": fan,
            "crashed": trouble::crashed(),
            "version": env!("CARGO_PKG_VERSION"),
        })
    }

    /// One request from the UI over the pipe.
    fn ipc(&mut self, req: serde_json::Value) -> serde_json::Value {
        if let Some(said) = trouble::answer(&req) {
            return said;
        }
        match req["cmd"].as_str().unwrap_or("") {
            "state" => self.state_json(),
            "sensors" => {
                let fans = self.engine.as_ref().and_then(|e| e.fan()).cloned();
                let readings = self.sensors.as_ref().map(|s| s.read(fans.as_deref())).unwrap_or_default();
                serde_json::json!({ "readings": readings })
            }
            "set_config" => {
                // The given fields go over the current config one by one: a field of the wrong
                // type is refused (and named in the reply) without costing the others.
                let (cfg, rejected) = Config::merged(&self.cfg, &req["config"]);
                if !rejected.is_empty() {
                    println!("set_config: ignored {} (wrong type)", rejected.join(", "));
                }
                self.adopt(cfg);
                let mut state = self.state_json();
                if !rejected.is_empty() {
                    state["rejected"] = rejected.into();
                }
                state
            }
            "lights_off" => {
                self.cfg.lights_off = req["value"].as_bool().unwrap_or(!self.cfg.lights_off);
                self.apply();
                self.state_json()
            }
            cmd @ ("profile_save" | "profile_apply" | "profile_delete") => {
                let name = req["name"].as_str().unwrap_or("");
                let done = match cmd {
                    "profile_save" => self.cfg.profile_save(name),
                    "profile_apply" => self.cfg.profile_apply(name).then_some(()).ok_or_else(|| format!("no profile named '{name}'")),
                    _ => self.cfg.profile_delete(name).then_some(()).ok_or_else(|| format!("no profile named '{name}'")),
                };
                if done.is_ok() {
                    self.apply();
                }
                let mut state = self.state_json();
                if let Err(e) = done {
                    state["error"] = e.into();
                }
                state
            }
            "restart" => {
                self.lost_restarts = 0;
                self.retry_init = true;
                self.restart_engine();
                self.state_json()
            }
            other => serde_json::json!({ "error": format!("unknown command '{other}'") }),
        }
    }

    fn command(&mut self, id: usize) {
        match id {
            ID_OPEN => open_ui(),
            i if (ID_EFFECT..ID_EFFECT + Kind::ALL.len()).contains(&i) => {
                self.cfg.lights_off = false;
                self.cfg.effect = Kind::ALL[i - ID_EFFECT].name().into();
                self.apply();
            }
            i if (ID_BRIGHTNESS..ID_BRIGHTNESS + BRIGHTNESS.len()).contains(&i) => {
                self.cfg.brightness = BRIGHTNESS[i - ID_BRIGHTNESS];
                self.apply();
            }
            ID_LIGHTS_OFF => {
                self.cfg.lights_off = !self.cfg.lights_off;
                self.apply();
            }
            ID_NIGHT => {
                self.cfg.night = !self.cfg.night;
                self.apply();
            }
            i if (ID_PROFILE..ID_PROFILE + self.cfg.profiles.len()).contains(&i) => {
                let name = self.cfg.profiles[i - ID_PROFILE].name.clone();
                self.cfg.profile_apply(&name);
                self.apply();
            }
            ID_EDIT => open(&config::path()),
            ID_RELOAD => {
                // What is in use goes on if the file is no good: a missing comma must not cost everything.
                if let Some(c) = config::reload() {
                    self.adopt(c);
                }
            }
            ID_RESTART => {
                self.lost_restarts = 0;
                self.retry_init = true;
                self.restart_engine();
            }
            ID_LOG => open(&log_path()),
            ID_EXIT => {
                let _ = std::fs::write(paused_marker(), "stopped from the tray");
                unsafe { PostMessageW(self.hwnd, WM_CLOSE, CLOSE_EXIT, 0) };
            }
            _ => {}
        }
    }
}

/// There while this helper drives the devices, and seen by everybody who is signed in. Whoever comes
/// next waits until the one before has given fans and lights back.
#[derive(Default)]
struct Token(Option<std::os::windows::io::OwnedHandle>);

impl Token {
    fn take(&mut self) -> bool {
        self.named(r"Global\Akari.Lights")
    }

    fn named(&mut self, name: &str) -> bool {
        use std::os::windows::io::FromRawHandle;
        if self.0.is_none() {
            let h = unsafe { CreateMutexW(std::ptr::null(), FALSE, wide(name).as_ptr()) };
            // Somebody else's can't even be opened.
            let first = !h.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
            let h = (!h.is_null()).then(|| unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(h) });
            self.0 = h.filter(|_| first);
        }
        self.0.is_some()
    }
}

/// Whether this person is signed in behind somebody else who uses the PC now. Two people's lights
/// and fans on the same devices would only fight.
fn somebody_else_is_here() -> bool {
    use windows_sys::Win32::System::{RemoteDesktop::*, Threading::GetCurrentProcessId};
    let mut mine = 0;
    let (mut all, mut n) = (std::ptr::null_mut::<WTS_SESSION_INFOW>(), 0);
    unsafe {
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut mine) == 0 || WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut all, &mut n) == 0 {
            return false;
        }
        let states: Vec<(u32, bool)> = std::slice::from_raw_parts(all, n as usize).iter().map(|s| (s.SessionId, s.State == WTSActive)).collect();
        WTSFreeMemory(all.cast());
        behind(mine, &states)
    }
}

/// `sessions`: each one's number, and whether somebody looks at it right now.
fn behind(mine: u32, sessions: &[(u32, bool)]) -> bool {
    !sessions.contains(&(mine, true)) && sessions.iter().any(|s| s.1)
}

/// Opens the window, which is this same program; it brings an open one to the front itself.
fn open_ui() {
    let Ok(ui) = std::env::current_exe() else { return };
    if let Err(e) = std::process::Command::new(&ui).spawn() {
        println!("Could not start {}: {e}", ui.display());
    }
}

fn open(path: &std::path::Path) {
    let (verb, file, args) = (wide("open"), wide("notepad.exe"), wide(&format!("\"{}\"", path.display())));
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
}

/// Runs `f` on the app; `None` while another handler holds it (the menu's modal loop re-enters).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY if lp as u32 == WM_LBUTTONUP => {
            open_ui();
            0
        }
        WM_IPC => {
            let pending: Vec<IpcRequest> = IPC_RX.with(|rx| rx.borrow().as_ref().map(|r| r.try_iter().collect()).unwrap_or_default());
            for (req, reply) in pending {
                let out = with_app(|a| a.ipc(req)).unwrap_or_else(|| serde_json::json!({ "error": "busy" }));
                let _ = reply.send(out);
            }
            0
        }
        WM_TRAY if lp as u32 == WM_RBUTTONUP => {
            // Build the menu, release the app, then run the menu's modal loop.
            if let Some(menu) = with_app(|a| a.build_menu()) {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(hwnd);
                    let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, std::ptr::null());
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                    DestroyMenu(menu);
                    if id > 0 {
                        with_app(|a| a.command(id as usize));
                    }
                }
            }
            0
        }
        WM_TIMER if wp == TIMER_TOOLTIP => {
            with_app(|a| a.tick());
            0
        }
        WM_TIMER if wp == TIMER_RESUME => {
            // Devices that aren't back yet get more tries; a busy app is asked again in a second.
            unsafe { KillTimer(hwnd, TIMER_RESUME) };
            if let Some(wait) = with_app(|a| a.resume()).unwrap_or(Some(1000)) {
                unsafe { SetTimer(hwnd, TIMER_RESUME, wait, None) };
            }
            0
        }
        WM_TIMER if wp == TIMER_DEVICES => {
            unsafe { KillTimer(hwnd, TIMER_DEVICES) };
            with_app(|a| a.devices_changed());
            0
        }
        WM_TIMER if wp == TIMER_CLOSE => {
            unsafe {
                KillTimer(hwnd, TIMER_CLOSE);
                PostMessageW(hwnd, WM_CLOSE, CLOSE_CODE.with(|c| c.get()), 0);
            }
            0
        }
        WM_DEVICECHANGE => {
            // Plugging one device in sends a burst of these; act once it has been quiet for 3 s.
            if wp == DBT_DEVNODES_CHANGED {
                unsafe { SetTimer(hwnd, TIMER_DEVICES, 3000, None) };
            }
            TRUE as LRESULT
        }
        WM_POWERBROADCAST => {
            match wp as u32 {
                PBT_APMSUSPEND => {
                    println!("Going to sleep");
                    with_app(|a| {
                        a.halted = true;
                        a.stop_engine(StopMode::Sleep);
                    });
                }
                // USB devices re-enumerate after resume; give them a few seconds before detecting.
                PBT_APMRESUMEAUTOMATIC => {
                    with_app(|a| a.resume_tries = 0);
                    unsafe { SetTimer(hwnd, TIMER_RESUME, 4000, None) };
                }
                _ => {}
            }
            TRUE as LRESULT
        }
        WM_QUERYENDSESSION => TRUE as LRESULT,
        WM_ENDSESSION => {
            if wp != 0 {
                println!("Windows is shutting down");
                // First: Windows may end Akari before the last device has answered, and that is no crash.
                problems::finish();
                with_app(|a| {
                    a.halted = true;
                    a.stop_engine(StopMode::PowerOff);
                });
            }
            0
        }
        WM_CLOSE => {
            let closed = with_app(|a| {
                a.halted = true;
                let mode = match wp {
                    CLOSE_EXIT => a.cfg.exit_mode(),
                    CLOSE_UNINSTALL => StopMode::LeaveFansToBoard,
                    _ => StopMode::Leave,
                };
                a.stop_engine(mode);
                tray_icon(a.hwnd, a.icon, NIM_DELETE, "");
            });
            match closed {
                Some(()) => unsafe {
                    DestroyWindow(hwnd);
                },
                // The app is in the middle of something: don't drop the request, ask again.
                None => unsafe {
                    CLOSE_CODE.with(|c| c.set(wp));
                    SetTimer(hwnd, TIMER_CLOSE, 200, None);
                },
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.with(|t| t.get()) => {
            // Explorer restarted: put the icon back.
            with_app(|a| {
                tray_icon(a.hwnd, a.icon, NIM_ADD, "Akari");
                a.refresh_tip();
            });
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub fn run() {
    // Login start clears a tray Exit; any other start without the person respects it.
    if std::env::args().any(|a| a == "--logon") {
        let _ = std::fs::remove_file(paused_marker());
    } else if paused_marker().exists() {
        return;
    }
    // One service at a time.
    let mutex_name = wide("Local\\Akari.Service");
    let _instance = unsafe { CreateMutexW(std::ptr::null(), TRUE, mutex_name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    redirect_output();
    trouble::start(&data_dir());
    *fan::LOG_EVERY.lock().unwrap_or_else(|e| e.into_inner()) = Duration::from_secs(300);
    println!("--- Akari starting (pid {})", std::process::id());

    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide(CLASS);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
        // A hidden top-level window (not message-only): it must receive power broadcasts.
        let title = wide("Akari (service)");
        let hwnd = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null());
        TASKBAR_CREATED.with(|t| t.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())));
        // Should somebody start it as administrator: without this, Windows drops a WM_CLOSE from programs
        // that aren't, and Explorer couldn't announce a new taskbar.
        for m in [WM_CLOSE, TASKBAR_CREATED.with(|t| t.get())] {
            ChangeWindowMessageFilterEx(hwnd, m, MSGFLT_ALLOW, std::ptr::null_mut());
        }

        let icon = load_icon(hinst);
        let cfg = config::load();
        cfg.speak();
        tray_icon(hwnd, icon, NIM_ADD, &format!("Akari\n{}", tr("Starting…")));
        let mut app = App {
            hwnd,
            icon,
            cfg,
            engine: None,
            night: false,
            status: "Starting…".into(),
            sensors: None,
            halted: false,
            resume_tries: 0,
            lost_restarts: 0,
            retry_init: true,
            auto_restarts: vec![],
            waiting: false,
            token: Token::default(),
            budget_warned: false,
            told: false,
            ticks: 0,
        };
        app.start_engine();
        APP.with(|a| *a.borrow_mut() = Some(app));
        SetTimer(hwnd, TIMER_TOOLTIP, 10_000, None);

        // The UI's control channel: the pipe thread queues a request, wakes this thread, and waits.
        let (tx, rx) = std::sync::mpsc::channel::<IpcRequest>();
        IPC_RX.with(|r| *r.borrow_mut() = Some(rx));
        *IPC_QUEUE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        HWND_VALUE.store(hwnd as usize, std::sync::atomic::Ordering::SeqCst);
        crate::ipc::serve(|req| {
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            let sent = IPC_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|q| q.send((req, reply_tx)).is_ok());
            if !sent {
                return serde_json::json!({ "error": "service is shutting down" });
            }
            PostMessageW(HWND_VALUE.load(std::sync::atomic::Ordering::SeqCst) as HWND, WM_IPC, 0, 0);
            reply_rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| serde_json::json!({ "error": "timed out" }))
        });

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    problems::finish();
    println!("--- Akari exited");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_person_drives_the_lights() {
        // Alone, also behind the lock screen or from another PC; then somebody else signs in.
        assert!(!behind(1, &[(0, false), (1, true)]) && !behind(1, &[(0, false), (1, false)]));
        assert!(behind(1, &[(0, false), (1, false), (2, true)]) && !behind(2, &[(0, false), (1, false), (2, true)]));
        let name = format!(r"Local\Akari.Test.{}", std::process::id());
        let (mut a, mut b) = (Token::default(), Token::default());
        assert!(a.named(&name) && a.named(&name) && !b.named(&name) && !b.named(&name));
        drop(a);
        assert!(b.named(&name));
    }
}
