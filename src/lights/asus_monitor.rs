//! ASUS ROG monitors with three lights at their back (Strix XG27AQ to XG32VQ, PG32UQ). The newer ones
//! are in `asus_aura_usb`.
//!
//! How they talk is from the OpenRGB project: AsusAuraMonitorController.cpp and
//! RGBController_AsusAuraMonitor.cpp by Mola19, SPDX-License-Identifier: GPL-2.0-or-later. Each
//! message sets one number of ASUS' light chip; the last one, 1 at place 0xA0, shows the colors. The
//! chip would save them by another value there, which is never sent.

use super::changed::{Changed, full, row};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

pub const FAMILY: Family = Family { models: MODELS, open };

const LIGHTS: usize = 3;
/// `Model::kind`: where its colors begin, and whether it has to be told first that they come.
const LATER: u16 = 16;
const TOLD: u16 = 0x100;

const fn m(name: &'static str, product: u16, kind: u16) -> Model {
    Model { vendor: 0x0B05, product, interface: None, page: Some(0xFFA0), usage: Some(1), name, kind }
}

const MODELS: &[Model] = &[
    m("ASUS ROG Strix XG27AQ", 0x198C, LATER),
    m("ASUS ROG Strix XG27AQM", 0x19BB, LATER),
    m("ASUS ROG Strix XG279Q", 0x1919, 0),
    m("ASUS ROG Strix XG27W", 0x1933, LATER),
    m("ASUS ROG Strix XG32VC", 0x1968, LATER | TOLD),
    m("ASUS ROG PG32UQ", 0x19B9, LATER | TOLD),
    m("ASUS ROG Strix XG32VQ", 0x186E, LATER | TOLD),
];

pub struct AsusMonitor {
    wire: AnyWire,
    kind: u16,
    sent: Changed,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(AsusMonitor { wire, kind: model.kind, sent: Changed::default() }))
}

impl Light for AsusMonitor {
    fn spots(&self) -> Vec<(f32, f32)> {
        row(LIGHTS)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let (wire, kind) = (&mut self.wire, self.kind);
        self.sent.show(&full(colors, LIGHTS), LIGHTS, |_, all| {
            let mut set = |place: u8, value: u8| wire.set_feature(&[3, 2, 0xA1, 0x80, place, value, 0, 0]);
            if kind & TOLD != 0 {
                set(0x20, 0)?;
                set(0x30, 0)?;
            }
            // Red, blue, green: that is the order of the chip.
            for (place, value) in (kind as u8..).zip(all.iter().flat_map(|[r, g, b]| [*r, *b, *g])) {
                set(place, value)?;
            }
            set(0xA0, 1)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn a_picture_byte_by_byte() {
        for (product, start, first) in [(0x1919, 0, vec![]), (0x198C, 16, vec![]), (0x19B9, 16, vec![(0x20, 0), (0x30, 0)])] {
            let (t, wire) = twin(|_, _| vec![]);
            let model = MODELS.iter().find(|m| m.product == product).unwrap();
            let mut light = open(wire, model, &Seen::default(), &[]).unwrap();
            assert_eq!(light.spots(), [(0.0, 0.5), (0.5, 0.5), (1.0, 0.5)]);
            light.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
            let mut want: Vec<(u8, u8)> = first;
            want.extend([1, 3, 2, 4, 6, 5, 7, 9, 8].iter().enumerate().map(|(i, v)| (start + i as u8, *v)));
            want.push((0xA0, 1));
            let want: Vec<Vec<u8>> = want.iter().map(|(p, v)| vec![3, 2, 0xA1, 0x80, *p, *v, 0, 0]).collect();
            assert_eq!(t.lock().unwrap().sent(Way::Feature), want);
            light.show(&[]).unwrap();
            t.lock().unwrap().gone = true;
            assert!(light.show(&[[9; 3]; 30]).is_err());
        }
    }
}
