//! Keyboards with the free firmware Vial and its "VialRGB": the Raspberry Pi 500+, the YMDK 84 and,
//! as soon as `known` can ask by usage page alone, those of every other maker. The opening only asks
//! until the keyboard has said that it has VialRGB with single keys.
//!
//! How they talk is from the OpenRGB project: QMKVialRGBController.cpp and
//! RGBController_QMKVialRGB.cpp by Adam Honse (CalcProgrammer1), parts of it after Raspberry Pi's
//! rpi-keyboard-config, SPDX-License-Identifier: GPL-2.0-or-later. Nothing is saved: the keyboard keeps
//! mode and colors in its working memory unless it gets VIA's "save" (0x09), which is never sent.

use super::changed::{Changed, full};
use super::keychron_qmk::{ROOM, SIZE, ask, drain, hsv};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light};

pub const FAMILY: Family = Family { models: MODELS, open };

const SET: u8 = 0x07;
const GET: u8 = 0x08;
const MODE: u8 = 0x41;
const DIRECT: u16 = 1;
const MOST: usize = 512;

const fn m(vendor: u16, product: u16, name: &'static str) -> Model {
    Model { vendor, product, interface: None, page: Some(0xFF60), usage: Some(0x61), name, kind: 0 }
}

const MODELS: &[Model] = &[m(0x2E8A, 0x0011, "Raspberry Pi 500+"), m(0x20A0, 0x422D, "YMDK 84")];

pub struct Vial {
    wire: AnyWire,
    spots: Vec<(f32, f32)>,
    sent: Changed,
    /// Mode, speed and color it had before.
    before: [u8; 6],
}

fn open(mut wire: AnyWire, _: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let none = "has no lights that can be set one by one";
    drain(&mut wire)?;
    let via = ask(&mut wire, &[0x01, 0], 2)?.ok_or(none)?;
    if via[2] < 9 {
        return Err(none.into());
    }
    // The one answer that doesn't begin like its question: version, serial number, abilities.
    let vial = ask(&mut wire, &[0xFE, 0], 0)?.ok_or(none)?;
    let version = u32::from_le_bytes([vial[0], vial[1], vial[2], vial[3]]);
    if !(4..100).contains(&version) || vial[12] & 1 == 0 {
        return Err(none.into());
    }
    let mut get = |what: &[u8]| ask(&mut wire, what, 2)?.ok_or_else(|| none.to_string());
    get(&[GET, 0x40])?;
    let modes = get(&[GET, 0x42, 0, 0])?;
    if !modes[2..SIZE].chunks(2).any(|p| u16::from_le_bytes([p[0], p[1]]) == DIRECT) {
        return Err(none.into());
    }
    let a = get(&[GET, 0x43])?;
    let count = u16::from_le_bytes([a[2], a[3]]) as usize;
    if !(1..=MOST).contains(&count) {
        return Err(format!("answers strangely: {count} lights"));
    }
    let mut spots = vec![];
    for i in 0..count as u16 {
        let [l, h] = i.to_le_bytes();
        let a = get(&[GET, 0x44, l, h])?;
        // QMK's own measure: 224 wide, 64 high.
        spots.push(((a[2] as f32 / 224.0).min(1.0), (a[3] as f32 / 64.0).min(1.0)));
    }
    let a = get(&[GET, MODE])?;
    let before = [a[2], a[3], a[4], a[5], a[6], a[7]];
    get(&[SET, MODE, DIRECT as u8, 0])?;
    Ok(Box::new(Vial { wire, spots, sent: Changed::default(), before }))
}

impl Light for Vial {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.spots.clone()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let wire = &mut self.wire;
        let all: Vec<Color> = full(colors, self.spots.len()).into_iter().map(hsv).collect();
        self.sent.show(&all, ROOM, |at, part| {
            let [l, h] = (at as u16).to_le_bytes();
            let mut m = vec![SET, 0x42, l, h, part.len() as u8];
            m.extend(part.iter().flatten());
            ask(wire, &m, 2)?.map(|_| ()).ok_or("doesn't take the colors".into())
        })
    }

    /// The mode from before comes back.
    fn release(&mut self) -> Result<(), String> {
        let mut m = vec![SET, MODE];
        m.extend(self.before);
        ask(&mut self.wire, &m, 2).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn vial(flag: u8, modes: [u8; 4]) -> impl FnMut(Way, &[u8]) -> Vec<Vec<u8>> {
        move |_, m| {
            let mut a = m[1..].to_vec();
            match (m[1], m[2]) {
                (0x01, _) => a[2] = 9,
                (0xFE, 0) => (a[0], a[12]) = (6, flag),
                (8, 0x40) => (a[2], a[4]) = (1, 255),
                (8, 0x42) => {
                    a[2..].fill(0xFF);
                    a[2..6].copy_from_slice(&modes);
                }
                (8, 0x43) => a[2] = 10,
                (8, 0x44) => a[2..8].copy_from_slice(&[m[3] * 24, 32, 4, 0, m[3], 0]),
                (8, 0x41) => a[2..8].copy_from_slice(&[2, 0, 128, 10, 20, 30]),
                _ => {}
            }
            vec![a]
        }
    }

    fn start(answer: impl FnMut(Way, &[u8]) -> Vec<Vec<u8>> + Send + 'static) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(answer);
        (t, open(wire, &MODELS[0], &Seen::default(), &[]))
    }

    #[test]
    fn a_picture_byte_by_byte() {
        let (t, light) = start(vial(1, [1, 0, 2, 0]));
        let mut light = light.unwrap();
        let spots = light.spots();
        assert_eq!((spots.len(), spots[0], spots[7]), (10, (0.0, 0.5), (0.75, 0.5)));
        let padded = |start: &[u8]| { let mut v = start.to_vec(); v.resize(33, 0); v };
        assert_eq!(*t.lock().unwrap().sent(Way::Write).last().unwrap(), padded(&[0, 7, 0x41, 1, 0]));
        t.lock().unwrap().log.clear();
        let mut c = vec![[0; 3]; 10];
        (c[0], c[9]) = ([0, 255, 0], [200, 100, 100]);
        light.show(&c).unwrap();
        {
            let t = t.lock().unwrap();
            let sent = t.sent(Way::Write);
            assert_eq!(sent.len(), 2);
            assert_eq!(sent[0], padded(&[0, 7, 0x42, 0, 0, 9, 85, 255, 255]));
            // (256*100-8)/200 = 127.
            assert_eq!(sent[1], padded(&[0, 7, 0x42, 9, 0, 1, 0, 127, 200]));
        }
        light.release().unwrap();
        assert_eq!(*t.lock().unwrap().sent(Way::Write).last().unwrap(), padded(&[0, 7, 0x41, 2, 0, 128, 10, 20, 30]));
        for n in [0, 1, 99] {
            light.show(&vec![[7; 3]; n]).unwrap();
        }
        t.lock().unwrap().gone = true;
        assert!(light.show(&c).is_err());
    }

    #[test]
    fn strangers_are_left_alone() {
        // No VialRGB; VialRGB without single keys; VIA without Vial; an echo; silence; nonsense.
        let plain = |_: Way, m: &[u8]| {
            let mut a = m[1..].to_vec();
            if a[0] == 1 { a[2] = 12 } else { a[0] = 0xFF }
            vec![a]
        };
        for (t, light) in [
            start(vial(0, [1, 0, 2, 0])),
            start(vial(1, [2, 0, 3, 0])),
            start(plain),
            start(|_, m| vec![m[1..].to_vec()]),
            start(|_, _| vec![]),
            start(|_, _| vec![vec![1, 0]]),
            start(|_, _| vec![vec![0; 32]; 5]),
        ] {
            assert!(light.is_err());
            assert!(t.lock().unwrap().log.iter().all(|(_, m)| [1, 8, 0xFE].contains(&m[1])), "told something");
        }
    }
}
