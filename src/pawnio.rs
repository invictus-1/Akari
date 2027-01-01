//! Motherboard SMBus (AMD FCH, PIIX4-compatible) through the PawnIO driver and its SmbusPIIX4
//! module. Mirrors OpenRGB's i2c_smbus_pawnio: one handle per port, `ioctl_smbus_xfer` with
//! Linux i2c-dev protocol numbers, and the system-wide SMBus mutex around every transfer so
//! hardware monitors (HWiNFO, LibreHardwareMonitor) never collide with us on the bus.

use crate::smbus::{Bus, BusInfo, BusKind};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HANDLE;

const MODULE: &[u8] = include_bytes!("../modules/SmbusPIIX4.bin");
const MUTEX_NAME: &str = "Global\\Access_SMBUS.HTP.Method";

// Linux i2c-dev transfer types (the only ones SmbusPIIX4 accepts).
const QUICK: u64 = 0;
const BYTE: u64 = 1;
const BYTE_DATA: u64 = 2;
const WORD_DATA: u64 = 3;
const BLOCK_DATA: u64 = 5;
const WRITE: u64 = 0;
const READ: u64 = 1;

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

pub struct PiixBus {
    handle: usize,
    mutex: usize,
    api: &'static Api,
    info: BusInfo,
}

/// The FCH's main SMBus (port 0), where the DIMMs sit. Empty when PawnIO is missing, Akari is not
/// elevated, or the chipset isn't a supported AMD FCH (the module refuses to load).
pub fn buses() -> Vec<PiixBus> {
    let Some(api) = api() else {
        eprintln!("note: PawnIO is not installed; motherboard SMBus (RAM) is unavailable");
        return vec![];
    };
    match PiixBus::open(api, 0) {
        Ok(b) => vec![b],
        Err(e) => {
            eprintln!("note: motherboard SMBus unavailable ({e})");
            vec![]
        }
    }
}

impl PiixBus {
    fn open(api: &'static Api, port: u8) -> Result<Self, String> {
        let mut h: HANDLE = std::ptr::null_mut();
        match unsafe { (api.open)(&mut h) } {
            0 => {}
            hr if hr as u32 == 0x80070005 => return Err("access denied — run Akari as administrator".into()),
            hr => return Err(format!("pawnio_open failed 0x{:08X}", hr as u32)),
        }
        let hr = unsafe { (api.load)(h, MODULE.as_ptr(), MODULE.len()) };
        if hr != 0 {
            return Err(format!("SmbusPIIX4 module refused to load (0x{:08X}): chipset not supported", hr as u32));
        }
        let name: Vec<u16> = MUTEX_NAME.encode_utf16().chain([0]).collect();
        let mutex = unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if mutex.is_null() {
            return Err("could not open the system SMBus mutex".into());
        }
        let mut bus = PiixBus {
            handle: h as usize,
            mutex: mutex as usize,
            api,
            info: BusInfo { name: format!("AMD FCH SMBus port {port} (PawnIO)"), kind: BusKind::System, vendor: 0, device: 0, sub_vendor: 0, sub_device: 0, port },
        };
        let id = bus.exec("ioctl_identity", &[], 3).map_err(|e| format!("identity failed ({e})"))?;
        bus.info.vendor = id[2] as u16;
        bus.info.device = (id[2] >> 16) as u16;
        bus.info.sub_vendor = (id[2] >> 32) as u16;
        bus.info.sub_device = (id[2] >> 48) as u16;
        // How the module waits on the controller: 0 spins throughout, 1 sleeps through the transfer and
        // spins only on the short status polls, 2 always sleeps. Sleeps round up to the system timer
        // tick (15.6 ms unless Akari raises it), so 2 costs ~50 ms per transfer; 1 is the default.
        let mode = std::env::var("AKARI_SMBUS_SLEEP").ok().and_then(|v| v.parse().ok()).filter(|m| *m <= 2).unwrap_or(1u64);
        let _ = bus.exec("ioctl_set_sleep_mode", &[mode], 0);
        bus.locked(|b| b.exec("ioctl_piix4_port_sel", &[port as u64], 1)).map_err(|e| format!("port select failed ({e})"))?;
        Ok(bus)
    }

    fn exec(&self, name: &str, input: &[u64], out_len: usize) -> Result<Vec<u64>, i32> {
        let cname: Vec<u8> = name.bytes().chain([0]).collect();
        let mut out = vec![0u64; out_len];
        let mut ret = 0usize;
        let hr = unsafe {
            (self.api.execute)(self.handle as HANDLE, cname.as_ptr(), input.as_ptr(), input.len(), out.as_mut_ptr(), out.len(), &mut ret)
        };
        if hr != 0 {
            return Err(-1);
        }
        Ok(out)
    }

    /// Holds the system-wide SMBus mutex for one operation. If another tool sits on the mutex
    /// the operation is skipped (an error), never run unguarded and never waited on forever.
    fn locked<T>(&self, f: impl FnOnce(&Self) -> Result<T, i32>) -> Result<T, i32> {
        if !acquire(self.mutex as HANDLE) {
            return Err(-1);
        }
        let r = f(self);
        unsafe { windows_sys::Win32::System::Threading::ReleaseMutex(self.mutex as HANDLE) };
        r
    }

    /// One `ioctl_smbus_xfer`: in = [addr, read/write, command, protocol, 5 words of data];
    /// out = 5 words of data. Data words are the i2c_smbus_data union, little-endian packed.
    fn xfer(&self, addr: u8, rw: u64, command: u8, protocol: u64, data: &[u8]) -> Result<[u8; 40], i32> {
        let mut packed = [0u8; 40];
        packed[..data.len().min(40)].copy_from_slice(&data[..data.len().min(40)]);
        let mut input = [addr as u64, rw, command as u64, protocol, 0, 0, 0, 0, 0];
        for (i, chunk) in packed.chunks(8).enumerate() {
            input[4 + i] = u64::from_le_bytes(chunk.try_into().unwrap());
        }
        let out = self.locked(|b| b.exec("ioctl_smbus_xfer", &input, 5))?;
        let mut bytes = [0u8; 40];
        for (i, w) in out.iter().enumerate() {
            bytes[i * 8..i * 8 + 8].copy_from_slice(&w.to_le_bytes());
        }
        Ok(bytes)
    }
}

impl Bus for PiixBus {
    fn info(&self) -> &BusInfo {
        &self.info
    }

    fn write_quick(&mut self, addr: u8) -> Result<(), i32> {
        self.xfer(addr, WRITE, 0, QUICK, &[]).map(drop)
    }

    fn read_byte(&mut self, addr: u8) -> Result<u8, i32> {
        Ok(self.xfer(addr, READ, 0, BYTE, &[])?[0])
    }

    fn read_byte_data(&mut self, addr: u8, reg: u8) -> Result<u8, i32> {
        Ok(self.xfer(addr, READ, reg, BYTE_DATA, &[])?[0])
    }

    fn write_byte_data(&mut self, addr: u8, reg: u8, val: u8) -> Result<(), i32> {
        self.xfer(addr, WRITE, reg, BYTE_DATA, &[val]).map(drop)
    }

    fn read_word_data(&mut self, addr: u8, reg: u8) -> Result<u16, i32> {
        let b = self.xfer(addr, READ, reg, WORD_DATA, &[])?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn write_word_data(&mut self, addr: u8, reg: u8, val: u16) -> Result<(), i32> {
        self.xfer(addr, WRITE, reg, WORD_DATA, &val.to_le_bytes()).map(drop)
    }

    /// Native SMBus block write: the union's first byte is the length (1..32).
    fn write_block_data(&mut self, addr: u8, reg: u8, data: &[u8]) -> Result<(), i32> {
        let n = data.len().min(32);
        let mut framed = vec![n as u8];
        framed.extend_from_slice(&data[..n]);
        self.xfer(addr, WRITE, reg, BLOCK_DATA, &framed).map(drop)
    }

    // The PIIX4 module has no I2C-block or raw I2C transfers; nothing here needs them.
    fn write_i2c_block(&mut self, _addr: u8, _reg: u8, _data: &[u8]) -> Result<(), i32> {
        Err(-1)
    }

    fn read_i2c_block(&mut self, _addr: u8, _reg: u8, _len: usize) -> Result<Vec<u8>, i32> {
        Err(-1)
    }

    fn i2c_write(&mut self, _addr: u8, _data: &[u8]) -> Result<(), i32> {
        Err(-1)
    }

    fn i2c_read(&mut self, _addr: u8, _len: usize) -> Result<Vec<u8>, i32> {
        Err(-1)
    }
}

impl Drop for PiixBus {
    fn drop(&mut self) {
        unsafe {
            (self.api.close)(self.handle as HANDLE);
            windows_sys::Win32::Foundation::CloseHandle(self.mutex as HANDLE);
        }
    }
}

// The handle and mutex are plain kernel handles, usable from any thread; access is serialized
// by the `Mutex` around every `SharedBus` plus the system mutex above.
unsafe impl Send for PiixBus {}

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
