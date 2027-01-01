//! The Logitech (before: Saitek) X56 joystick and throttle: one color for all lights of each.
//!
//! How they talk is from the OpenRGB project: LogitechX56Controller.cpp by Edbgon,
//! SPDX-License-Identifier: GPL-2.0-or-later. Its message 01 01 saves the color and is never sent.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const fn one(product: u16, usage: u16, name: &'static str) -> Model {
    Model { vendor: 0x0738, product, interface: Some(2), page: Some(0xFF00), usage: Some(usage), name, kind: 0 }
}

const MODELS: &[Model] = &[
    one(0x2221, 1, "Logitech X56 joystick"),
    one(0xA221, 1, "Logitech X56 throttle"),
    one(0x2221, 3, "Logitech X56 joystick"),
    one(0xA221, 3, "Logitech X56 throttle"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

const FULL: u8 = 0x64;

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(X56 { wire, sent: None }))
}

struct X56 {
    wire: AnyWire,
    sent: Option<Color>,
}

impl X56 {
    fn tell(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; 64];
        m[0] = 9;
        m[2..2 + what.len()].copy_from_slice(what);
        self.wire.set_feature(&m)
    }
}

impl Light for X56 {
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.5, 0.5)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let c @ [r, g, b] = colors.first().copied().unwrap_or_default();
        if self.sent != Some(c) {
            self.tell(&[2, FULL])?;
            self.tell(&[3, r, g, b])?;
            self.sent = Some(c);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn brightness_and_color() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut light = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(light.spots().len(), 1);
        light.show(&[[7, 8, 9]]).unwrap();
        light.show(&[[7, 8, 9]]).unwrap();
        let long = |m: &[u8]| (Way::Feature, [m, &vec![0; 64 - m.len()]].concat());
        assert_eq!(t.lock().unwrap().log, [long(&[9, 0, 2, 0x64]), long(&[9, 0, 3, 7, 8, 9])]);
        t.lock().unwrap().gone = true;
        assert!(light.show(&[[4, 5, 6]]).is_err());
    }
}
