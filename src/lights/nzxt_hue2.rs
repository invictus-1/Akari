//! NZXT's hubs and coolers with the "Hue 2" way of talking: RGB & Fan Controller, Smart Device V2,
//! Hue 2, Kraken X3, Kraken 2024, Control Hub Lite, and the hub on NZXT mainboards.
//!
//! How they talk is from the OpenRGB project: NZXTHue2Controller.cpp by CalcProgrammer1 and
//! NZXTHue2Devices.cpp by Ferrah Aiko, SPDX-License-Identifier: GPL-2.0-or-later. Its message 0x62,
//! which sets the speed of fans, and the built-in effects, which newer hubs save, are left out on
//! purpose.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::Duration;

/// The hubs of 2024 and later take longer messages with other numbers and say when they got one.
const LONG: u16 = 0x100;

const fn hub(product: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x1E71, product, interface: None, page: None, usage: None, name, kind }
}

/// `kind` is the number of channels, with `LONG` for the newer hubs.
const MODELS: &[Model] = &[
    hub(0x2009, 2, "NZXT RGB & Fan Controller"),
    hub(0x2010, 2, "NZXT RGB & Fan Controller"),
    hub(0x200E, 2, "NZXT RGB & Fan Controller"),
    hub(0x2011, 6, "NZXT RGB & Fan Controller"),
    hub(0x2019, 6, "NZXT RGB & Fan Controller"),
    hub(0x2020, 6, "NZXT RGB & Fan Controller"),
    hub(0x201F, 6, "NZXT RGB & Fan Controller"),
    hub(0x2022, 6, "NZXT RGB & Fan Controller 2024"),
    hub(0x201B, 6, "NZXT B650E mainboard"),
    hub(0x2001, 4, "NZXT Hue 2"),
    hub(0x2002, 2, "NZXT Hue 2 Ambient"),
    hub(0x2005, 2, "NZXT mainboard"),
    hub(0x200B, 2, "NZXT mainboard"),
    hub(0x2007, 3, "NZXT Kraken X3"),
    hub(0x2014, 3, "NZXT Kraken X3 RGB"),
    hub(0x3012, 2, "NZXT Kraken 2024 Elite RGB"),
    hub(0x3014, 1 | LONG, "NZXT Kraken 2024 Plus"),
    hub(0x2029, 3 | LONG, "NZXT Control Hub Lite"),
    hub(0x2012, 3, "NZXT RGB Controller"),
    hub(0x2021, 3, "NZXT RGB Controller"),
    hub(0x2006, 2, "NZXT Smart Device V2"),
    hub(0x200D, 2, "NZXT Smart Device V2"),
    hub(0x200F, 2, "NZXT Smart Device V2"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

const MOST: usize = 40;
/// Lights in one of the older messages.
const ROOM: usize = 20;
/// Parts that can hang on one channel.
const PARTS: usize = 6;

struct Hue2 {
    wire: AnyWire,
    zones: Vec<Zone>,
    long: bool,
    sent: Vec<Option<Vec<Color>>>,
    shown: u32,
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let (channels, long) = ((model.kind & 0xFF) as usize, model.kind & LONG != 0);
    let list = attached(&mut wire, channels, long)?;
    let names: &[&str] = match model.product {
        0x2007 | 0x2014 => &["RGB header", "Ring", "Logo"],
        0x3014 => &["Fans"],
        0x2029 => &["Bottom fans", "Front fans", "Rear fan"],
        _ => &[],
    };
    let mut zones = vec![];
    for (c, parts) in list.chunks(PARTS).enumerate() {
        let mut count: usize = parts.iter().map(|id| lights(*id, model.product == 0x2029)).sum();
        // A newer hub with something unknown on it: most have three fans of 8.
        if long && count == 0 {
            count = 24;
        }
        let name = names.get(c).map_or_else(|| format!("Channel {}", c + 1), |n| n.to_string());
        zones.push(Zone { name, count: count.min(MOST), most: MOST, group: 1 });
    }
    Ok(Box::new(Hue2 { wire, sent: vec![None; zones.len()], zones, long, shown: 0 }))
}

/// Asks what hangs on each channel: six numbers for each.
fn attached(wire: &mut AnyWire, channels: usize, long: bool) -> Result<Vec<u8>, String> {
    send(wire, long, &[0x20, 0x03])?;
    // The hub talks about its fans in between, so the answer may not be the first message.
    for _ in 0..10 {
        let Some(a) = wire.read(Duration::from_millis(1000))? else { break };
        if a.len() >= 64 && a[..2] == [0x21, 0x03] {
            return Ok(a[0x0F..0x0F + PARTS * channels].to_vec());
        }
    }
    Err("doesn't say what hangs on it".into())
}

/// How many lights a part has, by its number.
fn lights(id: u8, lite: bool) -> usize {
    match id {
        0x01 | 0x04 | 0x0A => 10,
        0x02 | 0x05 | 0x0B | 0x0C | 0x10 | 0x17 | 0x18 | 0x19 => 8,
        0x06 => 6,
        0x08 => 14,
        0x09 => 15,
        0x11 => 1,
        0x13 | 0x14 => 18,
        0x15 | 0x16 => 20,
        0x1C => 16,
        0x1D | 0x1E | 0x1F | 0x2A => 24,
        0x33 if lite => 8,
        0x3E if lite => 24,
        _ => 0,
    }
}

fn send(wire: &mut AnyWire, long: bool, what: &[u8]) -> Result<(), String> {
    let mut m = vec![0; if long { 512 } else { 64 }];
    m[..what.len()].copy_from_slice(what);
    wire.write(&m)
}

impl Hue2 {
    fn paint(&mut self, channel: usize, colors: &[Color]) -> Result<(), String> {
        let bit = 1u8 << channel;
        // Green, red, blue: that is the order of these lights.
        let bytes: Vec<u8> = colors.iter().flat_map(|[r, g, b]| [*g, *r, *b]).collect();
        if self.long {
            send(&mut self.wire, true, &[&[0x26, 0x14, bit, bit], &bytes[..]].concat())?;
            for _ in 0..5 {
                let Some(a) = self.wire.read(Duration::from_millis(100))? else { break };
                if a.len() > 0x0F && a[..2] == [0xFF, 0x01] && a[0x0E..0x10] == [0x26, 0x14] {
                    break;
                }
            }
            return Ok(());
        }
        for (group, part) in bytes.chunks(ROOM * 3).enumerate() {
            send(&mut self.wire, false, &[&[0x22, 0x10 | group as u8, bit, 0], part].concat())?;
        }
        // Now show it.
        send(&mut self.wire, false, &[0x22, 0xA0, bit, 0, 0x01, 0, 0, 0x28, 0, 0, 0x80, 0, 0x32, 0, 0, 0x01])
    }
}

impl Light for Hue2 {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for c in 0..self.zones.len() {
            let all: Vec<Color> = rest.by_ref().take(self.zones[c].count).collect();
            // A channel that stays as it is waits for its turn.
            let turn = self.shown as usize % 64 == c;
            if all.is_empty() || (self.sent[c].as_ref() == Some(&all) && !turn) {
                continue;
            }
            self.sent[c] = None;
            self.paint(c, &all)?;
            self.sent[c] = Some(all);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn plug(product: u16, parts: &'static [(usize, u8)]) -> (Shared, Box<dyn Light>) {
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        let size = if model.kind & LONG != 0 { 512 } else { 64 };
        let (t, wire) = twin(move |_, m| {
            if m[..2] != [0x20, 0x03] {
                return vec![];
            }
            let mut a = vec![0; size];
            a[..2].copy_from_slice(&[0x21, 0x03]);
            parts.iter().for_each(|(at, id)| a[0x0F + at] = *id);
            // First something about fans, as the real one does.
            vec![vec![0x67, 0x02, 0, 0], a]
        });
        let l = open(wire, model, &Seen::default(), &[]).unwrap();
        t.lock().unwrap().log.clear();
        (t, l)
    }

    #[test]
    fn a_picture_on_an_older_hub() {
        // A fan with 18 lights and a strip with 6 on the first channel, nothing on the second.
        let (t, mut l) = plug(0x2009, &[(0, 0x13), (1, 0x06)]);
        assert_eq!(l.spots().len(), 24);
        l.show(&(0..24).map(|i| [i as u8, 100 + i as u8, 200 + i as u8]).collect::<Vec<_>>()).unwrap();
        let (mut a, mut b, mut c) = ([0u8; 64], [0u8; 64], [0u8; 64]);
        a[..4].copy_from_slice(&[0x22, 0x10, 1, 0]);
        b[..4].copy_from_slice(&[0x22, 0x11, 1, 0]);
        for i in 0..24u8 {
            let (m, at) = if i < 20 { (&mut a, i) } else { (&mut b, i - 20) };
            m[4 + at as usize * 3..][..3].copy_from_slice(&[100 + i, i, 200 + i]);
        }
        for (at, v) in [(0, 0x22), (1, 0xA0), (2, 1), (4, 1), (7, 0x28), (10, 0x80), (12, 0x32), (15, 1)] {
            c[at] = v;
        }
        assert_eq!(t.lock().unwrap().sent(Way::Write), [&a[..], &b, &c]);
        // The same again is not sent again.
        l.show(&(0..24).map(|i| [i as u8, 100 + i as u8, 200 + i as u8]).collect::<Vec<_>>()).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 3);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 24]).is_err());
    }

    #[test]
    fn a_picture_on_a_newer_hub() {
        // Three fans, one fan, and something nobody knows, which counts as three fans.
        let (t, mut l) = plug(0x2029, &[(0, 0x3E), (6, 0x33), (12, 0x77)]);
        assert_eq!(l.zones().iter().map(|z| z.count).collect::<Vec<_>>(), [24, 8, 24]);
        l.show(&[[1, 2, 3]; 32]).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent.len(), 3);
        assert!(sent.iter().all(|m| m.len() == 512));
        assert_eq!(sent[1][..8], [0x26, 0x14, 2, 2, 2, 1, 3, 2]);
        assert!(sent[1][4 + 24..].iter().all(|b| *b == 0));
        assert!(sent[2][4..].iter().all(|b| *b == 0));
    }

    #[test]
    fn strange_answers() {
        let model = &MODELS[0];
        for a in [vec![], vec![0x21, 0x03], vec![0xFF; 64]] {
            let (_, wire) = twin(move |_, _| vec![a.clone()]);
            assert!(open(wire, model, &Seen::default(), &[]).is_err());
        }
        // Six times the longest part: no more than 40.
        let (_, mut l) = plug(0x2001, &[(0, 0x1D), (1, 0x1D), (2, 0x1D), (3, 0x1D), (4, 0x1D), (5, 0x1D)]);
        assert_eq!(l.zones()[0].count, 40);
        // Parts of the Lite hub mean nothing on others.
        assert_eq!((lights(0x33, false), lights(0x3E, false)), (0, 0));
    }
}
