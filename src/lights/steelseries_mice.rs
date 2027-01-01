//! SteelSeries mice: Rival 100, 300, 310, 700 and 3, Sensei, Aerox. Each light gets a message of
//! its own.
//!
//! How they talk is from the OpenRGB project: SteelSeriesRivalController.cpp,
//! SteelSeriesRival3Controller.cpp and SteelSeriesSenseiController.cpp by bahorn,
//! SteelSeriesAerox3Controller.cpp by Dr_No, SteelSeriesAerox5Controller.cpp by BobbyQuantum and
//! SteelSeriesAeroxWirelessController.cpp by esensar, clari7744 and JAO1988,
//! SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! They save with 09, 59 or 11, which is never sent. OpenRGB starts an Aerox and the wireless
//! Rival 3 with 2D, a message about the mouse's speed, and sets a brightness of its own with 23.
//! Neither is sent here. The Aerox's color for clicks isn't touched either.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::{Duration, Instant};

const RIVAL_100: u16 = 0;
const RIVAL_300: u16 = 1;
const RIVAL_700: u16 = 2;
const SENSEI: u16 = 3;
const RIVAL_3: u16 = 4;
const RIVAL_3_RADIO: u16 = 5;
const AEROX: u16 = 6;
/// The wireless ones, while they hang on their cable and while they don't.
const AEROX_CABLE: u16 = 7;
const AEROX_RADIO: u16 = 8;

/// So long a wireless mouse may take to answer, and so long it is left alone when it didn't.
const PATIENCE: Duration = Duration::from_millis(250);
const REST: Duration = Duration::from_secs(1);

const fn old(product: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x1038, product, interface: Some(0), page: None, usage: None, name, kind }
}

const fn rival_3(product: u16) -> Model {
    Model { vendor: 0x1038, product, interface: Some(3), page: None, usage: None, name: "SteelSeries Rival 3", kind: RIVAL_3 }
}

const fn new(product: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x1038, product, interface: Some(3), page: Some(0xFFC0), usage: Some(1), name, kind }
}

const MODELS: &[Model] = &[
    rival_3(0x1824),
    rival_3(0x184C),
    new(0x1830, "SteelSeries Rival 3 Wireless", RIVAL_3_RADIO),
    new(0x1836, "SteelSeries Aerox 3", AEROX),
    new(0x1838, "SteelSeries Aerox 3 Wireless", AEROX_RADIO),
    new(0x183A, "SteelSeries Aerox 3 Wireless (wired)", AEROX_CABLE),
    new(0x1878, "SteelSeries Aerox 3 CS2 Dragon Lore Wireless", AEROX_RADIO),
    new(0x187A, "SteelSeries Aerox 3 CS2 Dragon Lore Wireless (wired)", AEROX_CABLE),
    new(0x1890, "SteelSeries Aerox 3 Wireless Gen 2", AEROX_RADIO),
    new(0x1850, "SteelSeries Aerox 5", AEROX),
    new(0x1852, "SteelSeries Aerox 5 Wireless", AEROX_RADIO),
    new(0x1854, "SteelSeries Aerox 5 Wireless (wired)", AEROX_CABLE),
    new(0x185C, "SteelSeries Aerox 5 Destiny 2 Wireless", AEROX_RADIO),
    new(0x185E, "SteelSeries Aerox 5 Destiny 2 Wireless (wired)", AEROX_CABLE),
    new(0x1860, "SteelSeries Aerox 5 Diablo IV Wireless", AEROX_RADIO),
    new(0x1862, "SteelSeries Aerox 5 Diablo IV Wireless (wired)", AEROX_CABLE),
    new(0x1858, "SteelSeries Aerox 9 Wireless", AEROX_RADIO),
    new(0x185A, "SteelSeries Aerox 9 Wireless (wired)", AEROX_CABLE),
    old(0x1702, "SteelSeries Rival 100", RIVAL_100),
    old(0x170C, "SteelSeries Rival 100 DotA 2", RIVAL_100),
    old(0x1814, "SteelSeries Rival 105", RIVAL_100),
    old(0x1816, "SteelSeries Rival 106", RIVAL_100),
    old(0x1729, "SteelSeries Rival 110", RIVAL_100),
    // Also the Black Ops edition.
    old(0x1710, "SteelSeries Rival 300", RIVAL_300),
    old(0x1714, "Acer Predator mouse (Rival 300)", RIVAL_300),
    old(0x1394, "SteelSeries Rival 300 CS:GO Fade", RIVAL_300),
    old(0x1716, "SteelSeries Rival 300 CS:GO Fade", RIVAL_300),
    old(0x171A, "SteelSeries Rival 300 CS:GO Hyper Beast", RIVAL_300),
    old(0x1392, "SteelSeries Rival 300 Dota 2", RIVAL_300),
    old(0x1718, "SteelSeries Rival 300 HP Omen", RIVAL_300),
    old(0x1700, "SteelSeries Rival 700", RIVAL_700),
    old(0x1730, "SteelSeries Rival 710", RIVAL_700),
    old(0x1720, "SteelSeries Rival 310", SENSEI),
    old(0x171E, "SteelSeries Rival 310 CS:GO Howl", SENSEI),
    old(0x1736, "SteelSeries Rival 310 PUBG", SENSEI),
    old(0x1722, "SteelSeries Sensei 310", SENSEI),
    old(0x1832, "SteelSeries Sensei TEN", SENSEI),
    old(0x1834, "SteelSeries Sensei TEN CS:GO Neon Rider", SENSEI),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// The numbers of a mouse's lights, from its front to its back.
fn lights(kind: u16) -> &'static [u8] {
    match kind {
        RIVAL_100 => &[0],
        RIVAL_3_RADIO => &[1],
        // The wheel, then the logo.
        RIVAL_300 | RIVAL_700 | SENSEI => &[1, 0],
        RIVAL_3 => &[1, 2, 3, 4],
        _ => &[0, 1, 2],
    }
}

/// The message that gives one light its color. Byte 0 is the number of the report.
fn paint(kind: u16, light: u8, c: Color) -> Vec<u8> {
    let message = |len: usize, parts: &[(usize, &[u8])]| {
        let mut m = vec![0; len];
        for (at, what) in parts {
            m[*at..at + what.len()].copy_from_slice(what);
        }
        m
    };
    match kind {
        RIVAL_100 => message(10, &[(1, &[5]), (3, &c)]),
        RIVAL_300 => message(10, &[(1, &[8, light + 1]), (3, &c)]),
        RIVAL_700 => message(579, &[(1, &[5]), (3, &[light]), (4, &c), (0x0C, &[light, 1])]),
        SENSEI => message(66, &[(1, &[0x5B]), (3, &[light]), (0x14, &[1]), (0x1C, &[1]), (0x1D, &c), (0x20, &c)]),
        RIVAL_3 => message(8, &[(1, &[5]), (3, &[light]), (4, &c), (7, &[0x64])]),
        RIVAL_3_RADIO => message(64, &[(1, &[0x13, light]), (3, &c)]),
        AEROX => message(65, &[(1, &[0x21, 1 << light]), (3 + 3 * light as usize, &c)]),
        AEROX_CABLE => message(64, &[(1, &[0x21, 1, light]), (4, &c)]),
        _ => message(64, &[(1, &[0x61, 1, light]), (4, &c)]),
    }
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let (kind, lights) = (model.kind, lights(model.kind));
    // Their own effect would go on: they shall stand still.
    match kind {
        RIVAL_100 => wire.write(&[0, 7, 0, 1, 0, 0, 0, 0, 0, 0])?,
        RIVAL_300 => {
            for part in 1..=2 {
                wire.write(&[0, 7, part, 1, 0, 0, 0, 0, 0, 0])?;
            }
        }
        _ => {}
    }
    Ok(Box::new(Mouse { wire, kind, lights, sent: vec![None; lights.len()], rest: None }))
}

struct Mouse {
    wire: AnyWire,
    kind: u16,
    lights: &'static [u8],
    sent: Vec<Option<Color>>,
    /// A wireless mouse didn't answer: no message before this.
    rest: Option<Instant>,
}

impl Light for Mouse {
    fn spots(&self) -> Vec<(f32, f32)> {
        let n = self.lights.len();
        (0..n).map(|i| (if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 }, 0.5)).collect()
    }

    fn ready(&self) -> bool {
        self.rest.is_none_or(|t| Instant::now() >= t)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.rest = None;
        let (mut new, mut silent) = (false, false);
        for (i, &light) in self.lights.iter().enumerate() {
            let c = colors.get(i).copied().unwrap_or_default();
            if self.sent[i] == Some(c) {
                continue;
            }
            let m = paint(self.kind, light, c);
            if self.kind == RIVAL_700 {
                self.wire.set_feature(&m)?
            } else {
                self.wire.write(&m)?
            }
            match self.kind {
                AEROX => self.wire.pause(Duration::from_millis(2)),
                // Without reading its answers it stops listening. What is in them doesn't matter.
                AEROX_RADIO if !silent => silent = self.wire.read(PATIENCE)?.is_none(),
                _ => {}
            }
            self.sent[i] = Some(c);
            new = true;
        }
        if new && self.kind == RIVAL_3 {
            self.wire.write(&[0, 6, 0, 4])?;
        }
        if silent {
            // Off or asleep: it gets everything again later.
            self.sent.fill(None);
            self.rest = Some(Instant::now() + REST);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    const PICTURE: [Color; 4] = [[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]];

    fn plug(product: u16, answer: bool) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(move |_, m| if answer { vec![m.to_vec()] } else { vec![] });
        (t, open(wire, MODELS.iter().find(|m| m.product == product).unwrap(), &Seen::default(), &[]).unwrap())
    }

    /// Everything one picture sends. The same again must send nothing, and a pulled plug is told.
    fn log(product: u16, lights: usize) -> Vec<(Way, Vec<u8>)> {
        let (t, mut light) = plug(product, true);
        assert_eq!(light.spots().len(), lights);
        light.show(&PICTURE).unwrap();
        let log = t.lock().unwrap().log.clone();
        light.show(&PICTURE).unwrap();
        assert_eq!(t.lock().unwrap().log, log);
        t.lock().unwrap().gone = true;
        assert!(light.show(&PICTURE[1..]).is_err());
        log
    }

    fn write(len: usize, m: &[u8]) -> (Way, Vec<u8>) {
        (Way::Write, [m, &vec![0; len - m.len()]].concat())
    }

    #[test]
    fn rival_100_and_300() {
        assert_eq!(log(0x1702, 1), [write(10, &[0, 7, 0, 1]), write(10, &[0, 5, 0, 1, 2, 3])]);
        let all = [write(10, &[0, 7, 1, 1]), write(10, &[0, 7, 2, 1]), write(10, &[0, 8, 2, 1, 2, 3]), write(10, &[0, 8, 1, 4, 5, 6])];
        assert_eq!(log(0x1710, 2), all);
    }

    #[test]
    fn rival_700() {
        let all = log(0x1700, 2);
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|(w, m)| *w == Way::Feature && m.len() == 579));
        assert_eq!(all[0].1[..16], [0, 5, 0, 1, 1, 2, 3, 0, 0, 0, 0, 0, 1, 1, 0, 0]);
        assert_eq!(all[1].1[..16], [0, 5, 0, 0, 4, 5, 6, 0, 0, 0, 0, 0, 0, 1, 0, 0]);
        assert!(all.iter().all(|(_, m)| m[16..].iter().all(|b| *b == 0)));
    }

    #[test]
    fn sensei() {
        let mut m = [0; 0x23];
        m[1] = 0x5B;
        m[3] = 1;
        m[0x14] = 1;
        m[0x1C] = 1;
        m[0x1D..].copy_from_slice(&[1, 2, 3, 1, 2, 3]);
        let wheel = write(66, &m);
        m[3] = 0;
        m[0x1D..].copy_from_slice(&[4, 5, 6, 4, 5, 6]);
        assert_eq!(log(0x1832, 2), [wheel, write(66, &m)]);
    }

    #[test]
    fn rival_3() {
        let all = [
            write(8, &[0, 5, 0, 1, 1, 2, 3, 0x64]),
            write(8, &[0, 5, 0, 2, 4, 5, 6, 0x64]),
            write(8, &[0, 5, 0, 3, 7, 8, 9, 0x64]),
            write(8, &[0, 5, 0, 4, 10, 11, 12, 0x64]),
            write(4, &[0, 6, 0, 4]),
        ];
        assert_eq!(log(0x184C, 4), all);
        assert_eq!(log(0x1830, 1), [write(64, &[0, 0x13, 1, 1, 2, 3])]);
    }

    #[test]
    fn aerox() {
        let all = [write(65, &[0, 0x21, 1, 1, 2, 3]), write(65, &[0, 0x21, 2, 0, 0, 0, 4, 5, 6]), write(65, &[0, 0x21, 4, 0, 0, 0, 0, 0, 0, 7, 8, 9])];
        assert_eq!(log(0x1836, 3), all);
        assert_eq!(log(0x1850, 3), all);
        let all = |f: u8| [write(64, &[0, f, 1, 0, 1, 2, 3]), write(64, &[0, f, 1, 1, 4, 5, 6]), write(64, &[0, f, 1, 2, 7, 8, 9])];
        assert_eq!(log(0x183A, 3), all(0x21));
        assert_eq!(log(0x1838, 3), all(0x61));
    }

    #[test]
    fn a_mouse_that_sleeps_gets_everything_again() {
        let (t, mut light) = plug(0x1838, false);
        light.show(&PICTURE).unwrap();
        assert!(!light.ready());
        light.show(&PICTURE).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 6);
        // One with a cable isn't asked.
        let (_, mut light) = plug(0x183A, false);
        light.show(&PICTURE).unwrap();
        assert!(light.ready());
    }

    #[test]
    fn nothing_saves_or_sets_the_speed() {
        for m in MODELS {
            for &light in lights(m.kind) {
                assert!(![0x09, 0x11, 0x59, 0x2D, 0x23, 0x6D, 0x51].contains(&paint(m.kind, light, [0xFF; 3])[1]), "{}", m.name);
            }
        }
    }
}
