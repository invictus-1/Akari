//! HYTE's keyboard Keeb TKL: its keys and the band of light around it.
//!
//! How it talks is from the OpenRGB project: HYTEKeyboardController.cpp by CalcProgrammer1,
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const MODELS: &[Model] =
    &[Model { vendor: 0x3402, product: 0x0300, interface: None, page: Some(0xFF11), usage: Some(0xF0), name: "HYTE Keeb TKL", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

/// No key here.
const NO: u8 = 0xFF;
/// Number of each key. The space bar has five lights; the first row are the media keys.
const KEYS: [[u8; 17]; 7] = [
    [77, 78, 79, 98, 100, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO],
    [0, NO, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
    [21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37],
    [42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58],
    [63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, NO, 76, NO, NO, NO],
    [84, NO, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, NO, 97, NO, 99, NO],
    [105, 106, 107, NO, 109, 110, 111, 112, 113, NO, 115, 116, 117, 118, 119, 120, 121],
];
const AROUND: usize = 63;

struct Keeb {
    wire: AnyWire,
    sent: Vec<Color>,
    shown: u32,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Keeb { wire, sent: vec![], shown: 0 }))
}

fn keys() -> impl Iterator<Item = (usize, usize, u8)> {
    KEYS.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate().map(move |(c, k)| (r, c, *k))).filter(|(_, _, k)| *k != NO)
}

impl Keeb {
    /// Says which lights come, then their colors in messages without any head.
    fn stream(&mut self, part: u8, messages: usize, colors: &[Color]) -> Result<(), String> {
        self.wire.set_feature(&[0, 0x04, part, 0, 0, 0, 0, 0, 0])?;
        let mut all = colors.as_flattened().to_vec();
        all.resize(messages * 64, 0);
        all.chunks(64).try_for_each(|m| self.wire.write(&[&[0], m].concat()))
    }
}

impl Light for Keeb {
    /// The keys, then the band as a row at the front.
    fn spots(&self) -> Vec<(f32, f32)> {
        let band = (0..AROUND).map(|i| (i as f32 / (AROUND - 1) as f32, 1.0));
        keys().map(|(r, c, _)| (c as f32 / 16.0, r as f32 / 7.0)).chain(band).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        if self.sent == colors && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent.clear();
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        let mut board = [[0; 3]; 128];
        keys().for_each(|(_, _, k)| board[k as usize] = rest.next().unwrap_or_default());
        let band: Vec<Color> = rest.take(AROUND).collect();
        self.stream(0xF0, 6, &board)?;
        self.stream(0xF1, 3, &band)?;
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
        assert_eq!(l.spots().len(), 96 + 63);
        let mut picture = vec![[0; 3]; 96 + 63];
        // Escape is number 0 and comes after the five media keys.
        picture[5] = [1, 2, 3];
        // The last key has number 121, byte 363 to 365: the sixth message, 43 behind its start.
        picture[95] = [4, 5, 6];
        picture[96] = [7, 8, 9];
        l.show(&picture).unwrap();
        l.show(&picture).unwrap();
        let log = t.lock().unwrap();
        // First the keys, then the band, each with its own start.
        assert_eq!(log.log.iter().map(|(w, _)| *w == Way::Feature).collect::<Vec<_>>(), [true, false, false, false, false, false, false, true, false, false, false]);
        assert_eq!(log.sent(Way::Feature), [[0, 4, 0xF0, 0, 0, 0, 0, 0, 0], [0, 4, 0xF1, 0, 0, 0, 0, 0, 0]]);
        let sent = log.sent(Way::Write);
        assert!(sent.iter().all(|m| m.len() == 65 && m[0] == 0));
        assert_eq!(sent[0][..5], [0, 1, 2, 3, 0]);
        assert_eq!(sent[5][43..][..5], [0, 4, 5, 6, 0]);
        assert_eq!(sent[6][..5], [0, 7, 8, 9, 0]);
        assert_eq!(sent.iter().map(|m| m.iter().filter(|b| **b != 0).count()).sum::<usize>(), 9);
        drop(log);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 159]).is_err());
    }

    #[test]
    fn every_key_has_a_number_of_its_own() {
        let mut all: Vec<u8> = keys().map(|k| k.2).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 96);
    }
}
