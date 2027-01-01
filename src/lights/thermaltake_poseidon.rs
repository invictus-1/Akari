//! Thermaltake's keyboard Poseidon Z RGB.
//!
//! How it talks is from the OpenRGB project: ThermaltakePoseidonZRGBController.cpp by CalcProgrammer1,
//! SPDX-License-Identifier: GPL-2.0-or-later. Only its direct message is here; the others save the
//! colors in a profile.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

const MODELS: &[Model] =
    &[Model { vendor: 0x264A, product: 0x3006, interface: Some(1), page: Some(0xFF01), usage: None, name: "Thermaltake Poseidon Z RGB", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

/// No key here.
const NO: u8 = 0;
/// Where the red of each key is in the message.
const KEYS: [[u8; 23]; 6] = [
    [8, NO, 16, 24, 32, 40, NO, 48, 56, 64, 72, NO, 80, 88, 96, 104, 112, 120, 128, NO, NO, NO, NO],
    [9, 17, 25, 33, 41, 49, 57, 65, 73, 81, 89, NO, 97, 105, 129, NO, 15, 31, 47, 63, 79, 95, 111],
    [10, NO, 18, 26, 34, 42, NO, 50, 58, 66, 74, 82, 90, 98, 106, 114, 23, 39, 55, 71, 87, 103, 102],
    [11, NO, 19, 27, 35, 43, NO, 51, 59, 67, 75, 83, 91, 99, 115, NO, NO, NO, NO, 46, 119, 78, NO],
    [12, NO, 36, 44, 52, 60, NO, 68, NO, 76, 84, 92, 100, 108, 124, NO, NO, 38, NO, 54, 62, 86, 118],
    [13, 21, 29, NO, NO, NO, NO, 45, NO, NO, NO, NO, 85, 93, 109, 117, 14, 22, 30, 70, NO, 94, NO],
];
/// The greens lie this much behind the reds.
const GREEN: usize = 128;

struct Poseidon {
    wire: AnyWire,
    sent: Vec<Color>,
    shown: u32,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Poseidon { wire, sent: vec![], shown: 0 }))
}

impl Light for Poseidon {
    fn spots(&self) -> Vec<(f32, f32)> {
        let all = KEYS.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate().map(move |(c, k)| (r, c, *k)));
        all.filter(|(_, _, k)| *k != NO).map(|(r, c, _)| (c as f32 / 22.0, r as f32 / 5.0)).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        if self.sent == colors && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent.clear();
        // Reds and greens in one message, blues in the other.
        let (mut first, mut second) = ([0; 264], [0; 264]);
        first[..4].copy_from_slice(&[0x07, 0x0E, 0x01, 0x01]);
        second[..4].copy_from_slice(&[0x07, 0x0E, 0x01, 0x02]);
        for (k, [r, g, b]) in KEYS.as_flattened().iter().filter(|k| **k != NO).zip(colors) {
            let at = *k as usize;
            (first[at], first[at + GREEN], second[at]) = (*r, *g, *b);
        }
        self.wire.set_feature(&first)?;
        self.wire.pause(Duration::from_millis(5));
        self.wire.set_feature(&second)?;
        self.sent = colors.to_vec();
        Ok(())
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
        assert_eq!(l.spots().len(), 104);
        let mut picture = vec![[0; 3]; 104];
        // Escape, and the key 1: the first row has 16 keys, then comes the one left of 1.
        picture[0] = [1, 2, 3];
        picture[17] = [4, 5, 6];
        l.show(&picture).unwrap();
        l.show(&picture).unwrap();
        let (mut a, mut b) = ([0u8; 264], [0u8; 264]);
        a[..4].copy_from_slice(&[7, 0x0E, 1, 1]);
        b[..4].copy_from_slice(&[7, 0x0E, 1, 2]);
        (a[8], a[136], b[8]) = (1, 2, 3);
        (a[17], a[145], b[17]) = (4, 5, 6);
        assert_eq!(t.lock().unwrap().sent(Way::Feature), [a, b]);
        assert_eq!(t.lock().unwrap().paused, Duration::from_millis(5));
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 104]).is_err());
    }

    #[test]
    fn every_key_has_a_place_of_its_own() {
        let mut all: Vec<u8> = KEYS.as_flattened().iter().copied().filter(|k| *k != NO).collect();
        all.sort();
        all.dedup();
        assert_eq!((all.len(), all[0], all[103]), (104, 8, 129));
    }
}
