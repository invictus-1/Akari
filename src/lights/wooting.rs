//! Wooting keyboards with firmware 2 or newer.
//!
//! How they talk is from the OpenRGB project: WootingV2KeyboardController.cpp and
//! WootingV3KeyboardController.cpp by Dr_No and diogotr7,
//! SPDX-License-Identifier: GPL-2.0-or-later. That newer firmware has another number for its commands is
//! from Wooting's own wooting-rgb-sdk (wooting-usb.c), and an 80HE says so itself.

use super::descriptor::{Kind, parse};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

/// The keyboard always gets the picture of the largest model, 6 rows of 21.
const ROWS: usize = 6;
const COLUMNS: usize = 21;
const COLORS: u8 = 11;
const RESET: u8 = 32;
const START: u8 = 33;

pub struct Wooting {
    wire: AnyWire,
    rows: usize,
    columns: usize,
    /// The message that carries the colors: its number, and its length with the number in front.
    message: (u8, usize),
    /// Firmware 2.12 and newer.
    newer: bool,
}

impl Wooting {
    /// `product` is its USB number, whose last digit only says which gamepad it plays.
    pub fn open(wire: AnyWire, product: u16, newer: bool, about: &[u8]) -> Result<Self, String> {
        let (rows, columns) = match product & 0xFFF0 {
            0x1100 | 0x1400 => (6, 17),
            0x1300..=0x1340 => (5, 14),
            0x1510 => (5, 7),
            _ => (ROWS, COLUMNS),
        };
        let message = if newer { fitting(about).unwrap_or((4, 2046)) } else { (0, 257) };
        let mut me = Self { wire, rows, columns, message, newer };
        // Some newer firmware may not know this message; the colors tell whether it works.
        let started = me.command(START);
        me.wire.pause(Duration::from_millis(50));
        if !newer {
            started?;
        }
        Ok(me)
    }

    fn command(&mut self, command: u8) -> Result<(), String> {
        // Newer firmware has a number for this message too, as for the colors.
        let (number, word) = if self.newer { (1, 0xD1) } else { (0, 0xD0) };
        self.wire.set_feature(&[number, word, 0xDA, command, 0, 0, 0, 0])
    }
}

/// Newer keyboards take the same message in several lengths, each with its own number, and which
/// numbers there are depends on the firmware. This is the shortest one all colors fit into.
fn fitting(about: &[u8]) -> Option<(u8, usize)> {
    let mut lengths = std::collections::BTreeMap::<u8, usize>::new();
    for f in parse(about).iter().filter(|f| f.kind == Kind::Output) {
        let l = lengths.entry(f.report).or_default();
        *l = (*l).max(1 + (f.at + f.bits).div_ceil(8));
    }
    lengths.into_iter().filter(|(_, l)| (4 + 2 * ROWS * COLUMNS..=4096).contains(l)).min_by_key(|(_, l)| *l)
}

impl Light for Wooting {
    /// Every place of the grid; where there is no key, nothing lights up.
    fn spots(&self) -> Vec<(f32, f32)> {
        let (r, c) = (self.rows, self.columns);
        (0..r).flat_map(|y| (0..c).map(move |x| (x as f32 / (c - 1) as f32, y as f32 / (r - 1) as f32))).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut m = vec![0; self.message.1];
        m[..4].copy_from_slice(&[self.message.0, if self.newer { 0xD1 } else { 0xD0 }, 0xDA, COLORS]);
        for (i, c) in colors.iter().take(self.rows * self.columns).enumerate() {
            let at = 4 + 2 * (i / self.columns * COLUMNS + i % self.columns);
            let [r, g, b] = c.map(|v| v as u16);
            m[at..at + 2].copy_from_slice(&((r & 0xF8) << 8 | (g & 0xFC) << 3 | b >> 3).to_le_bytes());
        }
        self.wire.write(&m)
    }

    /// Its own lighting comes back.
    fn release(&mut self) -> Result<(), String> {
        self.command(RESET)
    }
}
