//! Corsair's Lighting Node Core and Pro, Commander Pro, and the cases and kits with one inside.
//!
//! How they talk is from the OpenRGB project: CorsairLightingNodeController.cpp by Adam Honse,
//! SPDX-License-Identifier: GPL-2.0-or-later. Its own effects (0x34, 0x35, 0x37) stay in the device
//! and are left out on purpose, and so is its brightness (0x39). The Commander Pro also steers fans;
//! the messages here are only about lights.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::{Duration, Instant};

pub const FAMILY: Family = Family { models: MODELS, open };

/// `kind` is the number of its ports.
const fn model(product: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x1B1C, product, interface: None, page: None, usage: None, name, kind }
}

const MODELS: &[Model] = &[
    model(0x0C1A, "Corsair Lighting Node Core", 1),
    model(0x0C0B, "Corsair Lighting Node Pro", 2),
    model(0x0C10, "Corsair Commander Pro", 2),
    model(0x0C1E, "Corsair LS100 Lighting Kit", 1),
    model(0x1D00, "Corsair 1000D Obsidian", 2),
    model(0x1D04, "Corsair SPEC OMEGA RGB", 2),
    model(0x0C23, "Corsair LT100", 2),
];

const SIZE: usize = 65;
const ANSWER: Duration = Duration::from_millis(15);
/// Lights in one message.
const ROOM: usize = 50;
const MOST: usize = 204;
/// Until the person says what hangs on it.
const USUAL: usize = 60;
/// Without a message for 20 seconds it plays its rainbow again.
const REMIND: Duration = Duration::from_secs(5);

const DIRECT: u8 = 0x32;
const COMMIT: u8 = 0x33;
const PORT_STATE: u8 = 0x38;
const SOFTWARE: u8 = 2;

struct Node {
    wire: AnyWire,
    zones: Vec<Zone>,
    sent: Vec<Option<Vec<Color>>>,
    /// When it last heard from us.
    told: Option<Instant>,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let zones: Vec<Zone> = (1..=model.kind).map(|p| Zone { name: format!("Port {p}"), count: USUAL, most: MOST, group: 1 }).collect();
    Ok(Box::new(Node { wire, sent: vec![None; zones.len()], zones, told: None }))
}

impl Node {
    /// It answers every message, and what it says doesn't matter.
    fn send(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; SIZE];
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)?;
        self.wire.read(ANSWER).map(|_| ())
    }

    fn commit(&mut self) -> Result<(), String> {
        self.send(&[COMMIT, 0xFF])?;
        self.told = Some(Instant::now());
        Ok(())
    }
}

impl Light for Node {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for port in 0..self.zones.len() {
            let all: Vec<Color> = rest.by_ref().take(self.zones[port].count.min(MOST)).collect();
            if all.is_empty() || self.sent[port].as_ref() == Some(&all) {
                continue;
            }
            self.sent[port] = None;
            self.send(&[PORT_STATE, port as u8, SOFTWARE])?;
            for (n, part) in all.chunks(ROOM).enumerate() {
                for channel in 0..3 {
                    let mut m = vec![DIRECT, port as u8, (n * ROOM) as u8, part.len() as u8, channel as u8];
                    m.extend(part.iter().map(|c| c[channel]));
                    self.send(&m)?;
                }
            }
            self.commit()?;
            self.sent[port] = Some(all);
        }
        if self.told.is_some_and(|t| t.elapsed() >= REMIND) {
            self.commit()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way, twin};

    fn start(product: u16, answer: Option<Vec<u8>>) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(move |_, _| answer.clone().into_iter().collect());
        let m = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, m, &Seen::default(), &[]).unwrap())
    }

    fn message(start: &[u8]) -> Vec<u8> {
        let mut m = start.to_vec();
        m.resize(65, 0);
        m
    }

    #[test]
    fn a_picture_goes_out_as_the_original_does_it() {
        let (t, mut l) = start(0x0C0B, Some(vec![0; 16]));
        assert!(t.lock().unwrap().log.is_empty());
        assert_eq!((l.zones().len(), l.zones()[1].most), (2, 204));
        l.zones()[0].count = 2;
        l.zones()[1].count = 51;
        assert_eq!(l.spots().len(), 53);
        let mut colors = vec![[1, 2, 3], [4, 5, 6]];
        colors.extend([[7, 8, 9]; 51]);
        l.show(&colors).unwrap();
        let fifty = |channel: u8, v: u8| {
            let mut m = vec![0, 0x32, 1, 0, 50, channel];
            m.extend([v; 50]);
            message(&m)
        };
        assert_eq!(
            t.lock().unwrap().sent(Way::Write),
            [
                message(&[0, 0x38, 0, 2]),
                message(&[0, 0x32, 0, 0, 2, 0, 1, 4]),
                message(&[0, 0x32, 0, 0, 2, 1, 2, 5]),
                message(&[0, 0x32, 0, 0, 2, 2, 3, 6]),
                message(&[0, 0x33, 0xFF]),
                message(&[0, 0x38, 1, 2]),
                fifty(0, 7),
                fifty(1, 8),
                fifty(2, 9),
                message(&[0, 0x32, 1, 50, 1, 0, 7]),
                message(&[0, 0x32, 1, 50, 1, 1, 8]),
                message(&[0, 0x32, 1, 50, 1, 2, 9]),
                message(&[0, 0x33, 0xFF]),
            ]
        );
    }

    #[test]
    fn what_stays_the_same_is_not_sent_again() {
        let (t, mut l) = start(0x0C10, None);
        l.zones()[1].count = 0;
        l.show(&[[9; 3]; 60]).unwrap();
        // One port: its state, two parts of three channels, done.
        assert_eq!(t.lock().unwrap().log.len(), 8);
        l.show(&[[9; 3]; 60]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 8);
        l.show(&[[8; 3]; 60]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 16);
    }

    #[test]
    fn a_full_port_stays_inside_its_messages() {
        let (t, mut l) = start(0x0C1A, Some(vec![0xFF; 300]));
        assert_eq!(l.zones().len(), 1);
        l.zones()[0].count = 9999;
        l.show(&[[1; 3]; 300]).unwrap();
        let t = t.lock().unwrap();
        // The fifth part begins at 200 and has four lights.
        assert_eq!(t.log.len(), 1 + 5 * 3 + 1);
        assert_eq!(t.log[13].1[..8], [0, 0x32, 0, 200, 4, 0, 1, 1]);
        assert!(t.log.iter().all(|(_, m)| m.len() == 65));
    }

    #[test]
    fn a_pulled_plug_is_an_error() {
        let (t, mut l) = start(0x0C0B, None);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[1; 3]; 120]).is_err());
        t.lock().unwrap().gone = false;
        l.show(&[[1; 3]; 120]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 16);
    }
}
