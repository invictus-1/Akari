//! The PawnIO driver, for what Windows itself doesn't tell: the temperature of AMD's processors and the
//! sensors of a mainboard we know. The bus that memory sits on is left alone on purpose.

use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HANDLE;

type Open = unsafe extern "system" fn(*mut HANDLE) -> i32;
type Load = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
type Execute = unsafe extern "system" fn(HANDLE, *const u8, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
type Close = unsafe extern "system" fn(HANDLE) -> i32;

struct Api {
    open: Open,
    load: Load,
    execute: Execute,
    close: Close,
}

/// PawnIOLib.dll from the PawnIO install (its location is recorded by the installer).
fn api() -> Option<&'static Api> {
    static API: OnceLock<Api> = OnceLock::new();
    if let Some(a) = API.get() {
        return Some(a);
    }
    let found = (|| unsafe {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        let dir = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO")
            .and_then(|k| k.get_value::<String, _>("InstallLocation"))
            .unwrap_or_else(|_| format!("{}\\PawnIO", std::env::var("ProgramFiles").unwrap_or_default()));
        let path = std::path::Path::new(&dir).join("PawnIOLib.dll");
        let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
        let lib = LoadLibraryW(wide.as_ptr());
        if lib.is_null() {
            return None;
        }
        let get = |name: &std::ffi::CStr| GetProcAddress(lib, name.as_ptr().cast());
        Some(Api {
            open: std::mem::transmute(get(c"pawnio_open")?),
            load: std::mem::transmute(get(c"pawnio_load")?),
            execute: std::mem::transmute(get(c"pawnio_execute")?),
            close: std::mem::transmute(get(c"pawnio_close")?),
        })
    })()?;
    Some(API.get_or_init(|| found))
}

/// Whether the PawnIO driver library is installed.
pub fn installed() -> bool {
    api().is_some()
}

const AMD_MODULE: &[u8] = include_bytes!("../modules/AMDFamily17.bin");
/// Zen THM_TCON_CUR_TMP: bits 31:21 = temperature in 1/8 °C; bit 19 = range select (−49 °C offset).
const THM_TCON_CUR_TMP: u64 = 0x0005_9800;

/// Ryzen (family 17h–1Ah) package temperature, Tctl, read over SMN as LibreHardwareMonitor does.
pub struct CpuTemp {
    handle: usize,
    pci_mutex: usize,
    api: &'static Api,
}

unsafe impl Send for CpuTemp {}

impl CpuTemp {
    /// Fails without PawnIO, without elevation, or on a non-Ryzen CPU (the module refuses to load).
    pub fn open() -> Result<Self, String> {
        let api = api().ok_or("PawnIO is not installed")?;
        let mut h: HANDLE = std::ptr::null_mut();
        match unsafe { (api.open)(&mut h) } {
            0 => {}
            hr if hr as u32 == 0x80070005 => return Err("access denied — run Akari as administrator".into()),
            hr => return Err(format!("pawnio_open failed 0x{:08X}", hr as u32)),
        }
        if unsafe { (api.load)(h, AMD_MODULE.as_ptr(), AMD_MODULE.len()) } != 0 {
            unsafe { (api.close)(h) };
            return Err("AMDFamily17 module refused to load: not a supported Ryzen CPU".into());
        }
        // The module requires the system PCI-config mutex around its index/data register pair.
        let name: Vec<u16> = r"Global\Access_PCI".encode_utf16().chain([0]).collect();
        let m = unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if m.is_null() {
            unsafe { (api.close)(h) };
            return Err("could not open the system PCI mutex".into());
        }
        Ok(Self { handle: h as usize, pci_mutex: m as usize, api })
    }

    /// One 32-bit read of the System Management Network.
    fn read_smn(&self, addr: u64) -> Option<u32> {
        let name = c"ioctl_read_smn";
        let input = [addr];
        let mut out = [0u64];
        let mut ret = 0usize;
        if !acquire(self.pci_mutex as HANDLE) {
            return None;
        }
        let hr = unsafe { (self.api.execute)(self.handle as HANDLE, name.as_ptr().cast(), input.as_ptr(), 1, out.as_mut_ptr(), 1, &mut ret) };
        unsafe { windows_sys::Win32::System::Threading::ReleaseMutex(self.pci_mutex as HANDLE) };
        (hr == 0 && ret >= 1).then_some(out[0] as u32)
    }

    /// Tctl in °C.
    pub fn read(&self) -> Option<f32> {
        let v = self.read_smn(THM_TCON_CUR_TMP)?;
        let offset = if v & 0x80000 != 0 { -49.0 } else { 0.0 };
        Some((v >> 21) as f32 * 0.125 + offset)
    }

    /// Per-CCD Tdie in °C, (CCD number from 1, temperature), for desktop Zen 2–5.
    pub fn ccd_temps(&self) -> Vec<(u32, f32)> {
        let (family, model) = cpu_family_model();
        let base: u64 = match (family, model) {
            (0x19, 0x60..=0x6F) | (0x1A, 0x40..=0x4F) => 0x0005_9B08, // Raphael (Zen 4), Granite Ridge (Zen 5)
            (0x17, 0x31 | 0x71) | (0x19, 0x21) => 0x0005_9954,        // Zen 2, Zen 3, TR 3000
            _ => return vec![],
        };
        (0..8u32)
            .filter_map(|i| {
                let raw = self.read_smn(base + i as u64 * 4)? & 0xFFF;
                let t = (raw as f32 * 125.0 - 305_000.0) / 1000.0;
                (raw > 0 && t < 125.0).then_some((i + 1, t))
            })
            .collect()
    }
}

/// (family, model) from CPUID leaf 1, with the extended fields folded in.
fn cpu_family_model() -> (u32, u32) {
    let eax = std::arch::x86_64::__cpuid(1).eax;
    let base_family = (eax >> 8) & 0xF;
    let family = if base_family == 0xF { base_family + ((eax >> 20) & 0xFF) } else { base_family };
    let model = (((eax >> 16) & 0xF) << 4) | ((eax >> 4) & 0xF);
    (family, model)
}

impl Drop for CpuTemp {
    fn drop(&mut self) {
        unsafe {
            (self.api.close)(self.handle as HANDLE);
            windows_sys::Win32::Foundation::CloseHandle(self.pci_mutex as HANDLE);
        }
    }
}

/// A PawnIO handle with one module loaded, for the motherboard monitoring chips.
pub struct Module {
    handle: usize,
    api: &'static Api,
}

unsafe impl Send for Module {}

impl Module {
    /// Opens PawnIO and loads `blob`. Fails without PawnIO, without elevation, or when the module
    /// refuses this hardware.
    pub fn open(blob: &[u8], name: &str) -> Result<Self, String> {
        let api = api().ok_or("PawnIO is not installed")?;
        let mut h: HANDLE = std::ptr::null_mut();
        match unsafe { (api.open)(&mut h) } {
            0 => {}
            hr if hr as u32 == 0x80070005 => return Err("access denied — run Akari as administrator".into()),
            hr => return Err(format!("pawnio_open failed 0x{:08X}", hr as u32)),
        }
        let hr = unsafe { (api.load)(h, blob.as_ptr(), blob.len()) };
        if hr != 0 {
            unsafe { (api.close)(h) };
            return Err(format!("{name} module refused to load (0x{:08X})", hr as u32));
        }
        Ok(Self { handle: h as usize, api })
    }

    /// Runs one of the module's ioctls.
    pub fn exec(&self, ioctl: &str, input: &[u64], out_len: usize) -> Result<Vec<u64>, u32> {
        let cname: Vec<u8> = ioctl.bytes().chain([0]).collect();
        let mut out = vec![0u64; out_len];
        let mut ret = 0usize;
        let hr = unsafe {
            (self.api.execute)(self.handle as HANDLE, cname.as_ptr(), input.as_ptr(), input.len(), out.as_mut_ptr(), out.len(), &mut ret)
        };
        if hr != 0 {
            return Err(hr as u32);
        }
        // A short answer is a failed call: callers index what they asked for.
        if ret < out_len {
            return Err(0xE000_0001);
        }
        Ok(out)
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe { (self.api.close)(self.handle as HANDLE) };
    }
}

/// Waits up to two seconds for a system-wide mutex. True when it is ours — also when its last
/// owner died while holding it. False when the wait ran out.
fn acquire(handle: HANDLE) -> bool {
    use windows_sys::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
    let r = unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(handle, 2000) };
    r == WAIT_OBJECT_0 || r == WAIT_ABANDONED
}

/// A Windows named mutex shared with other hardware tools (HWiNFO, LibreHardwareMonitor, …).
pub struct SystemMutex(usize);

unsafe impl Send for SystemMutex {}
unsafe impl Sync for SystemMutex {}

impl SystemMutex {
    pub fn open(name: &str) -> Option<Self> {
        let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let h = unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, w.as_ptr()) };
        (!h.is_null()).then_some(Self(h as usize))
    }

    /// Holds the mutex while `f` runs. If another tool sits on the mutex for seconds, `f` is
    /// skipped and the "nothing" value comes back (None, false, an empty list): callers already
    /// treat that as a failed read or write, and nothing here can hang on someone else's bug.
    pub fn with<T: Default>(&self, f: impl FnOnce() -> T) -> T {
        if !acquire(self.0 as HANDLE) {
            return T::default();
        }
        let r = f();
        unsafe { windows_sys::Win32::System::Threading::ReleaseMutex(self.0 as HANDLE) };
        r
    }
}

impl Drop for SystemMutex {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0 as HANDLE) };
    }
}
