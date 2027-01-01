//! Cooler Master's monitors GM27-FQS and GM34-CWQ and the desk GD160.
//!
//! How they talk is from the OpenRGB project: CMMonitorController.cpp by Morgan Guimard (morg) and
//! CMGD160Controller.cpp by Logan Phillips (Eclipse), SPDX-License-Identifier: GPL-2.0-or-later. The
//! built-in effects and the desk's reset are left out on purpose.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};

const fn desk(product: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x2516, product, interface: Some(0), page: Some(0xFF00), usage: Some(1), name, kind }
}

const MONITOR: u16 = 0;
const DESK: u16 = 1;

const MODELS: &[Model] = &[
    desk(0x01BB, MONITOR, "Cooler Master GM27-FQS monitor"),
    desk(0x01BF, MONITOR, "Cooler Master GM34-CWQ monitor"),
    desk(0x01A9, DESK, "Cooler Master GD160 desk"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// Each picture of a side is this many messages, however few lights there are.
const MESSAGES: usize = 7;

struct Desk {
    wire: AnyWire,
    /// Number of each side, how many lights it has, and the number that goes with them.
    sides: &'static [(u8, usize, u8)],
    sent: Vec<Option<Vec<Color>>>,
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let sides: &[_] = if model.kind == DESK { &[(1, 96, 0xFF), (2, 96, 0xFF)] } else { &[(2, 47, 0x80)] };
    let mut d = Desk { wire, sides, sent: vec![None; sides.len()], shown: 0 };
    d.ours(1)?;
    Ok(Box::new(d))
}

impl Desk {
    fn send(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; 65];
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)
    }

    /// 1: the colors come from us. 0: it shows its own again.
    fn ours(&mut self, on: u8) -> Result<(), String> {
        self.sides.iter().try_for_each(|(side, ..)| self.send(&[0x80, 0x07, 0x02, *side, 0x00, on]))
    }
}

impl Light for Desk {
    fn spots(&self) -> Vec<(f32, f32)> {
        let rows = self.sides.len();
        let high = |r| if rows > 1 { r as f32 } else { 0.5 };
        self.sides.iter().enumerate().flat_map(|(r, (_, n, _))| (0..*n).map(move |i| (i as f32 / (n - 1) as f32, high(r)))).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for (s, (side, n, extra)) in self.sides.iter().enumerate() {
            let now: Vec<Color> = rest.by_ref().take(*n).collect();
            if self.sent[s].as_ref() == Some(&now) && self.shown as usize % 64 != s {
                continue;
            }
            self.sent[s] = None;
            let mut all = vec![0x07, 0x02, *side, 0x01, *extra];
            all.extend(now.iter().flatten());
            all.resize(MESSAGES * 63, 0);
            for (i, part) in all.chunks(63).enumerate() {
                let last = if i + 1 == MESSAGES { 0x80 } else { 0 };
                self.send(&[&[i as u8 | last], part].concat())?;
            }
            self.sent[s] = Some(now);
        }
        Ok(())
    }

    fn release(&mut self) -> Result<(), String> {
        self.sent.fill(None);
        self.ours(0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn a_picture_on_a_monitor() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[0], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 47);
        l.show(&(0..47).map(|i| [i, 50 + i, 100 + i]).collect::<Vec<_>>()).unwrap();
        l.release().unwrap();
        let log = t.lock().unwrap();
        let sent = log.sent(Way::Write);
        assert_eq!(sent.len(), 9);
        assert_eq!(sent[0][..8], [0, 0x80, 7, 2, 2, 0, 1, 0]);
        // 58 bytes of colors in the first message: 19 lights and the red of the next.
        assert_eq!(sent[1][..10], [0, 0, 7, 2, 2, 1, 0x80, 0, 50, 100]);
        assert_eq!(sent[1][64], 19);
        assert_eq!(sent[2][..7], [0, 1, 69, 119, 20, 70, 120]);
        assert_eq!(sent.iter().map(|m| m[1]).collect::<Vec<_>>(), [0x80, 0, 1, 2, 3, 4, 5, 0x86, 0x80]);
        assert!(sent[4][2..].iter().all(|b| *b == 0));
        assert_eq!(sent[8][..8], [0, 0x80, 7, 2, 2, 0, 0, 0]);
    }

    #[test]
    fn a_picture_on_the_desk() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[2], &Seen::default(), &[]).unwrap();
        assert_eq!(l.spots().len(), 192);
        t.lock().unwrap().log.clear();
        let mut picture = vec![[1, 2, 3]; 192];
        l.show(&picture).unwrap();
        // Only the right side changes.
        picture[191] = [7, 8, 9];
        l.show(&picture).unwrap();
        let log = t.lock().unwrap();
        let sent = log.sent(Way::Write);
        assert_eq!(sent.len(), 21);
        assert_eq!(sent[0][..10], [0, 0, 7, 2, 1, 1, 0xFF, 1, 2, 3]);
        assert_eq!(sent[14][..10], [0, 0, 7, 2, 2, 1, 0xFF, 1, 2, 3]);
        // Byte 285 of the colors: 58 in the first message, 63 in each of the next three.
        assert_eq!(sent[18][2 + 285 - 58 - 3 * 63..][..4], [7, 8, 9, 0]);
        drop(log);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 192]).is_err());
        assert!(l.release().is_err());
    }
}
