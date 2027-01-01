//! Obinslab Anne Pro 2.
//!
//! How it talks is from the OpenRGB project: AnnePro2Controller.cpp and RGBController_AnnePro2.cpp by
//! Sergey Gavrilov (DrZlo13), SPDX-License-Identifier: GPL-2.0-or-later. It needs a quarter of a
//! second for one picture.

use super::changed::{Changed, grid};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

const COLUMNS: usize = 14;
/// Colors in one message, in bytes.
const ROOM: usize = 51;
const PAUSE: Duration = Duration::from_millis(50);

const fn m(vendor: u16, product: u16) -> Model {
    Model { vendor, product, interface: Some(1), page: None, usage: None, name: "Anne Pro 2", kind: 0 }
}

const MODELS: &[Model] = &[m(0x04D9, 0x8008), m(0x04D9, 0x8009), m(0x04D9, 0xA292), m(0x04D9, 0xA293), m(0x3311, 0xA297)];

/// Where it has keys. It wants a color for each place, key or not.
const PLACES: [&str; 5] = ["xxxxxxxxxxxxxx", "xxxxxxxxxxxxxx", "xxxxxxxxxxxxx ", "x xxxxxxxxxxx ", "x xx  x  xxxx "];

pub struct AnnePro {
    wire: AnyWire,
    sent: Changed,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(AnnePro { wire, sent: Changed::default() }))
}

impl Light for AnnePro {
    fn spots(&self) -> Vec<(f32, f32)> {
        grid(COLUMNS, PLACES.concat().as_bytes(), b' ').1
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied();
        let all: Vec<Color> = PLACES.concat().bytes().map(|p| if p == b' ' { None } else { rest.next() }.unwrap_or_default()).collect();
        let wire = &mut self.wire;
        self.sent.show(&all, all.len(), |_, all| {
            let data = all.concat();
            let messages = data.len().div_ceil(ROOM) as u8;
            for (n, part) in (0..).zip(data.chunks(ROOM)) {
                let mut m = [0; 64];
                m[..13].copy_from_slice(&[0, 0x7B, 0x10, 0x41, messages << 4 | n, part.len() as u8 + 4, 0, 0, 0x7D, 0x20, 3, 0xFF, 2]);
                m[13..13 + part.len()].copy_from_slice(part);
                wire.write(&m)?;
                wire.pause(PAUSE);
            }
            Ok(())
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
        assert_eq!(light.spots().len(), 61);
        let mut c = vec![[0; 3]; 61];
        // Key 17 is place 17, the first color of message 2. Key 60, the last one, is place 68: byte
        // 204, the first of message 5.
        (c[0], c[17], c[60]) = ([1, 2, 3], [4, 5, 6], [7, 8, 9]);
        light.show(&c).unwrap();
        {
            let t = t.lock().unwrap();
            let want = [(0x50, 55, [1, 2, 3]), (0x51, 55, [4, 5, 6]), (0x52, 55, [0; 3]), (0x53, 55, [0; 3]), (0x54, 10, [7, 8, 9])].map(|(n, size, c)| {
                let mut m = vec![0, 0x7B, 0x10, 0x41, n, size, 0, 0, 0x7D, 0x20, 3, 0xFF, 2];
                m.extend(c);
                m.resize(64, 0);
                m
            });
            assert_eq!(t.sent(Way::Write), want);
            assert_eq!(t.paused, PAUSE * 5);
        }
        light.show(&[]).unwrap();
        light.show(&[[1; 3]; 200]).unwrap();
        t.lock().unwrap().gone = true;
        assert!(light.show(&c).is_err());
    }
}
