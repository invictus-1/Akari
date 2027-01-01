//! AMD's own Radeon RX 6000 cards, whose logo is lit by a little Cooler Master controller on USB.
//!
//! How it talks is from the OpenRGB project: CMR6000Controller.cpp by Eric S (edbgon),
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

/// `kind` 1: it takes a second message with the color.
const MODELS: &[Model] = &[
    Model { vendor: 0x2516, product: 0x014D, interface: Some(1), page: None, usage: None, name: "AMD Radeon RX 6000", kind: 0 },
    Model { vendor: 0x2516, product: 0x015B, interface: Some(1), page: None, usage: None, name: "AMD Radeon RX 6900", kind: 1 },
];

pub const FAMILY: Family = Family { models: MODELS, open };

struct Radeon {
    wire: AnyWire,
    second: bool,
    sent: Option<Color>,
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Radeon { wire, second: model.kind == 1, sent: None, shown: 0 }))
}

impl Radeon {
    fn send(&mut self, what: &[u8], rest: u8) -> Result<(), String> {
        let mut m = [rest; 65];
        m[0] = 0;
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)
    }

    /// What it answers doesn't matter, only that it had the time to.
    fn ask(&mut self, what: &[u8]) -> Result<(), String> {
        self.send(what, 0)?;
        self.wire.read(Duration::from_millis(250)).map(|_| ())
    }
}

impl Light for Radeon {
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.5, 0.5)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let now = colors.first().copied().unwrap_or_default();
        self.shown = self.shown.wrapping_add(1);
        if self.sent == Some(now) && self.shown % 256 != 0 {
            return Ok(());
        }
        self.sent = None;
        let [r, g, b] = now;
        self.ask(&[0x41, 0x80])?;
        if self.second {
            self.ask(&[0x51, 0x9C, 0x01, 0, r, g, b])?;
        }
        // Mode 0, full brightness in front of the color.
        self.send(&[0x51, 0x2C, 0x01, 0, 0, 0xFF, 0, 0xFF, 0xFF, 0xFF, r, g, b, 0, 0, 0], 0xFF)?;
        self.ask(&[0x51, 0xA0, 0x01, 0, 0, 0x03, 0, 0, 0x05, 0x06])?;
        self.ask(&[0x51, 0x28, 0, 0, 0xE0])?;
        self.sent = Some(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    fn long(what: &[u8], rest: u8) -> Vec<u8> {
        let mut m = what.to_vec();
        m.resize(65, rest);
        m
    }

    #[test]
    fn a_picture() {
        let all = [
            long(&[0, 0x41, 0x80], 0),
            long(&[0, 0x51, 0x9C, 1, 0, 1, 2, 3], 0),
            long(&[0, 0x51, 0x2C, 1, 0, 0, 0xFF, 0, 0xFF, 0xFF, 0xFF, 1, 2, 3, 0, 0, 0], 0xFF),
            long(&[0, 0x51, 0xA0, 1, 0, 0, 3, 0, 0, 5, 6], 0),
            long(&[0, 0x51, 0x28, 0, 0, 0xE0], 0),
        ];
        for model in MODELS {
            let (t, wire) = twin(|_, _| vec![vec![0xFF; 64]]);
            let mut l = open(wire, model, &Seen::default(), &[]).unwrap();
            l.show(&[[1, 2, 3]]).unwrap();
            l.show(&[[1, 2, 3]]).unwrap();
            let want: Vec<_> = all.iter().filter(|m| model.kind == 1 || m[2] != 0x9C).collect();
            assert_eq!(t.lock().unwrap().sent(Way::Write), want);
            t.lock().unwrap().gone = true;
            assert!(l.show(&[[9; 3]]).is_err());
        }
    }
}
