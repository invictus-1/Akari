//! Which device needs which driver.
//!
//! USB numbers and usage pages are from the OpenRGB project (GPL-2.0-or-later). A device that isn't
//! in the list but follows the open lighting standard is found by that.

use super::{AnyWire, Light, asus_aura::AsusAura, lamp_array::LampArray, lian_li::SlInfinity, wooting::Wooting};
use std::collections::BTreeSet;
use std::ffi::CString;

/// What the system says about one interface of a USB device, without opening it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    pub vendor: u16,
    pub product: u16,
    pub page: u16,
    pub usage: u16,
    pub interface: i32,
    pub name: String,
    pub serial: String,
    pub path: CString,
}

impl Seen {
    /// Another way into the same device.
    pub fn beside<'a>(&self, all: &'a [Seen], interface: Option<i32>, page: Option<u16>, usage: Option<u16>) -> Option<&'a Seen> {
        all.iter().find(|s| {
            (s.vendor, s.product, &s.serial) == (self.vendor, self.product, &self.serial)
                && s.path != self.path
                && interface.is_none_or(|i| i == s.interface)
                && page.is_none_or(|p| p == s.page)
                && usage.is_none_or(|u| u == s.usage)
        })
    }
}

/// A device that one of the makers' files knows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Model {
    pub vendor: u16,
    pub product: u16,
    /// Which of its interfaces takes the lights: number, usage page, usage. None: any.
    pub interface: Option<i32>,
    pub page: Option<u16>,
    pub usage: Option<u16>,
    pub name: &'static str,
    /// What the maker's file needs to know about it, such as which layout it has.
    pub kind: u16,
}

/// One way of talking and every device that understands it.
pub struct Family {
    pub models: &'static [Model],
    /// Starts talking. `about` is the device's own description of its messages and may be empty.
    pub open: fn(wire: AnyWire, model: &Model, seen: &Seen, about: &[u8]) -> Result<Box<dyn Light>, String>,
}

/// Every maker's file. The first one that knows a device gets it.
pub const FAMILIES: &[Family] = &[
    super::amd_wraith_prism::FAMILY,
    super::anne_pro::FAMILY,
    super::asus_ally::FAMILY,
    super::asus_aura_usb::FAMILY,
    super::asus_keyboard::FAMILY,
    super::asus_mat_stand::FAMILY,
    super::asus_monitor::FAMILY,
    super::asus_mouse::FAMILY,
    super::bloody::FAMILY,
    super::cooler_master_argb::FAMILY,
    super::cooler_master_desk::FAMILY,
    super::cooler_master_keys::FAMILY,
    super::cooler_master_mouse::FAMILY,
    super::corsair_classic::FAMILY,
    super::corsair_k55::FAMILY,
    super::corsair_node::FAMILY,
    super::corsair_v2::FAMILY,
    super::corsair_void::FAMILY,
    super::cryorig_h7::FAMILY,
    super::deep_rgb::FAMILY,
    super::ducky::FAMILY,
    super::evga_keyboard::FAMILY,
    super::evga_x12::FAMILY,
    super::gigabyte_fusion2::FAMILY,
    super::hyperx_keyboards::FAMILY,
    super::hyperx_small::FAMILY,
    super::hyte_keyboard::FAMILY,
    super::keychron_qmk::FAMILY,
    super::lian_li_trinity::FAMILY,
    super::lian_li_uni::FAMILY,
    super::logitech_g600::FAMILY,
    super::logitech_keys::FAMILY,
    super::logitech_two_lines::FAMILY,
    super::logitech_x56::FAMILY,
    super::logitech_zones::FAMILY,
    super::msi_laptop::FAMILY,
    super::msi_monitor::FAMILY,
    super::msi_mystic_light::FAMILY,
    super::msi_three_zones::FAMILY,
    super::nollie::FAMILY,
    super::nzxt_hue2::FAMILY,
    super::nzxt_kraken::FAMILY,
    super::nzxt_mouse::FAMILY,
    super::qmk_vial::FAMILY,
    super::radeon_6000::FAMILY,
    super::razer_chroma::FAMILY,
    super::razer_kraken::FAMILY,
    super::roccat::FAMILY,
    super::roccat_keyboards::FAMILY,
    super::sony_gamepad::FAMILY,
    super::srgbmods_pico::FAMILY,
    super::steelseries_apex::FAMILY,
    super::steelseries_apex_zones::FAMILY,
    super::steelseries_mice::FAMILY,
    super::steelseries_qck::FAMILY,
    super::thermaltake_poseidon::FAMILY,
    super::thermaltake_riing::FAMILY,
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Driver {
    Standard,
    /// Place in `FAMILIES`, and in the list of its models.
    Maker { family: usize, model: usize },
    AsusAura,
    SlInfinity,
    Wooting { newer: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    pub driver: Driver,
    pub seen: Seen,
}

fn driver(s: &Seen) -> Option<(&'static str, Driver)> {
    Some(match (s.vendor, s.product, s.page, s.usage) {
        (_, _, 0x59, 0x01) => ("", Driver::Standard),
        (0x0B05, 0x19AF, 0xFF72, 0xA1) | (0x0B05, 0x18F3 | 0x1939 | 0x1AA6 | 0x1BED, ..) => ("ASUS Aura mainboard", Driver::AsusAura),
        (0x0CF2, 0xA102, 0xFF72, 0xA1) if s.interface == 1 => ("Lian Li SL Infinity hub", Driver::SlInfinity),
        (0x31E3, p, page @ (0x1337 | 0xFF55), _) => {
            let name = match p & 0xFFF0 {
                0x1100 => "Wooting One",
                0x1200 => "Wooting Two",
                0x1210 => "Wooting Two Lekker Edition",
                0x1220 | 0x1230 => "Wooting Two HE",
                0x1300 | 0x1310 => "Wooting 60HE",
                0x1320 => "Wooting 60HE+",
                0x1340 => "Wooting 60HE v2",
                0x1400 => "Wooting 80HE",
                0x1510 => "Wooting UwU RGB",
                _ => return None,
            };
            (name, Driver::Wooting { newer: page == 0xFF55 })
        }
        _ => return FAMILIES.iter().enumerate().find_map(|(family, f)| {
            let model = f.models.iter().position(|m| m.fits(s))?;
            Some((f.models[model].name, Driver::Maker { family, model }))
        }),
    })
}

impl Driver {
    /// Somebody has seen it work on a real device.
    pub fn tried(self) -> bool {
        match self {
            Driver::AsusAura | Driver::SlInfinity | Driver::Wooting { newer: true } => true,
            Driver::Maker { family, model } => {
                let m = &FAMILIES[family].models[model];
                PROVEN.contains(&(m.vendor, m.product))
            }
            _ => false,
        }
    }
}

impl Model {
    fn fits(&self, s: &Seen) -> bool {
        (self.vendor, self.product) == (s.vendor, s.product)
            && self.interface.is_none_or(|i| i == s.interface)
            && self.page.is_none_or(|p| p == s.page)
            && self.usage.is_none_or(|u| u == s.usage)
    }
}

/// The makers' devices that somebody has seen light up.
const PROVEN: [(u16, u16); 1] = [
    // The keyboard and the light strip of an MSI Raider 16 Max HX, 2026-12-31.
    (0x1038, 0x1167),
];

/// Makers whose devices usually have lights: theirs are named when we can't drive them yet.
const MAKERS: [(u16, &str); 26] = [
    (0x0B05, "ASUS"),
    (0x1532, "Razer"),
    (0x1B1C, "Corsair"),
    (0x046D, "Logitech"),
    (0x1038, "SteelSeries"),
    (0x1462, "MSI"),
    (0x0DB0, "MSI"),
    (0x048D, "Gigabyte"),
    (0x1044, "Gigabyte"),
    (0x26CE, "ASRock"),
    (0x1E71, "NZXT"),
    (0x2516, "Cooler Master"),
    (0x264A, "Thermaltake"),
    (0x0CF2, "Lian Li"),
    (0x0951, "HyperX"),
    (0x03F0, "HyperX"),
    (0x1E7D, "Roccat"),
    (0x31E3, "Wooting"),
    (0x3434, "Keychron"),
    (0x3633, "DeepCool"),
    (0x3842, "EVGA"),
    (0x0416, "Lian Li"),
    (0x10F5, "Turtle Beach"),
    (0x3402, "HYTE"),
    (0x3282, "Mountain"),
    (0x187C, "Alienware"),
];

/// Every device we can drive, each once, and the names of those we only recognise.
pub fn sort(all: &[Seen]) -> (Vec<Found>, Vec<String>) {
    let who = |s: &Seen| (s.vendor, s.product, s.serial.clone());
    let (mut found, mut done) = (vec![], BTreeSet::new());
    // A maker's own way knows more about a device than the standard, so it goes first.
    for standard in [false, true] {
        for s in all {
            let Some((name, driver)) = driver(s) else { continue };
            if (driver == Driver::Standard) != standard || !done.insert(who(s)) {
                continue;
            }
            let name = if name.is_empty() { s.name.trim() } else { name };
            let name = if name.is_empty() { "Light" } else { name };
            found.push(Found { name: name.to_string(), driver, seen: s.clone() });
        }
    }
    // Two of the same get a number, so each can have its own look.
    for i in 0..found.len() {
        let same = found[..i].iter().filter(|f| f.name == found[i].name || f.name.starts_with(&format!("{} (", found[i].name))).count();
        if same > 0 {
            found[i].name = format!("{} ({})", found[i].name, same + 1);
        }
    }
    let mut unknown = BTreeSet::new();
    for s in all.iter().filter(|s| !done.contains(&who(s))) {
        if let Some((_, maker)) = MAKERS.iter().find(|(v, _)| *v == s.vendor) {
            let name = s.name.trim();
            unknown.insert(if name.to_lowercase().starts_with(&maker.to_lowercase()) { name.to_string() } else { format!("{maker} {name}").trim_end().to_string() });
        }
    }
    (found, unknown.into_iter().collect())
}

/// Reads the system's list of USB devices. Opens none of them.
pub fn look(api: &hidapi::HidApi) -> Vec<Seen> {
    let text = |s: Option<&str>| s.unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect::<String>();
    let seen = |d: &hidapi::DeviceInfo| Seen {
        vendor: d.vendor_id(),
        product: d.product_id(),
        page: d.usage_page(),
        usage: d.usage(),
        interface: d.interface_number(),
        name: text(d.product_string()),
        serial: text(d.serial_number()),
        path: d.path().to_owned(),
    };
    api.device_list().map(seen).collect()
}

/// Starts talking to a device. `about` is its own description of its messages.
pub fn open(found: &Found, wire: AnyWire, about: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(match found.driver {
        Driver::Standard => Box::new(LampArray::open(wire, about)?),
        Driver::Maker { family, model } => {
            let f = &FAMILIES[family];
            return (f.open)(wire, &f.models[model], &found.seen, about);
        }
        Driver::AsusAura => Box::new(AsusAura::open(wire)?),
        Driver::SlInfinity => Box::new(SlInfinity::open(wire)?),
        Driver::Wooting { newer } => Box::new(Wooting::open(wire, found.seen.product, newer, about)?),
    })
}
