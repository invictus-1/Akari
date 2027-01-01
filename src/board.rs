//! Motherboard monitoring chips, read through PawnIO (needs the service elevated):
//!
//! * Nuvoton NCT6799D Super I/O (LpcIO module): temperatures, voltages, fan headers. Detection
//!   (once) uses the standard sequence LibreHardwareMonitor and Linux nct6775 use: enter config
//!   mode (0x87 0x87), select the HWM logical device (0x07 = 0x0B), read its base (0x60), exit
//!   (0xAA). After that, each value is a bank/index select plus a read, under the system ISA-bus
//!   mutex shared with HWiNFO / LibreHardwareMonitor.
//! * ASUS embedded controller (LpcACPIEC module): CPU, CPU package, motherboard, VRM, T_Sensor
//!   temperatures and the CPU_Opt fan (Linux asus-ec-sensors / LibreHardwareMonitor, AMD 600
//!   family). Bank 0 only, read only when someone is looking at sensors, and skipped whenever
//!   another program left the EC on a different bank. Nothing is ever written to an EC register.

use crate::pawnio::{Module, SystemMutex};
use crate::sensors::Reading;
use std::time::Duration;

const LPC_IO: &[u8] = include_bytes!("../modules/LpcIO.bin");
const LPC_ACPI_EC: &[u8] = include_bytes!("../modules/LpcACPIEC.bin");

/// NCT6799 temperature source codes (Linux nct6799_temp_label).
const SOURCES: [&str; 32] = [
    "", "SYSTIN", "CPUTIN", "AUXTIN0", "AUXTIN1", "AUXTIN2", "AUXTIN3", "AUXTIN4", "SMBUSMASTER 0", "SMBUSMASTER 1",
    "Virtual_TEMP", "Virtual_TEMP", "", "AUXTIN5", "", "", "PECI Agent 0", "PECI Agent 1", "PCH_CHIP_CPU_MAX_TEMP",
    "PCH_CHIP_TEMP", "PCH_CPU_TEMP", "PCH_MCH_TEMP", "Agent0 Dimm0", "Agent0 Dimm1", "Agent1 Dimm0", "Agent1 Dimm1",
    "BYTE_TEMP0", "BYTE_TEMP1", "PECI/TSI Agent 0 Calibration", "PECI/TSI Agent 1 Calibration", "", "Virtual_TEMP",
];

/// The board's names for some sources (LibreHardwareMonitor's ROG STRIX X670E config).
fn source_name(src: usize) -> String {
    match src {
        16 => "CPU (PECI)".into(),
        // AMD boards report the CPU through TSI on the "Agent 0 Calibration" source.
        28 => "CPU (TSI)".into(),
        2 => "VRM (CPUTIN)".into(),
        1 => "Motherboard (SYSTIN)".into(),
        s => SOURCES.get(s).copied().unwrap_or("").to_string(),
    }
}

/// Monitored temperature slots: (value register, half-degree register, half bit, source select).
const TEMPS: [(u16, u16, u8, u16); 8] = [
    (0x073, 0x074, 7, 0x100),
    (0x075, 0x076, 7, 0x200),
    (0x077, 0x078, 7, 0x300),
    (0x079, 0x07A, 7, 0x800),
    (0x07B, 0x07C, 7, 0x900),
    (0x07D, 0x07E, 7, 0xA00),
    (0x4A0, 0x49E, 6, 0xB00),
    (0x4A2, 0x4A1, 7, 0xC00),
];

/// Fan headers: 16-bit RPM registers (Linux NCT6779_REG_FAN, used for the NCT679x family).
const FANS: [u16; 7] = [0x4C0, 0x4C2, 0x4C4, 0x4C6, 0x4C8, 0x4CA, 0x4CE];

/// Voltages: (index into 0x480.., name, multiplier) — LibreHardwareMonitor's X670E-E config.
/// Vcore and CPU termination are left out: LHM marks their scaling as wrong on this board.
const VOLTS: [(u16, &str, f32); 6] = [
    (1, "+5V", 5.0),
    (2, "AVCC", 2.0),
    (3, "+3.3V", 2.0),
    (4, "+12V", 12.0),
    (7, "+3V standby", 2.0),
    (8, "CMOS battery", 2.0),
];

/// The mainboard's name as Windows knows it.
fn board_name() -> String {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS")
        .and_then(|k| k.get_value("BaseBoardProduct"))
        .unwrap_or_default()
}

/// Whether we know which fan is on which channel of this board. The same chip sits on many boards
/// that are wired differently, so a fan is only ever steered on a board somebody has tried.
fn headers_known(board: &str) -> bool {
    board.trim().to_uppercase().starts_with("ROG STRIX X670E-E ")
}

/// Whether Akari can steer the AIO_PUMP header here.
pub fn pump_known() -> bool {
    headers_known(&board_name())
}

/// Fan header names of the ROG STRIX X670E-E. Others keep a neutral "Header n".
fn header_name(i: usize, known: bool) -> String {
    match i {
        _ if !known => format!("Header {}", i + 1),
        1 => "CPU_FAN".into(),
        6 => "AIO_PUMP".into(),
        _ => format!("Header {}", i + 1),
    }
}

pub struct SuperIo {
    m: Module,
    mutex: SystemMutex,
    base: u16,
    slot: u64,
    port: u64,
    pub chip: String,
}

impl SuperIo {
    pub fn open() -> Result<Self, String> {
        Self::open_on(&board_name())
    }

    /// Looking for the chip already means writing to two ports, and nobody knows what sits behind them on
    /// another board, least of all on a laptop. So nothing is sent there but on a board that was tried.
    fn open_on(board: &str) -> Result<Self, String> {
        if !headers_known(board) {
            return Err(format!("the sensor chip of '{board}' isn't known, so it is left alone"));
        }
        let m = Module::open(LPC_IO, "LpcIO")?;
        let mutex = SystemMutex::open(r"Global\Access_ISABUS.HTP.Method").ok_or("could not open the ISA bus mutex")?;
        for (slot, port) in [(0u64, 0x2Eu64), (1, 0x4E)] {
            let found = mutex.with(|| -> Option<(u16, u16)> {
                m.exec("ioctl_select_slot", &[slot], 0).ok()?;
                // Enter config mode, look around, and leave it again whatever happened in between:
                // a chip left in config mode answers nothing else until the next reboot.
                let found = (|| {
                    m.exec("ioctl_pio_outb", &[port, 0x87], 0).ok()?;
                    m.exec("ioctl_pio_outb", &[port, 0x87], 0).ok()?;
                    let id = m.exec("ioctl_superio_inb", &[0x20], 1).ok()?[0] as u16;
                    let rev = m.exec("ioctl_superio_inb", &[0x21], 1).ok()?[0] as u16;
                    let chip = (id << 8) | rev;
                    let mut base = None;
                    if chip & 0xFFF8 == 0xD800 {
                        // NCT6799D / NCT6701D: find the HWM logical device's base address.
                        if m.exec("ioctl_find_bars", &[], 0).is_ok() && m.exec("ioctl_superio_outb", &[0x07, 0x0B], 0).is_ok() {
                            let a = m.exec("ioctl_superio_inw", &[0x60], 1).ok().map(|v| v[0] as u16);
                            std::thread::sleep(Duration::from_millis(1));
                            let b = m.exec("ioctl_superio_inw", &[0x60], 1).ok().map(|v| v[0] as u16);
                            base = a.filter(|&a| Some(a) == b && a >= 0x100 && a & 0xF007 == 0);
                        }
                    }
                    base.map(|b| (b, chip))
                })();
                let _ = m.exec("ioctl_pio_outb", &[port, 0xAA], 0);
                found
            });
            if let Some((base, chip)) = found {
                let s = Self { m, mutex, base, slot, port, chip: format!("NCT6799 (ID 0x{chip:04X}) at 0x{base:03X}") };
                if s.vendor_ok() {
                    return Ok(s);
                }
                // After a cold boot ASUS firmware locks the monitoring I/O space; clear the lock bit
                // (LDN 0x0B, CR 0x28 bit 4) as LibreHardwareMonitor and Linux nct6775 do, then retry.
                s.unlock_io_space(slot, port);
                if s.vendor_ok() {
                    return Ok(s);
                }
                return Err(format!("{} did not identify as Nuvoton", s.chip));
            }
        }
        Err("no supported Nuvoton Super I/O found".into())
    }

    /// Clears the HWM "I/O space lock" (CR 0x28 bit 4 of logical device 0x0B) if it's set.
    /// Selecting the slot resets the module's allowed ports, so the BARs are found again here.
    fn unlock_io_space(&self, slot: u64, port: u64) {
        self.mutex.with(|| {
            let m = &self.m;
            if m.exec("ioctl_select_slot", &[slot], 0).is_err() {
                return;
            }
            let _ = m.exec("ioctl_pio_outb", &[port, 0x87], 0);
            let _ = m.exec("ioctl_pio_outb", &[port, 0x87], 0);
            let _ = m.exec("ioctl_find_bars", &[], 0);
            if m.exec("ioctl_superio_outb", &[0x07, 0x0B], 0).is_ok()
                && let Ok(v) = m.exec("ioctl_superio_inb", &[0x28], 1)
            {
                let v = v[0];
                if v & 0x10 != 0 {
                    let _ = m.exec("ioctl_superio_outb", &[0x28, v & !0x10], 0);
                    println!("Super I/O: cleared the monitoring I/O space lock");
                }
            }
            let _ = m.exec("ioctl_pio_outb", &[port, 0xAA], 0);
        });
    }

    /// One banked register read: index 0x4E = bank, then register, then data.
    fn read(&self, addr: u16) -> Option<u8> {
        let (bank, reg) = ((addr >> 8) as u64, (addr & 0xFF) as u64);
        let (idx, data) = (self.base as u64 + 5, self.base as u64 + 6);
        self.m.exec("ioctl_pio_outb", &[idx, 0x4E], 0).ok()?;
        self.m.exec("ioctl_pio_outb", &[data, bank], 0).ok()?;
        self.m.exec("ioctl_pio_outb", &[idx, reg], 0).ok()?;
        Some(self.m.exec("ioctl_pio_inb", &[data], 1).ok()?[0] as u8)
    }

    /// One banked register write (same framing as `read`).
    fn write(&self, addr: u16, value: u8) -> Option<()> {
        let (bank, reg) = ((addr >> 8) as u64, (addr & 0xFF) as u64);
        let (idx, data) = (self.base as u64 + 5, self.base as u64 + 6);
        self.m.exec("ioctl_pio_outb", &[idx, 0x4E], 0).ok()?;
        self.m.exec("ioctl_pio_outb", &[data, bank], 0).ok()?;
        self.m.exec("ioctl_pio_outb", &[idx, reg], 0).ok()?;
        self.m.exec("ioctl_pio_outb", &[data, value as u64], 0).ok().map(drop)
    }

    /// The firmware can lock the monitoring I/O space again (after sleep, for one); unlock it if so.
    fn ensure_unlocked(&self) -> bool {
        if self.vendor_ok() {
            return true;
        }
        self.unlock_io_space(self.slot, self.port);
        self.vendor_ok()
    }

    fn vendor_ok(&self) -> bool {
        self.mutex.with(|| matches!((self.read(0x804F), self.read(0x004F)), (Some(0x5C), Some(0xA3))))
    }

    pub fn readings(&self) -> Vec<Reading> {
        let mut out = vec![];
        let r = |label: String, value: f32, unit: &'static str| Reading { group: "Motherboard".into(), label, value, unit };
        self.mutex.with(|| {
            let mut seen = [false; 32];
            for &(reg, half_reg, bit, sel) in &TEMPS {
                let (Some(v), Some(h), Some(s)) = (self.read(reg), self.read(half_reg), self.read(sel)) else { continue };
                let src = (s & 0x1F) as usize;
                let t = (((v as i8 as i32) << 1) | ((h >> bit) & 1) as i32) as f32 * 0.5;
                if src == 0 || seen[src] || !(-55.0..=125.0).contains(&t) || source_name(src).is_empty() {
                    continue;
                }
                seen[src] = true;
                out.push(r(source_name(src), t, "°C"));
            }
            let vbat_ok = self.read(0x05D).is_some_and(|v| v & 1 != 0);
            for &(i, name, mult) in &VOLTS {
                if i == 8 && !vbat_ok {
                    continue;
                }
                if let Some(v) = self.read(0x480 + i) {
                    out.push(r(name.into(), v as f32 * 0.008 * mult, "V"));
                }
            }
            for (i, &reg) in FANS.iter().enumerate() {
                if let (Some(hi), Some(lo)) = (self.read(reg), self.read(reg + 1)) {
                    let rpm = ((hi as u16) << 8) | lo as u16;
                    if rpm < 20000 {
                        out.push(Reading { group: "Motherboard fans".into(), label: header_name(i, pump_known()), value: rpm as f32, unit: "rpm" });
                    }
                }
            }
        });
        out
    }
}

/// NCT679x fan control registers per channel (LibreHardwareMonitor Nct677X, NCT6797D–6799D):
/// mode (0 = manual, anything else = the BIOS's smart-fan mode) and the PWM command (0–255).
const FAN_MODE_REG: [u16; 7] = [0x102, 0x202, 0x302, 0x802, 0x902, 0xA02, 0xB02];
const FAN_COMMAND_REG: [u16; 7] = [0x109, 0x209, 0x309, 0x809, 0x909, 0xA09, 0xB09];
/// The AIO_PUMP header on the ROG STRIX X670E-E (see `headers_known`).
pub const AIO_PUMP_CHANNEL: usize = 6;

fn header_file(ch: usize) -> std::path::PathBuf {
    crate::config::dir().join(format!("bios-fan-header-{}.json", ch + 1))
}

/// From the header's state file: the BIOS's own (mode, command) as last seen, and whether Akari
/// holds the header right now.
fn read_header_state(ch: usize) -> (Option<(u8, u8)>, bool) {
    let Some(v) = std::fs::read_to_string(header_file(ch)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
        return (None, false);
    };
    let bios = (|| Some((v["mode"].as_u64()? as u8, v["command"].as_u64()? as u8)))().filter(|b: &(u8, u8)| b.0 != 0);
    // Files from before the flag existed were only ever written when Akari took the header.
    (bios, v["held"].as_bool().unwrap_or(true))
}

fn write_header_state(ch: usize, bios: Option<(u8, u8)>, held: bool) -> bool {
    let _ = std::fs::create_dir_all(crate::config::dir());
    let mut v = serde_json::json!({ "held": held });
    if let Some((mode, command)) = bios {
        v["mode"] = mode.into();
        v["command"] = command.into();
    }
    crate::config::write_atomic(&header_file(ch), &v.to_string()).is_ok()
}

/// Hands a header back to the BIOS if Akari left it in manual mode and nothing drives it any more:
/// AIO fan control was switched off, fan control could not start, or Akari is stopping for good.
/// Without this the header would sit at its last duty whatever the temperature did. False when
/// it is ours and couldn't be handed back.
pub fn release_header_if_held(ch: usize) -> bool {
    if !read_header_state(ch).1 {
        return true;
    }
    match HeaderControl::open(ch) {
        // Otherwise opening found the BIOS already in charge, and cleared the flag.
        Ok(h) => !h.marked.get() || h.restore(),
        Err(_) => false,
    }
}

/// Takes one fan header over from the BIOS and hands it back, as LibreHardwareMonitor does:
/// save mode + command, write mode 0 and a duty; to restore, write the saved values back. The
/// BIOS's values are also kept in a file, so a hand-back after an Akari restart (when the header
/// is already in manual mode) still restores the BIOS curve rather than Akari's last duty. The
/// file also says whether Akari holds the header, so a later start can hand it back if needed.
pub struct HeaderControl {
    sio: SuperIo,
    ch: usize,
    bios: Option<(u8, u8)>,
    /// The state file says "held by Akari".
    marked: std::cell::Cell<bool>,
}

impl HeaderControl {
    pub fn open(ch: usize) -> Result<Self, String> {
        if ch >= FAN_MODE_REG.len() {
            return Err(format!("no fan channel {ch}"));
        }
        let board = board_name();
        if !headers_known(&board) {
            return Err(format!("fan headers of '{board}' aren't known, so they are left alone"));
        }
        let sio = SuperIo::open()?;
        let now = sio.mutex.with(|| Some((sio.read(FAN_MODE_REG[ch])?, sio.read(FAN_COMMAND_REG[ch])?))).ok_or("could not read the header's mode")?;
        let (saved, held) = read_header_state(ch);
        let bios = if now.0 != 0 {
            // The BIOS is in charge right now: remember how.
            if saved != Some(now) || held {
                write_header_state(ch, Some(now), false);
            }
            Some(now)
        } else {
            // Already manual (Akari held it across a restart): use what was saved before.
            saved
        };
        Ok(Self { sio, ch, bios, marked: std::cell::Cell::new(now.0 == 0 && held) })
    }

    /// Manual mode at `duty` (0–255).
    pub fn set(&self, duty: u8) -> bool {
        // Say so in the state file first: if Akari dies right after, the next start still knows. Where
        // that can't be written, the header stays with the BIOS.
        if !self.marked.get() {
            if !write_header_state(self.ch, self.bios, true) {
                return false;
            }
            self.marked.set(true);
        }
        self.sio.mutex.with(|| {
            self.sio.write(FAN_MODE_REG[self.ch], 0).is_some() && self.sio.write(FAN_COMMAND_REG[self.ch], duty).is_some()
        })
    }

    /// Whether the header is still in manual mode at `duty`. `None` when it can't be read.
    /// Firmware (resume from sleep, ASUS services) can quietly take a header back.
    pub fn holding(&self, duty: u8) -> Option<(bool, u8)> {
        if !self.sio.ensure_unlocked() {
            return None;
        }
        let (mode, command) = self.sio.mutex.with(|| Some((self.sio.read(FAN_MODE_REG[self.ch])?, self.sio.read(FAN_COMMAND_REG[self.ch])?)))?;
        Some((mode == 0 && command == duty, mode))
    }

    /// Back to the BIOS's own control. If its settings were never seen, full speed instead.
    /// True when the registers were written.
    pub fn restore(&self) -> bool {
        self.sio.ensure_unlocked();
        let done = self.sio.mutex.with(|| match self.bios {
            Some((mode, command)) => {
                self.sio.write(FAN_MODE_REG[self.ch], mode).is_some() && self.sio.write(FAN_COMMAND_REG[self.ch], command).is_some()
            }
            None => self.sio.write(FAN_COMMAND_REG[self.ch], 255).is_some(),
        });
        if done {
            self.marked.set(false);
            write_header_state(self.ch, self.bios, false);
        }
        done
    }
}

pub struct AsusEc {
    m: Module,
    mutex: SystemMutex,
}

const EC_DATA: u64 = 0x62;
const EC_CMD: u64 = 0x66;
const EC_OBF: u64 = 0x01;
const EC_IBF: u64 = 0x02;
const EC_READ: u64 = 0x80;

impl AsusEc {
    /// Only on boards whose register map is known (ROG STRIX X670E, AMD 600 family).
    pub fn open() -> Result<Self, String> {
        let board = board_name();
        if !board.to_uppercase().contains("ROG STRIX X670E") {
            return Err(format!("no ASUS EC map for '{board}'"));
        }
        let m = Module::open(LPC_ACPI_EC, "LpcACPIEC")?;
        let mutex = SystemMutex::open(r"Global\Access_EC").ok_or("could not open the EC mutex")?;
        Ok(Self { m, mutex })
    }

    fn status(&self) -> Option<u64> {
        self.m.exec("ioctl_pio_read", &[EC_CMD], 1).ok().map(|v| v[0])
    }

    /// Waits for `done(status)`, up to ~5 ms (LibreHardwareMonitor: 50 spins × 5 retries).
    fn wait(&self, done: impl Fn(u64) -> bool) -> bool {
        for _ in 0..5 {
            for _ in 0..50 {
                if self.status().is_some_and(&done) {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }

    /// The standard ACPI EC read: command 0x80, the register index, then the data byte.
    fn read_byte(&self, reg: u8) -> Option<u8> {
        if !self.wait(|s| s & EC_IBF == 0) {
            return None;
        }
        self.m.exec("ioctl_pio_write", &[EC_CMD, EC_READ], 0).ok()?;
        if !self.wait(|s| s & EC_IBF == 0) {
            return None;
        }
        self.m.exec("ioctl_pio_write", &[EC_DATA, reg as u64], 0).ok()?;
        // ASUS ECs sometimes never raise OBF; LibreHardwareMonitor accepts IBF clearing instead.
        if !self.wait(|s| s & EC_OBF != 0) && !self.wait(|s| s & EC_IBF == 0) {
            return None;
        }
        self.m.exec("ioctl_pio_read", &[EC_DATA], 1).ok().map(|v| v[0] as u8)
    }

    pub fn readings(&self) -> Vec<Reading> {
        self.mutex.with(|| {
            // Bank register 0xFF: only read when the EC is already on bank 0 (never switch banks).
            if self.read_byte(0xFF) != Some(0) {
                return vec![];
            }
            let mut out = vec![];
            let temp = |label: &str, reg: u8, out: &mut Vec<Reading>| {
                if let Some(v) = self.read_byte(reg) {
                    let t = v as i8 as f32;
                    if ![-62.0, -60.0, -40.0].contains(&t) && (-40.0..=125.0).contains(&t) {
                        out.push(Reading { group: "Motherboard (ASUS EC)".into(), label: label.into(), value: t, unit: "°C" });
                    }
                }
            };
            temp("CPU", 0x30, &mut out);
            temp("CPU package", 0x31, &mut out);
            temp("Motherboard", 0x32, &mut out);
            temp("VRM", 0x33, &mut out);
            temp("T_Sensor", 0x36, &mut out);
            if let (Some(hi), Some(lo)) = (self.read_byte(0xB0), self.read_byte(0xB1)) {
                let rpm = ((hi as u16) << 8) | lo as u16;
                if rpm < 20000 {
                    out.push(Reading { group: "Motherboard (ASUS EC)".into(), label: "CPU_Opt fan".into(), value: rpm as f32, unit: "rpm" });
                }
            }
            out
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{SuperIo, headers_known};

    #[test]
    fn fans_are_steered_only_on_the_board_that_was_tried() {
        assert!(headers_known("ROG STRIX X670E-E GAMING WIFI"));
        for other in ["", "ROG STRIX X670E-F GAMING WIFI", "ROG STRIX X670E-A GAMING WIFI", "ROG STRIX X670E-E-E", "ROG STRIX X870E-E GAMING WIFI", "MAG B650 TOMAHAWK WIFI", "MS-2651", "To be filled by O.E.M."] {
            assert!(!headers_known(other), "{other}");
            assert!(SuperIo::open_on(other).err().unwrap().contains("left alone"), "{other}");
        }
    }
}
