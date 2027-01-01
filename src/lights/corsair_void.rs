//! Corsair Void Pro headsets, with a cable or wireless.
//!
//! How they talk is from the OpenRGB project: CorsairVoidController.cpp by Derek Ross,
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::{Duration, Instant};

pub const FAMILY: Family = Family { models: MODELS, open };

const fn model(product: u16, name: &'static str) -> Model {
    Model { vendor: 0x1B1C, product, interface: None, page: Some(0xFFC5), usage: Some(1), name, kind: 0 }
}

const MODELS: &[Model] = &[
    model(0x0A14, "Corsair Void Pro Wireless"),
    model(0x0A1A, "Corsair Void Pro Wireless"),
    model(0x0A17, "Corsair Void Pro USB"),
    model(0x0A1D, "Corsair Void Pro USB"),
];

/// Who has the lights: 0 the headset, 1 we.
const WHO: u8 = 0xC8;
const REGISTERS: u8 = 0xCB;
/// Where red, green and blue of the left and the right ear go.
const PLACES: [u8; 6] = [0x1C, 0x16, 0x17, 0x1D, 0x18, 0x19];
/// A headset that was off and on again has its own lights back.
const REMIND: Duration = Duration::from_secs(1);

struct Void {
    wire: AnyWire,
    asked: Option<Instant>,
    sent: Option<[Color; 2]>,
}

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Void { wire, asked: None, sent: None }))
}

impl Light for Void {
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.0, 0.5), (1.0, 0.5)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let both = [0, 1].map(|i| colors.get(i).copied().unwrap_or_default());
        if self.asked.is_none_or(|t| t.elapsed() >= REMIND) {
            self.wire.write(&[WHO, 1, 0])?;
            (self.asked, self.sent) = (Some(Instant::now()), None);
        }
        if self.sent == Some(both) {
            return Ok(());
        }
        let mut m = [0; 20];
        (m[0], m[1]) = (REGISTERS, PLACES.len() as u8);
        for (pair, (place, v)) in m[2..].chunks_mut(2).zip(PLACES.iter().zip(both.iter().flatten())) {
            pair.copy_from_slice(&[*place, *v]);
        }
        self.wire.write(&m)?;
        self.sent = Some(both);
        Ok(())
    }

    /// Only then the light for a muted microphone works again.
    fn release(&mut self) -> Result<(), String> {
        if self.asked.take().is_some() {
            self.wire.write(&[WHO, 0, 0])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Way, twin};

    #[test]
    fn both_ears_get_their_color_and_the_headset_its_lights_back() {
        let (t, wire) = twin(|_, _| vec![vec![0xFF; 64]]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        // Nobody has asked for a color yet: nothing to give back either.
        l.release().unwrap();
        assert!(t.lock().unwrap().log.is_empty());
        assert_eq!(l.spots().len(), 2);
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        l.show(&[[9, 2, 3]]).unwrap();
        l.release().unwrap();
        let picture = |v: [u8; 6]| {
            let mut m = vec![0xCB, 6, 0x1C, v[0], 0x16, v[1], 0x17, v[2], 0x1D, v[3], 0x18, v[4], 0x19, v[5]];
            m.resize(20, 0);
            m
        };
        let want = [vec![0xC8, 1, 0], picture([1, 2, 3, 4, 5, 6]), picture([9, 2, 3, 0, 0, 0]), vec![0xC8, 0, 0]];
        assert_eq!(t.lock().unwrap().sent(Way::Write), want);
    }

    #[test]
    fn a_pulled_plug_is_an_error() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[2], &Seen::default(), &[]).unwrap();
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[1; 3]; 2]).is_err());
        t.lock().unwrap().gone = false;
        l.show(&[[1; 3]; 2]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 2);
    }
}
