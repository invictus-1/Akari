//! SteelSeries QcK Prism Cloth mouse mats: two lights, one below and one above.
//!
//! How they talk is from the OpenRGB project: SteelSeriesQCKMatController.cpp by Edbgon,
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const fn one(product: u16, name: &'static str) -> Model {
    Model { vendor: 0x1038, product, interface: Some(0), page: None, usage: None, name, kind: 0 }
}

const MODELS: &[Model] = &[
    one(0x150A, "SteelSeries QcK Prism Cloth Medium"),
    one(0x150D, "SteelSeries QcK Prism Cloth XL"),
    one(0x151E, "SteelSeries QcK Prism Cloth XL Destiny"),
    one(0x1520, "SteelSeries QcK Prism Cloth XL Destiny 2 Lightfall"),
    one(0x1514, "SteelSeries QcK Prism Cloth XL CS:GO Neon Rider"),
    one(0x151C, "SteelSeries QcK Prism Cloth XL CS:GO Neo Noir"),
    one(0x1516, "SteelSeries QcK Prism Cloth 3XL"),
    one(0x1518, "SteelSeries QcK Prism Cloth 4XL"),
    one(0x151A, "SteelSeries QcK Prism Cloth 5XL"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Mat { wire, sent: None }))
}

struct Mat {
    wire: AnyWire,
    sent: Option<[Color; 2]>,
}

impl Light for Mat {
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.5, 1.0), (0.5, 0.0)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let c = [0, 1].map(|i| colors.get(i).copied().unwrap_or_default());
        if self.sent == Some(c) {
            return Ok(());
        }
        let mut m = [0; 525];
        m[1] = 0x0E;
        m[3] = 2;
        for (i, c) in c.iter().enumerate() {
            let at = 5 + 12 * i;
            m[at..at + 3].copy_from_slice(c);
            m[at + 3..at + 6].copy_from_slice(&[0xFF, 0x32, 0xC8]);
        }
        for at in [0x0E, 0x19, 0x1A, 0x1C] {
            m[at] = 1;
        }
        self.wire.set_feature(&m)?;
        let mut go = [0; 65];
        go[1] = 0x0D;
        self.wire.write(&go)?;
        self.sent = Some(c);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn both_lights_in_one_message() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut light = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(light.spots().len(), 2);
        light.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        light.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        let log = t.lock().unwrap().log.clone();
        assert_eq!(log.len(), 2);
        #[rustfmt::skip]
        let start = [
            0, 0x0E, 0, 2, 0, 1, 2, 3, 0xFF, 0x32, 0xC8, 0, 0, 0, 1, 0,
            0, 4, 5, 6, 0xFF, 0x32, 0xC8, 0, 0, 1, 1, 0, 1,
        ];
        assert_eq!(log[0], (Way::Feature, [&start[..], &[0; 525 - 29]].concat()));
        assert_eq!(log[1], (Way::Write, [&[0, 0x0D][..], &[0; 63]].concat()));
        t.lock().unwrap().gone = true;
        assert!(light.show(&[]).is_err());
    }
}
