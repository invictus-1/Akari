//! Roccat and Turtle Beach keyboards: Vulcan, Vulcan II, Pyro and Magma.
//!
//! How they talk is from the OpenRGB project: RoccatVulcanKeyboardController.cpp and
//! RoccatVulcanKeyboardLayouts.h by Mola19, SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! They listen in two places: one is told who sets the colors, the other one gets them.
//!
//! OpenRGB also sends the report for lasting effects (0D or 11) with the number of the live mode
//! before it takes over. The keyboard keeps what comes in that report, so it isn't sent here.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

type Rows = &'static [&'static [u8]];

/// No light here.
const X: u8 = 0xFF;

/// What one report of the colors holds, without its number.
const REPORT: usize = 64;

struct Board {
    /// What it says about itself: the number and the length of that report.
    about: (u8, usize),
    /// The message that a program takes over (1 at the third place) or not.
    charge: &'static [u8],
    /// How long its answer is to whether it is ready.
    ready: usize,
    /// Where the colors go: interface and usage page.
    colors: (i32, u16),
    /// The length it is told. Each report after the first has a head too, but for the oldest kind.
    length: u16,
    heads: bool,
    /// So many lights get their red together, then their green, then their blue.
    group: usize,
    /// The number of the light at each place, row by row: American, European and Japanese keys.
    /// Where OpenRGB doesn't know one, it is the one that it knows.
    rows: [Rows; 3],
    pairs: &'static [(u8, u8)],
}

const OLD: Board = Board {
    about: (0x0F, 8),
    charge: &[0x15, 0, 1],
    ready: 3,
    colors: (3, 0x0001),
    length: 436,
    heads: false,
    group: 12,
    rows: [AIMO_US, AIMO_ISO, AIMO_US],
    pairs: &[],
};
const NEW: Board = Board {
    about: (0x09, 9),
    charge: &[0x0E, 5, 1, 0, 0],
    ready: 4,
    colors: (3, 0xFF00),
    length: 384,
    heads: true,
    group: 12,
    rows: [PYRO_US, PYRO_ISO, PYRO_US],
    pairs: &[],
};

const BOARDS: &[Board] = &[
    OLD,
    Board { rows: [TKL_US, TKL_ISO, TKL_US], ..OLD },
    NEW,
    Board { rows: [TKL_US, TKL_ISO, TKL_US], ..NEW },
    Board { length: 378, group: 1, ..NEW },
    Board { length: 396, group: 1, ready: 3, rows: [II_ISO; 3], ..NEW },
    Board { length: 567, group: 1, ready: 3, rows: [MAX_US, MAX_US, MAX_JP], pairs: PAIRS, ..NEW },
    Board { length: 345, group: 1, ready: 3, rows: [MINI; 3], ..NEW },
    // All its reds, all its greens, all its blues.
    Board { length: 320, group: 91, ready: 3, rows: [TKL_PRO_2; 3], colors: (4, 0xFF00), ..NEW },
    Board { length: 64, group: 5, rows: [MAGMA; 3], ..NEW },
];
/// The Vulcan II Mini always wants its length with the small end first.
const MINI_KIND: u16 = 7;

const ROCCAT: u16 = 0x1E7D;
const TURTLE_BEACH: u16 = 0x10F5;

const fn on(vendor: u16, product: u16, page: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor, product, interface: Some(1), page: Some(page), usage: None, name, kind }
}

const MODELS: &[Model] = &[
    on(ROCCAT, 0x307A, 0x000B, 0, "Roccat Vulcan 100 Aimo"),
    on(ROCCAT, 0x3098, 0x000B, 0, "Roccat Vulcan 120-Series Aimo"),
    on(ROCCAT, 0x2FEE, 0x000B, 1, "Roccat Vulcan TKL"),
    on(TURTLE_BEACH, 0x5023, 0x000B, 1, "Turtle Beach Vulcan II TKL"),
    on(ROCCAT, 0x30F7, 0xFF01, 2, "Roccat Vulcan Pro"),
    on(ROCCAT, 0x311A, 0xFF01, 3, "Roccat Vulcan TKL Pro"),
    on(ROCCAT, 0x314C, 0xFF01, 4, "Roccat Pyro"),
    on(ROCCAT, 0x2F4E, 0xFF01, 5, "Roccat Vulcan II"),
    on(TURTLE_BEACH, 0x501B, 0xFF01, 5, "Turtle Beach Vulcan II"),
    on(ROCCAT, 0x2EE2, 0xFF01, 6, "Roccat Vulcan II Max"),
    on(ROCCAT, 0x2F09, 0xFF01, MINI_KIND, "Roccat Vulcan II Mini"),
    on(TURTLE_BEACH, 0x5001, 0x0001, 8, "Turtle Beach Vulcan II TKL Pro"),
    on(ROCCAT, 0x3124, 0xFF01, 9, "Roccat Magma"),
    on(ROCCAT, 0x69A0, 0xFF01, 9, "Roccat Magma Mini"),
    on(TURTLE_BEACH, 0x5024, 0xFF01, 9, "Turtle Beach Magma"),
];

struct Keyboard<W> {
    /// Is told who sets the colors.
    wire: W,
    /// Gets the colors.
    colors: AnyWire,
    board: &'static Board,
    rows: Rows,
    big_end_first: bool,
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let board = BOARDS.get(model.kind as usize).ok_or("a keyboard we don't know")?;
    let (interface, page) = board.colors;
    let colors = wire.other(Some(interface), Some(page), None)?;
    // Asked twice, as OpenRGB does; only the second answer counts. Without one it is an American
    // keyboard with an old program inside.
    let (id, len) = board.about;
    let about = (0..2).filter_map(|_| wire.get_feature(id, len).ok()).last().unwrap_or_default();
    let version = about.get(2).copied().unwrap_or(0);
    let rows = board.rows[match about.get(6) {
        Some(1..=3) => 1,
        Some(6) => 2,
        _ => 0,
    }];
    let big_end_first = model.kind != MINI_KIND && version >= 100 && version % 100 >= 16;
    let mut k = Keyboard { wire, colors, board, rows, big_end_first };
    k.take_charge(true)?;
    Ok(Box::new(k))
}

impl<W: Wire + Send> Light for Keyboard<W> {
    fn spots(&self) -> Vec<(f32, f32)> {
        let part = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        let mut all = vec![];
        for (y, row) in self.rows.iter().enumerate() {
            let lit = row.iter().enumerate().filter(|(_, l)| **l != X);
            all.extend(lit.map(|(x, _)| (part(x, row.len()), part(y, self.rows.len()))));
        }
        all
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let Board { length, heads, group, pairs, .. } = *self.board;
        let head = if length > 255 { 4 } else { 3 };
        let reports = (length as usize).div_ceil(REPORT);
        let mut data = vec![0; reports * REPORT];
        let mut put = |light: u8, c: &Color| {
            let light = light as usize;
            for (i, part) in c.iter().enumerate() {
                data[(light / group * 3 + i) * group + light % group] = *part;
            }
        };
        for (light, c) in self.rows.iter().flat_map(|r| r.iter()).filter(|l| **l != X).zip(colors) {
            put(*light, c);
            for (_, second) in pairs.iter().filter(|(first, _)| first == light) {
                put(*second, c);
            }
        }

        let mut data = data.as_slice();
        for n in 0..reports {
            let mut m = [0; REPORT + 1];
            let at = if n == 0 || heads { 1 + head } else { 1 };
            if at > 1 {
                m[1..3].copy_from_slice(&[0xA1, n as u8 + 1]);
            }
            if n == 0 {
                let size = if self.big_end_first && head == 4 { length.to_be_bytes() } else { length.to_le_bytes() };
                // A short one has a single byte for it.
                m[3..1 + head].copy_from_slice(&size[..head - 2]);
            }
            let (now, later) = data.split_at(m.len() - at);
            m[at..].copy_from_slice(now);
            data = later;
            self.colors.write(&m)?;
        }

        // What it has said so far isn't needed, but would pile up; then it gets time to answer.
        for _ in 0..64 {
            if self.colors.read(Duration::ZERO)?.is_none() {
                break;
            }
        }
        self.colors.read(Duration::from_millis(20))?;
        Ok(())
    }

    fn release(&mut self) -> Result<(), String> {
        self.take_charge(false)
    }
}

impl<W: Wire> Keyboard<W> {
    /// Says whether we set the colors now, and waits until the keyboard is ready again.
    fn take_charge(&mut self, ours: bool) -> Result<(), String> {
        let mut m = self.board.charge.to_vec();
        m[2] = ours as u8;
        self.wire.set_feature(&m)?;
        // One that never says so is used anyway.
        for _ in 0..100 {
            if self.wire.get_feature(0x04, self.board.ready).is_ok_and(|a| a.get(1) == Some(&1)) {
                break;
            }
            self.wire.pause(Duration::from_millis(25));
        }
        Ok(())
    }
}

// The places of the lights, made by a program from RoccatVulcanKeyboardLayouts.h.

const AIMO_US: Rows = &[
    &[0, X, 11, 17, 23, 28, X, 48, 53, 59, 65, 78, 84, 85, 86, X, 99, 103, 108, X, X, X, X, X],
    &[1, 6, 12, 18, 24, 29, 33, 49, 54, 60, 66, 72, 79, 87, X, X, 100, 104, 109, X, 113, 119, 124, 129],
    &[2, X, 7, 13, 19, 25, 30, 34, 50, 55, 61, 67, 73, 80, 81, X, 101, 105, 110, X, 114, 120, 125, 130],
    &[3, X, 8, 14, 20, 26, 31, 35, 51, 56, 62, 68, 74, X, 88, X, X, X, X, X, 115, 121, 126, X],
    &[4, X, 15, 21, 27, 32, 36, 52, 57, 63, 69, 75, X, 82, X, X, X, 106, X, X, 116, 122, 127, 131],
    &[5, 10, 16, X, X, X, 37, X, X, X, 70, 76, 83, X, 89, X, 102, 107, 111, X, 117, X, 128, X],
];
const AIMO_ISO: Rows = &[
    &[0, X, 11, 17, 23, 28, X, 48, 53, 59, 65, 78, 84, 85, 86, X, 99, 103, 108, X, X, X, X, X],
    &[1, 6, 12, 18, 24, 29, 33, 49, 54, 60, 66, 72, 79, 87, X, X, 100, 104, 109, X, 113, 119, 124, 129],
    &[2, X, 7, 13, 19, 25, 30, 34, 50, 55, 61, 67, 73, 80, X, X, 101, 105, 110, X, 114, 120, 125, 130],
    &[3, X, 8, 14, 20, 26, 31, 35, 51, 56, 62, 68, 74, 96, 88, X, X, X, X, X, 115, 121, 126, X],
    &[4, 9, 15, 21, 27, 32, 36, 52, 57, 63, 69, 75, X, 82, X, X, X, 106, X, X, 116, 122, 127, 131],
    &[5, 10, 16, X, X, X, 37, X, X, X, 70, 76, 83, X, 89, X, 102, 107, 111, X, 117, X, 128, X],
];
const PYRO_US: Rows = &[
    &[2, X, 13, 20, 25, 30, X, 40, 47, 53, 59, 65, 71, 77, 79, X, 83, 87, 92, X, X, X, X, X],
    &[3, 8, 14, 21, 26, 31, 36, 41, 48, 54, 60, 66, 72, 80, X, X, 84, 88, 93, X, 97, 103, 108, 114],
    &[4, X, 9, 15, 22, 27, 32, 37, 42, 49, 55, 61, 67, 73, 81, X, 85, 89, 94, X, 98, 104, 109, 115],
    &[5, X, 10, 16, 23, 28, 33, 38, 43, 50, 56, 62, 68, X, 82, X, X, X, X, X, 99, 105, 110, X],
    &[0, X, 11, 17, 24, 29, 34, 39, 44, 51, 57, 63, X, 75, X, X, X, 90, X, X, 100, 106, 111, 117],
    &[1, 7, 12, X, X, X, 35, X, X, X, 58, 64, 70, X, 76, X, 86, 91, 95, X, 101, X, 112, X],
];
const PYRO_ISO: Rows = &[
    &[2, X, 13, 20, 25, 30, X, 40, 47, 53, 59, 65, 71, 77, 79, X, 83, 87, 92, X, X, X, X, X],
    &[3, 8, 14, 21, 26, 31, 36, 41, 48, 54, 60, 66, 72, 80, X, X, 84, 88, 93, X, 97, 103, 108, 114],
    &[4, X, 9, 15, 22, 27, 32, 37, 42, 49, 55, 61, 67, 73, X, X, 85, 89, 94, X, 98, 104, 109, 115],
    &[5, X, 10, 16, 23, 28, 33, 38, 43, 50, 56, 62, 68, 74, 82, X, X, X, X, X, 99, 105, 110, X],
    &[0, 6, 11, 17, 24, 29, 34, 39, 44, 51, 57, 63, X, 75, X, X, X, 90, X, X, 100, 106, 111, 117],
    &[1, 7, 12, X, X, X, 35, X, X, X, 58, 64, 70, X, 76, X, 86, 91, 95, X, 101, X, 112, X],
];
const TKL_US: Rows = &[
    &[2, X, 13, 20, 25, 30, X, 40, 47, 53, 59, 65, 71, 77, 79, X, 92, X, X],
    &[3, 8, 14, 21, 26, 31, 36, 41, 48, 54, 60, 66, 72, 80, X, X, 84, 88, 93],
    &[4, X, 9, 15, 22, 27, 32, 37, 42, 49, 55, 61, 67, 73, 81, X, 85, 89, 94],
    &[5, X, 10, 16, 23, 28, 33, 38, 43, 50, 56, 62, 68, X, 82, X, X, X, X],
    &[0, X, 11, 17, 24, 29, 34, 39, 44, 51, 57, 63, X, 75, X, X, X, 90, X],
    &[1, 7, 12, X, X, X, 35, X, X, X, 58, 64, 70, X, 76, X, 86, 91, 95],
];
const TKL_ISO: Rows = &[
    &[2, X, 13, 20, 25, 30, X, 40, 47, 53, 59, 65, 71, 77, 79, X, 92, X, X],
    &[3, 8, 14, 21, 26, 31, 36, 41, 48, 54, 60, 66, 72, 80, X, X, 84, 88, 93],
    &[4, X, 9, 15, 22, 27, 32, 37, 42, 49, 55, 61, 67, 73, X, X, 85, 89, 94],
    &[5, X, 10, 16, 23, 28, 33, 38, 43, 50, 56, 62, 68, 74, 82, X, X, X, X],
    &[0, 6, 11, 17, 24, 29, 34, 39, 44, 51, 57, 63, X, 75, X, X, X, 90, X],
    &[1, 7, 12, X, X, X, 35, X, X, X, 58, 64, 70, X, 76, X, 86, 91, 95],
];
const II_ISO: Rows = &[
    &[2, X, 13, 20, 25, 30, X, 40, 47, 53, 59, 65, 71, 77, 79, X, 83, 87, 92, X, 118, 120, 121, X],
    &[3, 8, 14, 21, 26, 31, 36, 41, 48, 54, 60, 66, 72, 80, X, X, 84, 88, 93, X, 97, 103, 108, 114],
    &[4, X, 9, 15, 22, 27, 32, 37, 42, 49, 55, 61, 67, 73, X, X, 85, 89, 94, X, 98, 104, 109, 115],
    &[5, X, 10, 16, 23, 28, 33, 38, 43, 50, 56, 62, 68, 74, 82, X, X, X, X, X, 99, 105, 110, X],
    &[0, 6, 11, 17, 24, 29, 34, 39, 44, 51, 57, 63, X, 75, X, X, X, 90, X, X, 100, 106, 111, 117],
    &[1, 7, 12, X, X, X, 35, X, X, X, 58, 64, 70, X, 76, X, 86, 91, 95, X, 101, X, 112, X],
];
const MAX_US: Rows = &[
    &[2, X, 13, 20, 25, 31, X, 35, 47, 53, 59, 65, 71, 77, 79, X, 83, 87, 92, X, 114, 115, 116, X],
    &[3, 8, 14, 21, 26, 30, 36, 41, 48, 54, 60, 66, 72, 80, X, X, 84, 88, 93, X, 96, 101, 105, 110],
    &[4, X, 9, 15, 22, 27, 32, 37, 61, 49, 55, 42, 67, 73, 81, X, 85, 89, 94, X, 97, 102, 106, 111],
    &[5, X, 10, 16, 23, 28, 29, 38, 43, 50, 56, 62, 68, 82, X, X, X, X, X, X, 98, 103, 107, X],
    &[0, X, 11, 17, 24, 33, 34, 39, 44, 51, 57, 63, 75, X, X, X, X, 90, X, X, 108, 104, 99, 113],
    &[1, 7, 12, X, X, X, 40, X, X, X, 58, 64, 70, 76, X, X, 86, 91, 95, X, 100, X, 109, X],
    // The palm rest.
    &[150, 173, 167, 161, 155, 149, 172, 166, 160, 154, 148, 171, 165, 159, 153, 147],
];
const MAX_JP: Rows = &[
    &[2, X, 13, 20, 25, 31, X, 35, 47, 53, 59, 65, 71, 77, 79, X, 83, 87, 92, X, 114, 115, 116, X],
    &[3, 8, 14, 21, 26, 30, 36, 41, 48, 54, 60, 66, 72, 78, 80, X, 84, 88, 93, X, 96, 101, 105, 110],
    &[4, X, 9, 15, 22, 27, 32, 37, 61, 49, 55, 42, 67, 73, 82, X, 85, 89, 94, X, 97, 102, 106, 111],
    &[5, X, 10, 16, 23, 28, 29, 38, 43, 50, 56, 62, 68, 74, X, X, X, X, X, X, 98, 103, 107, X],
    &[0, X, 11, 17, 24, 33, 34, 39, 44, 51, 57, 63, 69, X, 75, X, X, 90, X, X, 108, 104, 99, 113],
    &[1, X, 7, 12, 18, X, 40, X, X, 45, 52, 64, 70, X, 76, X, 86, 91, 95, X, 100, X, 109, X],
    // The palm rest.
    &[150, 173, 167, 161, 155, 149, 172, 166, 160, 154, 148, 171, 165, 159, 153, 147],
];
const MINI: Rows = &[
    &[0, 6, 12, 13, 18, 24, 30, 31, 36, 42, 48, 54, 60, 66, 72],
    &[1, 7, 14, 19, 20, 25, 32, 38, 37, 43, 49, 55, 61, 68, 73],
    &[2, 8, 15, 21, 26, 27, 33, 39, 45, 50, 51, 56, 62, X, 74],
    &[3, 5, 9, 16, 23, 28, 29, 34, 40, 46, 52, 57, 64, 70, 75],
    &[4, 10, 11, X, X, 35, X, X, X, 53, 58, 59, 65, 71, 76],
];
const TKL_PRO_2: Rows = &[
    &[0, X, 1, 2, 3, 4, X, 5, 6, 7, 8, 9, 10, 11, 12, X, X, X, X],
    &[13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 27, X, X, 90, 89, 88],
    &[28, X, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, X, X, 85, 86, 87],
    &[42, X, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, X, X, X, X],
    &[56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, X, 69, X, X, X, 81, X],
    &[70, 71, 72, X, X, X, 74, X, X, X, X, 77, 78, 79, 80, X, 82, 83, 84],
];
const MAGMA: Rows = &[
    &[0, 1, 2, 3, 4],
];
/// The Vulcan II Max has two lights under some keys: the first and the second.
const PAIRS: &[(u8, u8)] = &[
    (13, 137), (20, 123), (25, 129), (31, 135), (35, 141), (47, 118), (53, 124), (59, 130),
    (65, 136), (71, 142), (77, 122), (79, 128), (83, 134), (87, 140), (92, 146), (84, 117),
    (88, 126), (93, 132), (96, 139), (85, 120), (89, 144), (94, 138), (5, 125), (7, 131),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way, twin};

    /// A keyboard of this version with these keys, which is ready at once.
    fn start(product: u16, version: u8, keys: u8) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|way, _| if way == Way::Feature { vec![vec![4, 1, 0, 0]] } else { vec![] });
        let about = vec![9, 9, version, 0, 0, 0, keys, 0, 0];
        t.lock().unwrap().answers.extend([about.clone(), about]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]).unwrap())
    }

    /// Shows 1 2 3 on the light the keyboard counts as `light`; gives the reports with colors.
    fn one(product: u16, version: u8, keys: u8, light: u8) -> Vec<Vec<u8>> {
        let (t, mut k) = start(product, version, keys);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        let rows = BOARDS[model.kind as usize].rows[[0, 1, 1, 1, 0, 0, 2][keys as usize]];
        let keys: Vec<u8> = rows.concat().into_iter().filter(|l| *l != X).collect();
        assert!(keys.contains(&light));
        k.show(&keys.iter().map(|k| if *k == light { [1, 2, 3] } else { [0; 3] }).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        t.sent(Way::OtherWrite).iter().map(|m| m.to_vec()).collect()
    }

    /// Where in the reports 1, 2 and 3 are, and that nothing else is there but the heads.
    fn places(sent: &[Vec<u8>], head: usize) -> Vec<(usize, usize, u8)> {
        let mut all = vec![];
        for (n, m) in sent.iter().enumerate() {
            assert_eq!(m.len(), 65);
            let from = if n == 0 || head > 0 { 1 + head.max(4 * (head == 0) as usize) } else { 1 };
            all.extend(m.iter().enumerate().skip(from).filter(|(_, b)| **b != 0).map(|(i, b)| (n, i, *b)));
        }
        all
    }

    #[test]
    fn the_lists_fit() {
        assert_eq!(MODELS.len(), 15);
        let keys = [[104, 105, 104], [85, 86, 85], [104, 105, 104], [85, 86, 85], [104, 105, 104], [108; 3], [123, 123, 127], [69; 3], [85; 3], [5; 3]];
        for (b, keys) in BOARDS.iter().zip(keys) {
            for (rows, n) in b.rows.iter().zip(keys) {
                let mut all: Vec<u8> = rows.concat().into_iter().filter(|l| *l != X).collect();
                all.extend(b.pairs.iter().map(|p| p.1));
                assert_eq!(all.len(), n + b.pairs.len());
                all.sort();
                all.dedup();
                assert_eq!(all.len(), n + b.pairs.len());
                // The blue of the last light is still within what OpenRGB sends.
                let reports = (b.length as usize).div_ceil(REPORT);
                let room = if b.heads { reports * (REPORT - if b.length > 255 { 4 } else { 3 }) } else { reports * REPORT - 4 };
                let last = *all.last().unwrap() as usize;
                assert!((last / b.group * 3 + 2) * b.group + last % b.group < room);
            }
        }
    }

    #[test]
    fn the_oldest_kind() {
        let (t, mut k) = start(0x3098, 103, 0);
        assert_eq!(k.spots().len(), 104);
        k.release().unwrap();
        assert_eq!(t.lock().unwrap().log, [(Way::Feature, vec![0x15, 0, 1]), (Way::Feature, vec![0x15, 0, 0])]);
        // 436 = 01B4. Light 131 is the 11th of group 10: 4 + 360 + 11 = 375 = 5 * 64 + 55, then the
        // number of the report; green 12 and blue 24 further are in the next one.
        let sent = one(0x3098, 103, 0, 131);
        assert_eq!(sent.len(), 7);
        assert_eq!(sent[0][..6], [0, 0xA1, 1, 0xB4, 1, 0]);
        assert_eq!(places(&sent, 0), [(5, 56, 1), (6, 4, 2), (6, 16, 3)]);
        // From version 1.16 the big end is first; 2.00 counts as older, as in OpenRGB.
        assert_eq!(one(0x3098, 116, 0, 0)[0][..7], [0, 0xA1, 1, 1, 0xB4, 1, 0]);
        assert_eq!(one(0x3098, 200, 0, 0)[0][3..5], [0xB4, 1]);
        // European keys have one more.
        assert_eq!(start(0x3098, 103, 2).1.spots().len(), 105);
    }

    #[test]
    fn the_newer_kinds() {
        let (t, mut k) = start(0x30F7, 103, 0);
        k.release().unwrap();
        assert_eq!(t.lock().unwrap().log, [(Way::Feature, vec![0x0E, 5, 1, 0, 0]), (Way::Feature, vec![0x0E, 5, 0, 0, 0])]);
        // Vulcan Pro, 384 = 0180: light 117 is the 9th of group 9: 324 + 9 = 333 = 5 * 60 + 33.
        let sent = one(0x30F7, 103, 0, 117);
        assert_eq!(sent.len(), 6);
        assert_eq!(sent[0][..6], [0, 0xA1, 1, 0x80, 1, 0]);
        assert!((1..6).all(|n| sent[n][..5] == [0, 0xA1, n as u8 + 1, 0, 0]));
        assert_eq!(places(&sent, 4), [(5, 38, 1), (5, 50, 2), (5, 62, 3)]);
        // Pyro: light after light. 20 * 3 = 60 starts the second report.
        let sent = one(0x314C, 103, 0, 20);
        assert_eq!((sent.len(), sent[0][3], sent[0][4]), (6, 0x7A, 1));
        assert_eq!(places(&sent, 4), [(1, 5, 1), (1, 6, 2), (1, 7, 3)]);
        // Vulcan II TKL Pro: 91 lights, so green is at 1 + 91 = 92 and blue at 183.
        let sent = one(0x5001, 103, 0, 1);
        assert_eq!((sent.len(), sent[0][3], sent[0][4]), (5, 0x40, 1));
        assert_eq!(places(&sent, 4), [(0, 6, 1), (1, 37, 2), (3, 8, 3)]);
        // Magma: one report, and its length is a single byte.
        let sent = one(0x3124, 120, 0, 4);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][..4], [0, 0xA1, 1, 64]);
        assert_eq!(places(&sent, 3), [(0, 8, 1), (0, 13, 2), (0, 18, 3)]);
    }

    #[test]
    fn the_vulcan_two() {
        assert_eq!(one(0x2F4E, 103, 1, 2).len(), 7);
        // The Max lights both lights under F1, 13 and 137: 39, and 411 = 6 * 60 + 51.
        let sent = one(0x2EE2, 103, 0, 13);
        assert_eq!((sent.len(), sent[0][3], sent[0][4]), (9, 0x37, 2));
        assert_eq!(places(&sent, 4), [(0, 44, 1), (0, 45, 2), (0, 46, 3), (6, 56, 1), (6, 57, 2), (6, 58, 3)]);
        assert_eq!(start(0x2EE2, 103, 6).1.spots().len(), 127);
        // The Mini keeps the small end first: 345 = 0159.
        let sent = one(0x2F09, 130, 0, 76);
        assert_eq!((sent.len(), sent[0][3], sent[0][4]), (6, 0x59, 1));
        // 76 * 3 = 228 = 3 * 60 + 48.
        assert_eq!(places(&sent, 4), [(3, 53, 1), (3, 54, 2), (3, 55, 3)]);
    }

    #[test]
    fn nothing_is_stored_and_errors_are_told() {
        for m in MODELS {
            // Silent, so it is taken for an American one and never says that it is ready.
            let (t, wire) = twin(|_, _| vec![]);
            let mut k = open(wire, m, &Seen::default(), &[]).unwrap();
            assert_eq!(t.lock().unwrap().paused, Duration::from_millis(2500));
            k.show(&[[0xFF; 3]; 300]).unwrap();
            for (way, r) in &t.lock().unwrap().log {
                assert!(match way {
                    Way::Feature => [[0x15, 0, 1], [0x0E, 5, 1]].contains(&[r[0], r[1], r[2]]),
                    Way::OtherWrite => r.len() == 65 && r[0] == 0,
                    _ => false,
                });
            }
            // Short and wrong answers don't hurt.
            t.lock().unwrap().answers.extend([vec![], vec![0xFF], vec![0xFF; 64]]);
            k.show(&[[1; 3]]).unwrap();
            t.lock().unwrap().gone = true;
            assert!(k.show(&[[1; 3]]).is_err() && k.release().is_err());
        }
    }
}
