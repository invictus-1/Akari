//! The LED controller of SRGBmods that people build from a Raspberry Pi Pico.
//!
//! How it talks is from the OpenRGB project: SRGBmodsPicoController.cpp by CalcProgrammer1,
//! SPDX-License-Identifier: GPL-2.0-or-later. Its bigger sister, "LED Controller v1", first needs a
//! message that changes its settings, and nobody says whether it saves them, so it is left out.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};

const MODELS: &[Model] =
    &[Model { vendor: 0x16D0, product: 0x1123, interface: None, page: None, usage: None, name: "SRGBmods Pico LED controller", kind: 0 }];

pub const FAMILY: Family = Family { models: MODELS, open };

/// Lights in one message.
const ROOM: usize = 20;

struct Pico {
    wire: AnyWire,
    zones: Vec<Zone>,
}

fn open(wire: AnyWire, _: &Model, seen: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    // Other things people build have the same number.
    if !matches!(seen.name.as_str(), "SRGBmods Pico LED Controller" | "Pico LED Controller") {
        return Err("is something else with the same number".into());
    }
    let zones = (1..=2).map(|p| Zone { name: format!("Channel {p}"), count: 20, most: 512, group: 1 }).collect();
    Ok(Box::new(Pico { wire, zones }))
}

impl Light for Pico {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for c in 0..self.zones.len() {
            let all: Vec<Color> = rest.by_ref().take(self.zones[c].count).collect();
            // Also what stays as it is: after ten seconds of silence it shows its own colors again.
            if all.is_empty() {
                continue;
            }
            let parts = all.chunks(ROOM).count() as u8;
            for (i, part) in all.chunks(ROOM).enumerate() {
                let mut m = [0; 65];
                // The zero is the place of its reset, which is never asked for.
                m[1..5].copy_from_slice(&[i as u8 + 1, 0, parts, c as u8 + 1]);
                m[5..][..part.len() * 3].copy_from_slice(part.as_flattened());
                self.wire.write(&m)?;
            }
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
        let seen = Seen { name: "Pico LED Controller".into(), ..Default::default() };
        let mut l = open(wire, &MODELS[0], &seen, &[]).unwrap();
        l.zones().iter_mut().zip([0, 21]).for_each(|(z, n)| z.count = n);
        assert_eq!(l.spots().len(), 21);
        let mut picture = vec![[1, 2, 3]; 21];
        picture[20] = [7, 8, 9];
        l.show(&picture).unwrap();
        let mut first = vec![0, 1, 0, 2, 2];
        first.extend([1, 2, 3].repeat(20));
        let mut second = vec![0, 2, 0, 2, 2, 7, 8, 9];
        second.resize(65, 0);
        assert_eq!(t.lock().unwrap().sent(Way::Write), [first, second]);
        // The fullest channels, all in the same byte for the number of messages.
        l.zones().iter_mut().for_each(|z| z.count = z.most);
        l.show(&[[1; 3]; 1024]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 2 + 26 * 2);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 1024]).is_err());
    }

    #[test]
    fn something_else_is_left_alone() {
        let (_, wire) = twin(|_, _| vec![]);
        assert!(open(wire, &MODELS[0], &Seen { name: "My own keyboard".into(), ..Default::default() }, &[]).is_err());
    }
}
