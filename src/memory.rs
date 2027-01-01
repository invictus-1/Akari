//! The lights of memory sticks with an ENE chip (G.Skill Trident Z, Trident Z5 and others). They hang on
//! the mainboard's SMBus, where each stick also has the chip that says what memory it is (50 to 57) and, on
//! DDR5, its power supply (48 to 4F). A wrong write there can ruin a stick, so everything here goes through
//! `Chip`, which
//!
//! * exists only for an address from 70 to 76 whose chip answered as only an ENE chip does, which is found
//!   out by reading alone,
//! * writes to the registers for colors, for "a program sets the colors" and for "take it over", and to
//!   no other, and
//! * can't save: the value that would (AA to 80A0) is refused.
//!
//! Sticks that still wait together at 77 for an address of their own, as after some cold starts, are told
//! of and left alone.
//!
//! How they talk is from the OpenRGB project: ENESMBusController.cpp, ENESMBusController.h,
//! ENESMBusControllerDetect.cpp and ENESMBusInterface_i2c_smbus.cpp by Adam Honse. GPL 2.0 or later.

use crate::lights::{Color, Light};
use crate::smbus::SharedBus;
use std::ops::RangeInclusive;

/// Where a light chip may be.
const PLACES: RangeInclusive<u8> = 0x70..=0x76;
/// Where all of them are until each has an address of its own.
const TOGETHER: u8 = 0x77;

const NAME: u16 = 0x1000;
const MICRON: u16 = 0x1030;
const TABLE: u16 = 0x1C00;
const OLD_COLORS: u16 = 0x8000;
const DIRECT: u16 = 0x8020;
const APPLY: u16 = 0x80A0;
const COLORS: u16 = 0x8100;
/// More than any known stick has; the newer chips have room for ten colors, the older ones for five.
const MOST: usize = 10;

/// The chips that sit on memory: name, where its colors go, how many it has room for.
const KNOWN: [(&str, u16, usize); 3] = [("DIMM_LED-0102", OLD_COLORS, 5), ("DIMM_LED-0103", OLD_COLORS, 5), ("AUDA0-E6K5-0101", COLORS, MOST)];

fn bus_fault(what: &str) -> impl Fn(i32) -> String {
    let what = what.to_string();
    move |code| format!("{what} failed ({code})")
}

/// One light chip. The only way to write to the bus in this file.
struct Chip {
    bus: SharedBus,
    at: u8,
}

impl Chip {
    /// Reads only: an ENE chip has the numbers 0 to 15 at A0 to AF.
    fn answers(bus: &SharedBus, at: u8) -> bool {
        let mut b = bus.lock().unwrap_or_else(|e| e.into_inner());
        (0..16).all(|i| b.read_byte_data(at, 0xA0 + i) == Ok(i))
    }

    fn at(bus: &SharedBus, at: u8) -> Option<Self> {
        (PLACES.contains(&at) && Self::answers(bus, at)).then(|| Self { bus: bus.clone(), at })
    }

    /// Whether these bytes may be written there.
    fn allowed(register: u16, data: &[u8]) -> bool {
        let end = register as usize + data.len();
        match register {
            DIRECT => matches!(data, [0 | 1]),
            APPLY => data == [1],
            OLD_COLORS..DIRECT => end <= OLD_COLORS as usize + 15,
            COLORS.. => !data.is_empty() && end <= COLORS as usize + 3 * MOST,
            _ => false,
        }
    }

    fn read(&self, register: u16) -> Result<u8, String> {
        let mut b = self.bus.lock().unwrap_or_else(|e| e.into_inner());
        b.write_word_data(self.at, 0x00, register.swap_bytes()).map_err(bus_fault("choosing what to read"))?;
        b.read_byte_data(self.at, 0x81).map_err(bus_fault("reading"))
    }

    /// The chip writes to the register that was chosen last. If choosing fails, nothing may follow: it would
    /// land wherever the last one was.
    fn write(&self, register: u16, data: &[u8]) -> Result<(), String> {
        if !Self::allowed(register, data) {
            return Err(format!("{register:04X} may not be written"));
        }
        let mut b = self.bus.lock().unwrap_or_else(|e| e.into_inner());
        b.write_word_data(self.at, 0x00, register.swap_bytes()).map_err(bus_fault("choosing what to write"))?;
        match data {
            [one] => b.write_byte_data(self.at, 0x01, *one),
            more => b.write_block_data(self.at, 0x03, more),
        }
        .map_err(bus_fault("writing"))
    }

    /// A program sets the colors, or the stick does by itself. Never leaves 80A0 chosen.
    fn direct(&self, on: bool) -> Result<(), String> {
        self.write(DIRECT, &[on as u8])?;
        let done = self.write(APPLY, &[1]);
        let away = self.bus.lock().unwrap_or_else(|e| e.into_inner()).write_word_data(self.at, 0x00, COLORS.swap_bytes());
        done.and(away.map_err(bus_fault("leaving 80A0")))
    }
}

struct Stick {
    chip: Chip,
    colors: u16,
    lights: usize,
    sent: Vec<u8>,
}

/// What was found, for the person and the log.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// Address, chip and number of lights.
    pub sticks: Vec<(u8, String, usize)>,
    /// There are light chips, but they wait for addresses.
    pub together: bool,
    /// Light chips that are left alone, and why.
    pub strange: Vec<(u8, String)>,
}

/// Where light chips answer. Reads only, and only from 70 to 77.
pub fn look(bus: &SharedBus) -> (Vec<u8>, bool) {
    (PLACES.filter(|&at| Chip::answers(bus, at)).collect(), Chip::answers(bus, TOGETHER))
}

/// All the sticks with lights, as one device: each is a row.
pub struct Memory {
    sticks: Vec<Stick>,
}

impl Memory {
    /// Asks each light chip what it is. To be asked it has to be told what about, so this writes to the chip
    /// (never to its settings); `look` doesn't.
    pub fn open(bus: &SharedBus) -> (Self, Found) {
        let (places, together) = look(bus);
        let (mut sticks, mut found) = (vec![], Found { together, ..Found::default() });
        for at in places {
            let Some(chip) = Chip::at(bus, at) else { continue };
            match Self::ask(chip) {
                Ok((s, name)) => {
                    found.sticks.push((at, name, s.lights));
                    sticks.push(s);
                }
                Err(why) => found.strange.push((at, why)),
            }
        }
        (Self { sticks }, found)
    }

    fn ask(chip: Chip) -> Result<(Stick, String), String> {
        let text = |from: u16, n: u16| (0..n).map(|i| chip.read(from + i)).collect::<Result<Vec<u8>, _>>();
        let clean = |b: Vec<u8>| b.into_iter().take_while(|c| c.is_ascii_graphic()).map(char::from).collect::<String>();
        // OpenRGB leaves these alone as well: Micron's own sticks answer alike but aren't.
        if clean(text(MICRON, 6)?) == "Micron" {
            return Err("a Micron chip".into());
        }
        let name = clean(text(NAME, 16)?);
        let &(_, colors, room) = KNOWN.iter().find(|(n, ..)| *n == name).ok_or_else(|| format!("unknown chip \"{name}\""))?;
        let lights = chip.read(TABLE + 2)? as usize;
        if !(1..=room).contains(&lights) {
            return Err(format!("says it has {lights} lights"));
        }
        Ok((Stick { chip, colors, lights, sent: vec![] }, name))
    }
}

impl Light for Memory {
    fn spots(&self) -> Vec<(f32, f32)> {
        let part = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        let all = self.sticks.len();
        self.sticks.iter().enumerate().flat_map(|(r, s)| (0..s.lights).map(move |i| (part(i, s.lights), part(r, all)))).collect()
    }

    /// Nothing is sent twice: the sticks keep what they were told.
    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        let mut fault = Ok(());
        for s in &mut self.sticks {
            // Red, blue, green.
            let bytes: Vec<u8> = rest.by_ref().take(s.lights).flat_map(|[r, g, b]| [r, b, g]).collect();
            if s.sent == bytes {
                continue;
            }
            let first = s.sent.is_empty();
            s.sent.clear();
            let sent = bytes.chunks(3).enumerate().try_for_each(|(i, c)| s.chip.write(s.colors + 3 * i as u16, c)).and_then(|()| if first { s.chip.direct(true) } else { Ok(()) });
            match sent {
                Ok(()) => s.sent = bytes,
                Err(e) => fault = Err(e),
            }
        }
        fault
    }

    /// The sticks' own effect comes back.
    fn release(&mut self) -> Result<(), String> {
        self.sticks.iter_mut().fold(Ok(()), |all, s| {
            s.sent.clear();
            all.and(s.chip.direct(false))
        })
    }
}

#[cfg(test)]
#[path = "memory_test.rs"]
mod tests;
