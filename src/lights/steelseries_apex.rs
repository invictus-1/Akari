//! SteelSeries keyboards with a light under every key: Apex 5, 7, 9 and Pro of all sizes.
//!
//! How they talk is from the OpenRGB project: SteelSeriesApexController.cpp by edbgon and filipesn,
//! SteelSeriesApexBaseController.cpp, and the keys' places from SteelSeriesApexRegions.h by
//! dripsnek, SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! A picture is one message with every key there is; the keyboard picks the ones it has. Their
//! profiles and the brightness of their own lighting are left alone.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::collections::BTreeMap;
use std::time::Duration;

const FULL: u16 = 0;
const TKL: u16 = 1;
const MINI: u16 = 2;
const SIZE: u16 = 3;
/// Which of their languages they speak. 0: the first one.
const SECOND: u16 = 0x10;
const THIRD: u16 = 0x20;
/// A newer firmware makes it speak the third one.
const ASK: u16 = 0x40;
const RADIO: u16 = 0x80;
/// Its picture is shorter.
const SHORT: u16 = 0x100;

const fn one(product: u16, name: &'static str, kind: u16) -> Model {
    let radio = kind & RADIO != 0;
    Model {
        vendor: 0x1038,
        product,
        interface: Some(if radio { 3 } else { 1 }),
        page: if radio { Some(0xFFC0) } else { None },
        usage: if radio { Some(1) } else { None },
        name,
        kind,
    }
}

const MODELS: &[Model] = &[
    one(0x161C, "SteelSeries Apex 5", FULL),
    one(0x1612, "SteelSeries Apex 7", FULL),
    one(0x1618, "SteelSeries Apex 7 TKL", TKL),
    one(0x1634, "SteelSeries Apex 9 TKL", TKL | SECOND | ASK | SHORT),
    one(0x1620, "SteelSeries Apex 9 Mini", MINI | SECOND | ASK | SHORT),
    one(0x1610, "SteelSeries Apex Pro", FULL),
    one(0x1614, "SteelSeries Apex Pro TKL", TKL | ASK),
    one(0x1628, "SteelSeries Apex Pro TKL 2023", TKL | SECOND),
    one(0x1630, "SteelSeries Apex Pro TKL 2023 Wireless", TKL | THIRD | RADIO),
    one(0x1632, "SteelSeries Apex Pro TKL 2023 Wireless", TKL | THIRD | RADIO),
    one(0x1642, "SteelSeries Apex Pro TKL Gen 3", TKL | THIRD),
    one(0x1644, "SteelSeries Apex Pro TKL Gen 3 Wireless", TKL | THIRD | RADIO),
    one(0x1646, "SteelSeries Apex Pro TKL Gen 3 Wireless", TKL | THIRD | RADIO),
    one(0x1640, "SteelSeries Apex Pro 3", FULL),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// Every key there is, as the keyboards number them, in the order OpenRGB sends them.
#[rustfmt::skip]
const KEYS: [u8; 112] = [
    0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13,
    0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23,
    0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x32, 0x33, 0x34,
    0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44,
    0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, 0x50, 0x51, 0x52, 0x64, 0xE0,
    0xE1, 0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xF0, 0x31, 0x87, 0x88, 0x89, 0x8A, 0x8B, 0x53, 0x54,
    0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F, 0x60, 0x61, 0x62, 0x63, 0xFB,
];

/// The key where it lies; 0: nothing there.
#[rustfmt::skip]
const FULL_GRID: &[&[u8]] = &[
    &[0x29, 0, 0x3A, 0x3B, 0x3C, 0x3D, 0, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0, 0, 0, 0],
    &[0x35, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0, 0x49, 0x4A, 0x4B, 0x53, 0x54, 0x55, 0x56],
    &[0x2B, 0, 0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x31, 0x4C, 0x4D, 0x4E, 0x5F, 0x60, 0x61, 0x57],
    &[0x39, 0, 0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x28, 0, 0, 0, 0, 0x5C, 0x5D, 0x5E, 0],
    &[0xE1, 0, 0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0, 0, 0, 0x52, 0, 0x59, 0x5A, 0x5B, 0x58],
    &[0xE0, 0xE3, 0xE2, 0, 0, 0, 0, 0x2C, 0, 0, 0, 0xE6, 0xE7, 0xF0, 0xE4, 0x50, 0x51, 0x4F, 0x62, 0, 0x63, 0],
];

#[rustfmt::skip]
const TKL_GRID: &[&[u8]] = &[
    &[0x29, 0, 0x3A, 0x3B, 0x3C, 0x3D, 0, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0, 0, 0xFB],
    &[0x35, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0, 0x49, 0x4A, 0x4B],
    &[0x2B, 0, 0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x31, 0x4C, 0x4D, 0x4E],
    &[0x39, 0, 0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x28, 0, 0, 0, 0],
    &[0xE1, 0, 0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0, 0, 0, 0x52, 0],
    &[0xE0, 0xE3, 0xE2, 0, 0, 0, 0, 0x2C, 0, 0, 0, 0xE6, 0xE7, 0xF0, 0xE4, 0x50, 0x51, 0x4F],
];

#[rustfmt::skip]
const MINI_GRID: &[&[u8]] = &[
    &[0x29, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0],
    &[0x2B, 0, 0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x31],
    &[0x39, 0, 0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x28, 0],
    &[0xE1, 0, 0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0, 0],
    &[0xE0, 0xE3, 0xE2, 0, 0, 0, 0, 0x2C, 0, 0, 0, 0xE6, 0xE7, 0xF0, 0xE4],
];

/// Keys that only some countries have, by row and column: on the others they stay unused.
const ABROAD: [(usize, usize, u8); 7] = [(3, 13, 0x32), (4, 1, 0x64), (1, 13, 0x89), (4, 12, 0x87), (5, 3, 0x8B), (5, 10, 0x8A), (5, 11, 0x88)];

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let kind = model.kind;
    let (grid, above) = match kind & SIZE {
        FULL => (FULL_GRID, 0),
        TKL => (TKL_GRID, 0),
        // It has no row of function keys.
        _ => (MINI_GRID, 1),
    };
    let place = |x: usize, y: usize| (x as f32 / (grid[0].len() - 1) as f32, y as f32 / (grid.len() - 1) as f32);
    let mut lights: Vec<(u8, (f32, f32))> = vec![];
    for (y, row) in grid.iter().enumerate() {
        lights.extend(row.iter().enumerate().filter(|(_, k)| **k != 0).map(|(x, &k)| (k, place(x, y))));
    }
    lights.extend(ABROAD.iter().map(|&(y, x, k)| (k, place(x, y - above))));

    let third = kind & THIRD != 0 || kind & ASK != 0 && newer(&mut wire)?;
    let paint = match kind {
        k if k & RADIO != 0 => 0x61,
        k if third || k & SECOND != 0 => 0x40,
        _ => 0x3A,
    };
    let len = if kind & SHORT != 0 { 513 } else { 643 };
    Ok(Box::new(Apex { wire, lights, paint, third, len, started: false, sent: None }))
}

/// Whether the firmware is 1.19.7 or later.
fn newer(wire: &mut AnyWire) -> Result<bool, String> {
    wire.write(&short(0x90))?;
    for _ in 0..8 {
        let Some(m) = wire.read(Duration::from_millis(50))? else { break };
        if let Some(v) = version(&m) {
            return Ok(v >= [1, 19, 7]);
        }
    }
    Ok(false)
}

fn version(m: &[u8]) -> Option<[u32; 3]> {
    let m = m.strip_prefix(&[0x90]).unwrap_or(m);
    let text: String = m.iter().filter(|b| **b != 0).take_while(|b| b.is_ascii_digit() || **b == b'.').map(|b| *b as char).collect();
    let mut parts = text.split('.').map(|p| p.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

fn short(what: u8) -> [u8; 65] {
    let mut m = [0; 65];
    m[1] = what;
    m
}

struct Apex {
    wire: AnyWire,
    lights: Vec<(u8, (f32, f32))>,
    /// The number of the message with the picture, and its length.
    paint: u8,
    len: usize,
    third: bool,
    started: bool,
    sent: Option<Vec<u8>>,
}

impl Light for Apex {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.lights.iter().map(|l| l.1).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let of: BTreeMap<u8, Color> = self.lights.iter().zip(colors).map(|(l, c)| (l.0, *c)).collect();
        let mut m = vec![0, self.paint, KEYS.len() as u8];
        for key in KEYS {
            let [r, g, b] = of.get(&key).copied().unwrap_or_default();
            m.extend([key, r, g, b]);
        }
        m.resize(self.len, 0);
        if self.sent.as_ref() == Some(&m) {
            return Ok(());
        }
        if self.third && !self.started {
            self.wire.set_feature(&short(0x4B))?;
        }
        self.started = true;
        self.wire.set_feature(&m)?;
        self.sent = Some(m);
        Ok(())
    }

    /// Its own lighting comes back.
    fn release(&mut self) -> Result<(), String> {
        if self.started {
            self.wire.write(&short(if self.third { 0x41 } else { 0x3B }))?;
            self.started = false;
            self.sent = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn plug(product: u16, answer: &'static [u8]) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(move |_, m| if m[1] == 0x90 && !answer.is_empty() { vec![answer.to_vec()] } else { vec![] });
        (t, open(wire, MODELS.iter().find(|m| m.product == product).unwrap(), &Seen::default(), &[]).unwrap())
    }

    /// All messages by way, number and length.
    fn log(t: &Shared) -> Vec<(Way, u8, usize)> {
        t.lock().unwrap().log.iter().map(|(w, m)| (*w, m[1], m.len())).collect()
    }

    #[test]
    fn one_message_has_every_key() {
        let (t, mut light) = plug(0x1610, &[]);
        let spots = light.spots();
        // 104 keys and 7 from other countries.
        assert_eq!(spots.len(), 111);
        assert_eq!(spots[..2], [(0.0, 0.0), (2.0 / 21.0, 0.0)]);
        let mut picture = vec![[0; 3]; 111];
        picture[0] = [1, 2, 3]; // Escape, 29
        picture[16] = [4, 5, 6]; // the key below it, 35
        picture[105] = [7, 8, 9]; // the one beside the left shift, 64
        light.show(&picture).unwrap();
        let m = t.lock().unwrap().log[0].clone();
        assert_eq!((m.0, m.1.len()), (Way::Feature, 643));
        let m = m.1;
        assert_eq!(m[..11], [0, 0x3A, 112, 4, 0, 0, 0, 5, 0, 0, 0]);
        // Places 37, 48, 78 and the last of OpenRGB's list.
        assert_eq!(m[3 + 4 * 37..][..4], [0x29, 1, 2, 3]);
        assert_eq!(m[3 + 4 * 48..][..4], [0x35, 4, 5, 6]);
        assert_eq!(m[3 + 4 * 78..][..4], [0x64, 7, 8, 9]);
        assert_eq!(m[3 + 4 * 111..][..8], [0xFB, 0, 0, 0, 0, 0, 0, 0]);
        light.show(&picture).unwrap();
        light.release().unwrap();
        assert_eq!(log(&t), [(Way::Feature, 0x3A, 643), (Way::Write, 0x3B, 65)]);
        t.lock().unwrap().gone = true;
        assert!(light.show(&picture).is_err());
    }

    #[test]
    fn each_speaks_its_own_language() {
        let all = |product, answer| {
            let (t, mut light) = plug(product, answer);
            light.show(&[[1; 3]]).unwrap();
            light.release().unwrap();
            log(&t)
        };
        let (w, f) = (Way::Write, Way::Feature);
        assert_eq!(all(0x1628, &[]), [(f, 0x40, 643), (w, 0x3B, 65)]);
        assert_eq!(all(0x1642, &[]), [(f, 0x4B, 65), (f, 0x40, 643), (w, 0x41, 65)]);
        assert_eq!(all(0x1630, &[]), [(f, 0x4B, 65), (f, 0x61, 643), (w, 0x41, 65)]);
        // These two depend on their firmware.
        assert_eq!(all(0x1614, b"\x901.19.6\0"), [(w, 0x90, 65), (f, 0x3A, 643), (w, 0x3B, 65)]);
        assert_eq!(all(0x1614, b"\x901.19.7\0"), [(w, 0x90, 65), (f, 0x4B, 65), (f, 0x40, 643), (w, 0x41, 65)]);
        assert_eq!(all(0x1634, &[]), [(w, 0x90, 65), (f, 0x40, 513), (w, 0x3B, 65)]);
        assert_eq!(all(0x1620, b"\x902.0.0\0"), [(w, 0x90, 65), (f, 0x4B, 65), (f, 0x40, 513), (w, 0x41, 65)]);
    }

    #[test]
    fn strange_versions_are_old_ones() {
        assert_eq!(version(b"\x901.2.30\0\0"), Some([1, 2, 30]));
        assert_eq!(version(b"1.19.7"), Some([1, 19, 7]));
        for strange in [&b""[..], b"\x90", b"1.19", b"..", b"99999999999.1.1", &[0xFF; 64], &[0; 64]] {
            assert_eq!(version(strange), None);
        }
    }

    #[test]
    fn every_key_is_in_the_message_once() {
        for (grid, keys) in [(FULL_GRID, 104), (TKL_GRID, 85), (MINI_GRID, 61)] {
            let mut all: Vec<u8> = grid.iter().flat_map(|r| r.iter().copied()).filter(|k| *k != 0).chain(ABROAD.iter().map(|a| a.2)).collect();
            assert_eq!(all.len(), keys + 7);
            assert!(all.iter().all(|k| KEYS.contains(k)));
            assert!(grid.iter().all(|r| r.len() == grid[0].len()));
            all.sort();
            all.dedup();
            assert_eq!(all.len(), keys + 7);
        }
    }
}
