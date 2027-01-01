//! Razer: keyboards, mice, mats, keypads, laptops, docks, speakers and everything else that takes a
//! "custom frame", row by row.
//!
//! How they talk is from the OpenRGB project: RazerController.cpp, RazerControllerDetect.cpp and
//! RazerDevices.cpp by Adam Honse (CalcProgrammer1), which build on OpenRazer,
//! SPDX-License-Identifier: GPL-2.0-or-later.
//!
//! Every message with a place for it says "don't store". Of the laptops only the lights are
//! touched: their messages for fans and power aren't here.
//!
//! Two lists at the end are made by a program from the C++: the devices, and how each one's lights
//! lie. The holes between the keys come from OpenRGB's own keyboard layouts (ANSI and ISO together).

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;
use Way::*;

pub const FAMILY: Family = Family { models: MODELS, open };

const PAUSE: Duration = Duration::from_millis(1);
/// The number of the report and the 90 bytes of every Razer message.
const SIZE: usize = 91;
/// What follows the head of a message.
const ROOM: usize = 80;
/// "Don't keep this": what would be kept has a 1 here.
const NO_STORE: u8 = 0;

const ALL: u8 = 0x00;
const WHEEL: u8 = 0x01;
const LOGO: u8 = 0x04;
const BACKLIGHT: u8 = 0x05;

const DEATHADDER_ESSENTIAL_V2: u16 = 0x0098;
const TARTARUS_PRO: u16 = 0x0244;
const LEVIATHAN: [u16; 2] = [0x0532, 0x054A];
/// Charging pad, mug holder and Firefly Hyperflux listen only after they were told that a program
/// is in charge now.
const ASK_FIRST: [u16; 3] = [0x0F26, 0x0F07, 0x0068];

/// How a device takes its colors.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Standard,
    Extended,
    /// One row, without a row number.
    Linear,
    /// Each of these parts is set by itself.
    Leds(&'static [u8]),
    /// Like `Standard`, but its keys start at the second row and column.
    Orbweaver,
}

#[derive(Debug, PartialEq)]
struct Look {
    way: Way,
    /// Each device answers only to its own "transaction".
    id: u8,
    /// The part whose brightness counts.
    led: u8,
    columns: usize,
    /// For each row, which columns have a light: the lowest bit is the one on the left.
    rows: &'static [u32],
}

const fn look(way: Way, id: u8, led: u8, columns: usize, rows: &'static [u32]) -> Look {
    Look { way, id, led, columns, rows }
}

const fn any(product: u16, interface: Option<i32>, page: Option<u16>, usage: Option<u16>, look: u16, name: &'static str) -> Model {
    Model { vendor: 0x1532, product, interface, page, usage, name, kind: look }
}

const fn on(product: u16, interface: i32, page: u16, usage: u16, look: u16, name: &'static str) -> Model {
    any(product, Some(interface), Some(page), Some(usage), look, name)
}

struct Razer {
    wire: AnyWire,
    look: &'static Look,
    product: u16,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let look = LOOKS.get(model.kind as usize).ok_or("isn't in the list")?;
    let mut me = Razer { wire, look, product: model.product };
    if ASK_FIRST.contains(&me.product) {
        me.send(0x00, 0x04, 2, &[0x03, 0])?;
    }
    let full = if me.product == DEATHADDER_ESSENTIAL_V2 { 100 } else { 255 };
    match look.way {
        Standard | Linear | Orbweaver => me.send(0x03, 0x03, 3, &[NO_STORE, look.led, full])?,
        Extended => me.send(0x0F, 0x04, 3, &[NO_STORE, look.led, full])?,
        Leds(_) => {}
    }
    Ok(Box::new(me))
}

impl Razer {
    /// `size` is what the message says about its own length, which isn't always true.
    fn send(&mut self, class: u8, command: u8, size: u8, what: &[u8]) -> Result<(), String> {
        let mut m = [0; SIZE];
        m[0] = if LEVIATHAN.contains(&self.product) { 7 } else { 0 };
        m[2] = self.look.id;
        m[6..9].copy_from_slice(&[size, class, command]);
        let n = what.len().min(ROOM);
        m[9..9 + n].copy_from_slice(&what[..n]);
        m[89] = m[3..89].iter().fold(0, |sum, b| sum ^ b);
        self.wire.pause(PAUSE);
        self.wire.set_feature(&m)
    }

    /// One row with every place in it, lights or not.
    fn row(&mut self, row: u8, colors: &[Color]) -> Result<(), String> {
        let last = colors.len() as u8 - 1;
        let (mut head, class, command) = match self.look.way {
            Extended => (vec![0, 0, row, 0, last], 0x0F, 0x03),
            Linear => (vec![0, last], 0x03, 0x0C),
            Orbweaver => {
                // Only its last row reaches one column further.
                let used = if row == 3 { 6 } else { 5 };
                let mut m = vec![0xFF, row + 1, 1, used];
                m.extend(colors[..used as usize].iter().flatten());
                return self.send(0x03, 0x0B, m.len() as u8, &m);
            }
            _ => (vec![0xFF, row, 0, last], 0x03, 0x0B),
        };
        head.extend(colors.iter().flatten());
        let size = if self.look.way == Linear { 0x32 } else { head.len() as u8 };
        self.send(class, command, size, &head)
    }
}

impl Light for Razer {
    fn spots(&self) -> Vec<(f32, f32)> {
        if self.product == TARTARUS_PRO {
            // Four rows of five keys in one long row, and the wheel at the end of the last one.
            return (0..20).map(|i| ((i % 5) as f32 / 5.0, (i / 5) as f32 / 3.0)).chain([(1.0, 1.0)]).collect();
        }
        let part = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        let (rows, columns) = (self.look.rows, self.look.columns);
        let lit = |(y, row): (usize, &u32)| (0..columns).filter(move |x| row >> x & 1 == 1).map(move |x| (part(x, columns), part(y, rows.len()))).collect::<Vec<_>>();
        rows.iter().enumerate().flat_map(lit).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied();
        if let Leds(parts) = self.look.way {
            for part in parts {
                let [r, g, b] = rest.next().unwrap_or_default();
                self.send(0x03, 0x01, 5, &[NO_STORE, *part, r, g, b])?;
            }
            // A steady light, for each part.
            return parts.iter().try_for_each(|part| self.send(0x03, 0x02, 3, &[NO_STORE, *part, 0]));
        }
        for (y, row) in self.look.rows.iter().enumerate() {
            let all: Vec<Color> = (0..self.look.columns).map(|x| if row >> x & 1 == 1 { rest.next().unwrap_or_default() } else { [0; 3] }).collect();
            self.row(y as u8, &all)?;
        }
        // Now show it.
        match self.look.way {
            Extended => self.send(0x0F, 0x02, 0x0C, &[NO_STORE, 0, 0x08]),
            _ => self.send(0x03, 0x0A, 2, &[0x05, NO_STORE]),
        }
    }
}

pub const MODELS: &[Model] = &[
    on(0x0241, 2, 0x01, 2, 0, "Razer Blackwidow 2019"),
    on(0x0203, 2, 0x01, 2, 1, "Razer Blackwidow Chroma"),
    on(0x0209, 2, 0x01, 2, 2, "Razer Blackwidow Chroma Tournament Edition"),
    on(0x0221, 2, 0x01, 2, 1, "Razer Blackwidow Chroma V2"),
    on(0x0228, 2, 0x01, 2, 3, "Razer Blackwidow Elite"),
    on(0x0211, 2, 0x01, 2, 4, "Razer Blackwidow Overwatch"),
    on(0x024E, 3, 0x0C, 1, 5, "Razer Blackwidow V3"),
    on(0x025A, 2, 0x01, 2, 6, "Razer Blackwidow V3 Pro (Wired)"),
    on(0x025C, 3, 0x0C, 1, 6, "Razer Blackwidow V3 Pro (Wireless)"),
    on(0x0A24, 2, 0x01, 2, 7, "Razer Blackwidow V3 TKL"),
    on(0x0258, 3, 0x0C, 1, 8, "Razer Blackwidow V3 Mini (Wired)"),
    on(0x0271, 3, 0x0C, 1, 9, "Razer Blackwidow V3 Mini (Wireless)"),
    on(0x0287, 3, 0x01, 0, 10, "Razer Blackwidow V4"),
    on(0x0287, 3, 0x0C, 1, 10, "Razer Blackwidow V4"),
    on(0x028D, 3, 0x01, 0, 11, "Razer Blackwidow V4 Pro"),
    on(0x028D, 3, 0x0C, 1, 11, "Razer Blackwidow V4 Pro"),
    on(0x02B3, 3, 0x0C, 1, 12, "Razer Blackwidow V4 Pro 75% (Wired)"),
    on(0x02B4, 2, 0x01, 2, 12, "Razer Blackwidow V4 Pro 75% (Wireless)"),
    on(0x02A5, 3, 0x01, 0, 12, "Razer Blackwidow V4 75% (Wired)"),
    on(0x0293, 2, 0x01, 2, 13, "Razer Blackwidow V4 X"),
    on(0x02D7, 3, 0x0C, 1, 14, "Razer Blackwidow V4 TKL (Wired)"),
    on(0x02D5, 2, 0x01, 2, 15, "Razer Blackwidow V4 TKL (Wireless)"),
    on(0x02D4, 3, 0x0C, 1, 14, "Razer Blackwidow V4 Low Profile TKL (Wired)"),
    on(0x02D2, 2, 0x01, 2, 15, "Razer Blackwidow V4 Low Profile TKL (Wireless)"),
    on(0x0216, 2, 0x01, 2, 16, "Razer Blackwidow X Chroma"),
    on(0x021A, 2, 0x01, 2, 2, "Razer Blackwidow X Chroma Tournament Edition"),
    on(0x022A, 2, 0x01, 2, 17, "Razer Cynosa Chroma"),
    on(0x025E, 2, 0x01, 2, 18, "Razer Cynosa Chroma V2"),
    on(0x023F, 2, 0x01, 2, 19, "Razer Cynosa Lite"),
    on(0x0204, 2, 0x01, 2, 20, "Razer Deathstalker Chroma"),
    on(0x0295, 3, 0x0C, 1, 21, "Razer Deathstalker V2"),
    on(0x0298, 3, 0x0C, 1, 22, "Razer Deathstalker V2 Pro TKL (Wired)"),
    on(0x0296, 2, 0x01, 2, 23, "Razer Deathstalker V2 Pro TKL (Wireless)"),
    on(0x0292, 3, 0x0C, 1, 24, "Razer Deathstalker V2 Pro (Wired)"),
    on(0x0290, 2, 0x01, 2, 24, "Razer Deathstalker V2 Pro (Wireless)"),
    on(0x0227, 2, 0x01, 2, 25, "Razer Huntsman"),
    on(0x0226, 2, 0x01, 2, 26, "Razer Huntsman Elite"),
    on(0x0257, 2, 0x01, 2, 27, "Razer Huntsman Mini"),
    on(0x0282, 3, 0x0C, 1, 28, "Razer Huntsman Mini Analog"),
    on(0x0243, 2, 0x01, 2, 7, "Razer Huntsman Tournament Edition"),
    on(0x0266, 3, 0x0C, 1, 26, "Razer Huntsman V2 Analog"),
    on(0x026B, 3, 0x0C, 1, 29, "Razer Huntsman V2 TKL"),
    on(0x026C, 3, 0x0C, 1, 30, "Razer Huntsman V2"),
    on(0x02A6, 3, 0x0C, 1, 31, "Razer Huntsman V3 Pro"),
    on(0x02A7, 3, 0x0C, 1, 32, "Razer Huntsman V3 Pro TKL White"),
    on(0x02E4, 3, 0x0C, 1, 33, "Razer Huntsman V3 HE Magnetic Mini"),
    on(0x021E, 2, 0x01, 2, 25, "Razer Ornata Chroma"),
    on(0x025D, 2, 0x01, 2, 34, "Razer Ornata Chroma V2"),
    on(0x028F, 2, 0x01, 2, 35, "Razer Ornata V3"),
    on(0x02A1, 2, 0x01, 2, 35, "Razer Ornata V3 Rev2"),
    on(0x02A3, 2, 0x01, 2, 36, "Razer Ornata V3 TKL"),
    on(0x0294, 2, 0x01, 2, 37, "Razer Ornata V3 X"),
    on(0x02A2, 2, 0x01, 2, 37, "Razer Ornata V3 X Rev2"),
    on(0x020F, 2, 0x01, 2, 38, "Razer Blade (2016)"),
    on(0x0224, 2, 0x01, 2, 38, "Razer Blade (Late 2016)"),
    on(0x0270, 2, 0x01, 2, 39, "Razer Blade 14 (2021)"),
    on(0x028C, 2, 0x01, 2, 40, "Razer Blade 14 (2022)"),
    on(0x029D, 2, 0x01, 2, 40, "Razer Blade 14 (2023)"),
    on(0x028A, 2, 0x01, 2, 41, "Razer Blade 15 (2022)"),
    on(0x0233, 2, 0x01, 2, 38, "Razer Blade 15 (2018 Advanced)"),
    on(0x023B, 2, 0x01, 2, 38, "Razer Blade 15 (2018 Base)"),
    on(0x0240, 2, 0x01, 2, 38, "Razer Blade 15 (2018 Mercury)"),
    on(0x023A, 2, 0x01, 2, 38, "Razer Blade 15 (2019 Advanced)"),
    on(0x0246, 2, 0x01, 2, 42, "Razer Blade 15 (2019 Base)"),
    on(0x0245, 2, 0x01, 2, 38, "Razer Blade 15 (2019 Mercury)"),
    on(0x024D, 2, 0x01, 2, 38, "Razer Blade 15 (2019 Studio)"),
    on(0x0253, 2, 0x01, 2, 38, "Razer Blade 15 (2020 Advanced)"),
    on(0x0255, 2, 0x01, 2, 43, "Razer Blade 15 (2020 Base)"),
    on(0x0268, 2, 0x01, 2, 38, "Razer Blade 15 (Late 2020)"),
    on(0x026D, 2, 0x01, 2, 38, "Razer Blade 15 (2021 Advanced)"),
    on(0x0276, 2, 0x01, 2, 44, "Razer Blade 15 (Late 2021 Advanced)"),
    on(0x026F, 2, 0x01, 2, 43, "Razer Blade 15 (2021 Base)"),
    on(0x027A, 2, 0x01, 2, 45, "Razer Blade 15 (2021 Base)"),
    on(0x0210, 2, 0x01, 2, 46, "Razer Blade Pro (2016)"),
    on(0x0225, 2, 0x01, 2, 47, "Razer Blade Pro (2017)"),
    on(0x022F, 2, 0x01, 2, 46, "Razer Blade Pro (2017 FullHD)"),
    on(0x0234, 2, 0x01, 2, 38, "Razer Blade Pro (2019)"),
    on(0x024C, 2, 0x01, 2, 38, "Razer Blade Pro (Late 2019)"),
    on(0x0256, 2, 0x01, 2, 38, "Razer Blade Pro 17 (2020)"),
    on(0x0279, 2, 0x01, 2, 48, "Razer Blade Pro 17 (2021)"),
    on(0x0205, 2, 0x01, 2, 49, "Razer Blade Stealth (2016)"),
    on(0x0220, 2, 0x01, 2, 38, "Razer Blade Stealth (Late 2016)"),
    on(0x022D, 2, 0x01, 2, 38, "Razer Blade Stealth (2017)"),
    on(0x0232, 2, 0x01, 2, 38, "Razer Blade Stealth (Late 2017)"),
    on(0x0239, 2, 0x01, 2, 38, "Razer Blade Stealth (2019)"),
    on(0x024A, 2, 0x01, 2, 42, "Razer Blade Stealth (Late 2019)"),
    on(0x0252, 2, 0x01, 2, 42, "Razer Blade Stealth (2020)"),
    on(0x0259, 2, 0x01, 2, 43, "Razer Blade Stealth (Late 2020)"),
    on(0x026A, 2, 0x01, 2, 39, "Razer Book 13 (2020)"),
    on(0x006A, 0, 0x01, 2, 19, "Razer Abyssus Elite D.Va Edition"),
    on(0x006B, 0, 0x01, 2, 19, "Razer Abyssus Essential"),
    on(0x0064, 0, 0x01, 2, 50, "Razer Basilisk"),
    on(0x0065, 0, 0x01, 2, 19, "Razer Basilisk Essential"),
    on(0x0086, 0, 0x01, 2, 51, "Razer Basilisk Ultimate (Wired)"),
    on(0x0088, 0, 0x01, 2, 51, "Razer Basilisk Ultimate (Wireless)"),
    on(0x0085, 0, 0x01, 2, 50, "Razer Basilisk V2"),
    on(0x0099, 3, 0x0C, 1, 52, "Razer Basilisk V3"),
    on(0x00CB, 3, 0x0C, 1, 52, "Razer Basilisk V3 35K"),
    on(0x00AA, 0, 0x01, 2, 53, "Razer Basilisk V3 Pro (Wired)"),
    on(0x00AB, 0, 0x01, 2, 53, "Razer Basilisk V3 Pro (Wireless)"),
    on(0x00CC, 0, 0x01, 2, 53, "Razer Basilisk V3 Pro 35K (Wired)"),
    on(0x00CD, 0, 0x01, 2, 53, "Razer Basilisk V3 Pro 35K (Wireless)"),
    on(0x00D6, 0, 0x01, 2, 54, "Razer Basilisk V3 Pro 35K Phantom Green (Wired)"),
    on(0x00D7, 0, 0x01, 2, 54, "Razer Basilisk V3 Pro 35K Phantom Green (Wireless)"),
    on(0x00B9, 0, 0x01, 2, 55, "Razer Basilisk V3 X HyperSpeed"),
    on(0x00E2, 3, 0x0C, 1, 56, "Razer Basilisk V4 Pro (Wired)"),
    on(0x00E3, 3, 0x0C, 1, 56, "Razer Basilisk V4 Pro (Wireless)"),
    on(0x00A3, 0, 0x01, 2, 37, "Razer Cobra"),
    on(0x00AF, 0, 0x01, 2, 52, "Razer Cobra Pro (Wired)"),
    on(0x00B0, 0, 0x01, 2, 52, "Razer Cobra Pro (Wireless)"),
    on(0x0043, 0, 0x01, 2, 57, "Razer Deathadder Chroma"),
    on(0x005C, 0, 0x01, 2, 58, "Razer Deathadder Elite"),
    on(0x006E, 0, 0x01, 2, 50, "Razer Deathadder Essential"),
    on(0x0098, 0, 0x01, 2, 59, "Razer Deathadder Essential V2"),
    on(0x0071, 0, 0x01, 2, 50, "Razer Deathadder Essential White Edition"),
    on(0x0084, 0, 0x01, 2, 59, "Razer Deathadder V2"),
    on(0x008C, 0, 0x01, 2, 55, "Razer Deathadder V2 Mini"),
    on(0x007C, 0, 0x01, 2, 19, "Razer Deathadder V2 Pro (Wired)"),
    on(0x007D, 0, 0x01, 2, 19, "Razer Deathadder V2 Pro (Wireless)"),
    on(0x004C, 0, 0x01, 2, 60, "Razer Diamondback"),
    on(0x0059, 0, 0x01, 2, 61, "Razer Lancehead 2017 (Wired)"),
    on(0x005A, 0, 0x01, 2, 61, "Razer Lancehead 2017 (Wireless)"),
    on(0x0070, 0, 0x01, 2, 61, "Razer Lancehead 2019 (Wired)"),
    on(0x006F, 0, 0x01, 2, 61, "Razer Lancehead 2019 (Wireless)"),
    on(0x0060, 0, 0x01, 2, 61, "Razer Lancehead Tournament Edition"),
    on(0x0024, 0, 0x01, 2, 62, "Razer Mamba 2012 (Wired)"),
    on(0x0025, 0, 0x01, 2, 62, "Razer Mamba 2012 (Wireless)"),
    on(0x0044, 0, 0x01, 2, 63, "Razer Mamba 2015 (Wired)"),
    on(0x0045, 0, 0x01, 2, 63, "Razer Mamba 2015 (Wireless)"),
    on(0x0073, 0, 0x01, 2, 50, "Razer Mamba 2018 (Wired)"),
    on(0x0072, 0, 0x01, 2, 50, "Razer Mamba 2018 (Wireless)"),
    on(0x006C, 0, 0x01, 2, 64, "Razer Mamba Elite"),
    on(0x0069, 0, 0x01, 2, 58, "Razer Mamba Hyperflux (Wired)"),
    on(0x0046, 0, 0x01, 2, 65, "Razer Mamba Tournament Edition"),
    on(0x0053, 0, 0x01, 2, 66, "Razer Naga Chroma"),
    on(0x0093, 0, 0x01, 2, 67, "Razer Naga Classic"),
    on(0x003E, 0, 0x01, 2, 68, "Razer Naga Epic Chroma"),
    on(0x008D, 0, 0x01, 2, 67, "Razer Naga Left Handed"),
    on(0x0050, 0, 0x01, 2, 69, "Razer Naga Hex V2"),
    on(0x0067, 0, 0x01, 2, 70, "Razer Naga Trinity"),
    on(0x008F, 0, 0x01, 2, 71, "Razer Naga Pro (Wired)"),
    on(0x0090, 0, 0x01, 2, 71, "Razer Naga Pro (Wireless)"),
    on(0x00A7, 0, 0x01, 2, 59, "Razer Naga Pro V2 (Wired)"),
    on(0x00A8, 0, 0x01, 2, 59, "Razer Naga Pro V2 (Wireless)"),
    any(0x00E7, None, Some(0x01), Some(3), 67, "Razer Naga Pro V3 (Wired)"),
    any(0x00E8, None, Some(0x01), Some(3), 67, "Razer Naga Pro V3 (Wireless)"),
    on(0x0078, 0, 0x01, 2, 72, "Razer Viper"),
    on(0x0091, 0, 0x01, 2, 37, "Razer Viper 8kHz"),
    on(0x008A, 0, 0x01, 2, 72, "Razer Viper Mini"),
    on(0x007A, 0, 0x01, 2, 19, "Razer Viper Ultimate (Wired)"),
    on(0x007B, 0, 0x01, 2, 19, "Razer Viper Ultimate (Wireless)"),
    on(0x0207, 2, 0x01, 2, 73, "Razer Orbweaver Chroma"),
    on(0x0208, 2, 0x01, 2, 74, "Razer Tartarus Chroma"),
    on(0x0244, 2, 0x01, 2, 75, "Razer Tartarus Pro"),
    on(0x022B, 2, 0x01, 2, 76, "Razer Tartarus V2"),
    on(0x0F19, 1, 0x01, 3, 77, "Razer Kraken Kitty Edition"),
    on(0x0F21, 1, 0x01, 3, 78, "Razer Kraken Kitty Black Edition"),
    any(0x0F03, Some(0), None, None, 79, "Razer Tiamat 7.1 V2"),
    on(0x0C00, 0, 0x01, 2, 63, "Razer Firefly"),
    on(0x0C04, 0, 0x01, 2, 80, "Razer Firefly V2"),
    on(0x0C08, 0, 0x01, 2, 81, "Razer Firefly V2 Pro"),
    on(0x0068, 0, 0x01, 2, 82, "Razer Firefly Hyperflux"),
    on(0x0C01, 0, 0x01, 2, 83, "Razer Goliathus"),
    on(0x0C06, 0, 0x01, 2, 55, "Razer Goliathus Chroma 3XL"),
    on(0x0C02, 0, 0x01, 2, 83, "Razer Goliathus Extended"),
    on(0x0C05, 0, 0x01, 2, 80, "Razer Strider Chroma"),
    on(0x0F08, 0, 0x01, 2, 84, "Razer Base Station Chroma"),
    on(0x0F20, 0, 0x01, 2, 85, "Razer Base Station V2 Chroma"),
    on(0x0F26, 0, 0x0C, 1, 86, "Razer Charging Pad Chroma"),
    on(0x0F09, 2, 0x01, 2, 87, "Razer Chroma HDK"),
    on(0x0F07, 0, 0x01, 2, 63, "Razer Chroma Mug Holder"),
    on(0x0F0E, 2, 0x01, 2, 88, "Razer Chroma PC Case Lighting Kit"),
    on(0x0215, 0, 0xFF00, 1, 89, "Razer Core"),
    on(0x0F1A, 2, 0x01, 2, 90, "Razer Core X"),
    on(0x0F0D, 0, 0x01, 2, 91, "Razer Laptop Stand Chroma"),
    on(0x0F2B, 0, 0x01, 2, 91, "Razer Laptop Stand Chroma V2"),
    on(0x0532, 2, 0x0C, 1, 92, "Razer Leviathan V2"),
    on(0x054A, 0, 0x0C, 1, 51, "Razer Leviathan V2 X"),
    on(0x0F1D, 0, 0x01, 2, 85, "Razer Mouse Bungee V3 Chroma"),
    on(0x007E, 0, 0x01, 2, 19, "Razer Mouse Dock Chroma"),
    on(0x00A4, 0, 0x01, 2, 93, "Razer Mouse Dock Pro"),
    on(0x00F1, 3, 0x0C, 1, 94, "Razer Mouse Dock V2 Pro"),
    on(0x0F13, 2, 0x01, 2, 95, "Lian Li O11 Dynamic - Razer Edition"),
    on(0x0F28, 0, 0x0C, 1, 96, "Razer Raptor 27 (165 Hz)"),
    any(0x0F1B, None, Some(0x0C), Some(1), 97, "Razer Seiren Emote"),
    any(0x0F21, None, Some(0x0C), Some(1), 78, "Razer Thunderbolt 4 Dock Chroma"),
    any(0x0F52, None, Some(0x0C), Some(1), 78, "Razer Thunderbolt 5 Dock Chroma"),
    on(0x0517, 1, 0x01, 3, 98, "Razer Nommo Chroma"),
    on(0x0518, 1, 0x01, 3, 99, "Razer Nommo Pro"),
];

const LOOKS: &[Look] = &[
    look(Extended, 0x1f, BACKLIGHT, 22, &[0x3fffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bfc4e]),
    look(Standard, 0x3f, BACKLIGHT, 22, &[0x13fffa, 0x3fffff, 0x3fffff, 0x1c7fff, 0x3d5fff, 0x1bf88f]),
    look(Standard, 0x3f, BACKLIGHT, 22, &[0x13fffa, 0x3fffe, 0x3fffe, 0x7ffe, 0x15ffe, 0x3f88e]),
    look(Extended, 0x1f, BACKLIGHT, 22, &[0x3ffffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bfc4e]),
    look(Standard, 0x3f, BACKLIGHT, 22, &[0x3fffff, 0x3fffff, 0x3fffff, 0x3fffff, 0x3fffff, 0x3fffff]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x3fffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bfc4e]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x3dfffd, 0x1fffff, 0x1fffff, 0xe7fff, 0x1eafff, 0xdfc47]),
    look(Extended, 0x3f, BACKLIGHT, 18, &[0x3fffa, 0x3fffe, 0x3fffe, 0x7ffe, 0x15ffe, 0x3f88e]),
    look(Extended, 0x1f, BACKLIGHT, 16, &[0xdfff, 0xbfff, 0xbfff, 0xefff, 0x3cc7]),
    look(Extended, 0x9f, BACKLIGHT, 16, &[0xdfff, 0xbfff, 0xbfff, 0xefff, 0x3cc7]),
    look(Extended, 0x1f, BACKLIGHT, 23, &[0x7ffff6, 0x7ffffe, 0x7ffffe, 0x38fffe, 0x7abffe, 0x37f11e, 0x3ffff, 0x0]),
    look(Extended, 0x1f, BACKLIGHT, 23, &[0x7ffff6, 0x7ffffe, 0x7ffffe, 0x38fffe, 0x7abffe, 0x37f11e, 0x3ffff, 0xfffff]),
    look(Extended, 0x1f, BACKLIGHT, 18, &[0x3ffff, 0x3bfff, 0x37fff, 0x37fff, 0x3dfff, 0x3f9ef]),
    look(Extended, 0x1f, BACKLIGHT, 22, &[0x3fffb, 0x3fffff, 0x3fffff, 0x1c7fff, 0x3d5fff, 0x1bf88f]),
    look(Extended, 0x1f, BACKLIGHT, 18, &[0x3fbfd, 0x3bfff, 0x3bfff, 0x3fff, 0x12fff, 0x3f887]),
    look(Extended, 0x9f, BACKLIGHT, 18, &[0x3fbfd, 0x3bfff, 0x3bfff, 0x3fff, 0x12fff, 0x3f887]),
    look(Standard, 0x3f, BACKLIGHT, 22, &[0x13fffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bf88e]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x13fffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bf88e]),
    look(Extended, 0x1f, BACKLIGHT, 22, &[0x3ffffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3fdffe, 0x1bf88e]),
    look(Extended, 0x3f, BACKLIGHT, 1, &[0x1]),
    look(Linear, 0x3f, BACKLIGHT, 12, &[0xfff]),
    look(Extended, 0x1f, BACKLIGHT, 22, &[0x1fffd, 0x3fdfff, 0x1fffff, 0xe3fff, 0x1eafff, 0xdfc47]),
    look(Extended, 0x1f, ALL, 17, &[0x3ffd, 0x1ffff, 0x1ffff, 0x3fff, 0xafff, 0x1fc47]),
    look(Extended, 0x9f, ALL, 17, &[0x3ffd, 0x1ffff, 0x1ffff, 0x3fff, 0xafff, 0x1fc47]),
    look(Extended, 0x9f, ALL, 22, &[0x1fffd, 0x1fffff, 0x1fffff, 0xe3fff, 0x1eafff, 0xdfc47]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x3fffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bf88e]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x3ffffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bf88e, 0x3fffff, 0x3fffff, 0x3fffff]),
    look(Extended, 0x3f, BACKLIGHT, 15, &[0x7ffe, 0x7ffe, 0x7ffe, 0x5ffe, 0x788e]),
    look(Extended, 0x1f, BACKLIGHT, 15, &[0x7ffe, 0x7ffe, 0x7ffe, 0x5ffe, 0x788e]),
    look(Extended, 0x3f, BACKLIGHT, 17, &[0x1fffd, 0x1ffff, 0x1ffff, 0x3fff, 0xafff, 0x1fc47]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x1ffffd, 0x1fffff, 0x1fffff, 0xe3fff, 0x1eafff, 0xdfc47]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x17fffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0xdf88e]),
    look(Extended, 0x3f, BACKLIGHT, 19, &[0x5fffa, 0x3fffe, 0x3fffe, 0x7ffe, 0x15ffe, 0x3f88e]),
    look(Extended, 0x3f, BACKLIGHT, 22, &[0x3fffff, 0x3fffff, 0x3fffff, 0x3fffff, 0x3fffff, 0x3fffff]),
    look(Extended, 0x1f, BACKLIGHT, 22, &[0x3ffffa, 0x3ffffe, 0x3ffffe, 0x1c7ffe, 0x3d5ffe, 0x1bf88e]),
    look(Extended, 0x1f, BACKLIGHT, 10, &[0x3ff]),
    look(Extended, 0x1f, BACKLIGHT, 8, &[0xff]),
    look(Extended, 0x1f, BACKLIGHT, 1, &[0x1]),
    look(Standard, 0x3f, BACKLIGHT, 16, &[0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff]),
    look(Standard, 0x3f, BACKLIGHT, 16, &[0xfffe, 0xbffe, 0xbffe, 0xbffe, 0x9ffe, 0xfa2e]),
    look(Standard, 0x1f, ALL, 16, &[0xfffe, 0xbffe, 0xbffe, 0xbffe, 0x9ffe, 0xfaae]),
    look(Standard, 0x1f, ALL, 16, &[0xfffa, 0xbffe, 0xbffe, 0x9ffe, 0xdffe, 0xfe2e]),
    look(Standard, 0x3f, BACKLIGHT, 1, &[0x1]),
    look(Standard, 0x3f, BACKLIGHT, 16, &[0xffff]),
    look(Standard, 0x3f, BACKLIGHT, 16, &[0xfffa, 0xbffe, 0x7ffe, 0x7ffe, 0xdffe, 0xff2e]),
    look(Standard, 0x1f, BACKLIGHT, 16, &[0xffff]),
    look(Standard, 0x3f, BACKLIGHT, 25, &[0x1ffffff, 0x1ffffff, 0x1ffffff, 0x1ffffff, 0x1ffffff, 0x1ffffff]),
    look(Standard, 0x3f, BACKLIGHT, 25, &[0x1bafffc, 0x1f8fffc, 0x10afff4, 0x10cfff2, 0x10c7ff3, 0x1f9f4ad]),
    look(Standard, 0x3f, BACKLIGHT, 16, &[0xfffe, 0xbffe, 0xbffe, 0xbffe, 0x9ffe, 0xfe2e]),
    look(Standard, 0x3f, BACKLIGHT, 16, &[0xfffe, 0xfffe, 0xfffd, 0xfffd, 0x7fff, 0xff6f]),
    look(Extended, 0x3f, BACKLIGHT, 2, &[0x3]),
    look(Extended, 0x1f, ALL, 14, &[0x3fff]),
    look(Extended, 0x1f, ALL, 11, &[0x7ff]),
    look(Extended, 0x1f, ALL, 13, &[0x1fff]),
    look(Extended, 0x1f, ALL, 13, &[0xfff]),
    look(Extended, 0x1f, ALL, 1, &[0x1]),
    look(Extended, 0x1f, ALL, 13, &[0x7f]),
    look(Leds(&[WHEEL, LOGO]), 0x1f, BACKLIGHT, 2, &[0x3]),
    look(Extended, 0x3f, ALL, 2, &[0x3]),
    look(Extended, 0x1f, ALL, 2, &[0x3]),
    look(Linear, 0x3f, BACKLIGHT, 21, &[0x1fffff]),
    look(Extended, 0x3f, BACKLIGHT, 16, &[0xffff]),
    look(Leds(&[WHEEL]), 0x3f, BACKLIGHT, 1, &[0x1]),
    look(Linear, 0x3f, BACKLIGHT, 15, &[0x7fff]),
    look(Extended, 0x1f, ALL, 20, &[0xfffff]),
    look(Linear, 0x3f, BACKLIGHT, 16, &[0xffff]),
    look(Linear, 0x3f, BACKLIGHT, 3, &[0x7]),
    look(Extended, 0x1f, ALL, 3, &[0x7]),
    look(Leds(&[WHEEL, BACKLIGHT]), 0x1f, BACKLIGHT, 2, &[0x3]),
    look(Standard, 0x3f, BACKLIGHT, 3, &[0x7]),
    look(Extended, 0x3f, BACKLIGHT, 3, &[0x7]),
    look(Extended, 0x1f, BACKLIGHT, 3, &[0x7]),
    look(Extended, 0x3f, LOGO, 1, &[0x1]),
    look(Orbweaver, 0x3f, BACKLIGHT, 6, &[0x1f, 0x1f, 0x1f, 0x3d]),
    look(Leds(&[BACKLIGHT]), 0x1f, BACKLIGHT, 1, &[0x1]),
    look(Extended, 0x1f, ALL, 21, &[0x1fffff]),
    look(Extended, 0x1f, ALL, 6, &[0x1f, 0x1f, 0x1f, 0x3f]),
    look(Extended, 0x1f, BACKLIGHT, 4, &[0xf]),
    look(Extended, 0x3f, BACKLIGHT, 12, &[0xfff]),
    look(Extended, 0x3f, BACKLIGHT, 17, &[0x1ffff]),
    look(Extended, 0x3f, ALL, 19, &[0x7ffff]),
    look(Extended, 0x1f, ALL, 17, &[0x1ffff]),
    look(Extended, 0x3f, ALL, 14, &[0x3fff]),
    look(Extended, 0x3f, ALL, 1, &[0x1]),
    look(Extended, 0x3f, ALL, 15, &[0x7fff]),
    look(Extended, 0x1f, ALL, 8, &[0xff]),
    look(Extended, 0x1f, ALL, 10, &[0x3ff]),
    look(Extended, 0x3f, ALL, 16, &[0xffff, 0xffff, 0xffff, 0xffff]),
    look(Extended, 0x3f, BACKLIGHT, 16, &[0xffff, 0xffff]),
    look(Standard, 0x3f, BACKLIGHT, 9, &[0x1ff]),
    look(Extended, 0x3f, ALL, 16, &[0xffff]),
    look(Extended, 0x1f, ALL, 15, &[0x7fff]),
    look(Extended, 0x1f, ALL, 9, &[0x1ff, 0x1ff]),
    look(Extended, 0xff, ALL, 9, &[0x1ff]),
    look(Extended, 0xff, ALL, 8, &[0xff]),
    look(Extended, 0x1f, ALL, 16, &[0xffff, 0xffff, 0xffff, 0xffff]),
    look(Extended, 0x1f, ALL, 12, &[0xfff]),
    look(Extended, 0x3f, BACKLIGHT, 16, &[0xffff, 0xffff, 0xffff, 0xffff]),
    look(Extended, 0x3f, BACKLIGHT, 24, &[0xffffff, 0xffffff]),
    look(Extended, 0x3f, BACKLIGHT, 8, &[0xff, 0xff]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way as Sent, twin};

    fn start(product: u16) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, model, &Seen::default(), &[]).unwrap())
    }

    /// The message with nothing behind what is given.
    fn full(m: &[u8]) -> Vec<u8> {
        let mut m = m.to_vec();
        m.resize(SIZE, 0);
        m
    }

    #[test]
    fn the_list_is_complete() {
        assert_eq!(MODELS.len(), 189);
        assert!(MODELS.iter().all(|m| (m.kind as usize) < LOOKS.len()));
        for l in LOOKS {
            assert!(l.rows.iter().all(|r| r >> l.columns == 0), "{l:?}");
            let head = if l.way == Linear { 2 } else { 5 };
            assert!(head + 3 * l.columns <= ROOM, "{l:?}");
        }
        for (product, lights) in [(0x0221, 112), (0x0226, 110 + 66), (0x0287, 116 + 18), (0x028D, 116 + 18 + 20), (0x0C00, 15), (0x0099, 11), (0x0244, 21), (0x022B, 21)] {
            assert_eq!(start(product).1.spots().len(), lights, "{product:04X}");
        }
    }

    #[test]
    fn a_keyboard_of_the_newer_kind() {
        // Huntsman Mini: 5 rows of 15, answers to 3F.
        let (t, mut k) = start(0x0257);
        let n = k.spots().len();
        assert_eq!(n, 14 + 14 + 14 + 13 + 8);
        let mut colors = vec![[0; 3]; n];
        (colors[0], colors[13], colors[14], colors[n - 1]) = ([1, 2, 4], [8, 16, 32], [0x40, 0, 0], [0, 0, 0x80]);
        k.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Sent::Feature);
        assert_eq!(sent.len(), 1 + 5 + 1);
        // Full brightness, not stored: 03^0F^04^05^FF.
        let mut want = full(&[0, 0, 0x3F, 0, 0, 0, 3, 0x0F, 0x04, 0, 5, 255]);
        want[89] = 0xF2;
        assert_eq!(sent[0], want);
        // First row: column 0 has no key. 5 + 45 bytes, columns 0 to 14.
        let mut want = full(&[0, 0, 0x3F, 0, 0, 0, 50, 0x0F, 0x03, 0, 0, 0, 0, 14, 0, 0, 0, 1, 2, 4]);
        want[14 + 14 * 3..14 + 15 * 3].copy_from_slice(&[8, 16, 32]);
        // 32^0F^03^0E = 30, 01^02^04 = 07, 08^10^20 = 38.
        want[89] = 0x30 ^ 0x07 ^ 0x38;
        assert_eq!(sent[1], want);
        assert_eq!(sent[2][9..20], [0, 0, 1, 0, 14, 0, 0, 0, 0x40, 0, 0]);
        // The last key of the last row is in column 14: 788E.
        assert_eq!(sent[5][9 + 5 + 14 * 3..9 + 5 + 15 * 3], [0, 0, 0x80]);
        // Show it: 0C^0F^02^08.
        let mut want = full(&[0, 0, 0x3F, 0, 0, 0, 0x0C, 0x0F, 0x02, 0, 0, 8]);
        want[89] = 0x09;
        assert_eq!(sent[6], want);
        assert_eq!(t.paused, 7 * PAUSE);
    }

    #[test]
    fn a_keyboard_of_the_older_kind() {
        // BlackWidow Chroma: the first row has no light in column 0.
        let (t, mut k) = start(0x0203);
        k.show(&[[1, 2, 4]]).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Sent::Feature);
        assert_eq!(sent.len(), 1 + 6 + 1);
        let mut want = full(&[0, 0, 0x3F, 0, 0, 0, 3, 3, 3, 0, 5, 255]);
        want[89] = 3 ^ 5 ^ 255;
        assert_eq!(sent[0], want);
        let mut want = full(&[0, 0, 0x3F, 0, 0, 0, 70, 3, 0x0B, 0xFF, 0, 0, 21, 0, 0, 0, 1, 2, 4]);
        want[89] = 70 ^ 3 ^ 0x0B ^ 0xFF ^ 21 ^ 7;
        assert_eq!(sent[1], want);
        let mut want = full(&[0, 0, 0x3F, 0, 0, 0, 2, 3, 0x0A, 5, 0]);
        want[89] = 2 ^ 3 ^ 0x0A ^ 5;
        assert_eq!(sent[7], want);
    }

    #[test]
    fn the_ones_with_their_own_ways() {
        // Firefly: one row without a number, and always the same size.
        let (t, mut l) = start(0x0C00);
        l.show(&[[9; 3]; 15]).unwrap();
        let sent = t.lock().unwrap().sent(Sent::Feature)[1].to_vec();
        assert_eq!(sent[6..14], [0x32, 3, 0x0C, 0, 14, 9, 9, 9]);
        assert_eq!(sent[11 + 45], 0);
        // DeathAdder Chroma: wheel, logo, then both steady. No brightness.
        let (t, mut l) = start(0x0043);
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        let sent: Vec<Vec<u8>> = t.lock().unwrap().sent(Sent::Feature).iter().map(|m| m[6..14].to_vec()).collect();
        assert_eq!(sent, [[5, 3, 1, 0, 1, 1, 2, 3], [5, 3, 1, 0, 4, 4, 5, 6], [3, 3, 2, 0, 1, 0, 0, 0], [3, 3, 2, 0, 4, 0, 0, 0]]);
        // Orbweaver: rows 1 to 4 from column 1, with a gap in the last one.
        let (t, mut l) = start(0x0207);
        let colors: Vec<Color> = (1..=20).map(|i| [i; 3]).collect();
        assert_eq!(l.spots().len(), 20);
        l.show(&colors).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Sent::Feature);
        assert_eq!(sent[1][6..16], [19, 3, 0x0B, 0xFF, 1, 1, 5, 1, 1, 1]);
        assert_eq!(sent[4][6..22], [22, 3, 0x0B, 0xFF, 4, 1, 6, 16, 16, 16, 0, 0, 0, 17, 17, 17]);
        assert_eq!(sent[4][28..32], [20, 20, 20, 0]);
        // Leviathan has its own report, the mug holder has to be told first, one mouse counts to 100.
        assert_eq!(start(0x0532).0.lock().unwrap().log[0].1[0], 7);
        let mug = start(0x0F07).0;
        assert_eq!(mug.lock().unwrap().log[0].1[6..11], [2, 0, 4, 3, 0]);
        assert_eq!(start(0x0098).0.lock().unwrap().log[0].1[11], 100);
    }

    #[test]
    fn nothing_is_ever_stored() {
        for m in MODELS {
            let (t, mut l) = start(m.product);
            l.show(&vec![[0xFF; 3]; l.spots().len()]).unwrap();
            l.release().unwrap();
            for (way, r) in &t.lock().unwrap().log {
                assert_eq!((*way, r.len()), (Sent::Feature, SIZE));
                let free = match (r[7], r[8]) {
                    (0x00, 0x04) => ASK_FIRST.contains(&m.product),
                    (0x03, 0x01..=0x03) | (0x0F, 0x02..=0x04) => r[9] == 0,
                    (0x03, 0x0A) => r[9..11] == [5, 0],
                    (0x03, 0x0B) => r[9] == 0xFF,
                    (0x03, 0x0C) => r[9] == 0,
                    _ => false,
                };
                assert!(free, "{}: {:02X?}", m.name, &r[..12]);
            }
        }
    }

    #[test]
    fn a_pulled_plug_is_an_error() {
        for product in [0x0221, 0x0043, 0x0C00, 0x0207] {
            let (t, mut l) = start(product);
            t.lock().unwrap().gone = true;
            assert!(l.show(&[[1; 3]; 8]).is_err());
        }
        let (t, wire) = twin(|_, _| vec![]);
        t.lock().unwrap().gone = true;
        assert!(open(wire, &MODELS[0], &Seen::default(), &[]).is_err());
    }
}
