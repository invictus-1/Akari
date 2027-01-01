//! Cryorig's cooler H7 Quad Lumi.
//!
//! How it talks is from the OpenRGB project: CryorigH7QuadLumiController.cpp by CalcProgrammer1,
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const MODELS: &[Model] =
    &[Model { vendor: 0x1E71, product: 0x1712, interface: None, page: None, usage: None, name: "Cryorig H7 Quad Lumi", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

/// Lights of the logo, and as many below.
const ON_PART: usize = 5;

struct Lumi {
    wire: AnyWire,
    sent: [Option<Vec<Color>>; 2],
    shown: u32,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Lumi { wire, sent: [None, None], shown: 0 }))
}

impl Light for Lumi {
    fn spots(&self) -> Vec<(f32, f32)> {
        (0..2 * ON_PART).map(|i| ((i % ON_PART) as f32 / (ON_PART - 1) as f32, (i / ON_PART) as f32)).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for part in 0..2 {
            let now: Vec<Color> = rest.by_ref().take(ON_PART).collect();
            if self.sent[part].as_ref() == Some(&now) && self.shown as usize % 64 != part {
                continue;
            }
            self.sent[part] = None;
            let mut m = [0; 65];
            // Mode 0, in which each light has its own color.
            m[..3].copy_from_slice(&[0x02, 0x4C, part as u8 + 1]);
            for (to, [r, g, b]) in m[5 + part * 15..].chunks_mut(3).zip(&now) {
                to.copy_from_slice(&[*g, *r, *b]);
            }
            self.wire.write(&m)?;
            self.sent[part] = Some(now);
        }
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
        assert_eq!(l.spots().len(), 10);
        let picture: Vec<Color> = (0..10).map(|i| [i, 50 + i, 100 + i]).collect();
        l.show(&picture).unwrap();
        l.show(&picture[..]).unwrap();
        let (mut a, mut b) = ([0u8; 65], [0u8; 65]);
        a[..3].copy_from_slice(&[2, 0x4C, 1]);
        b[..3].copy_from_slice(&[2, 0x4C, 2]);
        for i in 0..5u8 {
            a[5 + i as usize * 3..][..3].copy_from_slice(&[50 + i, i, 100 + i]);
            b[20 + i as usize * 3..][..3].copy_from_slice(&[55 + i, 5 + i, 105 + i]);
        }
        assert_eq!(t.lock().unwrap().sent(Way::Write), [a, b]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 10]).is_err());
    }
}
