//! HyperX mice, mats and microphones: Pulsefire Surge, FPS Pro, Core, Raid, Haste and Dart, Fury
//! Ultra, Pulsefire Mat, QuadCast S, DuoCast and QuadCast 2 S, of Kingston's time and of HP's.
//!
//! How they talk is from the OpenRGB project: HyperXPulsefireSurgeController.cpp,
//! HyperXPulsefireFPSProController.cpp, HyperXPulsefireHasteController.cpp and
//! HyperXMousematController.cpp by Adam Honse (CalcProgrammer1), HyperXPulsefireRaidController.cpp by
//! Morgan Guimard (morg), HyperXPulsefireDartController.cpp by Santeri Pikarinen (santeri3700),
//! HyperXMicrophoneController.cpp by Matt Silva (thesilvanator),
//! HyperXMicrophoneV2Controller.cpp by Logan Phillips (Eclipse),
//! SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! The Dart and the microphones also know messages that save; those aren't here.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

const SURGE: u16 = 0;
const FPS: u16 = 1;
const RAID: u16 = 2;
const HASTE: u16 = 3;
const DART: u16 = 4;
const FURY: u16 = 5;
const MAT_XL: u16 = 6;
const QUADCAST: u16 = 7;
const QUADCAST_2: u16 = 8;

const KINGSTON: u16 = 0x0951;
const HP: u16 = 0x03F0;

const fn on(vendor: u16, product: u16, place: (Option<i32>, Option<u16>, Option<u16>), kind: u16, name: &'static str) -> Model {
    let (interface, page, usage) = place;
    Model { vendor, product, interface, page, usage, name, kind }
}

const OLD: (Option<i32>, Option<u16>, Option<u16>) = (Some(1), Some(0xFF01), None);
const FIRST: (Option<i32>, Option<u16>, Option<u16>) = (Some(0), None, None);

const MODELS: &[Model] = &[
    on(KINGSTON, 0x16D3, OLD, SURGE, "HyperX Pulsefire Surge"),
    on(HP, 0x0490, OLD, SURGE, "HyperX Pulsefire Surge (HP)"),
    on(KINGSTON, 0x16D7, OLD, FPS, "HyperX Pulsefire FPS Pro"),
    on(KINGSTON, 0x16DE, OLD, FPS, "HyperX Pulsefire Core"),
    on(HP, 0x0D8F, OLD, FPS, "HyperX Pulsefire Core (HP)"),
    on(KINGSTON, 0x16E4, (Some(1), Some(0xFF01), Some(1)), RAID, "HyperX Pulsefire Raid"),
    on(KINGSTON, 0x1727, if cfg!(windows) { (Some(3), Some(0xFF90), None) } else { (None, Some(1), Some(2)) }, HASTE, "HyperX Pulsefire Haste"),
    on(HP, 0x0F8F, if cfg!(windows) { (Some(3), Some(0xFF90), None) } else { (Some(0), Some(1), Some(1)) }, HASTE, "HyperX Pulsefire Haste (HP)"),
    on(KINGSTON, 0x16E1, (Some(2), Some(0xFF00), None), DART, "HyperX Pulsefire Dart (Wireless)"),
    on(HP, 0x068E, (Some(2), Some(0xFF00), None), DART, "HyperX Pulsefire Dart (Wireless, HP)"),
    on(KINGSTON, 0x16E2, (Some(1), Some(0xFF13), None), DART, "HyperX Pulsefire Dart (Wired)"),
    on(HP, 0x088E, (Some(1), Some(0xFF13), None), DART, "HyperX Pulsefire Dart (Wired, HP)"),
    on(KINGSTON, 0x1705, FIRST, FURY, "HyperX Fury Ultra"),
    on(HP, 0x0F8D, (Some(1), Some(0xFF90), Some(0xFF00)), FURY, "HyperX Pulsefire Mat"),
    on(KINGSTON, 0x1741, if cfg!(windows) { (Some(1), Some(0xFF90), Some(0xFF00)) } else { (Some(0), Some(0x0C), Some(1)) }, MAT_XL, "HyperX Pulsefire Mat RGB Mouse Pad XL"),
    on(KINGSTON, 0x171F, FIRST, QUADCAST, "HyperX Quadcast S"),
    on(HP, 0x0F8B, FIRST, QUADCAST, "HyperX Quadcast S"),
    on(HP, 0x068C, FIRST, QUADCAST, "HyperX Quadcast S"),
    on(HP, 0x0294, FIRST, QUADCAST, "HyperX Quadcast S"),
    on(HP, 0x028C, FIRST, QUADCAST, "HyperX Quadcast S"),
    on(HP, 0x048C, FIRST, QUADCAST, "HyperX Quadcast S"),
    on(HP, 0x0D8B, FIRST, QUADCAST, "HyperX Quadcast S"),
    on(HP, 0x098C, FIRST, QUADCAST, "HyperX DuoCast"),
    on(HP, 0x02B5, (Some(1), Some(0xFF13), Some(0xFF00)), QUADCAST_2, "HyperX QuadCast 2 S"),
];

/// The QuadCast 2 S: 12 columns of 9 lights, counted up and down in turns. The first six
/// columns are its front, the others its back.
const MIC: (usize, usize) = (12, 9);
/// The number of the light at the top of each column.
const TOPS: [u8; MIC.0] = [26, 27, 44, 45, 62, 63, 80, 81, 98, 99, 8, 9];

/// How long the QuadCast 2 S may take to say that it heard something.
const HEARD: Duration = Duration::from_secs(2);

struct Small<W> {
    wire: W,
    kind: u16,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    Ok(Box::new(Small { wire, kind: model.kind }))
}

fn row(n: usize) -> Vec<(f32, f32)> {
    (0..n).map(|i| (if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 }, 0.5)).collect()
}

impl<W: Wire + Send> Light for Small<W> {
    fn spots(&self) -> Vec<(f32, f32)> {
        match self.kind {
            // A strip around it, then the logo.
            SURGE => {
                let mut all = row(32);
                all.push((0.5, 1.0));
                all
            }
            // The wheel is at the front, the logo at the back.
            RAID | DART | QUADCAST => vec![(0.5, 0.0), (0.5, 1.0)],
            // The light below the edge, then the strip at the top.
            FURY => {
                let low = (0..15).map(|i| (i as f32 / 14.0, 1.0));
                low.chain((0..5).map(|i| (i as f32 / 4.0, 0.0))).collect()
            }
            MAT_XL => row(2),
            QUADCAST_2 => {
                let mut all = vec![(0.0, 0.0); MIC.0 * MIC.1];
                for (x, top) in TOPS.iter().enumerate() {
                    for y in 0..MIC.1 {
                        let n = if x % 2 == 0 { *top as usize - y } else { *top as usize + y };
                        all[n] = (x as f32 / (MIC.0 - 1) as f32, y as f32 / (MIC.1 - 1) as f32);
                    }
                }
                all
            }
            _ => row(1),
        }
    }

    fn again(&self) -> Duration {
        match self.kind {
            DART => Duration::from_secs(2),
            RAID | QUADCAST_2 => Duration::from_secs(1),
            _ => Duration::from_millis(50),
        }
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut c = colors.to_vec();
        c.resize(self.spots().len(), [0; 3]);
        match self.kind {
            SURGE => {
                let mut m = [0; 264];
                m[..4].copy_from_slice(&[0x07, 0x14, 0, 0xA0]);
                for (i, [r, g, b]) in c[..32].iter().enumerate() {
                    (m[0x08 + i], m[0x28 + i], m[0x48 + i]) = (*r, *g, *b);
                }
                m[0x6C..0x6F].copy_from_slice(&c[32]);
                self.wire.set_feature(&m)
            }
            FPS | RAID => {
                let mut m = [0; 264];
                m[..2].copy_from_slice(&[0x07, 0x0A]);
                m[2..2 + 3 * c.len()].copy_from_slice(c.as_flattened());
                m[8] = 0xA0;
                self.wire.set_feature(&m)?;
                if self.kind == RAID {
                    self.wire.pause(Duration::from_millis(10));
                }
                Ok(())
            }
            HASTE => {
                let [r, g, b] = c[0];
                self.feature(&[0, 0x04, 0xF2, 0, 0, 0, 0, 0, 2])?;
                self.feature(&[0, 0x81, r, g, b, 0, 0, 0, 2])
            }
            DART => {
                for (part, [r, g, b]) in [0x10, 0x00].into_iter().zip(c) {
                    let mut m = [0; 65];
                    // Steady, full brightness.
                    m[..12].copy_from_slice(&[0, 0xD2, part, 0, 8, r, g, b, r, g, b, 100]);
                    self.wire.write(&m)?;
                    self.wire.pause(Duration::from_millis(2));
                }
                Ok(())
            }
            FURY | MAT_XL => {
                c.resize(32, [0; 3]);
                self.feature(&[0, 0x04, 0xF2, 0, 0, 0, 0, 0, 0, 2])?;
                c.chunks(16).try_for_each(|part| self.feature(&block(part)))
            }
            QUADCAST => {
                for m in [&block(&c)[..], &[0, 0x04, 0xF2, 0, 0, 0, 0, 0, 0, 1]] {
                    self.feature(m)?;
                    self.wire.pause(Duration::from_millis(15));
                }
                Ok(())
            }
            _ => {
                self.say(&[0x44, 1, 6])?;
                for (i, part) in c.chunks(20).enumerate() {
                    let mut m = vec![0x44, 2, i as u8, 0];
                    m.extend(part.as_flattened());
                    self.say(&m)?;
                }
                Ok(())
            }
        }
    }
}

/// Colors with an 81 in front of each, behind the number of the report.
fn block(colors: &[Color]) -> Vec<u8> {
    let mut m = vec![0];
    m.extend(colors.iter().flat_map(|[r, g, b]| [0x81, *r, *g, *b]));
    m
}

impl<W: Wire> Small<W> {
    fn feature(&mut self, head: &[u8]) -> Result<(), String> {
        let mut m = [0; 65];
        m[..head.len()].copy_from_slice(head);
        self.wire.set_feature(&m)
    }

    /// Tells the QuadCast 2 S something and waits until it has said that it heard it.
    fn say(&mut self, head: &[u8]) -> Result<(), String> {
        let mut m = [0; 64];
        m[..head.len()].copy_from_slice(head);
        self.wire.write(&m)?;
        // What it says is an echo, and nothing depends on it.
        self.wire.read(HEARD)?.map(|_| ()).ok_or("the microphone doesn't answer".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way as Sent, twin};

    fn start(product: u16) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, m| if m[0] == 0x44 { vec![vec![0; 64]] } else { vec![] });
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]).unwrap())
    }

    /// Shows 1 2 3, 4 5 6 and so on, and gives what was sent, without the zeros at the end.
    fn sent(product: u16, way: Sent, size: usize) -> Vec<Vec<u8>> {
        let (t, mut l) = start(product);
        let colors: Vec<Color> = (0..l.spots().len() as u8).map(|i| [1, 2, 3].map(|c| i.wrapping_mul(3).wrapping_add(c))).collect();
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        assert!(t.log.iter().all(|(w, m)| *w == way && m.len() == size));
        t.log.iter().map(|(_, m)| m[..m.iter().rposition(|b| *b != 0).unwrap() + 1].to_vec()).collect()
    }

    #[test]
    fn mice() {
        let m = &sent(0x16D3, Sent::Feature, 264)[0];
        assert_eq!(m[..11], [7, 0x14, 0, 0xA0, 0, 0, 0, 0, 1, 4, 7]);
        // The last light of the strip, 94 95 96, and the logo.
        assert_eq!((m[0x27], m[0x28], m[0x47], m[0x48], m[0x67]), (94, 2, 95, 3, 96));
        assert_eq!(m[0x68..], [0, 0, 0, 0, 97, 98, 99]);
        assert_eq!(sent(0x16D7, Sent::Feature, 264), [[7, 0x0A, 1, 2, 3, 0, 0, 0, 0xA0]]);
        assert_eq!(sent(0x16E4, Sent::Feature, 264), [[7, 0x0A, 1, 2, 3, 4, 5, 6, 0xA0]]);
        assert_eq!(sent(0x1727, Sent::Feature, 65), [[0, 4, 0xF2, 0, 0, 0, 0, 0, 2], [0, 0x81, 1, 2, 3, 0, 0, 0, 2]]);
        let wheel = [0, 0xD2, 0x10, 0, 8, 1, 2, 3, 1, 2, 3, 100];
        let logo = [0, 0xD2, 0, 0, 8, 4, 5, 6, 4, 5, 6, 100];
        assert_eq!(sent(0x16E1, Sent::Write, 65), [wheel, logo]);
    }

    #[test]
    fn mats() {
        let all = sent(0x1705, Sent::Feature, 65);
        assert_eq!(all[0], [0, 4, 0xF2, 0, 0, 0, 0, 0, 0, 2]);
        assert_eq!(all[1][..9], [0, 0x81, 1, 2, 3, 0x81, 4, 5, 6]);
        assert_eq!(all[2][..5], [0, 0x81, 49, 50, 51]);
        // Lights 21 to 32 aren't there, but the message has them.
        assert_eq!(all[2][13..21], [0x81, 58, 59, 60, 0x81, 0, 0, 0]);
        assert_eq!((all.len(), all[2].len(), all[2][61]), (3, 62, 0x81));
        assert_eq!(start(0x1741).1.spots().len(), 2);
    }

    #[test]
    fn microphones() {
        let all = sent(0x171F, Sent::Feature, 65);
        assert_eq!(all, [vec![0, 0x81, 1, 2, 3, 0x81, 4, 5, 6], vec![0, 4, 0xF2, 0, 0, 0, 0, 0, 0, 1]]);
        let (t, mut l) = start(0x098C);
        l.show(&[]).unwrap();
        assert_eq!(t.lock().unwrap().paused, Duration::from_millis(30));

        let all = sent(0x02B5, Sent::Write, 64);
        assert_eq!(all.len(), 7);
        assert_eq!(all[0], [0x44, 1, 6]);
        assert_eq!(all[1][..7], [0x44, 2, 0, 0, 1, 2, 3]);
        assert_eq!(all[6][..7], [0x44, 2, 5, 0, 45, 46, 47]);
        // 8 of the 108 are left for the last one.
        assert_eq!(all[6].len(), 4 + 8 * 3);
        // Light 26 is at the top left, 0 at the bottom of the last column but one.
        let spots = start(0x02B5).1.spots();
        assert_eq!((spots.len(), spots[26], spots[18], spots[35]), (108, (0.0, 0.0), (0.0, 1.0), (1.0 / 11.0, 1.0)));
        assert_eq!((spots[0], spots[17]), ((10.0 / 11.0, 1.0), (1.0, 1.0)));
        // Silence is an error.
        let (_, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| m.kind == QUADCAST_2).unwrap();
        assert!(open(wire, model, &Seen::default(), &[]).unwrap().show(&[]).is_err());
    }

    #[test]
    fn only_live_colors_and_errors_are_told() {
        for m in MODELS {
            let (t, mut l) = start(m.product);
            l.show(&[[0xFF; 3]; 200]).unwrap();
            for (_, r) in &t.lock().unwrap().log {
                let live: [&[u8]; 7] = [&[0, 4, 0xF2], &[0, 0x81], &[7, 0x14], &[7, 0x0A], &[0, 0xD2], &[0x44, 1, 6], &[0x44, 2]];
                assert!(live.iter().any(|h| r.starts_with(h)), "{}", m.name);
            }
            t.lock().unwrap().gone = true;
            assert!(l.show(&[[1; 3]]).is_err());
        }
    }
}
