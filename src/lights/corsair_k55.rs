//! The Corsair K55 RGB PRO XT keyboard.
//!
//! How it talks is from the OpenRGB project: CorsairK55RGBPROXTController.cpp, which names no author,
//! SPDX-License-Identifier: GPL-2.0-or-later. Its own effects are left out on purpose.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

pub const FAMILY: Family = Family { models: MODELS, open };

const MODELS: &[Model] =
    &[Model { vendor: 0x1B1C, product: 0x1BA1, interface: Some(1), page: Some(0xFF42), usage: None, name: "Corsair K55 RGB PRO XT", kind: 0 }];

const SIZE: usize = 65;
/// Places in the message for each color: first all reds, then all greens, then all blues.
const PLACES: usize = 137;

/// No key here.
const __: u8 = 255;
/// The place of each key in the message, as it lies on the keyboard.
#[rustfmt::skip]
const KEYS: &[&[u8]] = &[
    &[127, 37, __, 54, 55, 56, 57, __, 58, 59, 60, 61, __, 62, 63, 64, 65, 66, 67, 68],
    &[128, 49, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, __, 41, 42, 38, __, 69, 70, 71, 79, 80, 81, 82],
    &[129, 39, __, 16, 22, 4, 17, __, 19, 24, 20, 8, 14, 15, 43, 44, 36, 72, 73, 74, 91, 92, 93, 83],
    &[130, 53, __, 0, 18, 3, 5, __, 6, 7, 9, 10, 11, 47, 48, 46, __, __, __, __, 88, 89, 90],
    &[131, 102, 96, 25, 23, 2, 21, __, 1, __, 13, 12, 50, 51, 52, 106, __, __, 78, __, 85, 86, 87, 84],
    &[132, 101, 104, 103, __, __, __, __, 40, __, __, __, __, 107, 118, 97, 105, 76, 77, 75, 94, __, 95],
];

struct K55 {
    wire: AnyWire,
    sent: Option<Vec<Color>>,
    /// Counts the pictures: after a minute without one the keyboard plays its rainbow again.
    shown: u32,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let mut me = K55 { wire, sent: None, shown: 0 };
    me.send(&[8, 1, 3, 0, 2])?;
    me.send(&[8, 2, 0x5F])?;
    me.send(&[8, 0x0D, 0, 1])?;
    Ok(Box::new(me))
}

fn keys() -> impl Iterator<Item = (usize, usize, usize)> {
    KEYS.iter().enumerate().flat_map(|(y, r)| r.iter().enumerate().filter(|(_, k)| **k != __).map(move |(x, k)| (*k as usize, x, y)))
}

impl K55 {
    fn send(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; SIZE];
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)
    }
}

impl Light for K55 {
    fn spots(&self) -> Vec<(f32, f32)> {
        keys().map(|(_, x, y)| (x as f32 / 23.0, y as f32 / 5.0)).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let all: Vec<Color> = colors.iter().copied().chain(std::iter::repeat([0; 3])).take(keys().count()).collect();
        self.shown = self.shown.wrapping_add(1);
        if self.sent.as_ref() == Some(&all) && self.shown % 8 != 0 {
            return Ok(());
        }
        self.sent = None;
        // The first four bytes stay empty.
        let mut data = [0; 4 + 3 * PLACES];
        for ((key, ..), c) in keys().zip(&all) {
            for (i, v) in c.iter().enumerate() {
                data[4 + i * PLACES + key] = *v;
            }
        }
        let (first, rest) = data.split_at(SIZE - 8);
        let len = (3 * PLACES as u16).to_le_bytes();
        self.send(&[&[8, 6, 0, len[0], len[1], 0, 0], first].concat())?;
        for part in rest.chunks(SIZE - 4) {
            self.send(&[&[8, 7, 0], part].concat())?;
        }
        self.sent = Some(all);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Way, twin};

    fn message(start: &[u8]) -> Vec<u8> {
        let mut m = start.to_vec();
        m.resize(65, 0);
        m
    }

    #[test]
    fn a_picture_goes_out_as_the_original_does_it() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 111);
        // The first two lights are G1, place 127, and Escape, place 37.
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent[..3], [message(&[0, 8, 1, 3, 0, 2]), message(&[0, 8, 2, 0x5F]), message(&[0, 8, 0x0D, 0, 1])]);
        assert_eq!(sent.len(), 3 + 7);
        let mut first = message(&[0, 8, 6, 0, 0x9B, 1]);
        first[12 + 37] = 4;
        assert_eq!(sent[3], first);
        // 53 bytes were in the first message, 61 are in each other one: red 127, green 137 + 37 and
        // 137 + 127, blue 274 + 37 and 274 + 127.
        for (n, want) in [(0, vec![]), (1, vec![(13, 1), (60, 5)]), (2, vec![]), (3, vec![(28, 2)]), (4, vec![(14, 6)]), (5, vec![(43, 3)])] {
            let mut m = message(&[0, 8, 7]);
            for (at, v) in want {
                m[4 + at] = v;
            }
            assert_eq!(sent[4 + n], m, "message {n}");
        }
    }

    #[test]
    fn a_picture_that_stays_is_sent_now_and_then() {
        let (t, wire) = twin(|_, _| vec![vec![0xFF; 300]]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        for _ in 0..8 {
            l.show(&[[1; 3]; 111]).unwrap();
        }
        assert_eq!(t.lock().unwrap().log.len(), 3 + 2 * 7);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[2; 3]; 111]).is_err());
    }
}
