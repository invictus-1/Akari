//! NZXT Kraken X42, X52, X62, X72 and M22: the logo and the ring of eight lights.
//!
//! How they talk is from the OpenRGB project: NZXTKrakenController.cpp by inlart,
//! SPDX-License-Identifier: GPL-2.0-or-later. Pump and fan are never touched.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const fn kraken(product: u16, name: &'static str) -> Model {
    Model { vendor: 0x1E71, product, interface: None, page: None, usage: None, name, kind: 0 }
}

const MODELS: &[Model] = &[kraken(0x170E, "NZXT Kraken X2"), kraken(0x1715, "NZXT Kraken M2")];

pub const FAMILY: Family = Family { models: MODELS, open };

/// The logo and the ring.
const LIGHTS: usize = 9;

struct Kraken {
    wire: AnyWire,
    sent: Option<[Color; LIGHTS]>,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Kraken { wire, sent: None }))
}

impl Light for Kraken {
    /// The logo in the middle, the ring around it, from the top in the direction of a clock.
    fn spots(&self) -> Vec<(f32, f32)> {
        let ring = (0..LIGHTS - 1).map(|i| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / (LIGHTS - 1) as f32).sin_cos();
            ((0.5 + s / 2.0).clamp(0.0, 1.0), (0.5 - c / 2.0).clamp(0.0, 1.0))
        });
        std::iter::once((0.5, 0.5)).chain(ring).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let all: [Color; LIGHTS] = std::array::from_fn(|i| colors.get(i).copied().unwrap_or_default());
        if self.sent == Some(all) {
            return Ok(());
        }
        self.sent = None;
        let mut m = [0; 64];
        // Channel 0 is logo and ring together, mode 0 steady colors, speed 2 the usual one.
        m[..5].copy_from_slice(&[0x02, 0x4C, 0, 0, 2]);
        m[5..5 + LIGHTS * 3].copy_from_slice(all.as_flattened());
        // The logo has red and green the other way round.
        m.swap(5, 6);
        self.wire.write(&m)?;
        self.sent = Some(all);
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
        assert_eq!(l.spots().len(), 9);
        l.show(&(1..=9).map(|i| [i, 10 + i, 20 + i]).collect::<Vec<_>>()).unwrap();
        let mut want = vec![0x02, 0x4C, 0, 0, 2, 11, 1, 21];
        (2..=9u8).for_each(|i| want.extend([i, 10 + i, 20 + i]));
        want.resize(64, 0);
        assert_eq!(t.lock().unwrap().sent(Way::Write), [&want[..]]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[]).is_err());
    }
}
