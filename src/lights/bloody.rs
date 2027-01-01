//! A4Tech Bloody: the keyboard B820R, the mice W60 Pro, W70 Max, W90 Max and W90 Pro, the mat MP 50RS.
//!
//! How they talk is from the OpenRGB project: BloodyB820RController.cpp by Mohammed Julfikar Ali
//! Mahbub (o-julfikar) and BloodyMouseController.cpp by Dr_No, SPDX-License-Identifier:
//! GPL-2.0-or-later.

use super::changed::{Changed, full, grid, row};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

pub const FAMILY: Family = Family { models: MODELS, open };

const SIZE: usize = 64;
/// Keys in one message of the keyboard.
const ROOM: usize = 58;
const KEYS: usize = 104;
const KEYBOARD: u16 = 0;

const fn m(name: &'static str, product: u16, page: u16, usage: u16, kind: u16) -> Model {
    Model { vendor: 0x09DA, product, interface: Some(2), page: Some(page), usage: Some(usage), name, kind }
}

const MODELS: &[Model] = &[
    m("Bloody B820R", 0xFA10, 0xFF52, 0x0210, KEYBOARD),
    m("Bloody W60 Pro", 0x37EA, 0xFF33, 0x0529, 1),
    m("Bloody W70 Max", 0x79EF, 0xFF33, 0x0518, 2),
    m("Bloody W90 Max", 0x3666, 0xFF33, 0x053D, 2),
    m("Bloody W90 Pro", 0x39B6, 0xFF33, 0x054D, 2),
    m("Bloody MP 50RS", 0xFA60, 0xFFF2, 0x6009, 3),
];

/// The lights of each kind in the order they lie: wheel, logo and rear of the mice.
const ORDER: [&[u8]; 3] = [
    &[14, 0, 1, 2, 9, 3, 4, 5, 6, 10, 8, 7, 13, 12, 11],
    &[14, 7, 13, 12, 11, 10, 9, 8, 6, 5, 4, 3, 2, 1, 0],
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
];

/// Where the keyboard has keys; they are counted row by row.
const PLACES: [&str; 6] = [
    "x xxxxxxxxxxxx    xxx",
    "xxxxxxxxxxxxxxxxxxxxx",
    "xxxxxxxxxxxxxxxxxxxxx",
    "xxxxxxxxxxxxx    xxx ",
    "x xxxxxxxxxxx  x xxxx",
    "xxxx      xxxxxxxx x ",
];

pub struct Bloody {
    wire: AnyWire,
    /// None: the keyboard.
    order: Option<&'static [u8]>,
    sent: Changed,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let order = (model.kind != KEYBOARD).then(|| ORDER[(model.kind as usize - 1).min(2)]);
    let mut me = Bloody { wire, order, sent: Changed::default() };
    me.ours(true)?;
    Ok(Box::new(me))
}

impl Bloody {
    fn send(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; SIZE];
        m[..3].copy_from_slice(&[0x07, 0x03, 0x06]);
        m[3..3 + what.len()].copy_from_slice(what);
        self.wire.set_feature(&m)
    }

    /// Takes the lights over, or gives them back.
    fn ours(&mut self, yes: bool) -> Result<(), String> {
        self.send(&[1])?;
        self.send(&[0, 0, 0, 0, 0, yes as u8])
    }
}

impl Light for Bloody {
    fn spots(&self) -> Vec<(f32, f32)> {
        match self.order {
            Some(o) => row(o.len()),
            None => grid(PLACES[0].len(), PLACES.concat().as_bytes(), b' ').1,
        }
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let order = self.order;
        let all = full(colors, order.map_or(KEYS, |o| o.len()));
        let mut messages = vec![];
        let mut sent = std::mem::take(&mut self.sent);
        let done = sent.show(&all, all.len(), |_, all| {
            match order {
                Some(o) => {
                    let mut m = vec![0; SIZE - 3];
                    m[0] = 2;
                    for (c, light) in all.iter().zip(o) {
                        m[5 + 3 * *light as usize..][..3].copy_from_slice(c);
                    }
                    messages.push(m);
                }
                // First all reds, then the greens, then the blues, each in two parts.
                None => messages.extend((0..3).flat_map(|c| all.chunks(ROOM).enumerate().map(move |(half, keys)| {
                    let mut m = vec![7 + 2 * c as u8 + half as u8, 0, 0];
                    m.extend(keys.iter().map(|k| k[c]));
                    m
                }))),
            }
            messages.iter().try_for_each(|m| self.send(m))
        });
        self.sent = sent;
        done
    }

    /// Only the keyboard has a way back.
    fn release(&mut self) -> Result<(), String> {
        if self.order.is_some() { Ok(()) } else { self.ours(false) }
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn padded(start: &[u8]) -> Vec<u8> {
        let mut v = start.to_vec();
        v.resize(64, 0);
        v
    }

    fn start(model: &Model) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let light = open(wire, model, &Seen::default(), &[]).unwrap();
        assert_eq!(t.lock().unwrap().sent(Way::Feature), [padded(&[7, 3, 6, 1]), padded(&[7, 3, 6, 0, 0, 0, 0, 0, 1])]);
        t.lock().unwrap().log.clear();
        (t, light)
    }

    #[test]
    fn the_keyboard_byte_by_byte() {
        let (t, mut light) = start(&MODELS[0]);
        let spots = light.spots();
        assert_eq!((spots.len(), spots[0], spots[1]), (104, (0.0, 0.0), (0.1, 0.0)));
        let mut c = vec![[0; 3]; 104];
        (c[1], c[58]) = ([1, 2, 3], [4, 5, 6]);
        light.show(&c).unwrap();
        let want = [(7, 1, 1), (8, 0, 4), (9, 1, 2), (10, 0, 5), (11, 1, 3), (12, 0, 6)].map(|(n, at, v)| {
            let mut m = padded(&[7, 3, 6, n]);
            m[6 + at] = v;
            m
        });
        assert_eq!(t.lock().unwrap().sent(Way::Feature), want);
        t.lock().unwrap().log.clear();
        light.release().unwrap();
        assert_eq!(t.lock().unwrap().sent(Way::Feature), [padded(&[7, 3, 6, 1]), padded(&[7, 3, 6])]);
        light.show(&[]).unwrap();
        t.lock().unwrap().gone = true;
        assert!(light.show(&c).is_err());
    }

    #[test]
    fn mice_and_mat_byte_by_byte() {
        // The wheel is light 14, at 8 + 42; the second in the list is light 0 or 7.
        for (model, n, first, second) in [(1, 15, 50, 8), (2, 15, 50, 29), (5, 10, 8, 11)] {
            let (t, mut light) = start(&MODELS[model]);
            assert_eq!(light.spots().len(), n);
            light.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
            let mut m = padded(&[7, 3, 6, 2]);
            m[first..first + 3].copy_from_slice(&[1, 2, 3]);
            m[second..second + 3].copy_from_slice(&[4, 5, 6]);
            assert_eq!(t.lock().unwrap().sent(Way::Feature), [m]);
            light.release().unwrap();
            light.show(&[[1; 3]; 99]).unwrap();
            t.lock().unwrap().gone = true;
            assert!(light.show(&[]).is_err());
        }
    }
}
