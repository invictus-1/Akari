//! Akari's Windows service: the only part with an administrator's rights. It lives in Program Files,
//! reads no file and no setting of the person, and answers what `hardware` allows. Nothing more.

use crate::hardware::{Direct, Keeper, PIPE};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::System::Services::*;

pub const NAME: &str = "AkariHardware";

static STOP: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicUsize = AtomicUsize::new(0);
static MAIN: OnceLock<std::thread::Thread> = OnceLock::new();

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Started by Windows with `--service`. Started by anybody else it ends at once.
pub fn run() {
    let mut name = wide(NAME);
    let table = [SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(main) }, SERVICE_TABLE_ENTRYW { lpServiceName: std::ptr::null_mut(), lpServiceProc: None }];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };
}

fn say(state: u32) {
    let s = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
        dwWin32ExitCode: 0,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: if state == SERVICE_STOP_PENDING { 5000 } else { 0 },
    };
    unsafe { SetServiceStatus(STATUS.load(Ordering::SeqCst) as _, &s) };
}

unsafe extern "system" fn control(what: u32, _: u32, _: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> u32 {
    if what == SERVICE_CONTROL_STOP || what == SERVICE_CONTROL_SHUTDOWN {
        say(SERVICE_STOP_PENDING);
        STOP.store(true, Ordering::SeqCst);
        if let Some(t) = MAIN.get() {
            t.unpark();
        }
    }
    0
}

unsafe extern "system" fn main(_: u32, _: *mut windows_sys::core::PWSTR) {
    let _ = MAIN.set(std::thread::current());
    let h = unsafe { RegisterServiceCtrlHandlerExW(wide(NAME).as_ptr(), Some(control), std::ptr::null()) };
    STATUS.store(h as usize, Ordering::SeqCst);
    let keeper = Arc::new(Mutex::new(Keeper::new(Direct::default())));
    let k = keeper.clone();
    crate::ipc::serve_hardware(PIPE, move |q| k.lock().unwrap_or_else(|e| e.into_inner()).answer(&q));
    say(SERVICE_RUNNING);
    while !STOP.load(Ordering::SeqCst) {
        std::thread::park_timeout(Duration::from_secs(1));
        keeper.lock().unwrap_or_else(|e| e.into_inner()).watch();
    }
    keeper.lock().unwrap_or_else(|e| e.into_inner()).end();
    say(SERVICE_STOPPED);
}

// ---- putting it there and taking it away, as administrator ----

struct Sc(SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn open(access: u32) -> Option<Sc> {
    unsafe {
        let m = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if m.is_null() {
            return None;
        }
        let m = Sc(m);
        let s = OpenServiceW(m.0, wide(NAME).as_ptr(), access);
        (!s.is_null()).then_some(Sc(s))
    }
}

pub fn there() -> bool {
    open(SERVICE_QUERY_STATUS).is_some()
}

/// Stops it and waits until it has given the pump back. True when nothing runs any more.
pub fn stop() -> bool {
    let Some(s) = open(SERVICE_STOP | SERVICE_QUERY_STATUS) else { return true };
    let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    unsafe { ControlService(s.0, SERVICE_CONTROL_STOP, &mut st) };
    for _ in 0..150 {
        if unsafe { QueryServiceStatus(s.0, &mut st) } != 0 && st.dwCurrentState == SERVICE_STOPPED {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

pub fn begin() -> bool {
    open(SERVICE_START).is_some_and(|s| unsafe { StartServiceW(s.0, 0, std::ptr::null()) != 0 || windows_sys::Win32::Foundation::GetLastError() == windows_sys::Win32::Foundation::ERROR_SERVICE_ALREADY_RUNNING })
}

/// Makes it, or points the one that is there at this file, and starts it.
pub fn install(exe: &std::path::Path) -> bool {
    use std::ptr::{null, null_mut};
    let (name, shown, line) = (wide(NAME), wide("Akari temperatures and fans"), wide(&format!("\"{}\" --service", exe.display())));
    let all = SERVICE_CHANGE_CONFIG | SERVICE_QUERY_STATUS | SERVICE_START;
    unsafe {
        let m = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE);
        if m.is_null() {
            return false;
        }
        let m = Sc(m);
        let s = match open(all) {
            Some(s) => {
                if ChangeServiceConfigW(s.0, SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL, line.as_ptr(), null(), null_mut(), null(), null(), null(), shown.as_ptr()) == 0 {
                    return false;
                }
                s
            }
            None => {
                let s = CreateServiceW(m.0, name.as_ptr(), shown.as_ptr(), all, SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL, line.as_ptr(), null(), null_mut(), null(), null(), null());
                if s.is_null() {
                    return false;
                }
                Sc(s)
            }
        };
        let mut about = wide("Reads the processor's temperature and the mainboard's sensors for Akari, and steers the pump header where that is switched on.");
        let about = SERVICE_DESCRIPTIONW { lpDescription: about.as_mut_ptr() };
        ChangeServiceConfig2W(s.0, SERVICE_CONFIG_DESCRIPTION, (&raw const about).cast());
        // Should it ever crash, it comes back, because its first act is to give the pump back. From the
        // fourth time in a day on, ten minutes lie in between.
        let mut again = [(SC_ACTION_RESTART, 5000), (SC_ACTION_RESTART, 30_000), (SC_ACTION_RESTART, 60_000), (SC_ACTION_RESTART, 600_000)].map(|(what, wait)| SC_ACTION { Type: what, Delay: wait });
        let f = SERVICE_FAILURE_ACTIONSW { dwResetPeriod: 86_400, lpRebootMsg: null_mut(), lpCommand: null_mut(), cActions: 4, lpsaActions: again.as_mut_ptr() };
        ChangeServiceConfig2W(s.0, SERVICE_CONFIG_FAILURE_ACTIONS, (&raw const f).cast());
    }
    begin()
}

pub fn remove() -> bool {
    if !there() {
        return true;
    }
    let stopped = stop();
    open(0x0001_0000).is_some_and(|s| unsafe { DeleteService(s.0) != 0 }) && stopped
}
