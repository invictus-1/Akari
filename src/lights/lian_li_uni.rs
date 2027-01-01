//! Lian Li's Uni Hubs for the fans AL, SL V2 and AL V2. The one for SL Infinity is in `lian_li`.
//!
//! How they talk is from the OpenRGB project: LianLiUniHubALController.cpp by Oliver P and
//! LianLiUniHubSLV2Controller.cpp by Will Kennedy, Oliver P and Luca Lovisa,
//! SPDX-License-Identifier: GPL-2.0-or-later. The first hub, for SL fans, is left out: its source there
//! is GPL-2.0-only. These hubs steer the speed of the fans too; no message here has anything to do
//! with it.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone};
use std::time::Duration;

/// Each fan has 8 lights in the middle and 12 at the edge.
const AL: u16 = 1;
/// Each fan has 16 lights.
const V2: u16 = 2;

const fn hub(product: u16, kind: u16, name: &'static str) -> Model {
    Model { vendor: 0x0CF2, product, interface: Some(1), page: Some(0xFF72), usage: Some(0xA1), name, kind }
}

const MODELS: &[Model] = &[
    hub(0xA101, AL, "Lian Li Uni Hub AL"),
    hub(0xA103, V2, "Lian Li Uni Hub SL V2"),
    hub(0xA104, V2, "Lian Li Uni Hub AL V2"),
    hub(0xA105, V2, "Lian Li Uni Hub SL V2"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

const PORTS: usize = 4;
const PAUSE: Duration = Duration::from_millis(5);
/// Lights in the middle and at the edge of an AL fan.
const PARTS: [usize; 2] = [8, 12];

struct Uni {
    wire: AnyWire,
    kind: u16,
    zones: Vec<Zone>,
    sent: Vec<Option<Vec<Color>>>,
    shown: u32,
}

fn open(wire: AnyWire, model: &Model, seen: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    // The firmware is at the end of the name. An AL hub with another one talks in another way.
    let firmware = seen.name.rsplit('-').next().unwrap_or("").trim_end();
    if model.kind == AL && firmware != "v1.7" {
        return Err("has a firmware we don't know".into());
    }
    let (group, fans) = match model.kind {
        AL => (20, 4),
        _ => (16, 6),
    };
    let zones = (1..=PORTS).map(|p| Zone { name: format!("Port {p}"), count: 3 * group, most: fans * group, group }).collect();
    Ok(Box::new(Uni { wire, kind: model.kind, zones, sent: vec![None; PORTS], shown: 0 }))
}

/// Red, blue, green: that is the order these hubs want.
fn bytes(colors: &[Color]) -> Vec<u8> {
    colors.iter().flat_map(|[r, g, b]| [*r, *b, *g]).collect()
}

/// The maker's own limits for full white, which would be too much for these lights.
fn gentle(kind: u16, c: Color) -> Color {
    let sum: u32 = c.iter().map(|v| *v as u32).sum();
    match kind {
        AL if c[0] > 153 && c == [c[0]; 3] => [153; 3],
        V2 if sum > 460 => c.map(|v| (v as u32 * 460 / sum) as u8),
        _ => c,
    }
}

impl Uni {
    fn send(&mut self, size: usize, what: &[u8]) -> Result<(), String> {
        let mut m = vec![0; size];
        m[0] = 0xE0;
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)?;
        self.wire.pause(PAUSE);
        Ok(())
    }

    fn paint(&mut self, port: usize, colors: &[Color]) -> Result<(), String> {
        let (p, fans) = (port as u8, (colors.len() / self.zones[port].group) as u8);
        match self.kind {
            AL => {
                for (part, n) in PARTS.into_iter().enumerate() {
                    let at = part * PARTS[0];
                    let all: Vec<Color> = colors.chunks(20).flat_map(|fan| &fan[at..at + n]).copied().collect();
                    let to = part as u8 + p * 2;
                    self.send(65, &[0x10, 0x40, p + 1, fans])?;
                    self.send(146, &[&[0x30 + to], &bytes(&all)[..]].concat())?;
                    self.send(65, &[0x10 + to, 0x01, 0x02, 0, 0])?;
                }
                Ok(())
            }
            _ => {
                self.send(353, &[0x10, 0x60, (p << 4) + fans])?;
                self.send(353, &[&[0x30 + p], &bytes(colors)[..]].concat())?;
                // A steady picture at full brightness.
                self.send(353, &[0x10 + p, 0x01, 0x02, 0, 0])
            }
        }
    }
}

impl Light for Uni {
    /// A row for each port; on AL hubs two, the edges of the fans below their middles.
    fn spots(&self) -> Vec<(f32, f32)> {
        let mut out = vec![];
        for (p, z) in self.zones.iter().enumerate() {
            let fans = z.count / z.group;
            for fan in 0..fans {
                let across = |i: usize, n: usize| (fan as f32 + (i as f32 + 0.5) / n as f32) / fans as f32;
                if self.kind == AL {
                    out.extend(PARTS.iter().enumerate().flat_map(|(row, n)| (0..*n).map(move |i| (across(i, *n), (2 * p + row) as f32 / 7.0))));
                } else {
                    out.extend((0..z.group).map(|i| (across(i, z.group), p as f32 / 3.0)));
                }
            }
        }
        out
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let counts: Vec<usize> = self.zones.iter().map(|z| z.count).collect();
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for p in 0..PORTS {
            let all: Vec<Color> = rest.by_ref().take(counts[p]).map(|c| gentle(self.kind, c)).collect();
            // These hubs are slow, so a port that stays as it is waits for its turn.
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
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn plug(product: u16, name: &str, counts: [usize; 4]) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        let mut l = open(wire, model, &Seen { name: name.into(), ..Default::default() }, &[]).unwrap();
        l.zones().iter_mut().zip(counts).for_each(|(z, n)| z.count = n);
        (t, l)
    }

    fn long(size: usize, what: &[u8]) -> Vec<u8> {
        let mut m = what.to_vec();
        m.resize(size, 0);
        m
    }

    #[test]
    fn a_picture_on_sl_v2() {
        let (t, mut l) = plug(0xA103, "", [0, 32, 0, 0]);
        assert_eq!(l.spots().len(), 32);
        let mut picture = vec![[1, 2, 3]; 32];
        picture[31] = [255, 255, 255];
        l.show(&picture).unwrap();
        l.show(&picture).unwrap();
        let mut colors = vec![0xE0, 0x31];
        colors.extend([1, 3, 2].repeat(31));
        // 255 * 460 / 765
        colors.extend([153; 3]);
        assert_eq!(
            t.lock().unwrap().sent(Way::Write),
            [long(353, &[0xE0, 0x10, 0x60, 0x12]), long(353, &colors), long(353, &[0xE0, 0x11, 1, 2, 0, 0])]
        );
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 32]).is_err());
    }

    #[test]
    fn a_picture_on_al() {
        let (t, mut l) = plug(0xA101, "LianLi-UNI FAN-AL-v1.7", [0, 0, 40, 0]);
        assert_eq!(l.spots().len(), 40);
        let picture: Vec<Color> = (0..40).map(|i| [i, 50 + i, 100 + i]).collect();
        l.show(&picture).unwrap();
        let (mut middle, mut edge) = (vec![0xE0, 0x34], vec![0xE0, 0x35]);
        for i in 0..40u8 {
            let to = if i % 20 < 8 { &mut middle } else { &mut edge };
            to.extend([i, 100 + i, 50 + i]);
        }
        assert_eq!(
            t.lock().unwrap().sent(Way::Write),
            [
                long(65, &[0xE0, 0x10, 0x40, 3, 2]),
                long(146, &middle),
                long(65, &[0xE0, 0x14, 1, 2, 0, 0]),
                long(65, &[0xE0, 0x10, 0x40, 3, 2]),
                long(146, &edge),
                long(65, &[0xE0, 0x15, 1, 2, 0, 0]),
            ]
        );
        assert_eq!(gentle(AL, [200; 3]), [153; 3]);
        assert_eq!(gentle(AL, [200, 200, 0]), [200, 200, 0]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 40]).is_err());
    }

    #[test]
    fn other_firmware_is_left_alone() {
        for name in ["LianLi-UNI FAN-AL-v1.0", "", "v1.8"] {
            let (_, wire) = twin(|_, _| vec![]);
            assert!(open(wire, &MODELS[0], &Seen { name: name.into(), ..Default::default() }, &[]).is_err());
        }
    }

    #[test]
    fn the_fullest_hub_fits_its_messages() {
        for m in MODELS {
            let (_, mut l) = plug(m.product, "-v1.7", [0; 4]);
            l.zones().iter_mut().for_each(|z| z.count = z.most);
            let n = l.spots().len();
            l.show(&vec![[255; 3]; n]).unwrap();
        }
    }
}
