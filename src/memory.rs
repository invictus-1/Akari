//! The lights of G.Skill's Trident Z5 and other memory with the same light chip (ENE, "AUDA0-E6K5-0101").
//! Everything that reaches the bus goes through `gate.rs`, which says what is allowed and why. No part of
//! the app uses this yet; `akari-cli memory` does, when an administrator asks it to.
//!
//! How the chip talks is from the OpenRGB project: ENESMBusController.cpp, ENESMBusController.h,
//! ENESMBusControllerDetect.cpp and ENESMBusInterface_i2c_smbus.cpp by Adam Honse. GPL 2.0 or later. That
//! 802F shows the colors, so that 80A0 isn't needed, is a fact from Hypercolor's description of the protocol.

use crate::gate::{Fault, Gate, LIGHTS, PLACES, Wires};
use crate::lights::{Color, Light};

/// Where light chips answer. Writes nothing.
pub fn look<W: Wires>(gate: &mut Gate<W>) -> Result<Vec<u8>, Fault> {
    let mut found = vec![];
    for at in PLACES {
        if gate.look(at)? {
            found.push(at);
        }
    }
    Ok(found)
}

/// The sticks as one device: each is a row.
pub struct Memory<W: Wires> {
    gate: Gate<W>,
    sticks: Vec<(u8, Option<Vec<u8>>)>,
    /// Some stick may show our colors.
    ours: bool,
}

impl<W: Wires> Memory<W> {
    /// The sticks at `places`. Only if both are there; those that are lit must be the chip we know.
    pub fn open(mut gate: Gate<W>, places: &[u8]) -> Result<Self, String> {
        let found = look(&mut gate).map_err(|e| e.to_string())?;
        if found != PLACES {
            return Err(format!("light chips at {found:02X?}, not at {PLACES:02X?}"));
        }
        for &at in places {
            gate.identify(at).map_err(|e| e.to_string())?;
        }
        Ok(Self { gate, sticks: places.iter().map(|&at| (at, None)).collect(), ours: false })
    }
}

impl<W: Wires> Light for Memory<W> {
    fn spots(&self) -> Vec<(f32, f32)> {
        let last = (self.sticks.len() - 1).max(1) as f32;
        (0..self.sticks.len()).flat_map(|r| (0..LIGHTS).map(move |i| (i as f32 / (LIGHTS - 1) as f32, r as f32 / last))).collect()
    }

    /// Only what changed is sent: the sticks keep what they were told.
    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for (at, sent) in &mut self.sticks {
            // Red, blue, green.
            let bytes: Vec<u8> = rest.by_ref().take(LIGHTS).flat_map(|[r, g, b]| [r, b, g]).collect();
            let old = sent.take();
            if old.as_ref() == Some(&bytes) {
                *sent = old;
                continue;
            }
            for (i, &b) in bytes.iter().enumerate() {
                if old.as_ref().is_none_or(|o| o[i] != b) {
                    self.gate.color(*at, i, b).map_err(|e| e.to_string())?;
                }
            }
            if old.is_none() {
                self.ours = true;
                self.gate.direct(*at, true).map_err(|e| e.to_string())?;
            } else {
                self.gate.show(*at).map_err(|e| e.to_string())?;
            }
            *sent = Some(bytes);
        }
        Ok(())
    }

    /// The sticks' own effect comes back. Each is tried a few times if another program has the bus.
    fn release(&mut self) -> Result<(), String> {
        if !self.ours {
            return Ok(());
        }
        let mut all = Ok(());
        for (at, sent) in &mut self.sticks {
            *sent = None;
            let mut done = Err(Fault::Busy);
            for _ in 0..3 {
                done = self.gate.direct(*at, false);
                if done != Err(Fault::Busy) {
                    break;
                }
            }
            all = all.and(done.map_err(|e| e.to_string()));
        }
        self.ours = all.is_err();
        all
    }
}

/// Also when something panics while our colors show.
impl<W: Wires> Drop for Memory<W> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
#[path = "memory_test.rs"]
mod tests;
