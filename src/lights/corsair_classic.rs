//! Corsair's older keyboards, mice, mouse mat and headset stand.
//!
//! How they talk is from the OpenRGB project: CorsairPeripheralController.cpp by Adam Honse,
//! SPDX-License-Identifier: GPL-2.0-or-later. Left out on purpose: its effects, which are written to
//! the keyboard's memory, and the keyboards that only take colors after a message that sets what
//! their keys do (K55, K68 RGB, K70 MK.2 and RAPIDFIRE, K95 Platinum, Strafe MK.2).

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

const KEYBOARD: u16 = 0;
const MOUSE: u16 = 1;
const MAT: u16 = 2;
const STAND: u16 = 3;

const fn model(product: u16, name: &'static str, kind: u16) -> Model {
    let interface = if kind == KEYBOARD || kind == MOUSE { Some(1) } else { None };
    Model { vendor: 0x1B1C, product, interface, page: Some(0xFFC2), usage: None, name, kind }
}

const MODELS: &[Model] = &[
    model(0x1B17, "Corsair K65 RGB", KEYBOARD),
    model(0x1B37, "Corsair K65 LUX RGB", KEYBOARD),
    model(0x1B39, "Corsair K65 RGB RAPIDFIRE", KEYBOARD),
    model(0x1B3F, "Corsair K68 RED", KEYBOARD),
    model(0x1BA5, "Corsair K68 RED SHADOW", KEYBOARD),
    model(0x1B13, "Corsair K70 RGB", KEYBOARD),
    model(0x1B36, "Corsair K70 LUX", KEYBOARD),
    model(0x1B33, "Corsair K70 LUX RGB", KEYBOARD),
    model(0x1BC6, "Corsair K70 RGB PRO Optomechanical", KEYBOARD),
    model(0x1B20, "Corsair Strafe", KEYBOARD),
    model(0x1B44, "Corsair Strafe Red", KEYBOARD),
    model(0x1B34, "Corsair Glaive RGB", MOUSE),
    model(0x1B74, "Corsair Glaive RGB PRO", MOUSE),
    model(0x1B3C, "Corsair Harpoon RGB", MOUSE),
    model(0x1B75, "Corsair Harpoon RGB PRO", MOUSE),
    model(0x1B5D, "Corsair Ironclaw RGB", MOUSE),
    model(0x1B12, "Corsair M65", MOUSE),
    model(0x1B2E, "Corsair M65 PRO", MOUSE),
    model(0x1B5A, "Corsair M65 RGB Elite", MOUSE),
    model(0x1B5C, "Corsair Nightsword", MOUSE),
    model(0x1B1E, "Corsair Scimitar RGB", MOUSE),
    model(0x1B3E, "Corsair Scimitar PRO RGB", MOUSE),
    model(0x1B8B, "Corsair Scimitar Elite RGB", MOUSE),
    model(0x1B2F, "Corsair Sabre RGB", MOUSE),
    model(0x1B32, "Corsair Sabre RGB Optical", MOUSE),
    model(0x1B3B, "Corsair MM800 RGB Polaris", MAT),
    model(0x0A34, "Corsair ST100 RGB", STAND),
];

const SIZE: usize = 65;
/// The first question after a cold start may stay without an answer.
const TRIES: usize = 3;
const ANSWER: Duration = Duration::from_millis(1000);

const WRITE: u8 = 0x07;
const READ: u8 = 0x0E;
const STREAM: u8 = 0x7F;
const FIRMWARE: u8 = 0x01;
const FUNCTIONS: u8 = 0x04;
const LIGHTING: u8 = 0x05;
const COLORS: u8 = 0x22;
const KEY_COLORS: u8 = 0x28;
const ITS_OWN: u8 = 1;
const OURS: u8 = 2;

/// Mice and mats are told this many lights, whatever they have.
const LIGHTS: usize = 15;
/// The stand's lights in the order of its message: eight around the foot, then the logo.
const ON_STAND: [usize; 9] = [0, 1, 2, 3, 5, 6, 7, 8, 4];
/// One color of the whole keyboard goes out in three parts of this length.
const PARTS: [usize; 3] = [60, 60, 24];

/// No key here.
const __: u8 = 255;
/// The place of each key in the message, as it lies on the largest keyboard. The European and the
/// American keys are both in; a keyboard leaves out what it doesn't have.
#[rustfmt::skip]
const KEYS: &[&[u8]] = &[
    &[__, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, 137, 8, __, __, 20],
    &[0, __, 12, 24, 36, 48, __, 60, 72, 84, 96, __, 108, 120, 132, 6, 18, 30, 42, 32, 44, 56, 68],
    &[1, 13, 25, 37, 49, 61, __, 73, 85, 97, 109, 121, 133, 7, 31, __, 54, 66, 78, 80, 92, 104, 116],
    &[2, __, 14, 26, 38, 50, 62, 74, 86, 98, 110, __, 122, 134, 90, 102, 43, 55, 67, 9, 21, 33, 128],
    &[3, __, 15, 27, 39, 51, 63, 75, 87, 99, 111, __, 123, 135, 126, 114, __, __, __, 57, 69, 81],
    &[4, 16, __, 28, 40, 52, 64, 76, 88, 100, 112, 124, __, 136, 79, __, __, 103, __, 93, 105, 117, 140],
    &[5, __, 17, 29, __, __, __, 53, __, __, __, 89, __, 101, 113, 91, 115, 127, 139, 129, __, 141],
];

struct Classic {
    wire: AnyWire,
    kind: u16,
    sent: Option<Vec<Color>>,
    /// Counts the pictures: now and then one is sent although nothing changed.
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let mut me = Classic { wire, kind: model.kind, sent: None, shown: 0 };
    let want = match model.kind {
        KEYBOARD => 0xC0,
        MOUSE => 0xC1,
        _ => 0xC2,
    };
    if me.what()? != want {
        return Err("says it is something else".into());
    }
    if model.kind != KEYBOARD {
        me.send(&[WRITE, FUNCTIONS, OURS])?;
    }
    let brightness = match model.kind {
        MOUSE => 1,
        MAT => 4,
        _ => 3,
    };
    me.send(&[WRITE, LIGHTING, OURS, 0, brightness])?;
    Ok(Box::new(me))
}

fn keys() -> impl Iterator<Item = (usize, usize, usize)> {
    KEYS.iter().enumerate().flat_map(|(y, r)| r.iter().enumerate().filter(|(_, k)| **k != __).map(move |(x, k)| (*k as usize, x, y)))
}

impl Classic {
    fn send(&mut self, what: &[u8]) -> Result<(), String> {
        self.wire.write(&full(what))
    }

    /// 0xC0 a keyboard, 0xC1 a mouse, 0xC2 a mat or a stand.
    fn what(&mut self) -> Result<u8, String> {
        for _ in 0..TRIES {
            self.send(&[READ, FIRMWARE])?;
            // Some only answer the other way; then the number of the message is in front.
            let (answer, at) = match self.wire.read(ANSWER)? {
                Some(a) => (a, 0x14),
                None => {
                    self.wire.set_feature(&full(&[READ, FIRMWARE]))?;
                    (self.wire.get_feature(0, SIZE).unwrap_or_default(), 0x15)
                }
            };
            if let Some(what @ 0xC0..=0xC2) = answer.get(at) {
                return Ok(*what);
            }
        }
        Err("doesn't say what it is".into())
    }

    fn keyboard(&mut self, all: &[Color]) -> Result<(), String> {
        for channel in 0..3 {
            let mut values = [0; 144];
            for ((key, ..), c) in keys().zip(all) {
                values[key] = c[channel];
            }
            let mut rest = &values[..];
            for (n, len) in PARTS.into_iter().enumerate() {
                let (part, after) = rest.split_at(len);
                rest = after;
                self.send(&[&[STREAM, n as u8 + 1, len as u8, 0], part].concat())?;
            }
            // With the last color the keyboard shows them.
            self.send(&[WRITE, KEY_COLORS, channel as u8 + 1, 3, if channel == 2 { 2 } else { 1 }])?;
        }
        Ok(())
    }
}

fn full(what: &[u8]) -> [u8; SIZE] {
    let mut m = [0; SIZE];
    m[1..=what.len()].copy_from_slice(what);
    m
}

impl Light for Classic {
    fn spots(&self) -> Vec<(f32, f32)> {
        match self.kind {
            KEYBOARD => keys().map(|(_, x, y)| (x as f32 / 22.0, y as f32 / 6.0)).collect(),
            // Which of them a mouse has isn't known, so neighbors in number lie side by side.
            MOUSE => (0..LIGHTS).map(|i| ((i % 5) as f32 / 4.0, (i / 5) as f32 / 2.0)).collect(),
            MAT => (0..LIGHTS).map(|i| (i as f32 / (LIGHTS - 1) as f32, 0.5)).collect(),
            _ => (0..8).map(|i| (i as f32 / 7.0, 1.0)).chain([(0.5, 0.0)]).collect(),
        }
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut all = colors.to_vec();
        all.resize(self.spots().len(), [0; 3]);
        self.shown = self.shown.wrapping_add(1);
        if self.sent.as_ref() == Some(&all) && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent = None;
        match self.kind {
            KEYBOARD => self.keyboard(&all)?,
            MOUSE => {
                let mut m = vec![WRITE, COLORS, LIGHTS as u8, 0];
                m.extend(all.iter().enumerate().flat_map(|(i, [r, g, b])| [i as u8, *r, *g, *b]));
                self.send(&m)?;
            }
            _ => {
                let mut order = all.clone();
                if self.kind == STAND {
                    for (c, at) in all.iter().zip(ON_STAND) {
                        order[at] = *c;
                    }
                }
                let mut m = vec![WRITE, COLORS, order.len() as u8, 0];
                m.extend(order.iter().flatten());
                self.send(&m)?;
            }
        }
        self.sent = Some(all);
        Ok(())
    }

    /// Keyboards keep their functions all the time, so there is nothing to give back.
    fn release(&mut self) -> Result<(), String> {
        self.sent = None;
        if self.kind == KEYBOARD { Ok(()) } else { self.send(&[WRITE, FUNCTIONS, ITS_OWN]) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way, twin};

    fn message(start: &[u8]) -> Vec<u8> {
        let mut m = start.to_vec();
        m.resize(65, 0);
        m
    }

    /// `way` is the way it answers, `what` what it says it is.
    fn start(product: u16, way: Way, what: u8) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(move |w, m| {
            let mut a = vec![0; 64 + (way == Way::Feature) as usize];
            a[if way == Way::Feature { 0x15 } else { 0x14 }] = what;
            if w == way && m[1] == 0x0E { vec![a] } else { vec![] }
        });
        let m = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, m, &Seen::default(), &[]))
    }

    #[test]
    fn a_keyboard_gets_color_by_color() {
        let (t, l) = start(0x1B13, Way::Feature, 0xC0);
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 113);
        {
            let t = t.lock().unwrap();
            assert_eq!(t.log[1], (Way::Feature, message(&[0, 0x0E, 1])));
            assert_eq!(t.log[2], (Way::Write, message(&[0, 7, 5, 2, 0, 3])));
            assert_eq!(t.log.len(), 3);
        }
        // The first light is the brightness key, place 137; the fourth is Escape, place 0.
        l.show(&[[1, 2, 3], [0; 3], [0; 3], [4, 5, 6]]).unwrap();
        let t = t.lock().unwrap();
        let sent = &t.sent(Way::Write)[2..];
        let mut want = vec![];
        for (channel, far, near) in [(1, 1, 4), (2, 2, 5), (3, 3, 6)] {
            want.push(message(&[0, 0x7F, 1, 60, 0, near]));
            want.push(message(&[0, 0x7F, 2, 60]));
            let mut third = message(&[0, 0x7F, 3, 24]);
            third[5 + 17] = far;
            want.push(third);
            want.push(message(&[0, 7, 0x28, channel, 3, if channel == 3 { 2 } else { 1 }]));
        }
        assert_eq!(sent, want);
    }

    #[test]
    fn a_mouse_gets_numbered_lights_and_its_buttons_back() {
        let (t, l) = start(0x1B5A, Way::Write, 0xC1);
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 15);
        let colors: Vec<Color> = (0..15).map(|i| [i + 100, i, 7]).collect();
        l.show(&colors).unwrap();
        l.show(&colors).unwrap();
        l.release().unwrap();
        let t = t.lock().unwrap();
        let mut want = vec![0, 7, 0x22, 15, 0];
        for i in 0..15 {
            want.extend([i, i + 100, i, 7]);
        }
        assert_eq!(want.len(), 65);
        assert_eq!(t.sent(Way::Write), [message(&[0, 0x0E, 1]), message(&[0, 7, 4, 2]), message(&[0, 7, 5, 2, 0, 1]), want, message(&[0, 7, 4, 1])]);
    }

    #[test]
    fn the_logo_of_the_stand_lies_in_the_middle_of_its_message() {
        let (t, l) = start(0x0A34, Way::Write, 0xC2);
        let mut l = l.unwrap();
        assert_eq!(l.spots()[8], (0.5, 0.0));
        let colors: Vec<Color> = (1..=9).map(|i| [i, 0, 0]).collect();
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent[1..3], [message(&[0, 7, 4, 2]), message(&[0, 7, 5, 2, 0, 3])]);
        let red: Vec<u8> = sent[3][5..32].iter().step_by(3).copied().collect();
        assert_eq!(red, [1, 2, 3, 4, 9, 5, 6, 7, 8]);
        assert_eq!(sent[3][..5], [0, 7, 0x22, 9, 0]);
    }

    #[test]
    fn a_mat_gets_its_colors_in_a_row() {
        let (t, l) = start(0x1B3B, Way::Write, 0xC2);
        l.unwrap().show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        let t = t.lock().unwrap();
        assert_eq!(t.sent(Way::Write)[2..], [message(&[0, 7, 5, 2, 0, 4]), message(&[0, 7, 0x22, 15, 0, 1, 2, 3, 4, 5, 6])]);
    }

    #[test]
    fn who_says_nothing_or_something_else_is_left_alone() {
        for (way, what) in [(Way::Write, 0), (Way::Write, 0xC1), (Way::Feature, 0xFF), (Way::Feature, 0xC2)] {
            let (t, l) = start(0x1B13, way, what);
            assert!(l.is_err());
            assert!(t.lock().unwrap().log.iter().all(|(_, m)| m[1] == 0x0E));
        }
        let (t, l) = start(0x1B3C, Way::Write, 0xC1);
        t.lock().unwrap().gone = true;
        assert!(l.unwrap().show(&[[1; 3]; 15]).is_err());
    }
}
