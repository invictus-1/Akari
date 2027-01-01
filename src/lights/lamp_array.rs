//! Any device that follows the public HID "Lighting and Illumination" standard (usage page 0x59).
//!
//! The device says itself how many lamps it has, where they are and how often it may be told
//! something new, so this needs no list of models. Nothing here is ever saved in the device: when
//! we let go of it, its own lighting comes back.

use super::Wire;
use super::descriptor::{Field, Kind, feature_len, parse};
use std::time::{Duration, Instant};

const fn lighting(usage: u32) -> u32 {
    0x59 << 16 | usage
}
const LAMP_ARRAY: u32 = lighting(0x01);
const ATTRIBUTES: u32 = lighting(0x02);
const LAMP_COUNT: u32 = lighting(0x03);
const WIDTH: u32 = lighting(0x04);
const HEIGHT: u32 = lighting(0x05);
const MIN_INTERVAL: u32 = lighting(0x08);
const ASK_LAMP: u32 = lighting(0x20);
const LAMP_ID: u32 = lighting(0x21);
const LAMP: u32 = lighting(0x22);
const X: u32 = lighting(0x23);
const Y: u32 = lighting(0x24);
/// How many steps red, green, blue and the brightness have.
const LEVELS: [u32; 4] = [lighting(0x28), lighting(0x29), lighting(0x2A), lighting(0x2B)];
const MULTI: u32 = lighting(0x50);
const CHANNELS: [u32; 4] = [lighting(0x51), lighting(0x52), lighting(0x53), lighting(0x54)];
const FLAGS: u32 = lighting(0x55);
const RANGE: u32 = lighting(0x60);
const RANGE_START: u32 = lighting(0x61);
const RANGE_END: u32 = lighting(0x62);
const CONTROL: u32 = lighting(0x70);
const AUTONOMOUS: u32 = lighting(0x71);

/// A device that claims more is broken, or not a light.
const MOST_LAMPS: u32 = 4096;
/// Never wait longer than this because a device says so.
const LONGEST_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq)]
pub struct Lamp {
    /// Where it is on the device, 0 to 1 from the left and from the top.
    pub u: f32,
    pub v: f32,
    levels: [u32; 4],
}

pub struct LampArray<W: Wire> {
    wire: W,
    fields: Vec<Field>,
    pub lamps: Vec<Lamp>,
    /// The device wants at least this long between two pictures.
    pub interval: Duration,
    ours: bool,
    sent: Option<Instant>,
}

/// Whether a device with this descriptor follows the standard.
pub fn is_one(descriptor: &[u8]) -> bool {
    complete(&parse(descriptor))
}

fn complete(fields: &[Field]) -> bool {
    let has = |group, usage| fields.iter().any(|f| f.kind == Kind::Feature && f.app == LAMP_ARRAY && f.group == group && f.usage == usage);
    has(ATTRIBUTES, LAMP_COUNT) && has(ASK_LAMP, LAMP_ID) && has(LAMP, LAMP_ID) && has(MULTI, LAMP_ID) && has(CONTROL, AUTONOMOUS) && CHANNELS[..3].iter().all(|c| has(MULTI, *c))
}

impl<W: Wire> LampArray<W> {
    /// Asks the device about its lamps. Changes nothing on it.
    pub fn open(wire: W, descriptor: &[u8]) -> Result<Self, String> {
        let fields: Vec<Field> = parse(descriptor).into_iter().filter(|f| f.kind == Kind::Feature && f.app == LAMP_ARRAY).collect();
        if !complete(&fields) {
            return Err("doesn't follow the lighting standard".into());
        }
        let mut me = Self { wire, fields, lamps: vec![], interval: Duration::ZERO, ours: false, sent: None };
        let about = me.get(ATTRIBUTES)?;
        let count = me.value(&about, ATTRIBUTES, LAMP_COUNT).unwrap_or(0);
        if !(1..=MOST_LAMPS).contains(&count) {
            return Err(format!("says it has {count} lamps"));
        }
        let size = [WIDTH, HEIGHT].map(|u| me.value(&about, ATTRIBUTES, u).unwrap_or(0).max(1) as f32);
        me.interval = Duration::from_micros(me.value(&about, ATTRIBUTES, MIN_INTERVAL).unwrap_or(0) as u64).min(LONGEST_INTERVAL);
        // The device goes on to the next lamp by itself after each answer. One that doesn't is asked
        // for every lamp.
        me.set(ASK_LAMP, &[(LAMP_ID, &[0])])?;
        for id in 0..count {
            let mut answer = me.get(LAMP)?;
            if me.value(&answer, LAMP, LAMP_ID) != Some(id) {
                me.set(ASK_LAMP, &[(LAMP_ID, &[id])])?;
                answer = me.get(LAMP)?;
                if me.value(&answer, LAMP, LAMP_ID) != Some(id) {
                    return Err(format!("gives no answer about lamp {id}"));
                }
            }
            let at = |usage, size: f32| (me.value(&answer, LAMP, usage).unwrap_or(0) as i32 as f32 / size).clamp(0.0, 1.0);
            let lamp = Lamp { u: at(X, size[0]), v: at(Y, size[1]), levels: LEVELS.map(|l| me.value(&answer, LAMP, l).unwrap_or(0)) };
            me.lamps.push(lamp);
        }
        Ok(me)
    }

    /// Whether the device may be told something new already.
    pub fn ready(&self) -> bool {
        self.sent.is_none_or(|s| s.elapsed() >= self.interval)
    }

    /// Shows one color for each lamp; lamps without one go dark.
    pub fn show(&mut self, colors: &[[u8; 3]]) -> Result<(), String> {
        if !self.ours {
            self.set(CONTROL, &[(AUTONOMOUS, &[0])])?;
            self.ours = true;
        }
        let lamps: Vec<[u32; 4]> = self.lamps.iter().enumerate().map(|(i, l)| l.values(colors.get(i).copied().unwrap_or_default())).collect();
        let ids: Vec<u32> = (0..lamps.len() as u32).collect();
        let room = self.fields.iter().filter(|f| f.group == MULTI && f.usage == LAMP_ID).count();
        let has_range = [RANGE_START, RANGE_END].iter().all(|u| self.fields.iter().any(|f| f.group == RANGE && f.usage == *u));
        if has_range && lamps.windows(2).all(|w| w[0] == w[1]) {
            // One message for all of them.
            let c = lamps[0];
            self.set(RANGE, &[(FLAGS, &[1]), (RANGE_START, &[0]), (RANGE_END, &[ids.len() as u32 - 1]), (CHANNELS[0], &[c[0]]), (CHANNELS[1], &[c[1]]), (CHANNELS[2], &[c[2]]), (CHANNELS[3], &[c[3]])])?;
        } else {
            let last = lamps.len().div_ceil(room) - 1;
            for (n, (ids, lamps)) in ids.chunks(room).zip(lamps.chunks(room)).enumerate() {
                let channel = |i: usize| lamps.iter().map(|l| l[i]).collect::<Vec<u32>>();
                // The flag says "that was the last part": the device then shows all parts at once.
                self.set(
                    MULTI,
                    &[(LAMP_COUNT, &[ids.len() as u32]), (FLAGS, &[(n == last) as u32]), (LAMP_ID, ids), (CHANNELS[0], &channel(0)), (CHANNELS[1], &channel(1)), (CHANNELS[2], &channel(2)), (CHANNELS[3], &channel(3))],
                )?;
            }
        }
        self.sent = Some(Instant::now());
        Ok(())
    }

    /// Gives the device back: its own lighting takes over again.
    pub fn release(&mut self) -> Result<(), String> {
        if std::mem::take(&mut self.ours) {
            self.set(CONTROL, &[(AUTONOMOUS, &[1])])?;
        }
        Ok(())
    }

    fn report(&self, group: u32) -> Result<(u8, usize), String> {
        let id = self.fields.iter().find(|f| f.group == group).ok_or("a message is missing")?.report;
        Ok((id, feature_len(&self.fields, id)))
    }

    fn get(&mut self, group: u32) -> Result<Vec<u8>, String> {
        let (id, len) = self.report(group)?;
        self.wire.get_feature(id, len)
    }

    fn value(&self, report: &[u8], group: u32, usage: u32) -> Option<u32> {
        self.fields.iter().find(|f| f.group == group && f.usage == usage)?.read(report)
    }

    /// Sends a report with these values; a value the device has no place for is left out.
    fn set(&mut self, group: u32, values: &[(u32, &[u32])]) -> Result<(), String> {
        let (id, len) = self.report(group)?;
        let mut report = vec![0; len];
        report[0] = id;
        for (usage, values) in values {
            for (f, v) in self.fields.iter().filter(|f| f.group == group && f.usage == *usage).zip(*values) {
                f.write(&mut report, *v);
            }
        }
        self.wire.set_feature(&report)
    }
}

impl<W: Wire + Send> super::Light for LampArray<W> {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.lamps.iter().map(|l| (l.u, l.v)).collect()
    }
    fn ready(&self) -> bool {
        LampArray::ready(self)
    }
    fn show(&mut self, colors: &[super::Color]) -> Result<(), String> {
        LampArray::show(self, colors)
    }
    fn release(&mut self) -> Result<(), String> {
        LampArray::release(self)
    }
}

impl<W: Wire> Drop for LampArray<W> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

impl Lamp {
    /// A color in this lamp's own steps. Its brightness stays full while it is lit: the effects
    /// have worked the brightness into the color already.
    fn values(&self, c: [u8; 3]) -> [u32; 4] {
        let step = |c: u8, levels: u32| ((c as u64 * levels as u64 + 127) / 255) as u32;
        [step(c[0], self.levels[0]), step(c[1], self.levels[1]), step(c[2], self.levels[2]), if c == [0; 3] { 0 } else { self.levels[3] }]
    }
}

#[cfg(test)]
#[path = "lamp_array_test.rs"]
mod tests;
