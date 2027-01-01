//! EVGA's keyboards Z15 and Z20.
//!
//! How they talk is from the OpenRGB project: EVGAKeyboardController.cpp by Dr_No,
//! SPDX-License-Identifier: GPL-2.0-or-later. Left out on purpose: its message that saves, and the one
//! that changes after how long the lights go to sleep, because nobody says whether that is saved.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const fn keyboard(product: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x3842, product, interface: Some(1), page: Some(0x08), usage: Some(0x4B), name, kind }
}

/// `kind` 1: with macro keys and lights at both sides.
const MODELS: &[Model] = &[
    keyboard(0x260E, 0, "EVGA Z15"),
    keyboard(0x2608, 0, "EVGA Z15"),
    keyboard(0x260A, 1, "EVGA Z20"),
    keyboard(0x2610, 1, "EVGA Z20"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// No key here.
const NO: u8 = 0xFF;
/// Number of each key in the message.
const KEYS: [[u8; 21]; 6] = [
    [1, NO, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 118],
    [22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42],
    [44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64],
    [66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, NO, NO, NO, NO, 79, 80, 81, NO],
    [83, NO, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, NO, NO, 96, NO, 98, 99, 100, 101],
    [103, 104, 105, NO, NO, NO, 106, NO, NO, NO, 107, 108, 109, 110, 111, 112, 113, 114, NO, 115, NO],
];
/// On the Z20: the right side, the left side, and the keys at the left.
const RIGHT: [u8; 9] = [176, 177, 178, 179, 180, 181, 182, 183, 184];
const LEFT: [u8; 9] = [160, 161, 162, 163, 164, 165, 166, 167, 168];
const MACRO: [u8; 6] = [0, 21, 43, 65, 82, 102];

const SIZE: usize = 792;
const HEAD: usize = 8;

struct Keyboard {
    wire: AnyWire,
    /// Number and place of each light.
    lights: Vec<(u8, (f32, f32))>,
    sent: Vec<Color>,
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let more = model.kind == 1;
    // With side lights and macro keys the other keys move to the right.
    let (from, wide) = if more { (2, 24.0) } else { (0, 20.0) };
    let mut lights = vec![];
    for (r, row) in KEYS.iter().enumerate() {
        lights.extend(row.iter().enumerate().filter(|(_, k)| **k != NO).map(|(c, k)| (*k, ((c + from) as f32 / wide, r as f32 / 5.0))));
    }
    if more {
        let column = |keys: &[u8], x: f32| keys.iter().enumerate().map(|(i, k)| (*k, (x, i as f32 / (keys.len() - 1) as f32))).collect::<Vec<_>>();
        lights.extend([column(&RIGHT, 1.0), column(&LEFT, 0.0), column(&MACRO, 1.0 / wide)].concat());
    }
    Ok(Box::new(Keyboard { wire, lights, sent: vec![], shown: 0 }))
}

impl Light for Keyboard {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.lights.iter().map(|l| l.1).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        if self.sent == colors && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent.clear();
        let mut m = [0; SIZE];
        m[..4].copy_from_slice(&[0x06, 0xEA, 0x02, 0x01]);
        let all = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for ((k, _), [r, g, b]) in self.lights.iter().zip(all) {
            // Full brightness in front of each color.
            m[HEAD + *k as usize * 4..][..4].copy_from_slice(&[0xFF, r, g, b]);
        }
        // All bytes behind the head and this one make zero together.
        m[7] = m[HEAD..].iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
        self.wire.set_feature(&m)?;
        self.sent = colors.to_vec();
        Ok(())
    }

    /// Back to its own effect.
    fn release(&mut self) -> Result<(), String> {
        self.sent.clear();
        let mut m = [0; SIZE];
        m[..3].copy_from_slice(&[0x06, 0xEA, 0x02]);
        self.wire.set_feature(&m)
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn a_picture() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 108);
        let mut picture = vec![[0; 3]; 108];
        // Escape is number 1, F1 number 2.
        picture[1] = [1, 2, 3];
        l.show(&picture).unwrap();
        l.show(&picture).unwrap();
        l.release().unwrap();
        let mut m = [0u8; 792];
        m[..4].copy_from_slice(&[6, 0xEA, 2, 1]);
        KEYS.as_flattened().iter().filter(|k| **k != NO).for_each(|k| m[8 + *k as usize * 4] = 0xFF);
        m[17..20].copy_from_slice(&[1, 2, 3]);
        // All bytes together: 108 * 255 + 6 = 27546 = 107 * 256 + 154, and 256 - 154 is 102.
        m[7] = 102;
        let mut back = [0u8; 792];
        back[..3].copy_from_slice(&[6, 0xEA, 2]);
        assert_eq!(t.lock().unwrap().sent(Way::Feature), [m, back]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 108]).is_err());
        assert!(l.release().is_err());
    }

    #[test]
    fn the_z20_has_more() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[2], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 132);
        let mut picture = vec![[0; 3]; 132];
        // The last light of the right side has the highest number.
        picture[116] = [7, 8, 9];
        l.show(&picture).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Feature);
        assert_eq!(sent[0][8 + 184 * 4..][..5], [0xFF, 7, 8, 9, 0]);
        assert_eq!(sent[0][8..12], [0xFF, 0, 0, 0]);
        assert_eq!(sent[0][7..].iter().fold(0u8, |s, b| s.wrapping_add(*b)), 0);
    }
}
