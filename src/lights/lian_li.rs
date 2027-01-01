//! Lian Li's hub for SL Infinity fans: lights and fan speed.
//!
//! How its lights are set is from the OpenRGB project: LianLiUniHubSLInfinityController.cpp by Simon
//! McKenna, Will Kennedy, Oliver P and, for the original work, Luca Lovisa, SPDX-License-Identifier:
//! GPL-2.0-or-later. How the fan speed is set is from uni-sync, Copyright (c) 2023 Cameron Halter,
//! MIT License.

use super::{AnyWire, Color, Light, Wire, Zone};
use std::time::{Duration, Instant};

const ID: u8 = 0xE0;
const PORTS: usize = 4;
/// Each port has two rows of lights: the middle of the fans and the band at their side.
const ROWS: usize = PORTS * 2;
/// Lights of one fan in one row.
const ON_FAN: usize = 16;
const MOST_FANS: usize = 6;
const USUAL_FANS: usize = 4;
const PAUSE: Duration = Duration::from_millis(5);
/// The hub needs its time after a message about fans.
const AFTER_MODE: Duration = Duration::from_millis(200);
const AFTER_SPEED: Duration = Duration::from_millis(100);
/// Fans never go slower than this from here, whatever is asked.
const SLOWEST: f32 = 20.0;
/// The same speed is told again now and then, in case the hub has forgotten it. That a port is ours
/// is only said once: nobody knows whether the hub stores it, and its memory wouldn't last for ever.
const REMIND: Duration = Duration::from_secs(30);

pub struct SlInfinity {
    wire: AnyWire,
    zones: Vec<Zone>,
    sent: Vec<Option<Vec<Color>>>,
    /// Counts the pictures: now and then a row is sent although nothing changed.
    shown: u32,
    /// Ports whose fans listen to us, and the speed each was told and when.
    ours: [bool; PORTS],
    speed: [Option<(u8, Instant)>; PORTS],
    /// No message about fans before this.
    fans_at: Option<Instant>,
}

impl SlInfinity {
    pub fn open(wire: AnyWire) -> Result<Self, String> {
        let group = 2 * ON_FAN;
        let zones = (1..=PORTS).map(|p| Zone { name: format!("Port {p}"), count: USUAL_FANS * group, most: MOST_FANS * group, group }).collect();
        Ok(Self { wire, zones, sent: vec![None; ROWS], shown: 0, ours: [false; PORTS], speed: [None; PORTS], fans_at: None })
    }

    fn send<const N: usize>(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = [0; N];
        m[0] = ID;
        m[1..=what.len()].copy_from_slice(what);
        self.wire.write(&m)?;
        self.wire.pause(PAUSE);
        Ok(())
    }
}

impl Light for SlInfinity {
    /// Each port: first the middles of its fans, then their edges, which lie right below.
    fn spots(&self) -> Vec<(f32, f32)> {
        let mut out = vec![];
        for (p, z) in self.zones.iter().enumerate() {
            let n = z.count / 2;
            out.extend((0..2).flat_map(|row| (0..n).map(move |i| (i as f32 / (n - 1) as f32, (2 * p + row) as f32 / (ROWS - 1) as f32))));
        }
        out
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        self.shown = self.shown.wrapping_add(1);
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for row in 0..ROWS {
            let all: Vec<Color> = rest.by_ref().take(self.zones[row / 2].count / 2).map(gentle).collect();
            // The hub is slow, so a row that stays as it is waits for its turn.
            let turn = self.shown as usize % 64 == row;
            if all.is_empty() || (self.sent[row].as_ref() == Some(&all) && !turn) {
                continue;
            }
            self.sent[row] = None;
            self.send::<65>(&[0x10, 0x60, 1 + row as u8 / 2, 4])?;
            let mut m = vec![0x30 + row as u8];
            // Red, blue, green: that is the order the hub wants.
            m.extend(all.iter().flat_map(|[r, g, b]| [*r, *b, *g]));
            self.send::<353>(&m)?;
            // A steady picture at full brightness, slowest speed, left to right.
            self.send::<65>(&[0x10 + row as u8, 0x01, 0x02, 0, 0])?;
            self.sent[row] = Some(all);
        }
        Ok(())
    }

    fn has_fans(&self) -> bool {
        true
    }

    /// One message at a time, so the lights never wait for the fans.
    fn fans(&mut self, percent: f32) -> Result<(), String> {
        let now = Instant::now();
        if self.fans_at.is_some_and(|t| now < t) {
            return Ok(());
        }
        // Nonsense means full speed, never a standing fan.
        let percent = if percent.is_finite() { percent.clamp(SLOWEST, 100.0) } else { 100.0 };
        let want = ((200.0 + 19.0 * percent) as u32 / 21) as u8;
        let Some(port) = (0..PORTS).find(|&p| self.speed[p].is_none_or(|(s, at)| s != want || at.elapsed() >= REMIND)) else { return Ok(()) };
        // If this message fails, the next try comes after the same pause.
        self.fans_at = Some(now + AFTER_MODE);
        if !self.ours[port] {
            self.send::<65>(&[0x10, 0x62, 0x10 << port])?;
            self.ours[port] = true;
            return Ok(());
        }
        self.send::<65>(&[0x20 + port as u8, 0, want])?;
        self.speed[port] = Some((want, now));
        self.fans_at = Some(now + AFTER_SPEED);
        Ok(())
    }

    /// Every port gets its chance, whatever the others said.
    fn fans_to_board(&mut self) -> Result<(), String> {
        let mut all = Ok(());
        for port in 0..PORTS {
            let mut one = Ok(());
            for _ in 0..3 {
                self.wire.pause(AFTER_MODE);
                one = self.send::<65>(&[0x10, 0x62, 0x10 << port | 1 << port]);
                if one.is_ok() {
                    break;
                }
            }
            (self.ours[port], self.speed[port]) = (false, None);
            all = all.and(one);
        }
        all
    }
}

/// The maker's own limit: three channels at full would be too much for these lights.
fn gentle(c: Color) -> Color {
    let sum: u32 = c.iter().map(|v| *v as u32).sum();
    if sum > 460 { c.map(|v| (v as u32 * 460 / sum) as u8) } else { c }
}
