//! HID++ 2.0, the language of Logitech's devices, for the files `logitech_zones` and
//! `logitech_keys`.
//!
//! Every device is a list of features. Each has a public number (0x8070: lights in zones) and a
//! place in the list that differs from device to device, so the device is asked for it.
//!
//! How they talk is from the OpenRGB project: LogitechHIDPP20Controller.cpp and
//! LogitechProtocolCommon.cpp by Dr_No, TheRogueZeta and others,
//! SPDX-License-Identifier: GPL-2.0-or-later.

use super::{AnyWire, Wire};
use std::time::{Duration, Instant};

/// Goes along with every request, so answers to other programs aren't taken for ours.
const US: u8 = 0x07;
const ERROR: u8 = 0xFF;
const OLD_ERROR: u8 = 0x8F;
const BUSY: u8 = 8;
/// How long the device may take for an answer.
const PATIENCE: Duration = Duration::from_millis(300);
/// Mice and keyboards talk while we listen: so many foreign messages are skipped.
const FOREIGN: usize = 64;

/// Why a request came to nothing.
#[derive(Debug)]
pub enum No {
    /// The device is gone.
    Broken(String),
    /// It said no, or nothing at all.
    Refused(String),
}

impl From<No> for String {
    fn from(no: No) -> String {
        match no {
            No::Broken(e) | No::Refused(e) => e,
        }
    }
}

pub struct HidPp {
    pub wire: AnyWire,
    /// 0xFF for a device on a cable, its number for one behind a receiver.
    device: u8,
}

impl HidPp {
    pub fn new(wire: AnyWire, device: u8) -> Self {
        Self { wire, device }
    }

    /// Asks a feature something and waits for its answer, 16 bytes at most.
    pub fn ask(&mut self, feature: u8, function: u8, what: &[u8]) -> Result<[u8; 16], No> {
        // A busy device is asked again, as often as the longest wait allows.
        for _ in 0..25 {
            let mut m = [0; 20];
            m[..4].copy_from_slice(&[0x11, self.device, feature, function | US]);
            m[4..4 + what.len()].copy_from_slice(what);
            self.wire.write(&m).map_err(No::Broken)?;
            match self.answer(feature, function | US)? {
                Ok(a) => return Ok(a),
                Err(BUSY) => self.wire.pause(Duration::from_millis(10)),
                Err(e) => return Err(No::Refused(format!("the device refuses (error {e})"))),
            }
        }
        Err(No::Refused("the device stays busy".into()))
    }

    /// The answer, or the device's own error number.
    fn answer(&mut self, feature: u8, function: u8) -> Result<Result<[u8; 16], u8>, No> {
        let until = Instant::now() + PATIENCE;
        for _ in 0..FOREIGN {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let Some(m) = self.wire.read(left).map_err(No::Broken)? else { break };
            if m.len() < 7 || !(0x10..=0x12).contains(&m[0]) || m[1] != self.device {
                continue;
            }
            if (m[2], m[3]) == (feature, function) {
                let mut a = [0; 16];
                let n = (m.len() - 4).min(16);
                a[..n].copy_from_slice(&m[4..4 + n]);
                return Ok(Ok(a));
            }
            if matches!(m[2], ERROR | OLD_ERROR) && (m[3], m[4]) == (feature, function) {
                return Ok(Err(m[5]));
            }
        }
        Err(No::Refused("the device doesn't answer".into()))
    }

    /// The place of a feature in this device's list.
    pub fn find(&mut self, feature: u16) -> Result<u8, String> {
        let [hi, lo] = feature.to_be_bytes();
        match self.ask(0, 0, &[hi, lo])?[0] {
            0 | OLD_ERROR | ERROR => Err(format!("the device has no feature {feature:04X}")),
            place => Ok(place),
        }
    }
}

#[cfg(test)]
pub mod made_up {
    //! A made-up Logitech device: answers as one that has these features, in these places.

    use super::super::twin::{Shared, Way, twin};
    use super::*;

    /// `more` answers everything but the question where a feature is.
    pub fn device(features: &'static [(u16, u8)], more: impl Fn(u8, u8, &[u8]) -> Option<[u8; 3]> + Send + 'static) -> (Shared, AnyWire) {
        twin(move |way, m| {
            assert_eq!((way, m.len(), m[0]), (Way::Write, 20, 0x11));
            let mut a = m.to_vec();
            if m[2] == 0 {
                let want = u16::from_be_bytes([m[4], m[5]]);
                a[4..].fill(0);
                a[4] = features.iter().find(|(f, _)| *f == want).map_or(0, |(_, place)| *place);
            } else {
                match more(m[2], m[3] & 0xF0, &m[4..]) {
                    // An error number.
                    Some([e, 0, 0]) => a[2..6].copy_from_slice(&[ERROR, m[2], m[3], e]),
                    Some([_, hi, lo]) => a[6..8].copy_from_slice(&[hi, lo]),
                    None => return vec![],
                }
            }
            // The mouse moved meanwhile, and the receiver had something to say.
            vec![vec![2, 0, 5, 250], vec![0x10, 0x01, 0x41, 4, 0, 0, 0], a]
        })
    }
}
