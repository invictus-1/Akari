//! Logitech devices that take a color for every single light: the keyboards G813, G815 and G915,
//! the G915 also behind its own receiver, and the G203 Lightsync mouse.
//!
//! How they talk is from the OpenRGB project: LogitechG815Controller.cpp and
//! LogitechG915Controller.cpp by Cheerpipe, LogitechG203LController.cpp and
//! LogitechHIDPP20Controller.cpp, SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! OpenRGB turns a keyboard's own effect off for good and also resets its blocked keys. Here the
//! effect is off only until the keyboard is unplugged, and keys are left alone.

use super::known::{Family, Model, Seen};
use super::logitech::{HidPp, No};
use super::{AnyWire, Color, Light};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const EFFECTS: u16 = 0x8071;
const SET_EFFECT: u8 = 0x10;
const OURS: u8 = 0x50;
const LIGHTS: u16 = 0x8081;
/// Up to 4 lights, each with its color.
const SINGLE: u8 = 0x10;
/// One color and up to 13 lights that get it.
const SAME: u8 = 0x60;
const SHOW: u8 = 0x70;
/// A keyboard that is switched off or asleep isn't asked all the time.
const REST: Duration = Duration::from_secs(1);

// What a model is: its grid, and whether it sits behind a receiver.
const FULL: u16 = 0;
const SMALL: u16 = 1;
const MOUSE: u16 = 2;
const RADIO: u16 = 0x10;

const fn one(product: u16, interface: i32, page: u16, usage: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x046D, product, interface: Some(interface), page: Some(page), usage: Some(usage), name, kind }
}

const MODELS: &[Model] = &[
    one(0xC232, 1, 0xFF43, 0x0602, "Logitech G813", FULL),
    one(0xC33F, 1, 0xFF43, 0x0602, "Logitech G815", FULL),
    one(0xC541, 2, 0xFF00, 2, "Logitech G915", FULL | RADIO),
    one(0xC33E, 2, 0xFF00, 2, "Logitech G915 (wired)", FULL),
    one(0xC545, 2, 0xFF00, 2, "Logitech G915 TKL", SMALL | RADIO),
    one(0xC343, 2, 0xFF00, 2, "Logitech G915 TKL (wired)", SMALL),
    one(0xC092, 1, 0xFF00, 2, "Logitech G203 Lightsync", MOUSE),
    one(0xC09D, 1, 0xFF00, 2, "Logitech G203 Lightsync", MOUSE),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// The number of each light where it lies; 0: nothing there.
#[rustfmt::skip]
const FULL_GRID: &[&[u8]] = &[
    &[210, 0, 0, 0, 0, 0, 0, 0, 0, 0, 153, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    &[0, 0, 38, 0, 55, 56, 57, 58, 0, 59, 60, 61, 62, 0, 63, 64, 65, 66, 0, 67, 68, 69, 0, 158, 155, 157, 156],
    &[180, 0, 50, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 0, 42, 43, 39, 0, 0, 70, 71, 72, 0, 80, 81, 82, 83],
    &[181, 0, 40, 0, 17, 23, 5, 18, 0, 20, 25, 21, 9, 15, 16, 44, 45, 46, 0, 73, 74, 75, 0, 92, 93, 94, 84],
    &[182, 0, 54, 0, 1, 19, 4, 6, 0, 7, 8, 10, 11, 12, 48, 49, 47, 37, 0, 0, 0, 0, 0, 89, 90, 91, 0],
    &[183, 0, 105, 97, 26, 24, 3, 22, 0, 2, 0, 14, 13, 51, 52, 53, 109, 0, 0, 0, 79, 0, 0, 86, 87, 88, 85],
    &[184, 0, 104, 107, 106, 0, 0, 0, 0, 41, 0, 0, 0, 0, 110, 111, 98, 108, 0, 77, 78, 76, 0, 95, 0, 96, 0],
];

#[rustfmt::skip]
const SMALL_GRID: &[&[u8]] = &[
    &[210, 0, 0, 0, 0, 153, 0, 0, 0, 0, 0, 0, 158, 155, 157, 156, 0, 0, 0, 0],
    &[38, 0, 55, 56, 57, 58, 0, 59, 60, 61, 62, 0, 63, 64, 65, 66, 0, 67, 68, 69],
    &[50, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 0, 42, 43, 39, 0, 0, 70, 71, 72],
    &[40, 0, 17, 23, 5, 18, 0, 20, 25, 21, 9, 15, 16, 44, 45, 46, 0, 73, 74, 75],
    &[54, 0, 1, 19, 4, 6, 0, 7, 8, 10, 11, 12, 48, 49, 47, 37, 0, 0, 0, 0],
    &[105, 97, 26, 24, 3, 22, 0, 2, 0, 14, 13, 51, 52, 53, 109, 0, 0, 0, 79, 0],
    &[104, 107, 106, 0, 0, 0, 0, 41, 0, 0, 0, 0, 110, 111, 98, 108, 0, 77, 78, 76],
];

const MOUSE_GRID: &[&[u8]] = &[&[1, 2, 3]];

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let grid = match model.kind & !RADIO {
        FULL => FULL_GRID,
        SMALL => SMALL_GRID,
        _ => MOUSE_GRID,
    };
    let mut line = HidPp::new(wire, if model.kind & RADIO != 0 { 1 } else { 0xFF });
    let (effects, lights) = (line.find(EFFECTS)?, line.find(LIGHTS)?);
    let keys: Vec<u8> = grid.iter().flat_map(|r| r.iter().copied()).filter(|k| *k != 0).collect();
    let sent = vec![None; keys.len()];
    Ok(Box::new(Keys { line, effects, lights, mouse: model.kind == MOUSE, grid, keys, sent, started: false, rest: None }))
}

struct Keys {
    line: HidPp,
    /// Where its features are.
    effects: u8,
    lights: u8,
    mouse: bool,
    grid: &'static [&'static [u8]],
    keys: Vec<u8>,
    sent: Vec<Option<Color>>,
    /// Its own effect is out of the way.
    started: bool,
    /// It didn't answer: no message before this.
    rest: Option<Instant>,
}

impl Keys {
    fn start(&mut self) -> Result<(), No> {
        if self.mouse {
            self.line.ask(self.effects, OURS, &[1, 3, 7])?;
        } else {
            // The keys and the logo each have an effect of their own. 13 bytes, all 0 from the
            // second on: no effect, and the last one says not to keep that.
            for part in 0..2 {
                self.line.ask(self.effects, SET_EFFECT, &[part, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
            }
        }
        self.started = true;
        Ok(())
    }

    fn paint(&mut self, colors: &[Color]) -> Result<(), No> {
        if !self.started {
            self.start()?;
        }
        let want = |i: usize| colors.get(i).copied().unwrap_or_default();
        if (0..self.keys.len()).all(|i| self.sent[i] == Some(want(i))) {
            return Ok(());
        }
        let mut of = BTreeMap::<Color, Vec<u8>>::new();
        for (i, &key) in self.keys.iter().enumerate() {
            // The mouse gets all its lights each time.
            if self.mouse || self.sent[i] != Some(want(i)) {
                of.entry(want(i)).or_default().push(key);
            }
        }
        // The mouse shows a picture only when the next one comes, so it gets each twice.
        for _ in 0..if self.mouse { 2 } else { 1 } {
            self.send(&of)?;
        }
        self.sent = (0..self.keys.len()).map(|i| Some(want(i))).collect();
        Ok(())
    }

    fn send(&mut self, of: &BTreeMap<Color, Vec<u8>>) -> Result<(), No> {
        let mut few = vec![];
        for (c, keys) in of {
            for part in keys.chunks(13) {
                if part.len() > 4 {
                    self.part(SAME, &[c, part].concat())?;
                } else {
                    few.extend(part.iter().map(|k| [*k, c[0], c[1], c[2]]));
                }
            }
        }
        for part in few.chunks(4) {
            self.part(SINGLE, part.as_flattened())?;
        }
        self.line.ask(self.lights, SHOW, &[]).map(|_| ())
    }

    /// A message that isn't full ends with FF.
    fn part(&mut self, function: u8, what: &[u8]) -> Result<(), No> {
        let mut m = what.to_vec();
        if m.len() < 16 {
            m.push(0xFF);
        }
        self.line.ask(self.lights, function, &m).map(|_| ())
    }
}

impl Light for Keys {
    fn spots(&self) -> Vec<(f32, f32)> {
        let part = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        let all = self.grid.len();
        let row = |(y, r): (usize, &&'static [u8])| {
            let n = r.len();
            r.iter().enumerate().filter(|(_, k)| **k != 0).map(|(x, _)| (part(x, n), part(y, all))).collect::<Vec<_>>()
        };
        self.grid.iter().enumerate().flat_map(row).collect()
    }

    fn ready(&self) -> bool {
        self.rest.is_none_or(|t| Instant::now() >= t)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.rest = None;
        match self.paint(colors) {
            Err(No::Broken(e)) => Err(e),
            Err(No::Refused(_)) => {
                // Off or asleep: it may have forgotten everything when it is back.
                self.started = false;
                self.sent.fill(None);
                self.rest = Some(Instant::now() + REST);
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// Its own lighting comes back.
    fn release(&mut self) -> Result<(), String> {
        if self.started {
            self.line.ask(self.effects, OURS, &[1, 0, 0])?;
            self.started = false;
            self.sent.fill(None);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::logitech::made_up::device;
    use super::super::twin::{Shared, Way};
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    fn plug(product: u16, wire: AnyWire) -> Box<dyn Light> {
        open(wire, MODELS.iter().find(|m| m.product == product).unwrap(), &Seen::default(), &[]).unwrap()
    }

    /// The messages without the questions where a feature is.
    fn sent(t: &Shared) -> Vec<Vec<u8>> {
        t.lock().unwrap().sent(Way::Write).into_iter().filter(|m| m[2] != 0).map(|m| m.to_vec()).collect()
    }

    fn long(m: &[u8]) -> Vec<u8> {
        let mut all = vec![0x11];
        all.extend(m);
        all.resize(20, 0);
        all
    }

    fn keyboard() -> (Shared, AnyWire) {
        device(&[(0x8071, 9), (0x8081, 10)], |_, _, _| Some([0xAA, 0, 1]))
    }

    #[test]
    fn a_keyboard_gets_big_and_small_messages() {
        let (t, wire) = keyboard();
        let mut light = plug(0xC33E, wire);
        let spots = light.spots();
        assert_eq!(spots.len(), 117);
        // Logo, brightness key, escape, F1.
        assert_eq!(spots[..3], [(0.0, 0.0), (10.0 / 26.0, 0.0), (2.0 / 26.0, 1.0 / 6.0)]);
        // All red, but the logo blue, and the brightness key green.
        let mut picture = vec![[255, 0, 0]; 117];
        picture[0] = [0, 0, 255];
        picture[1] = [0, 255, 0];
        light.show(&picture).unwrap();
        let all = sent(&t);
        // No effect on the keys and on the logo, and the keyboard is told not to keep that.
        assert_eq!(all[0], long(&[0xFF, 9, 0x17, 0]));
        assert_eq!(all[1], long(&[0xFF, 9, 0x17, 1]));
        // 115 red keys: 8 full messages and one with 11.
        assert_eq!(all[2], long(&[0xFF, 10, 0x67, 255, 0, 0, 38, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66]));
        assert_eq!(all[10], long(&[0xFF, 10, 0x67, 255, 0, 0, 106, 41, 110, 111, 98, 108, 77, 78, 76, 95, 96, 0xFF]));
        assert_eq!(all[11], long(&[0xFF, 10, 0x17, 210, 0, 0, 255, 153, 0, 255, 0, 0xFF]));
        assert_eq!(all[12], long(&[0xFF, 10, 0x77]));
        assert_eq!(all.len(), 13);
        // Nothing new: nothing is sent. One new key: one message, and "show".
        light.show(&picture).unwrap();
        assert_eq!(sent(&t).len(), 13);
        picture[2] = [1, 2, 3];
        light.show(&picture).unwrap();
        assert_eq!(sent(&t)[13..], [long(&[0xFF, 10, 0x17, 38, 1, 2, 3, 0xFF]), long(&[0xFF, 10, 0x77])]);
        light.release().unwrap();
        assert_eq!(sent(&t)[15..], [long(&[0xFF, 9, 0x57, 1, 0, 0])]);
        t.lock().unwrap().gone = true;
        assert!(light.show(&picture[1..]).is_err());
    }

    #[test]
    fn four_keys_fill_a_small_message() {
        let (t, wire) = keyboard();
        let mut light = plug(0xC343, wire);
        assert_eq!(light.spots().len(), 95);
        light.show(&[[0; 3]; 95]).unwrap();
        let before = sent(&t).len();
        light.show(&[[9, 8, 7]; 4]).unwrap();
        assert_eq!(sent(&t)[before], long(&[0xFF, 10, 0x17, 210, 9, 8, 7, 153, 9, 8, 7, 158, 9, 8, 7, 155, 9, 8, 7]));
    }

    #[test]
    fn the_mouse_gets_every_picture_twice() {
        let (t, wire) = device(&[(0x8071, 0x0E), (0x8081, 0x12)], |_, _, _| Some([0xAA, 0, 1]));
        let mut light = plug(0xC092, wire);
        assert_eq!(light.spots(), [(0.0, 0.5), (0.5, 0.5), (1.0, 0.5)]);
        light.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
        let picture = long(&[0xFF, 0x12, 0x17, 1, 1, 2, 3, 2, 4, 5, 6, 3, 7, 8, 9, 0xFF]);
        let show = long(&[0xFF, 0x12, 0x77]);
        assert_eq!(sent(&t), [long(&[0xFF, 0x0E, 0x57, 1, 3, 7]), picture.clone(), show.clone(), picture, show]);
    }

    #[test]
    fn a_keyboard_that_sleeps_is_started_again() {
        let asleep = Arc::new(AtomicBool::new(false));
        let a = asleep.clone();
        let (t, wire) = device(&[(0x8071, 9), (0x8081, 10)], move |_, _, _| (!a.load(Relaxed)).then_some([0xAA, 0, 1]));
        let mut light = plug(0xC33E, wire);
        light.show(&[[1; 3]; 117]).unwrap();
        assert!(light.ready());
        let before = sent(&t).len();
        asleep.store(true, Relaxed);
        light.show(&[[2; 3]; 117]).unwrap();
        assert!(!light.ready());
        assert_eq!(sent(&t).len(), before + 1);
        asleep.store(false, Relaxed);
        light.show(&[[2; 3]; 117]).unwrap();
        assert_eq!(sent(&t)[before + 1], long(&[0xFF, 9, 0x17, 0]));
        assert!(light.ready());
    }

    #[test]
    fn a_keyboard_behind_its_receiver_is_number_one() {
        // This made-up device repeats the number it was called with.
        let (t, wire) = keyboard();
        let mut light = plug(0xC541, wire);
        light.show(&[[1; 3]; 117]).unwrap();
        assert!(t.lock().unwrap().sent(Way::Write).iter().all(|m| m[1] == 1));
    }

    #[test]
    fn strange_answers_are_refused() {
        let model = &MODELS[0];
        assert!(open(device(&[(0x8071, 9)], |_, _, _| None).1, model, &Seen::default(), &[]).is_err());
        assert!(open(device(&[], |_, _, _| None).1, model, &Seen::default(), &[]).is_err());
        // It has the lights but refuses every color: that isn't the end.
        let (_, wire) = device(&[(0x8071, 9), (0x8081, 10)], |_, _, _| Some([2, 0, 0]));
        let mut light = open(wire, model, &Seen::default(), &[]).unwrap();
        light.show(&[[1; 3]; 117]).unwrap();
        assert!(!light.ready());
    }
}
