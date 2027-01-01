//! HyperX keyboards: Alloy Origins, Origins Core, 60 and 65, Origins 2 65, Alloy Elite, Elite 2 and
//! FPS, of Kingston's time and of HP's.
//!
//! How they talk is from the OpenRGB project: HyperXAlloyOriginsController.cpp,
//! HyperXAlloyFPSController.cpp and HyperXAlloyEliteController.cpp by Adam Honse (CalcProgrammer1),
//! HyperXAlloyElite2Controller.cpp by KundaPanda (vojdo), HyperXAlloyOrigins60and65Controller.cpp by
//! Derek Huber, HyperXAlloyOriginsCoreController.cpp by Volodymyr Nazarchuk (Vavooon), Mike White
//! (kamaaina) and carlos jordao, HyperXOrigins2_65Controller.cpp by Ricardo Amorim,
//! SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! All of them get live colors only. The older two also know messages for profiles, which they keep;
//! those aren't here.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;
use Way::*;

pub const FAMILY: Family = Family { models: MODELS, open };

/// No light here.
const X: u8 = 0xFF;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// Blocks of 16 colors, as many as said, behind a message that announces them. `tells`: whether
    /// that one also says how many.
    Blocks { blocks: u8, tells: bool, holes: &'static [u8] },
    /// Green, red and blue of twelve lights at a time, cut into pieces.
    Pieces,
    /// A message for each of red, green and blue, and this long a pause between them. `more`: another
    /// one for the lights that aren't keys.
    Channels { pause: u64, more: bool },
    /// Blocks of 20 colors with a number.
    Numbered,
}

struct Board {
    way: Way,
    /// How many lights it counts, those without a key too.
    lights: usize,
    /// The number of the light at each place, row by row.
    rows: &'static [&'static [u8]],
}

const BOARDS: &[Board] = &[
    Board { way: Blocks { blocks: 9, tells: true, holes: &ORIGINS_HOLES }, lights: 107, rows: ORIGINS },
    Board { way: Blocks { blocks: 9, tells: false, holes: &ELITE_2_HOLES }, lights: 128, rows: ELITE_2 },
    Board { way: Blocks { blocks: 5, tells: true, holes: &[] }, lights: 71, rows: ORIGINS_60 },
    Board { way: Blocks { blocks: 5, tells: true, holes: &[] }, lights: 77, rows: ORIGINS_65 },
    Board { way: Pieces, lights: 94, rows: CORE },
    Board { way: Channels { pause: 10, more: false }, lights: 106, rows: FPS },
    Board { way: Channels { pause: 5, more: true }, lights: 128, rows: ELITE },
    Board { way: Numbered, lights: 74, rows: ORIGINS_2_65 },
];

const KINGSTON: u16 = 0x0951;
const HP: u16 = 0x03F0;

const fn on(vendor: u16, product: u16, interface: i32, page: Option<u16>, kind: u16, name: &'static str) -> Model {
    Model { vendor, product, interface: Some(interface), page, usage: None, name, kind }
}

/// Windows and Linux reach these by different interfaces.
const fn by_system(vendor: u16, product: u16, page: Option<u16>, kind: u16, name: &'static str) -> Model {
    if cfg!(windows) { on(vendor, product, 3, page, kind, name) } else { on(vendor, product, 0, None, kind, name) }
}

const MODELS: &[Model] = &[
    by_system(KINGSTON, 0x16E5, None, 0, "HyperX Alloy Origins"),
    by_system(HP, 0x0591, Some(0xFF90), 0, "HyperX Alloy Origins (HP)"),
    by_system(KINGSTON, 0x1711, Some(0xFF90), 1, "HyperX Alloy Elite 2"),
    by_system(HP, 0x058F, Some(0xFF90), 1, "HyperX Alloy Elite 2 (HP)"),
    by_system(KINGSTON, 0x1734, None, 2, "HyperX Alloy Origins 60"),
    by_system(HP, 0x0C8E, None, 2, "HyperX Alloy Origins 60 (HP)"),
    by_system(HP, 0x038F, None, 3, "HyperX Alloy Origins 65 (HP)"),
    on(KINGSTON, 0x16E6, 2, None, 4, "HyperX Alloy Origins Core"),
    on(HP, 0x098F, 2, None, 4, "HyperX Alloy Origins Core (HP)"),
    on(KINGSTON, 0x16DC, 2, Some(0xFF01), 5, "HyperX Alloy FPS RGB"),
    on(KINGSTON, 0x16BE, 2, Some(0xFF01), 6, "HyperX Alloy Elite RGB"),
    on(HP, 0x0CC2, 3, None, 7, "HyperX Origins 2 65 (HP)"),
];

struct Keyboard<W> {
    wire: W,
    board: &'static Board,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let board = BOARDS.get(model.kind as usize).ok_or("a keyboard we don't know")?;
    Ok(Box::new(Keyboard { wire, board }))
}

impl<W: Wire + Send> Light for Keyboard<W> {
    fn spots(&self) -> Vec<(f32, f32)> {
        let rows = self.board.rows;
        let part = |i: usize, n: usize| i as f32 / (n - 1) as f32;
        let spot = |(y, row): (usize, &&'static [u8])| {
            let n = row.len();
            row.iter().enumerate().filter(|(_, l)| **l != X).map(|(x, _)| (part(x, n), y)).collect::<Vec<_>>()
        };
        rows.iter().enumerate().flat_map(spot).map(|(x, y)| (x, part(y, rows.len()))).collect()
    }

    fn again(&self) -> Duration {
        // The Elite 2 is the patient one.
        Duration::from_millis(if matches!(self.board.way, Blocks { tells: false, .. }) { 1000 } else { 50 })
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        // In the order the keyboard counts.
        let mut lights = vec![[0; 3]; self.board.lights];
        for (light, c) in self.board.rows.iter().flat_map(|r| r.iter()).filter(|l| **l != X).zip(colors) {
            lights[*light as usize] = *c;
        }
        match self.board.way {
            Blocks { blocks, tells, holes } => self.blocks(&lights, blocks, tells, holes),
            Pieces => self.pieces(&lights),
            Channels { pause, more } => self.channels(&lights, Duration::from_millis(pause), more),
            Numbered => self.numbered(&lights),
        }
    }
}

impl<W: Wire> Keyboard<W> {
    fn blocks(&mut self, lights: &[Color], blocks: u8, tells: bool, holes: &[u8]) -> Result<(), String> {
        let mut all = lights.to_vec();
        for h in holes {
            all.insert(*h as usize, [0; 3]);
        }
        let mut m = [0; 65];
        m[1..3].copy_from_slice(&[0x04, 0xF2]);
        if tells {
            m[9] = blocks;
        }
        self.wire.set_feature(&m)?;
        let mut parts = all.chunks(16);
        for _ in 0..blocks {
            let mut m = [0; 65];
            // All of them are expected, also without anything in them.
            for (to, [r, g, b]) in m[1..].chunks_exact_mut(4).zip(parts.next().unwrap_or(&[[0; 3]])) {
                to.copy_from_slice(&[0x81, *r, *g, *b]);
            }
            self.wire.set_feature(&m)?;
        }
        Ok(())
    }

    fn pieces(&mut self, lights: &[Color]) -> Result<(), String> {
        let mut all = [0; 380];
        for (i, [r, g, b]) in lights.iter().enumerate() {
            let at = i / 12 * 48 + i / 6 % 2 * 8 + i % 6;
            (all[at], all[at + 16], all[at + 32]) = (*g, *r, *b);
        }
        for (i, part) in all.chunks(60).enumerate() {
            let mut m = vec![0, 0xA2, i as u8, 0, part.len() as u8];
            m.extend(part);
            self.wire.write(&m)?;
        }
        Ok(())
    }

    fn channels(&mut self, lights: &[Color], pause: Duration, more: bool) -> Result<(), String> {
        let head = |channel| {
            let mut m = [0; 264];
            m[..4].copy_from_slice(&[0x07, 0x16, channel, 0xA0]);
            m
        };
        for channel in 0..3 {
            if channel > 0 {
                self.wire.pause(pause);
            }
            let mut m = head(channel as u8 + 1);
            for (place, c) in PLACES.iter().zip(lights) {
                m[*place as usize] = c[channel];
            }
            self.wire.set_feature(&m)?;
        }
        if more {
            self.wire.pause(pause);
            let mut m = head(4);
            for (channel, places) in MORE.iter().enumerate() {
                for (place, c) in places.iter().zip(&lights[PLACES.len()..]) {
                    m[*place as usize] = c[channel];
                }
            }
            self.wire.set_feature(&m)?;
        }
        Ok(())
    }

    fn numbered(&mut self, lights: &[Color]) -> Result<(), String> {
        let mut m = [0; 65];
        m[..3].copy_from_slice(&[0x44, 1, 4]);
        self.wire.write(&m)?;
        for (i, part) in lights.chunks(20).enumerate() {
            let mut m = [0; 65];
            m[..3].copy_from_slice(&[0x44, 2, i as u8]);
            m[4..4 + 3 * part.len()].copy_from_slice(part.as_flattened());
            self.wire.write(&m)?;
        }
        Ok(())
    }
}

const ORIGINS: &[&[u8]] = &[
    &[0, X, 12, 18, 23, 28, X, 34, 39, 44, 50, X, 55, 61, 65, 71, 77, 81, 86, X, X, X, X],
    &[1, 7, 13, 19, 24, 29, 35, 40, 45, 51, 56, X, 62, 66, X, 72, 78, 82, 87, 90, 95, 99, 104],
    &[2, X, 8, 14, 20, 25, X, 30, 36, 41, 46, 52, 57, 63, 67, 73, 79, 83, 88, 91, 96, 100, 105],
    &[3, X, 9, 15, 21, 26, X, 31, 37, 42, 47, 53, 58, 64, 68, 74, X, X, X, 92, 97, 101, X],
    &[4, 6, 10, 16, 22, 27, X, 32, X, 38, 43, 48, 54, 59, 69, 75, X, 84, X, 93, 98, 102, 106],
    &[5, 11, 17, X, X, X, X, 33, X, X, X, X, 49, 60, 70, 76, 80, 85, 89, 94, X, 103, X],
];
const ELITE_2: &[&[u8]] = &[
    &[X, X, X, X, X, X, X, X, X, X, X, X, X, X, X, X, 104, 107, 108, 98, X, X],
    &[110, 111, 112, 113, X, 114, 115, 116, X, 117, 118, 119, 120, X, 121, 122, 123, X, 124, 125, 126, 127],
    &[0, 12, 18, 23, 28, X, 34, 39, 44, 50, 56, 62, 66, 70, X, 76, 80, 85, X, X, X, X],
    &[1, 7, 13, 19, 24, 29, 35, 40, 45, 51, 57, 63, 67, 71, X, 77, 81, 86, 89, 94, 99, 105],
    &[2, X, 8, 14, 20, 25, 30, 36, 41, 46, 52, 58, 64, 68, 72, 78, 82, 87, 90, 95, 100, 106],
    &[3, X, 9, 15, 21, 26, 31, 37, 42, 47, 53, 59, 65, 69, 73, X, X, X, 91, 96, 101, X],
    &[4, 6, X, 10, 16, 22, 27, 32, 38, 43, 48, 54, 60, 74, X, X, 83, X, 92, 97, 102, 109],
    &[5, 11, 17, X, X, X, X, 33, X, X, X, 49, 61, 55, 75, 79, 84, 88, 93, X, 103, X],
];
const ORIGINS_60: &[&[u8]] = &[
    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15],
    &[16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29],
    &[30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, X, 43],
    &[44, X, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, X, 57],
    &[58, 59, 60, 61, X, X, 62, X, X, 63, 64, 65, 66, 70],
];
const ORIGINS_65: &[&[u8]] = &[
    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 69],
    &[16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 70],
    &[30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, X, 43, 71],
    &[44, X, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 57, 73, 72],
    &[58, 59, 60, 61, X, X, 62, X, X, 63, 64, 68, 74, 75, 76],
];
const ORIGINS_2_65: &[&[u8]] = &[
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
    &[15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, X, 29],
    &[30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44],
    &[45, 61, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 59],
    &[60, 62, 63, 65, X, X, 66, X, X, 68, 69, 70, 71, 72, 73],
];
const CORE: &[&[u8]] = &[
    &[0, X, 1, 2, 3, 4, 5, 6, 7, 48, 49, 50, 51, 52, 53, 54, 55],
    &[8, 9, 10, 11, 12, 13, 14, 15, 16, 56, 57, 58, 59, 60, 61, 62, 63],
    &[17, 18, 19, 20, 21, 22, 23, 24, 64, 65, 66, 67, 68, 69, 70, 71, 72],
    &[25, 26, 27, 28, 29, 30, 31, 32, 73, 74, 75, 76, 77, 78, X, X, X],
    &[33, 34, 35, 36, 37, 38, 39, 40, 79, 80, 81, 82, X, 84, X, 85, X],
    &[41, 42, 43, X, X, X, 45, X, X, X, 86, 87, 88, 89, 90, 91, 92],
];
const FPS: &[&[u8]] = &[
    &[0, X, 16, 30, 44, 54, X, 65, 75, 84, 95, X, 8, 23, 38, 6, 22, 36, 49, X, X, X, X],
    &[1, 17, 31, 45, 55, 66, 76, 85, 96, 9, 24, X, 39, 7, 37, X, 60, 70, 80, 52, 63, 73, 82],
    &[2, X, 18, 32, 46, 56, X, 67, 77, 86, 97, 10, 25, 40, 90, 101, 50, 61, 71, 51, 62, 72, 93],
    &[3, X, 19, 33, 47, 57, X, 68, 78, 87, 98, 11, 26, 41, 28, 14, X, X, X, 92, 103, 53, X],
    &[4, 20, 34, 48, 58, 69, X, 79, X, 88, 99, 12, 27, 42, 81, X, X, 102, X, 64, 74, 83, 104],
    &[5, 21, 35, X, X, X, X, 59, X, X, X, X, 89, 100, 13, 91, 15, 29, 43, 94, X, 105, X],
];
/// Its media keys and the bar of light are above the keys.
const ELITE: &[&[u8]] = &[
    &[X, X, X, X, X, X, X, X, X, X, X, X, X, X, X, X, X, X, 124, 125, 126, 127],
    &[106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123],
    &[0, X, 16, 30, 44, 54, X, 65, 75, 84, 95, X, 8, 23, 38, 6, 22, 36, 49, X, X, X, X],
    &[1, 17, 31, 45, 55, 66, 76, 85, 96, 9, 24, X, 39, 7, 37, X, 60, 70, 80, 52, 63, 73, 82],
    &[2, X, 18, 32, 46, 56, X, 67, 77, 86, 97, 10, 25, 40, 90, 101, 50, 61, 71, 51, 62, 72, 93],
    &[3, X, 19, 33, 47, 57, X, 68, 78, 87, 98, 11, 26, 41, 28, 14, X, X, X, 92, 103, 53, X],
    &[4, 20, 34, 48, 58, 69, X, 79, X, 88, 99, 12, 27, 42, 81, X, X, 102, X, 64, 74, 83, 104],
    &[5, 21, 35, X, X, X, X, 59, X, X, X, X, 89, 100, 13, 91, 15, 29, 43, 94, X, 105, X],
];
/// Where nothing is lit, in the order the keyboard counts.
const ORIGINS_HOLES: [u8; 19] = [
    23, 29, 41, 47, 59, 70, 71, 87, 88, 93, 99, 100, 102, 108, 113, 114, 120, 123, 124,
];
const ELITE_2_HOLES: [u8; 16] = [
    23, 29, 41, 47, 70, 71, 76, 77, 87, 88, 93, 99, 100, 102, 108, 113,
];
/// The place of each light in the messages for red, green and blue.
const PLACES: [u8; 106] = [
    0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x20,
    0x21, 0x22, 0x23, 0x24, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x37, 0x38, 0x39, 0x3A, 0x3B,
    0x3C, 0x3E, 0x3F, 0x41, 0x44, 0x45, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, 0x51, 0x54, 0x55, 0x58, 0x59, 0x5A, 0x5B, 0x5C, 0x5E, 0x5F,
    0x61, 0x64, 0x65, 0x68, 0x69, 0x6A, 0x6B, 0x6C, 0x6E, 0x6F, 0x74, 0x75, 0x78, 0x79, 0x7A, 0x7B, 0x7C, 0x7D, 0x7E, 0x7F, 0x81, 0x84, 0x85, 0x88,
    0x89, 0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0x8F, 0x91, 0x94, 0x95,
];
/// The same for the lights that the Alloy Elite has besides its keys.
const MORE: [[u8; 22]; 3] = [
    [0x08, 0x48, 0x88, 0x09, 0x89, 0x0A, 0x8A, 0x0B, 0x8B, 0x0C, 0x8C, 0x0D, 0x8D, 0x0E, 0x8F, 0x8E, 0x0F, 0x4F, 0x92, 0x13, 0x93, 0x12],
    [0x29, 0x28, 0x78, 0x19, 0x79, 0x1A, 0x7A, 0x1B, 0x7B, 0x1C, 0x7C, 0x1D, 0x7D, 0x1E, 0x6E, 0x7E, 0x1F, 0x6F, 0x82, 0x23, 0x83, 0x22],
    [0x39, 0x38, 0x68, 0x3A, 0x69, 0x2A, 0x6A, 0x2B, 0x6B, 0x2C, 0x6C, 0x2D, 0x6D, 0x2E, 0x5E, 0x5D, 0x2F, 0x5F, 0x72, 0x33, 0x73, 0x32],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way as Sent, twin};

    fn start(product: u16) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]).unwrap())
    }

    /// Shows `c` on the light the keyboard counts as `light` and nothing elsewhere.
    fn one(product: u16, light: u8, c: Color) -> Vec<Vec<u8>> {
        let (t, mut k) = start(product);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        let keys: Vec<u8> = BOARDS[model.kind as usize].rows.concat().into_iter().filter(|l| *l != X).collect();
        let colors: Vec<Color> = keys.iter().map(|k| if *k == light { c } else { [0; 3] }).collect();
        k.show(&colors).unwrap();
        let t = t.lock().unwrap();
        t.log.iter().map(|(_, m)| m.clone()).collect()
    }

    #[test]
    fn every_light_has_one_place() {
        for (b, keys) in BOARDS.iter().zip([107, 128, 63, 69, 89, 106, 128, 70]) {
            let mut all: Vec<u8> = b.rows.concat().into_iter().filter(|l| *l != X).collect();
            assert_eq!(all.len(), keys);
            all.sort();
            all.dedup();
            assert_eq!(all.len(), keys);
            assert!((all[keys - 1] as usize) < b.lights);
        }
        assert!(PLACES.iter().chain(MORE.as_flattened()).all(|p| (8..0x96).contains(p)));
        for (i, m) in MODELS.iter().enumerate() {
            assert!((m.kind as usize) < BOARDS.len());
            assert!(!MODELS[..i].iter().any(|o| (o.vendor, o.product) == (m.vendor, m.product)));
        }
    }

    #[test]
    fn blocks_of_sixteen() {
        // Alloy Origins: light 23 (F4) comes after the hole at 23, so it is the 25th: block 2, place 9.
        let sent = one(0x16E5, 23, [1, 2, 3]);
        assert_eq!(sent.len(), 10);
        assert!(sent.iter().all(|m| m.len() == 65));
        assert_eq!(sent[0][..11], [0, 4, 0xF2, 0, 0, 0, 0, 0, 0, 9, 0]);
        assert_eq!(sent[1][..9], [0, 0x81, 0, 0, 0, 0x81, 0, 0, 0]);
        assert_eq!(sent[2][29..41], [0x81, 0, 0, 0, 0x81, 1, 2, 3, 0x81, 0, 0, 0]);
        // 107 lights and 19 holes end at place 14 of block 8; block 9 has one dark light.
        assert_eq!(sent[8][53..], [0x81, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(sent[9][..9], [0, 0x81, 0, 0, 0, 0, 0, 0, 0]);
        // Alloy Elite 2: doesn't say how many; its last light, 127, is the last of block 9.
        let sent = one(0x1711, 127, [1, 2, 3]);
        assert_eq!((sent.len(), sent[0][9]), (10, 0));
        assert_eq!(sent[9][61..], [0x81, 1, 2, 3]);
        // The small ones have no holes: light 16 opens block 2.
        let sent = one(0x1734, 16, [1, 2, 3]);
        assert_eq!((sent.len(), sent[0][9]), (6, 5));
        assert_eq!(sent[2][..5], [0, 0x81, 1, 2, 3]);
        assert_eq!(sent[5][25..33], [0x81, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn pieces_of_sixty() {
        // Light 92 (right arrow): 92 / 12 = 7, so 336; second half +8; 92 % 6 = 2: green at 346.
        let sent = one(0x16E6, 92, [1, 2, 3]);
        let sizes: Vec<usize> = sent.iter().map(|m| m.len()).collect();
        assert_eq!(sizes, [65, 65, 65, 65, 65, 65, 25]);
        assert_eq!(sent[1][..5], [0, 0xA2, 1, 0, 60]);
        assert_eq!(sent[6][..5], [0, 0xA2, 6, 0, 20]);
        // 346 = 5 * 60 + 46; red 16 further is 2 in the last piece, blue 18.
        assert_eq!((sent[5][5 + 46], sent[6][5 + 2], sent[6][5 + 18]), (2, 1, 3));
    }

    #[test]
    fn a_message_for_each_color() {
        // Light 105 is the last key: 0x95.
        let sent = one(0x16DC, 105, [1, 2, 3]);
        assert_eq!(sent.len(), 3);
        for (i, m) in sent.iter().enumerate() {
            assert_eq!(m.len(), 264);
            assert_eq!(m[..5], [7, 0x16, i as u8 + 1, 0xA0, 0]);
            assert_eq!(m[0x95], i as u8 + 1);
        }
        // Alloy Elite: light 127, mute, is the last of the others.
        let sent = one(0x16BE, 127, [1, 2, 3]);
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[3][..4], [7, 0x16, 4, 0xA0]);
        assert_eq!((sent[3][0x12], sent[3][0x22], sent[3][0x32]), (1, 2, 3));
        let (t, mut k) = start(0x16BE);
        k.show(&[]).unwrap();
        assert_eq!(t.lock().unwrap().paused, Duration::from_millis(15));
    }

    #[test]
    fn blocks_with_a_number() {
        let sent = one(0x0CC2, 20, [1, 2, 3]);
        assert_eq!(sent.len(), 5);
        assert_eq!(sent[0][..5], [0x44, 1, 4, 0, 0]);
        assert_eq!(sent[2][..8], [0x44, 2, 1, 0, 1, 2, 3, 0]);
        assert!(sent.iter().all(|m| m.len() == 65));
    }

    #[test]
    fn only_live_colors_and_errors_are_told() {
        for m in MODELS {
            let (t, mut k) = start(m.product);
            k.show(&[[0xFF; 3]; 200]).unwrap();
            for (way, r) in &t.lock().unwrap().log {
                assert!(match way {
                    Sent::Feature => r[..3] == [0, 4, 0xF2] || r[..2] == [0, 0x81] || r[..2] == [7, 0x16],
                    _ => r[..2] == [0, 0xA2] || r[..2] == [0x44, 1] || r[..2] == [0x44, 2],
                });
            }
            t.lock().unwrap().gone = true;
            assert!(k.show(&[[1; 3]]).is_err());
        }
    }
}
