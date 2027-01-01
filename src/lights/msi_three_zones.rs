//! Older MSI laptops whose SteelSeries keyboard has three zones.
//!
//! How they talk is from the OpenRGB project: MSI3ZoneController.cpp by Dr_No (CalcProgrammer1),
//! after the work of bparker06, SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const MODELS: &[Model] = &[Model { vendor: 0x1770, product: 0xFF00, interface: None, page: None, usage: None, name: "MSI laptop keyboard with three zones", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

struct MsiThreeZones(AnyWire);

fn open(wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(MsiThreeZones(wire)))
}

impl Light for MsiThreeZones {
    /// The keyboard from left to right, then the lights around it.
    fn spots(&self) -> Vec<(f32, f32)> {
        vec![(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (0.5, 1.0)]
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        // Parts 4 to 7 are all around the keyboard and share one color.
        for part in 1..=7u8 {
            let [r, g, b] = colors.get(part.min(4) as usize - 1).copied().unwrap_or_default();
            self.0.set_feature(&[1, 2, 64, part, r, g, b, 236])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn four_colors_go_to_seven_parts() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 4);
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]).unwrap();
        let want = [
            [1, 2, 64, 1, 1, 2, 3, 236],
            [1, 2, 64, 2, 4, 5, 6, 236],
            [1, 2, 64, 3, 7, 8, 9, 236],
            [1, 2, 64, 4, 10, 11, 12, 236],
            [1, 2, 64, 5, 10, 11, 12, 236],
            [1, 2, 64, 6, 10, 11, 12, 236],
            [1, 2, 64, 7, 10, 11, 12, 236],
        ];
        assert_eq!(t.lock().unwrap().sent(Way::Feature), want);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[1; 3]; 4]).is_err());
    }
}
