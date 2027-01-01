//! The rings of light around the sticks of the ASUS ROG Ally and Ally X.
//!
//! How they talk is from the OpenRGB project: AsusROGAllyController.cpp and
//! RGBController_AsusROGAlly.cpp by Adam Honse (CalcProgrammer1), SPDX-License-Identifier:
//! GPL-2.0-or-later. Its messages 0xB3 to 0xB5 (effects and saving) are left out on purpose, and the
//! brightness stays as the person has set it.

use super::changed::{Changed, full};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

pub const FAMILY: Family = Family { models: MODELS, open };

const LIGHTS: usize = 4;
const SIZE: usize = 64;

const fn m(name: &'static str, product: u16) -> Model {
    Model { vendor: 0x0B05, product, interface: Some(2), page: Some(0xFF31), usage: Some(0x76), name, kind: 0 }
}

const MODELS: &[Model] = &[m("ASUS ROG Ally", 0x1ABE), m("ASUS ROG Ally X", 0x1B4C)];

pub struct Ally {
    wire: AnyWire,
    sent: Changed,
}

fn open(mut wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    // The greeting has another number than the colors and may belong to another part of the device;
    // the C++ doesn't look whether it arrives.
    let _ = send(&mut wire, &[0x5D, 0xB9]);
    let _ = send(&mut wire, b"\x5DASUS Tech.Inc.");
    Ok(Box::new(Ally { wire, sent: Changed::default() }))
}

fn send(wire: &mut AnyWire, what: &[u8]) -> Result<(), String> {
    let mut m = [0; SIZE];
    m[..what.len()].copy_from_slice(what);
    wire.set_feature(&m)
}

impl Light for Ally {
    /// Two at the left stick, two at the right one.
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.0, 0.5), (0.1, 0.5), (0.9, 0.5), (1.0, 0.5)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let wire = &mut self.wire;
        self.sent.show(&full(colors, LIGHTS), LIGHTS, |_, all| {
            let mut m = vec![0x5A, 0xD1, 0x08, 0x0C];
            m.extend(all.iter().flatten());
            send(wire, &m)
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
        light.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12], [99; 3]]).unwrap();
        let padded = |start: &[u8]| { let mut v = start.to_vec(); v.resize(64, 0); v };
        let name = [0x5D, 0x41, 0x53, 0x55, 0x53, 0x20, 0x54, 0x65, 0x63, 0x68, 0x2E, 0x49, 0x6E, 0x63, 0x2E];
        let colors = [0x5A, 0xD1, 8, 12, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        assert_eq!(t.lock().unwrap().sent(Way::Feature), [padded(&[0x5D, 0xB9]), padded(&name), padded(&colors)]);
        assert_eq!(light.spots().len(), 4);
        t.lock().unwrap().gone = true;
        assert!(light.show(&[]).is_err());
    }
}
