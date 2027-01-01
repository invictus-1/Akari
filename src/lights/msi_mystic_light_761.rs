//! The newest MSI mainboards (800 series) with Mystic Light: a header for fans and three for strips.
//!
//! How they talk is from the OpenRGB project: MSIMotherboard761Controller.cpp by rom4ster and
//! MSIMotherboardControllerDetect.cpp, SPDX-License-Identifier: GPL-2.0-or-later. `msi_mystic_light`
//! finds them and starts them here.
//!
//! The last byte of the message 0x50 saves the lights in the board; here it is always 0. Left out
//! are its messages 0xBB and 0x84 (all lights on, a header back to the older kind of strip): nobody
//! says whether the board keeps them. Lights in the board's own pipes are left out too, because only
//! the board's name tells which has them.

use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::{Duration, Instant};

#[rustfmt::skip]
const BOARDS: [u16; 32] = [
    0x7C91, 0x7E20, 0x7E32, 0x7E34, 0x7E41, 0x7E47, 0x7E49, 0x7E50, 0x7E51, 0x7E53, 0x7E56, 0x7E57, 0x7E59, 0x7E61, 0x7E62, 0x7E66,
    0x7E70, 0x7E71, 0x7E75, 0x7E76, 0x7E78, 0x7E79, 0x7E80, 0x7E81, 0x7E82, 0x7E83, 0x7E84, 0x7E85, 0x7E86, 0x7E87, 0x7E89, 0x7E97,
];

/// Each header: its name, its row in the settings, and what it is called in the message with colors.
const HEADERS: [(&str, usize, [u8; 2]); 4] = [("JAF", 3, [8, 0]), ("JARGB1", 0, [4, 0]), ("JARGB2", 1, [4, 1]), ("JARGB3", 2, [4, 2])];
const MOST: usize = 240;
/// Until the person says how long their strip is.
const USUAL: usize = 40;
const PAUSE: Duration = Duration::from_millis(20);
/// A picture that stays the same is told again only this often.
const REMIND: Duration = Duration::from_secs(1);

struct Ports {
    wire: AnyWire,
    zones: Vec<Zone>,
    /// How many lights the board was told each header has.
    told: Option<Vec<usize>>,
    sent: Vec<Option<(Vec<Color>, Instant)>>,
}

pub fn open(mut wire: AnyWire, number: u16) -> Result<Box<dyn Light>, String> {
    if !BOARDS.contains(&number) {
        return Err(format!("a board we don't know: {number:04X}"));
    }
    // Reading its settings once makes it listen; what they are doesn't matter.
    let _ = wire.get_feature(0x50, 290);
    let zones = HEADERS.iter().map(|h| Zone { name: h.0.into(), count: USUAL, most: MOST, group: 1 }).collect();
    Ok(Box::new(Ports { wire, zones, told: None, sent: vec![None; HEADERS.len()] }))
}

/// Every header takes its colors from us; the board's other parts stay off.
fn settings(counts: &[usize]) -> Vec<u8> {
    const ON: [u8; 14] = [9, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 3];
    let mut m = vec![0; 290];
    m[0] = 0x50;
    for (row, at) in m[1..289].chunks_exact_mut(16).enumerate() {
        if row < 4 || row == 17 {
            at[..14].copy_from_slice(&ON);
            at[14] = if row == 17 { 0x95 } else { 0x15 };
        }
        at[15] = HEADERS.iter().zip(counts).find(|(h, _)| h.1 == row).map_or(0x1E, |(_, n)| *n as u8);
    }
    m
}

impl Light for Ports {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let counts: Vec<usize> = self.zones.iter().map(|z| z.count).collect();
        if self.told.as_ref() != Some(&counts) {
            self.told = None;
            self.wire.set_feature(&settings(&counts))?;
            self.wire.pause(PAUSE);
            self.sent.fill(None);
            self.told = Some(counts.clone());
        }
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for ((header, count), sent) in HEADERS.iter().zip(counts).zip(&mut self.sent) {
            let all: Vec<Color> = rest.by_ref().take(count).collect();
            // The board is slow, so a header that stays as it is waits.
            if all.is_empty() || sent.as_ref().is_some_and(|(c, at)| *c == all && at.elapsed() < REMIND) {
                continue;
            }
            *sent = None;
            let mut m = vec![0x51, 9, header.2[0], header.2[1], 0, 0, count as u8];
            m.extend(all.iter().flatten());
            m.resize(727, 0);
            self.wire.set_feature(&m)?;
            *sent = Some((all, Instant::now()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::set_counts;
    use super::super::twin::{Way, twin};
    use super::*;

    #[test]
    fn settings_once_then_each_header_its_colors() {
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, 0x7E51).unwrap();
        assert_eq!(l.spots().len(), 160);
        set_counts(&mut *l, &[2, 3, 0, 999]);
        assert_eq!(l.spots().len(), 2 + 3 + 240);
        let mut colors: Vec<Color> = (0..245).map(|i| [i as u8, 1, 2]).collect();
        l.show(&colors).unwrap();
        // Only the second header changes.
        colors[2] = [99, 1, 2];
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Feature);
        assert_eq!(sent.iter().map(|m| (m[0], m.len())).collect::<Vec<_>>(), [(0x50, 290), (0x51, 727), (0x51, 727), (0x51, 727), (0x51, 727)]);
        let on = [9, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 3];
        let row = |r: usize| &sent[0][1 + 16 * r..17 + 16 * r];
        for (r, end) in [(0, [0x15, 3]), (1, [0x15, 0]), (2, [0x15, 240]), (3, [0x15, 2]), (17, [0x95, 0x1E])] {
            assert_eq!(row(r), [&on[..], &end].concat(), "row {r}");
        }
        for r in 4..17 {
            assert_eq!(row(r), [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x1E]);
        }
        assert_eq!(sent[0][289], 0);
        assert_eq!(sent[1][..14], [0x51, 9, 8, 0, 0, 0, 2, 0, 1, 2, 1, 1, 2, 0]);
        assert_eq!(sent[2][..17], [0x51, 9, 4, 0, 0, 0, 3, 2, 1, 2, 3, 1, 2, 4, 1, 2, 0]);
        assert_eq!(sent[3][..10], [0x51, 9, 4, 2, 0, 0, 240, 5, 1, 2]);
        assert_eq!(sent[3][724..], [244, 1, 2]);
        assert_eq!(sent[4][..10], [0x51, 9, 4, 0, 0, 0, 3, 99, 1, 2]);
    }

    #[test]
    fn unknown_boards_get_nothing_and_a_pulled_plug_is_an_error() {
        let (t, wire) = twin(|_, _| vec![]);
        assert!(open(wire, 0x7D75).is_err());
        assert!(t.lock().unwrap().log.is_empty());
        let (t, wire) = twin(|_, _| vec![]);
        let mut l = open(wire, 0x7E34).unwrap();
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[1; 3]; 160]).is_err());
    }
}
