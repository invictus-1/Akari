//! The light bar of Sony's gamepads DualShock 4, DualSense and DualSense Edge, over a cable only.
//!
//! How they talk is from the OpenRGB project: SonyDS4Controller.cpp by Pol Rius (alpemwarrior) and
//! SonyDualSenseController.cpp by Flora Aubry, SPDX-License-Identifier: GPL-2.0-or-later. Every
//! message says which parts of it count. OpenRGB lets them all count, which would stop a game's
//! rumble and its trigger effects 30 times a second; here only the light bar counts (the bits are
//! those of Linux' own driver hid-playstation.c). The five small lights that show the player stay as
//! the game has set them.

use super::changed::{Changed, full};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

pub const FAMILY: Family = Family { models: MODELS, open };

const DUALSHOCK: u16 = 4;
const DUALSENSE: u16 = 5;

const fn m(name: &'static str, product: u16, kind: u16) -> Model {
    Model { vendor: 0x054C, product, interface: None, page: None, usage: None, name, kind }
}

const MODELS: &[Model] = &[
    m("Sony DualShock 4", 0x05C4, DUALSHOCK),
    m("Sony DualShock 4", 0x09CC, DUALSHOCK),
    m("Sony DualShock 4", 0x0BA0, DUALSHOCK),
    m("Sony DualSense", 0x0CE6, DUALSENSE),
    m("Sony DualSense Edge", 0x0DF2, DUALSENSE),
];

pub struct Gamepad {
    wire: AnyWire,
    kind: u16,
    sent: Changed,
}

fn open(wire: AnyWire, model: &Model, seen: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    // Without a cable it has no interface number and wants other messages.
    if seen.interface < 0 {
        return Err("its light can only be set over a cable".into());
    }
    Ok(Box::new(Gamepad { wire, kind: model.kind, sent: Changed::default() }))
}

impl Light for Gamepad {
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.5, 0.5)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let (wire, kind) = (&mut self.wire, self.kind);
        self.sent.show(&full(colors, 1), 1, |_, bar| {
            let [r, g, b] = bar[0];
            if kind == DUALSHOCK {
                // 1 would be the rumble, 4 the blinking.
                return wire.write(&[0x05, 2, 0, 0, 0, 0, r, g, b, 0, 0]);
            }
            let mut m = [0; 48];
            // The byte after the number is for rumble and triggers and stays empty.
            (m[0], m[2]) = (0x02, 0x04);
            m[45..].copy_from_slice(&[r, g, b]);
            wire.write(&m)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn only_the_light_bar_is_told() {
        let seen = Seen { interface: 3, ..Default::default() };
        let mut sense = vec![0; 48];
        (sense[0], sense[2], sense[45], sense[46], sense[47]) = (2, 4, 1, 2, 3);
        for (model, want) in [(&MODELS[1], vec![5, 2, 0, 0, 0, 0, 1, 2, 3, 0, 0]), (&MODELS[3], sense)] {
            let (t, wire) = twin(|_, _| vec![]);
            let mut light = open(wire, model, &seen, &[]).unwrap();
            assert_eq!(light.spots().len(), 1);
            light.show(&[[1, 2, 3]]).unwrap();
            light.show(&[[1, 2, 3], [9; 3]]).unwrap();
            assert_eq!(t.lock().unwrap().sent(Way::Write), [want]);
            light.show(&[]).unwrap();
            t.lock().unwrap().gone = true;
            assert!(light.show(&[[9; 3]]).is_err());
            let (t, wire) = twin(|_, _| vec![]);
            assert!(open(wire, model, &Seen { interface: -1, ..Default::default() }, &[]).is_err());
            assert!(t.lock().unwrap().log.is_empty());
        }
    }
}
