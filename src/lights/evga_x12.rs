//! EVGA's mouse X12.
//!
//! How it talks is from the OpenRGB project: EVGAX12Controller.cpp by QuickMythril,
//! SPDX-License-Identifier: GPL-2.0-or-later. Its colors are forgotten when it is unplugged.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

const MODELS: &[Model] =
    &[Model { vendor: 0x3842, product: 0x2422, interface: Some(1), page: Some(0x08), usage: Some(0x4B), name: "EVGA X12", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

/// Places of side, wheel and logo in its messages. Place 1 has no light.
const PLACES: [usize; 3] = [0, 2, 3];
const PAUSE: Duration = Duration::from_millis(5);

struct X12 {
    wire: AnyWire,
    started: bool,
    sent: Option<[Color; 3]>,
    shown: u32,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(X12 { wire, started: false, sent: None, shown: 0 }))
}

impl X12 {
    fn send(&mut self, what: u8, fill: impl FnOnce(&mut [u8])) -> Result<(), String> {
        let mut m = [0; 40];
        m[..4].copy_from_slice(&[0x07, 0xEA, 0x02, what]);
        fill(&mut m[4..]);
        self.wire.set_feature(&m)?;
        self.wire.pause(PAUSE);
        Ok(())
    }
}

impl Light for X12 {
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.0, 0.5), (0.5, 0.2), (0.5, 0.8)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let now = [0, 1, 2].map(|i| colors.get(i).copied().unwrap_or_default());
        self.shown = self.shown.wrapping_add(1);
        if self.sent == Some(now) && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent = None;
        self.send(0x02, |m| {
            for (p, [r, g, b]) in PLACES.into_iter().zip(now) {
                m[p * 4..][..4].copy_from_slice(&[0xFF, r, g, b]);
            }
            m[16..20].fill(1);
        })?;
        if !self.started {
            // Each light shows a steady color.
            self.send(0x01, |m| PLACES.into_iter().for_each(|p| m[p] = 1))?;
            self.started = true;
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
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 3);
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
        l.show(&[[0; 3]; 3]).unwrap();
        let mut colors = vec![7, 0xEA, 2, 2, 0xFF, 1, 2, 3, 0, 0, 0, 0, 0xFF, 4, 5, 6, 0xFF, 7, 8, 9, 1, 1, 1, 1];
        colors.resize(40, 0);
        let mut steady = vec![7, 0xEA, 2, 1, 1, 0, 1, 1];
        steady.resize(40, 0);
        let log = t.lock().unwrap();
        let sent = log.sent(Way::Feature);
        assert_eq!(sent[..2], [colors, steady]);
        // The start isn't said twice.
        assert_eq!((sent.len(), sent[2][3]), (3, 2));
        drop(log);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 3]).is_err());
    }
}
