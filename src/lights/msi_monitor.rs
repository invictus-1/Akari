//! MSI monitors with lights at their back.
//!
//! How they talk is from the OpenRGB project: MSIOptixController.cpp by Morgan Guimard (morg),
//! MSIMonitorController.cpp, MSIMonitorControllerDetect.cpp and RGBController_MSIMonitor72.cpp by
//! Andy Herbert and Ken Sanislo, SPDX-License-Identifier: GPL-2.0-or-later. The last byte of a
//! message saves the picture in the monitor; here it is always 0.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::{Duration, Instant};

const OPTIX: u16 = 0;
/// One that says itself which kind it is.
const ASK: u16 = 1;

const MODELS: &[Model] = &[
    Model { vendor: 0x1462, product: 0x3FA4, interface: Some(0), page: Some(0xFF00), usage: Some(1), name: "MSI Optix monitor", kind: OPTIX },
    Model { vendor: 0x1462, product: 0x3FA4, interface: Some(0), page: Some(0x01), usage: Some(0), name: "MSI monitor", kind: ASK },
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// What the monitor says it is, how many lights that has, and whether they count from the right.
#[rustfmt::skip]
const KINDS: &[(u8, u8, bool)] = &[
    (34, 9, false), (5, 12, true), (8, 24, false), (10, 9, false), (12, 9, false), (14, 14, false), (17, 8, true), (20, 12, false), (21, 18, false),
    (22, 24, false), (24, 12, false), (25, 24, false), (28, 9, false), (29, 24, true), (30, 21, true), (32, 7, false), (33, 7, false), (36, 9, false),
    (37, 22, false), (38, 20, false), (39, 8, true), (40, 12, false), (41, 14, true), (42, 22, false), (43, 21, false), (44, 9, false), (46, 9, false),
];
/// Older ones, and those that don't answer, take a shorter message.
const OLDER: [u8; 6] = [0, 1, 3, 4, 6, 7];
const OLDER_LIGHTS: usize = 9;

const ANSWER: Duration = Duration::from_millis(500);
/// The monitor blocks the USB line while it works, so others get their turn in between.
const PAUSE: Duration = Duration::from_millis(5);
/// A picture that stays the same is told again only this often.
const REMIND: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq)]
enum Talk {
    Optix,
    Newer,
    Older,
}

struct MsiMonitor {
    wire: AnyWire,
    talk: Talk,
    count: usize,
    from_right: bool,
    sent: Option<(Vec<Color>, Instant)>,
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let (talk, count, from_right) = if model.kind == OPTIX {
        (Talk::Optix, 12, false)
    } else {
        let kind = ask(&mut wire)?;
        match KINDS.iter().find(|k| k.0 == kind) {
            Some(k) => (Talk::Newer, k.1 as usize, k.2),
            None if OLDER.contains(&kind) => (Talk::Older, OLDER_LIGHTS, false),
            None => return Err(format!("a monitor of a kind we don't know: {kind}")),
        }
    };
    Ok(Box::new(MsiMonitor { wire, talk, count, from_right, sent: None }))
}

/// Which kind it is; 0 when it doesn't say.
fn ask(wire: &mut AnyWire) -> Result<u8, String> {
    for _ in 0..64 {
        if wire.read(Duration::ZERO)?.is_none() {
            break;
        }
    }
    let mut m = [0; 64];
    (m[0], m[1]) = (0x01, 0xB0);
    wire.write(&m)?;
    Ok(match wire.read(ANSWER)? {
        Some(a) if a.len() > 3 && a[1] == 0x5A => a[3],
        _ => 0,
    })
}

/// The steady picture at full brightness, in the message with room for 24 lights.
fn newer(head: [Color; 2], colors: &[Color]) -> Vec<u8> {
    let mut m = vec![0; 168];
    m[0] = 0x72;
    let [[r, g, b], [r2, g2, b2]] = head;
    for at in [1, 12] {
        m[at..at + 11].copy_from_slice(&[1, r, g, b, 0, 100, r2, g2, b2, 0x80, 0]);
    }
    m[95..167].iter_mut().zip(colors.iter().flatten()).for_each(|(to, c)| *to = *c);
    m
}

fn older(colors: &[Color]) -> Vec<u8> {
    let mut m = vec![0x71, 1, 0, 0, 0, 1, 100, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 100, 0, 0, 0, 0, 0];
    m.extend([0xFF, 0, 0].repeat(9));
    m.extend(colors.iter().flatten());
    m.push(0);
    m
}

impl Light for MsiMonitor {
    fn spots(&self) -> Vec<(f32, f32)> {
        (0..self.count).map(|i| (i as f32 / (self.count - 1) as f32, 0.5)).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut all = colors.to_vec();
        all.resize(self.count, [0; 3]);
        if self.sent.as_ref().is_some_and(|(c, at)| *c == all && at.elapsed() < REMIND) {
            return Ok(());
        }
        self.sent = None;
        let first = all[0];
        let mut row = all.clone();
        if self.from_right {
            row.reverse();
        }
        let m = match self.talk {
            // Its message has the same form, only with fixed values in front.
            Talk::Optix => newer([[0xFF; 3], [0, 0xFF, 0]], &row),
            Talk::Newer => newer([first, [0; 3]], &row),
            Talk::Older => older(&row),
        };
        self.wire.set_feature(&m)?;
        self.wire.pause(PAUSE);
        self.sent = Some((all, Instant::now()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn start(model: usize, kind: Option<u8>) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(move |way, _| kind.filter(|_| way == Way::Write).map(|k| vec![1, 0x5A, 0, k]).into_iter().collect());
        (t, open(wire, &MODELS[model], &Seen::default(), &[]))
    }

    #[test]
    fn an_optix_gets_twelve_lights() {
        let (t, l) = start(0, None);
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 12);
        l.show(&(1..=12).map(|i| [i, 50 + i, 100 + i]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        assert_eq!(t.log.len(), 1);
        let m = &t.log[0].1;
        assert_eq!((t.log[0].0, m.len()), (Way::Feature, 168));
        let head = [1, 0xFF, 0xFF, 0xFF, 0, 0x64, 0, 0xFF, 0, 0x80, 0];
        assert_eq!((m[0], &m[1..12], &m[12..23]), (0x72, &head[..], &head[..]));
        assert!(m[23..95].iter().all(|b| *b == 0));
        assert_eq!(m[95..101], [1, 51, 101, 2, 52, 102]);
        assert_eq!(m[128..131], [12, 62, 112]);
        assert!(m[131..].iter().all(|b| *b == 0));
    }

    #[test]
    fn a_newer_monitor_says_how_many_lights_it_has() {
        for (kind, count, _) in KINDS {
            let (_, l) = start(1, Some(*kind));
            assert_eq!(l.unwrap().spots().len(), *count as usize);
        }
        // This one counts from the right.
        let (t, l) = start(1, Some(39));
        l.unwrap().show(&(1..=8).map(|i| [i, 0, 9]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        let mut ask = vec![1, 0xB0];
        ask.resize(64, 0);
        assert_eq!(t.log[0], (Way::Write, ask));
        let m = &t.log[1].1;
        let head = [1, 1, 0, 9, 0, 100, 0, 0, 0, 0x80, 0];
        assert_eq!((m.len(), m[0], &m[1..12], &m[12..23]), (168, 0x72, &head[..], &head[..]));
        assert_eq!((&m[95..98], &m[116..119], m[167]), (&[8, 0, 9][..], &[1, 0, 9][..], 0));
        assert_eq!(t.paused, PAUSE);
    }

    #[test]
    fn an_older_monitor_gets_the_short_message() {
        for kind in [None, Some(3)] {
            let (t, l) = start(1, kind);
            let mut l = l.unwrap();
            assert_eq!(l.spots().len(), 9);
            l.show(&[[7, 8, 9]; 9]).unwrap();
            let t = t.lock().unwrap();
            let m = &t.log[1].1;
            assert_eq!(m.len(), 78);
            assert_eq!(m[..23], [0x71, 1, 0, 0, 0, 1, 0x64, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0x64, 0, 0, 0, 0, 0]);
            assert_eq!((&m[23..26], &m[47..53], m[76], m[77]), (&[0xFF, 0, 0][..], &[0xFF, 0, 0, 7, 8, 9][..], 9, 0));
        }
    }

    #[test]
    fn strange_kinds_are_refused_and_a_pulled_plug_is_an_error() {
        for kind in [2, 11, 13, 15, 31, 47, 200] {
            assert!(start(1, Some(kind)).1.is_err());
        }
        let (t, l) = start(1, Some(34));
        let mut l = l.unwrap();
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[1; 3]; 9]).is_err());
    }
}
