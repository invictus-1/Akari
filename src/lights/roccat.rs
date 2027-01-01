//! Roccat mice, the Horde Aimo keyboard and the Elo 7.1 headset.
//!
//! How they talk is from the OpenRGB project: RoccatBurstController.cpp and
//! RoccatHordeAimoController.cpp by Morgan Guimard (morg), RoccatKoneProController.cpp by Garrett
//! Denham (GardenOfWyers), RoccatKoneProAirController.cpp by Plunti, RoccatKoneAimoController.cpp by
//! Thibaud M (enlight3d), RoccatKoneXTDController.cpp by Julian, RoccatEloController.cpp by Flora
//! Aubry, SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! Only live colors: the mice keep everything that goes into a profile (report 06, and 50 for the
//! Kone Pro Air), so that isn't here.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use Way::*;

pub const FAMILY: Family = Family { models: MODELS, open };

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Burst,
    Aimo,
    ProAir,
    Xtd,
    Horde,
    Elo,
}

struct Look {
    way: Way,
    lights: &'static [(f32, f32)],
}

const LOOKS: &[Look] = &[
    Look { way: Burst, lights: &[(0.5, 0.0)] },
    // Wheel, logo.
    Look { way: Burst, lights: &[(0.5, 0.0), (0.5, 1.0)] },
    // Left and right button.
    Look { way: Burst, lights: &[(0.0, 0.0), (1.0, 0.0)] },
    // Wheel, strip on the left, strip on the right, two at the back.
    Look {
        way: Aimo,
        lights: &[
            (0.5, 0.0), (0.0, 0.2), (0.0, 0.4), (0.0, 0.6), (0.0, 0.8), (1.0, 0.2), (1.0, 0.4), (1.0, 0.6), (1.0, 0.8),
            (0.25, 1.0), (0.75, 1.0),
        ],
    },
    Look { way: ProAir, lights: &[(0.0, 0.0), (1.0, 0.0)] },
    Look { way: Xtd, lights: &[(0.0, 0.5), (0.33, 0.5), (0.67, 0.5), (1.0, 0.5)] },
    Look { way: Horde, lights: &[(0.0, 0.5), (0.2, 0.5), (0.4, 0.5), (0.6, 0.5), (0.8, 0.5), (1.0, 0.5)] },
    Look { way: Elo, lights: &[(0.5, 0.5)] },
];

const fn on(product: u16, interface: i32, page: u16, usage: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x1E7D, product, interface: Some(interface), page: Some(page), usage: Some(usage), name, kind }
}

const MODELS: &[Model] = &[
    on(0x2DE6, 3, 0xFF01, 1, 0, "Roccat Burst Core"),
    on(0x2DE1, 3, 0xFF01, 1, 1, "Roccat Burst Pro"),
    on(0x2C88, 3, 0xFF01, 1, 2, "Roccat Kone Pro"),
    on(0x2E27, 0, 0x0B, 0, 3, "Roccat Kone Aimo"),
    on(0x2E2C, 0, 0x0B, 0, 3, "Roccat Kone Aimo 16K"),
    on(0x2C8E, 2, 0xFF00, 1, 4, "Roccat Kone Pro Air"),
    on(0x2C92, 1, 0xFF13, 1, 4, "Roccat Kone Pro Air (Wired)"),
    on(0x2E22, 0, 0x0B, 0, 5, "Roccat Kone XTD"),
    on(0x303E, 1, 0x0B, 0, 6, "Roccat Horde Aimo"),
    on(0x3A34, 3, 0x0C, 1, 7, "Roccat Elo 7.1"),
];

struct Roccat<W> {
    wire: W,
    look: &'static Look,
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let look = LOOKS.get(model.kind as usize).ok_or("a device we don't know")?;
    match look.way {
        Burst => wire.set_feature(&in_charge(true))?,
        Aimo => {
            // The maker's program reads something first; nothing depends on it.
            let _ = wire.get_feature(0, 3);
            wire.set_feature(&in_charge(true))?
        }
        Horde => wire.set_feature(&[0x13, 8, 1, 0, 0, 0, 0, 0])?,
        Elo => {
            for m in [[0xFF, 1, 0, 0], [0xFF, 2, 0, 0], [0xFF, 3, 0, 1], [0xFF, 4, 0, 0], [0xFF, 1, 0, 0]] {
                wire.write(&filled::<16>(&m, &[]))?;
            }
        }
        ProAir | Xtd => {}
    }
    Ok(Box::new(Roccat { wire, look }))
}

/// Whether a program sets the colors or the mouse itself.
fn in_charge(program: bool) -> [u8; 6] {
    [0x0E, 6, 1, program as u8, 0, 0xFF]
}

fn filled<const SIZE: usize>(head: &[u8], colors: &[Color]) -> [u8; SIZE] {
    let mut m = [0; SIZE];
    m[..head.len()].copy_from_slice(head);
    m[head.len()..head.len() + 3 * colors.len()].copy_from_slice(colors.as_flattened());
    m
}

impl<W: Wire + Send> Light for Roccat<W> {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.look.lights.to_vec()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut c = colors.to_vec();
        c.resize(self.look.lights.len(), [0; 3]);
        let wire = &mut self.wire;
        match self.look.way {
            Burst => wire.set_feature(&filled::<11>(&[0x0D, 0x0B], &c)),
            Aimo => {
                let mut m = filled::<46>(&[0x0D, 0x2E], &[]);
                for (to, c) in m[2..].chunks_exact_mut(4).zip(&c) {
                    to[..3].copy_from_slice(c);
                }
                wire.set_feature(&m)?;
                let _ = wire.get_feature(0x0D, 3);
                Ok(())
            }
            // 10: live, 09: single colors, then three times full brightness and the speed.
            ProAir => wire.write(&filled::<16>(&[0, 0x10, 0x10, 0x0B, 0, 9, 100, 100, 100, 0x0B], &c)),
            Xtd => wire.set_feature(&filled::<16>(&[0x10, 0x10, 2, 1], &c)),
            Horde => {
                let mut m = filled::<24>(&[0x18, 24, 0xFF, 0xFF], &c);
                let sum: u16 = m.iter().map(|b| *b as u16).sum();
                m[22..].copy_from_slice(&sum.to_le_bytes());
                wire.set_feature(&m)
            }
            Elo => wire.write(&filled::<16>(&[0xFF, 4, 0, 0], &c)),
        }
    }

    fn release(&mut self) -> Result<(), String> {
        match self.look.way {
            Burst => self.wire.set_feature(&in_charge(false)),
            Xtd => self.wire.set_feature(&filled::<16>(&[0x10, 0x10, 0, 0xFF], &[])),
            _ => Ok(()),
        }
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

    /// Everything from opening to giving it back, with 1 2 3, 4 5 6 and so on shown.
    fn all(product: u16, way: Sent) -> Vec<Vec<u8>> {
        let (t, mut l) = start(product);
        let colors: Vec<Color> = (0..l.spots().len() as u8).map(|i| [3 * i + 1, 3 * i + 2, 3 * i + 3]).collect();
        l.show(&colors).unwrap();
        l.release().unwrap();
        let t = t.lock().unwrap();
        assert!(t.log.iter().all(|(w, _)| *w == way));
        t.log.iter().map(|(_, m)| m.clone()).collect()
    }

    #[test]
    fn mice() {
        let (mine, yours) = (vec![0x0E, 6, 1, 1, 0, 0xFF], vec![0x0E, 6, 1, 0, 0, 0xFF]);
        assert_eq!(all(0x2DE6, Sent::Feature), [mine.clone(), vec![0x0D, 0x0B, 1, 2, 3, 0, 0, 0, 0, 0, 0], yours.clone()]);
        for product in [0x2DE1, 0x2C88] {
            assert_eq!(all(product, Sent::Feature), [mine.clone(), vec![0x0D, 0x0B, 1, 2, 3, 4, 5, 6, 0, 0, 0], yours.clone()]);
        }
        let aimo = all(0x2E27, Sent::Feature);
        assert_eq!((aimo.len(), aimo[1].len()), (2, 46));
        assert_eq!(aimo[0], mine);
        assert_eq!(aimo[1][..10], [0x0D, 0x2E, 1, 2, 3, 0, 4, 5, 6, 0]);
        // The eleventh light: 2 + 10 * 4.
        assert_eq!(aimo[1][42..], [31, 32, 33, 0]);
        assert_eq!(all(0x2C8E, Sent::Write), [[0, 0x10, 0x10, 0x0B, 0, 9, 100, 100, 100, 11, 1, 2, 3, 4, 5, 6]]);
        let xtd = [[0x10, 0x10, 2, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], [0x10, 0x10, 0, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]];
        assert_eq!(all(0x2E22, Sent::Feature), xtd);
    }

    #[test]
    fn keyboard_and_headset() {
        // 18 + 24 + 2 * 255 = 558, and 1 to 18 make 171: 729 = 02D9.
        let horde = all(0x303E, Sent::Feature);
        assert_eq!(horde[0], [0x13, 8, 1, 0, 0, 0, 0, 0]);
        let want = [0x18, 24, 0xFF, 0xFF, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 0xD9, 2];
        assert_eq!(horde[1..], [want.to_vec()]);
        let elo = all(0x3A34, Sent::Write);
        assert!(elo.iter().all(|m| m.len() == 16));
        let heads: Vec<&[u8]> = elo.iter().map(|m| &m[..7]).collect();
        let want: [[u8; 7]; 6] = [
            [0xFF, 1, 0, 0, 0, 0, 0],
            [0xFF, 2, 0, 0, 0, 0, 0],
            [0xFF, 3, 0, 1, 0, 0, 0],
            [0xFF, 4, 0, 0, 0, 0, 0],
            [0xFF, 1, 0, 0, 0, 0, 0],
            [0xFF, 4, 0, 0, 1, 2, 3],
        ];
        assert_eq!(heads, want);
    }

    #[test]
    fn profiles_stay_alone_and_errors_are_told() {
        for m in MODELS {
            let (t, mut l) = start(m.product);
            l.show(&[[0xFF; 3]; 99]).unwrap();
            l.release().unwrap();
            for (_, r) in &t.lock().unwrap().log {
                assert!(r[0] != 6 && r[..3] != [0, 0x10, 0x50], "{}", m.name);
            }
            t.lock().unwrap().gone = true;
            assert!(l.show(&[[1; 3]]).is_err());
        }
    }
}
