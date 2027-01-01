//! NVIDIA GPU I2C through nvapi64.dll (no driver needed). Mirrors OpenRGB's i2c_smbus_nvapi:
//! port 1 (where RGB controllers sit), 8-bit device address = 7-bit address << 1, default speed.

use crate::smbus::{Bus, BusInfo, BusKind};
use std::ffi::c_void;
use std::sync::OnceLock;

type QueryInterface = unsafe extern "C" fn(u32) -> *mut c_void;
type Initialize = unsafe extern "C" fn() -> i32;
type EnumPhysicalGpus = unsafe extern "C" fn(*mut *mut c_void, *mut i32) -> i32;
type GetPciIdentifiers = unsafe extern "C" fn(*mut c_void, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
type I2cXfer = unsafe extern "C" fn(*mut c_void, *mut I2cInfoV3, *mut u32) -> i32;
type GetThermalSettings = unsafe extern "C" fn(*mut c_void, u32, *mut ThermalSettingsV2) -> i32;
type GetThermalSensors = unsafe extern "C" fn(*mut c_void, *mut ThermalSensors) -> i32;
type GetTachReading = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type GetDynamicPstates = unsafe extern "C" fn(*mut c_void, *mut DynamicPstates) -> i32;
type GetFullName = unsafe extern "C" fn(*mut c_void, *mut u8) -> i32;
type GetFanCoolersStatus = unsafe extern "C" fn(*mut c_void, *mut FanCoolersStatus) -> i32;

/// NV_GPU_CLIENT_FAN_COOLERS_STATUS (v1): per fan RPM and level (%), how RTX cards report fans.
#[repr(C)]
struct FanCoolersStatus {
    version: u32,
    count: u32,
    reserved: [u64; 4],
    items: [FanCooler; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FanCooler {
    cooler_id: u32,
    current_rpm: u32,
    current_min_level: u32,
    current_max_level: u32,
    current_level: u32,
    reserved: [u32; 8],
}

/// NV_GPU_THERMAL_SENSORS (undocumented, v2): temperatures in 1/256 °C for the sensors in `mask`.
#[repr(C)]
struct ThermalSensors {
    version: u32,
    mask: u32,
    reserved: [i32; 8],
    temperatures: [i32; 32],
}

/// NV_GPU_DYNAMIC_PSTATES_INFO_EX: utilization[0] is the graphics engine.
#[repr(C)]
#[derive(Default)]
struct DynamicPstates {
    version: u32,
    flags: u32,
    utilization: [(u32, u32); 8],
}

/// One reading of an NVIDIA GPU's sensors.
#[derive(Debug, Clone, Default)]
pub struct GpuSensors {
    pub name: String,
    pub core_c: Option<f32>,
    pub hotspot_c: Option<f32>,
    pub memory_junction_c: Option<f32>,
    pub fan_rpm: Option<u32>,
    /// Per fan (RPM, %), from the fan coolers interface (RTX); empty when the driver lacks it.
    pub fans: Vec<(u32, u32)>,
    pub load_pct: Option<f32>,
}

/// NV_GPU_THERMAL_SETTINGS_V2.
#[repr(C)]
#[derive(Default)]
struct ThermalSensor {
    controller: u32,
    default_min: i32,
    default_max: i32,
    current: i32,
    target: u32,
}

#[repr(C)]
#[derive(Default)]
struct ThermalSettingsV2 {
    version: u32,
    count: u32,
    sensor: [ThermalSensor; 3],
}

/// NV_I2C_INFO_V3.
#[repr(C)]
struct I2cInfoV3 {
    version: u32,
    display_mask: u32,
    is_ddc_port: u8,
    i2c_dev_address: u8,
    i2c_reg_address: *mut u8,
    reg_addr_size: u32,
    data: *mut u8,
    size: u32,
    i2c_speed: u32,
    i2c_speed_khz: u32,
    port_id: u8,
    is_port_id_set: u32,
}

struct Api {
    init: Initialize,
    enum_gpus: EnumPhysicalGpus,
    pci_ids: GetPciIdentifiers,
    write: I2cXfer,
    read: I2cXfer,
    thermal: Option<GetThermalSettings>,
    thermal_sensors: Option<GetThermalSensors>,
    tach: Option<GetTachReading>,
    pstates: Option<GetDynamicPstates>,
    full_name: Option<GetFullName>,
    fan_coolers: Option<GetFanCoolersStatus>,
}

/// True at most once every 30 s per gate: paces retries of things that failed.
fn retry_due(gate: &std::sync::Mutex<Option<std::time::Instant>>) -> bool {
    let mut last = gate.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(30)) {
        return false;
    }
    *last = Some(std::time::Instant::now());
    true
}

/// NVAPI, once it has loaded. A failed load (driver still starting at logon, or mid-update) is
/// tried again later rather than remembered for the life of the service.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Api> = OnceLock::new();
    static GATE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    if let Some(a) = API.get() {
        return Some(a);
    }
    if !retry_due(&GATE) {
        return None;
    }
    let loaded = unsafe { load() }?;
    Some(API.get_or_init(|| loaded))
}

unsafe fn load() -> Option<Api> {
    unsafe {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
        let lib = LoadLibraryA(c"nvapi64.dll".as_ptr().cast());
        if lib.is_null() {
            return None;
        }
        let qi: QueryInterface = std::mem::transmute(GetProcAddress(lib, c"nvapi_QueryInterface".as_ptr().cast())?);
        let get = |id: u32| {
            let p = qi(id);
            (!p.is_null()).then_some(p)
        };
        let init: Initialize = std::mem::transmute(get(0x0150E828)?);
        if init() != 0 {
            return None;
        }
        Some(Api {
            init,
            enum_gpus: std::mem::transmute(get(0xE5AC921F)?),
            pci_ids: std::mem::transmute(get(0x2DDFB66E)?),
            write: std::mem::transmute(get(0x283AC65A)?),
            read: std::mem::transmute(get(0x4D7B0709)?),
            thermal: get(0xE3640A56).map(|p| std::mem::transmute::<*mut c_void, GetThermalSettings>(p)),
            thermal_sensors: get(0x65FE3AAD).map(|p| std::mem::transmute::<*mut c_void, GetThermalSensors>(p)),
            tach: get(0x5F608315).map(|p| std::mem::transmute::<*mut c_void, GetTachReading>(p)),
            pstates: get(0x60DED2ED).map(|p| std::mem::transmute::<*mut c_void, GetDynamicPstates>(p)),
            full_name: get(0xCEEE8E9F).map(|p| std::mem::transmute::<*mut c_void, GetFullName>(p)),
            fan_coolers: get(0x35AED5E8).map(|p| std::mem::transmute::<*mut c_void, GetFanCoolersStatus>(p)),
        })
    }
}

/// Core temperature in °C of every NVIDIA GPU (no elevation needed).
pub fn gpu_temps() -> Vec<f32> {
    let Some(api) = api() else { return vec![] };
    let Some(thermal) = api.thermal else { return vec![] };
    let mut handles = [std::ptr::null_mut::<c_void>(); 64];
    let mut count = 0i32;
    if unsafe { (api.enum_gpus)(handles.as_mut_ptr(), &mut count) } != 0 {
        // The driver went away under us (update, reset): ask NVAPI to start again, now and then.
        static GATE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        if retry_due(&GATE) {
            unsafe { (api.init)() };
        }
        return vec![];
    }
    handles[..count.clamp(0, 64) as usize]
        .iter()
        .filter_map(|&h| {
            let mut t = ThermalSettingsV2 { version: std::mem::size_of::<ThermalSettingsV2>() as u32 | (2 << 16), ..Default::default() };
            // Sensor index 15 = NVAPI_THERMAL_TARGET_ALL; sensor[0] is the GPU core.
            let ok = unsafe { thermal(h, 15, &mut t) } == 0 && t.count > 0;
            ok.then_some(t.sensor[0].current as f32)
        })
        .collect()
}

/// Every sensor of every NVIDIA GPU. Hot spot and memory junction use the same undocumented
/// call and per-generation slots as LibreHardwareMonitor (RTX 40: slots 1 and 7).
pub fn gpu_sensors() -> Vec<GpuSensors> {
    let Some(api) = api() else { return vec![] };
    let mut handles = [std::ptr::null_mut::<c_void>(); 64];
    let mut count = 0i32;
    if unsafe { (api.enum_gpus)(handles.as_mut_ptr(), &mut count) } != 0 {
        return vec![];
    }
    handles[..count.clamp(0, 64) as usize]
        .iter()
        .enumerate()
        .map(|(i, &h)| {
            let mut s = GpuSensors::default();
            if let Some(f) = api.full_name {
                let mut buf = [0u8; 64];
                if unsafe { f(h, buf.as_mut_ptr()) } == 0 {
                    s.name = String::from_utf8_lossy(&buf[..buf.iter().position(|&b| b == 0).unwrap_or(64)]).into_owned();
                }
            }
            if let Some(f) = api.thermal {
                let mut t = ThermalSettingsV2 { version: std::mem::size_of::<ThermalSettingsV2>() as u32 | (2 << 16), ..Default::default() };
                if unsafe { f(h, 15, &mut t) } == 0 && t.count > 0 {
                    s.core_c = Some(t.sensor[0].current as f32);
                }
            }
            if let (Some(f), Some(mask)) = (api.thermal_sensors, thermal_mask(api, i, h)) {
                let mut t = ThermalSensors { version: std::mem::size_of::<ThermalSensors>() as u32 | (2 << 16), mask, reserved: [0; 8], temperatures: [0; 32] };
                if unsafe { f(h, &mut t) } == 0 {
                    let c = |slot: usize| Some(t.temperatures[slot] as f32 / 256.0).filter(|v| *v > 0.0);
                    if s.name.contains("RTX 50") {
                        s.memory_junction_c = c(2);
                    } else if s.name.contains("RTX 40") {
                        (s.hotspot_c, s.memory_junction_c) = (c(1), c(7));
                    } else {
                        (s.hotspot_c, s.memory_junction_c) = (c(1), c(9));
                    }
                }
            }
            if let Some(f) = api.fan_coolers {
                let mut st = FanCoolersStatus {
                    version: std::mem::size_of::<FanCoolersStatus>() as u32 | (1 << 16),
                    count: 0,
                    reserved: [0; 4],
                    items: [FanCooler::default(); 32],
                };
                if unsafe { f(h, &mut st) } == 0 {
                    s.fans = st.items[..(st.count as usize).min(32)].iter().map(|c| (c.current_rpm, c.current_level)).collect();
                }
            }
            if let Some(f) = api.tach {
                let mut rpm = 0u32;
                if unsafe { f(h, &mut rpm) } == 0 {
                    s.fan_rpm = Some(rpm);
                }
            }
            if let Some(f) = api.pstates {
                let mut p = DynamicPstates { version: std::mem::size_of::<DynamicPstates>() as u32 | (1 << 16), ..Default::default() };
                if unsafe { f(h, &mut p) } == 0 && p.utilization[0].0 != 0 {
                    s.load_pct = Some(p.utilization[0].1 as f32);
                }
            }
            s
        })
        .collect()
}

/// The widest sensor mask the GPU accepts (all bits below the first rejected one), found once per GPU.
fn thermal_mask(api: &Api, index: usize, h: *mut c_void) -> Option<u32> {
    static MASKS: std::sync::Mutex<Vec<Option<u32>>> = std::sync::Mutex::new(Vec::new());
    let mut masks = MASKS.lock().unwrap_or_else(|e| e.into_inner());
    if masks.len() <= index {
        masks.resize(index + 1, None);
    }
    if masks[index].is_none() {
        let f = api.thermal_sensors?;
        let mut mask = 0u32;
        for bit in 0..32 {
            let m = 1u32 << bit;
            let mut t = ThermalSensors { version: std::mem::size_of::<ThermalSensors>() as u32 | (2 << 16), mask: m, reserved: [0; 8], temperatures: [0; 32] };
            if unsafe { f(h, &mut t) } != 0 {
                break;
            }
            mask = (m << 1).wrapping_sub(1);
        }
        masks[index] = Some(mask).filter(|m| *m != 0);
    }
    masks[index]
}

pub struct NvapiBus {
    handle: usize,
    info: BusInfo,
    api: &'static Api,
}

/// One bus per NVIDIA GPU.
pub fn buses() -> Vec<NvapiBus> {
    let Some(api) = api() else { return vec![] };
    let mut handles = [std::ptr::null_mut::<c_void>(); 64];
    let mut count = 0i32;
    if unsafe { (api.enum_gpus)(handles.as_mut_ptr(), &mut count) } != 0 {
        return vec![];
    }
    (0..count.clamp(0, 64) as usize)
        .filter_map(|i| {
            let h = handles[i];
            let (mut dev, mut sub, mut rev, mut ext) = (0u32, 0u32, 0u32, 0u32);
            if unsafe { (api.pci_ids)(h, &mut dev, &mut sub, &mut rev, &mut ext) } != 0 {
                return None;
            }
            Some(NvapiBus {
                handle: h as usize,
                api,
                info: BusInfo {
                    name: format!("NVIDIA NvAPI I2C on GPU {i}"),
                    kind: BusKind::Nvidia,
                    vendor: (dev & 0xffff) as u16,
                    device: (dev >> 16) as u16,
                    sub_vendor: (sub & 0xffff) as u16,
                    sub_device: (sub >> 16) as u16,
                    port: 1,
                },
            })
        })
        .collect()
}

impl NvapiBus {
    /// One NVAPI transfer. `reg` = one register byte sent before the data, or none.
    /// Returns the byte count the driver reports (reads) on success.
    fn xfer(&self, write: bool, addr: u8, reg: Option<u8>, data: &mut [u8]) -> Result<usize, i32> {
        let mut reg_byte = reg.unwrap_or(0);
        let mut info = I2cInfoV3 {
            version: std::mem::size_of::<I2cInfoV3>() as u32 | (3 << 16),
            display_mask: 0,
            is_ddc_port: 0,
            i2c_dev_address: addr << 1,
            i2c_reg_address: if reg.is_some() { &mut reg_byte } else { std::ptr::null_mut() },
            reg_addr_size: reg.is_some() as u32,
            data: data.as_mut_ptr(),
            size: data.len() as u32,
            i2c_speed: 0xFFFF,
            i2c_speed_khz: 0,
            port_id: 1,
            is_port_id_set: 1,
        };
        let mut unknown = 0u32;
        let f = if write { self.api.write } else { self.api.read };
        match unsafe { f(self.handle as *mut c_void, &mut info, &mut unknown) } {
            0 => Ok(info.size as usize),
            e => Err(e.min(-1)),
        }
    }
}

impl Bus for NvapiBus {
    fn info(&self) -> &BusInfo {
        &self.info
    }

    /// NVAPI can't issue a quick command (OpenRGB doesn't either).
    fn write_quick(&mut self, _addr: u8) -> Result<(), i32> {
        Err(-1)
    }

    fn read_byte(&mut self, addr: u8) -> Result<u8, i32> {
        let mut b = [0u8];
        self.xfer(false, addr, None, &mut b)?;
        Ok(b[0])
    }

    fn read_byte_data(&mut self, addr: u8, reg: u8) -> Result<u8, i32> {
        let mut b = [0u8];
        self.xfer(false, addr, Some(reg), &mut b)?;
        Ok(b[0])
    }

    fn write_byte_data(&mut self, addr: u8, reg: u8, val: u8) -> Result<(), i32> {
        self.xfer(true, addr, Some(reg), &mut [val]).map(drop)
    }

    fn read_word_data(&mut self, addr: u8, reg: u8) -> Result<u16, i32> {
        let mut b = [0u8; 2];
        self.xfer(false, addr, Some(reg), &mut b)?;
        Ok(u16::from_le_bytes(b))
    }

    fn write_word_data(&mut self, addr: u8, reg: u8, val: u16) -> Result<(), i32> {
        self.xfer(true, addr, Some(reg), &mut val.to_le_bytes()).map(drop)
    }

    fn write_i2c_block(&mut self, addr: u8, reg: u8, data: &[u8]) -> Result<(), i32> {
        self.xfer(true, addr, Some(reg), &mut data.to_vec()).map(drop)
    }

    fn read_i2c_block(&mut self, addr: u8, reg: u8, len: usize) -> Result<Vec<u8>, i32> {
        let mut b = vec![0u8; len];
        let n = self.xfer(false, addr, Some(reg), &mut b)?;
        b.truncate(n.min(len));
        Ok(b)
    }

    fn i2c_write(&mut self, addr: u8, data: &[u8]) -> Result<(), i32> {
        self.xfer(true, addr, None, &mut data.to_vec()).map(drop)
    }

    fn i2c_read(&mut self, addr: u8, len: usize) -> Result<Vec<u8>, i32> {
        let mut b = vec![0u8; len];
        let n = self.xfer(false, addr, None, &mut b)?;
        b.truncate(n.min(len));
        Ok(b)
    }
}
