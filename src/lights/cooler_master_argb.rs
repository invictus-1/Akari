//! Cooler Master's hubs for strips and fans: ARGB controller and small ARGB controller.
//!
//! How they talk is from the OpenRGB project: CMARGBController.cpp and CMSmallARGBController.cpp by
//! Dr_No, SPDX-License-Identifier: GPL-2.0-or-later. Only the firmware that OpenRGB knows a live mode
//! for is driven; it is told by the serial number, as there.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::Duration;

const fn hub(product: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x2516, product, interface: Some(0), page: Some(0xFF00), usage: Some(1), name, kind }
}

/// `kind` is the number of ports.
const MODELS: &[Model] = &[hub(0x1011, 4, "Cooler Master ARGB controller"), hub(0x1000, 1, "Cooler Master small ARGB controller")];

pub const FAMILY: Family = Family { models: MODELS, open };

const MOST: usize = 48;

struct Argb {
    wire: AnyWire,
    zones: Vec<Zone>,
    small: bool,
    sent: Vec<Option<Vec<Color>>>,
    shown: u32,
}

fn open(mut wire: AnyWire, model: &Model, seen: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let small = model.kind == 1;
    if seen.serial != if small { "A202104052336" } else { "A202105291658" } {
        return Err("has a firmware without live colors".into());
    }
    if small {
        send(&mut wire, &[0x80, 0x10, 0x01, 0x00, 0x02])?;
        send(&mut wire, &[0x80, 0x0B, 0x02, 0x01, 0xFE, 0x00, 0x10, 0xFF])?;
        wire.read(Duration::from_millis(250))?;
    } else {
        send(&mut wire, &[0x80, 0x01, 0x01, 0x02])?;
    }
    let zones: Vec<Zone> = (1..=model.kind).map(|p| Zone { name: format!("Port {p}"), count: 24, most: MOST, group: 1 }).collect();
    Ok(Box::new(Argb { wire, sent: vec![None; zones.len()], zones, small, shown: 0 }))
}

fn send(wire: &mut AnyWire, what: &[u8]) -> Result<(), String> {
    let mut m = [0; 65];
    m[1..=what.len()].copy_from_slice(what);
    wire.write(&m)
}

impl Argb {
    fn paint(&mut self, port: usize, colors: &[Color]) -> Result<(), String> {
        let count = colors.len() as u8;
        let mut all = if self.small { vec![0x10, 0x02, 0xFF, count] } else { vec![0x07, port as u8, count] };
        all.extend(colors.iter().flatten());
        // Each message starts with its number; the last one has the highest bit set.
        let parts = all.chunks(63).count();
        for (i, part) in all.chunks(63).enumerate() {
            let last = if i + 1 == parts { 0x80 } else { 0 };
            send(&mut self.wire, &[&[i as u8 | last], part].concat())?;
        }
        Ok(())
    }
}

impl Light for Argb {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for p in 0..self.zones.len() {
            let all: Vec<Color> = rest.by_ref().take(self.zones[p].count).collect();
            // A port that stays as it is waits for its turn.
            let turn = self.shown as usize % 64 == p;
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
    use super::super::twin::{Way, twin};
    use super::*;

    fn seen(serial: &str) -> Seen {
        Seen { serial: serial.into(), ..Default::default() }
    }

    #[test]
    fn a_picture_on_the_large_one() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, &MODELS[0], &seen("A202105291658"), &[]).unwrap();
        l.zones().iter_mut().zip([0, 22, 1, 0]).for_each(|(z, n)| z.count = n);
        assert_eq!(l.spots().len(), 23);
        l.show(&(0..23).map(|i| [i, 50 + i, 100 + i]).collect::<Vec<_>>()).unwrap();
        let (mut on, mut a, mut b, mut c) = ([0u8; 65], [0u8; 65], [0u8; 65], [0u8; 65]);
        on[..5].copy_from_slice(&[0, 0x80, 1, 1, 2]);
        // 20 lights fit behind the head of the first message, the other two come in the second.
        a[..5].copy_from_slice(&[0, 0, 7, 1, 22]);
        b[1] = 0x81;
        (0..20u8).for_each(|i| a[5 + i as usize * 3..][..3].copy_from_slice(&[i, 50 + i, 100 + i]));
        b[2..8].copy_from_slice(&[20, 70, 120, 21, 71, 121]);
        c[..8].copy_from_slice(&[0, 0x80, 7, 2, 1, 22, 72, 122]);
        assert_eq!(t.lock().unwrap().sent(Way::Write), [on, a, b, c]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 23]).is_err());
    }

    #[test]
    fn a_picture_on_the_small_one() {
        let (t, wire) = twin(|_, _| vec![vec![0xFF; 3]]);
        let mut l = open(wire, &MODELS[1], &seen("A202104052336"), &[]).unwrap();
        l.zones()[0].count = 20;
        l.show(&(0..20).map(|i| [i, 50 + i, 100 + i]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[0][..7], [0, 0x80, 0x10, 1, 0, 2, 0]);
        assert_eq!(sent[1][..10], [0, 0x80, 0x0B, 2, 1, 0xFE, 0, 0x10, 0xFF, 0]);
        // 59 bytes of colors in the first: the last blue is in the second.
        assert_eq!(sent[2][..9], [0, 0, 0x10, 2, 0xFF, 20, 0, 50, 100]);
        assert_eq!(sent[2][63..], [19, 69]);
        assert_eq!(sent[3][..4], [0, 0x81, 119, 0]);
    }

    #[test]
    fn other_firmware_is_left_alone() {
        for (model, serial) in [(0, "A202011171238"), (0, ""), (1, "A202105291658")] {
            let (t, wire) = twin(|_, _| vec![]);
            assert!(open(wire, &MODELS[model], &seen(serial), &[]).is_err());
            assert!(t.lock().unwrap().log.is_empty());
        }
    }
}
