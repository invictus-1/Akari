//! SteelSeries keyboards with a few big lights: Apex 3, Apex 3 TKL, Apex 350 and the first Apex.
//!
//! How they talk is from the OpenRGB project: SteelSeriesApexTZoneController.cpp by Edbgon,
//! SteelSeriesApex8ZoneController.cpp by Dr_No and Paul K. Gerke and
//! SteelSeriesOldApexController.cpp by RAMChYLD and bahorn,
//! SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! The Apex 3 saves with 06 and 09, which are never sent. The Apex 3 TKL has a brightness of its
//! own, which is left as it is.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const APEX_3: u16 = 0;
const APEX_3_TKL: u16 = 1;
const FIRST: u16 = 2;

const MODELS: &[Model] = &[
    Model { vendor: 0x1038, product: 0x161A, interface: Some(3), page: None, usage: None, name: "SteelSeries Apex 3", kind: APEX_3 },
    Model { vendor: 0x1038, product: 0x1622, interface: Some(1), page: Some(0xFFC0), usage: Some(1), name: "SteelSeries Apex 3 TKL", kind: APEX_3_TKL },
    Model { vendor: 0x1038, product: 0x1202, interface: Some(0), page: None, usage: None, name: "SteelSeries Apex", kind: FIRST },
    Model { vendor: 0x1038, product: 0x1206, interface: Some(0), page: None, usage: None, name: "SteelSeries Apex 350", kind: FIRST },
];

pub const FAMILY: Family = Family { models: MODELS, open };

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Zones { wire, kind: model.kind, sent: None }))
}

struct Zones {
    wire: AnyWire,
    kind: u16,
    sent: Option<Vec<Color>>,
}

impl Light for Zones {
    fn spots(&self) -> Vec<(f32, f32)> {
        let row = |n: usize| (0..n).map(|i| (i as f32 / (n - 1) as f32, 0.5)).collect();
        match self.kind {
            APEX_3 => row(10),
            APEX_3_TKL => row(8),
            // Letters, number pad, function keys, macro keys at the left, logo.
            _ => vec![(0.4, 0.6), (1.0, 0.6), (0.4, 0.0), (0.0, 0.6), (0.4, 1.0)],
        }
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut c = colors.to_vec();
        c.resize(self.spots().len(), [0; 3]);
        if self.sent.as_ref() == Some(&c) {
            return Ok(());
        }
        let message = |start: &[u8], rest: &[u8], len: usize| {
            let mut m = [start, rest].concat();
            m.resize(len, 0);
            m
        };
        match self.kind {
            APEX_3 => {
                self.wire.write(&message(&[0, 0x0A, 0, 0x64], &[], 33))?;
                self.wire.write(&message(&[0, 0x0B, 0], c.as_flattened(), 33))?;
            }
            APEX_3_TKL => self.wire.write(&message(&[0, 0x21, 0xFF], c.as_flattened(), 65))?,
            // The 8 after each color: shown as it is, without an effect.
            _ => self.wire.write(&message(&[0, 7, 0], &c.iter().flat_map(|c| [c[0], c[1], c[2], 8]).collect::<Vec<_>>(), 33))?,
        }
        self.sent = Some(c);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    /// What a picture of 1, 2, 3, ... sends. The same again must send nothing.
    fn log(model: usize, lights: usize) -> Vec<Vec<u8>> {
        let (t, wire) = twin(|_, _| vec![]);
        let mut light = open(wire, &MODELS[model], &Seen::default(), &[]).unwrap();
        assert_eq!(light.spots().len(), lights);
        let picture: Vec<Color> = (0..40u8).map(|i| [3 * i + 1, 3 * i + 2, 3 * i + 3]).collect();
        light.show(&picture).unwrap();
        light.show(&picture).unwrap();
        let log = t.lock().unwrap().log.clone();
        assert!(log.iter().all(|(w, _)| *w == Way::Write));
        t.lock().unwrap().gone = true;
        assert!(light.show(&[]).is_err());
        log.into_iter().map(|(_, m)| m).collect()
    }

    fn up_to(start: &[u8], last: u8, len: usize) -> Vec<u8> {
        let mut m = [start, &(1..=last).collect::<Vec<_>>()].concat();
        m.resize(len, 0);
        m
    }

    #[test]
    fn apex_3() {
        assert_eq!(log(0, 10), [up_to(&[0, 0x0A, 0, 0x64], 0, 33), up_to(&[0, 0x0B, 0], 30, 33)]);
        assert_eq!(log(1, 8), [up_to(&[0, 0x21, 0xFF], 24, 65)]);
    }

    #[test]
    fn the_first_apex() {
        #[rustfmt::skip]
        let m = [
            0, 7, 0, 1, 2, 3, 8, 4, 5, 6, 8, 7, 8, 9, 8, 10, 11, 12, 8, 13, 14, 15, 8,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(log(2, 5), [m]);
        assert_eq!(log(3, 5), [m]);
    }
}
