//! Razer Kraken headsets that talk differently from every other Razer device: 7.1 Chroma, 7.1 V2 and
//! Ultimate; the V3 and two of the Kitties; the V4 and Kitty V3 Pro.
//!
//! How they talk is from the OpenRGB project: RazerKrakenController.cpp and
//! RazerKrakenV4Controller.cpp by Adam Honse (CalcProgrammer1), RazerKrakenV3Controller.cpp by Greg
//! Sandstrom (superstrom), sizes from RazerDevices.cpp, SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! The first kind is written to directly, place by place in its working memory (40); reading and
//! writing its lasting memory isn't here.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use Way::*;

pub const FAMILY: Family = Family { models: MODELS, open };

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// One color for both sides. Where in the headset its mode lies.
    First(u16),
    Third,
    /// 80 when it comes through the air.
    Fourth(u8),
}

struct Look {
    way: Way,
    lights: &'static [(f32, f32)],
}

const ONE: &[(f32, f32)] = &[(0.5, 0.5)];
/// The ring of the V4; the Kitty has a light in its ears after that.
const RING: &[(f32, f32)] = &[(0.0, 1.0), (0.125, 1.0), (0.25, 1.0), (0.375, 1.0), (0.5, 1.0), (0.625, 1.0), (0.75, 1.0), (0.875, 1.0), (1.0, 1.0), (0.5, 0.0)];

const LOOKS: &[Look] = &[
    Look { way: First(0x1008), lights: ONE },
    Look { way: First(0x172D), lights: ONE },
    Look { way: Third, lights: ONE },
    // Ears, then logos.
    Look { way: Third, lights: &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] },
    // Left and right side, then ears.
    Look { way: Third, lights: &[(0.0, 1.0), (1.0, 1.0), (0.0, 0.0), (1.0, 0.0)] },
    Look { way: Fourth(0), lights: RING.split_at(9).0 },
    Look { way: Fourth(0x80), lights: RING.split_at(9).0 },
    Look { way: Fourth(0), lights: RING },
    Look { way: Fourth(0x80), lights: RING },
];

const fn on(product: u16, interface: i32, page: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x1532, product, interface: Some(interface), page: Some(page), usage: Some(1), name, kind }
}

const MODELS: &[Model] = &[
    on(0x0504, 3, 0x0C, 0, "Razer Kraken 7.1 Chroma"),
    on(0x0510, 3, 0x0C, 1, "Razer Kraken 7.1 V2"),
    on(0x0527, 3, 0x0C, 1, "Razer Kraken Ultimate"),
    on(0x0549, 3, 0x0C, 2, "Razer Kraken V3"),
    on(0x0537, 3, 0x0C, 2, "Razer Kraken V3 X"),
    on(0x0533, 3, 0x0C, 2, "Razer Kraken V3 HyperSense"),
    on(0x0554, 3, 0x0C, 3, "Razer Kraken Kitty V2 Pro"),
    on(0x0560, 3, 0x0C, 4, "Razer Kraken Kitty Black Edition V2"),
    on(0x056B, 5, 0xFF14, 5, "Razer Kraken V4 (Wired)"),
    on(0x056C, 5, 0xFF14, 6, "Razer Kraken V4 (Wireless)"),
    on(0x0587, 5, 0xFF14, 7, "Razer Kraken Kitty V3 Pro (Wired)"),
    on(0x0588, 5, 0xFF14, 8, "Razer Kraken Kitty V3 Pro (Wireless)"),
];

struct Kraken<W> {
    wire: W,
    look: &'static Look,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let look = LOOKS.get(model.kind as usize).ok_or("a headset we don't know")?;
    let mut k = Kraken { wire, look };
    if look.way == Third {
        // Live colors, at full brightness.
        k.say::<15>(&[0x40, 1, 0, 0x0F, 8], &[])?;
        k.say::<15>(&[0x40, 2, 0, 0, 255], &[])?;
    }
    Ok(Box::new(k))
}

impl<W: Wire + Send> Light for Kraken<W> {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.look.lights.to_vec()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let n = self.look.lights.len();
        let mut c = colors.to_vec();
        c.resize(n, [0; 3]);
        match self.look.way {
            First(mode) => {
                let [high, low] = mode.to_be_bytes();
                self.say::<37>(&[0x04, 0x40, 3, 0x11, 0x89], &c)?;
                // On, and steady.
                self.say::<37>(&[0x04, 0x40, 1, high, low, 1], &[])
            }
            Third => self.say::<15>(&[0x40, 3, 0], &c),
            Fourth(air) => {
                let size = 5 + 3 * n as u8;
                self.say::<64>(&[2, 0, 0x60, 0, 0, 0, size, 0x0F, 0x03, air, 0, 0, 0, 0, n as u8 - 1], &c)
            }
        }
    }
}

impl<W: Wire> Kraken<W> {
    fn say<const SIZE: usize>(&mut self, head: &[u8], colors: &[Color]) -> Result<(), String> {
        let mut m = [0; SIZE];
        m[..head.len()].copy_from_slice(head);
        m[head.len()..head.len() + 3 * colors.len()].copy_from_slice(colors.as_flattened());
        self.wire.write(&m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way as Sent, twin};

    fn start(product: u16) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]).unwrap())
    }

    fn full(m: &[u8], size: usize) -> Vec<u8> {
        let mut m = m.to_vec();
        m.resize(size, 0);
        m
    }

    #[test]
    fn the_first_kind() {
        for (product, high, low) in [(0x0504, 0x10, 0x08), (0x0510, 0x17, 0x2D), (0x0527, 0x17, 0x2D)] {
            let (t, mut k) = start(product);
            assert!(t.lock().unwrap().log.is_empty());
            k.show(&[[1, 2, 3], [4; 3]]).unwrap();
            let want = [full(&[4, 0x40, 3, 0x11, 0x89, 1, 2, 3], 37), full(&[4, 0x40, 1, high, low, 1], 37)];
            assert_eq!(t.lock().unwrap().sent(Sent::Write), want);
        }
    }

    #[test]
    fn the_third_kind() {
        let (t, mut k) = start(0x0554);
        assert_eq!(k.spots().len(), 4);
        k.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]).unwrap();
        let want = [
            full(&[0x40, 1, 0, 0x0F, 8], 15),
            full(&[0x40, 2, 0, 0, 0xFF], 15),
            vec![0x40, 3, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        ];
        assert_eq!(t.lock().unwrap().sent(Sent::Write), want);
        let (t, mut k) = start(0x0549);
        k.show(&[[1, 2, 3]; 4]).unwrap();
        assert_eq!(t.lock().unwrap().sent(Sent::Write)[2], full(&[0x40, 3, 0, 1, 2, 3], 15));
    }

    #[test]
    fn the_fourth_kind() {
        // Nine lights: 5 + 27 = 20 in hex.
        let (t, mut k) = start(0x056B);
        k.show(&[[1, 2, 3]]).unwrap();
        let head = [2, 0, 0x60, 0, 0, 0, 0x20, 0x0F, 3, 0, 0, 0, 0, 0, 8, 1, 2, 3];
        assert_eq!(t.lock().unwrap().sent(Sent::Write), [full(&head, 64)]);
        // Ten lights, through the air.
        let (t, mut k) = start(0x0588);
        k.show(&[[0xFF; 3]; 99]).unwrap();
        let t = t.lock().unwrap();
        let m = t.sent(Sent::Write)[0];
        assert_eq!((m.len(), m[6], m[9], m[14], m[44], m[45]), (64, 0x23, 0x80, 9, 0xFF, 0));
    }

    #[test]
    fn a_pulled_plug_is_an_error() {
        for m in MODELS {
            let (t, mut k) = start(m.product);
            t.lock().unwrap().gone = true;
            assert!(k.show(&[[1; 3]]).is_err());
        }
    }
}
