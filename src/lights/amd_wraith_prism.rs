//! AMD's cooler Wraith Prism, over its USB cable.
//!
//! How it talks is from the OpenRGB project: AMDWraithPrismController.cpp by CalcProgrammer1,
//! SPDX-License-Identifier: GPL-2.0-or-later. Only its direct mode is here, which saves nothing.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::f32::consts::TAU;
use std::time::Duration;

const MODELS: &[Model] =
    &[Model { vendor: 0x2516, product: 0x0051, interface: Some(1), page: Some(0xFF00), usage: None, name: "AMD Wraith Prism", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

/// Numbers of its lights: logo, fan, then the ring from light to light.
const LIGHTS: [u8; 17] = [0x00, 0x01, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x10, 0x0F, 0x0E, 0x0D, 0x0C, 0x0B, 0x0A, 0x09];

struct Prism {
    wire: AnyWire,
    sent: Option<Vec<Color>>,
    shown: u32,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let mut p = Prism { wire, sent: None, shown: 0 };
    p.ask(&[0x41, 0x03])?;
    p.ask(&[0x51, 0x28, 0, 0, 0xE0])?;
    Ok(Box::new(p))
}

impl Prism {
    /// It answers each message; what it says doesn't matter.
    fn ask(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; 65];
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)?;
        self.wire.read(Duration::from_millis(250)).map(|_| ())
    }
}

impl Light for Prism {
    fn spots(&self) -> Vec<(f32, f32)> {
        let ring = (0..15).map(|i| (i as f32 / 15.0 * TAU).sin_cos());
        [(0.5, 0.5), (0.5, 0.3)].into_iter().chain(ring.map(|(s, c)| (0.5 + s / 2.0, 0.5 - c / 2.0))).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let now: Vec<Color> = colors.iter().copied().chain(std::iter::repeat([0; 3])).take(LIGHTS.len()).collect();
        self.shown = self.shown.wrapping_add(1);
        if self.sent.as_ref() == Some(&now) && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent = None;
        // Logo and fan in one message, the ring in the next.
        for part in [0..2, 2..17] {
            let mut m = vec![0xC0, 0x01, part.len() as u8, 0];
            m.extend(part.flat_map(|i| [LIGHTS[i], now[i][0], now[i][1], now[i][2]]));
            self.ask(&m)?;
        }
        self.sent = Some(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn a_picture() {
        let (t, wire) = twin(|_, _| vec![vec![0xFF; 64]]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 17);
        let picture: Vec<Color> = (0..17).map(|i| [i, 50 + i, 100 + i]).collect();
        l.show(&picture).unwrap();
        l.show(&picture).unwrap();
        let log = t.lock().unwrap();
        let sent = log.sent(Way::Write);
        assert_eq!(sent.len(), 4);
        assert!(sent.iter().all(|m| m.len() == 65));
        assert_eq!(sent[0][..4], [0, 0x41, 3, 0]);
        assert_eq!(sent[1][..7], [0, 0x51, 0x28, 0, 0, 0xE0, 0]);
        assert_eq!(sent[2][..14], [0, 0xC0, 1, 2, 0, 0, 0, 50, 100, 1, 1, 51, 101, 0]);
        assert_eq!(sent[3][..13], [0, 0xC0, 1, 15, 0, 8, 2, 52, 102, 7, 3, 53, 103]);
        assert_eq!(sent[3][61..], [9, 16, 66, 116]);
        drop(log);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 17]).is_err());
    }
}
