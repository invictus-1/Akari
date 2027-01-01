//! The pump head of Lian Li's coolers Galahad II Trinity and Trinity Performance: two rings of light.
//!
//! How it talks is from the OpenRGB project: LianLiGAIITrinityController.cpp by Michael Losert,
//! SPDX-License-Identifier: GPL-2.0-or-later. Only its message for the rings is here, none for the
//! pump or the fans.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const fn cooler(product: u16, name: &'static str) -> Model {
    Model { vendor: 0x0416, product, interface: Some(2), page: None, usage: None, name, kind: 0 }
}

const MODELS: &[Model] = &[cooler(0x7373, "Lian Li Galahad II Trinity"), cooler(0x7371, "Lian Li Galahad II Trinity Performance")];

pub const FAMILY: Family = Family { models: MODELS, open };

struct Trinity {
    wire: AnyWire,
    sent: Option<[Color; 2]>,
    shown: u32,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Trinity { wire, sent: None, shown: 0 }))
}

impl Light for Trinity {
    /// The inner ring and the outer one.
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.5, 0.5), (0.5, 0.0)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let now = [0, 1].map(|i| colors.get(i).copied().unwrap_or_default());
        self.shown = self.shown.wrapping_add(1);
        if self.sent == Some(now) && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent = None;
        let mut m = [0; 64];
        // Both rings, one color each, full brightness.
        m[..9].copy_from_slice(&[0x01, 0x83, 0, 0, 0, 0x13, 0x02, 0x03, 0x04]);
        m[10..16].copy_from_slice(now.as_flattened());
        self.wire.write(&m)?;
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
        assert_eq!(l.spots().len(), 2);
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        let mut m = vec![1, 0x83, 0, 0, 0, 0x13, 2, 3, 4, 0, 1, 2, 3, 4, 5, 6];
        m.resize(64, 0);
        assert_eq!(t.lock().unwrap().sent(Way::Write), [m]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 2]).is_err());
    }
}
