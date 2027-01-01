//! Our own support for lights, device by device, without anybody else's plugins.
//!
//! `descriptor` reads how a USB device describes its own messages; `lamp_array` drives every device
//! that follows the public "Lighting and Illumination" standard (the one behind Windows' Dynamic
//! Lighting), whatever its maker. The other files are makers' own ways of talking; `known` is the
//! list that says which device needs which. None of this knows anything about Windows: reading and
//! writing goes through `Wire`, so the same code runs on Linux and, in the tests, against made-up
//! devices.
//!
//! **Nothing here may save anything inside a device** (many have a memory that wears out), and
//! whatever a device answers is checked before it is used.

pub mod amd_wraith_prism;
pub mod anne_pro;
pub mod asus_ally;
pub mod asus_aura;
pub mod asus_aura_usb;
pub mod asus_keyboard;
pub mod asus_mat_stand;
pub mod asus_monitor;
pub mod asus_mouse;
pub mod bloody;
pub mod changed;
pub mod cooler_master_argb;
pub mod cooler_master_desk;
pub mod cooler_master_keys;
pub mod cooler_master_mouse;
pub mod corsair_classic;
pub mod corsair_k55;
pub mod corsair_node;
pub mod corsair_v2;
pub mod corsair_void;
pub mod cryorig_h7;
pub mod deep_rgb;
pub mod descriptor;
pub mod ducky;
pub mod evga_keyboard;
pub mod evga_x12;
pub mod gigabyte_fusion2;
pub mod hyperx_keyboards;
pub mod hyperx_small;
pub mod hyte_keyboard;
pub mod keychron_qmk;
pub mod known;
pub mod lamp_array;
pub mod lian_li;
pub mod lian_li_trinity;
pub mod lian_li_uni;
pub mod logitech;
pub mod logitech_g600;
pub mod logitech_keys;
pub mod logitech_two_lines;
pub mod logitech_x56;
pub mod logitech_zones;
pub mod msi_laptop;
pub mod msi_monitor;
pub mod msi_mystic_light;
pub mod msi_mystic_light_761;
pub mod msi_three_zones;
pub mod nollie;
pub mod nzxt_hue2;
pub mod nzxt_kraken;
pub mod nzxt_mouse;
pub mod qmk_vial;
pub mod radeon_6000;
pub mod razer_chroma;
pub mod razer_kraken;
pub mod roccat;
pub mod roccat_keyboards;
pub mod sony_gamepad;
pub mod srgbmods_pico;
pub mod steelseries_apex;
pub mod steelseries_apex_zones;
pub mod steelseries_mice;
pub mod steelseries_qck;
pub mod thermaltake_poseidon;
pub mod thermaltake_riing;
pub mod wooting;

#[cfg(test)]
pub mod twin;

use std::time::Duration;

pub type Color = [u8; 3];

/// A line to one device. Reports start with their number, as HID has it.
pub trait Wire {
    /// Reads feature report `id`, `len` bytes with the number in front.
    fn get_feature(&mut self, _id: u8, _len: usize) -> Result<Vec<u8>, String> {
        Err("this line can't do that".into())
    }
    fn set_feature(&mut self, _report: &[u8]) -> Result<(), String> {
        Err("this line can't do that".into())
    }
    fn write(&mut self, _report: &[u8]) -> Result<(), String> {
        Err("this line can't do that".into())
    }
    /// The next message of the device, or nothing when none comes in time.
    fn read(&mut self, _wait: Duration) -> Result<Option<Vec<u8>>, String> {
        Err("this line can't do that".into())
    }
    /// A second line to the same device, for those that listen in two places at once.
    fn other(&mut self, _interface: Option<i32>, _page: Option<u16>, _usage: Option<u16>) -> Result<AnyWire, String> {
        Err("this line has no other beside it".into())
    }
    /// A pause the device needs. Made-up devices don't.
    fn pause(&mut self, _time: Duration) {}
}

pub type AnyWire = Box<dyn Wire + Send>;

impl Wire for AnyWire {
    fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, String> {
        (**self).get_feature(id, len)
    }
    fn set_feature(&mut self, report: &[u8]) -> Result<(), String> {
        (**self).set_feature(report)
    }
    fn write(&mut self, report: &[u8]) -> Result<(), String> {
        (**self).write(report)
    }
    fn read(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        (**self).read(wait)
    }
    fn other(&mut self, interface: Option<i32>, page: Option<u16>, usage: Option<u16>) -> Result<AnyWire, String> {
        (**self).other(interface, page, usage)
    }
    fn pause(&mut self, time: Duration) {
        (**self).pause(time)
    }
}

/// A line to a real device.
pub struct Line {
    dev: hidapi::HidDevice,
    seen: known::Seen,
}

impl Line {
    pub fn open(api: &hidapi::HidApi, seen: &known::Seen) -> Result<Self, String> {
        Ok(Self { dev: api.open_path(&seen.path).map_err(|e| e.to_string())?, seen: seen.clone() })
    }

    /// The device's own description of its messages.
    pub fn about(&self) -> Vec<u8> {
        let mut about = vec![0; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        let n = self.dev.get_report_descriptor(&mut about).unwrap_or(0);
        about.truncate(n);
        about
    }
}

impl Wire for Line {
    fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, String> {
        let mut buf = vec![0; len.max(1)];
        buf[0] = id;
        let n = self.dev.get_feature_report(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(n.min(len));
        Ok(buf)
    }

    fn set_feature(&mut self, report: &[u8]) -> Result<(), String> {
        self.dev.send_feature_report(report).map_err(|e| e.to_string())
    }

    fn write(&mut self, report: &[u8]) -> Result<(), String> {
        self.dev.write(report).map(|_| ()).map_err(|e| e.to_string())
    }

    fn read(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut buf = vec![0; 1024];
        let n = self.dev.read_timeout(&mut buf, wait.as_millis() as i32).map_err(|e| e.to_string())?;
        buf.truncate(n);
        Ok((n > 0).then_some(buf))
    }

    fn other(&mut self, interface: Option<i32>, page: Option<u16>, usage: Option<u16>) -> Result<AnyWire, String> {
        let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
        let all = known::look(&api);
        let beside = self.seen.beside(&all, interface, page, usage).ok_or("one of its two lines is missing")?;
        Ok(Box::new(Line::open(&api, beside)?))
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time)
    }
}

/// A part of a device with lights in a row: a port for fans, a header for strips, the board itself.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Zone {
    pub name: String,
    /// How many lights are on it. The device can't tell for strips and fans, so the person may say.
    pub count: usize,
    pub most: usize,
    /// Lights come in groups of this many (one fan); 1 for strips.
    pub group: usize,
}

/// A device whose lights we can set.
pub trait Light: Send {
    /// Where each light is, 0 to 1 from the left and from the top, in the order `show` wants them.
    fn spots(&self) -> Vec<(f32, f32)>;
    /// Parts whose size the person can set; none for a device that knows itself.
    fn zones(&mut self) -> &mut [Zone] {
        &mut []
    }
    /// Whether the device may be told something new already.
    fn ready(&self) -> bool {
        true
    }
    /// How long a picture stays before the device goes back to its own effects: a still one is sent
    /// again this often.
    fn again(&self) -> Duration {
        Duration::from_secs(2)
    }
    /// Shows one color for each light; lights without one go dark.
    fn show(&mut self, colors: &[Color]) -> Result<(), String>;
    /// Whether `fans` does anything.
    fn has_fans(&self) -> bool {
        false
    }
    /// Sets the speed of the fans on it in percent, for a device that has some. It is called often;
    /// the driver decides when the device is told.
    fn fans(&mut self, _percent: f32) -> Result<(), String> {
        Ok(())
    }
    /// The fans follow the mainboard again.
    fn fans_to_board(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Gives the device back to itself, where it has a way to do that.
    fn release(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// The lights of several rows: each row goes from left to right, the rows lie below each other.
fn rows(zones: &[Zone]) -> Vec<(f32, f32)> {
    let used: Vec<&Zone> = zones.iter().filter(|z| z.count > 0).collect();
    let part = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
    let all = used.len();
    used.iter().enumerate().flat_map(|(r, z)| (0..z.count).map(move |i| (part(i, z.count), part(r, all)))).collect()
}

/// Sets how many lights each part has, as far as the device allows.
pub fn set_counts(light: &mut dyn Light, counts: &[usize]) {
    for (z, c) in light.zones().iter_mut().zip(counts) {
        z.count = (c.div_ceil(z.group) * z.group).min(z.most);
    }
}

#[cfg(test)]
#[path = "drivers_test.rs"]
mod tests;
