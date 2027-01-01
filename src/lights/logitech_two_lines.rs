//! Logitech keyboards that take their colors on a second line: G810, G610, G910, G512, G513, G410
//! and the G Pro keyboard.
//!
//! How they talk is from the OpenRGB project: LogitechHIDPP20Controller.cpp,
//! RGBController_LogitechHIDPP20.cpp and, for the keys' places, KeyboardLayoutManager.cpp,
//! SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! Questions and "show it now" go over the first line, colors over the second. The keyboard answers
//! everything on the first. Keys are painted without taking the keyboard over, as OpenRGB does: it
//! saw that doing so breaks the G810. So there is nothing to give back either.

use super::known::{Family, Model, Seen};
use super::logitech::{HidPp, No};
use super::{AnyWire, Color, Light, Wire};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const PAGE: u16 = 0xFF43;
const FIRST: u16 = 0x0602;
const SECOND: u16 = 0x0604;

const LIGHTS: u16 = 0x8080;
/// Goes along with every message, as in `logitech`, so the answers are known as ours.
const PAINT: u8 = 0x30 | 0x07;
const SHOW: u8 = 0x50;
/// So many lights fit into one message.
const PART: usize = 14;
const BUSY: u8 = 8;
/// How long an answer may take, and how long a silent keyboard is left alone.
const PATIENCE: Duration = Duration::from_millis(300);
const REST: Duration = Duration::from_secs(1);

const fn one(product: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x046D, product, interface: None, page: Some(PAGE), usage: Some(FIRST), name, kind }
}

const MODELS: &[Model] = &[
    one(0xC331, "Logitech G810", 0),
    one(0xC337, "Logitech G810", 0),
    one(0xC333, "Logitech G610", 0),
    one(0xC338, "Logitech G610", 0),
    one(0xC342, "Logitech G512", 1),
    one(0xC33C, "Logitech G512 or G513", 1),
    one(0xC32B, "Logitech G910 Orion Spark", 2),
    one(0xC335, "Logitech G910", 2),
    one(0xC339, "Logitech G Pro keyboard", 3),
    one(0xC330, "Logitech G410", 4),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// The keys every keyboard has, where they lie; 0: nothing there. The number pad starts at column
/// 17. 32 and 64 are keys that only some countries have.
#[rustfmt::skip]
const KEYS: [[u8; 21]; 6] = [
    [0x29, 0, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0, 0, 0, 0],
    [0x35, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x49, 0x4A, 0x4B, 0x53, 0x54, 0x55, 0x56],
    [0x2B, 0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x31, 0x4C, 0x4D, 0x4E, 0x5F, 0x60, 0x61, 0x57],
    [0x39, 0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x32, 0x28, 0, 0, 0, 0x5C, 0x5D, 0x5E, 0],
    [0xE1, 0x64, 0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0, 0xE5, 0, 0x52, 0, 0x59, 0x5A, 0x5B, 0x58],
    [0xE0, 0xE3, 0xE2, 0, 0, 0, 0x2C, 0, 0, 0, 0xE6, 0xE7, 0x65, 0xE4, 0x50, 0x51, 0x4F, 0, 0x62, 0x63, 0],
];

/// A light: what sort it is, and its number among those. Sort 1 are the keys.
type Name = (u8, u8);

struct Board {
    /// Without a number pad.
    small: bool,
    /// Rows above and columns left of the keys.
    above: usize,
    left: usize,
    rows: usize,
    /// What else has a light: row, column, name.
    more: &'static [(usize, usize, Name)],
}

/// In the order of `Model::kind`.
#[rustfmt::skip]
const BOARDS: [Board; 5] = [
    // Logo, num lock, caps lock, scroll lock, game mode, lighting, mute; play, stop, back, next.
    Board { small: false, above: 1, left: 0, rows: 7, more: &[
        (0, 0, (0x10, 1)), (0, 12, (0x40, 5)), (0, 13, (0x40, 3)), (0, 14, (0x40, 4)), (0, 16, (0x40, 2)), (0, 18, (0x40, 1)), (0, 19, (2, 0xE2)),
        (1, 17, (2, 0xCD)), (1, 18, (2, 0xB7)), (1, 19, (2, 0xB6)), (1, 20, (2, 0xB5)),
    ] },
    // Caps lock, game mode.
    Board { small: false, above: 0, left: 0, rows: 6, more: &[(0, 17, (0x40, 3)), (0, 18, (0x40, 2))] },
    // G6 to G9, logo, G1 to G5, name plate.
    Board { small: false, above: 1, left: 1, rows: 8, more: &[
        (0, 3, (4, 6)), (0, 4, (4, 7)), (0, 5, (4, 8)), (0, 6, (4, 9)), (1, 0, (0x10, 1)),
        (2, 0, (4, 1)), (3, 0, (4, 2)), (4, 0, (4, 3)), (5, 0, (4, 4)), (6, 0, (4, 5)), (7, 3, (0x10, 2)),
    ] },
    // Logo, caps lock, scroll lock, game mode, lighting.
    Board { small: true, above: 1, left: 0, rows: 7, more: &[
        (0, 0, (0x10, 1)), (0, 12, (0x40, 3)), (0, 13, (0x40, 4)), (0, 15, (0x40, 2)), (0, 16, (0x40, 1)),
    ] },
    // Of this sort it knows only these two.
    Board { small: true, above: 1, left: 0, rows: 7, more: &[(0, 15, (0x40, 2)), (0, 16, (0x40, 1))] },
];

impl Board {
    fn lights(&self) -> Vec<(Name, (f32, f32))> {
        let wide = if self.small { 17 } else { 21 };
        let place = |row: usize, column: usize| (column as f32 / (self.left + wide - 1) as f32, row as f32 / (self.rows - 1) as f32);
        let keys = KEYS.iter().enumerate().flat_map(|(y, row)| row[..wide].iter().enumerate().map(move |(x, k)| (y, x, *k)));
        let keys = keys.filter(|k| k.2 != 0).map(|(y, x, k)| ((1, k), place(y + self.above, x + self.left)));
        keys.chain(self.more.iter().map(|&(y, x, name)| (name, place(y, x)))).collect()
    }
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let board = BOARDS.get(model.kind as usize).ok_or("an unknown keyboard")?;
    let mut line = HidPp::new(wire, 0xFF);
    let place = line.find(LIGHTS)?;
    // Only Windows splits the device in two. Elsewhere one line takes everything.
    let second = line.wire.other(model.interface, Some(PAGE), Some(SECOND)).ok();
    let lights = board.lights();
    let sent = vec![None; lights.len()];
    Ok(Box::new(Keys { line, second, place, lights, sent, rest: None }))
}

struct Keys {
    line: HidPp,
    second: Option<AnyWire>,
    /// Where the lights are in its list of features.
    place: u8,
    lights: Vec<(Name, (f32, f32))>,
    sent: Vec<Option<Color>>,
    /// It didn't answer: no message before this.
    rest: Option<Instant>,
}

impl Keys {
    fn paint(&mut self, colors: &[Color]) -> Result<(), No> {
        // An answer that came too late would be taken for a new one.
        for _ in 0..64 {
            if self.line.wire.read(Duration::ZERO).map_err(No::Broken)?.is_none() {
                break;
            }
        }
        let want: Vec<Color> = (0..self.lights.len()).map(|i| colors.get(i).copied().unwrap_or_default()).collect();
        // The same picture again: a key may have missed it, so all of them get it once more.
        let all = self.sent.iter().zip(&want).all(|(s, w)| *s == Some(*w));
        let mut of = BTreeMap::<u8, Vec<[u8; 4]>>::new();
        for (i, ((sort, key), _)) in self.lights.iter().enumerate() {
            if all || self.sent[i] != Some(want[i]) {
                let [r, g, b] = want[i];
                of.entry(*sort).or_default().push([*key, r, g, b]);
            }
        }
        for (sort, keys) in of {
            for part in keys.chunks(PART) {
                let mut m = [0; 64];
                m[..8].copy_from_slice(&[0x12, 0xFF, self.place, PAINT, 0, sort, 0, part.len() as u8]);
                m[8..8 + 4 * part.len()].copy_from_slice(part.as_flattened());
                self.tell(&m)?;
            }
        }
        self.line.ask(self.place, SHOW, &[])?;
        self.sent = want.into_iter().map(Some).collect();
        Ok(())
    }

    /// Sends one message and waits for its answer: without that the keyboard loses some.
    fn tell(&mut self, m: &[u8; 64]) -> Result<(), No> {
        for _ in 0..25 {
            self.second.as_mut().unwrap_or(&mut self.line.wire).write(m).map_err(No::Broken)?;
            // Any other refusal is about a key it doesn't have. The rest is shown anyway.
            if self.answer()? != BUSY {
                return Ok(());
            }
            self.line.wire.pause(Duration::from_millis(10));
        }
        Err(No::Refused("the keyboard stays busy".into()))
    }

    /// The error number, 0 if all is well.
    fn answer(&mut self) -> Result<u8, No> {
        let until = Instant::now() + PATIENCE;
        // It also tells of keys being pressed: those messages are skipped.
        for _ in 0..64 {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let Some(m) = self.line.wire.read(left).map_err(No::Broken)? else { break };
            match m[..] {
                [0x10..=0x12, 0xFF, place, PAINT, ..] if place == self.place => return Ok(0),
                [0x10..=0x12, 0xFF, 0xFF | 0x8F, place, PAINT, error, ..] if place == self.place => return Ok(error),
                _ => {}
            }
        }
        Err(No::Refused("the keyboard doesn't answer".into()))
    }
}

impl Light for Keys {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.lights.iter().map(|l| l.1).collect()
    }

    fn ready(&self) -> bool {
        self.rest.is_none_or(|t| Instant::now() >= t)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.rest = None;
        match self.paint(colors) {
            Err(No::Broken(e)) => Err(e),
            Err(No::Refused(_)) => {
                self.sent.fill(None);
                self.rest = Some(Instant::now() + REST);
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

    const HERE: u8 = 0x0C;

    /// A made-up keyboard. It refuses colors with this error number; 0: takes them, 0xFF: silent.
    fn plug(product: u16, error: Arc<AtomicU8>) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(move |way, m| {
            let pressed = vec![1, 0, 0, 4, 0, 0, 0];
            match (way, m[0], m.len(), m[2], m[3]) {
                (Way::Write, 0x11, 20, 0, 7) => vec![pressed, vec![0x11, 0xFF, 0, 7, if m[4..6] == [0x80, 0x80] { HERE } else { 0 }, 0, 0]],
                (Way::Write, 0x11, 20, HERE, 0x57) => vec![m.to_vec()],
                (Way::OtherWrite, 0x12, 64, HERE, 0x37) => match error.load(Relaxed) {
                    0 => vec![pressed, m[..20].to_vec()],
                    0xFF => vec![],
                    e => vec![vec![0x11, 0xFF, 0xFF, HERE, 0x37, e, 0]],
                },
                _ => panic!("{way:?} {m:02X?}"),
            }
        });
        (t, open(wire, MODELS.iter().find(|m| m.product == product).unwrap(), &Seen::default(), &[]).unwrap())
    }

    fn good(product: u16) -> (Shared, Box<dyn Light>) {
        plug(product, Arc::default())
    }

    fn long(len: usize, m: &[u8]) -> Vec<u8> {
        [m, &vec![0; len - m.len()]].concat()
    }

    fn show() -> (Way, Vec<u8>) {
        (Way::Write, long(20, &[0x11, 0xFF, HERE, 0x57]))
    }

    #[test]
    fn colors_go_over_the_second_line() {
        let (t, mut light) = good(0xC331);
        assert_eq!(t.lock().unwrap().log, [(Way::Write, long(20, &[0x11, 0xFF, 0, 7, 0x80, 0x80]))]);
        // 104 keys, 2 of other countries, 11 special ones.
        assert_eq!(light.spots().len(), 117);
        assert_eq!(light.spots()[..2], [(0.0, 1.0 / 6.0), (0.1, 1.0 / 6.0)]);
        let mut picture = vec![[9, 8, 7]; 117];
        light.show(&picture).unwrap();
        let log = t.lock().unwrap().log.clone();
        // 106 keys in 8 messages, then 4 + 1 (media), logo, 5 indicators: 3 more, and "show".
        assert_eq!(log.len(), 1 + 8 + 3 + 1);
        #[rustfmt::skip]
        assert_eq!(log[1], (Way::OtherWrite, vec![
            0x12, 0xFF, HERE, 0x37, 0, 1, 0, 14,
            0x29, 9, 8, 7, 0x3A, 9, 8, 7, 0x3B, 9, 8, 7, 0x3C, 9, 8, 7, 0x3D, 9, 8, 7, 0x3E, 9, 8, 7, 0x3F, 9, 8, 7,
            0x40, 9, 8, 7, 0x41, 9, 8, 7, 0x42, 9, 8, 7, 0x43, 9, 8, 7, 0x44, 9, 8, 7, 0x45, 9, 8, 7, 0x46, 9, 8, 7,
        ]));
        assert_eq!(log[8].1[5..8], [1, 0, 8]);
        assert_eq!(log[10], (Way::OtherWrite, long(64, &[0x12, 0xFF, HERE, 0x37, 0, 0x10, 0, 1, 1, 9, 8, 7])));
        assert_eq!(log[12], show());
        // Two new ones, a key and an indicator: one message each.
        picture[0] = [1, 2, 3];
        picture[107] = [4, 5, 6];
        light.show(&picture).unwrap();
        let new = [
            (Way::OtherWrite, long(64, &[0x12, 0xFF, HERE, 0x37, 0, 1, 0, 1, 0x29, 1, 2, 3])),
            (Way::OtherWrite, long(64, &[0x12, 0xFF, HERE, 0x37, 0, 0x40, 0, 1, 5, 4, 5, 6])),
            show(),
        ];
        assert_eq!(t.lock().unwrap().log[13..], new);
        // The same once more: everything.
        light.show(&picture).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 16 + 12);
        light.release().unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 16 + 12);
        t.lock().unwrap().gone = true;
        assert!(light.show(&picture).is_err());
    }

    #[test]
    fn each_keyboard_has_its_lights_once() {
        for (product, lights) in [(0xC338, 117), (0xC33C, 108), (0xC335, 117), (0xC339, 94), (0xC330, 91)] {
            let (_, light) = good(product);
            assert_eq!(light.spots().len(), lights);
            assert!(light.spots().iter().all(|(u, v)| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v)));
        }
        for b in &BOARDS {
            let mut names: Vec<Name> = b.lights().iter().map(|l| l.0).collect();
            let all = names.len();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), all);
            let mut spots: Vec<String> = b.lights().iter().map(|l| format!("{:?}", l.1)).collect();
            spots.sort();
            spots.dedup();
            assert_eq!(spots.len(), all);
        }
    }

    #[test]
    fn a_refused_key_doesnt_stop_the_rest() {
        let (t, mut light) = plug(0xC342, Arc::new(AtomicU8::new(2)));
        light.show(&[[1; 3]; 108]).unwrap();
        assert!(light.ready());
        assert_eq!(t.lock().unwrap().log.last(), Some(&show()));
    }

    #[test]
    fn a_silent_or_busy_keyboard_is_left_alone_for_a_while() {
        let error = Arc::new(AtomicU8::new(0xFF));
        let (t, mut light) = plug(0xC342, error.clone());
        light.show(&[[1; 3]; 108]).unwrap();
        assert!(!light.ready());
        // One message without an answer: no other, and nothing is shown.
        assert_eq!(t.lock().unwrap().log.len(), 2);
        error.store(BUSY, Relaxed);
        light.show(&[[1; 3]; 108]).unwrap();
        assert!(!light.ready());
        assert_eq!(t.lock().unwrap().log.len(), 2 + 25);
        assert_eq!(t.lock().unwrap().paused, Duration::from_millis(250));
        error.store(0, Relaxed);
        light.show(&[[1; 3]; 108]).unwrap();
        assert!(light.ready());
        assert_eq!(t.lock().unwrap().log.last(), Some(&show()));
    }

    #[test]
    fn strangers_are_refused() {
        for answer in [vec![], vec![vec![0x11, 0xFF, 0, 7, 0, 0, 0]], vec![vec![0xFF; 64]]] {
            let (_, wire) = twin(move |_, _| answer.clone());
            assert!(open(wire, &MODELS[0], &Seen::default(), &[]).is_err());
        }
    }
}
