//! Installing and removing Akari. The setup is Akari itself: named "Akari-Setup" it opens the setup
//! window, and installing copies that same file to Program Files. Nothing is packed inside it.
//! The window runs as the person. One administrator's start of the same file does what needs one and
//! reports each step; what belongs to the person (starting with Windows, settings) the window does.

use crate::words::tr;
use crate::service;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::GUID;
use winreg::RegKey;
use winreg::enums::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const STEPS: usize = 3;
const WM_STEP: u32 = WM_APP + 3;
const ENTRY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Akari";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Windows notes what was switched off in Task Manager or in Settings.
const ALLOWED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

// How the administrator's start ends.
pub const DONE: u32 = 0;
pub const STILL_OPEN: u32 = 10;
pub const COPY: u32 = 11;
pub const LISTED: u32 = 12;
pub const FOLDER: u32 = 13;
pub const LEFT: u32 = 14;
/// Akari is installed, only its service isn't.
pub const SERVICE: u32 = 15;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Install,
    Remove,
}

/// Whether this start is the setup's: asked for by argument, or by the file's own name.
pub fn mode(args: &[String], exe: &Path) -> Option<Mode> {
    let has = |s: &str| args.iter().any(|a| a == s);
    let named = exe.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().contains("setup"));
    match () {
        _ if has("--uninstall") => Some(Mode::Remove),
        _ if has("--setup") || named => Some(Mode::Install),
        _ => None,
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn text(u: &[u16]) -> String {
    String::from_utf16_lossy(&u[..u.iter().position(|c| *c == 0).unwrap_or(u.len())])
}
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

// ---- what is there already ----

/// Where Akari lives once installed.
pub fn place() -> Option<PathBuf> {
    let root: String = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion").ok()?.get_value("ProgramFilesDir").ok()?;
    Some(PathBuf::from(root).join("Akari").join("akari.exe"))
}
pub fn is_installed() -> bool {
    place().is_some_and(|p| p.is_file())
}
/// For everyone on the PC, like the program itself: the Start menu and the desktop.
fn links() -> [Option<PathBuf>; 2] {
    [CSIDL_COMMON_PROGRAMS, CSIDL_COMMON_DESKTOPDIRECTORY].map(|id| {
        let mut b = [0u16; 260];
        (unsafe { SHGetFolderPathW(null_mut(), id as i32, null_mut(), 0, b.as_mut_ptr()) } >= 0).then(|| PathBuf::from(text(&b)).join("Akari.lnk"))
    })
}
pub fn on_desktop() -> bool {
    links()[1].as_ref().is_some_and(|l| l.exists())
}

pub fn elevated() -> bool {
    use windows_sys::Win32::Security::*;
    unsafe {
        let mut t = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 {
            return false;
        }
        let t = Handle(t);
        let (mut e, mut n) = (0u32, 0);
        GetTokenInformation(t.0, TokenElevation, (&raw mut e).cast(), 4, &mut n) != 0 && e != 0
    }
}

// ---- the person's part ----

/// Whether Akari starts with Windows, as Windows itself sees it.
pub fn starts_with_windows() -> bool {
    let me = RegKey::predef(HKEY_CURRENT_USER);
    let there = me.open_subkey(RUN).is_ok_and(|k| k.get_value::<String, _>("Akari").is_ok());
    let off = me.open_subkey(ALLOWED).is_ok_and(|k| k.get_raw_value("Akari").is_ok_and(|v| v.bytes.first().is_some_and(|b| b & 1 == 1)));
    there && !off
}
pub fn start_with_windows(on: bool) -> bool {
    let me = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(k) = me.open_subkey_with_flags(ALLOWED, KEY_SET_VALUE) {
        let _ = k.delete_value("Akari");
    }
    let Ok((k, _)) = me.create_subkey_with_flags(RUN, KEY_SET_VALUE) else { return false };
    match (on, place()) {
        (true, Some(exe)) => k.set_value("Akari", &format!("\"{}\" --logon", exe.display())).is_ok(),
        (true, None) => false,
        _ => k.delete_value("Akari").map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |()| true),
    }
}

/// Starts the installed Akari as the person, also when this program has an administrator's rights.
pub fn start(args: &str) -> bool {
    use windows_sys::Win32::Security::*;
    let Some(exe) = place() else { return false };
    let mut line = wide(&format!("\"{}\" {args}", exe.display()));
    let exe = wide_path(&exe);
    unsafe {
        let mut s: STARTUPINFOW = std::mem::zeroed();
        s.cb = size_of::<STARTUPINFOW>() as u32;
        let mut p: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = if elevated() {
            // With the rights of the desktop, which belongs to whoever sits here.
            let (mut pid, mut t, mut own) = (0, null_mut(), null_mut());
            GetWindowThreadProcessId(GetShellWindow(), &mut pid);
            let shell = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if shell.is_null() {
                return false;
            }
            let shell = Handle(shell);
            if OpenProcessToken(shell.0, TOKEN_DUPLICATE, &mut t) == 0 {
                return false;
            }
            let t = Handle(t);
            let rights = TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID;
            if DuplicateTokenEx(t.0, rights, null(), SecurityImpersonation, TokenPrimary, &mut own) == 0 {
                return false;
            }
            let own = Handle(own);
            CreateProcessWithTokenW(own.0, 0, exe.as_ptr(), line.as_mut_ptr(), 0, null(), null(), &s, &mut p)
        } else {
            CreateProcessW(exe.as_ptr(), line.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &s, &mut p)
        };
        if ok != 0 {
            CloseHandle(p.hProcess);
            CloseHandle(p.hThread);
        }
        ok != 0
    }
}

/// The person's own settings and the log. Only files Akari writes; a folder with anything else in it stays.
pub fn forget() {
    let dir = |v: &str| std::env::var(v).ok().map(|d| PathBuf::from(d).join("Akari"));
    for (d, names) in [(dir("APPDATA"), &["config.json", "config.bad.json", "config.tmp", "ui.json"][..]), (dir("LOCALAPPDATA"), &["akari.log", "akari.old.log", "paused"])] {
        let Some(d) = d.filter(|d| plain(d, true)) else { continue };
        for n in names {
            let _ = std::fs::remove_file(d.join(n));
        }
        let _ = std::fs::remove_dir(d);
    }
}

/// The problem log goes with Akari, also when the settings stay: its own three files, then the empty folder.
pub fn forget_problems() {
    let Some(d) = std::env::var("LOCALAPPDATA").ok().map(|d| PathBuf::from(d).join("Akari")).filter(|d| plain(d, true)) else { return };
    let p = d.join("Problems");
    if !plain(&p, true) {
        return;
    }
    for n in ["problems.txt", "problems.tmp", "open.txt"] {
        let _ = std::fs::remove_file(p.join(n));
    }
    let _ = std::fs::remove_dir(p);
}

/// A real folder (or file), no link to somewhere else.
fn plain(p: &Path, folder: bool) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 && m.is_dir() == folder)
}

/// Starts this same file as administrator and waits for it. `None`: Windows got no yes.
pub fn as_admin(args: &str, mut step: impl FnMut(usize)) -> Option<u32> {
    let exe = wide_path(&std::env::current_exe().ok()?);
    unsafe {
        let mut m: MSG = std::mem::zeroed();
        // Makes this thread able to get messages before its number is given away.
        PeekMessageW(&mut m, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
        let com = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) >= 0;
        let args = wide(&args.replace("{thread}", &GetCurrentThreadId().to_string()));
        let verb = wide("runas");
        let mut s: SHELLEXECUTEINFOW = std::mem::zeroed();
        (s.cbSize, s.fMask, s.lpVerb, s.lpFile, s.lpParameters, s.nShow) = (size_of::<SHELLEXECUTEINFOW>() as u32, SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, verb.as_ptr(), exe.as_ptr(), args.as_ptr(), SW_SHOWNORMAL);
        let began = ShellExecuteExW(&mut s) != 0 && !s.hProcess.is_null();
        let mut code = None;
        if began {
            let h = Handle(s.hProcess);
            loop {
                let r = MsgWaitForMultipleObjects(1, &h.0, 0, INFINITE, QS_ALLINPUT);
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if m.message == WM_STEP && m.hwnd.is_null() {
                        step(m.wParam.min(STEPS));
                    } else {
                        DispatchMessageW(&m);
                    }
                }
                if r != WAIT_OBJECT_0 + 1 {
                    break;
                }
            }
            let mut c = 0;
            code = (GetExitCodeProcess(h.0, &mut c) != 0).then_some(c);
        }
        if com {
            CoUninitialize();
        }
        code
    }
}

pub fn install_args(service: bool, desktop: bool) -> String {
    format!("--install {{thread}} {} {}", service as u8, desktop as u8)
}
pub const REMOVE_ARGS: &str = "--remove {thread}";

/// What to tell the person when it didn't all work.
pub fn explain(code: Option<u32>, mode: Mode) -> &'static str {
    match (code, mode) {
        (Some(DONE), _) => "",
        (None, _) => tr("Nothing changed: Windows did not get an administrator's OK."),
        (Some(STILL_OPEN), _) => tr("Nothing changed: Akari is still open and didn't close. Exit it beside the clock, then try again."),
        (Some(FOLDER), _) => tr("Nothing changed: Akari's folder in Program Files leads somewhere else or can't be read."),
        (Some(COPY), _) => tr("Akari could not be copied to Program Files. An antivirus may have stopped it."),
        (Some(LISTED), _) => tr("Akari was copied, but Windows did not add it to Installed apps. Try again."),
        (Some(SERVICE), _) => tr("Akari is installed, but Windows refused its temperature service. Lights work; fans stay with the mainboard."),
        (Some(LEFT), _) => tr("Some of Akari could not be removed. Restart the PC, then try again."),
        (Some(_), Mode::Install) => tr("The setup stopped before it was done. An antivirus may have ended it."),
        (Some(_), Mode::Remove) => tr("Removing stopped before it was done. An antivirus may have ended it."),
    }
}
/// Akari itself is in place.
pub fn fine(code: Option<u32>) -> bool {
    matches!(code, Some(DONE | SERVICE))
}

// ---- the administrator's part ----

/// `--install <thread> <service> <desktop>` or `--remove <thread>`.
pub fn from_args(a: &[String]) -> Option<u32> {
    let i = a.iter().position(|a| a == "--install" || a == "--remove")?;
    let n = |k: usize| a.get(i + k).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let step = |s: usize| unsafe {
        if n(1) != 0 {
            PostThreadMessageW(n(1), WM_STEP, s, 0);
        }
    };
    if !elevated() {
        return Some(COPY);
    }
    Some(if a[i] == "--install" { install(step, n(2) == 1, n(3) == 1) } else { remove(step) })
}

fn install(step: impl Fn(usize), service: bool, desktop: bool) -> u32 {
    let (Some(exe), Some(me)) = (place(), me()) else { return COPY };
    if !safe(&exe) {
        return FOLDER;
    }
    if !close_open(0) {
        return STILL_OPEN;
    }
    // The service runs from the file that is about to be replaced.
    let had = service::there();
    service::stop();
    if !same(&me, &exe) && !put(&me, &exe) {
        if had {
            service::begin();
        }
        return COPY;
    }
    step(1);
    for (l, want) in links().into_iter().zip([true, desktop]) {
        match l {
            Some(l) if want => {
                link(&l, &exe);
            }
            Some(l) => {
                let _ = std::fs::remove_file(l);
            }
            None => {}
        }
    }
    let listed = list(HKEY_LOCAL_MACHINE, ENTRY, &exe).is_ok();
    step(2);
    let served = if service { service::install(&exe) } else { service::remove() };
    if !listed {
        return LISTED;
    }
    if !served {
        return SERVICE;
    }
    step(3);
    DONE
}

fn remove(step: impl Fn(usize)) -> u32 {
    let Some(exe) = place() else { return FOLDER };
    if !safe(&exe) {
        return FOLDER;
    }
    // Every fan goes back to the mainboard.
    if !close_open(2) {
        return STILL_OPEN;
    }
    step(1);
    // Before anything is gone: what is left must be able to try again.
    if !service::remove() {
        return LEFT;
    }
    step(2);
    for l in links().into_iter().flatten() {
        let _ = std::fs::remove_file(l);
    }
    // From Windows itself: whoever starts this could have changed the environment.
    let mut b = [0u16; 260];
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(b.as_mut_ptr(), 260) };
    if !vacate(&exe, &PathBuf::from(text(&b)).join("Temp")) {
        return LEFT;
    }
    let _ = RegKey::predef(HKEY_LOCAL_MACHINE).delete_subkey(ENTRY);
    step(3);
    DONE
}

/// The setup lies in a folder others can write to. As administrator it is held first, so nobody can
/// put another file in its place before it is copied; none if somebody already has.
fn me() -> Option<PathBuf> {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(p: HANDLE, what: i32, out: *mut c_void, n: u32, got: *mut u32) -> i32;
    }
    const IMAGE_FILE_MAPPING: i32 = 44;
    let exe = std::env::current_exe().ok()?;
    unsafe {
        let h = CreateFileW(wide_path(&exe).as_ptr(), GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut b = [0u16; 1024];
        // Is this file the one that is running?
        if NtQueryInformationProcess(GetCurrentProcess(), IMAGE_FILE_MAPPING, (&raw const h).cast_mut().cast(), size_of::<HANDLE>() as u32, null_mut()) != 0 || GetFinalPathNameByHandleW(h, b.as_mut_ptr(), 1024, 0) - 1 >= 1023 {
            CloseHandle(h);
            return None;
        }
        // Held until this program ends.
        let p = text(&b);
        Some(PathBuf::from(p.strip_prefix(r"\\?\").filter(|p| !p.starts_with("UNC")).unwrap_or(&p)))
    }
}

fn ours(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "akari.exe" || n == "akari.new.exe" || n.strip_prefix("akari.old").and_then(|s| s.strip_suffix(".exe")).is_some_and(|s| s.parse::<u32>().is_ok())
}

/// Before anything is closed or changed: no folder on the way is a link to somewhere else.
fn safe(exe: &Path) -> bool {
    let Some(dir) = exe.parent().filter(|p| p.is_absolute()) else { return false };
    if !dir.ancestors().skip(1).all(|p| plain(p, true)) {
        return false;
    }
    match std::fs::read_dir(dir) {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound && std::fs::symlink_metadata(dir).is_err(),
        Ok(mut all) => plain(dir, true) && all.all(|f| f.is_ok_and(|f| !f.file_name().to_str().is_some_and(ours) || plain(&f.path(), false))),
    }
}

/// Asks the helper beside the clock and the window to close, and waits for their programs to end.
fn close_open(why: usize) -> bool {
    let mut open: Vec<Handle> = vec![];
    unsafe {
        for (class, title, why) in [(Some("AkariTray"), None, why), (None, Some("Akari"), 0)] {
            let (c, t) = (class.map(wide), title.map(wide));
            let ptr = |v: &Option<Vec<u16>>| v.as_ref().map_or(null(), |v| v.as_ptr());
            let mut h = null_mut();
            for _ in 0..50 {
                h = FindWindowExW(null_mut(), h, ptr(&c), ptr(&t));
                if h.is_null() {
                    break;
                }
                let (mut pid, mut b, mut n) = (0, [0u16; 1024], 1024);
                GetWindowThreadProcessId(h, &mut pid);
                let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
                if p.is_null() || pid == GetCurrentProcessId() {
                    continue;
                }
                let p = Handle(p);
                // A folder that happens to be called Akari is none of our business.
                if QueryFullProcessImageNameW(p.0, 0, b.as_mut_ptr(), &mut n) != 0 && Path::new(&text(&b)).file_name().is_some_and(|f| f.eq_ignore_ascii_case("akari.exe")) {
                    PostMessageW(h, WM_CLOSE, why, 0);
                    open.push(p);
                }
            }
        }
        let end = Instant::now() + Duration::from_secs(20);
        open.iter().all(|p| WaitForSingleObject(p.0, end.saturating_duration_since(Instant::now()).as_millis() as u32) == WAIT_OBJECT_0)
    }
}

/// The same bytes in Program Files. They are written new and not copied, so the mark of a download
/// stays behind. The old file is only gone once the new one is there.
fn put(me: &Path, exe: &Path) -> bool {
    let go = || -> std::io::Result<()> {
        let dir = exe.parent().ok_or(std::io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(dir)?;
        let (bytes, new) = (std::fs::read(me)?, dir.join("akari.new.exe"));
        std::fs::write(&new, &bytes)?;
        patient(|| if std::fs::read(&new)? == bytes { Ok(()) } else { Err(std::io::ErrorKind::InvalidData.into()) })?;
        let old = dir.join(format!("akari.old{}.exe", std::process::id()));
        let had = exe.exists();
        if had {
            patient(|| std::fs::rename(exe, &old))?;
        }
        if let Err(e) = patient(|| std::fs::rename(&new, exe)) {
            if had {
                let _ = std::fs::rename(&old, exe);
            }
            return Err(e);
        }
        for f in std::fs::read_dir(dir)?.flatten() {
            if !same(&f.path(), exe) && f.file_name().to_str().is_some_and(ours) && std::fs::remove_file(f.path()).is_err() {
                unsafe { MoveFileExW(wide_path(&f.path()).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
            }
        }
        Ok(())
    };
    go().is_ok()
}

/// An antivirus may hold a new file for a moment.
fn patient(mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..20 {
        if f().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    f()
}

/// Removes our own files, and the folder when nothing else is in it. A file that runs, as this one may,
/// can't be deleted but can be moved: it goes to `aside`, and Windows removes it at the next restart.
fn vacate(exe: &Path, aside: &Path) -> bool {
    let Some(dir) = exe.parent() else { return false };
    let Ok(all) = std::fs::read_dir(dir) else { return !dir.exists() };
    for f in all.flatten() {
        let name = f.file_name().to_string_lossy().to_string();
        if !ours(&name) || std::fs::remove_file(f.path()).is_ok() {
            continue;
        }
        let to = wide_path(&aside.join(format!("{}-{name}.tmp", std::process::id())));
        unsafe {
            if MoveFileExW(wide_path(&f.path()).as_ptr(), to.as_ptr(), 0) != 0 {
                MoveFileExW(to.as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT);
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
    !exe.exists()
}

/// What Windows lists under Installed apps.
fn list(root: winreg::HKEY, key: &str, exe: &Path) -> std::io::Result<()> {
    let (k, _) = RegKey::predef(root).create_subkey(key)?;
    let x = exe.display();
    for (name, v) in [
        ("DisplayName", "Akari".to_string()),
        ("DisplayVersion", VERSION.into()),
        ("Publisher", "invictus-1".into()),
        ("DisplayIcon", x.to_string()),
        ("InstallLocation", exe.parent().map_or(String::new(), |d| d.display().to_string())),
        ("UninstallString", format!("\"{x}\" --uninstall")),
        ("QuietUninstallString", format!("\"{x}\" --uninstall --quiet")),
        ("ModifyPath", format!("\"{x}\" --setup")),
    ] {
        k.set_value(name, &v)?;
    }
    k.set_value("NoRepair", &1u32)?;
    k.set_value("EstimatedSize", &(std::fs::metadata(exe).map_or(0, |m| m.len() / 1024) as u32))
}

/// Makes a shortcut with the shell's own object.
fn link(at: &Path, exe: &Path) -> bool {
    const LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
    const ISHELLLINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const IPERSISTFILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    type Put = unsafe extern "system" fn(*mut c_void, *const u16) -> i32;
    /// Function `i` of a COM object.
    unsafe fn f(o: *mut c_void, i: usize) -> *const c_void {
        unsafe { *(*(o as *const *const *const c_void)).add(i) }
    }
    unsafe fn release(o: *mut c_void) {
        unsafe { std::mem::transmute::<*const c_void, unsafe extern "system" fn(*mut c_void) -> u32>(f(o, 2))(o) };
    }
    unsafe {
        let began = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let (mut l, mut p, mut ok) = (null_mut(), null_mut(), false);
        if CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &ISHELLLINK, &mut l) >= 0 {
            let set = |i, s: &[u16]| std::mem::transmute::<*const c_void, Put>(f(l, i))(l, s.as_ptr()) >= 0;
            ok = set(20, &wide_path(exe)) && set(7, &wide(tr("All the lights of your PC"))) && set(9, &wide_path(exe.parent().unwrap_or(exe)));
            let query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32 = std::mem::transmute(f(l, 0));
            if ok && query(l, &IPERSISTFILE, &mut p) >= 0 {
                let save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32 = std::mem::transmute(f(p, 6));
                ok = save(p, wide_path(at).as_ptr(), 1) >= 0;
                release(p);
            }
            release(l);
        }
        if began {
            CoUninitialize();
        }
        ok && at.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("akari {name} 灯り {}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_setup_is_known_by_name_or_argument() {
        let m = |a: &[&str], exe: &str| mode(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>(), Path::new(exe));
        assert_eq!(m(&[], r"C:\x\Akari-Setup-0.1.0 (1).exe"), Some(Mode::Install));
        assert_eq!(m(&["--setup"], r"C:\x\akari.exe"), Some(Mode::Install));
        assert_eq!(m(&["--uninstall", "--quiet"], r"C:\x\akari.exe"), Some(Mode::Remove));
        assert_eq!(m(&[], r"C:\setup\akari.exe"), None, "only the file's own name counts");
        // Nothing without an administrator, whatever is asked.
        if !elevated() {
            assert_eq!(from_args(&["--remove".into(), "0".into()]), Some(COPY));
        }
        assert_eq!(from_args(&["--setup".into()]), None);
    }

    #[test]
    fn a_new_version_takes_the_old_ones_place_even_while_it_runs() {
        let (d, aside) = (temp("put"), temp("aside"));
        let (me, exe) = (d.join("Akari-Setup.exe"), d.join("Akari").join("akari.exe"));
        let ping = PathBuf::from(std::env::var("windir").unwrap()).join(r"System32\PING.EXE");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::copy(ping, &exe).unwrap();
        std::fs::write(&me, "the new one").unwrap();
        // The mark of a download, which must not come along.
        std::fs::write(format!("{}:Zone.Identifier", me.display()), "[ZoneTransfer]").unwrap();
        let mut c = std::process::Command::new(&exe).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let fine = safe(&exe) && put(&me, &exe);
        let now = std::fs::read(&exe);
        let marked = std::fs::metadata(format!("{}:Zone.Identifier", exe.display())).is_ok();
        let gone = vacate(&exe, &aside);
        c.kill().unwrap();
        c.wait().unwrap();
        assert!(fine && now.unwrap() == b"the new one" && !marked && gone && !exe.parent().unwrap().exists());
        // Somebody else's file keeps the folder.
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "x").unwrap();
        std::fs::write(exe.with_file_name("notes.txt"), "x").unwrap();
        assert!(vacate(&exe, &aside) && exe.with_file_name("notes.txt").exists());
        std::fs::remove_dir_all(d).unwrap();
        std::fs::remove_dir_all(aside).unwrap();
    }

    #[test]
    fn a_folder_that_leads_elsewhere_is_refused() {
        let d = temp("linked");
        let real = d.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.join("Akari")).arg(&real).stdout(std::process::Stdio::null()).status().unwrap();
        assert!(made.success() && !safe(&d.join("Akari").join("akari.exe")));
        assert!(!safe(&d.join("Akari").join("deeper").join("akari.exe")));
        assert!(safe(&d.join("nothing there yet").join("akari.exe")));
        assert!(!safe(Path::new(r"Akari\akari.exe")));
        std::fs::remove_dir(d.join("Akari")).unwrap();
        std::fs::remove_dir_all(d).unwrap();
        for n in ["Akari Notes.exe", "akari.old.exe", "akari.oldx.exe", "akari.exe.txt", "Akari-Setup.exe"] {
            assert!(!ours(n), "{n}");
        }
        assert!(ours("AKARI.EXE") && ours("akari.old12.exe") && ours("akari.new.exe"));
    }

    /// In a key of its own, and a shortcut in a folder of its own.
    #[test]
    fn the_entry_and_the_shortcut_are_made() {
        let (d, key) = (temp("link"), format!("Software\\AkariTest{}", std::process::id()));
        let exe = std::env::current_exe().unwrap();
        list(HKEY_CURRENT_USER, &key, &exe).unwrap();
        let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(&key).unwrap();
        assert_eq!(k.get_value::<String, _>("DisplayVersion").unwrap(), VERSION);
        assert!(k.get_value::<String, _>("QuietUninstallString").unwrap().ends_with("\" --uninstall --quiet"));
        RegKey::predef(HKEY_CURRENT_USER).delete_subkey(&key).unwrap();
        assert!(link(&d.join("a.lnk"), &exe));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn every_end_has_its_words() {
        for m in [Mode::Install, Mode::Remove] {
            assert_eq!(explain(Some(DONE), m), "");
            for c in [None, Some(STILL_OPEN), Some(COPY), Some(LISTED), Some(FOLDER), Some(LEFT), Some(SERVICE), Some(0xC000_0005)] {
                assert!(!explain(c, m).is_empty() && (fine(c) == (c == Some(SERVICE))));
            }
        }
    }
}
