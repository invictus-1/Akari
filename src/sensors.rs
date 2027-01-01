//! Hardware sensors: CPU (Tctl, per-CCD), NVIDIA GPU (core, hot spot, memory junction, fan,
//! load), DDR5 DIMMs (each stick's SPD hub), NVMe/SATA drives and the fans Akari drives.
//! Everything is a plain read; nothing here writes to hardware.

use crate::words::key;
use crate::fan::FanShared;
use crate::pawnio::CpuTemp;
use crate::smbus::SharedBus;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};

#[derive(Debug, Clone, serde::Serialize)]
pub struct Reading {
    pub group: String,
    pub label: String,
    pub value: f32,
    pub unit: &'static str,
}

impl Reading {
    /// From the service's answer; anything odd is left out.
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let unit = ["°C", "rpm", "%", "V", "W", "A", "MHz"].into_iter().find(|u| v["unit"].as_str() == Some(u))?;
        let value = v["value"].as_f64()? as f32;
        value.is_finite().then(|| Self { group: v["group"].as_str().unwrap_or("").into(), label: v["label"].as_str().unwrap_or("").into(), value, unit })
    }
}

struct Drive {
    handle: usize,
    name: String,
}

/// What needs an administrator: processor, memory and mainboard.
pub struct BoardSensors {
    cpu: Option<CpuTemp>,
    bus: Option<SharedBus>,
    /// SPD5118 hub addresses (one per DDR5 stick), 0x50–0x57.
    spd: Vec<u8>,
    superio: Option<crate::board::SuperIo>,
    ec: Option<crate::board::AsusEc>,
}

impl BoardSensors {
    /// Finds what can be read.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let bus = crate::smbus::system_bus();
        let spd = bus.as_ref().map(spd5118_hubs).unwrap_or_default();
        Self { cpu: CpuTemp::open().ok(), bus, spd, superio: crate::board::SuperIo::open().ok(), ec: crate::board::AsusEc::open().ok() }
    }

    pub fn read(&self) -> Vec<Reading> {
        let mut out = vec![];
        let mut push = |group: &str, label: String, value: f32, unit: &'static str| {
            out.push(Reading { group: group.into(), label, value, unit });
        };
        if let Some(cpu) = &self.cpu {
            if let Some(t) = cpu.read() {
                push("CPU", "Package (Tctl)".into(), t, "°C");
            }
            for (ccd, t) in cpu.ccd_temps() {
                push("CPU", format!("CCD{ccd} (Tdie)"), t, "°C");
            }
        }
        if let Some(bus) = &self.bus {
            for (i, &addr) in self.spd.iter().enumerate() {
                if let Some(t) = spd5118_temp(bus, addr) {
                    push("Memory", format!("DIMM {} (0x{addr:02X})", i + 1), t, "°C");
                }
            }
        }
        out.extend(self.ec.iter().flat_map(|ec| ec.readings()).chain(self.superio.iter().flat_map(|s| s.readings())));
        out
    }
}

/// Everything there is to read, from this program and from the service.
pub struct Sensors {
    machine: std::cell::RefCell<Option<Box<dyn crate::hardware::Machine>>>,
    tried: std::cell::Cell<std::time::Instant>,
    drives: Vec<Drive>,
}

impl Sensors {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self { machine: std::cell::RefCell::new(crate::hardware::connect().ok()), tried: std::cell::Cell::new(std::time::Instant::now()), drives: open_drives() }
    }

    pub fn read(&self, fans: Option<&FanShared>) -> Vec<Reading> {
        // The service may have come later than we did.
        if self.machine.borrow().is_none() && self.tried.get().elapsed().as_secs() >= 30 {
            self.tried.set(std::time::Instant::now());
            *self.machine.borrow_mut() = crate::hardware::connect().ok();
        }
        let board = self.machine.borrow_mut().as_mut().map(|m| m.readings()).unwrap_or_default();
        let (cpu, board): (Vec<_>, Vec<_>) = board.into_iter().partition(|r| r.group == "CPU");
        let mut out = cpu;
        let mut push = |group: &str, label: String, value: f32, unit: &'static str| {
            out.push(Reading { group: group.into(), label, value, unit });
        };
        for g in crate::gpu::gpu_sensors() {
            let group = if g.name.is_empty() { "GPU".to_string() } else { g.name.clone() };
            let mut add = |label: &str, v: Option<f32>, unit: &'static str| {
                if let Some(v) = v {
                    push(&group, label.into(), v, unit);
                }
            };
            add("Core", g.core_c, "°C");
            add("Hot spot", g.hotspot_c, "°C");
            add("Memory junction", g.memory_junction_c, "°C");
            if g.fans.is_empty() {
                add("Fan", g.fan_rpm.map(|r| r as f32), "rpm");
            }
            for (i, &(rpm, pct)) in g.fans.iter().enumerate() {
                add(&format!("Fan {}", i + 1), Some(rpm as f32), "rpm");
                add(&format!("Fan {} speed", i + 1), Some(pct as f32), "%");
            }
            add("Load", g.load_pct, "%");
        }
        for r in board {
            push(&r.group, r.label, r.value, r.unit);
        }
        for d in &self.drives {
            if let Some(t) = drive_temp(d.handle as HANDLE) {
                push("Drives", d.name.clone(), t, "°C");
            }
        }
        if let Some(f) = fans {
            let s = f.status();
            push("Fans", "Fan control level".into(), s.level_pct, "%");
            for (name, rpm) in s.rpms {
                push("Fans", format!("Lian Li {name}"), rpm as f32, "rpm");
            }
        }
        out
    }
}

impl Drop for Sensors {
    fn drop(&mut self) {
        for d in &self.drives {
            unsafe { CloseHandle(d.handle as HANDLE) };
        }
    }
}

/// Readings as an aligned text table, grouped.
pub fn table(readings: &[Reading]) -> String {
    let mut s = String::new();
    let mut group = "";
    for r in readings {
        if r.group != group {
            group = &r.group;
            s += &format!("\n{group}\n");
        }
        let v = if r.unit == "rpm" || r.unit == "%" { format!("{:.0}", r.value) } else { format!("{:.1}", r.value) };
        s += &format!("  {:<28}{v:>8} {}\n", r.label, r.unit);
    }
    s
}

// DDR5: each DIMM's SPD5118 hub carries a temperature sensor (JEDEC; Linux `spd5118` driver).
// MR0/MR1 = 0x51 0x18 identify the hub; MR26 bit 0 = sensor disabled; MR49/MR50 = temperature,
// bits 12:2 two's complement in 0.25 °C steps.

fn spd5118_hubs(bus: &SharedBus) -> Vec<u8> {
    let mut b = bus.lock().unwrap_or_else(|e| e.into_inner());
    (0x50..=0x57)
        .filter(|&a| {
            b.read_byte_data(a, 0x00) == Ok(0x51)
                && b.read_byte_data(a, 0x01) == Ok(0x18)
                && b.read_byte_data(a, 0x1A).is_ok_and(|cfg| cfg & 1 == 0)
        })
        .collect()
}

fn spd5118_temp(bus: &SharedBus, addr: u8) -> Option<f32> {
    let mut b = bus.lock().unwrap_or_else(|e| e.into_inner());
    let lo = b.read_byte_data(addr, 0x31).ok()? as u16;
    let hi = b.read_byte_data(addr, 0x32).ok()? as u16;
    let raw = (((hi << 8) | lo) >> 2) & 0x7FF;
    let v = if raw & 0x400 != 0 { raw as i32 - 0x800 } else { raw as i32 };
    Some(v as f32 * 0.25)
}

// Drives: IOCTL_STORAGE_QUERY_PROPERTY with StorageDeviceTemperatureProperty (NVMe and most SATA).

fn open_drives() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::*;
    (0..16)
        .filter_map(|n| {
            let path: Vec<u16> = format!(r"\\.\PhysicalDrive{n}").encode_utf16().chain([0]).collect();
            let h = unsafe { CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
            if h == INVALID_HANDLE_VALUE {
                return None;
            }
            if drive_temp(h).is_none() {
                unsafe { CloseHandle(h) };
                return None;
            }
            Some(Drive { handle: h as usize, name: drive_name(h).unwrap_or_else(|| format!("Drive {n}")) })
        })
        .collect()
}

fn query_property(h: HANDLE, id: windows_sys::Win32::System::Ioctl::STORAGE_PROPERTY_ID) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::*;
    let q = STORAGE_PROPERTY_QUERY { PropertyId: id, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
    let mut buf = vec![0u8; 1024];
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            &q as *const _ as *const _,
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && ret > 0).then(|| {
        buf.truncate(ret as usize);
        buf
    })
}

fn drive_temp(h: HANDLE) -> Option<f32> {
    use windows_sys::Win32::System::Ioctl::*;
    let buf = query_property(h, StorageDeviceTemperatureProperty)?;
    if buf.len() < std::mem::size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
        return None;
    }
    let d = unsafe { &*(buf.as_ptr() as *const STORAGE_TEMPERATURE_DATA_DESCRIPTOR) };
    (d.InfoCount > 0).then(|| d.TemperatureInfo[0].Temperature as f32).filter(|t| *t > -50.0 && *t < 150.0)
}

fn drive_name(h: HANDLE) -> Option<String> {
    use windows_sys::Win32::System::Ioctl::*;
    let buf = query_property(h, StorageDeviceProperty)?;
    let d = unsafe { &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
    let off = d.ProductIdOffset as usize;
    if off == 0 || off >= buf.len() {
        return None;
    }
    let end = buf[off..].iter().position(|&b| b == 0).map_or(buf.len(), |p| off + p);
    Some(String::from_utf8_lossy(&buf[off..end]).trim().to_string()).filter(|s| !s.is_empty())
}

/// Names in the readings that aren't a maker's. They travel in English and are translated where they are shown.
pub const NAMES: &[&str] = &[
    key("Core"), key("Hot spot"), key("Memory junction"), key("Fan"), key("Fan {n}"), key("Fan {n} speed"), key("Load"), key("Memory"), key("Drives"), key("Drive {n}"), key("Fans"),
    key("Fan control level"), key("Motherboard"), key("Motherboard fans"), key("CMOS battery"), key("CPU package"), key("CPU_Opt fan"),
    // The two plain themes; the other eight keep their Japanese names.
    key("Dark"), key("Light"),
    // The parts of a device.
    key("Board"), key("Board strip {n}"), key("Header {n}"), key("Port {n}"), key("Channel {n}"),
];

