//! The only door to the mainboard's SMBus. The sticks' own data chips hang on it beside their lights, and a
//! wrong write to one of those can ruin a stick. So nothing in Akari can send anything there but this file:
//! a driver only takes a `Pass`, and only `Gate::send` makes one, after `permitted` has looked at it.
//!
//! What is let through, all of it:
//!
//! | to 71 or 73 | what for | when |
//! |---|---|---|
//! | read A0 to AF | does a light chip answer? | always |
//! | word to 00 | choose a register | name and number of lights: a light chip answered here in this run; the others: it is also the one chip we know, with its eight lights |
//! | read 81 | read the chosen register | name and number of lights only |
//! | byte to 01 | set the chosen register | 8100 to 8117 any value but AA; 8020 0 or 1; 802F only 1 |
//!
//! Choosing a register and using it happen under one hold of the lock that all programs share for this bus.
//! Saving for good is AA to the register 80A0. That register can't be chosen here, and AA can't be sent at
//! all, so it can't go astray either. After the first thing that isn't as expected the gate shuts for good.
//!
//! Where each of these comes from is in `Open work/Akari memory, the facts.md`.

use std::ops::Range;

/// The only two places anything may go to. 50 to 57 are the sticks' data chips, 48 to 4F their power supplies.
pub const PLACES: [u8; 2] = [0x71, 0x73];
/// The one chip we know, and how many lights it has.
pub const CHIP: &[u8; 16] = b"AUDA0-E6K5-0101\0";
pub const LIGHTS: usize = 8;

const NAME: Range<u16> = 0x1000..0x1010;
const COUNT: u16 = 0x1C02;
const COLORS: Range<u16> = 0x8100..0x8100 + 3 * LIGHTS as u16;
const DIRECT: u16 = 0x8020;
/// 1 here shows the colors that were sent.
const SHOW: u16 = 0x802F;
/// To the register 80A0 this saves for good.
const SAVE: u8 = 0xAA;

/// One transfer that was looked at. Nobody else can make one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pass {
    at: u8,
    what: What,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    /// Reads one byte with this command.
    Read(u8),
    /// Writes one byte with this command.
    Byte(u8, u8),
    /// Writes two bytes with this command, the low one first.
    Word(u8, u16),
}

impl Pass {
    pub fn at(&self) -> u8 {
        self.at
    }
    pub fn what(&self) -> What {
        self.what
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// Another program had the bus. Nothing was sent.
    Busy,
    /// Nobody answers there.
    Nobody,
    /// Anything else. Nothing more is sent after this.
    Shut(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Fault::Busy => f.write_str("another program is using the bus"),
            Fault::Nobody => f.write_str("nobody answers"),
            Fault::Shut(why) => f.write_str(why),
        }
    }
}

/// How the lock that all programs share was got.
#[derive(Debug, PartialEq)]
pub enum Hold {
    Ours,
    Busy,
    /// Its last owner ended while it had the bus.
    Orphaned,
    /// The bus can't be used: why.
    Broken(String),
}

/// A driver for the bus.
pub trait Wires: Send {
    /// Anything but `Ours` leaves the lock with nobody.
    fn hold(&mut self) -> Hold;
    fn let_go(&mut self);
    /// Only ever called while the lock is held. `Err(None)`: nobody answered. `Err(Some)`: anything else.
    fn send(&mut self, pass: &Pass) -> Result<u8, Option<String>>;
    /// Whether the PC has slept since this was opened.
    fn slept(&mut self) -> bool;
    /// The chips get a moment between two things.
    fn rest(&mut self) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// What is known for sure about one place, in this run.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
enum Sure {
    #[default]
    Nothing,
    /// A light chip of this maker answers.
    Maker,
    /// It is the chip we know.
    Chip,
}

/// The lock, let go on every way out, also when something panics.
struct Held<'a, W: Wires>(&'a mut W);

impl<W: Wires> Drop for Held<'_, W> {
    fn drop(&mut self) {
        self.0.let_go();
    }
}

pub struct Gate<W: Wires> {
    wires: W,
    sure: [Sure; PLACES.len()],
    shut: Option<String>,
}

/// The one place where it is decided. `chosen` is the register chosen just before, under the same hold.
fn permitted(at: u8, what: What, sure: Sure, chosen: Option<u16>) -> bool {
    let readable = |r: u16| NAME.contains(&r) || r == COUNT;
    let writable = |r: u16| COLORS.contains(&r) || r == DIRECT || r == SHOW;
    PLACES.contains(&at)
        && match what {
            What::Read(0xA0..=0xAF) => true,
            What::Read(0x81) => sure >= Sure::Maker && chosen.is_some_and(readable),
            What::Word(0x00, turned) => {
                let r = turned.swap_bytes();
                (readable(r) && sure >= Sure::Maker) || (writable(r) && sure >= Sure::Chip)
            }
            What::Byte(0x01, v) => {
                sure >= Sure::Chip
                    && v != SAVE
                    && match chosen {
                        Some(DIRECT) => v <= 1,
                        Some(SHOW) => v == 1,
                        Some(r) => COLORS.contains(&r),
                        None => false,
                    }
            }
            _ => false,
        }
}

impl<W: Wires> Gate<W> {
    pub fn new(wires: W) -> Self {
        Self { wires, sure: Default::default(), shut: None }
    }

    /// Why nothing goes through any more.
    pub fn shut(&self) -> Option<&str> {
        self.shut.as_deref()
    }

    fn close(&mut self, why: String) -> Fault {
        self.sure = Default::default();
        Fault::Shut(self.shut.get_or_insert(why).clone())
    }

    fn sure(&self, at: u8) -> Sure {
        PLACES.iter().position(|&p| p == at).map_or(Sure::Nothing, |i| self.sure[i])
    }

    fn know(&mut self, at: u8, sure: Sure) {
        if let Some(i) = PLACES.iter().position(|&p| p == at) {
            self.sure[i] = sure;
        }
    }

    /// Sends these one after another under one hold of the lock, and gives back what the last one answered.
    /// All of them are looked at before the first is sent.
    fn send(&mut self, at: u8, all: &[What]) -> Result<u8, Fault> {
        if let Some(why) = &self.shut {
            return Err(Fault::Shut(why.clone()));
        }
        let (mut chosen, sure, mut passes) = (None, self.sure(at), vec![]);
        for &what in all {
            if !permitted(at, what, sure, chosen) {
                return Err(self.close(format!("refused: {what:02X?} to {at:02X}")));
            }
            if let What::Word(0x00, turned) = what {
                chosen = Some(turned.swap_bytes());
            }
            passes.push(Pass { at, what });
        }
        match self.wires.hold() {
            Hold::Ours => {}
            Hold::Busy => return Err(Fault::Busy),
            Hold::Orphaned => return Err(self.close("another program ended while it used the bus".into())),
            Hold::Broken(why) => return Err(self.close(why)),
        }
        let held = Held(&mut self.wires);
        let mut last = Ok(0);
        for p in &passes {
            // Before each: waiting for the lock takes up to two seconds, and after sleep the chip may have
            // forgotten which register was chosen.
            last = if held.0.slept() { Err(Some("the PC has slept since".into())) } else { held.0.send(p) };
            if last.is_err() {
                break;
            }
        }
        drop(held);
        self.wires.rest();
        match last {
            Ok(v) => Ok(v),
            // Only the very first question to a place may stay without an answer.
            Err(None) if sure == Sure::Nothing && all == [What::Read(0xA0)] => Err(Fault::Nobody),
            Err(why) => Err(self.close(why.unwrap_or_else(|| format!("{at:02X} stopped answering")))),
        }
    }

    fn read(&mut self, at: u8, register: u16) -> Result<u8, Fault> {
        self.send(at, &[What::Word(0x00, register.swap_bytes()), What::Read(0x81)])
    }

    fn write(&mut self, at: u8, register: u16, value: u8) -> Result<(), Fault> {
        self.send(at, &[What::Word(0x00, register.swap_bytes()), What::Byte(0x01, value)]).map(drop)
    }

    /// Whether a light chip answers there: it says 0 to 15 at A0 to AF. Nothing is written to
    /// the chip for this.
    pub fn look(&mut self, at: u8) -> Result<bool, Fault> {
        self.know(at, Sure::Nothing);
        for i in 0..16 {
            match self.send(at, &[What::Read(0xA0 + i)]) {
                Ok(v) if v == i => {}
                Ok(_) if i == 0 => return Ok(false),
                Ok(v) => return Err(self.close(format!("{at:02X} answered {v:02X} at {:02X}", 0xA0 + i))),
                Err(Fault::Nobody) => return Ok(false),
                Err(e) => return Err(e),
            }
        }
        self.know(at, Sure::Maker);
        Ok(true)
    }

    /// Whether it is the chip we know. To be asked it must be told what about, so this writes to the chip:
    /// which register is meant, and nothing else.
    pub fn identify(&mut self, at: u8) -> Result<(), Fault> {
        let mut name = [0; 16];
        for (i, b) in name.iter_mut().enumerate() {
            *b = self.read(at, NAME.start + i as u16)?;
        }
        if &name != CHIP {
            let text: String = name.iter().take_while(|c| c.is_ascii_graphic()).map(|&c| c as char).collect();
            return Err(self.close(format!("{at:02X} is another chip: \"{text}\"")));
        }
        let n = self.read(at, COUNT)?;
        if n as usize != LIGHTS {
            return Err(self.close(format!("{at:02X} says it has {n} lights")));
        }
        self.know(at, Sure::Chip);
        Ok(())
    }

    /// One color byte. AA becomes AB, which nobody can see.
    pub fn color(&mut self, at: u8, byte: usize, value: u8) -> Result<(), Fault> {
        let value = if value == SAVE { SAVE + 1 } else { value };
        let register = COLORS.start.checked_add(u16::try_from(byte).unwrap_or(u16::MAX)).unwrap_or(u16::MAX);
        self.write(at, register, value)
    }

    /// A program sets the colors, or the stick shows its own effect. That the second works like this is not
    /// proven: others send 1 to 80A0 for it, the register that also saves, and we don't. If it doesn't, the
    /// colors stay until the PC was off completely.
    pub fn direct(&mut self, at: u8, on: bool) -> Result<(), Fault> {
        self.write(at, DIRECT, on as u8)?;
        self.show(at)
    }

    /// The colors that were sent appear.
    pub fn show(&mut self, at: u8) -> Result<(), Fault> {
        self.write(at, SHOW, 1)
    }
}

#[cfg(test)]
#[path = "gate_test.rs"]
pub(crate) mod tests;
