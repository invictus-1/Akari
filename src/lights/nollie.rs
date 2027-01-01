//! Nollie's hubs for strips and fans, and the Prism 8.
//!
//! How they talk is from the OpenRGB project: NollieController.cpp and NollieDevices.cpp by cnn1236661,
//! SPDX-License-Identifier: GPL-2.0-or-later. Two are left out on purpose: the first Nollie 32, which
//! needs a message that switches its power, and the first Nollie 1, which has to be told its number of
//! lights, where nobody says whether it saves that. Those with the third firmware are serial ports.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::Duration;

const fn hub(vendor: u16, product: u16, interface: Option<i32>, name: &'static str) -> Model {
    Model { vendor, product, interface, page: None, usage: None, name, kind: 0 }
}

const MODELS: &[Model] = &[
    hub(0x3061, 0x4716, None, "Nollie 16"),
    hub(0x16D2, 0x1F01, None, "Nollie 8"),
    hub(0x16D2, 0x1616, None, "Nollie 28/12"),
    hub(0x16D2, 0x1617, None, "Nollie 28 L1"),
    hub(0x16D2, 0x1618, None, "Nollie 28 L2"),
    hub(0x16D5, 0x4714, None, "Nollie 32"),
    hub(0x16D5, 0x4716, None, "Nollie 16"),
    hub(0x16D5, 0x1F01, None, "Nollie 8"),
    hub(0x16D5, 0x1F11, None, "Nollie 1"),
    hub(0x16D5, 0x2A32, Some(0), "Nollie 32"),
    hub(0x16D5, 0x2A16, Some(0), "Nollie 16"),
    hub(0x16D5, 0x2A08, Some(2), "Nollie 8"),
    hub(0x16D5, 0x2C08, Some(2), "Prism 8"),
    hub(0x16D5, 0x2A01, Some(2), "Nollie 1"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// The large hubs number their channels in their own way.
const ON_32: [u8; 32] = [5, 4, 3, 2, 1, 0, 15, 14, 26, 27, 28, 29, 30, 31, 8, 9, 19, 18, 17, 16, 7, 6, 25, 24, 23, 22, 21, 20, 13, 12, 11, 10];
const ON_FIRST_16: [u8; 16] = [19, 18, 17, 16, 24, 25, 26, 27, 20, 21, 22, 23, 31, 30, 29, 28];
const ON_16: [u8; 16] = [3, 2, 1, 0, 8, 9, 10, 11, 4, 5, 6, 7, 15, 14, 13, 12];

/// Lights in a message of a small hub.
const ROOM: usize = 21;

enum Way {
    /// One long message for each channel, in the order of these numbers. 15 and 31 end a half each.
    Long(&'static [u8]),
    /// Short messages; each channel has this many numbers for its own. Some take green before red.
    Short { step: u8, green_first: bool },
}

struct Nollie {
    wire: AnyWire,
    way: Way,
    zones: Vec<Zone>,
    sent: Vec<Option<Vec<Color>>>,
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    // OpenRGB allows some of them more lights, but nobody has thousands on one hub.
    let (way, channels, most) = match (model.vendor, model.product) {
        (_, 0x4714 | 0x2A32) => (Way::Long(&ON_32), 32, 128),
        (0x3061, _) => (Way::Long(&ON_FIRST_16), 16, 256),
        (_, 0x4716 | 0x2A16) => (Way::Long(&ON_16), 16, 256),
        (_, 0x1F01 | 0x2A08 | 0x2C08) => (Way::Short { step: 6, green_first: true }, 8, 126),
        (_, 0x1F11 | 0x2A01) => (Way::Short { step: 30, green_first: true }, 1, 630),
        (_, 0x1616) => (Way::Short { step: 2, green_first: false }, 1, 42),
        _ => (Way::Short { step: 25, green_first: false }, 8, 512),
    };
    let name = |c: usize| match c {
        0..=15 => format!("Channel {}", c + 1),
        16..=21 => format!("ATX {}", c - 15),
        22..=27 => format!("GPU {}", c - 21),
        _ => format!("Extra {}", c - 27),
    };
    let zones: Vec<Zone> = (0..channels).map(|c| Zone { name: name(c), count: 24, most, group: 1 }).collect();
    Ok(Box::new(Nollie { wire, way, sent: vec![None; zones.len()], zones, shown: 0 }))
}

impl Nollie {
    fn long(&mut self, numbers: &[u8], all: &[Vec<Color>]) -> Result<(), String> {
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|c| numbers[*c]);
        for c in order {
            let (number, colors) = (numbers[c], &all[c]);
            let end = match number {
                15 => 1,
                31 => 2,
                _ => 0,
            };
            if colors.is_empty() && end == 0 {
                continue;
            }
            let mut m = vec![0, number, end, (colors.len() / 256) as u8, (colors.len() % 256) as u8];
            m.extend(colors.iter().flat_map(|[r, g, b]| [*g, *r, *b]));
            m.resize(1025, 0);
            self.wire.write(&m)?;
            if end != 0 {
                self.wire.pause(Duration::from_millis(8));
            }
        }
        Ok(())
    }

    fn short(&mut self, step: u8, green_first: bool, all: &[Vec<Color>], now: &[bool]) -> Result<(), String> {
        for (c, colors) in all.iter().enumerate().filter(|(c, _)| now[*c]) {
            for (i, part) in colors.chunks(ROOM).enumerate() {
                let mut m = [0; 65];
                m[1] = i as u8 + c as u8 * step;
                for (to, [r, g, b]) in m[2..].chunks_mut(3).zip(part) {
                    to.copy_from_slice(&if green_first { [*g, *r, *b] } else { [*r, *g, *b] });
                }
                self.wire.write(&m)?;
            }
        }
        // Now show it.
        let mut m = [0; 65];
        m[1] = 0xFF;
        self.wire.write(&m)
    }
}

impl Light for Nollie {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        let all: Vec<Vec<Color>> = self.zones.iter().map(|z| rest.by_ref().take(z.count).collect()).collect();
        // A channel that stays as it is waits for its turn.
        let turn = self.shown as usize % 64;
        let now: Vec<bool> = (0..all.len()).map(|c| !all[c].is_empty() && (turn == c || self.sent[c].as_ref() != Some(&all[c]))).collect();
        if !now.contains(&true) {
            return Ok(());
        }
        self.sent.fill(None);
        match self.way {
            Way::Long(numbers) => self.long(numbers, &all)?,
            Way::Short { step, green_first } => self.short(step, green_first, &all, &now)?,
        }
        self.sent = all.into_iter().map(Some).collect();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{self, Shared, twin};
    use super::*;

    fn plug(vendor: u16, product: u16, counts: &[usize]) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| (m.vendor, m.product) == (vendor, product)).unwrap();
        let mut l = open(wire, model, &Seen::default(), &[]).unwrap();
        l.zones().iter_mut().enumerate().for_each(|(i, z)| z.count = counts.get(i).copied().unwrap_or(0));
        (t, l)
    }

    fn long(size: usize, what: &[u8]) -> Vec<u8> {
        let mut m = what.to_vec();
        m.resize(size, 0);
        m
    }

    #[test]
    fn a_picture_on_a_small_one() {
        let (t, mut l) = plug(0x16D2, 0x1F01, &[1, 0, 0, 22]);
        let mut picture = vec![[1, 2, 3]; 23];
        picture[22] = [4, 5, 6];
        l.show(&picture).unwrap();
        // Only the first channel changes.
        picture[0] = [7, 8, 9];
        l.show(&picture).unwrap();
        let mut full = vec![0, 18];
        full.extend([2, 1, 3].repeat(21));
        assert_eq!(
            t.lock().unwrap().sent(twin::Way::Write),
            [long(65, &[0, 0, 2, 1, 3]), full, long(65, &[0, 19, 5, 4, 6]), long(65, &[0, 0xFF]), long(65, &[0, 0, 8, 7, 9]), long(65, &[0, 0xFF])]
        );
        // The Nollie 28 takes red first.
        let (t, mut l) = plug(0x16D2, 0x1617, &[0, 1]);
        l.show(&[[1, 2, 3]]).unwrap();
        assert_eq!(t.lock().unwrap().sent(twin::Way::Write)[0][..6], [0, 25, 1, 2, 3, 0]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]]).is_err());
    }

    #[test]
    fn a_picture_on_a_large_one() {
        // The first two channels are numbers 5 and 4; 15 and 31 come even when they are empty.
        let (t, mut l) = plug(0x16D5, 0x4714, &[1, 2]);
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]]).unwrap();
        assert_eq!(
            t.lock().unwrap().sent(twin::Way::Write),
            [
                long(1025, &[0, 4, 0, 0, 2, 5, 4, 6, 8, 7, 9]),
                long(1025, &[0, 5, 0, 0, 1, 2, 1, 3]),
                long(1025, &[0, 15, 1]),
                long(1025, &[0, 31, 2]),
            ]
        );
        // A full channel has 256 lights.
        let (t, mut l) = plug(0x16D5, 0x4716, &[256]);
        l.show(&[[1, 2, 3]; 256]).unwrap();
        assert_eq!(t.lock().unwrap().sent(twin::Way::Write)[0][..8], [0, 3, 0, 1, 0, 2, 1, 3]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 256]).is_err());
    }

    #[test]
    fn full_hubs_fit_their_messages() {
        for m in MODELS {
            let (t, mut l) = plug(m.vendor, m.product, &[]);
            l.zones().iter_mut().for_each(|z| z.count = z.most);
            let n = l.spots().len();
            l.show(&vec![[1; 3]; n]).unwrap();
            // No number of a small hub may be the one that means "show it".
            let t = t.lock().unwrap();
            let sent = t.sent(twin::Way::Write);
            assert_eq!(sent.iter().filter(|m| m.len() == 65 && m[1] == 0xFF).count(), if sent[0].len() == 65 { 1 } else { 0 });
        }
    }
}
