//! Logitech devices with a few zones of light: mice on their cable, headsets, the G560 speakers and
//! the G213 keyboard.
//!
//! How they talk is from the OpenRGB project: LogitechLightspeedController.cpp,
//! LogitechGLightsyncController.cpp and LogitechG933Controller.cpp by TheRogueZeta,
//! LogitechG213Controller.cpp by edbgon and LogitechHIDPP20Controller.cpp,
//! SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! Each message says whether the device shall keep a color for good; ours always say no.

use super::known::{Family, Model, Seen};
use super::logitech::{HidPp, No};
use super::{AnyWire, Color, Light};
use std::time::{Duration, Instant};

const LIGHTS: u16 = 0x8070;
const COUNT: u8 = 0x00;
const ZONE: u8 = 0x10;
const EFFECT: u8 = 0x20;
const SET: u8 = 0x30;
/// Whether the lights listen to us or to the device itself.
const OURS: u8 = 0x80;
const STEADY: [u8; 2] = [0, 1];
/// No such device has more; anything above is nonsense.
const MOST_ZONES: u8 = 16;
const MOST_EFFECTS: u8 = 32;
/// A headset that is switched off isn't asked all the time.
const REST: Duration = Duration::from_secs(1);

const ZONES: u16 = 0;
/// Its zones are known, and it listens without being asked to.
const G213: u16 = 1;

const fn one(product: u16, interface: Option<i32>, page: u16, usage: Option<u16>, name: &'static str) -> Model {
    Model { vendor: 0x046D, product, interface, page: Some(page), usage, name, kind: ZONES }
}

const MODELS: &[Model] = &[
    Model { kind: G213, ..one(0xC336, Some(1), 0xFF43, Some(0x0602), "Logitech G213") },
    one(0xC084, Some(1), 0xFF00, Some(2), "Logitech G203 Prodigy"),
    one(0xC080, Some(1), 0xFF00, Some(2), "Logitech G303 Daedalus Apex"),
    one(0xC08F, Some(1), 0xFF00, Some(2), "Logitech G403 HERO"),
    one(0xC085, Some(1), 0xFF00, Some(2), "Logitech G Pro Gaming Mouse"),
    one(0xC08C, Some(1), 0xFF00, Some(2), "Logitech G Pro HERO Gaming Mouse"),
    one(0xC08D, None, 0xFF00, Some(2), "Logitech G502 Lightspeed (wired)"),
    one(0xC332, Some(1), 0xFF00, Some(2), "Logitech G502 Proteus Spectrum"),
    one(0xC08B, Some(1), 0xFF00, Some(2), "Logitech G502 HERO"),
    one(0xC083, Some(1), 0xFF00, Some(2), "Logitech G403 Prodigy"),
    one(0xC082, Some(1), 0xFF00, Some(2), "Logitech G403 Lightspeed (wired)"),
    one(0xC087, Some(1), 0xFF00, Some(2), "Logitech G703 Lightspeed (wired)"),
    one(0xC090, None, 0xFF00, Some(2), "Logitech G703 HERO Lightspeed (wired)"),
    one(0xC081, Some(1), 0xFF00, Some(2), "Logitech G900 Lightspeed (wired)"),
    one(0xC086, Some(1), 0xFF00, Some(2), "Logitech G903 Lightspeed (wired)"),
    one(0xC091, Some(2), 0xFF00, Some(2), "Logitech G903 HERO Lightspeed (wired)"),
    one(0xC088, Some(2), 0xFF00, Some(2), "Logitech G Pro Wireless (wired)"),
    one(0x0A5B, Some(3), 0xFF43, Some(514), "Logitech G933 Headset"),
    one(0x0A5C, Some(3), 0xFF43, Some(514), "Logitech G633 Headset"),
    one(0x0A89, Some(3), 0xFF43, Some(514), "Logitech G635 Headset"),
    one(0x0AB5, Some(3), 0xFF43, Some(514), "Logitech G733 Headset"),
    one(0x0AFE, Some(3), 0xFF43, Some(514), "Logitech G733 Headset"),
    one(0x0B1F, Some(3), 0xFF43, Some(514), "Logitech G733 Headset"),
    one(0x0A87, Some(3), 0xFF43, Some(514), "Logitech G935 Headset"),
    one(0x0A78, None, 0xFF43, None, "Logitech G560 Speakers"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let mut line = HidPp::new(wire, 0xFF);
    let feature = line.find(LIGHTS)?;
    let zones = if model.kind == G213 { (1..=5).map(|z| (z, 1)).collect() } else { zones(&mut line, feature)? };
    let sent = vec![None; zones.len()];
    Ok(Box::new(Zones { line, feature, zones, sent, asks: model.kind != G213, ours: false, rest: None, shown: 0 }))
}

/// Each zone with the place of "one steady color" in its list of effects.
fn zones(line: &mut HidPp, feature: u8) -> Result<Vec<(u8, u8)>, String> {
    let n = line.ask(feature, COUNT, &[])?[0];
    if !(1..=MOST_ZONES).contains(&n) {
        return Err(format!("the device claims {n} zones of light"));
    }
    let mut out = vec![];
    for z in 0..n {
        let effects = line.ask(feature, ZONE, &[z, 0])?[3].min(MOST_EFFECTS);
        for e in 0..effects {
            if line.ask(feature, EFFECT, &[z, e])?[2..4] == STEADY {
                out.push((z, e));
                break;
            }
        }
    }
    if out.is_empty() { Err("the device shows no steady colors".into()) } else { Ok(out) }
}

struct Zones {
    line: HidPp,
    feature: u8,
    zones: Vec<(u8, u8)>,
    sent: Vec<Option<Color>>,
    /// Whether it must be told that the lights are ours, and whether it was.
    asks: bool,
    ours: bool,
    /// It didn't answer: no message before this.
    rest: Option<Instant>,
    shown: u32,
}

impl Zones {
    fn paint(&mut self, colors: &[Color]) -> Result<(), No> {
        if self.asks && !self.ours {
            self.line.ask(self.feature, OURS, &[1, 1])?;
            self.ours = true;
        }
        for (i, &(zone, effect)) in self.zones.iter().enumerate() {
            let c = colors.get(i).copied().unwrap_or_default();
            if self.sent[i] == Some(c) {
                continue;
            }
            // 2: at once, without a fade. The last byte would keep the color for good.
            self.line.ask(self.feature, SET, &[zone, effect, c[0], c[1], c[2], 2, 0, 0, 0, 0, 0, 0, 0])?;
            self.sent[i] = Some(c);
        }
        Ok(())
    }
}

impl Light for Zones {
    fn spots(&self) -> Vec<(f32, f32)> {
        let n = self.zones.len();
        (0..n).map(|i| (if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 }, 0.5)).collect()
    }

    fn ready(&self) -> bool {
        self.rest.is_none_or(|t| Instant::now() >= t)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        // Now and then everything is said again, in case the device was off for a while.
        self.shown = self.shown.wrapping_add(1);
        if self.shown % 64 == 0 {
            self.sent.fill(None);
        }
        self.rest = None;
        match self.paint(colors) {
            Err(No::Broken(e)) => Err(e),
            Err(No::Refused(_)) => {
                self.ours = false;
                self.sent.fill(None);
                self.rest = Some(Instant::now() + REST);
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// Its own lighting comes back.
    fn release(&mut self) -> Result<(), String> {
        if self.ours {
            self.line.ask(self.feature, OURS, &[0, 0])?;
            self.ours = false;
            self.sent.fill(None);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::logitech::made_up::device;
    use super::super::twin::{Shared, Way, twin};
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    fn plug(product: u16, wire: AnyWire) -> Result<Box<dyn Light>, String> {
        open(wire, MODELS.iter().find(|m| m.product == product).unwrap(), &Seen::default(), &[])
    }

    /// Two zones with four effects each: "steady" is the third of the first zone and the second of
    /// the other. Silent when told so.
    fn g502(silent: Arc<AtomicBool>) -> (Shared, AnyWire) {
        twin(move |_, m| {
            let mut a = m.to_vec();
            match (m[2], m[3] & 0xF0) {
                (0, _) => a[4] = if m[4..6] == [0x80, 0x70] { 0x0E } else { 0 },
                (_, COUNT) => a[4] = 2,
                (_, ZONE) => a[7] = 4,
                (_, EFFECT) => a[6..8].copy_from_slice(if matches!(m[4..6], [0, 2] | [1, 1]) { &[0, 1] } else { &[0, 3] }),
                _ => {}
            }
            if silent.load(Relaxed) { vec![vec![2, 1, 1]] } else { vec![vec![2, 1, 1], a] }
        })
    }

    #[test]
    fn a_mouse_gets_its_colors_and_keeps_none() {
        let (t, wire) = g502(Default::default());
        let mut light = plug(0xC08B, wire).unwrap();
        assert_eq!(light.spots(), [(0.0, 0.5), (1.0, 0.5)]);
        t.lock().unwrap().log.clear();
        light.show(&[[10, 20, 30], [40, 50, 60]]).unwrap();
        // The second picture changes one zone only.
        light.show(&[[10, 20, 30], [0, 0, 0]]).unwrap();
        light.release().unwrap();
        let long = |m: &[u8]| {
            let mut all = vec![0x11, 0xFF, 0x0E];
            all.extend(m);
            all.resize(20, 0);
            all
        };
        let t = t.lock().unwrap();
        assert_eq!(
            t.sent(Way::Write),
            [long(&[0x87, 1, 1]), long(&[0x37, 0, 2, 10, 20, 30, 2]), long(&[0x37, 1, 1, 40, 50, 60, 2]), long(&[0x37, 1, 1, 0, 0, 0, 2]), long(&[0x87, 0, 0]),]
        );
    }

    #[test]
    fn the_g213_has_five_zones_and_is_never_claimed() {
        let (t, wire) = device(&[(0x8070, 0x0C)], |_, _, _| Some([0xAA, 1, 1]));
        let mut light = plug(0xC336, wire).unwrap();
        assert_eq!(light.spots().len(), 5);
        light.show(&[[1, 2, 3]; 5]).unwrap();
        light.release().unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent.len(), 6);
        for (i, m) in sent[1..].iter().enumerate() {
            assert_eq!(m[..10], [0x11, 0xFF, 0x0C, 0x37, i as u8 + 1, 1, 1, 2, 3, 2]);
            assert!(m[10..].iter().all(|b| *b == 0));
        }
    }

    #[test]
    fn a_silent_device_is_left_alone_for_a_while_and_then_asked_again() {
        let silent = Arc::new(AtomicBool::new(false));
        let (t, wire) = g502(silent.clone());
        let mut light = plug(0xC08B, wire).unwrap();
        silent.store(true, Relaxed);
        t.lock().unwrap().log.clear();
        light.show(&[[1; 3]; 2]).unwrap();
        assert!(!light.ready());
        assert_eq!(t.lock().unwrap().log.len(), 1);
        silent.store(false, Relaxed);
        light.show(&[[1; 3]; 2]).unwrap();
        assert!(light.ready());
        // The question whose lights they are again, then both zones.
        assert_eq!(t.lock().unwrap().log.len(), 4);
        t.lock().unwrap().gone = true;
        assert!(light.show(&[[9; 3]; 2]).is_err());
    }

    #[test]
    fn strange_answers_are_refused() {
        // No such feature.
        assert!(plug(0xC08B, device(&[(0x8071, 5)], |_, _, _| None).1).is_err());
        // It has the feature but says no to everything.
        assert!(plug(0xC08B, device(&[(0x8070, 5)], |_, _, _| Some([2, 0, 0])).1).is_err());
        // 200 zones.
        let (t, wire) = twin(|_, m| {
            let mut a = m.to_vec();
            a[4] = 200;
            vec![a]
        });
        assert!(plug(0xC08B, wire).is_err());
        assert_eq!(t.lock().unwrap().log.len(), 2);
    }
}
