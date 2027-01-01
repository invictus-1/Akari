//! Thermaltake's controllers for Riing, Riing Quad and Riing Trio fans.
//!
//! How they talk is from the OpenRGB project: ThermaltakeRiingController.cpp by CalcProgrammer1,
//! ThermaltakeRiingQuadController.cpp by Dr_No and ThermaltakeRiingTrioController.cpp by Sam B
//! (4rcheria), SPDX-License-Identifier: GPL-2.0-or-later. These controllers steer the speed of the
//! fans too; no message here has anything to do with it.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::Duration;

const PLAIN: u16 = 0;
const QUAD: u16 = 1;
const TRIO: u16 = 2;

const fn hub(product: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x264A, product, interface: None, page: None, usage: None, name, kind }
}

/// Each controller has a number of its own for each place on its little switch.
const fn hubs<const N: usize>(first: u16, kind: u16, name: &'static str) -> [Model; N] {
    let mut all = [hub(first, kind, name); N];
    let mut i = 0;
    while i < N {
        all[i].product = first + i as u16;
        i += 1;
    }
    all
}

const ALL: [Model; 17 + 18 + 16] = {
    let riing = hubs::<17>(0x1FA5, PLAIN, "Thermaltake Riing");
    let quad = hubs::<17>(0x2260, QUAD, "Thermaltake Riing Quad");
    let trio = hubs::<11>(0x2135, TRIO, "Thermaltake Riing Trio");
    let more = hubs::<5>(0x2141, TRIO, "Thermaltake Riing Trio");
    let mut all = [hub(0x232B, QUAD, "Thermaltake Riing Quad"); 51];
    let mut i = 0;
    while i < 17 {
        all[i] = riing[i];
        all[17 + i] = quad[i];
        if i < 11 {
            all[34 + i] = trio[i];
        }
        if i < 5 {
            all[45 + i] = more[i];
        }
        i += 1;
    }
    all
};
const MODELS: &[Model] = &ALL;

pub const FAMILY: Family = Family { models: MODELS, open };

const PORTS: usize = 5;
/// Lights in one message of a Trio.
const ROOM: usize = 19;

struct Riing {
    wire: AnyWire,
    kind: u16,
    zones: Vec<Zone>,
    sent: Vec<Option<Vec<Color>>>,
    shown: u32,
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    // How many lights the usual fan of each kind has, and how many a port takes.
    let (count, most) = match model.kind {
        PLAIN => (12, 20),
        QUAD => (54, 60),
        _ => (30, 54),
    };
    let mut hello = vec![0; if model.kind == QUAD { 193 } else { 65 }];
    hello[1..3].copy_from_slice(&[0xFE, 0x33]);
    wire.write(&hello)?;
    wire.read(Duration::from_millis(250))?;
    let zones = (1..=PORTS).map(|p| Zone { name: format!("Port {p}"), count, most, group: 1 }).collect();
    Ok(Box::new(Riing { wire, kind: model.kind, zones, sent: vec![None; PORTS], shown: 0 }))
}

impl Riing {
    fn paint(&mut self, port: usize, colors: &[Color]) -> Result<(), String> {
        let p = port as u8 + 1;
        // Green, red, blue: that is the order of these lights.
        let bytes: Vec<u8> = colors.iter().flat_map(|[r, g, b]| [*g, *r, *b]).collect();
        if self.kind != TRIO {
            let (size, way) = if self.kind == QUAD { (193, 0x24) } else { (65, 0x18) };
            return self.send(size, &[0x32, 0x52, p, way], &bytes);
        }
        // Always two messages at least, even for few lights.
        let parts = colors.len().div_ceil(ROOM).max(2);
        for i in 0..parts {
            let part = bytes.chunks(ROOM * 3).nth(i).unwrap_or(&[]);
            self.send(65, &[0x32, 0x52, p, 0x24, 0x03, i as u8 + 1, 0], part)?;
        }
        Ok(())
    }

    /// The plain Riing answers each message, the others don't. What it says doesn't matter.
    fn send(&mut self, size: usize, head: &[u8], rest: &[u8]) -> Result<(), String> {
        let mut m = vec![0; size];
        m[1..=head.len()].copy_from_slice(head);
        m[head.len() + 1..][..rest.len()].copy_from_slice(rest);
        self.wire.write(&m)?;
        if self.kind == PLAIN {
            self.wire.read(Duration::from_millis(100))?;
        }
        Ok(())
    }
}

impl Light for Riing {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for p in 0..PORTS {
            let all: Vec<Color> = rest.by_ref().take(self.zones[p].count).collect();
            // A port that stays as it is waits for its turn. Quad and Trio go back to their own colors
            // when they hear nothing for three seconds, so there it is always every port's turn.
            let turn = self.kind != PLAIN || self.shown as usize % 16 == p;
            if all.is_empty() || (self.sent[p].as_ref() == Some(&all) && !turn) {
                continue;
            }
            self.sent[p] = None;
            self.paint(p, &all)?;
            self.sent[p] = Some(all);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn plug(product: u16, counts: [usize; 5]) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![vec![0xFC]]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        let mut l = open(wire, model, &Seen::default(), &[]).unwrap();
        l.zones().iter_mut().zip(counts).for_each(|(z, n)| z.count = n);
        (t, l)
    }

    fn long(size: usize, what: &[u8]) -> Vec<u8> {
        let mut m = what.to_vec();
        m.resize(size, 0);
        m
    }

    #[test]
    fn a_picture_on_each() {
        let (t, mut l) = plug(0x1FA5, [0, 2, 0, 0, 0]);
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        assert_eq!(t.lock().unwrap().sent(Way::Write), [long(65, &[0, 0xFE, 0x33]), long(65, &[0, 0x32, 0x52, 2, 0x18, 2, 1, 3, 5, 4, 6])]);

        let (t, mut l) = plug(0x232B, [0, 0, 0, 0, 2]);
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        assert_eq!(t.lock().unwrap().sent(Way::Write), [long(193, &[0, 0xFE, 0x33]), long(193, &[0, 0x32, 0x52, 5, 0x24, 2, 1, 3, 5, 4, 6])]);

        let (t, mut l) = plug(0x2145, [20, 0, 1, 0, 0]);
        assert_eq!(l.spots().len(), 21);
        l.show(&[[1, 2, 3]; 21]).unwrap();
        let mut first = vec![0, 0x32, 0x52, 1, 0x24, 3, 1, 0];
        first.extend([2, 1, 3].repeat(19));
        assert_eq!(
            t.lock().unwrap().sent(Way::Write),
            [
                long(65, &[0, 0xFE, 0x33]),
                first,
                long(65, &[0, 0x32, 0x52, 1, 0x24, 3, 2, 0, 2, 1, 3]),
                long(65, &[0, 0x32, 0x52, 3, 0x24, 3, 1, 0, 2, 1, 3]),
                long(65, &[0, 0x32, 0x52, 3, 0x24, 3, 2, 0]),
            ]
        );
    }

    #[test]
    fn all_numbers_are_there_once() {
        let mut all: Vec<u16> = MODELS.iter().map(|m| m.product).collect();
        let want: Vec<u16> = (0x1FA5..=0x1FB5).chain(0x2135..=0x213F).chain(0x2141..=0x2145).chain(0x2260..=0x2270).chain([0x232B]).collect();
        all.sort();
        assert_eq!(all, want);
        assert!(MODELS.iter().all(|m| m.kind == match m.product { 0x1FA5..=0x1FB5 => PLAIN, 0x2135..=0x2145 => TRIO, _ => QUAD }));
    }

    #[test]
    fn fullest_ports_steady_pictures_and_a_pulled_plug() {
        for product in [0x1FA5, 0x2260, 0x2135] {
            let (t, mut l) = plug(product, [0; 5]);
            l.zones().iter_mut().for_each(|z| z.count = z.most);
            let n = l.spots().len();
            l.show(&vec![[7; 3]; n]).unwrap();
            let once = t.lock().unwrap().log.len();
            // A steady picture is told again, one port at a time.
            (0..16).for_each(|_| l.show(&vec![[7; 3]; n]).unwrap());
            assert!(t.lock().unwrap().log.len() > once);
            t.lock().unwrap().gone = true;
            assert!(l.show(&vec![[8; 3]; n]).is_err());
        }
    }
}
