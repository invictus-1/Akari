//! ASUS mice: ROG Chakram, Gladius, Keris, Pugio, Spatha, Strix Impact and TUF Gaming M3, M5.
//!
//! How they talk is from the OpenRGB project: AsusAuraMouseController.cpp,
//! RGBController_AsusAuraMouse.cpp, AsusAuraMouseDevices.h and, for the first Spatha,
//! AsusAuraMouseGen1Controller.cpp by Adam Honse (CalcProgrammer1) and Mola19, SPDX-License-Identifier: GPL-2.0-or-later. Newer mice
//! take colors light by light. Older ones are told a steady color for each part, which is what the
//! C++ calls "Direct" on them too; they forget it unless they get message 0x50 0x03, which is never
//! sent.

use super::changed::{Changed, full, row};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

const SIZE: usize = 65;
/// Lights in one message of a newer mouse.
const ROOM: usize = 5;

/// `Model::kind`. Newer mice: this and how many lights.
const LIGHTS: u16 = 0x100;
/// The first Spatha.
const SPATHA: u16 = 0x200;
/// Older mice: one bit for each part they have.
const LOGO: u16 = 1;
const WHEEL: u16 = 2;
const BELOW: u16 = 4;
/// Full brightness is 100 instead of 4.
const HUNDRED: u16 = 0x10;
/// Its message has room for a second color.
const TWO: u16 = 0x20;

const fn m(name: &'static str, product: u16, interface: i32, kind: u16) -> Model {
    Model { vendor: 0x0B05, product, interface: Some(interface), page: Some(0xFF01), usage: None, name, kind }
}

const MODELS: &[Model] = &[
    m("ASUS ROG Gladius II Core", 0x18DD, 0, LOGO | WHEEL),
    m("ASUS ROG Gladius II", 0x1845, 2, LOGO | WHEEL | BELOW),
    m("ASUS ROG Gladius II Origin", 0x1877, 2, LOGO | WHEEL | BELOW),
    m("ASUS ROG Gladius II Origin PNK LTD", 0x18CD, 2, WHEEL | BELOW | TWO),
    m("ASUS ROG Gladius II Origin COD", 0x18B1, 2, LOGO | WHEEL | BELOW),
    Model { page: Some(0xFF13), ..m("ASUS ROG Gladius II Wireless", 0x189E, 1, LOGO | WHEEL) },
    m("ASUS ROG Gladius II Wireless", 0x18A0, 2, LOGO | WHEEL),
    m("ASUS ROG Gladius III", 0x197B, 0, LOGO | WHEEL | BELOW | HUNDRED),
    m("ASUS ROG Gladius III Core", 0x1C8D, 0, LOGO | WHEEL | HUNDRED),
    m("ASUS ROG Gladius III Wireless USB", 0x197D, 0, LOGO | WHEEL | BELOW | HUNDRED),
    m("ASUS ROG Gladius III Wireless 2.4Ghz", 0x197F, 0, LOGO | WHEEL | BELOW | HUNDRED),
    m("ASUS ROG Gladius III Wireless Bluetooth", 0x1981, 0, LOGO | WHEEL | BELOW | HUNDRED),
    m("ASUS ROG Gladius III Wireless AimPoint USB", 0x1A70, 0, LIGHTS | 1),
    m("ASUS ROG Gladius III Wireless AimPoint 2.4Ghz", 0x1A72, 0, LIGHTS | 1),
    m("ASUS ROG Chakram (Wireless)", 0x18E5, 0, LOGO | WHEEL | BELOW),
    m("ASUS ROG Chakram (Wired)", 0x18E3, 0, LOGO | WHEEL | BELOW),
    m("ASUS ROG Chakram Core", 0x1958, 0, LOGO | WHEEL),
    m("ASUS ROG Chakram X USB", 0x1A18, 0, LIGHTS | 9),
    m("ASUS ROG Chakram X 2.4GHz", 0x1A1A, 0, LIGHTS | 9),
    m("ASUS ROG Spatha X USB", 0x1977, 0, LIGHTS | 5),
    m("ASUS ROG Spatha X 2.4GHz", 0x1979, 0, LIGHTS | 5),
    m("ASUS ROG Pugio", 0x1846, 2, LOGO | WHEEL | BELOW),
    m("ASUS ROG Pugio II (Wired)", 0x1906, 0, LOGO | WHEEL | BELOW),
    m("ASUS ROG Pugio II (Wireless)", 0x1908, 0, LOGO | WHEEL | BELOW),
    m("ASUS ROG Strix Impact", 0x1847, 2, LOGO),
    m("ASUS ROG Strix Impact II", 0x18E1, 0, LOGO | WHEEL | BELOW),
    m("ASUS ROG Strix Impact II Gundam", 0x189E, 0, LOGO | WHEEL),
    m("ASUS ROG Strix Impact II Electro Punk", 0x1956, 0, LOGO | WHEEL | BELOW),
    m("ASUS ROG Strix Impact II Moonlight White", 0x19D2, 0, LOGO | WHEEL | BELOW),
    m("ASUS ROG Strix Impact II Wireless USB", 0x1947, 0, LOGO | WHEEL),
    m("ASUS ROG Strix Impact II Wireless 2.4 Ghz", 0x1949, 0, LOGO | WHEEL),
    m("ASUS ROG Strix Impact III", 0x1A88, 0, LIGHTS | 2),
    m("ASUS ROG Keris", 0x195C, 0, LOGO | WHEEL),
    m("ASUS ROG Keris Wireless USB", 0x195E, 0, LOGO | WHEEL),
    m("ASUS ROG Keris Wireless 2.4Ghz", 0x1960, 0, LOGO | WHEEL),
    m("ASUS ROG Keris Wireless Bluetooth", 0x1962, 0, LOGO | WHEEL),
    m("ASUS ROG Keris Wireless AimPoint USB", 0x1A66, 0, LIGHTS | 1),
    m("ASUS ROG Keris Wireless AimPoint 2.4Ghz", 0x1A68, 0, LIGHTS | 1),
    m("ASUS TUF Gaming M3", 0x1910, 1, LOGO),
    m("ASUS TUF Gaming M3 Gen II", 0x1A9B, 2, LOGO | HUNDRED),
    m("ASUS TUF Gaming M5", 0x1898, 2, LOGO),
    Model { page: Some(0x0008), ..m("ASUS ROG Spatha Wired", 0x181C, 1, SPATHA) },
    Model { page: Some(0x0008), ..m("ASUS ROG Spatha Wireless", 0x1824, 1, SPATHA) },
];

pub struct AsusMouse {
    wire: AnyWire,
    kind: u16,
    /// Its parts, or its lights.
    parts: Vec<u8>,
    sent: Changed,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let kind = model.kind;
    let parts = match kind & (LIGHTS | SPATHA) {
        LIGHTS => (0..kind as u8).collect(),
        SPATHA => vec![0, 1, 2],
        _ => (0..3).filter(|p| kind >> p & 1 == 1).collect(),
    };
    Ok(Box::new(AsusMouse { wire, kind, parts, sent: Changed::default() }))
}

impl Light for AsusMouse {
    fn spots(&self) -> Vec<(f32, f32)> {
        row(self.parts.len())
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let (wire, kind, parts) = (&mut self.wire, self.kind, &self.parts);
        let colors = full(colors, parts.len());
        match kind & (LIGHTS | SPATHA) {
            LIGHTS => self.sent.show(&colors, ROOM, |at, part| {
                let mut m = vec![0x51, 0x29, part.len() as u8, 0, at as u8];
                m.extend(part.iter().flatten());
                send(wire, &m)
            }),
            SPATHA => self.sent.show(&colors, 3, |_, part| {
                let mut m = [0; 33];
                (m[0], m[2]) = (0x10, 0xF0);
                part.iter().flatten().zip(&mut m[4..]).for_each(|(c, b)| *b = *c);
                wire.set_feature(&m)
            }),
            _ => self.sent.show(&colors, 1, |at, part| {
                let full = if kind & HUNDRED != 0 { 100 } else { 4 };
                let mut m = vec![0x51, 0x28, parts[at], 0, 0, full];
                if kind & TWO != 0 {
                    m.push(0);
                }
                m.extend(part[0]);
                // Old answers out of the way, then its "done".
                for _ in 0..64 {
                    if wire.read(Duration::ZERO)?.is_none() {
                        break;
                    }
                }
                send(wire, &m)?;
                wire.read(Duration::from_millis(10)).map(|_| ())
            }),
        }
    }
}

fn send(wire: &mut AnyWire, what: &[u8]) -> Result<(), String> {
    let mut m = [0; SIZE];
    m[1..=what.len()].copy_from_slice(what);
    wire.write(&m)
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    /// What a mouse gets for lights 1, 2, 3 in the colors 10 11 12, 20 21 22 and so on.
    fn told(product: u16, interface: i32) -> (usize, Vec<(Way, Vec<u8>)>) {
        let (t, wire) = twin(|_, m| vec![m[1..].to_vec()]);
        let model = MODELS.iter().find(|m| m.product == product && m.interface == Some(interface)).unwrap();
        let mut light = open(wire, model, &Seen::default(), &[]).unwrap();
        let n = light.spots().len();
        light.show(&(1..=n as u8).map(|i| [i * 10, i * 10 + 1, i * 10 + 2]).collect::<Vec<_>>()).unwrap();
        let log = t.lock().unwrap().log.clone();
        light.show(&[]).unwrap();
        light.show(&[[1; 3]; 50]).unwrap();
        t.lock().unwrap().gone = true;
        assert!(light.show(&[[2; 3]; 9]).is_err());
        (n, log)
    }

    #[test]
    fn pictures_byte_by_byte() {
        let padded = |start: &[u8], n: usize| { let mut v = start.to_vec(); v.resize(n, 0); v };
        let w = |m: &[u8]| (Way::Write, padded(m, 65));
        // Chakram X: nine lights in two messages.
        let first = [0, 0x51, 0x29, 5, 0, 0, 10, 11, 12, 20, 21, 22, 30, 31, 32, 40, 41, 42, 50, 51, 52];
        let second = [0, 0x51, 0x29, 4, 0, 5, 60, 61, 62, 70, 71, 72, 80, 81, 82, 90, 91, 92];
        assert_eq!(told(0x1A18, 0), (9, vec![w(&first), w(&second)]));
        // Gladius II: logo, wheel, below.
        let g = |part, c: u8| w(&[0, 0x51, 0x28, part, 0, 0, 4, c, c + 1, c + 2]);
        assert_eq!(told(0x1845, 2), (3, vec![g(0, 10), g(1, 20), g(2, 30)]));
        // The pink one has no logo and a byte more.
        let p = |part, c: u8| w(&[0, 0x51, 0x28, part, 0, 0, 4, 0, c, c + 1, c + 2]);
        assert_eq!(told(0x18CD, 2), (2, vec![p(1, 10), p(2, 20)]));
        assert_eq!(told(0x1A9B, 2), (1, vec![w(&[0, 0x51, 0x28, 0, 0, 0, 100, 10, 11, 12])]));
        let spatha = [0x10, 0, 0xF0, 0, 10, 11, 12, 20, 21, 22, 30, 31, 32];
        assert_eq!(told(0x181C, 1), (3, vec![(Way::Feature, padded(&spatha, 33))]));
    }
}
