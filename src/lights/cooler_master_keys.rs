//! Cooler Master's keyboards MasterKeys Pro S and Pro L.
//!
//! How they talk is from the OpenRGB project: CMKeyboardV1Controller.cpp and CMKeyboardDevices.cpp by
//! Tam D (too.manyhobbies), SPDX-License-Identifier: GPL-2.0-or-later. The newer keyboards (SK, CK, MK)
//! are left out: they change the profile stored in the keyboard.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

const fn keys(product: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x2516, product, interface: Some(1), page: Some(0xFF00), usage: Some(1), name, kind }
}

/// `kind` 1: with the number block.
const MODELS: &[Model] = &[keys(0x003C, 0, "Cooler Master MasterKeys Pro S"), keys(0x003B, 1, "Cooler Master MasterKeys Pro L")];

pub const FAMILY: Family = Family { models: MODELS, open };

/// No key here.
const NO: u8 = 0xFF;
/// Number of each key. The two keys that only some countries have are left out.
const PRO_S: [&[u8]; 6] = [
    &[96, NO, 97, 98, 99, 104, 105, 106, 112, 113, 114, 67, 68, 69, 102, 103, 107],
    &[0, 1, 8, 9, 16, 17, 24, 25, 32, 33, 40, 41, 48, 49, 56, 57, 64],
    &[2, 3, 10, 11, 18, 19, 26, 27, 34, 35, 42, 43, 50, 51, 58, 59, 66],
    &[4, 5, 12, 13, 20, 21, 28, 29, 36, 37, 44, 45, NO, 52, NO, NO, NO],
    &[6, NO, 7, 14, 15, 22, 23, 30, 31, 38, 39, 46, NO, 47, NO, 61, NO],
    &[91, 90, 92, NO, NO, NO, 93, NO, NO, NO, 94, 60, 95, 54, 63, 62, 70],
];
const PRO_L: [&[u8]; 6] = [
    &[11, NO, 22, 30, 25, 27, 7, 51, 57, 62, 86, 87, 83, 85, 79, 72, 0, 101, 109, 117, 119],
    &[14, 15, 23, 31, 39, 38, 46, 47, 55, 63, 71, 70, 54, 81, 3, 1, 2, 100, 108, 116, 118],
    &[9, 8, 16, 24, 32, 33, 41, 40, 48, 56, 64, 65, 49, 82, 94, 92, 88, 96, 104, 112, 110],
    &[17, 10, 18, 26, 34, 35, 43, 42, 50, 58, 66, 67, NO, 84, NO, NO, NO, 97, 105, 113, NO],
    &[73, NO, 12, 20, 28, 36, 37, 45, 44, 52, 60, 69, NO, 74, NO, 80, NO, 98, 106, 114, 111],
    &[6, 90, 75, NO, NO, NO, 91, NO, NO, NO, 77, 78, 61, 4, 95, 93, 5, 107, NO, 115, NO],
];

struct MasterKeys {
    wire: AnyWire,
    rows: &'static [&'static [u8]; 6],
    sent: Vec<Color>,
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(MasterKeys { wire, rows: if model.kind == 1 { &PRO_L } else { &PRO_S }, sent: vec![], shown: 0 }))
}

impl MasterKeys {
    /// It answers every message. What it says doesn't matter.
    fn say(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; 65];
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)?;
        self.wire.read(Duration::from_millis(50)).map(|_| ())
    }
}

impl Light for MasterKeys {
    fn spots(&self) -> Vec<(f32, f32)> {
        let wide = (self.rows[0].len() - 1) as f32;
        let all = self.rows.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate().map(move |(c, k)| (r, c, *k)));
        all.filter(|(_, _, k)| *k != NO).map(|(r, c, _)| (c as f32 / wide, r as f32 / 5.0)).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        if self.sent == colors && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent.clear();
        let mut board = [[0; 3]; 128];
        for (k, color) in self.rows.iter().flat_map(|r| r.iter()).filter(|k| **k != NO).zip(colors) {
            board[*k as usize] = *color;
        }
        // The colors come from us now.
        self.say(&[0x41, 0x02])?;
        for (i, part) in board.chunks(16).enumerate() {
            self.say(&[&[0xC0, 0x02, i as u8 * 2, 0], part.as_flattened()].concat())?;
        }
        self.sent = colors.to_vec();
        Ok(())
    }

    /// Back to its own effect.
    fn release(&mut self) -> Result<(), String> {
        self.sent.clear();
        self.say(&[0x41, 0x00])
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn a_picture() {
        let (t, wire) = twin(|_, m| vec![m[1..].to_vec()]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 87);
        let mut picture = vec![[0; 3]; 87];
        // Escape has number 96, the first of the seventh message. The key left of 1 has number 0, and
        // 1 comes right behind it.
        picture[0] = [1, 2, 3];
        picture[16] = [4, 5, 6];
        picture[17] = [7, 8, 9];
        l.show(&picture).unwrap();
        l.show(&picture).unwrap();
        l.release().unwrap();
        let mut want = vec![vec![0, 0x41, 2]];
        want.extend((0..8).map(|i| vec![0, 0xC0, 2, i * 2, 0]));
        want[1].extend([4, 5, 6, 7, 8, 9]);
        want[7].extend([1, 2, 3]);
        want.push(vec![0, 0x41, 0]);
        want.iter_mut().for_each(|m| m.resize(65, 0));
        assert_eq!(t.lock().unwrap().sent(Way::Write), want);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 87]).is_err());
        assert!(l.release().is_err());
    }

    #[test]
    fn every_key_has_a_number_of_its_own() {
        for (rows, count) in [(PRO_S, 87), (PRO_L, 108)] {
            let mut all: Vec<u8> = rows.concat().into_iter().filter(|k| *k != NO).collect();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), count);
            assert!(all[count - 1] < 128);
            assert!(rows.iter().all(|r| r.len() == rows[0].len()));
        }
    }

    #[test]
    fn strange_answers_are_survived() {
        for a in [vec![], vec![vec![]], vec![vec![0xFF; 64]]] {
            let (_, wire) = twin(move |_, _| a.clone());
            let mut l = open(wire, &MODELS[1], &Seen::default(), &[]).unwrap();
            assert!(l.show(&[[9; 3]; 108]).is_ok());
        }
    }
}
