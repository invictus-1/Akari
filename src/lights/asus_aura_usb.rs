//! Smaller ASUS devices that talk like the Aura mainboards: the separate controllers for strips on
//! older boards, the ROG Aura Terminal, the lights of the Ryuo and Ryujin coolers, and newer ROG
//! monitors and the monitor light bar.
//!
//! How they talk is from the OpenRGB project: AsusAuraUSBController.cpp by Martin Hartl (inlart),
//! AsusAuraAddressableController.cpp by Adam Honse (CalcProgrammer1), AsusAuraRyuoAIOController.cpp by
//! Cooper Hall (geobot19) and AsusMonitorController.cpp by Morgan Guimard (morg),
//! SPDX-License-Identifier: GPL-2.0-or-later. Nothing here touches the coolers' pump, fans or screen.

use super::changed::{Changed, full, row};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

const ID: u8 = 0xEC;
const SIZE: usize = 65;
const ANSWER: Duration = Duration::from_millis(500);
/// Lights in one message.
const ROOM: usize = 20;
/// More than this on one header needs another way of counting.
const MOST_ON_HEADER: usize = 240;
/// Until the person says how long their strip is.
const USUAL_ON_HEADER: usize = 60;
const DIRECT: u8 = 0xFF;

/// `Model::kind`. Coolers: how many lights.
const HEADERS: u16 = 0x100;
const MONITOR: u16 = 0x200;

const fn m(name: &'static str, product: u16, kind: u16) -> Model {
    Model { vendor: 0x0B05, product, interface: None, page: None, usage: None, name, kind }
}

const fn cooler(name: &'static str, product: u16, lights: u16) -> Model {
    Model { page: Some(0xFF72), usage: Some(0xA1), ..m(name, product, lights) }
}

const fn monitor(name: &'static str, product: u16, interface: i32) -> Model {
    Model { interface: Some(interface), page: Some(0xFF72), usage: Some(0xA1), ..m(name, product, MONITOR) }
}

const MODELS: &[Model] = &[
    m("ASUS Aura Addressable", 0x1867, HEADERS),
    m("ASUS Aura Addressable", 0x1872, HEADERS),
    m("ASUS Aura Addressable", 0x18A3, HEADERS),
    m("ASUS Aura Addressable", 0x18A5, HEADERS),
    m("ASUS ROG AURA Terminal", 0x1889, HEADERS),
    cooler("ASUS ROG Ryuo AIO", 0x1887, 12),
    cooler("ASUS ROG Ryujin AIO", 0x18AE, 5),
    monitor("ASUS ROG STRIX XG27AQDMG", 0x1BA3, 1),
    monitor("ASUS ROG STRIX XG27ACDNG", 0x1BC9, 1),
    monitor("ASUS ROG STRIX XG27UCG", 0x1BB4, 1),
    monitor("ASUS ROG SWIFT PG32UCDM", 0x1B2B, 1),
    monitor("ASUS ROG SWIFT PG32UCDMR", 0x1C9B, 1),
    monitor("ASUS ROG SWIFT PG32UCDP", 0x1BCA, 1),
    monitor("ASUS ROG Aura Monitor Light Bar", 0x1AC8, 2),
];

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(match model.kind {
        HEADERS => {
            let headers = table(&mut wire)?[4 + 0x02] as usize;
            if !(1..=8).contains(&headers) {
                return Err(format!("answers strangely: {headers} headers"));
            }
            let zones = (1..=headers).map(|h| Zone { name: format!("Header {h}"), count: USUAL_ON_HEADER, most: MOST_ON_HEADER, group: 1 }).collect();
            for h in 0..headers as u8 {
                send(&mut wire, &[0x3B, h, 0, DIRECT])?;
            }
            Box::new(Headers { wire, zones })
        }
        MONITOR => {
            let count = table(&mut wire)?[32] as usize;
            if !(1..=ROOM).contains(&count) {
                return Err(format!("answers strangely: {count} lights"));
            }
            send(&mut wire, &[0x35, 0, 0, 0, DIRECT, 0, 0, 1])?;
            Box::new(Single { wire, channel: 0x84, count, sent: Changed::default() })
        }
        lights => {
            send(&mut wire, &[0x3B, 0, 0x22, DIRECT])?;
            Box::new(Single { wire, channel: 0x80, count: lights as usize, sent: Changed::default() })
        }
    })
}

/// What the device says about itself.
fn table(wire: &mut AnyWire) -> Result<Vec<u8>, String> {
    for _ in 0..64 {
        if wire.read(Duration::from_millis(5))?.is_none() {
            break;
        }
    }
    send(wire, &[0xB0])?;
    match wire.read(ANSWER)? {
        Some(a) if a.len() >= 64 && a[1] == 0x30 => Ok(a),
        Some(_) => Err("gives an answer that doesn't fit".into()),
        None => Err("gives no answer".into()),
    }
}

fn send(wire: &mut AnyWire, what: &[u8]) -> Result<(), String> {
    let mut m = [0; SIZE];
    m[0] = ID;
    m[1..=what.len()].copy_from_slice(what);
    wire.write(&m)
}

/// Strips on headers.
pub struct Headers {
    wire: AnyWire,
    zones: Vec<Zone>,
}

impl Light for Headers {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for (h, zone) in self.zones.iter().enumerate() {
            let all: Vec<Color> = rest.by_ref().take(zone.count.min(MOST_ON_HEADER)).collect();
            for (n, part) in all.chunks(ROOM).enumerate() {
                // The last part says "now show it".
                let last = if (n + 1) * ROOM >= all.len() { 0x80 } else { 0 };
                let mut m = vec![0x40, h as u8 | last, (n * ROOM) as u8, part.len() as u8];
                m.extend(part.iter().flatten());
                send(&mut self.wire, &m)?;
            }
        }
        Ok(())
    }
}

/// A few lights that fit into one message.
pub struct Single {
    wire: AnyWire,
    channel: u8,
    count: usize,
    sent: Changed,
}

impl Light for Single {
    fn spots(&self) -> Vec<(f32, f32)> {
        row(self.count)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let (wire, channel) = (&mut self.wire, self.channel);
        self.sent.show(&full(colors, self.count), ROOM, |_, all| {
            let mut m = vec![0x40, channel, 0, all.len() as u8];
            m.extend(all.iter().flatten());
            send(wire, &m)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn start(product: u16, place: usize, value: u8) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(move |_, m| {
            let mut a = vec![0; 65];
            (a[0], a[1], a[place]) = (0xEC, 0x30, value);
            if m[1] == 0xB0 { vec![a] } else { vec![] }
        });
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]))
    }

    fn padded(start: &[u8]) -> Vec<u8> {
        let mut v = start.to_vec();
        v.resize(65, 0);
        v
    }

    #[test]
    fn strips_byte_by_byte() {
        let (t, light) = start(0x1872, 6, 2);
        let mut light = light.unwrap();
        assert_eq!(light.spots().len(), 120);
        assert_eq!(t.lock().unwrap().sent(Way::Write), [padded(&[0xEC, 0xB0]), padded(&[0xEC, 0x3B, 0, 0, 0xFF]), padded(&[0xEC, 0x3B, 1, 0, 0xFF])]);
        t.lock().unwrap().log.clear();
        super::super::set_counts(&mut *light, &[21, 1]);
        light.show(&(1..=22).map(|i| [i, 0, 100 + i]).collect::<Vec<_>>()).unwrap();
        {
            let t = t.lock().unwrap();
            let sent = t.sent(Way::Write);
            assert_eq!(sent.len(), 3);
            assert_eq!(sent[0][..11], [0xEC, 0x40, 0, 0, 20, 1, 0, 101, 2, 0, 102]);
            assert_eq!(sent[1], padded(&[0xEC, 0x40, 0x80, 20, 1, 21, 0, 121]));
            assert_eq!(sent[2], padded(&[0xEC, 0x40, 0x81, 0, 1, 22, 0, 122]));
        }
        t.lock().unwrap().gone = true;
        assert!(light.show(&[[1; 3]; 22]).is_err());
    }

    #[test]
    fn coolers_and_monitors_byte_by_byte() {
        // A cooler isn't asked anything.
        for (product, lights, before, channel) in [
            (0x1887, 12, vec![padded(&[0xEC, 0x3B, 0, 0x22, 0xFF])], 0x80),
            (0x18AE, 5, vec![padded(&[0xEC, 0x3B, 0, 0x22, 0xFF])], 0x80),
            (0x1B2B, 7, vec![padded(&[0xEC, 0xB0]), padded(&[0xEC, 0x35, 0, 0, 0, 0xFF, 0, 0, 1])], 0x84),
        ] {
            let (t, light) = start(product, 32, 7);
            let mut light = light.unwrap();
            assert_eq!(light.spots().len(), lights);
            assert_eq!(t.lock().unwrap().sent(Way::Write), before);
            light.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
            assert_eq!(t.lock().unwrap().log.last().unwrap().1, padded(&[0xEC, 0x40, channel, 0, lights as u8, 1, 2, 3, 4, 5, 6]));
            t.lock().unwrap().gone = true;
            assert!(light.show(&[[1; 3]; 99]).is_err());
        }
    }

    #[test]
    fn strange_answers_are_faults() {
        for (product, place, value) in [(0x1872, 6, 0), (0x1872, 6, 200), (0x1B2B, 32, 0), (0x1B2B, 32, 21), (0x1872, 1, 0x31)] {
            assert!(start(product, place, value).1.is_err());
        }
    }
}
