//! Gigabyte and AORUS mainboards with RGB Fusion 2 over USB.
//!
//! How they talk is from the OpenRGB project: GigabyteRGBFusion2USBController.cpp and
//! RGBController_GigabyteRGBFusion2USB.cpp by jackun and megadjc,
//! SPDX-License-Identifier: GPL-2.0-or-later. Only the numbers of each chip's headers and lights
//! were looked up in GigabyteFusion2USB_Devices.h and .cpp, whose heads name their authors and which are
//! GPL-2.0-only; none of their code is here.
//!
//! Nothing here saves: the board has messages of its own for that (0x5E, 0x47 and 0x33), and none
//! of them is sent.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::{Duration, Instant};

const fn model(vendor: u16, product: u16, name: &'static str) -> Model {
    Model { vendor, product, interface: None, page: Some(0xFF89), usage: Some(0xCC), name, kind: product }
}

const IT8950: u16 = 0x8950;
const IT5711: u16 = 0x5711;
const GC_USB: u16 = 0xA100;

const MODELS: &[Model] = &[
    model(0x048D, 0x8297, "Gigabyte mainboard"),
    model(0x048D, IT8950, "Gigabyte mainboard"),
    model(0x048D, 0x5702, "Gigabyte mainboard"),
    model(0x048D, IT5711, "Gigabyte mainboard"),
    model(0x0414, GC_USB, "Gigabyte light controller"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

const ID: u8 = 0xCC;
const SIZE: usize = 64;
/// Colors in one message.
const AT_ONCE: usize = 19;
/// The board needs this after the built-in effects are switched.
const PAUSE: Duration = Duration::from_millis(50);
/// Until the person says how long their strip is.
const USUAL: usize = 40;
/// A picture that stays the same is told again only this often.
const REMIND: Duration = Duration::from_secs(1);

/// A strip: its number in messages with colors, and where in the answers the order of red, green
/// and blue on it stands (which answer, which byte).
struct Strip {
    name: &'static str,
    number: u8,
    order: (usize, usize),
}

const STRIPS: [Strip; 6] = [
    Strip { name: "Header 1", number: 0x58, order: (0, 44) },
    Strip { name: "Header 2", number: 0x59, order: (0, 48) },
    Strip { name: "Header 3", number: 0x62, order: (1, 4) },
    Strip { name: "Header 4", number: 0x63, order: (1, 8) },
    // These two are on newer boards themselves.
    Strip { name: "Board strip 1", number: 0x64, order: (1, 12) },
    Strip { name: "Board strip 2", number: 0x65, order: (1, 16) },
];
/// The lights that take a strip's place when it isn't one.
const BOARD_STRIPS: [(usize, u8); 2] = [(4, 9), (5, 10)];

enum Part {
    /// Which of `STRIPS`, and where on each light blue, green and red go.
    Strip(usize, [usize; 3]),
    /// One light, by its number.
    Single(u8),
}

struct Fusion2 {
    wire: AnyWire,
    product: u16,
    zones: Vec<Zone>,
    parts: Vec<Part>,
    /// How many lights the board counts on for each strip, in its own steps.
    steps: [u8; 6],
    /// Whether the built-in effects were switched off on the strips.
    ours: bool,
    sent: Vec<Option<Vec<Color>>>,
    at: Option<Instant>,
}

fn tell(wire: &mut AnyWire, what: &[u8]) -> Result<(), String> {
    let mut m = [0; SIZE];
    m[0] = ID;
    m[1..1 + what.len()].copy_from_slice(what);
    wire.set_feature(&m)
}

fn ask(wire: &mut AnyWire, what: u8) -> Result<Vec<u8>, String> {
    tell(wire, &[what])?;
    let a = wire.get_feature(ID, SIZE)?;
    if a.len() == SIZE { Ok(a) } else { Err("a strange answer about itself".into()) }
}

/// Where blue, green and red go; None when the board says nothing useful, as it does for a strip
/// that is off.
fn order(answers: &[Vec<u8>], (which, at): (usize, usize)) -> Option<[usize; 3]> {
    let o = answers.get(which)?.get(at..at + 4)?;
    let mut sorted = [o[0], o[1], o[2]];
    sorted.sort();
    (o[3] == 0 && sorted == [0, 1, 2]).then(|| [o[0] as usize, o[1] as usize, o[2] as usize])
}

/// How many lights the two strips on a newer board have, by its firmware. 0: not known.
fn board_strips(firmware: u8, revision: u8) -> [usize; 2] {
    match (firmware, revision) {
        (0x00, _) => [27, 2],
        (0x02, _) => [14, 6],
        (0x03 | 0x08, _) => [13, 0],
        (0x05, _) | (0x0C, 6) => [8, 4],
        (0x06 | 0x09, _) => [12, 9],
        (0x0B, 5) => [26, 18],
        (0x0C, _) => [10, 4],
        _ => [0, 0],
    }
}

/// The board's step for so many lights: up to 32, 64, 256, 512 or 1024.
fn step(count: usize) -> u8 {
    [32, 64, 256, 512].iter().filter(|most| count > **most).count() as u8
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let product = model.kind;
    let mut answers = vec![ask(&mut wire, 0x60)?];
    if product == IT5711 {
        // Without this answer only the first two headers can be used.
        answers.push(ask(&mut wire, 0x61).unwrap_or_default());
    }
    let about = &answers[0];
    // Some boards have two of these chips, and the second has no headers.
    let second = about[2] == 1;
    let (headers, most, singles): (usize, usize, &[u8]) = match product {
        IT8950 => (2, 256, &[]),
        GC_USB => (1, 1024, &[]),
        IT5711 => (if second { 0 } else { 4 }, 256, &[0, 1, 2, 3, 4, 8]),
        _ if second => (0, 0, &[0, 1, 2, 3, 4, 5, 6, 7]),
        _ => (2, 1024, &[0, 1, 2, 3, 4, 7]),
    };
    let steps = [about[8] & 15, about[8] >> 4, about[9] & 15, about[9] >> 4, about[10] & 15, about[10] >> 4];

    let (mut zones, mut parts) = (vec![], vec![]);
    let mut add = |name: String, count: usize, most: usize, part: Part| {
        zones.push(Zone { name, count, most, group: 1 });
        parts.push(part);
    };
    for (i, strip) in STRIPS.iter().enumerate().take(headers) {
        if let Some(order) = order(&answers, strip.order) {
            add(strip.name.into(), USUAL, most, Part::Strip(i, order));
        }
    }
    let single = |id: u8| (format!("Light {}", id + 1), 1, 1, Part::Single(id));
    for (name, count, most, part) in singles.iter().map(|id| single(*id)) {
        add(name, count, most, part);
    }
    if product == IT5711 {
        for ((i, id), count) in BOARD_STRIPS.into_iter().zip(board_strips(about[7], about[6])) {
            match order(&answers, STRIPS[i].order) {
                Some(order) if count > 1 => add(STRIPS[i].name.into(), count, count, Part::Strip(i, order)),
                // A strip whose colors we can't place is left alone.
                None if count > 1 => {}
                _ => {
                    let (name, count, most, part) = single(id);
                    add(name, count, most, part);
                }
            }
        }
    }
    if zones.is_empty() {
        return Err("has no lights we can set".into());
    }

    if about[11] & 2 != 0 {
        // Windows would steer the lights at the same time.
        tell(&mut wire, &[0x48, 0])?;
    }
    // No lights that follow sound.
    tell(&mut wire, &[0x31, 0])?;
    let sent = vec![None; parts.len()];
    Ok(Box::new(Fusion2 { wire, product, zones, parts, steps, ours: false, sent, at: None }))
}

impl Fusion2 {
    fn prepare(&mut self) -> Result<(), String> {
        let mut steps = [0; 6];
        for (zone, part) in self.zones.iter().zip(&self.parts) {
            if let Part::Strip(i, _) = part {
                steps[*i] = step(zone.count);
            }
        }
        if steps != self.steps {
            let [a, b, c, d, e, f] = steps;
            tell(&mut self.wire, &[0x34, b << 4 | a, d << 4 | c, f << 4 | e])?;
            self.steps = steps;
        }
        if !self.ours {
            let strips = match self.product {
                GC_USB => 0x01,
                IT5711 => 0x7B,
                _ => 0x03,
            };
            tell(&mut self.wire, &[0x32, strips])?;
            self.wire.pause(PAUSE);
            self.ours = true;
        }
        Ok(())
    }
}

impl Light for Fusion2 {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        if self.at.is_none_or(|at| at.elapsed() >= REMIND) {
            self.sent.fill(None);
            self.at = None;
        }
        // After an error the lights may show anything, so everything goes out again.
        self.picture(colors).inspect_err(|_| self.at = None)?;
        self.at.get_or_insert_with(Instant::now);
        Ok(())
    }
}

impl Fusion2 {
    fn picture(&mut self, colors: &[Color]) -> Result<(), String> {
        self.prepare()?;
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        let (mut changed, mut singles) = (false, 0u32);
        for ((zone, part), sent) in self.zones.iter().zip(&self.parts).zip(&mut self.sent) {
            let all: Vec<Color> = rest.by_ref().take(zone.count).collect();
            if sent.as_ref() == Some(&all) {
                continue;
            }
            changed = true;
            match part {
                Part::Strip(i, [b, g, r]) => {
                    for (n, some) in all.chunks(AT_ONCE).enumerate() {
                        let [low, high] = ((n * AT_ONCE * 3) as u16).to_le_bytes();
                        let mut m = vec![STRIPS[*i].number, low, high, (some.len() * 3) as u8];
                        for c in some {
                            let mut at = [0; 3];
                            (at[*r], at[*g], at[*b]) = (c[0], c[1], c[2]);
                            m.extend(at);
                        }
                        tell(&mut self.wire, &m)?;
                    }
                }
                Part::Single(id) => {
                    let bit = 1u32 << id;
                    let mut m = [0; 17];
                    m[0] = if *id < 8 { 0x20 + id } else { 0x90 + id - 8 };
                    m[1..5].copy_from_slice(&bit.to_le_bytes());
                    // Steady, from full brightness down to none, blue first.
                    (m[10], m[11]) = (1, 0xFF);
                    m[13..16].copy_from_slice(&[all[0][2], all[0][1], all[0][0]]);
                    tell(&mut self.wire, &m)?;
                    singles |= bit;
                }
            }
            *sent = Some(all);
        }
        if changed {
            let [a, b, c, d] = singles.to_le_bytes();
            tell(&mut self.wire, &[0x28, a, b, c, d])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::set_counts;
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    /// What a board says about itself: which chip, its firmware and revision, and the order of
    /// colors on its strips.
    fn start(product: u16, chip: u8, firmware: [u8; 2], orders: [[u8; 4]; 6]) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(|_, _| vec![]);
        let mut about = vec![0; SIZE];
        (about[0], about[2], about[6], about[7], about[11]) = (ID, chip, firmware[1], firmware[0], 2);
        about[44..52].copy_from_slice(&orders[..2].concat());
        t.lock().unwrap().answers.push_back(about);
        if product == IT5711 {
            let mut more = vec![0; SIZE];
            more[0] = ID;
            more[4..20].copy_from_slice(&orders[2..].concat());
            t.lock().unwrap().answers.push_back(more);
        }
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        let l = open(wire, model, &Seen::default(), &[]);
        (t, l)
    }

    /// Blue at 2, green at 0, red at 1: the usual strip.
    const GRB: [u8; 4] = [2, 0, 1, 0];
    const RGB: [u8; 4] = [2, 1, 0, 0];

    fn filled(start: &[u8]) -> Vec<u8> {
        let mut m = start.to_vec();
        m.resize(SIZE, 0);
        m
    }

    #[test]
    fn an_older_board_gets_strips_and_single_lights() {
        let (t, l) = start(0x8297, 0, [0, 0], [GRB, RGB, [0; 4], [0; 4], [0; 4], [0; 4]]);
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 2 * USUAL + 6);
        assert_eq!(t.lock().unwrap().sent(Way::Feature), [filled(&[0xCC, 0x60]), filled(&[0xCC, 0x48]), filled(&[0xCC, 0x31])]);
        t.lock().unwrap().log.clear();
        set_counts(&mut *l, &[20, 100]);
        let mut colors = vec![[7, 8, 9]; 126];
        (colors[0], colors[19], colors[120], colors[125]) = ([1, 2, 3], [4, 5, 6], [10, 11, 12], [13, 14, 15]);
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Feature);
        assert!(sent.iter().all(|m| m.len() == 64));
        // 100 lights are in the step up to 256, 20 in the one up to 32.
        assert_eq!(sent[0], filled(&[0xCC, 0x34, 0x20]));
        assert_eq!(sent[1], filled(&[0xCC, 0x32, 0x03]));
        assert_eq!(t.paused, PAUSE);
        // 19 lights, then the last one, green first.
        assert_eq!(sent[2][..11], [0xCC, 0x58, 0, 0, 57, 2, 1, 3, 8, 7, 9]);
        assert_eq!(sent[3], filled(&[0xCC, 0x58, 57, 0, 3, 5, 4, 6]));
        // The other strip in six messages, red first.
        assert!(sent[4..10].iter().all(|m| m[1] == 0x59));
        assert_eq!(sent[9][..8], [0xCC, 0x59, 0x1D, 0x01, 15, 7, 8, 9]);
        // The board's first and last light, then both shown.
        assert_eq!(sent[10], filled(&[0xCC, 0x20, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0, 12, 11, 10]));
        assert_eq!(sent[15], filled(&[0xCC, 0x27, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0, 15, 14, 13]));
        assert_eq!(sent[16], filled(&[0xCC, 0x28, 0x9F]));
        assert_eq!(sent.len(), 17);
    }

    #[test]
    fn only_what_changed_goes_out_again() {
        let (t, l) = start(0x5702, 1, [0, 0], [[0; 4]; 6]);
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 8);
        let mut colors = [[1; 3]; 8];
        l.show(&colors).unwrap();
        t.lock().unwrap().log.clear();
        l.show(&colors).unwrap();
        assert!(t.lock().unwrap().log.is_empty());
        colors[2] = [2; 3];
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        assert_eq!(t.sent(Way::Feature), [filled(&[0xCC, 0x22, 4, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0, 2, 2, 2]), filled(&[0xCC, 0x28, 4])]);
    }

    #[test]
    fn a_newer_board_has_strips_of_its_own() {
        // Header 2 is off, header 3 says nonsense.
        let (t, l) = start(IT5711, 0, [6, 0], [GRB, [0; 4], [1, 1, 2, 0], GRB, GRB, GRB]);
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 2 * USUAL + 6 + 12 + 9);
        t.lock().unwrap().log.clear();
        set_counts(&mut *l, &[1, 1, 1, 1, 1, 1, 1, 1, 99, 0]);
        assert_eq!(l.zones()[8].count, 12);
        set_counts(&mut *l, &[1, 1, 1, 1, 1, 1, 1, 1, 12, 9]);
        l.show(&vec![[1, 2, 3]; 29]).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Feature);
        assert_eq!(sent[0], filled(&[0xCC, 0x32, 0x7B]));
        assert_eq!(sent[1], filled(&[0xCC, 0x58, 0, 0, 3, 2, 1, 3]));
        assert_eq!(sent[2], filled(&[0xCC, 0x63, 0, 0, 3, 2, 1, 3]));
        // The ninth light has a number of its own.
        assert_eq!(sent[8], filled(&[0xCC, 0x90, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0, 3, 2, 1]));
        assert_eq!((sent[9][1], sent[9][4], sent[10][1], sent[10][4]), (0x64, 36, 0x65, 27));
        assert_eq!(sent[11], filled(&[0xCC, 0x28, 0x1F, 0x01]));
        assert_eq!(sent.len(), 12);
    }

    #[test]
    fn strange_answers_send_nothing_and_a_pulled_plug_is_an_error() {
        let (_, l) = start(GC_USB, 0, [0, 0], [[9, 9, 9, 9]; 6]);
        assert!(l.is_err());
        for answers in [vec![], vec![vec![ID; 20]]] {
            let (t, wire) = twin(|_, _| vec![]);
            t.lock().unwrap().answers.extend(answers);
            assert!(open(wire, &MODELS[0], &Seen::default(), &[]).is_err());
            assert_eq!(t.lock().unwrap().log.len(), 1);
        }
        let (t, l) = start(IT8950, 0, [0, 0], [GRB; 6]);
        let mut l = l.unwrap();
        l.show(&[[1; 3]; 80]).unwrap();
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[2; 3]; 80]).is_err());
        t.lock().unwrap().gone = false;
        t.lock().unwrap().log.clear();
        // Both strips again in three messages each, though the picture is the one from before.
        l.show(&[[1; 3]; 80]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), 7);

        // A newer board that doesn't say the rest still has its first two headers.
        let (t, wire) = twin(|_, _| vec![]);
        let mut about = filled(&[ID]);
        about[44..52].copy_from_slice(&[GRB, GRB].concat());
        t.lock().unwrap().answers.push_back(about);
        assert_eq!(open(wire, &MODELS[3], &Seen::default(), &[]).unwrap().spots().len(), 2 * USUAL + 6);
    }
}
