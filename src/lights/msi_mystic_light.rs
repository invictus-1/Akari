//! MSI mainboards with Mystic Light over USB.
//!
//! How they talk is from the OpenRGB project: MSIMotherboard185Controller.cpp and
//! MSIMotherboard162Controller.cpp by T-bond and Dr_No, after the mystic-why project by Aleksandr
//! Garashchenko, MSIMotherboard112Controller.cpp by thombo, MSIMotherboardCommon.h and
//! MSIMotherboardControllerDetect.cpp, SPDX-License-Identifier: GPL-2.0-or-later. The newest boards
//! talk as in `msi_mystic_light_761`.
//!
//! The last byte of the message 0x52 saves the lights in the board; here it is always 0. Boards
//! OpenRGB marks as untested, or without a way to set lights directly, are left out.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, msi_mystic_light_761, rows};
use std::time::{Duration, Instant};

/// Newer boards share these numbers; which board it is stands at the start of its serial number.
const COMMON: (u16, u16) = (0x0DB0, 0x0076);

#[rustfmt::skip]
const NUMBERS: [u16; 103] = [
    0x1720, 0x7B12, 0x7B16, 0x7B17, 0x7B18, 0x7B50, 0x7B85, 0x7B92, 0x7B93, 0x7C02, 0x7C34, 0x7C35, 0x7C36, 0x7C37, 0x7C56,
    0x7C60, 0x7C67, 0x7C71, 0x7C73, 0x7C75, 0x7C77, 0x7C79, 0x7C80, 0x7C81, 0x7C82, 0x7C84, 0x7C87, 0x7C90, 0x7C91, 0x7C92,
    0x7C94, 0x7C95, 0x7C98, 0x7D03, 0x7D06, 0x7D07, 0x7D08, 0x7D09, 0x7D13, 0x7D14, 0x7D15, 0x7D17, 0x7D18, 0x7D19, 0x7D20,
    0x7D25, 0x7D27, 0x7D28, 0x7D29, 0x7D30, 0x7D31, 0x7D32, 0x7D33, 0x7D36, 0x7D37, 0x7D38, 0x7D40, 0x7D41, 0x7D42, 0x7D43,
    0x7D46, 0x7D50, 0x7D51, 0x7D52, 0x7D53, 0x7D54, 0x7D59, 0x7D67, 0x7D69, 0x7D70, 0x7D73, 0x7D74, 0x7D75, 0x7D76, 0x7D77,
    0x7D78, 0x7D86, 0x7D89, 0x7D90, 0x7D91, 0x7D93, 0x7D96, 0x7D97, 0x7D98, 0x7D99, 0x7E01, 0x7E03, 0x7E06, 0x7E07, 0x7E09,
    0x7E10, 0x7E20, 0x7E30, 0x7E32, 0x7E34, 0x7E59, 0x7E66, 0x7E70, 0x7E76, 0x7E80, 0x7E81, 0x7E86, 0xB926,
];

const fn model(vendor: u16, product: u16, page: u16, usage: u16) -> Model {
    Model { vendor, product, interface: None, page: Some(page), usage: Some(usage), name: "MSI mainboard", kind: 0 }
}

const MODELS: [Model; NUMBERS.len() + 2] = {
    let mut all = [model(COMMON.0, COMMON.1, 0x0001, 0x00); NUMBERS.len() + 2];
    all[1] = model(COMMON.0, COMMON.1, 0xFF00, 0x01);
    let mut i = 0;
    while i < NUMBERS.len() {
        all[i + 2] = model(0x1462, NUMBERS[i], 0x0001, 0x00);
        i += 1;
    }
    all
};

pub const FAMILY: Family = Family { models: &MODELS, open };

// What a board can have: two plain headers, three headers for strips and fans with many colors (the
// third is the Corsair one on some), two light pipes, and lights on the board itself.
const RGB1: u8 = 1;
const RGB2: u8 = 2;
const RAIN1: u8 = 4;
const RAIN2: u8 = 8;
const RAIN3: u8 = 16;
const PIPE1: u8 = 32;
const PIPE2: u8 = 64;
const BOARD: u8 = 128;
const RAIN12: u8 = RAIN1 | RAIN2;
const RGB12: u8 = RGB1 | RGB2;

/// Boards that take every light by itself: how many lights the board, its two pipes and its plain
/// headers have in the message, what of it there is, and which boards.
#[rustfmt::skip]
const SINGLE: &[([u8; 4], u8, &[u16])] = &[
    ([6, 0, 0, 1], RGB1 | RAIN12 | BOARD, &[0x7C56, 0x7C75, 0x7D93]),
    ([6, 0, 0, 1], RGB1 | RAIN12 | RAIN3, &[0x7C60, 0x7D13, 0x7D28]),
    ([6, 0, 0, 1], RGB1 | RAIN1, &[0x7C67, 0x7C82, 0x7C98, 0x7D14]),
    ([6, 6, 0, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | BOARD, &[0x7C71]),
    ([6, 4, 0, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | BOARD, &[0x7C73, 0x7C90]),
    ([0, 0, 0, 0], RAIN12, &[0x7C77]),
    ([6, 0, 0, 2], RGB12 | RAIN12 | BOARD, &[0x7C79, 0x7C80, 0x7C02, 0x7C81, 0x7C91, 0x7C95, 0x7D08, 0x7D15, 0x7D53, 0x7D54]),
    ([6, 0, 0, 2], RGB12 | RAIN12, &[0x7C87, 0x7D41]),
    ([6, 0, 0, 0], RAIN1, &[0x7C92, 0x7D29, 0x7E03]),
    ([6, 0, 0, 1], RGB1 | RAIN12, &[0x7C94, 0x7D99]),
    ([0, 15, 18, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | PIPE2, &[0x7D03]),
    ([4, 4, 0, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | BOARD, &[0x7D06]),
    ([4, 5, 0, 2], RGB12 | RAIN12 | PIPE1 | BOARD, &[0x7D07]),
    ([6, 0, 0, 2], RGB1 | RAIN12, &[0x7D09, 0x7D17, 0x7D25, 0x7D37, 0x7D42, 0x7D97]),
    ([6, 0, 0, 2], RGB1 | RAIN1, &[0x7D18, 0x7D19, 0x7D20, 0x7D33, 0x7D36]),
    ([6, 0, 0, 2], RGB1 | RAIN12 | RAIN3, &[0x7D27, 0x7D51]),
    ([6, 6, 0, 2], RGB1 | RAIN12 | RAIN3 | PIPE1 | BOARD, &[0x7D30]),
    ([4, 8, 0, 2], RGB1 | RAIN12 | RAIN3 | PIPE1 | BOARD, &[0x7D31]),
    ([1, 0, 0, 1], RGB1 | RAIN12 | RAIN3, &[0x7D32, 0x7D91, 0x7E25]),
    ([0, 0, 0, 1], RGB1 | RAIN12 | RAIN3, &[0x7D38]),
    ([0, 0, 0, 1], RGB1 | RAIN1, &[0x7D40]),
    ([0, 0, 0, 2], RGB1 | RAIN12, &[0x7D43, 0x7D59, 0x7E06]),
    ([0, 1, 1, 0], RGB1 | RAIN12, &[0x7D46]),
    ([6, 12, 0, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | BOARD, &[0x7D50]),
    ([6, 14, 0, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | BOARD, &[0x7D52]),
    ([0, 0, 0, 1], RGB1 | RAIN12, &[0x7D67, 0x7D90, 0x7D98, 0x7E01]),
    ([9, 2, 4, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | PIPE2 | BOARD, &[0x7D69]),
    ([0, 6, 0, 1], RGB1 | RAIN12 | RAIN3 | PIPE1, &[0x7D70, 0x7D74, 0x7D89]),
    ([1, 0, 0, 0], RAIN1, &[0x7D73]),
    ([0, 0, 0, 2], RGB12 | RAIN12, &[0x7D75, 0x7D76, 0x7D77, 0x7D78, 0x7D96, 0x7E12, 0x0076, 0x7E16, 0x7E24, 0x7E26, 0x7E27, 0x7E30]),
    ([0, 18, 4, 1], RGB1 | RAIN12 | RAIN3 | PIPE1 | PIPE2, &[0x7D86]),
    ([0, 0, 0, 2], RGB1 | RAIN12 | RAIN3, &[0x7E07]),
    ([0, 0, 0, 0], RAIN12 | RAIN3, &[0x7E09]),
    ([0, 6, 0, 2], RGB12 | RAIN12 | PIPE1, &[0x7E10]),
];

/// Boards that take one color for each part. Their Corsair header is left out: its place in the
/// message has another form, and the way the colors would go into it looks wrong.
const WHOLE: &[(u16, u8)] = &[
    (0x7B93, RGB1 | RAIN12 | PIPE1 | BOARD),
    (0x7C34, RGB1 | RAIN12 | PIPE1 | PIPE2),
    (0x7C35, RGB1 | RAIN12 | PIPE1),
    (0x7C36, RGB1 | RAIN12 | PIPE1 | BOARD),
    (0x7C37, RGB12 | RAIN12 | BOARD),
    (0x7C84, RGB12 | RAIN12 | BOARD),
    (0x7E28, RGB12 | RAIN12 | PIPE1 | PIPE2 | BOARD),
];

const NAMES: [(u8, &str); 8] = [
    (RGB1, "JRGB1"),
    (RGB2, "JRGB2"),
    (RAIN1, "JRAINBOW1"),
    (RAIN2, "JRAINBOW2"),
    (RAIN3, "JRAINBOW3 or JCORSAIR"),
    (PIPE1, "Pipe 1"),
    (PIPE2, "Pipe 2"),
    (BOARD, "Board"),
];

const SETUP: u8 = 0x52;
const COLORS: u8 = 0x53;
const ANSWER: Duration = Duration::from_millis(500);
/// Between the messages of a board with long strips.
const PAUSE: Duration = Duration::from_millis(13);
/// Lights in one message.
const ROOM: usize = 240;
/// Until the person says how long their strip is.
const USUAL: usize = 40;
/// The three headers for strips: how many lights each has room for when all share one message, and
/// how many the board can do when each gets its own.
const SHARED: [usize; 3] = [40, 40, 120];
const ALONE: [usize; 3] = [200, 240, 240];
/// A picture that stays the same is told again only this often.
const REMIND: Duration = Duration::from_secs(1);

fn open(mut wire: AnyWire, model: &Model, seen: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let number = if (model.vendor, model.product) == COMMON {
        seen.serial.get(..4).and_then(|s| u16::from_str_radix(s, 16).ok()).ok_or("doesn't say which board it is")?
    } else {
        model.product
    };
    // How long its settings are says how it talks.
    let now = wire.get_feature(SETUP, 200).unwrap_or_default();
    match now.len() {
        185 | 186 => {
            if let Some((counts, has, _)) = SINGLE.iter().find(|b| b.2.contains(&number)) {
                if number == 0x7C56 && version(&mut wire)? < 6 {
                    return Err("its firmware is too old".into());
                }
                Ok(Box::new(Single::new(wire, *counts, *has)))
            } else if let Some((_, has)) = WHOLE.iter().find(|b| b.0 == number) {
                Ok(Box::new(Whole::newest(wire, *has, number == 0x7E28)))
            } else {
                Err(format!("a board we don't know: {number:04X}"))
            }
        }
        162 | 163 => Ok(Box::new(Whole::of_162(wire, &now[..162], number))),
        112 | 113 => Ok(Box::new(Whole::of_112(wire))),
        _ => msi_mystic_light_761::open(wire, number),
    }
}

/// The version of the firmware, 0x15 for 1.5.
fn version(wire: &mut AnyWire) -> Result<u8, String> {
    let mut m = [0xCC; 64];
    (m[0], m[1]) = (0x01, 0xB0);
    wire.write(&m)?;
    match wire.read(ANSWER)? {
        Some(a) if a.len() > 2 => Ok(a[2]),
        _ => Err("doesn't say its firmware".into()),
    }
}

/// One part in the message 0x52: what it does, its first color, how fast and bright, its second
/// color, and what goes with it.
fn part(does: u8, bright: u8, with: u8) -> [u8; 10] {
    [does, 0, 0, 0, bright, 0, 0, 0, with, 0]
}

/// The message that lets a board take its lights one by one. With `long` strips each header gets a
/// message of its own, otherwise all follow the board's.
fn start_single(has: u8, long: bool) -> Vec<u8> {
    let strip = |n: usize, bit: u8, with: u8| {
        let alone = long && has & bit != 0;
        let mut p = part(if alone { 0x25 } else { 1 }, 0x29, with).to_vec();
        p.push(if alone { ALONE[n] } else { SHARED[n] } as u8);
        p
    };
    let mut m = vec![SETUP];
    m.extend(part(1, 0x08, 0x80));
    m.extend(part(1, 0x2A, 0x80).repeat(2));
    m.extend(strip(0, RAIN1, 0x80));
    m.extend(strip(1, RAIN2, 0x80));
    m.extend(strip(2, RAIN3, 0x82));
    m.extend(part(1, 0x28, 0x80));
    m.extend(part(0x25, 0xA9, if long { 0xB1 } else { 0xBF }));
    m.extend(part(1, 0x28, 0x80).repeat(9));
    m.extend(part(1, 0x2A, 0x80));
    m.push(0);
    m
}

struct Single {
    wire: AnyWire,
    has: u8,
    zones: Vec<Zone>,
    /// For each part: where its lights begin in the shared message, and which strip it is.
    places: Vec<(usize, Option<usize>)>,
    /// How the board was told to listen.
    long: Option<bool>,
    sent: Option<(Vec<Vec<Color>>, Instant)>,
}

impl Single {
    fn new(wire: AnyWire, counts: [u8; 4], has: u8) -> Self {
        let [board, pipe1, pipe2, plain] = counts.map(|c| c as usize);
        let plain_at = board + pipe1 + pipe2;
        let strips = plain_at + plain;
        let (mut zones, mut places) = (vec![], vec![]);
        for (bit, name) in NAMES {
            let (at, most, strip) = match bit {
                RGB1 => (plain_at, 1, None),
                RGB2 => (plain_at + 1, 1, None),
                RAIN1 => (strips, ALONE[0], Some(0)),
                RAIN2 => (strips + SHARED[0], ALONE[1], Some(1)),
                RAIN3 => (strips + SHARED[0] + SHARED[1], ALONE[2], Some(2)),
                PIPE1 => (board, pipe1, None),
                PIPE2 => (board + pipe1, pipe2, None),
                _ => (0, board, None),
            };
            if has & bit != 0 && most > 0 {
                zones.push(Zone { name: name.into(), count: if strip.is_some() { USUAL } else { most }, most, group: 1 });
                places.push((at, strip));
            }
        }
        Self { wire, has, zones, places, long: None, sent: None }
    }

    fn send(&mut self, what: [u8; 2], lights: &[Color]) -> Result<(), String> {
        let mut m = vec![COLORS, 0x25, what[0], what[1], 0];
        m.extend(lights.iter().flatten());
        self.wire.set_feature(&m)
    }
}

impl Light for Single {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        let all: Vec<Vec<Color>> = self.zones.iter().map(|z| rest.by_ref().take(z.count).collect()).collect();
        if self.sent.as_ref().is_some_and(|(c, at)| *c == all && at.elapsed() < REMIND) {
            return Ok(());
        }
        self.sent = None;
        let long = all.iter().zip(&self.places).any(|(c, (_, strip))| strip.is_some_and(|n| c.len() > SHARED[n]));
        if self.long != Some(long) {
            self.long = None;
            self.wire.set_feature(&start_single(self.has, long))?;
            self.long = Some(long);
        }
        let mut shared = [[0; 3]; ROOM];
        for (c, (at, strip)) in all.iter().zip(self.places.clone()) {
            match strip {
                Some(n) if long => {
                    let mut own = [[0; 3]; ROOM];
                    own[..c.len()].copy_from_slice(c);
                    self.send([[4, 0], [4, 1], [5, 0]][n], &own)?;
                    self.wire.pause(PAUSE);
                }
                _ => shared[at..at + c.len()].copy_from_slice(c),
            }
        }
        self.send([6, 0], &shared)?;
        self.sent = Some((all, Instant::now()));
        Ok(())
    }
}

/// A board that gets its whole settings with each picture: every part steady in its color.
struct Whole {
    wire: AnyWire,
    settings: Vec<u8>,
    zones: Vec<Zone>,
    /// Where the part, or the parts, of each light begin in the settings.
    places: Vec<Vec<usize>>,
    sent: Option<(Vec<Color>, Instant)>,
}

impl Whole {
    fn new(wire: AnyWire, settings: Vec<u8>, parts: Vec<(&str, Vec<Vec<usize>>)>) -> Self {
        let zones = parts.iter().map(|(name, l)| Zone { name: name.to_string(), count: l.len(), most: l.len(), group: 1 }).collect();
        Self { wire, settings, zones, places: parts.into_iter().flat_map(|p| p.1).collect(), sent: None }
    }

    /// `moved`: the newest of them has two parts in other places.
    fn newest(wire: AnyWire, has: u8, moved: bool) -> Self {
        let plain = part(1, 0x28, 0x80);
        let mut m = vec![SETUP];
        m.extend(plain.repeat(3));
        for _ in 0..2 {
            m.extend(plain);
            m.push(100);
        }
        m.extend([1, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0]);
        m.extend(part(1, 0, 0));
        m.extend(plain.repeat(11));
        m.push(0);
        let place = |bit: u8| -> Vec<Vec<usize>> {
            match bit {
                RGB1 => vec![vec![1]],
                RGB2 => vec![vec![if moved { 134 } else { 174 }]],
                RAIN1 => vec![vec![31]],
                RAIN2 => vec![vec![42]],
                PIPE1 => vec![vec![11]],
                PIPE2 => vec![vec![21]],
                _ => [84, 94, 104, 114, 124, if moved { 64 } else { 134 }].map(|at| vec![at]).to_vec(),
            }
        };
        let parts = NAMES.iter().filter(|(bit, _)| has & bit != 0).map(|(bit, name)| (*name, place(*bit))).collect();
        Self::new(wire, m, parts)
    }

    fn of_162(wire: AnyWire, now: &[u8], number: u16) -> Self {
        let (lights, has) = match number {
            0x7B18 => (6, RGB12 | RAIN1 | BOARD),
            0x7B50 => (6, RGB12 | RAIN12 | BOARD),
            0x7B85 => (7, RGB12 | RAIN1 | RAIN3 | BOARD),
            0xB926 => (3, RAIN1 | BOARD),
            _ => (10, RGB12 | RAIN1 | RAIN3 | BOARD),
        };
        let place = |bit: u8| -> Vec<Vec<usize>> {
            match bit {
                RGB1 => vec![vec![1]],
                RGB2 => vec![vec![151]],
                RAIN1 => vec![vec![11]],
                RAIN2 => vec![vec![141]],
                RAIN3 => vec![vec![21]],
                // The first light is also the board as a whole.
                _ => (0..lights).map(|i| if i == 0 { vec![41, 51] } else { vec![51 + 10 * i] }).collect(),
            }
        };
        let parts: Vec<_> = NAMES.iter().filter(|(bit, _)| has & bit != 0).map(|(bit, name)| (*name, place(*bit))).collect();
        let mut m = now.to_vec();
        (m[0], m[161]) = (SETUP, 0);
        for &at in parts.iter().flat_map(|p| &p.1).flatten() {
            (m[at], m[at + 4], m[at + 8], m[at + 9]) = (1, 0x28, (m[at + 8] | 0x80) & !1, 0);
        }
        Self::new(wire, m, parts)
    }

    fn of_112(wire: AnyWire) -> Self {
        let (plain, off) = (part(1, 0x28, 0x80), part(1, 0, 0));
        let mut m = vec![SETUP];
        m.extend(plain.repeat(2));
        m.extend(off.repeat(2));
        m.extend(plain.repeat(7));
        m.push(0);
        let board = (0..6).map(|i| vec![51 + 10 * i]).collect();
        Self::new(wire, m, vec![("JRGB1", vec![vec![1]]), ("JRAINBOW1", vec![vec![11]]), ("Board", board)])
    }
}

impl Light for Whole {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut all = colors.to_vec();
        all.resize(self.places.len(), [0; 3]);
        if self.sent.as_ref().is_some_and(|(c, at)| *c == all && at.elapsed() < REMIND) {
            return Ok(());
        }
        self.sent = None;
        for (c, places) in all.iter().zip(&self.places) {
            for &at in places {
                self.settings[at + 1..at + 4].copy_from_slice(c);
                self.settings[at + 5..at + 8].copy_from_slice(c);
            }
        }
        self.wire.set_feature(&self.settings)?;
        self.sent = Some((all, Instant::now()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::set_counts;
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    /// A board whose settings are `len` bytes long, all 0x11, as it would answer.
    fn start(number: u16, len: usize, serial: &str) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(|_, _| vec![]);
        let mut now = vec![0x11; len];
        now[0] = SETUP;
        t.lock().unwrap().answers.push_back(now);
        if number == 0x7C56 {
            t.lock().unwrap().answers.push_back(vec![1, 0x5A, 0x15, 0]);
        }
        let model = MODELS.iter().find(|m| m.product == number).unwrap();
        (t, open(wire, model, &Seen { serial: serial.into(), ..Default::default() }, &[]))
    }

    #[test]
    fn every_listed_board_is_a_board_of_the_right_length() {
        for (counts, has, boards) in SINGLE {
            let [board, pipe1, pipe2, plain] = counts.map(|c| c as usize);
            assert!(board + pipe1 + pipe2 + plain + 200 <= ROOM);
            for &b in *boards {
                let common = !NUMBERS.contains(&b);
                let (_, l) = if common { start(0x0076, 185, &format!("{b:04X}12345")) } else { start(b, 185, "") };
                let strips = (has & (RAIN1 | RAIN2 | RAIN3)).count_ones() as usize;
                let fixed = (has & RGB12).count_ones() as usize + [(PIPE1, pipe1), (PIPE2, pipe2), (BOARD, board)].iter().filter(|(b, _)| has & b != 0).map(|(_, n)| n).sum::<usize>();
                assert_eq!(l.unwrap().spots().len(), strips * USUAL + fixed, "{b:04X}");
            }
        }
    }

    #[test]
    fn short_strips_share_one_message() {
        // B550 GAMING CARBON WIFI: 6 lights on the board, 4 in the pipe, one plain header.
        let (t, l) = start(0x7C90, 185, "");
        let mut l = l.unwrap();
        // JRGB1, three strips of 40, the pipe, the board.
        assert_eq!(l.spots().len(), 1 + 120 + 4 + 6);
        let colors: Vec<Color> = (0..131).map(|i| [i, 1, 2]).collect();
        l.show(&colors).unwrap();
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Feature);
        assert_eq!(sent.len(), 2);
        let m = sent[0];
        assert_eq!(m.len(), 185);
        assert_eq!(m[..11], [0x52, 1, 0, 0, 0, 0x08, 0, 0, 0, 0x80, 0]);
        assert_eq!(m[11..31], [1, 0, 0, 0, 0x2A, 0, 0, 0, 0x80, 0].repeat(2));
        assert_eq!(m[31..53], [1, 0, 0, 0, 0x29, 0, 0, 0, 0x80, 0, 40].repeat(2));
        assert_eq!(m[53..64], [1, 0, 0, 0, 0x29, 0, 0, 0, 0x82, 0, 120]);
        assert_eq!(m[64..74], [1, 0, 0, 0, 0x28, 0, 0, 0, 0x80, 0]);
        assert_eq!(m[74..84], [0x25, 0, 0, 0, 0xA9, 0, 0, 0, 0xBF, 0]);
        assert_eq!(m[84..174], [1, 0, 0, 0, 0x28, 0, 0, 0, 0x80, 0].repeat(9));
        assert_eq!(m[174..], [1, 0, 0, 0, 0x2A, 0, 0, 0, 0x80, 0, 0]);
        let m = sent[1];
        assert_eq!((m.len(), &m[..5]), (725, &[0x53, 0x25, 0x06, 0, 0][..]));
        let light = |i: usize| m[5 + 3 * i];
        // Board 0-5, pipe 6-9, header 10, strips from 11, 51 and 91.
        assert_eq!([light(0), light(5), light(6), light(9), light(10)], [125, 130, 121, 124, 0]);
        assert_eq!([light(11), light(50), light(51), light(90), light(91), light(130), light(131)], [1, 40, 41, 80, 81, 120, 0]);
    }

    #[test]
    fn long_strips_get_messages_of_their_own() {
        // B550M MORTAR: one plain header, two strips, 6 places for the board that has no lights.
        let (t, l) = start(0x7C94, 186, "");
        let mut l = l.unwrap();
        set_counts(&mut *l, &[1, 500, 10]);
        assert_eq!(l.spots().len(), 1 + 200 + 10);
        let mut colors = vec![[7, 8, 9]; 211];
        (colors[0], colors[200], colors[201]) = ([1, 2, 3], [4, 5, 6], [10, 11, 12]);
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Feature);
        assert_eq!(sent.len(), 4);
        assert_eq!((sent[0][31], sent[0][41], sent[0][42], sent[0][52], sent[0][53], sent[0][63]), (0x25, 200, 0x25, 240, 1, 120));
        assert_eq!((sent[0][82], sent[0][184]), (0xB1, 0));
        assert!(sent[1..].iter().all(|m| m.len() == 725));
        assert_eq!(sent[1][..8], [0x53, 0x25, 0x04, 0, 0, 7, 8, 9]);
        assert_eq!(sent[1][5 + 199 * 3..5 + 201 * 3], [4, 5, 6, 0, 0, 0]);
        assert_eq!(sent[2][..8], [0x53, 0x25, 0x04, 1, 0, 10, 11, 12]);
        assert_eq!(sent[3][..5], [0x53, 0x25, 0x06, 0, 0]);
        assert_eq!(sent[3][5 + 6 * 3..5 + 8 * 3], [1, 2, 3, 0, 0, 0]);
        assert_eq!(t.paused, PAUSE * 2);
    }

    #[test]
    fn a_board_with_one_color_for_each_part() {
        // X570 GAMING PLUS: two plain headers, two strips, 6 lights on the board.
        let (t, l) = start(0x7C37, 185, "");
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 10);
        l.show(&(1..=10).map(|i| [i, 20, 30]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Feature);
        assert_eq!((sent.len(), sent[0].len()), (1, 185));
        let m = sent[0];
        for (at, color) in [(1, 1), (174, 2), (31, 3), (42, 4), (84, 5), (94, 6), (104, 7), (114, 8), (124, 9), (134, 10)] {
            assert_eq!(m[at..at + 10], [1, color, 20, 30, 0x28, color, 20, 30, 0x80, 0], "at {at}");
        }
        assert_eq!((m[0], m[41], m[52], m[184]), (0x52, 100, 100, 0));
        assert_eq!(m[53..74], [1, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // A newer board has two parts elsewhere.
        let (t, l) = start(0x0076, 185, "7E28ABC");
        l.unwrap().show(&(1..=12).map(|i| [i, 20, 30]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        let m = t.sent(Way::Feature)[0];
        assert_eq!((m[135], m[65], m[175], m[12], m[22]), (2, 12, 0, 5, 6));
    }

    #[test]
    fn older_boards_keep_what_we_dont_set() {
        // MAG Z390 TOMAHAWK: two plain headers, one strip, 6 lights.
        let (t, l) = start(0x7B18, 162, "");
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 9);
        l.show(&(1..=9).map(|i| [i, 20, 30]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        let m = t.sent(Way::Feature)[0];
        assert_eq!((m.len(), m[0], m[161]), (162, 0x52, 0));
        for (at, color) in [(1, 1), (151, 2), (11, 3), (41, 4), (51, 4), (61, 5), (71, 6), (81, 7), (91, 8), (101, 9)] {
            assert_eq!(m[at..at + 10], [1, color, 20, 30, 0x28, color, 20, 30, 0x90, 0], "at {at}");
        }
        assert!(m[21..41].iter().chain(&m[111..151]).all(|b| *b == 0x11));

        let (t, l) = start(0x7B16, 112, "");
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 8);
        l.show(&(1..=8).map(|i| [i, 20, 30]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        let m = t.sent(Way::Feature)[0];
        assert_eq!((m.len(), m[0], m[111]), (112, 0x52, 0));
        for (at, color) in [(1, 1), (11, 2), (51, 3), (61, 4), (71, 5), (81, 6), (91, 7), (101, 8)] {
            assert_eq!(m[at..at + 10], [1, color, 20, 30, 0x28, color, 20, 30, 0x80, 0], "at {at}");
        }
        assert_eq!(m[21..41], [1, 0, 0, 0, 0, 0, 0, 0, 0, 0].repeat(2));
        assert_eq!(m[41..51], [1, 0, 0, 0, 0x28, 0, 0, 0, 0x80, 0]);
    }

    #[test]
    fn strange_answers_send_nothing_and_a_pulled_plug_is_an_error() {
        for (number, len, serial) in [(0x0076, 185, ""), (0x0076, 185, "zz"), (0x0076, 185, "1234"), (0x0076, 185, "7C76"), (0x7B16, 185, ""), (0x7C90, 64, ""), (0x0076, 1, "7D75")] {
            let (t, l) = start(number, len, serial);
            assert!(l.is_err(), "{number:04X} {len} {serial}");
            assert!(t.lock().unwrap().log.is_empty());
        }
        for (number, len) in [(0x7C90, 185), (0x7C37, 185), (0x7B18, 162), (0x7B16, 112)] {
            let (t, l) = start(number, len, "");
            let mut l = l.unwrap();
            t.lock().unwrap().gone = true;
            assert!(l.show(&[[1; 3]; 9]).is_err());
        }
    }
}
