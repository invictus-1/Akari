//! ASUS mouse mats ROG Balteus and headset stands ROG Throne.
//!
//! How they talk is from the OpenRGB project: AsusAuraMousematController.cpp by Adam Honse
//! (CalcProgrammer1) and AsusAuraHeadsetStandController.cpp by Mola19, SPDX-License-Identifier:
//! GPL-2.0-or-later. Its messages 0x51 (effects) and 0x50 (saves) are left out on purpose.

use super::changed::{Changed, full, row};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

pub const FAMILY: Family = Family { models: MODELS, open };

/// Lights in one message.
const ROOM: usize = 15;
/// `Model::kind`: how many lights, and the stand's last one is its logo.
const MAT: u16 = 15;
const STAND: u16 = 18;

const fn mat(name: &'static str, product: u16) -> Model {
    Model { vendor: 0x0B05, product, interface: None, page: Some(0xFF06), usage: Some(1), name, kind: MAT }
}

const fn stand(name: &'static str, product: u16) -> Model {
    Model { vendor: 0x0B05, product, interface: Some(0), page: None, usage: None, name, kind: STAND }
}

const MODELS: &[Model] = &[
    mat("ASUS ROG Balteus", 0x1891),
    mat("ASUS ROG Balteus Qi", 0x1890),
    stand("ASUS ROG Throne", 0x18D9),
    stand("ASUS ROG Throne QI", 0x18C5),
    stand("ASUS ROG Throne QI GUNDAM", 0x1994),
];

pub struct MatStand {
    wire: AnyWire,
    /// The number of its messages.
    id: u8,
    count: usize,
    sent: Changed,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let id = if model.kind == MAT { 0xEE } else { 0 };
    Ok(Box::new(MatStand { wire, id, count: model.kind as usize, sent: Changed::default() }))
}

impl Light for MatStand {
    fn spots(&self) -> Vec<(f32, f32)> {
        if self.count == MAT as usize {
            return row(self.count);
        }
        // The stand's foot, and the logo above it.
        let foot = row(self.count - 1).into_iter().map(|(x, _)| (x, 1.0));
        foot.chain([(0.5, 0.0)]).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let (wire, id) = (&mut self.wire, self.id);
        self.sent.show(&full(colors, self.count), ROOM, |at, part| {
            let mut m = [0; 65];
            m[..4].copy_from_slice(&[id, 0xC0, 0x81, (at / ROOM) as u8]);
            for (c, to) in part.iter().zip(m[5..].chunks_exact_mut(4)) {
                to[1..].copy_from_slice(c);
            }
            wire.write(&m)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn pictures_byte_by_byte() {
        for (model, id, n, messages) in [(&MODELS[0], 0xEE, 15, 1), (&MODELS[2], 0, 18, 2)] {
            let (t, wire) = twin(|_, _| vec![]);
            let mut light = open(wire, model, &Seen::default(), &[]).unwrap();
            assert_eq!(light.spots().len(), n);
            let mut c = vec![[0; 3]; n];
            (c[0], c[1], c[n - 1]) = ([1, 2, 3], [4, 5, 6], [7, 8, 9]);
            light.show(&c).unwrap();
            {
                let t = t.lock().unwrap();
                let sent = t.sent(Way::Write);
                assert_eq!(sent.len(), messages);
                assert_eq!(sent[0][..13], [id, 0xC0, 0x81, 0, 0, 0, 1, 2, 3, 0, 4, 5, 6]);
                let mut last = vec![0; 65];
                last[..4].copy_from_slice(&[id, 0xC0, 0x81, 1]);
                last[14..17].copy_from_slice(&[7, 8, 9]);
                match messages {
                    1 => assert_eq!(sent[0][61..], [0, 7, 8, 9][..]),
                    _ => assert_eq!(sent[1], last),
                }
            }
            light.show(&[]).unwrap();
            light.show(&[[5; 3]; 99]).unwrap();
            t.lock().unwrap().gone = true;
            assert!(light.show(&c).is_err());
        }
    }
}
