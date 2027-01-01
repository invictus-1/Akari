//! Keychron keyboards with Keychron's own addition to QMK (the "Launcher" models: Q, V, K Pro, K Max,
//! HE and Ultra). Older firmware without that addition answers "don't know" and is left alone.
//!
//! How they talk is from the OpenRGB project: QMKKeychronController.cpp,
//! RGBController_QMKKeychron.cpp and the tables in QMKKeychronController_Devices.cpp by Amadej
//! Kastelic and Adam Honse (CalcProgrammer1), SPDX-License-Identifier: GPL-2.0-or-later. The
//! conversion to hue is Martin Mitas' hsv.cpp, MIT License.
//! The messages that save (VIA's 0x09 and Keychron's A8 02) are left out on purpose: effect and
//! colors stay in the keyboard's working memory and are gone when it is unplugged.

use super::changed::{Changed, full};
use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::Duration;

pub const FAMILY: Family = Family { models: MODELS, open };

/// Messages have this length, without the 0 in front.
pub(super) const SIZE: usize = 32;
const ANSWER: Duration = Duration::from_millis(1000);
/// Lights in one message.
pub(super) const ROOM: usize = 9;
/// VIA's messages for the lights: part 3 is the lights below the keys, its value 2 the effect.
const SET: [u8; 3] = [0x07, 3, 2];
const GET: [u8; 3] = [0x08, 3, 2];
const KEYCHRON: u8 = 0xA8;
/// The effect that shows a color of its own on each key.
const PER_KEY: u8 = 23;
const SOLID: u8 = 0;
/// Rows the keyboard is asked for, and columns in its answer.
const ROWS: u8 = 32;

const fn k(product: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x3434, product, interface: None, page: Some(0xFF60), usage: Some(0x61), name, kind }
}

pub struct Keychron {
    wire: AnyWire,
    /// Row and column of each light; some lights belong to no key.
    places: Vec<Option<(u8, u8)>>,
    sent: Changed,
    /// The effect it had before.
    before: Option<u8>,
}

fn open(mut wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    drain(&mut wire)?;
    // Some say by a feature bit that their keys can be set, some only by answering.
    let bits = match ask(&mut wire, &[0xA2], 1)? {
        Some(a) if a[1] == 0 => u16::from_le_bytes([a[2], a[3]]),
        Some(a) => u16::from_le_bytes([a[1], a[2]]),
        None => 0,
    };
    let version = ask(&mut wire, &[KEYCHRON, 0x01], 2)?.map_or(0, |a| u16::from_be_bytes([a[2], a[3]]));
    if bits & 0x80 == 0 && version == 0 {
        return Err("its firmware can't set single keys".into());
    }
    let count = ask(&mut wire, &[KEYCHRON, 0x05], 2)?.map_or(0, |a| u16::from_be_bytes([a[2], a[3]]) as usize);
    if !(1..=255).contains(&count) {
        return Err(format!("answers strangely: {count} lights"));
    }
    let mut places = vec![None; count];
    for row in 0..ROWS {
        let Some(a) = ask(&mut wire, &[KEYCHRON, 0x06, row, 0xFF, 0xFF, 0xFF], 2)? else { continue };
        for (column, light) in a[3..SIZE].iter().enumerate() {
            if let Some(p @ None) = places.get_mut(*light as usize).filter(|_| *light != 0xFF) {
                *p = Some((row, column as u8));
            }
        }
    }
    if places.iter().all(|p| p.is_none()) {
        return Err("doesn't say where its keys are".into());
    }
    let moved = MOVED.get(model.kind as usize).copied().unwrap_or(&[]);
    for p in places.iter_mut().flatten() {
        if let Some(m) = moved.iter().find(|m| m.0 == p.0 && (m.1..m.1 + m.4).contains(&p.1)) {
            *p = (m.2, m.3 + p.1 - m.1);
        }
    }
    let before = ask(&mut wire, &GET, 3)?.map(|a| a[3]).filter(|e| *e != PER_KEY);
    ask(&mut wire, &[SET[0], SET[1], SET[2], PER_KEY], 1)?.ok_or("doesn't take the effect")?;
    ask(&mut wire, &[KEYCHRON, 0x08, SOLID], 2)?.ok_or("doesn't take colors for keys")?;
    Ok(Box::new(Keychron { wire, places, sent: Changed::default(), before }))
}

impl Light for Keychron {
    fn spots(&self) -> Vec<(f32, f32)> {
        let most = self.places.iter().flatten().fold((1, 1), |m, p| (m.0.max(p.0), m.1.max(p.1)));
        let spot = |p: &Option<(u8, u8)>| p.map_or((0.5, 0.5), |(r, c)| (c as f32 / most.1 as f32, r as f32 / most.0 as f32));
        self.places.iter().map(spot).collect()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let wire = &mut self.wire;
        let all: Vec<Color> = full(colors, self.places.len()).into_iter().map(hsv).collect();
        // It answers every message before the next, so only what changed is sent.
        self.sent.show(&all, ROOM, |at, part| {
            let mut m = vec![KEYCHRON, 0x0A, at as u8, part.len() as u8];
            m.extend(part.iter().flatten());
            ask(wire, &m, 2)?.map(|_| ()).ok_or("doesn't take the colors".into())
        })
    }

    /// The effect from before comes back; nothing is saved by that either.
    fn release(&mut self) -> Result<(), String> {
        let Some(effect) = self.before else { return Ok(()) };
        ask(&mut self.wire, &[SET[0], SET[1], SET[2], effect], 1).map(|_| ())
    }
}

/// Hue, saturation and value as QMK counts them, each from 0 to 255.
pub(super) fn hsv([r, g, b]: Color) -> Color {
    let [r, g, b] = [r, g, b].map(i32::from);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let d = most - least;
    if d == 0 {
        return [0, 0, most as u8];
    }
    let h = match most {
        m if m == r => (g - b) * 60 / d,
        m if m == g => (b - r) * 60 / d + 120,
        _ => (r - g) * 60 / d + 240,
    };
    let h = if h < 0 { h + 360 } else { h };
    [(h * 256 / 360) as u8, ((256 * d - 8) / most) as u8, most as u8]
}

/// Old answers would be taken for the new one.
pub(super) fn drain(wire: &mut AnyWire) -> Result<(), String> {
    for _ in 0..64 {
        if wire.read(Duration::from_millis(5))?.is_none() {
            break;
        }
    }
    Ok(())
}

/// Sends a message and waits for its answer, which starts like the question for `same` bytes.
/// Nothing: the keyboard doesn't know this message.
pub(super) fn ask(wire: &mut AnyWire, what: &[u8], same: usize) -> Result<Option<Vec<u8>>, String> {
    let mut m = [0; SIZE + 1];
    m[1..=what.len()].copy_from_slice(what);
    wire.write(&m)?;
    // It may say other things in between.
    for _ in 0..4 {
        match wire.read(ANSWER)? {
            None => return Err("gives no answer".into()),
            Some(a) if a.len() < SIZE => return Err("gives an answer that doesn't fit".into()),
            Some(a) if a[..same] == what[..same] => return Ok(Some(a)),
            Some(a) if a[0] == 0xFF => return Ok(None),
            Some(_) => {}
        }
    }
    Err("gives an answer that doesn't fit".into())
}

#[rustfmt::skip]
pub const MODELS: &[Model] = &[
    k(0x0106, "Keychron Q1V2 ANSI", 1),
    k(0x0107, "Keychron Q1V2 ANSI", 1),
    k(0x0108, "Keychron Q1V2 ISO", 1),
    k(0x0109, "Keychron Q1V2 ISO", 1),
    k(0x010A, "Keychron Q1V2 JIS", 2),
    k(0x010B, "Keychron Q1V2 JIS", 2),
    k(0x0110, "Keychron Q2 ANSI", 3),
    k(0x0111, "Keychron Q2 ANSI", 4),
    k(0x0112, "Keychron Q2 ISO", 3),
    k(0x0113, "Keychron Q2 ISO", 4),
    k(0x0120, "Keychron Q3 ANSI", 5),
    k(0x0121, "Keychron Q3 ANSI", 6),
    k(0x0122, "Keychron Q3 ISO", 5),
    k(0x0123, "Keychron Q3 ISO", 7),
    k(0x0130, "Keychron Q0", 0),
    k(0x0131, "Keychron Q0 Plus", 0),
    k(0x0140, "Keychron Q4 ANSI", 8),
    k(0x0142, "Keychron Q4 ISO", 8),
    k(0x0150, "Keychron Q5 ANSI", 9),
    k(0x0151, "Keychron Q5 ANSI", 10),
    k(0x0152, "Keychron Q5 ISO", 9),
    k(0x0153, "Keychron Q5 ISO", 11),
    k(0x0160, "Keychron Q6 ANSI", 12),
    k(0x0161, "Keychron Q6 ANSI", 13),
    k(0x0162, "Keychron Q6 ISO", 12),
    k(0x0163, "Keychron Q6 ANSI", 13),
    k(0x0170, "Keychron Q7 ANSI", 8),
    k(0x0172, "Keychron Q7 ISO", 8),
    k(0x0180, "Keychron Q8 ANSI", 14),
    k(0x0181, "Keychron Q8 ANSI", 15),
    k(0x0182, "Keychron Q8 ISO", 14),
    k(0x0183, "Keychron Q8 ISO", 15),
    k(0x01A1, "Keychron Q10 ANSI", 16),
    k(0x01A3, "Keychron Q10 ISO", 17),
    k(0x01B1, "Keychron Q65 ANSI", 18),
    k(0x01C0, "Keychron Q60 ANSI", 19),
    k(0x01D1, "Keychron Q12 ANSI", 20),
    k(0x01D3, "Keychron Q12 ISO", 21),
    k(0x0211, "Keychron K1 Pro ISO RGB", 22),
    k(0x0220, "Keychron K2 Pro RGB", 23),
    k(0x0230, "Keychron K3 Pro", 24),
    k(0x0231, "Keychron K3 Pro", 24),
    k(0x0240, "Keychron K4 Pro ANSI RGB", 25),
    k(0x0250, "Keychron K5 Pro ANSI RGB", 22),
    k(0x0251, "Keychron K5 Pro ISO RGB", 22),
    k(0x0260, "Keychron K6 Pro RGB", 26),
    k(0x0261, "Keychron K6 Pro ISO RGB", 26),
    k(0x0270, "Keychron K7 Pro RGB", 8),
    k(0x0271, "Keychron K7 Pro ISO RGB", 8),
    k(0x0280, "Keychron K8 Pro RGB", 22),
    k(0x0282, "Keychron K8 Pro JIS RGB", 27),
    k(0x02A0, "Keychron K10 Pro ANSI RGB", 22),
    k(0x02A1, "Keychron K10 Pro ISO RGB", 22),
    k(0x02A2, "Keychron K10 Pro JIS RGB", 28),
    k(0x0310, "Keychron V1 ANSI", 1),
    k(0x0311, "Keychron V1 ANSI", 1),
    k(0x0312, "Keychron V1 ISO", 1),
    k(0x0313, "Keychron V1 ISO", 1),
    k(0x0317, "Keychron V1 BR", 29),
    k(0x0320, "Keychron V2 ANSI", 3),
    k(0x0321, "Keychron V2 ANSI", 4),
    k(0x0323, "Keychron V2 ISO", 4),
    k(0x0327, "Keychron V2 BR", 30),
    k(0x0330, "Keychron V3 ANSI", 5),
    k(0x0331, "Keychron V3 ANSI", 6),
    k(0x0332, "Keychron V3 ISO", 5),
    k(0x0333, "Keychron V3 ISO", 7),
    k(0x0337, "Keychron V3 BR", 31),
    k(0x0340, "Keychron V4 ANSI", 8),
    k(0x0342, "Keychron V4 ISO", 8),
    k(0x0350, "Keychron V5 ANSI", 32),
    k(0x0351, "Keychron V5 ANSI", 33),
    k(0x0352, "Keychron V5 ISO", 32),
    k(0x0353, "Keychron V5 ISO", 33),
    k(0x0360, "Keychron V6 ANSI", 12),
    k(0x0361, "Keychron V6 ANSI", 13),
    k(0x0362, "Keychron V6 ISO", 12),
    k(0x0363, "Keychron V6 ISO", 34),
    k(0x0367, "Keychron V6 BR", 35),
    k(0x0370, "Keychron V7 ANSI", 8),
    k(0x0372, "Keychron V7 ISO", 8),
    k(0x0381, "Keychron V8 ANSI", 15),
    k(0x03A1, "Keychron V10 ANSI", 16),
    k(0x03A3, "Keychron V10 ISO", 36),
    k(0x0402, "Keychron P1 HE DAYZ", 37),
    k(0x0403, "Keychron P1 HE DayZ ISO", 37),
    k(0x0405, "Keychron J1", 38),
    k(0x0406, "Keychron J2", 38),
    k(0x0408, "Keychron J4", 24),
    k(0x0409, "Keychron J5", 39),
    k(0x040A, "Keychron Z6 Ultra", 40),
    k(0x040C, "Keychron J3 HE ANSI", 41),
    k(0x040D, "Keychron P6 Ultra 8K", 40),
    k(0x0412, "Keychron J9", 24),
    k(0x0413, "Keychron J9 ISO", 24),
    k(0x0414, "Keychron J9 JIS", 42),
    k(0x0416, "Keychron J2 HE 8K ANSI", 43),
    k(0x0417, "Keychron J8 HE 8K ANSI", 44),
    k(0x0418, "Keychron J8 HE 8K ISO", 45),
    k(0x0419, "Keychron J8 HE 8K JIS", 46),
    k(0x041A, "Keychron Keycheron J7", 24),
    k(0x041B, "Keychron J14 HE", 47),
    k(0x041C, "Keychron J12 HE", 48),
    k(0x041D, "Keychron Z6-75 Ultra 8K RGB", 29),
    k(0x041E, "Keychron J5 HE ANSI", 0),
    k(0x041F, "Keychron J4 HE ANSI", 49),
    k(0x0420, "Keychron P6 Ultra 8K ISO", 40),
    k(0x0429, "Keychron J15 HE RGB", 50),
    k(0x042A, "Keychron X3 ANSI RGB", 51),
    k(0x042B, "Keychron J9 Ultra 8K ANSI", 24),
    k(0x042D, "Keychron J3 SE", 52),
    k(0x042E, "Keychron Z5-98 Ultra 8K ANSI", 53),
    k(0x042F, "Keychron V1 HE ANSI", 54),
    k(0x0437, "Keychron C3 Pro 8K ANSI", 24),
    k(0x043A, "Keychron C3 Max ANSI", 24),
    k(0x0441, "Keychron V6 HE ANSI", 0),
    k(0x0442, "Keychron Z11 Ultra L", 55),
    k(0x0443, "Keychron Z11 Ultra R", 56),
    k(0x0445, "Keychron J5 TMR ANSI", 0),
    k(0x0446, "Keychron J5 HE 8K ISO", 57),
    k(0x0447, "Keychron J2 Ultra 8K ANSI", 58),
    k(0x0448, "Keychron J5 Ultra 8K", 59),
    k(0x0449, "Keychron J2 TMR", 0),
    k(0x044B, "Keychron J5 TMR ANSI", 0),
    k(0x044C, "Keychron J11 Ultra 8K", 53),
    k(0x044D, "Keychron Z5-75 Ultra 8K ANSI", 29),
    k(0x044E, "Keychron J3 Ultra 8K ANSI", 52),
    k(0x044F, "Keychron J11 Ultra 8K", 53),
    k(0x0451, "Keychron J10 Ultra 8K ANSI", 29),
    k(0x0452, "Keychron J10 Ultra 8K ANSI", 29),
    k(0x0453, "Keychron J5 ANSI", 24),
    k(0x0456, "Keychron J2 ANSI", 38),
    k(0x0457, "Keychron J4 ANSI RGB", 24),
    k(0x0458, "Keychron J6 ANSI", 60),
    k(0x045A, "Keychron eX75 HE 8K ANSI", 44),
    k(0x045B, "Keychron EX67 HE 8K ANSI", 0),
    k(0x045C, "Keychron eX99 HE 8K ANSI", 61),
    k(0x045E, "Keychron Keychroon J3 TMR", 41),
    k(0x045F, "Keychron Keychroon J3 TMR", 41),
    k(0x0460, "Keychron C75 TMR 8K JIS", 46),
    k(0x0461, "Keychron J6 Ultra 8K ANSI", 60),
    k(0x0462, "Keychron Z6 87 Ultra 8K", 0),
    k(0x0463, "Keychron CM2-H1 ANSI", 38),
    k(0x0464, "Keychron F4 HE 8K", 0),
    k(0x0467, "Keychron J6 Full Size 8K", 62),
    k(0x0468, "Keychron J2 TKL 8K", 63),
    k(0x0469, "Keychron J5 Ultra 8K ISO", 59),
    k(0x046B, "Keychron J8", 64),
    k(0x046C, "Keychron F4 Pro 8K", 0),
    k(0x0472, "Keychron Carbon 68 HE 8K", 0),
    k(0x0476, "Keychron F6 HE 8K", 0),
    k(0x0478, "Keychron J6 Full Size 8K ISO", 62),
    k(0x0479, "Keychron Z7 MAX ANSI RGB", 24),
    k(0x051D, "Keychron C1 Pro 8K ISO RGB", 24),
    k(0x051E, "Keychron C1 Pro 8K JIS RGB", 65),
    k(0x0521, "Keychron C1 Pro 8K ANSI RGB", 24),
    k(0x0522, "Keychron C2 Pro 8K ANSI RGB", 66),
    k(0x052D, "Keychron C2 Pro 8K ISO RGB", 66),
    k(0x0530, "Keychron C3 Pro 8K ANSI", 24),
    k(0x0531, "Keychron C3 Pro 8K ISO RGB", 24),
    k(0x0532, "Keychron C3 Pro 8K JIS", 67),
    k(0x0536, "Keychron C3 Pro 8K ABTN2", 29),
    k(0x0542, "Keychron C4 Pro JIS RGB", 68),
    k(0x0610, "Keychron Q1 Pro ANSI", 1),
    k(0x0611, "Keychron Q1 Pro ISO", 1),
    k(0x0620, "Keychron Q2 Pro ANSI", 8),
    k(0x0621, "Keychron Q2 Pro ISO", 8),
    k(0x0630, "Keychron Q3 Pro", 69),
    k(0x0633, "Keychron Q3 Pro ANSI", 70),
    k(0x0634, "Keychron Q3 Pro ISO", 70),
    k(0x0640, "Keychron Q4 Pro ANSI RGB", 8),
    k(0x0650, "Keychron Q5 Pro ANSI", 71),
    k(0x0651, "Keychron Q5 Pro ISO", 72),
    k(0x0660, "Keychron Q6 Pro ANSI", 73),
    k(0x0661, "Keychron Q6 Pro ISO", 73),
    k(0x0680, "Keychron Q8 Pro ANSI", 15),
    k(0x06A0, "Keychron Q10 Pro ANSI", 74),
    k(0x0800, "Keychron Q0 Max", 0),
    k(0x0810, "Keychron Q1 Max ANSI", 75),
    k(0x0811, "Keychron Q1 Max ISO", 75),
    k(0x0812, "Keychron Q1 Max JIS", 76),
    k(0x0820, "Keychron Q2 Max ANSI", 77),
    k(0x0821, "Keychron Q2 Max ISO", 77),
    k(0x0830, "Keychron Q3 Max ANSI", 24),
    k(0x0831, "Keychron Q3 Max ISO", 78),
    k(0x0850, "Keychron Q5 Max ANSI", 79),
    k(0x0851, "Keychron Q5 Max ISO", 80),
    k(0x0852, "Keychron Q5 Max JIS", 81),
    k(0x0860, "Keychron Q6 Max ANSI", 82),
    k(0x0861, "Keychron Q6 Max ISO", 82),
    k(0x0880, "Keychron Q8 Max ANSI", 83),
    k(0x08A0, "Keychron Q10 Max ANSI", 84),
    k(0x08A1, "Keychron Q10 Max ISO", 85),
    k(0x08B0, "Keychron Q65 Max ANSI", 86),
    k(0x08BA, "Keychron Q11 Ultra 8K R", 87),
    k(0x08C0, "Keychron Q60 Max", 88),
    k(0x08C3, "Keychron Q12 MAX ANSI", 89),
    k(0x08C4, "Keychron Q12 Max ISO", 89),
    k(0x08D0, "Keychron Q13 Max ANSI", 90),
    k(0x08D2, "Keychron Q13 Max JIS", 91),
    k(0x08E0, "Keychron Q14 Max ANSI", 92),
    k(0x08F0, "Keychron Q15 Max ANSI", 93),
    k(0x0913, "Keychron V1 Max ANSI", 2),
    k(0x0914, "Keychron V2 Ultra ISO", 94),
    k(0x0915, "Keychron V1 Max JIS", 94),
    k(0x0920, "Keychron V2 Max ANSI", 0),
    k(0x0921, "Keychron V2 Max ISO", 0),
    k(0x0922, "Keychron V2 Max JIS", 0),
    k(0x0933, "Keychron V3 Max ANSI", 0),
    k(0x0934, "Keychron V3 Max ISO", 0),
    k(0x0935, "Keychron V3 Max JIS", 95),
    k(0x0940, "Keychron V4 Max ANSI", 8),
    k(0x0950, "Keychron V5 Max ANSI", 96),
    k(0x0951, "Keychron V5 Max ISO", 96),
    k(0x0952, "Keychron V5 Max JIS", 96),
    k(0x0960, "Keychron V6 Max ANSI", 62),
    k(0x0961, "Keychron V6 Max ISO", 62),
    k(0x0962, "Keychron V6 Max JIS", 97),
    k(0x0980, "Keychron V8 Max ANSI", 98),
    k(0x09A0, "Keychron V10 Max ANSI", 99),
    k(0x09A1, "Keychron V10 Max ISO", 99),
    k(0x0A00, "Keychron K17 Max ANSI RGB", 100),
    k(0x0A01, "Keychron K17 Max ISO RGB", 100),
    k(0x0A06, "Keychron K0 Max RGB", 101),
    k(0x0A07, "Keychron K17 Max JIS RGB", 102),
    k(0x0A09, "Keychron K0 Max", 101),
    k(0x0A10, "Keychron K1 Max ANSI RGB", 24),
    k(0x0A11, "Keychron K1 Max ISO RGB", 24),
    k(0x0A12, "Keychron K1 Max JIS RGB", 103),
    k(0x0A16, "Keychron K1 Max JIS RGB", 103),
    k(0x0A20, "Keychron K2 Max ANSI RGB", 23),
    k(0x0A21, "Keychron K2 Max ISO RGB", 23),
    k(0x0A22, "Keychron K2 Max JIS RGB", 29),
    k(0x0A30, "Keychron K3 Max ANSI RGB", 24),
    k(0x0A31, "Keychron K3 Max ISO RGB", 24),
    k(0x0A32, "Keychron K3 Max JIS RGB", 104),
    k(0x0A39, "Keychron K3 Max JIS RGB", 104),
    k(0x0A3B, "Keychron K3 Max JIS RGB", 104),
    k(0x0A3F, "Keychron K3 Max ANSI RGB", 24),
    k(0x0A40, "Keychron K4 MAX ANSI RGB", 25),
    k(0x0A41, "Keychron K4 MAX ISO RGB", 25),
    k(0x0A42, "Keychron K4 MAX JIS RGB", 105),
    k(0x0A50, "Keychron K5 Max ANSI RGB", 22),
    k(0x0A51, "Keychron K5 Max ISO RGB", 22),
    k(0x0A52, "Keychron K5 Max JIS RGB", 28),
    k(0x0A58, "Keychron K5 Max JIS RGB", 28),
    k(0x0A70, "Keychron K7 Max ANSI RGB", 8),
    k(0x0A71, "Keychron K7 Max ISO RGB", 8),
    k(0x0A76, "Keychron K7 Max V2 JIS RGB", 26),
    k(0x0A80, "Keychron K8 Max ANSI RGB", 24),
    k(0x0A81, "Keychron K8 Max ISO RGB", 24),
    k(0x0A90, "Keychron K9 Max ANSI RGB", 8),
    k(0x0AA0, "Keychron K10 Max ANSI RGB", 82),
    k(0x0AA1, "Keychron K10 Max ISO RGB", 82),
    k(0x0AA2, "Keychron K10 Max JIS RGB", 106),
    k(0x0AAC, "Keychron K10 Max US V2 RGB", 51),
    k(0x0AB3, "Keychron K11 Max ANSI RGB", 107),
    k(0x0AB4, "Keychron K11 Max ISO RGB", 107),
    k(0x0AB5, "Keychron K11 Max JIS RGB", 108),
    k(0x0AD0, "Keychron K13 Max ANSI RGB", 24),
    k(0x0AD1, "Keychron K13 Max ISO RGB", 24),
    k(0x0AD2, "Keychron K13 Max JIS RGB", 109),
    k(0x0AF0, "Keychron K15 Max ANSI RGB", 110),
    k(0x0AF1, "Keychron K15 Max ISO RGB", 111),
    k(0x0AF2, "Keychron K15 Max JIS RGB", 112),
    k(0x0B00, "Keychron Q0 HE", 0),
    k(0x0B10, "Keychron Q1 HE ANSI", 37),
    k(0x0B11, "Keychron Q1 HE ISO", 37),
    k(0x0B12, "Keychron Q1 HE JIS", 113),
    k(0x0B14, "Keychron Q1 HE", 45),
    k(0x0B15, "Keychron Q1 HE V2 SILENT ANSI", 45),
    k(0x0B20, "Keychron Q2 HE ANSI", 26),
    k(0x0B30, "Keychron Q3 HE ANSI", 114),
    k(0x0B31, "Keychron Q3 HE ISO", 114),
    k(0x0B32, "Keychron Q3 HE JIS", 115),
    k(0x0B40, "Keychron Q4 HE ANSI", 116),
    k(0x0B50, "Keychron Q5 HE ANSI", 117),
    k(0x0B51, "Keychron Q5 HE ISO", 118),
    k(0x0B52, "Keychron Q5 HE JIS", 119),
    k(0x0B60, "Keychron Q6 HE ANSI", 120),
    k(0x0B61, "Keychron Q6 HE ISO", 120),
    k(0x0B62, "Keychron Q6 HE JIS", 121),
    k(0x0B63, "Keychron Q6 HE ANSI", 120),
    k(0x0B64, "Keychron Q6 HE V2 Silent ANSI", 120),
    k(0x0BC0, "Keychron Q12 HE ANSI", 122),
    k(0x0BC1, "Keychron Q12 HE ISO", 122),
    k(0x0C00, "Keychron V0 Ultra 8K ANSI", 123),
    k(0x0C10, "Keychron V1 Ultra 8K ANSI", 2),
    k(0x0C11, "Keychron V1 Ultra 8K ISO", 2),
    k(0x0C12, "Keychron V1 Ultra 8K JIS", 124),
    k(0x0C13, "Keychron V1 Ultra SE ANSI", 2),
    k(0x0C14, "Keychron V1 Ultra 8K", 2),
    k(0x0C20, "Keychron V2 Ultra 8K", 0),
    k(0x0C30, "Keychron V3 Ultra 8K ANSI", 0),
    k(0x0C31, "Keychron V3 Ultra 8K ISO RGB", 0),
    k(0x0C32, "Keychron V3 Ultra 8K JIS", 125),
    k(0x0C50, "Keychron V5 Ultra 8K ANSI", 96),
    k(0x0C51, "Keychron V5 Ultra ISO", 96),
    k(0x0C52, "Keychron V5 Ultra JIS", 96),
    k(0x0C60, "Keychron V6 Ultra 8K ANSI", 126),
    k(0x0C61, "Keychron V6 Ultra ISO", 126),
    k(0x0C62, "Keychron V6 Ultra 8K JIS", 127),
    k(0x0C63, "Keychron V6 Ultra SE ANSI", 126),
    k(0x0CA0, "Keychron V10 Ultra 8K ANSI", 99),
    k(0x0D10, "Keychron K1 V6 ANSI RGB", 24),
    k(0x0D11, "Keychron K1 V6 ISO RGB", 24),
    k(0x0D12, "Keychron K1 V6 JIS RGB", 128),
    k(0x0D20, "Keychron K2 V3 ANSI RGB", 24),
    k(0x0D21, "Keychron K2 V3 ISO RGB", 24),
    k(0x0D22, "Keychron K2 V3 JIS RGB", 104),
    k(0x0D30, "Keychron K3 V3 ANSI RGB", 24),
    k(0x0D31, "Keychron K3 V3 ISO RGB", 24),
    k(0x0D32, "Keychron K3 V3 JIS RGB", 104),
    k(0x0D3B, "Keychron K3 Max SE RGB", 24),
    k(0x0D40, "Keychron K4 V3 ANSI RGB", 23),
    k(0x0D41, "Keychron K4 V3 ISO RGB", 129),
    k(0x0D50, "Keychron K5 V2 ANSI RGB", 130),
    k(0x0D51, "Keychron K5 V2 ISO RGB", 130),
    k(0x0D52, "Keychron K5 V2 JIS RGB", 131),
    k(0x0D60, "Keychron K6X US RGB", 132),
    k(0x0D80, "Keychron K8 V2 ANSI RGB", 24),
    k(0x0DA0, "Keychron K10 V2 ANSI RGB", 51),
    k(0x0E20, "Keychron K2 HE ANSI RGB", 133),
    k(0x0E21, "Keychron K2 HE ISO RGB", 133),
    k(0x0E22, "Keychron K2 HE JIS RGB", 134),
    k(0x0E23, "Keychron K2 HE BR RGB", 135),
    k(0x0E25, "Keychron K2 HE V2 SILENT ANSI", 136),
    k(0x0E26, "Keychron K2 HE V2 ISO", 136),
    k(0x0E30, "Keychron K3 HE", 133),
    k(0x0E31, "Keychron K3 HE ISO", 133),
    k(0x0E32, "Keychron K3 HE JIS", 137),
    k(0x0E40, "Keychron K4 HE ANSI", 138),
    k(0x0E41, "Keychron K4 HE ISO", 138),
    k(0x0E42, "Keychron K4 HE JIS", 104),
    k(0x0E60, "Keychron K6 HE ANSI", 26),
    k(0x0E61, "Keychron K6 HE ISO RGB", 26),
    k(0x0E80, "Keychron K8 HE ANSI", 139),
    k(0x0E81, "Keychron K8 HE ISO RGB", 139),
    k(0x0E82, "Keychron K8 HE JIS", 140),
    k(0x0EA0, "Keychron K10 HE ANSI", 0),
    k(0x0EA1, "Keychron K10 HE ISO", 0),
    k(0x0EA2, "Keychron K10 HE JIS", 141),
    k(0x0EA3, "Keychron K10 HE", 0),
    k(0x0EA4, "Keychron K10 HE ISO", 120),
    k(0x0EA5, "Keychron K10 HE ABNT2", 142),
    k(0x0EA6, "Keychron K10 HE V2 ANSI RGB", 0),
    k(0x0EA7, "Keychron K10 HE V3 ANSI RGB", 120),
    k(0x0F10, "Keychron V1 8K ANSI", 63),
    k(0x0F11, "Keychron V1 8K ISO", 63),
    k(0x0F30, "Keychron V3 8K ANSI", 24),
    k(0x0F31, "Keychron V3 8K ISO", 24),
    k(0x0F50, "Keychron V5 8K ANSI", 143),
    k(0x0F51, "Keychron V5 8K ISO", 143),
    k(0x0F53, "Keychron V5 8K ANSI", 143),
    k(0x0F60, "Keychron V6 8K ANSI", 144),
    k(0x0F61, "Keychron V6 8K ISO", 62),
    k(0x1005, "Keychron Q19 HE 8K", 145),
    k(0x1010, "Keychron Q1 HE 8K ANSI", 44),
    k(0x1011, "Keychron Q1 HE 8K ISO RGB", 45),
    k(0x1012, "Keychron Q1 HE 8K JIS", 46),
    k(0x1013, "Keychron Q1 HE 8K ABNT2", 146),
    k(0x1014, "Keychron Q1 HE Marble 8K ANSI", 136),
    k(0x1015, "Keychron Q1 Se 8K ANSI", 0),
    k(0x1016, "Keychron Q1 HE 8K ANSI", 44),
    k(0x1020, "Keychron Q2 HE 8K", 147),
    k(0x1030, "Keychron Q3 HE 8K", 78),
    k(0x1031, "Keychron Q3 HE 8K ISO", 78),
    k(0x1032, "Keychron Q3 HE 8K JIS", 31),
    k(0x1050, "Keychron Q5 HE 8K", 148),
    k(0x1060, "Keychron Q6 HE 8K", 50),
    k(0x1061, "Keychron Q6 HE 8K ISO", 50),
    k(0x1062, "Keychron Q6 HE 8K JIS", 149),
    k(0x10F3, "Keychron Q16 HE 8K", 0),
    k(0x10F4, "Keychron Q16 HE 8K ISO", 150),
    k(0x1210, "Keychron Q1 Ultra 8K ANSI", 75),
    k(0x1211, "Keychron Q1 Ultra 8K ISO", 75),
    k(0x1212, "Keychron Q1 Ultra 8K JIS", 151),
    k(0x1213, "Keychron Q1 Ultra 8K ANSI", 75),
    k(0x1230, "Keychron Q3 Ultra 8K ANSI", 24),
    k(0x1231, "Keychron Q3 Ultra 8K ISO RGB", 24),
    k(0x1232, "Keychron Q3 Ultra 8K JIS RGB", 152),
    k(0x1250, "Keychron Q5 Ultra 8K", 96),
    k(0x1251, "Keychron Q5 Ultra 8K ISO", 96),
    k(0x1252, "Keychron Q5 Ultra 8K JIS", 153),
    k(0x1253, "Keychron Q5 Ultra 8K ANSI", 96),
    k(0x1260, "Keychron Q6 Ultra 8K ANSI", 154),
    k(0x1261, "Keychron Q6 Ultra 8K ISO RGB", 154),
    k(0x1262, "Keychron Q6 Ultra 8K JIS RGB", 155),
    k(0x12D0, "Keychron Q13 Ultra 8K RGB", 156),
    k(0x1360, "Keychron K6 Ultra Zmk ANSI", 0),
    k(0x1362, "Keychron K6 Ultra ZMK JIS", 157),
    k(0x13A9, "Keychron K10 Pro SS ZMK RGB", 82),
    k(0x13AA, "Keychron K10 Ultra SE ANSI", 82),
    k(0x1430, "Keychron R3 ANSI RGB", 0),
    k(0x1432, "Keychron R3 JIS RGB", 158),
    k(0x1433, "Keychron R3 ANSI RGB", 0),
    k(0x1450, "Keychron R5 ANSI RGB", 159),
    k(0x1460, "Keychron R6 ANSI RGB", 160),
    k(0x1463, "Keychron R6 ANSI RGB", 160),
    k(0x1532, "Keychron C3 HE 8K JIS", 161),
    k(0x1540, "Keychron C4 HE 8K ANSI", 162),
    k(0x1541, "Keychron C4 HE 8K ANSI", 162),
    k(0x1610, "Keychron K1 Ultra 8K", 24),
    k(0x1611, "Keychron K1 Ultra 8K ISO RGB", 24),
    k(0x1620, "Keychron K2 Ultra 8K ANSI", 29),
    k(0x1621, "Keychron K2 Ultra 8K ISO", 29),
    k(0x1622, "Keychron K2 Ultra 8K JIS", 163),
    k(0x1630, "Keychron K3 Ultra 8K ANSI", 24),
    k(0x1631, "Keychron K3 Ultra 8K ISO", 24),
    k(0x1632, "Keychron K3 Ultra 8K JIS", 42),
    k(0x1634, "Keychron K3 Ultra 8K JIS", 42),
    k(0x1640, "Keychron K4 Ultra 8K RGB", 164),
    k(0x1641, "Keychron K4 Ultra 8K ISO", 164),
    k(0x1642, "Keychron K4 Ultra 8K JIS", 165),
    k(0x1643, "Keychron K4 Ultra 8K ISO", 164),
    k(0x1650, "Keychron K5 Ultra 8K ANSI", 166),
    k(0x1651, "Keychron K5 Ultra 8K ISO", 166),
    k(0x1653, "Keychron K5 Ultra 8K ABNT2", 167),
    k(0x1680, "Keychron K8 Ultra 8K ANSI", 22),
    k(0x1681, "Keychron K8 Ultra 8K ISO", 168),
    k(0x1682, "Keychron K8 Ultra 8K JIS", 169),
    k(0x16A0, "Keychron K10 Ultra 8K RGB", 82),
    k(0x16A1, "Keychron K10 Ultra 8K ISO", 82),
    k(0x16A2, "Keychron K10 Ultra 8K JIS", 170),
    k(0x16A3, "Keychron K10 Ultra 8K ISO RGB", 171),
    k(0xD014, "Keychron Q12 HE", 122),
];

/// The keyboard tells how its keys are wired, which is nearly how they lie. These lie elsewhere: row,
/// first column, real row, real column, and how many in a row move along. By `Model::kind`.
#[rustfmt::skip]
const MOVED: &[&[(u8, u8, u8, u8, u8)]] = &[
    &[],
    &[(0, 9, 0, 10, 5), (3, 13, 3, 12, 1), (4, 13, 4, 12, 1)],
    &[(0, 9, 0, 10, 5), (3, 13, 3, 12, 1)],
    &[(0, 14, 0, 15, 1), (1, 14, 1, 15, 1), (2, 12, 4, 14, 1), (2, 13, 2, 12, 1), (2, 14, 2, 15, 1), (3, 13, 3, 12, 1), (4, 14, 4, 15, 1)],
    &[(1, 14, 1, 15, 1), (2, 12, 4, 14, 1), (2, 13, 2, 12, 1), (2, 14, 2, 15, 1), (3, 13, 3, 12, 1), (4, 14, 4, 15, 1)],
    &[(0, 1, 0, 2, 12), (3, 12, 2, 16, 1), (3, 13, 3, 12, 1), (3, 14, 0, 16, 1), (3, 15, 1, 16, 1), (4, 13, 4, 12, 1), (4, 14, 5, 16, 1)],
    &[(3, 12, 2, 16, 1), (3, 13, 3, 12, 1), (3, 14, 0, 16, 1), (3, 15, 1, 16, 1), (4, 13, 4, 12, 1), (4, 14, 5, 16, 1)],
    &[(0, 9, 0, 10, 4), (3, 12, 2, 16, 1), (3, 13, 3, 12, 1), (3, 14, 0, 16, 1), (3, 15, 1, 16, 1), (4, 13, 4, 12, 1), (4, 14, 5, 16, 1)],
    &[(2, 13, 2, 12, 1), (3, 13, 3, 12, 1)],
    &[(2, 14, 2, 18, 1), (3, 12, 0, 18, 1), (3, 13, 3, 12, 1), (3, 14, 1, 18, 1), (4, 13, 4, 12, 1), (5, 5, 4, 18, 1), (5, 10, 5, 9, 3)],
    &[(0, 7, 0, 6, 11), (1, 15, 1, 14, 3), (2, 14, 2, 17, 1), (2, 15, 2, 14, 3), (3, 13, 3, 12, 1), (3, 14, 1, 17, 1), (3, 15, 3, 14, 3), (4, 13, 4, 12, 5), (5, 5, 4, 17, 1), (5, 10, 5, 9, 8)],
    &[(2, 14, 2, 18, 1), (3, 13, 3, 12, 1), (3, 14, 1, 18, 1), (4, 13, 4, 12, 1), (5, 5, 4, 18, 1), (5, 10, 5, 9, 3)],
    &[(0, 1, 0, 2, 12), (0, 17, 1, 19, 2), (0, 19, 0, 17, 1), (1, 19, 0, 18, 1), (2, 19, 0, 19, 1), (3, 13, 3, 12, 1), (3, 14, 2, 19, 2), (3, 16, 3, 19, 1), (3, 19, 0, 20, 1), (4, 13, 4, 12, 1), (4, 14, 4, 19, 1), (4, 16, 4, 20, 1), (5, 18, 5, 19, 1)],
    &[(0, 9, 0, 10, 4), (0, 17, 1, 19, 2), (0, 19, 0, 17, 1), (1, 19, 0, 18, 1), (2, 19, 0, 19, 1), (3, 13, 3, 12, 1), (3, 14, 2, 19, 2), (3, 16, 3, 19, 1), (3, 19, 0, 20, 1), (4, 13, 4, 12, 1), (4, 14, 4, 19, 1), (4, 16, 4, 20, 1), (5, 18, 5, 19, 1)],
    &[(0, 14, 0, 15, 1), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (4, 2, 4, 3, 2), (4, 9, 4, 11, 1), (4, 12, 4, 13, 3)],
    &[(1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (4, 2, 4, 3, 2), (4, 9, 4, 11, 1), (4, 12, 4, 13, 3)],
    &[(0, 8, 0, 9, 8), (1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 15, 3, 16, 1), (5, 3, 5, 4, 2), (5, 9, 5, 10, 1), (5, 13, 5, 14, 3)],
    &[(0, 8, 0, 9, 8), (1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 15, 3, 16, 1), (5, 7, 5, 5, 1), (5, 13, 5, 14, 3)],
    &[(2, 14, 2, 13, 1), (3, 1, 3, 2, 1)],
    &[(2, 13, 2, 12, 1), (4, 0, 4, 1, 2), (4, 10, 4, 11, 2), (4, 12, 0, 14, 1)],
    &[(0, 0, 0, 4, 5), (0, 5, 0, 10, 10), (0, 16, 0, 1, 2), (1, 0, 1, 4, 14), (1, 14, 1, 19, 1), (1, 15, 1, 0, 3), (2, 0, 2, 4, 14), (2, 14, 2, 19, 1), (2, 15, 2, 0, 3), (3, 0, 3, 4, 1), (3, 1, 3, 6, 11), (3, 12, 4, 3, 1), (3, 13, 3, 17, 1), (3, 14, 3, 19, 1), (3, 15, 3, 0, 3), (4, 0, 4, 4, 1), (4, 2, 4, 6, 10), (4, 13, 4, 16, 1), (4, 14, 4, 18, 1), (4, 15, 4, 0, 3), (5, 0, 5, 4, 3), (5, 5, 1, 3, 1), (5, 6, 5, 9, 1), (5, 7, 2, 3, 1), (5, 9, 5, 13, 3), (5, 12, 5, 17, 3), (5, 15, 5, 0, 1), (5, 16, 0, 3, 1), (5, 17, 5, 2, 1)],
    &[(0, 0, 0, 4, 9), (0, 9, 0, 14, 6), (0, 16, 0, 1, 2), (1, 0, 1, 4, 14), (1, 14, 1, 19, 1), (1, 15, 1, 0, 3), (2, 0, 2, 4, 14), (2, 14, 2, 19, 1), (2, 15, 2, 0, 3), (3, 0, 3, 4, 1), (3, 1, 3, 6, 11), (3, 12, 4, 3, 1), (3, 13, 3, 17, 1), (3, 14, 3, 19, 1), (3, 15, 3, 0, 3), (4, 0, 4, 4, 12), (4, 13, 4, 16, 1), (4, 14, 4, 18, 1), (4, 15, 4, 0, 3), (5, 0, 5, 3, 3), (5, 5, 1, 3, 1), (5, 6, 5, 9, 1), (5, 7, 2, 3, 1), (5, 9, 5, 13, 3), (5, 12, 5, 17, 3), (5, 15, 5, 0, 1), (5, 16, 0, 3, 1), (5, 17, 5, 1, 1)],
    &[(0, 1, 0, 2, 12), (3, 13, 3, 12, 1), (4, 13, 4, 12, 1)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 14, 1), (5, 9, 5, 10, 5)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 12, 1)],
    &[(1, 14, 1, 15, 4), (2, 14, 2, 15, 4), (3, 13, 3, 12, 1), (3, 14, 3, 15, 3), (3, 17, 0, 18, 1), (4, 13, 4, 14, 5)],
    &[(2, 13, 2, 12, 1)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 4), (0, 13, 1, 14, 1), (0, 14, 0, 15, 3), (1, 14, 1, 15, 3), (2, 14, 2, 15, 3), (3, 13, 3, 12, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 4), (0, 13, 1, 14, 1), (0, 14, 0, 15, 7), (1, 14, 1, 15, 7), (2, 14, 2, 15, 7), (3, 13, 3, 12, 1), (3, 17, 3, 18, 3), (4, 15, 4, 16, 1), (4, 17, 4, 18, 4), (5, 14, 5, 15, 4), (5, 19, 5, 20, 1)],
    &[(3, 13, 3, 12, 1)],
    &[(1, 14, 1, 15, 1), (2, 12, 4, 14, 1), (2, 13, 2, 12, 1), (2, 14, 2, 15, 1), (4, 14, 4, 15, 1)],
    &[(0, 9, 0, 10, 4)],
    &[(2, 14, 2, 18, 1), (3, 12, 0, 18, 1), (3, 13, 3, 12, 1), (3, 14, 1, 18, 1), (4, 13, 4, 12, 1), (5, 5, 4, 18, 1)],
    &[(2, 14, 2, 18, 1), (3, 13, 3, 12, 1), (3, 14, 1, 18, 1), (4, 13, 4, 12, 1), (5, 5, 4, 18, 1)],
    &[(0, 17, 1, 19, 2), (0, 19, 0, 17, 1), (1, 19, 0, 18, 1), (2, 19, 0, 19, 1), (3, 13, 3, 12, 1), (3, 14, 2, 19, 2), (3, 16, 3, 19, 1), (3, 19, 0, 20, 1), (4, 13, 4, 12, 1), (4, 14, 4, 19, 1), (4, 16, 4, 20, 1), (4, 19, 0, 13, 1), (5, 18, 5, 19, 1)],
    &[(3, 13, 0, 20, 1), (3, 14, 1, 20, 1), (3, 15, 2, 20, 1), (3, 16, 4, 20, 1), (5, 18, 5, 17, 1)],
    &[(0, 8, 0, 9, 8), (1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 15, 3, 16, 1), (5, 3, 5, 4, 2), (5, 9, 5, 11, 1), (5, 13, 5, 14, 3)],
    &[(0, 9, 0, 10, 5), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (4, 12, 4, 11, 2), (5, 9, 5, 10, 6)],
    &[(0, 1, 0, 2, 12), (1, 14, 1, 13, 1), (2, 14, 2, 13, 1), (5, 10, 5, 9, 3)],
    &[(0, 18, 0, 19, 1), (1, 18, 1, 19, 1), (2, 18, 2, 19, 1), (3, 13, 3, 18, 1), (3, 14, 2, 18, 1), (3, 15, 1, 18, 1), (3, 16, 0, 18, 1), (3, 18, 3, 19, 1), (4, 13, 4, 18, 1), (4, 14, 1, 20, 1), (4, 16, 0, 20, 1), (4, 18, 4, 19, 1), (5, 8, 5, 20, 1), (5, 9, 2, 20, 1), (5, 18, 5, 19, 1)],
    &[(5, 20, 4, 20, 1)],
    &[(0, 1, 0, 2, 13), (3, 13, 3, 12, 1), (4, 13, 4, 12, 1), (5, 16, 5, 15, 1)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 12, 3)],
    &[(0, 8, 0, 7, 2), (1, 8, 1, 7, 7), (2, 8, 2, 7, 7), (3, 8, 3, 7, 6), (4, 8, 4, 7, 6)],
    &[(0, 5, 0, 6, 9), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 14, 3, 15, 1), (4, 13, 4, 12, 1), (5, 12, 5, 13, 3)],
    &[(0, 9, 0, 10, 5), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 14, 3, 15, 1), (4, 13, 4, 12, 1), (5, 9, 5, 10, 6)],
    &[(0, 9, 0, 10, 5), (2, 14, 2, 15, 1), (3, 14, 3, 15, 1), (5, 8, 5, 9, 7)],
    &[(0, 5, 0, 6, 8), (3, 15, 3, 14, 3)],
    &[(0, 5, 0, 6, 8), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (5, 12, 5, 13, 3)],
    &[(3, 13, 0, 16, 1), (3, 14, 1, 16, 1), (3, 15, 2, 16, 1), (4, 12, 4, 11, 2), (5, 9, 5, 16, 1)],
    &[(4, 13, 4, 12, 1), (5, 18, 5, 19, 1)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 12, 1), (5, 18, 5, 19, 1)],
    &[(3, 13, 3, 12, 1), (3, 14, 2, 18, 1), (4, 14, 4, 18, 1), (5, 16, 5, 17, 1), (5, 17, 1, 18, 1)],
    &[(3, 13, 3, 12, 1), (3, 18, 2, 18, 1), (5, 18, 4, 18, 1)],
    &[(0, 5, 0, 6, 8), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (4, 12, 4, 11, 2), (5, 12, 5, 13, 3)],
    &[(0, 15, 0, 14, 1), (1, 2, 1, 1, 1), (2, 15, 2, 14, 1), (3, 2, 3, 1, 1), (4, 6, 4, 5, 1), (4, 9, 4, 8, 1)],
    &[(0, 8, 0, 0, 6), (0, 15, 0, 6, 1), (1, 8, 1, 0, 8), (2, 8, 2, 0, 6), (2, 15, 2, 6, 1), (3, 8, 3, 0, 8), (4, 9, 4, 0, 1), (4, 11, 4, 3, 1), (4, 13, 4, 5, 3)],
    &[(0, 1, 0, 2, 18), (4, 13, 4, 12, 1), (5, 18, 5, 19, 1)],
    &[(0, 5, 0, 6, 8), (1, 14, 1, 13, 1), (2, 14, 2, 13, 1)],
    &[(0, 1, 0, 2, 18), (3, 13, 3, 12, 1), (3, 15, 1, 20, 1), (3, 16, 2, 20, 1), (4, 13, 4, 12, 1), (5, 18, 4, 20, 1)],
    &[(3, 12, 0, 19, 1), (3, 13, 3, 12, 1), (3, 14, 1, 19, 1), (3, 15, 2, 19, 1), (3, 16, 3, 19, 1), (4, 13, 4, 12, 1), (4, 14, 4, 19, 1), (4, 16, 4, 20, 1), (5, 7, 0, 20, 1), (5, 8, 1, 20, 1), (5, 9, 2, 20, 1), (5, 18, 5, 19, 1)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 7), (1, 14, 1, 15, 4), (2, 14, 2, 15, 4), (3, 13, 3, 15, 3), (4, 13, 4, 14, 5)],
    &[(3, 20, 2, 20, 1), (5, 20, 4, 20, 1)],
    &[(2, 14, 2, 13, 1), (3, 13, 3, 12, 1), (4, 13, 4, 12, 1)],
    &[(0, 9, 0, 10, 5), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 12, 1), (3, 14, 3, 15, 1), (4, 13, 5, 15, 1)],
    &[(0, 10, 0, 11, 7), (1, 14, 1, 15, 3), (2, 14, 2, 15, 3), (3, 12, 1, 14, 1), (3, 13, 3, 12, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(3, 13, 3, 12, 1), (3, 14, 1, 19, 1), (3, 15, 2, 19, 1), (3, 16, 3, 19, 1), (4, 12, 4, 19, 1), (4, 13, 4, 12, 1), (4, 14, 4, 20, 1), (5, 7, 1, 20, 1), (5, 8, 2, 20, 1), (5, 18, 5, 19, 1)],
    &[(0, 10, 0, 11, 7), (1, 13, 1, 14, 4), (2, 14, 2, 15, 3), (3, 13, 3, 12, 1), (3, 14, 1, 13, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(0, 10, 0, 11, 7), (1, 14, 1, 15, 7), (2, 13, 1, 14, 1), (2, 14, 2, 15, 7), (3, 13, 2, 13, 1), (3, 17, 3, 18, 3), (4, 15, 4, 16, 1), (4, 17, 4, 18, 4), (5, 14, 5, 15, 4), (5, 18, 5, 20, 1)],
    &[(0, 2, 0, 3, 15), (1, 0, 1, 1, 17), (1, 17, 1, 0, 1), (2, 0, 2, 1, 17), (3, 1, 3, 2, 11), (3, 17, 2, 0, 1), (4, 0, 4, 1, 1), (4, 2, 4, 3, 10), (4, 15, 4, 16, 1), (4, 17, 4, 0, 1), (5, 0, 5, 1, 3), (5, 6, 5, 7, 1), (5, 10, 5, 11, 7), (5, 17, 5, 0, 1)],
    &[(3, 12, 0, 16, 1), (3, 13, 3, 12, 1), (3, 14, 1, 16, 1), (3, 15, 2, 16, 1), (4, 13, 4, 12, 1), (4, 14, 5, 16, 1)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 12, 1), (5, 17, 5, 16, 1)],
    &[(0, 10, 0, 11, 4), (3, 13, 3, 12, 1), (4, 13, 4, 12, 1), (5, 17, 5, 16, 1)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 12, 1), (5, 18, 5, 17, 1)],
    &[(0, 8, 0, 9, 8), (1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 15, 3, 16, 1), (4, 1, 4, 2, 1), (5, 3, 5, 4, 2), (5, 9, 5, 10, 1), (5, 10, 5, 12, 1), (5, 13, 5, 14, 3)],
    &[(0, 9, 0, 10, 5), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (4, 13, 4, 12, 1), (5, 9, 5, 10, 6)],
    &[(0, 9, 0, 10, 5), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (3, 14, 1, 15, 1), (5, 8, 5, 9, 7)],
    &[(1, 14, 1, 15, 1), (2, 13, 2, 15, 1), (3, 13, 3, 12, 1), (4, 9, 4, 10, 6)],
    &[(4, 13, 4, 12, 1)],
    &[(0, 1, 0, 2, 13), (4, 13, 4, 14, 1), (5, 9, 5, 10, 6)],
    &[(0, 1, 0, 2, 13), (3, 13, 3, 14, 1), (5, 16, 5, 15, 1)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 5), (0, 14, 1, 15, 1), (0, 15, 0, 16, 3), (1, 15, 1, 16, 4), (2, 14, 2, 15, 5), (3, 13, 3, 15, 1), (3, 15, 3, 16, 3), (4, 14, 4, 15, 5), (5, 8, 5, 9, 4), (5, 12, 5, 14, 3), (5, 16, 5, 17, 2)],
    &[(3, 13, 0, 20, 1), (3, 14, 1, 20, 1), (3, 15, 2, 20, 1), (3, 16, 4, 20, 1), (4, 13, 4, 12, 1), (5, 18, 5, 17, 1)],
    &[(0, 7, 0, 8, 7), (1, 6, 1, 7, 9), (2, 14, 2, 15, 1), (3, 2, 3, 1, 12), (4, 6, 4, 5, 1), (4, 9, 4, 11, 1), (4, 12, 4, 13, 3)],
    &[(0, 8, 0, 9, 8), (1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 15, 3, 16, 1), (4, 7, 5, 7, 1), (5, 3, 5, 4, 2), (5, 7, 4, 7, 1), (5, 9, 5, 11, 2), (5, 13, 5, 14, 3)],
    &[(0, 8, 0, 9, 8), (1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 15, 3, 16, 1), (5, 9, 5, 11, 2), (5, 13, 5, 14, 3)],
    &[(0, 15, 0, 16, 1), (1, 15, 1, 16, 1), (2, 14, 2, 16, 1), (4, 10, 4, 11, 6)],
    &[(0, 8, 0, 0, 8), (1, 8, 1, 0, 7), (1, 16, 1, 9, 1), (2, 8, 2, 0, 8), (2, 16, 2, 9, 1), (3, 8, 3, 0, 7), (3, 16, 3, 9, 1), (4, 8, 4, 1, 6), (4, 15, 4, 8, 1), (5, 8, 5, 1, 1), (5, 11, 5, 4, 6)],
    &[(3, 13, 3, 14, 1)],
    &[(3, 17, 3, 18, 1), (5, 1, 5, 0, 1)],
    &[(4, 3, 4, 2, 5), (5, 4, 5, 3, 1), (5, 6, 5, 4, 1), (5, 7, 5, 6, 1), (5, 9, 5, 8, 1)],
    &[(5, 6, 5, 5, 1), (5, 9, 5, 8, 1)],
    &[(5, 9, 5, 8, 1), (5, 12, 5, 11, 1)],
    &[(4, 7, 4, 6, 1)],
    &[(0, 9, 0, 10, 5), (3, 13, 2, 13, 1)],
    &[(0, 9, 0, 10, 4), (0, 14, 0, 15, 3), (1, 14, 1, 15, 3), (1, 17, 1, 14, 1), (2, 14, 2, 15, 3), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(3, 18, 2, 18, 1)],
    &[(0, 9, 0, 10, 4), (0, 14, 0, 15, 7), (1, 14, 1, 15, 7), (2, 14, 2, 15, 6), (3, 13, 1, 14, 1), (3, 17, 3, 18, 3), (3, 20, 2, 21, 1), (4, 15, 4, 16, 1), (4, 17, 4, 18, 3), (5, 14, 5, 15, 4), (5, 19, 5, 20, 1), (5, 20, 4, 21, 1)],
    &[(0, 14, 0, 13, 1), (2, 14, 2, 13, 1), (4, 5, 4, 4, 1), (4, 9, 4, 8, 1)],
    &[(0, 8, 0, 9, 7), (5, 6, 5, 5, 1), (5, 9, 5, 8, 1)],
    &[(1, 14, 1, 13, 1), (2, 14, 2, 13, 1), (3, 13, 3, 12, 1)],
    &[(5, 4, 4, 4, 1)],
    &[(2, 14, 2, 13, 1), (3, 13, 3, 12, 1), (4, 14, 4, 13, 1), (5, 8, 5, 9, 9)],
    &[(0, 10, 0, 11, 7), (2, 14, 2, 15, 3), (3, 12, 1, 17, 1), (3, 13, 3, 12, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 12, 2)],
    &[(1, 13, 1, 14, 5), (2, 14, 2, 15, 4), (3, 12, 4, 13, 1), (3, 13, 3, 12, 1), (3, 14, 3, 15, 3), (3, 17, 0, 18, 1), (4, 13, 4, 14, 5), (5, 8, 1, 13, 1)],
    &[(0, 10, 0, 11, 9), (0, 19, 0, 21, 1), (1, 13, 1, 14, 7), (2, 14, 2, 15, 6), (3, 13, 0, 20, 1), (3, 14, 1, 21, 1), (3, 15, 2, 21, 1), (3, 16, 4, 21, 1), (3, 17, 3, 18, 3), (4, 15, 4, 16, 1), (4, 16, 1, 13, 1), (4, 17, 4, 18, 3), (5, 14, 5, 15, 3), (5, 19, 5, 20, 1)],
    &[(2, 13, 2, 12, 1), (3, 13, 3, 12, 3), (4, 2, 4, 3, 1), (4, 5, 4, 4, 1), (4, 9, 4, 8, 1), (4, 12, 4, 11, 1)],
    &[(2, 6, 2, 7, 6), (3, 2, 3, 1, 14), (4, 6, 4, 5, 2), (4, 9, 4, 7, 1), (4, 11, 4, 10, 1)],
    &[(0, 10, 0, 11, 7), (2, 14, 2, 15, 3), (3, 12, 1, 17, 1), (3, 13, 3, 12, 1), (3, 14, 3, 15, 3), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(0, 15, 0, 16, 1), (1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 7, 3, 6, 1), (3, 15, 3, 16, 1), (5, 3, 5, 4, 1), (5, 9, 5, 8, 1), (5, 13, 5, 14, 3)],
    &[(1, 15, 1, 16, 1), (2, 15, 2, 16, 1), (3, 7, 3, 6, 1), (3, 15, 3, 16, 1), (5, 3, 5, 4, 1), (5, 9, 5, 8, 1), (5, 10, 5, 11, 2), (5, 13, 5, 14, 3)],
    &[(0, 8, 0, 9, 8), (2, 15, 2, 17, 1), (3, 7, 3, 6, 1), (3, 15, 3, 17, 1), (5, 8, 1, 17, 1), (5, 9, 5, 8, 1), (5, 10, 5, 11, 2), (5, 12, 4, 16, 1), (5, 13, 5, 15, 3)],
    &[(0, 9, 0, 10, 5), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (3, 14, 1, 14, 1), (5, 12, 5, 13, 3)],
    &[(0, 13, 0, 14, 3), (3, 13, 3, 12, 1), (3, 14, 1, 16, 1), (3, 15, 2, 16, 1), (4, 13, 4, 12, 1), (5, 9, 5, 10, 7)],
    &[(0, 5, 0, 6, 8), (0, 13, 0, 15, 3), (1, 14, 1, 15, 2), (2, 14, 2, 15, 2), (3, 12, 1, 14, 1), (3, 13, 3, 12, 1), (3, 14, 1, 17, 1), (3, 15, 2, 17, 1), (4, 15, 4, 16, 1), (5, 8, 5, 9, 5), (5, 13, 5, 15, 3)],
    &[(2, 13, 2, 12, 1), (4, 9, 4, 10, 3)],
    &[(0, 10, 0, 11, 8), (1, 14, 1, 15, 5), (2, 14, 2, 15, 5), (3, 15, 3, 16, 3), (4, 12, 4, 11, 2), (4, 15, 4, 16, 4), (5, 9, 5, 10, 6), (5, 17, 5, 18, 1)],
    &[(0, 10, 0, 11, 8), (1, 14, 1, 15, 5), (2, 14, 2, 15, 5), (3, 13, 3, 15, 1), (3, 15, 3, 16, 3), (4, 12, 4, 11, 2), (4, 15, 4, 16, 4), (5, 9, 5, 10, 6), (5, 17, 5, 18, 1)],
    &[(0, 10, 0, 11, 8), (1, 14, 1, 15, 5), (2, 14, 2, 15, 5), (3, 13, 3, 15, 1), (3, 14, 1, 14, 1), (3, 15, 3, 16, 3), (4, 14, 4, 15, 5), (5, 8, 5, 9, 3), (5, 11, 5, 13, 4), (5, 16, 5, 17, 2)],
    &[(4, 13, 4, 12, 1), (5, 9, 5, 10, 4), (5, 18, 5, 19, 1)],
    &[(0, 9, 0, 10, 4), (0, 13, 1, 14, 1), (0, 14, 0, 15, 7), (1, 14, 1, 15, 7), (2, 14, 2, 15, 7), (3, 17, 3, 18, 3), (4, 15, 4, 16, 1), (4, 17, 4, 18, 4), (5, 8, 5, 9, 5), (5, 14, 5, 15, 4), (5, 18, 5, 20, 1)],
    &[(3, 17, 3, 18, 1), (4, 16, 4, 15, 3), (5, 1, 5, 0, 1)],
    &[(5, 2, 5, 1, 1)],
    &[(0, 9, 0, 10, 5)],
    &[(0, 9, 0, 10, 4), (0, 14, 0, 15, 3), (1, 14, 1, 15, 3), (2, 14, 2, 15, 3), (3, 13, 1, 14, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(3, 14, 2, 20, 1), (3, 15, 1, 20, 1), (3, 16, 0, 20, 1), (5, 18, 4, 20, 1)],
    &[(1, 14, 1, 15, 6), (2, 14, 2, 15, 6), (3, 13, 1, 14, 1), (3, 14, 2, 21, 1), (3, 15, 1, 21, 1), (3, 16, 0, 20, 1), (3, 17, 3, 18, 3), (4, 15, 4, 16, 1), (4, 17, 4, 18, 3), (5, 14, 5, 15, 4), (5, 18, 4, 21, 1), (5, 19, 5, 20, 1)],
    &[(0, 1, 1, 14, 1), (0, 10, 0, 11, 7), (1, 14, 1, 15, 3), (2, 14, 2, 15, 3), (3, 13, 3, 12, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(3, 13, 3, 12, 1), (4, 1, 4, 2, 13), (5, 15, 5, 14, 3)],
    &[(0, 1, 0, 2, 12), (3, 12, 0, 19, 1), (3, 13, 3, 12, 1), (3, 14, 1, 19, 1), (3, 15, 2, 19, 1), (3, 16, 3, 19, 1), (4, 13, 4, 12, 1), (4, 14, 4, 19, 1), (4, 16, 4, 20, 1), (5, 7, 0, 20, 1), (5, 8, 1, 20, 1), (5, 9, 2, 20, 1), (5, 18, 5, 19, 1)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 4), (0, 13, 1, 14, 1), (0, 14, 0, 15, 5), (1, 14, 1, 15, 5), (2, 14, 2, 15, 5), (3, 12, 0, 20, 1), (3, 13, 3, 12, 1), (3, 14, 1, 20, 1), (3, 15, 2, 20, 1), (3, 16, 3, 20, 1), (3, 17, 3, 18, 2), (4, 14, 4, 20, 1), (4, 15, 4, 16, 1), (4, 16, 4, 21, 1), (4, 17, 4, 18, 2), (5, 5, 2, 21, 1), (5, 7, 0, 21, 1), (5, 8, 1, 21, 1), (5, 14, 5, 15, 4), (5, 18, 5, 20, 1)],
    &[(0, 14, 0, 13, 1), (1, 14, 1, 13, 1), (2, 13, 2, 12, 1)],
    &[(1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (4, 13, 4, 14, 2), (5, 9, 5, 10, 6)],
    &[(2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (4, 14, 4, 15, 1), (5, 8, 5, 9, 7)],
    &[(1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (4, 14, 4, 15, 1), (5, 9, 5, 10, 6)],
    &[(1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 14, 3, 15, 1), (4, 13, 4, 14, 2), (5, 9, 5, 10, 6)],
    &[(2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (5, 8, 5, 9, 7)],
    &[(1, 14, 1, 13, 1), (3, 13, 3, 12, 1), (4, 13, 4, 12, 1)],
    &[(0, 1, 0, 2, 15), (3, 13, 3, 12, 1), (3, 14, 1, 16, 1), (3, 15, 2, 16, 1), (4, 13, 4, 12, 1), (5, 9, 5, 10, 7)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 7), (1, 13, 1, 14, 3), (2, 14, 2, 15, 2), (3, 12, 1, 13, 1), (3, 13, 3, 12, 1), (3, 14, 1, 17, 1), (3, 15, 2, 17, 1), (4, 15, 4, 16, 1), (5, 8, 5, 9, 5), (5, 13, 5, 15, 3)],
    &[(0, 10, 0, 11, 7), (1, 14, 1, 15, 7), (2, 14, 2, 15, 7), (3, 13, 1, 14, 1), (3, 17, 3, 18, 3), (4, 15, 4, 16, 1), (4, 17, 4, 18, 4), (5, 14, 5, 15, 4), (5, 19, 5, 20, 1)],
    &[(5, 9, 5, 10, 4), (5, 18, 5, 19, 1)],
    &[(0, 10, 0, 11, 4)],
    &[(3, 20, 2, 20, 1), (5, 19, 5, 18, 1), (5, 20, 4, 20, 1)],
    &[(3, 12, 3, 11, 2)],
    &[(0, 5, 0, 6, 9), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 14, 3, 15, 1), (5, 9, 5, 10, 6)],
    &[(3, 13, 3, 12, 2)],
    &[(0, 10, 0, 11, 8), (1, 14, 1, 15, 5), (2, 14, 2, 15, 5), (3, 14, 3, 15, 4), (4, 13, 4, 12, 1), (4, 15, 4, 16, 4), (5, 9, 5, 10, 6), (5, 17, 5, 18, 1)],
    &[(0, 9, 0, 10, 4), (0, 14, 0, 15, 7), (5, 19, 5, 20, 1)],
    &[(0, 14, 0, 15, 1), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 14, 2), (4, 9, 4, 10, 6)],
    &[(0, 9, 0, 10, 5), (1, 14, 1, 15, 1), (2, 14, 2, 15, 1), (3, 13, 3, 15, 1), (3, 14, 1, 14, 1), (5, 8, 5, 9, 7)],
    &[(0, 9, 0, 10, 4), (0, 14, 0, 15, 3), (1, 14, 1, 15, 3), (2, 14, 2, 15, 3), (3, 12, 1, 14, 1), (3, 13, 3, 12, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(0, 14, 0, 15, 4), (0, 19, 0, 14, 1), (1, 14, 1, 15, 5), (1, 19, 1, 14, 1), (2, 14, 2, 15, 4), (2, 19, 2, 13, 1), (3, 14, 3, 15, 4), (3, 18, 2, 19, 1), (4, 14, 4, 15, 5), (5, 14, 5, 15, 4), (5, 19, 5, 14, 1)],
    &[(3, 14, 2, 20, 1), (3, 15, 1, 20, 1), (3, 16, 0, 20, 1), (5, 18, 5, 19, 1), (5, 19, 4, 20, 1)],
    &[(0, 5, 0, 6, 8), (0, 14, 0, 15, 6), (1, 14, 1, 15, 6), (2, 14, 2, 15, 6), (3, 13, 1, 14, 1), (3, 14, 2, 21, 1), (3, 15, 1, 21, 1), (3, 16, 0, 21, 1), (3, 17, 3, 18, 3), (4, 15, 4, 16, 1), (4, 17, 4, 18, 3), (5, 14, 5, 15, 4), (5, 18, 5, 20, 1), (5, 19, 4, 21, 1)],
    &[(0, 8, 0, 9, 6), (4, 3, 4, 2, 5), (5, 4, 5, 3, 1), (5, 6, 5, 4, 1), (5, 7, 5, 6, 1), (5, 9, 5, 8, 1)],
    &[(1, 14, 1, 15, 1), (2, 13, 0, 15, 1), (2, 14, 2, 15, 1), (3, 14, 3, 15, 1), (4, 8, 4, 9, 7)],
    &[(0, 10, 0, 11, 4), (1, 14, 1, 15, 3), (2, 14, 2, 15, 3), (3, 13, 1, 14, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(3, 17, 2, 17, 1), (5, 17, 4, 17, 1)],
    &[(3, 13, 3, 12, 1), (4, 13, 4, 12, 1), (5, 20, 4, 20, 1)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 4)],
    &[(0, 1, 0, 2, 12), (4, 13, 4, 12, 1), (5, 18, 5, 19, 1)],
    &[(3, 13, 3, 12, 1), (4, 14, 4, 13, 2)],
    &[(1, 14, 1, 13, 1), (3, 18, 2, 18, 1), (5, 9, 5, 10, 6), (5, 18, 4, 18, 1)],
    &[(3, 18, 2, 18, 1), (5, 8, 5, 9, 7), (5, 18, 4, 18, 1)],
    &[(3, 13, 3, 12, 1), (3, 14, 0, 20, 1), (3, 15, 1, 20, 1), (3, 16, 2, 20, 1), (4, 13, 4, 12, 1), (5, 18, 4, 20, 1)],
    &[(3, 13, 3, 12, 1), (3, 14, 0, 20, 1), (3, 15, 1, 20, 1), (3, 16, 2, 20, 1), (5, 18, 4, 20, 1)],
    &[(0, 1, 0, 2, 12), (4, 13, 4, 12, 1)],
    &[(0, 1, 0, 2, 8), (0, 9, 0, 11, 7), (0, 16, 1, 17, 1), (2, 14, 2, 15, 3), (3, 13, 3, 12, 1), (4, 15, 4, 16, 1), (5, 14, 5, 15, 3)],
    &[(0, 10, 0, 11, 10), (1, 14, 1, 15, 6), (2, 14, 2, 15, 6), (3, 13, 0, 21, 1), (3, 14, 1, 21, 1), (3, 15, 2, 21, 1), (3, 16, 4, 21, 1), (3, 17, 3, 18, 3), (4, 14, 1, 14, 1), (4, 15, 4, 16, 1), (4, 17, 4, 18, 3), (5, 3, 5, 4, 1), (5, 6, 5, 5, 1), (5, 14, 5, 15, 3), (5, 19, 5, 20, 1)],
    &[(3, 14, 1, 20, 1), (3, 15, 2, 20, 1), (3, 16, 4, 20, 1), (4, 13, 4, 12, 1), (5, 18, 5, 17, 1)],
];

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    /// A K0 Max with 26 lights: 5 rows of 5 wired in order, the last one at row 5, place 4.
    fn k0(rgb: bool) -> impl FnMut(Way, &[u8]) -> Vec<Vec<u8>> {
        move |_, m| {
            let mut a = m[1..].to_vec();
            match (m[1], m[2]) {
                (0xA2, _) => a[2] = if rgb { 0x80 } else { 0 },
                (0xA8, _) if !rgb => a[0] = 0xFF,
                (0xA8, 1) => a[3] = 1,
                (0xA8, 5) => a[3] = 26,
                (0xA8, 6) => {
                    a[2..].fill(0xFF);
                    match m[3] {
                        r @ 0..=4 => (0..5).for_each(|c| a[3 + c] = r * 5 + c as u8),
                        5 => a[3 + 4] = 25,
                        _ => {}
                    }
                }
                (0x08, _) => a[3] = 7,
                _ => {}
            }
            vec![a]
        }
    }

    fn start(answer: impl FnMut(Way, &[u8]) -> Vec<Vec<u8>> + Send + 'static) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(answer);
        let model = MODELS.iter().find(|m| m.product == 0x0A06).unwrap();
        (t, open(wire, model, &Seen::default(), &[]))
    }

    fn padded(start: &[u8]) -> Vec<u8> {
        let mut v = start.to_vec();
        v.resize(33, 0);
        v
    }

    #[test]
    fn a_picture_byte_by_byte() {
        let (t, light) = start(k0(true));
        let mut light = light.unwrap();
        let spots = light.spots();
        assert_eq!(spots.len(), 26);
        assert_eq!((spots[0], spots[24], spots[6]), ((0.0, 0.0), (1.0, 1.0), (0.25, 0.25)));
        // The big Enter is wired in a row of its own but lies in the fifth.
        assert_eq!(spots[25], (1.0, 1.0));
        let opening: Vec<Vec<u8>> = t.lock().unwrap().sent(Way::Write).iter().map(|m| m.to_vec()).collect();
        assert_eq!(opening[opening.len() - 2..], [padded(&[0, 7, 3, 2, 23]), padded(&[0, 0xA8, 8, 0])]);
        t.lock().unwrap().log.clear();

        let mut c = vec![[0; 3]; 26];
        (c[0], c[1], c[2], c[3], c[25]) = ([255, 0, 0], [0, 255, 0], [0, 0, 128], [255, 0, 255], [255; 3]);
        light.show(&c).unwrap();
        {
            let t = t.lock().unwrap();
            let sent = t.sent(Way::Write);
            assert_eq!(sent.len(), 3);
            // 120, 240 and 300 degrees are 85, 170 and 213 of 256; (256*255-8)/255 = 255, (256*128-8)/128 = 255.
            assert_eq!(sent[0], padded(&[0, 0xA8, 0x0A, 0, 9, 0, 255, 255, 85, 255, 255, 170, 255, 128, 213, 255, 255]));
            assert_eq!(sent[1], padded(&[0, 0xA8, 0x0A, 9, 9]));
            let mut last = padded(&[0, 0xA8, 0x0A, 18, 8]);
            last[5 + 7 * 3 + 2] = 255;
            assert_eq!(sent[2], last);
        }
        // Only what changed, and the part whose turn it is.
        t.lock().unwrap().log.clear();
        c[10] = [1, 1, 1];
        light.show(&c).unwrap();
        assert_eq!(t.lock().unwrap().sent(Way::Write).iter().map(|m| m[3]).collect::<Vec<_>>(), [9, 18]);
        light.release().unwrap();
        let t = t.lock().unwrap();
        assert_eq!(*t.sent(Way::Write).last().unwrap(), padded(&[0, 7, 3, 2, 7]));
        // Never a message that saves or changes keys.
        assert!(t.log.iter().all(|(_, m)| ![5, 6, 9, 0x0A, 0x0B].contains(&m[1]) && !(m[1] == 0xA8 && [2, 4].contains(&m[2]))));
    }

    #[test]
    fn strangers_are_left_alone() {
        let (t, light) = start(k0(false));
        assert!(light.is_err());
        // Two questions and nothing else.
        assert_eq!(t.lock().unwrap().log.len(), 2);
        // An ordinary QMK keyboard says 0xFF to what it doesn't know.
        let (t, light) = start(|_, m| vec![{ let mut a = m[1..].to_vec(); a[0] = 0xFF; a }]);
        assert!(light.is_err());
        assert_eq!(t.lock().unwrap().log.len(), 2);
        assert!(start(|_, _| vec![]).1.is_err());
        assert!(start(|_, _| vec![vec![0xA2]]).1.is_err());
        assert!(start(|_, _| vec![vec![0x55; 32]; 9]).1.is_err());
        // An echo that says nothing has no lights.
        assert!(start(|_, m| vec![m[1..].to_vec()]).1.is_err());
    }

    #[test]
    fn a_pulled_plug_is_a_fault() {
        let (t, light) = start(k0(true));
        let mut light = light.unwrap();
        for n in [0, 1, 26, 300] {
            light.show(&vec![[n as u8; 3]; n]).unwrap();
        }
        t.lock().unwrap().gone = true;
        assert!(light.show(&[[9; 3]; 26]).is_err());
        assert!(light.release().is_err());
    }

    #[test]
    fn the_tables_fit() {
        assert!(MODELS.iter().all(|m| (m.kind as usize) < MOVED.len()));
        assert!(MOVED.iter().copied().flatten().all(|m| m.0 < ROWS && m.2 < ROWS && m.1 + m.4 <= 29 && m.3 + m.4 <= 29));
    }
}
