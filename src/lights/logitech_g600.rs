//! The Logitech G600 mouse: one light behind its side buttons.
//!
//! How it talks is from the OpenRGB project: LogitechG600Controller.cpp by austinleroy,
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const MODELS: &[Model] = &[Model { vendor: 0x046D, product: 0xC24A, interface: Some(1), page: Some(0xFF80), usage: None, name: "Logitech G600", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(G600 { wire, sent: None }))
}

struct G600 {
    wire: AnyWire,
    sent: Option<Color>,
}

impl Light for G600 {
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.5, 0.5)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let c @ [r, g, b] = colors.first().copied().unwrap_or_default();
        if self.sent != Some(c) {
            // The 0 after the color: it stands still.
            self.wire.set_feature(&[0xF1, r, g, b, 0, 0, 0, 0])?;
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
    fn one_light_one_message() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut light = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(light.spots().len(), 1);
        light.show(&[[1, 2, 3]]).unwrap();
        light.show(&[[1, 2, 3]]).unwrap();
        assert_eq!(t.lock().unwrap().log, [(Way::Feature, vec![0xF1, 1, 2, 3, 0, 0, 0, 0])]);
        t.lock().unwrap().gone = true;
        assert!(light.show(&[[4, 5, 6]]).is_err());
    }
}
