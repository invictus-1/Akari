//! Ducky keyboards Shine 7, One 2 RGB and One 2 RGB TKL.
//!
//! How they talk is from the OpenRGB project: DuckyKeyboardController.cpp and
//! RGBController_DuckyKeyboard.cpp by Adam Honse (CalcProgrammer1), SPDX-License-Identifier:
//! GPL-2.0-or-later.

use super::changed::{Changed, full, grid};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

const PAUSE: Duration = Duration::from_millis(2);
/// Room for the colors: 40 bytes in the first message and 60 in each of the other seven.
const ALL: usize = 460;
const FIRST: usize = 40;

const fn m(name: &'static str, product: u16, columns: u16) -> Model {
    Model { vendor: 0x04D9, product, interface: Some(1), page: None, usage: None, name, kind: columns }
}

const MODELS: &[Model] = &[m("Ducky Shine 7/Ducky One 2 RGB", 0x0348, 23), m("Ducky One 2 RGB TKL", 0x0356, 19)];

const __: u8 = 255;

/// The number of the light at each place. The small keyboard ends after 19 columns.
#[rustfmt::skip]
const KEYS: [[u8; 23]; 6] = [
    [0, __, 12, 18, 24, 30, __, 42, 48, 54, 60, __, 66, 72, 78, 84, 90, 96, 102, 108, 114, 120, 126],
    [1, 7, 13, 19, 25, 31, 37, 43, 49, 55, 61, __, 67, 73, 85, __, 91, 97, 103, 109, 115, 121, 127],
    [2, __, 8, 14, 20, 26, __, 32, 38, 44, 50, 56, 62, 68, 74, 86, 92, 98, 104, 110, 116, 122, 128],
    [3, __, 9, 15, 21, 27, __, 33, 39, 45, 51, 57, 63, 69, 75, 87, __, __, __, 111, 117, 123, __],
    [4, 10, 16, 22, 28, 34, __, 40, __, 46, 52, 58, 64, 70, 82, __, __, 100, __, 112, 118, 124, 131],
    [5, 11, 17, __, __, __, __, 41, __, __, __, __, 65, 77, 83, 89, 95, 101, 107, 113, __, 125, __],
];

pub struct Ducky {
    wire: AnyWire,
    numbers: Vec<u8>,
    spots: Vec<(f32, f32)>,
    sent: Changed,
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let columns = (model.kind as usize).clamp(1, KEYS[0].len());
    let cells: Vec<u8> = KEYS.iter().flat_map(|r| &r[..columns]).copied().collect();
    let (numbers, spots) = grid(columns, &cells, __);
    send(&mut wire, &[0x41, 0x01])?;
    Ok(Box::new(Ducky { wire, numbers, spots, sent: Changed::default() }))
}

fn send(wire: &mut AnyWire, what: &[u8]) -> Result<(), String> {
    let mut m = [0; 65];
    m[1..=what.len()].copy_from_slice(what);
    wire.write(&m)?;
    wire.pause(PAUSE);
    Ok(())
}

impl Light for Ducky {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.spots.clone()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let (wire, numbers) = (&mut self.wire, &self.numbers);
        self.sent.show(&full(colors, numbers.len()), numbers.len(), |_, all| {
            let mut data = [0; ALL];
            for (c, n) in all.iter().zip(numbers) {
                data[3 * *n as usize..][..3].copy_from_slice(c);
            }
            send(wire, &[0x56, 0x81, 0, 0, 1, 0, 0, 0, 8, 0, 0, 0, 0xAA, 0xAA, 0xAA, 0xAA])?;
            let mut m = vec![0x56, 0x83, 0, 0, 1, 0, 0, 0, 0x80, 1, 0, 0xC1, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0];
            m.extend(&data[..FIRST]);
            send(wire, &m)?;
            for (n, part) in (1..).zip(data[FIRST..].chunks(60)) {
                let mut m = vec![0x56, 0x83, n, 0];
                m.extend(part);
                send(wire, &m)?;
            }
            send(wire, &[0x51, 0x28, 0, 0, 0xFF])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn a_picture_byte_by_byte() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut light = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        let n = light.spots().len();
        assert_eq!(n, 20 + 21 + 21 + 17 + 18 + 13);
        let mut c = vec![[0; 3]; n];
        // Light 0 (Escape), light 12 (F1) at byte 36, light 18 (F2) at byte 54; the last one is 125.
        (c[0], c[1], c[2], c[n - 1]) = ([1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]);
        light.show(&c).unwrap();
        {
            let t = t.lock().unwrap();
            let sent = t.sent(Way::Write);
            let m = |bytes: &[(usize, u8)]| {
                let mut v = vec![0; 65];
                bytes.iter().for_each(|(at, b)| v[*at] = *b);
                v
            };
            assert_eq!(sent.len(), 11);
            assert_eq!(sent[0], m(&[(1, 0x41), (2, 1)]));
            assert_eq!(sent[1], m(&[(1, 0x56), (2, 0x81), (5, 1), (9, 8), (13, 0xAA), (14, 0xAA), (15, 0xAA), (16, 0xAA)]));
            let head = [(1, 0x56), (2, 0x83), (5, 1), (9, 0x80), (10, 1), (12, 0xC1), (17, 0xFF), (18, 0xFF), (19, 0xFF), (20, 0xFF)];
            let colors = [(25, 1), (26, 2), (27, 3), (61, 4), (62, 5), (63, 6)];
            assert_eq!(sent[2], m(&[&head[..], &colors].concat()));
            assert_eq!(sent[3], m(&[(1, 0x56), (2, 0x83), (3, 1), (19, 7), (20, 8), (21, 9)]));
            // 3 * 125 = 375 = 40 + 5 * 60 + 35.
            assert_eq!(sent[8], m(&[(1, 0x56), (2, 0x83), (3, 6), (40, 10), (41, 11), (42, 12)]));
            assert_eq!(sent[10], m(&[(1, 0x51), (2, 0x28), (5, 0xFF)]));
            assert_eq!(t.paused, PAUSE * 11);
        }
        light.show(&[]).unwrap();
        light.show(&[[1; 3]; 400]).unwrap();
        t.lock().unwrap().gone = true;
        assert!(light.show(&c).is_err());
        let (_, wire) = twin(|_, _| vec![]);
        assert_eq!(open(wire, &MODELS[1], &Seen::default(), &[]).unwrap().spots().len(), 16 + 17 + 17 + 14 + 14 + 11);
    }
}
