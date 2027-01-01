//! The NZXT Lift mouse: three lights on each side.
//!
//! How it talks is from the OpenRGB project: NZXTMouseController.cpp by CalcProgrammer1,
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const MODELS: &[Model] = &[Model { vendor: 0x1E71, product: 0x2100, interface: Some(0), page: Some(0xFFCA), usage: Some(1), name: "NZXT Lift", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

/// Where each light is in the message.
const PLACES: [usize; 6] = [33, 29, 25, 37, 41, 45];

struct Lift(AnyWire);

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Lift(wire)))
}

impl Light for Lift {
    fn spots(&self) -> Vec<(f32, f32)> {
        (0..6).map(|i| ((i / 3) as f32, (i % 3) as f32 / 2.0)).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut m = [0; 64];
        m[..6].copy_from_slice(&[0x43, 0xAE, 0, 0x10, 0x02, 0x3F]);
        m[24] = 0x06;
        for (at, c) in PLACES.iter().zip(colors) {
            m[*at..at + 3].copy_from_slice(c);
        }
        self.0.write(&m)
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
        assert_eq!(l.spots().len(), 6);
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12], [13, 14, 15], [16, 17, 18]]).unwrap();
        let mut want = [0u8; 64];
        want[..6].copy_from_slice(&[0x43, 0xAE, 0, 0x10, 0x02, 0x3F]);
        want[24..48].copy_from_slice(&[6, 7, 8, 9, 0, 4, 5, 6, 0, 1, 2, 3, 0, 10, 11, 12, 0, 13, 14, 15, 0, 16, 17, 18]);
        assert_eq!(t.lock().unwrap().sent(Way::Write), [&want[..]]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[]).is_err());
    }
}
