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

pub mod asus_aura;
pub mod descriptor;
pub mod known;
pub mod lamp_array;
pub mod lian_li;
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
    fn pause(&mut self, time: Duration) {
        (**self).pause(time)
    }
}

impl Wire for hidapi::HidDevice {
    fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, String> {
        let mut buf = vec![0; len.max(1)];
        buf[0] = id;
        let n = self.get_feature_report(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(n.min(len));
        Ok(buf)
    }

    fn set_feature(&mut self, report: &[u8]) -> Result<(), String> {
        self.send_feature_report(report).map_err(|e| e.to_string())
    }

    fn write(&mut self, report: &[u8]) -> Result<(), String> {
        hidapi::HidDevice::write(self, report).map(|_| ()).map_err(|e| e.to_string())
    }

    fn read(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut buf = vec![0; 1024];
        let n = self.read_timeout(&mut buf, wait.as_millis() as i32).map_err(|e| e.to_string())?;
        buf.truncate(n);
        Ok((n > 0).then_some(buf))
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
    /// Shows one color for each light; lights without one go dark.
    fn show(&mut self, colors: &[Color]) -> Result<(), String>;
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
