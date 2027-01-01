//! MSI laptops with SteelSeries lights: the keyboard with a light under each key (KLC) and the bar
//! at the front with the logo on the lid (ALC). In the Raider 16 of 2026 one controller has both.
//!
//! How they talk is from the OpenRGB project: MSILaptopController.cpp, MSILaptopControllerDetect.cpp
//! and RGBController_MSILaptop.cpp, SPDX-License-Identifier: GPL-2.0-or-later. That the
//! Raider 16's keyboard takes the messages for the bar too is from msi-lightbar-linux, Copyright (c)
//! 2026 fenyx, MIT. It sends one more message (09) whose meaning nobody gives, so that one is left
//! out. Nothing of all this is saved in the laptop.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::{Duration, Instant};

const KEYS: u16 = 0;
/// Four lights: three on the bar, then the logo.
const BAR: u16 = 1;
/// The logo, then a bar of 52.
const LONG_BAR: u16 = 2;
const LONG: u8 = 53;
/// The keyboard, then the logo and a bar of 54.
const BOTH: u16 = 3;
const BOTH_BAR: u8 = 55;

const fn model(product: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x1038, product, interface: Some(0), page: None, usage: None, name, kind }
}

const MODELS: &[Model] = &[
    model(0x1122, "MSI laptop keyboard", KEYS),
    model(0x113A, "MSI laptop keyboard", KEYS),
    // Raider 16 Max HX (B2WI). OpenRGB doesn't know it; on a real one it turned red like the others should.
    model(0x1167, "MSI laptop keyboard and light bar", BOTH),
    model(0x1161, "MSI laptop light bar", BAR),
    model(0x114B, "MSI laptop light bar", LONG_BAR),
];

pub const FAMILY: Family = Family { models: MODELS, open };

/// The keyboard of the 18-inch Raider, each key by its number in the USB standard; 0 is no key.
/// Smaller laptops lack some of them and pass over those colors.
#[rustfmt::skip]
const GRID: [[u8; 23]; 6] = [
    [0x29, 0, 0x3A, 0x3B, 0x3C, 0x3D, 0, 0x3E, 0x3F, 0x40, 0x41, 0, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0, 0, 0, 0, 0x66],
    [0x35, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0, 0x49, 0x4B, 0, 0x53, 0x54, 0x55, 0x56, 0],
    [0x2B, 0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x31, 0, 0x4C, 0x4E, 0, 0x5F, 0x60, 0x61, 0x57, 0],
    [0x39, 0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x28, 0, 0, 0, 0, 0, 0x5C, 0x5D, 0x5E, 0, 0],
    [0xE1, 0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0, 0, 0, 0, 0x52, 0, 0x59, 0x5A, 0x5B, 0x58, 0],
    [0xE0, 0xE3, 0xE2, 0, 0, 0, 0x2C, 0, 0, 0, 0xE6, 0xE4, 0xF0, 0, 0x50, 0x51, 0x4F, 0, 0x62, 0, 0x63, 0, 0],
];
/// The extra key of European keyboards, which these laptops have right of the right Alt.
const EXTRA: (u8, (f32, f32)) = (0x64, (10.5 / 22.0, 1.0));

/// The long message, for colors, with the report's number in front.
const SIZE: usize = 525;
/// The keyboard doesn't look at more than about a hundred colors in one message.
const AT_ONCE: usize = 64;
const AT_ONCE_LONG: usize = 30;
/// How the message for the bar ends on the Raider 16.
const END: [u8; 2] = [0x08, 0x39];
/// A picture that stays the same is told again only this often.
const REMIND: Duration = Duration::from_secs(1);

struct MsiLaptop {
    wire: AnyWire,
    kind: u16,
    /// The number of each light and where it is.
    lights: Vec<(u8, (f32, f32))>,
    sent: Option<(Vec<Color>, Instant)>,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let keys = |high: f32| {
        let all = GRID.iter().enumerate().flat_map(move |(y, row)| row.iter().enumerate().map(move |(x, &k)| (k, (x as f32 / 22.0, y as f32 / 5.0 * high))));
        all.filter(|(k, _)| *k != 0).chain([(EXTRA.0, (EXTRA.1.0, EXTRA.1.1 * high))])
    };
    let bar = |lights: u8| (0..lights).map(move |i| (i, if i == 0 { (0.5, 0.0) } else { ((i - 1) as f32 / (lights - 2) as f32, 1.0) }));
    let lights = match model.kind {
        KEYS => keys(1.0).collect(),
        BAR => vec![(0, (0.0, 1.0)), (1, (0.5, 1.0)), (2, (1.0, 1.0)), (3, (0.5, 0.0))],
        LONG_BAR => bar(LONG).collect(),
        // The bar is in front of the last row of keys.
        _ => keys(0.85).chain(bar(BOTH_BAR)).collect(),
    };
    Ok(Box::new(MsiLaptop { wire, kind: model.kind, lights, sent: None }))
}

impl MsiLaptop {
    fn keys(&mut self, named: &[(u8, Color)]) -> Result<(), String> {
        for part in named.chunks(AT_ONCE) {
            let mut m = [0; SIZE];
            (m[1], m[3]) = (0x0C, if self.kind == BAR { 0x06 } else { 0x66 });
            // Places with the number 0xFF are passed over.
            m[5..].iter_mut().step_by(4).for_each(|id| *id = 0xFF);
            for (at, (id, [r, g, b])) in m[5..].chunks_exact_mut(4).zip(part) {
                at.copy_from_slice(&[*id, *r, *g, *b]);
            }
            self.wire.set_feature(&m)?;
        }
        Ok(())
    }

    /// On the Raider 16 the number of lights in a message must never be 11, 24, 36 or 42: it would
    /// take that for a part of the keyboard and turn it dark. 30 and 25 are fine.
    fn long_bar(&mut self, named: &[(u8, Color)]) -> Result<(), String> {
        let parts = named.chunks(AT_ONCE_LONG).count();
        for (i, part) in named.chunks(AT_ONCE_LONG).enumerate() {
            let mut m = [0; SIZE];
            (m[1], m[3]) = (0x0E, part.len() as u8);
            for (at, (id, c)) in m[5..].chunks_exact_mut(12).zip(part) {
                at[..3].copy_from_slice(c);
                (at[9], at[11]) = (1, *id);
            }
            if self.kind == BOTH {
                m[SIZE - 2..].copy_from_slice(&END);
            }
            self.wire.set_feature(&m)?;
            // Now show it: the Raider 16 after each message, the others once at the end.
            if self.kind == BOTH || i + 1 == parts {
                let mut m = [0; 65];
                (m[1], m[3]) = (0x0D, 0x02);
                self.wire.write(&m)?;
            }
        }
        Ok(())
    }
}

impl Light for MsiLaptop {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.lights.iter().map(|l| l.1).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut all = colors.to_vec();
        all.resize(self.lights.len(), [0; 3]);
        if self.sent.as_ref().is_some_and(|(c, at)| *c == all && at.elapsed() < REMIND) {
            return Ok(());
        }
        self.sent = None;
        let named: Vec<(u8, Color)> = self.lights.iter().map(|l| l.0).zip(all.iter().copied()).collect();
        match self.kind {
            LONG_BAR => self.long_bar(&named)?,
            BOTH => {
                let (keys, bar) = named.split_at(named.len() - BOTH_BAR as usize);
                self.keys(keys)?;
                self.long_bar(bar)?;
            }
            _ => self.keys(&named)?,
        }
        self.sent = Some((all, Instant::now()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn start(product: u16) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]).unwrap())
    }

    #[test]
    fn a_keyboard_gets_its_keys_in_two_messages() {
        for product in [0x1122, 0x113A] {
            let (t, mut l) = start(product);
            // The 102 lights OpenRGB has for it, none twice.
            assert_eq!(l.spots().len(), 102);
            let mut colors = vec![[0; 3]; 102];
            (colors[0], colors[1], colors[63], colors[64], colors[101]) = ([1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12], [13, 14, 15]);
            l.show(&colors).unwrap();
            let t = t.lock().unwrap();
            let sent = t.sent(Way::Feature);
            assert_eq!((t.log.len(), sent.len()), (2, 2));
            assert!(sent.iter().all(|m| m.len() == 525 && m[..5] == [0, 0x0C, 0, 0x66, 0]));
            // Escape and F1 come first, the 64th place ends the first message.
            assert_eq!(sent[0][5..13], [0x29, 1, 2, 3, 0x3A, 4, 5, 6]);
            assert_eq!(sent[0][5 + 63 * 4 + 1..5 + 64 * 4 + 4], [7, 8, 9, 0xFF, 0, 0, 0]);
            assert_eq!(sent[1][6..9], [10, 11, 12]);
            assert_eq!(sent[1][5 + 37 * 4..5 + 39 * 4], [0x64, 13, 14, 15, 0xFF, 0, 0, 0]);
            // The last of the 130 places.
            assert_eq!(sent[1][521..], [0xFF, 0, 0, 0]);
            let mut ids: Vec<u8> = sent.iter().flat_map(|m| m[5..].iter().step_by(4).copied()).filter(|i| *i != 0xFF).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), 102);
        }
    }

    #[test]
    fn the_short_bar_has_four_lights() {
        let (t, mut l) = start(0x1161);
        assert_eq!(l.spots().len(), 4);
        l.show(&[[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12], [99; 3]]).unwrap();
        let t = t.lock().unwrap();
        let mut want = vec![0, 0x0C, 0, 0x06, 0, 0, 1, 2, 3, 1, 4, 5, 6, 2, 7, 8, 9, 3, 10, 11, 12];
        while want.len() < 525 {
            want.extend([0xFF, 0, 0, 0]);
        }
        assert_eq!(t.log, [(Way::Feature, want)]);
    }

    #[test]
    fn the_long_bar_has_53_lights_and_an_end_message() {
        let (t, mut l) = start(0x114B);
        assert_eq!(l.spots().len(), 53);
        l.show(&(0..53).map(|i| [i, 100, 200]).collect::<Vec<_>>()).unwrap();
        let t = t.lock().unwrap();
        assert_eq!(t.log.len(), 3);
        let sent = t.sent(Way::Feature);
        assert_eq!(sent[0][..5], [0, 0x0E, 0, 30, 0]);
        assert_eq!(sent[0][5..29], [0, 100, 200, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 100, 200, 0, 0, 0, 0, 0, 0, 1, 0, 1]);
        assert_eq!(sent[1][..5], [0, 0x0E, 0, 23, 0]);
        assert_eq!(sent[1][5..17], [30, 100, 200, 0, 0, 0, 0, 0, 0, 1, 0, 30]);
        assert!(sent[1][5 + 23 * 12..].iter().all(|b| *b == 0));
        let mut end = vec![0, 0x0D, 0, 0x02];
        end.resize(65, 0);
        assert_eq!(t.log[2], (Way::Write, end));
    }

    #[test]
    fn the_raider_16_gets_keys_and_bar() {
        let (t, mut l) = start(0x1167);
        assert_eq!(l.spots().len(), 102 + 55);
        assert!(l.spots().iter().all(|(x, y)| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y)));
        let mut colors = vec![[7; 3]; 102];
        colors.extend((0..55).map(|i| [i, 100, 200]));
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let ways: Vec<(Way, [u8; 4])> = t.log.iter().map(|(w, m)| (*w, [m[0], m[1], m[2], m[3]])).collect();
        let (f, w) = (Way::Feature, Way::Write);
        assert_eq!(ways, [(f, [0, 0x0C, 0, 0x66]), (f, [0, 0x0C, 0, 0x66]), (f, [0, 0x0E, 0, 30]), (w, [0, 0x0D, 0, 2]), (f, [0, 0x0E, 0, 25]), (w, [0, 0x0D, 0, 2])]);
        let sent = t.sent(f);
        // The logo is light 0, the bar ends with 54.
        assert_eq!(sent[2][5..29], [0, 100, 200, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 100, 200, 0, 0, 0, 0, 0, 0, 1, 0, 1]);
        assert_eq!(sent[3][5 + 24 * 12..5 + 25 * 12], [54, 100, 200, 0, 0, 0, 0, 0, 0, 1, 0, 54]);
        for m in &sent[2..] {
            assert_eq!((m.len(), &m[523..]), (525, &[0x08, 0x39][..]));
            assert!(![11, 24, 36, 42].contains(&m[3]));
        }
        assert!(sent[3][5 + 25 * 12..523].iter().all(|b| *b == 0));
    }

    #[test]
    fn the_same_picture_goes_out_once_and_a_pulled_plug_is_an_error() {
        let (t, mut l) = start(0x1122);
        for _ in 0..5 {
            l.show(&[[9; 3]; 102]).unwrap();
        }
        assert_eq!(t.lock().unwrap().log.len(), 2);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[8; 3]; 102]).is_err());
        t.lock().unwrap().gone = false;
        // After an error the keyboard may show anything, so the same picture goes out again.
        l.show(&[[8; 3]; 102]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 4);
    }
}
