//! ASUS Aura mainboards over USB.
//!
//! How they talk is from the OpenRGB project: AsusAuraUSBController.cpp and
//! AsusAuraMainboardController.cpp by Martin Hartl (inlart), SPDX-License-Identifier:
//! GPL-2.0-or-later. Its message 0x3F, which saves the lights in the board, is left out on purpose.

use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::Duration;

const ID: u8 = 0xEC;
const SIZE: usize = 65;
const ANSWER: Duration = Duration::from_millis(500);
/// Lights in one message.
const ROOM: usize = 20;
/// More than this on one header needs another way of counting, and no board says so.
const MOST_ON_HEADER: usize = 240;
/// Until the person says how long their strip is.
const USUAL_ON_HEADER: usize = 60;
const BOARD: u8 = 0x04;
const DIRECT: u8 = 0xFF;

pub struct AsusAura {
    wire: AnyWire,
    zones: Vec<Zone>,
    /// What each part is called in the message with its colors.
    channels: Vec<u8>,
}

impl AsusAura {
    pub fn open(mut wire: AnyWire) -> Result<Self, String> {
        let table = ask(&mut wire, &[0xB0], 0x30)?;
        let (headers, lights) = (table[4 + 0x02] as usize, table[4 + 0x1B] as usize);
        if headers > 8 || lights > 64 || headers + lights == 0 {
            return Err(format!("answers strangely: {headers} headers and {lights} lights"));
        }
        // Which effect channel is which part. Older boards don't tell; they count from the board on.
        let mut found = vec![];
        for channel in 0..16u8 {
            drain(&mut wire)?;
            send(&mut wire, &[0x31, channel])?;
            send(&mut wire, &[0xB1])?;
            match wire.read(ANSWER)? {
                Some(a) if a.len() > 5 && a[1] == 0x31 && a[2] == channel && a[3] != 0 => found.push((channel, a[3], a[5] as usize)),
                _ => break,
            }
        }
        let (mut zones, mut channels) = (vec![], vec![]);
        if lights > 0 {
            zones.push(Zone { name: "Board".into(), count: lights, most: lights, group: 1 });
            channels.push(BOARD);
        }
        for h in 0..headers {
            let most = found.iter().find(|(_, kind, _)| *kind == 0x20 | h as u8).map_or(0, |f| f.2);
            let most = if most == 0 { MOST_ON_HEADER } else { most.min(MOST_ON_HEADER) };
            zones.push(Zone { name: format!("Header {}", h + 1), count: USUAL_ON_HEADER.min(most), most, group: 1 });
            channels.push(h as u8);
        }
        // The plain way of talking first, then every part takes its colors from us.
        send(&mut wire, &[0x52, 0x53, 0x00, 0x01])?;
        let _ = wire.read(Duration::from_millis(100))?;
        wire.pause(Duration::from_millis(50));
        let effects: Vec<u8> = if found.is_empty() { (0..zones.len() as u8).collect() } else { found.iter().map(|f| f.0).collect() };
        for e in effects {
            send(&mut wire, &[0x35, e, 0, 0, DIRECT])?;
        }
        Ok(Self { wire, zones, channels })
    }
}

impl Light for AsusAura {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        for (zone, channel) in self.zones.iter().zip(&self.channels) {
            let all: Vec<Color> = rest.by_ref().take(zone.count).collect();
            let parts = all.chunks(ROOM).count();
            for (n, part) in all.chunks(ROOM).enumerate() {
                // The last part says "now show it".
                let last = if n + 1 == parts { 0x80 } else { 0 };
                let mut m = vec![0x40, channel | last, (n * ROOM) as u8, part.len() as u8];
                m.extend(part.iter().flatten());
                send(&mut self.wire, &m)?;
            }
        }
        Ok(())
    }
}

fn send(wire: &mut AnyWire, what: &[u8]) -> Result<(), String> {
    let mut m = [0; SIZE];
    m[0] = ID;
    m[1..=what.len()].copy_from_slice(what);
    wire.write(&m)
}

/// Old answers would be taken for the new one.
fn drain(wire: &mut AnyWire) -> Result<(), String> {
    for _ in 0..64 {
        if wire.read(Duration::from_millis(5))?.is_none() {
            break;
        }
    }
    Ok(())
}

fn ask(wire: &mut AnyWire, what: &[u8], answer: u8) -> Result<Vec<u8>, String> {
    drain(wire)?;
    send(wire, what)?;
    match wire.read(ANSWER)? {
        Some(a) if a.len() >= 64 && a[1] == answer => Ok(a),
        Some(_) => Err("gives an answer that doesn't fit".into()),
        None => Err("gives no answer".into()),
    }
}
