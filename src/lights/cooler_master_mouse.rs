//! Cooler Master's mice MM711, MM530, MM720, MM730 and MM712.
//!
//! How they talk is from the OpenRGB project: CMMM711Controller.cpp by Dr_No,
//! CMMMController.cpp by Dr_No and Dracrius,
//! CMMM712Controller.cpp by Dr_No and Frans Meulenbroeks, SPDX-License-Identifier: GPL-2.0-or-later.
//! Their message that saves (0x50 0x55, on the MM712 0x54 0x81 0x01) is left out on purpose.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

const fn mouse(product: u16, name: &'static str) -> Model {
    Model { vendor: 0x2516, product, interface: Some(1), page: Some(0xFF00), usage: Some(1), name, kind: product }
}

const MM711: u16 = 0x0101;
const MM530: u16 = 0x0065;
const MM712: u16 = 0x0169;

const MODELS: &[Model] = &[
    mouse(MM711, "Cooler Master MM711"),
    mouse(MM530, "Cooler Master MM530"),
    mouse(0x0141, "Cooler Master MM720"),
    mouse(0x0165, "Cooler Master MM730"),
    Model { vendor: 0x2516, product: MM712, interface: Some(3), page: Some(0xFF0A), usage: Some(2), name: "Cooler Master MM712", kind: MM712 },
];

pub const FAMILY: Family = Family { models: MODELS, open };

const ANSWER: Duration = Duration::from_millis(250);

struct Mouse {
    wire: AnyWire,
    model: u16,
    sent: Vec<Color>,
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let mut m = Mouse { wire, model: model.kind, sent: vec![], shown: 0 };
    if m.model == MM712 {
        m.ask(&[0x44, 0x81, 0x02])?;
        m.send(&[0x5A, 0x81, 0x02], 0)?;
        return Ok(Box::new(m));
    }
    m.ask(&[0x41, 0x80])?;
    if m.model != MM711 {
        // These need the mode in which each light has its own color.
        let mode = if m.model == MM530 { 0x2C } else { 0x2B };
        m.ask(&[0x51, 0x30])?;
        m.send(&[0x51, mode, 0, 0, 0xB0, 0, 0x20, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0], 0xFF)?;
        m.wire.read(ANSWER)?;
        m.ask(&[0x51, 0x28, 0, 0, 0xB0])?;
    }
    Ok(Box::new(m))
}

impl Mouse {
    fn send(&mut self, what: &[u8], rest: u8) -> Result<(), String> {
        let mut m = [rest; 65];
        m[0] = 0;
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)
    }

    /// What it answers doesn't matter, only that it had the time to.
    fn ask(&mut self, what: &[u8]) -> Result<(), String> {
        self.send(what, 0)?;
        self.wire.read(ANSWER).map(|_| ())
    }
}

impl Light for Mouse {
    /// From the front to the back of the mouse: wheel, buttons where they have their own, logo.
    fn spots(&self) -> Vec<(f32, f32)> {
        match self.model {
            MM712 => vec![(0.5, 0.8)],
            MM530 => vec![(0.5, 0.2), (0.3, 0.3), (0.5, 0.8)],
            _ => vec![(0.5, 0.2), (0.5, 0.8)],
        }
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let n = self.spots().len();
        let now: Vec<Color> = colors.iter().copied().chain(std::iter::repeat([0; 3])).take(n).collect();
        self.shown = self.shown.wrapping_add(1);
        if self.sent == now && self.shown % 64 != 0 {
            return Ok(());
        }
        self.sent.clear();
        if self.model == MM712 {
            let [r, g, b] = now[0];
            self.send(&[0x5A, 0x81, 0x03, r, g, b], 0)?;
        } else {
            let order: &[usize] = if self.model == MM530 { &[1, 2, 0] } else { &[0, 1] };
            let mut m = vec![0x51, 0xA8, 0, 0];
            m.extend(order.iter().flat_map(|i| now[*i]));
            self.ask(&m)?;
        }
        self.sent = now;
        Ok(())
    }

    /// Only the MM712 has a message for it.
    fn release(&mut self) -> Result<(), String> {
        self.sent.clear();
        if self.model == MM712 {
            self.send(&[0x5A, 0x81, 0x01], 0)?;
            self.ask(&[0x44, 0x81, 0x02])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn plug(product: u16) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, m| vec![m.to_vec()]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]).unwrap())
    }

    fn long(what: &[u8], rest: u8) -> Vec<u8> {
        let mut m = what.to_vec();
        m.resize(65, rest);
        m
    }

    #[test]
    fn a_picture_on_each() {
        let (t, mut l) = plug(MM711);
        assert_eq!(l.spots().len(), 2);
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        assert_eq!(t.lock().unwrap().sent(Way::Write), [long(&[0, 0x41, 0x80], 0), long(&[0, 0x51, 0xA8, 0, 0, 1, 2, 3, 4, 5, 6], 0)]);

        let (t, mut l) = plug(MM530);
        // Wheel, buttons, logo here; buttons, logo, wheel there.
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
        assert_eq!(
            t.lock().unwrap().sent(Way::Write),
            [
                long(&[0, 0x41, 0x80], 0),
                long(&[0, 0x51, 0x30], 0),
                long(&[0, 0x51, 0x2C, 0, 0, 0xB0, 0, 0x20, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0], 0xFF),
                long(&[0, 0x51, 0x28, 0, 0, 0xB0], 0),
                long(&[0, 0x51, 0xA8, 0, 0, 4, 5, 6, 7, 8, 9, 1, 2, 3], 0),
            ]
        );

        let (t, mut l) = plug(MM712);
        l.show(&[[1, 2, 3]]).unwrap();
        l.release().unwrap();
        assert_eq!(
            t.lock().unwrap().sent(Way::Write),
            [&[0, 0x44, 0x81, 2][..], &[0, 0x5A, 0x81, 2], &[0, 0x5A, 0x81, 3, 1, 2, 3], &[0, 0x5A, 0x81, 1], &[0, 0x44, 0x81, 2]].map(|m| long(m, 0))
        );
    }

    #[test]
    fn never_saves_and_notices_a_pulled_plug() {
        for m in MODELS {
            let (t, mut l) = plug(m.product);
            l.show(&[[9; 3]; 3]).unwrap();
            l.release().unwrap();
            assert!(t.lock().unwrap().sent(Way::Write).iter().all(|m| m[1] != 0x50 && m[1] != 0x54));
            t.lock().unwrap().gone = true;
            assert!(l.show(&[[8; 3]; 3]).is_err());
        }
    }
}
