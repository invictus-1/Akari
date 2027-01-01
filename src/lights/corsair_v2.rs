//! Corsair's newer keyboards, mice and mouse mats, with a cable or through their receivers.
//!
//! How they talk is from the OpenRGB project: CorsairPeripheralV2Controller.cpp,
//! CorsairPeripheralV2SoftwareController.cpp, CorsairPeripheralV2HardwareController.cpp and
//! CorsairPeripheralV2Devices.cpp by Dr_No, SPDX-License-Identifier: GPL-2.0-or-later. Where each key
//! lies is from its KeyboardLayoutManager.cpp by the same author.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire};
use std::time::{Duration, Instant};

pub const FAMILY: Family = Family { models: MODELS, open };

/// Takes its colors as all reds, all greens, all blues.
const PLAIN: u16 = 0;
/// Takes them light by light, unless it only knows the older way.
const EITHER: u16 = 1;

const fn model(product: u16, name: &'static str, kind: u16) -> Model {
    Model { vendor: 0x1B1C, product, interface: Some(1), page: Some(0xFF42), usage: None, name, kind }
}

const MODELS: &[Model] = &[
    model(0x1BA4, "Corsair K55 RGB PRO", PLAIN),
    model(K57, "Corsair K57 RGB (Wired)", PLAIN),
    model(0x1BA0, "Corsair K60 RGB PRO", PLAIN),
    model(0x1B8D, "Corsair K60 RGB PRO SE", PLAIN),
    model(0x1BAD, "Corsair K60 RGB PRO Low Profile", PLAIN),
    model(0x1BC7, "Corsair K60 RGB PRO TKL Black", EITHER),
    model(0x1BED, "Corsair K60 RGB PRO TKL White", EITHER),
    model(0x1BAF, "Corsair K65 Mini", EITHER),
    model(0x1BFD, "Corsair K70 Core RGB", EITHER),
    model(0x2B01, "Corsair K70 Core RGB TKL", EITHER),
    model(0x1BB6, "Corsair K70 PRO MINI WIRELESS Black", EITHER),
    model(0x1BD3, "Corsair K70 PRO MINI WIRELESS White", EITHER),
    model(0x1BC4, "Corsair K70 RGB PRO", EITHER),
    model(0x1BB3, "Corsair K70 RGB PRO V2", EITHER),
    model(0x1BD4, "Corsair K70 PRO OPX White", EITHER),
    model(0x1B73, "Corsair K70 RGB TKL", EITHER),
    model(0x1BB9, "Corsair K70 RGB TKL Champion Series", EITHER),
    model(0x1B89, "Corsair K95 RGB PLATINUM XT", EITHER),
    model(0x1B7C, "Corsair K100 RGB Optical", EITHER),
    model(0x1BC5, "Corsair K100 RGB Optical", EITHER),
    model(0x1B7D, "Corsair K100 MX Red", EITHER),
    model(0x1B4B, "Corsair Dark Core RGB SE (Wired)", EITHER),
    model(0x1B7E, "Corsair Dark Core RGB Pro SE (Wired)", EITHER),
    model(0x1B5E, "Corsair Harpoon Wireless (Wired)", PLAIN),
    model(0x1B4C, "Corsair Ironclaw Wireless (Wired)", PLAIN),
    model(0x2B32, "Corsair Ironclaw Wireless SE (Wired)", PLAIN),
    model(0x2B00, "Corsair Ironclaw Wireless SE", PLAIN),
    model(0x1B93, "Corsair Katar Pro", EITHER),
    model(0x1BBA, "Corsair Katar Pro V2", EITHER),
    model(0x1BAC, "Corsair Katar Pro XT", EITHER),
    model(0x1B70, "Corsair M55 RGB PRO", PLAIN),
    model(0x1B9E, "Corsair M65 RGB Ultra Wired", PLAIN),
    model(0x1BB5, "Corsair M65 RGB Ultra Wireless (Wired)", EITHER),
    model(0x1BF0, "Corsair M75 Gaming Mouse", EITHER),
    model(0x1BDC, "Corsair M75 Wireless", EITHER),
    model(0x1BF1, "Corsair M75 Wireless (Wired)", EITHER),
    model(0x1BE3, "Corsair Scimitar Elite RGB", EITHER),
    model(0x1BA6, "Corsair Slipstream Wireless Receiver", EITHER),
    model(0x1B65, "Corsair Slipstream Wireless Receiver", PLAIN),
    model(0x1B66, "Corsair Slipstream Wireless Receiver", PLAIN),
    model(0x1B9B, "Corsair MM700", PLAIN),
    model(0x1BC9, "Corsair MM700 3XL", PLAIN),
];

/// Talks a little differently and never answers.
const K57: u16 = 0x1B6E;
/// These aren't the device itself, they say which one is behind them.
const RECEIVERS: [u16; 5] = [0x1BA6, 0x1B66, 0x1B65, 0x1BDC, 0x2B00];
/// These show nothing through the older way although they answer to it.
const NEWER_ONLY: [u16; 8] = [0x1B7C, 0x1BC5, 0x1B7D, 0x1BB6, 0x1BD3, 0x1BB3, 0x1BAF, 0x1BD4];

enum Shape {
    Row(usize),
    /// Left edge, right edge, logo.
    Mat,
    /// The place of each key in the message, as it lies on the keyboard.
    Keys(&'static [&'static [u8]]),
}

/// Number, lights, length of its messages.
#[rustfmt::skip]
const DEVICES: &[(u16, Shape, usize)] = &[
    (0x1BA4, Shape::Row(6), 65),
    (K57, Shape::Keys(K57_KEYS), 65),
    (0x1BA0, Shape::Keys(FULL), 65),
    (0x1B8D, Shape::Keys(FULL), 65),
    (0x1BAD, Shape::Keys(FULL), 65),
    (0x1BC7, Shape::Keys(TKL), 65),
    (0x1BED, Shape::Keys(TKL), 65),
    (0x1BAF, Shape::Keys(K65_MINI), 1025),
    (0x1BFD, Shape::Keys(FULL), 65),
    (0x2B01, Shape::Keys(K70_CORE_TKL), 65),
    (0x1BB6, Shape::Keys(K70_PRO_MINI), 1025),
    (0x1BD3, Shape::Keys(K70_PRO_MINI), 1025),
    (0x1BC4, Shape::Keys(K70_PRO), 129),
    (0x1BB3, Shape::Keys(K70_PRO), 1025),
    (0x1BD4, Shape::Keys(K70_PRO), 1025),
    (0x1B73, Shape::Keys(K70_TKL), 65),
    (0x1BB9, Shape::Keys(K70_TKL), 65),
    (0x1B89, Shape::Keys(K95), 65),
    (0x1B7C, Shape::Keys(K100), 1025),
    (0x1BC5, Shape::Keys(K100), 65),
    (0x1B7D, Shape::Keys(K100), 65),
    (0x1B4B, Shape::Row(12), 65),
    (0x1B7E, Shape::Row(12), 65),
    (0x1B5E, Shape::Row(2), 65),
    (0x1B4C, Shape::Row(6), 65),
    (0x2B32, Shape::Row(6), 65),
    (0x1B93, Shape::Row(2), 65),
    (0x1BBA, Shape::Row(2), 65),
    (0x1BAC, Shape::Row(2), 65),
    (0x1B70, Shape::Row(2), 65),
    (0x1B9E, Shape::Row(3), 65),
    (0x1BB5, Shape::Row(2), 65),
    (0x1BF0, Shape::Row(2), 65),
    (0x1BF1, Shape::Row(2), 65),
    (0x1BE3, Shape::Row(5), 65),
    (0x1B9B, Shape::Mat, 65),
    (0x1BC9, Shape::Mat, 65),
];

const ANSWER: Duration = Duration::from_millis(50);
const SHORT_ANSWER: Duration = Duration::from_millis(3);
/// Some lose a message that comes right after another.
const PACE: Duration = Duration::from_millis(2);
/// A mouse behind a receiver may still have to wake up.
const TRIES: usize = 8;
const TRY_AGAIN: Duration = Duration::from_millis(120);
/// After a minute without colors they play their own again.
const REMIND: Duration = Duration::from_secs(10);

const SET: u8 = 0x01;
const GET: u8 = 0x02;
const STOP: u8 = 0x05;
const FIRST: u8 = 0x06;
const NEXT: u8 = 0x07;
const START: u8 = 0x0D;
const MODE: u8 = 0x03;
const ITS_OWN: u8 = 1;
const OURS: u8 = 2;
const OLDER_WAY: u8 = 0x01;
const NEWER_WAY: u8 = 0x22;

struct V2 {
    wire: AnyWire,
    /// The first byte of every message: cable or receiver.
    line: u8,
    way: u8,
    /// Light by light instead of color by color.
    by_light: bool,
    answers: bool,
    size: usize,
    /// For each light its place in the message.
    places: Vec<usize>,
    spots: Vec<(f32, f32)>,
    sent: Option<(Vec<Color>, Instant)>,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let receiver = RECEIVERS.contains(&model.product);
    let (line, way) = match model.product {
        K57 => (0x80, OLDER_WAY),
        _ if receiver => (9, NEWER_WAY),
        _ => (8, NEWER_WAY),
    };
    let mut me = V2 { wire, line, way, by_light: false, answers: model.product != K57, size: 65, places: vec![], spots: vec![], sent: None };
    let product = if receiver { me.behind()? } else { model.product };
    let (_, shape, size) = DEVICES.iter().find(|d| d.0 == product).ok_or(format!("a device we don't know is behind it: {product:04X}"))?;
    me.size = *size;
    (me.places, me.spots) = match shape {
        Shape::Row(n) => (0..*n).map(|i| (i, (i as f32 / (n - 1) as f32, 0.5))).unzip(),
        Shape::Mat => (vec![0, 1, 2], vec![(0.0, 0.5), (1.0, 0.5), (0.5, 0.5)]),
        Shape::Keys(grid) => keys(grid),
    };
    if me.way == NEWER_WAY && !NEWER_ONLY.contains(&product) {
        // No answer means the same as a no.
        let knows = me.start(0)?.is_some_and(|a| a.get(2) == Some(&0));
        if !knows {
            me.way = OLDER_WAY;
            me.start(0)?;
        }
        me.stop()?;
    }
    me.by_light = model.kind == EITHER && me.way == NEWER_WAY;
    me.ask(&[SET, MODE, 0, OURS], ANSWER)?;
    me.ask(&[GET, if product == 0x1BAF { 0x6E } else { 0x5F }], ANSWER)?;
    Ok(Box::new(me))
}

/// The places in the message of every key, and where it lies.
fn keys(grid: &[&[u8]]) -> (Vec<usize>, Vec<(f32, f32)>) {
    let wide = grid.iter().map(|r| r.len()).max().unwrap_or(0).max(2) - 1;
    let high = grid.len().max(2) - 1;
    let all = grid.iter().enumerate().flat_map(|(y, r)| r.iter().enumerate().map(move |(x, k)| (*k, x, y)));
    all.filter(|(k, ..)| *k != __).map(|(k, x, y)| (k as usize, (x as f32 / wide as f32, y as f32 / high as f32))).unzip()
}

impl V2 {
    fn send(&mut self, what: &[u8]) -> Result<(), String> {
        let mut m = vec![0; self.size];
        m[1] = self.line;
        m[2..2 + what.len()].copy_from_slice(what);
        self.wire.write(&m)
    }

    fn ask(&mut self, what: &[u8], wait: Duration) -> Result<Option<Vec<u8>>, String> {
        self.send(what)?;
        if self.answers { self.wire.read(wait) } else { Ok(None) }
    }

    fn start(&mut self, part: u8) -> Result<Option<Vec<u8>>, String> {
        self.ask(&[START, part, self.way], ANSWER)
    }

    fn stop(&mut self) -> Result<(), String> {
        self.ask(&[STOP, 1, 0], ANSWER).map(|_| ())
    }

    /// Which device a receiver has.
    fn behind(&mut self) -> Result<u16, String> {
        for _ in 0..TRIES {
            if let Some(a) = self.ask(&[GET, 0x12], ANSWER)? {
                if a.len() > 6 && a[2] == 0 && a[3..7] != [0; 4] {
                    let product = u32::from_le_bytes([a[3], a[4], a[5], a[6]]);
                    return product.try_into().map_err(|_| "the receiver answers strangely".into());
                }
            }
            self.wire.pause(TRY_AGAIN);
        }
        Err("nothing is connected to the receiver, or it sleeps".into())
    }

    fn colors(&mut self, data: &[u8]) -> Result<(), String> {
        self.start(1)?;
        let len = (data.len() as u16).to_le_bytes();
        let (first, rest) = data.split_at(data.len().min(self.size - 8));
        if self.ask(&[&[FIRST, 1, len[0], len[1], 0, 0], first].concat(), SHORT_ANSWER)?.is_none() && self.answers {
            self.wire.pause(PACE);
        }
        for part in rest.chunks(self.size - 4) {
            self.send(&[&[NEXT, 1], part].concat())?;
            self.wire.pause(PACE);
        }
        self.stop()
    }
}

impl Light for V2 {
    fn spots(&self) -> Vec<(f32, f32)> {
        self.spots.clone()
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut all = colors.to_vec();
        all.resize(self.places.len(), [0; 3]);
        if self.sent.as_ref().is_some_and(|(c, at)| *c == all && at.elapsed() < REMIND) {
            return Ok(());
        }
        self.sent = None;
        let count = self.places.iter().max().map_or(0, |p| p + 1);
        let mut data = vec![0; if self.by_light { 2 } else { 0 } + 3 * count];
        for (place, c) in self.places.iter().zip(&all) {
            for (i, v) in c.iter().enumerate() {
                let at = if self.by_light { 2 + 3 * place + i } else { i * count + place };
                data[at] = *v;
            }
        }
        if self.by_light {
            data[0] = 0x12;
        }
        self.colors(&data)?;
        self.sent = Some((all, Instant::now()));
        Ok(())
    }

    /// Some lose their volume wheel while we have them, so they must get themselves back.
    fn release(&mut self) -> Result<(), String> {
        self.sent = None;
        self.ask(&[SET, MODE, 0, ITS_OWN], ANSWER).map(|_| ())
    }
}

/// No key here.
const __: u8 = 255;

// Both the European and the American keys are in; a keyboard leaves out what it doesn't have.
#[rustfmt::skip]
const FULL: &[&[u8]] = &[
    &[41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72],
    &[53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 83, 84, 85, 86],
    &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 95, 96, 97, 87],
    &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40, __, __, __, 92, 93, 94],
    &[106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82, __, 89, 90, 91, 88],
    &[105, 108, 107, __, __, __, 44, __, __, __, 111, 122, 101, 109, 80, 81, 79, __, 98, 99],
];

#[rustfmt::skip]
const TKL: &[&[u8]] = &[
    &[41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72],
    &[53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75],
    &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78],
    &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40],
    &[106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82],
    &[105, 108, 107, __, __, __, 44, __, __, __, 111, 122, 101, 109, 80, 81, 79],
];

#[rustfmt::skip]
const K57_KEYS: &[&[u8]] = &[
    &[__, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, 0, 1],
    &[131, 41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72],
    &[132, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 83, 84, 85, 86],
    &[133, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 95, 96, 97, 87],
    &[134, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40, __, __, __, 92, 93, 94],
    &[135, 106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82, __, 89, 90, 91, 88],
    &[136, 105, 108, 107, __, __, __, 44, __, __, __, 111, 122, 101, 109, 80, 81, 79, __, 98, 99],
];

#[rustfmt::skip]
const K65_MINI: &[&[u8]] = &[
    &[41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42],
    &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49],
    &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40],
    &[106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110],
    &[105, 108, 107, __, 0, __, 44, __, 1, __, 111, 122, 101, 109],
];

#[rustfmt::skip]
const K70_PRO: &[&[u8]] = &[
    &[128, 113, 114, __, __, __, __, __, __, __, 138, __, __, __, __, __, __, __, 102],
    &[41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 123, 126, 124, 125],
    &[53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 83, 84, 85, 86],
    &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 95, 96, 97, 87],
    &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40, __, __, __, 92, 93, 94],
    &[106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82, __, 89, 90, 91, 88],
    &[105, 108, 107, __, __, 140, __, 141, 44, __, __, __, 111, 122, 101, 109, 80, 81, 79, __, 98, 99],
];

#[rustfmt::skip]
const K70_PRO_MINI: &[&[u8]] = &[
    &[41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42],
    &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49],
    &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40],
    &[106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110],
    &[105, 108, 107, __, __, 0, 44, 1, __, __, 111, 122, 101, 109],
];

#[rustfmt::skip]
const K70_TKL: &[&[u8]] = &[
    &[__, 123, 126, 124, 125, __, __, 1, 3, __, __, 128, 113, 114, 102],
    &[41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72],
    &[53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75],
    &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78],
    &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40],
    &[106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82],
    &[105, 108, 107, __, __, __, 44, __, __, __, 111, 122, 101, 109, 80, 81, 79],
];

#[rustfmt::skip]
const K70_CORE_TKL: &[&[u8]] = &[
    &[41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, __, 72],
    &[53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75],
    &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78],
    &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40],
    &[106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82],
    &[105, 108, 107, __, __, __, 44, __, __, __, 111, 122, 101, 109, 80, 81, 79],
];

#[rustfmt::skip]
const K95: &[&[u8]] = &[
    &[137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155],
    &[__, __, __, __, 128, 113, 114, __, __, __, __, __, __, __, __, __, __, __, 102],
    &[131, 41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 123, 126, 124, 125],
    &[132, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 83, 84, 85, 86],
    &[133, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 95, 96, 97, 87],
    &[134, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40, __, __, __, 92, 93, 94],
    &[135, 106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82, __, 89, 90, 91, 88],
    &[136, 105, 108, 107, __, __, __, 44, __, __, __, 111, 112, 101, 109, 80, 81, 79, __, 98, 99],
];

#[rustfmt::skip]
const K100: &[&[u8]] = &[
    &[182, 183, 184, 185, 186, 187, 188, 189],
    &[160, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 171],
    &[161, __, 128, 137, 114, __, __, __, __, __, __, 190, 191, 192, __, __, __, __, __, 102, __, __, __, 172],
    &[162, 131, 41, __, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 123, 126, 124, 125, 173],
    &[163, 132, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 83, 84, 85, 86, 174],
    &[164, 133, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 95, 96, 97, 87, 175],
    &[165, 134, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 50, 40, __, __, __, 92, 93, 94, __, 176],
    &[166, 135, 106, 100, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, __, 110, __, 82, __, 89, 90, 91, 88, 177],
    &[167, 136, 105, 108, 107, __, __, __, 44, __, __, __, 111, 122, 101, 109, 80, 81, 79, __, 98, 99, __, 178],
    &[168, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, 179],
    &[169, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, 180],
    &[170, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, 181],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::twin::{Shared, Way, twin};

    fn message(size: usize, start: &[u8]) -> Vec<u8> {
        let mut m = start.to_vec();
        m.resize(size, 0);
        m
    }

    /// A device that says yes to everything, or only knows the older way, or is behind a receiver.
    fn device(newer: bool, behind: [u8; 2]) -> impl FnMut(Way, &[u8]) -> Vec<Vec<u8>> + Send {
        move |_, m| {
            let mut a = vec![0; 64];
            (a[0], a[1]) = (m[1], m[2]);
            if m[2] == 0x0D && m[4] == 0x22 && !newer {
                a[2] = 5;
            }
            if m[2..4] == [2, 0x12] {
                a[3..5].copy_from_slice(&behind);
            }
            if m[2] == 7 { vec![] } else { vec![a] }
        }
    }

    fn start(product: u16, answer: impl FnMut(Way, &[u8]) -> Vec<Vec<u8>> + Send + 'static) -> (Shared, Result<Box<dyn Light>, String>) {
        let (t, wire) = twin(answer);
        let m = MODELS.iter().find(|m| m.product == product).unwrap();
        (t, open(wire, m, &Seen::default(), &[]))
    }

    #[test]
    fn a_mouse_that_takes_color_by_color() {
        let (t, l) = start(0x1B70, device(false, [0, 0]));
        let mut l = l.unwrap();
        assert_eq!(l.spots(), [(0.0, 0.5), (1.0, 0.5)]);
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        l.release().unwrap();
        let m = |s: &[u8]| message(65, s);
        assert_eq!(
            t.lock().unwrap().sent(Way::Write),
            [
                m(&[0, 8, 0x0D, 0, 0x22]),
                m(&[0, 8, 0x0D, 0, 1]),
                m(&[0, 8, 5, 1, 0]),
                m(&[0, 8, 1, 3, 0, 2]),
                m(&[0, 8, 2, 0x5F]),
                m(&[0, 8, 0x0D, 1, 1]),
                m(&[0, 8, 6, 1, 6, 0, 0, 0, 1, 4, 2, 5, 3, 6]),
                m(&[0, 8, 5, 1, 0]),
                m(&[0, 8, 1, 3, 0, 1]),
            ]
        );
    }

    #[test]
    fn a_keyboard_that_takes_light_by_light() {
        let (t, l) = start(0x1BC5, device(true, [0, 0]));
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 175);
        // Nothing is tried out on this one: only the mode and the question.
        assert_eq!(t.lock().unwrap().log.len(), 2);
        // The second light is the second of the wheel, place 183.
        l.show(&[[0; 3], [1, 2, 3]]).unwrap();
        let t = t.lock().unwrap();
        let sent = &t.sent(Way::Write)[2..];
        // 2 + 193 * 3 = 581 bytes: 57 in the first message, 61 in each of the others.
        assert_eq!(sent.len(), 1 + 1 + 9 + 1);
        assert_eq!(sent[0], message(65, &[0, 8, 0x0D, 1, 0x22]));
        assert_eq!(sent[1], message(65, &[0, 8, 6, 1, 0x45, 2, 0, 0, 0x12]));
        // Place 183 is at 2 + 549 = 551: 551 - 57 = 494 = 8 * 61 + 6.
        assert_eq!(sent[10], message(65, &[0, 8, 7, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3]));
        assert_eq!(sent[9], message(65, &[0, 8, 7, 1]));
        assert_eq!(sent[11], message(65, &[0, 8, 5, 1, 0]));
        assert_eq!(t.paused, Duration::from_millis(18));
    }

    #[test]
    fn long_messages_take_a_keyboard_at_once() {
        let (t, l) = start(0x1BAF, device(true, [0, 0]));
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 65);
        l.show(&[[1, 2, 3]]).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent[1], message(1025, &[0, 8, 2, 0x6E]));
        // Escape has place 41: 8 + 2 + 123. All in all 2 + 123 * 3 = 371.
        let mut want = message(1025, &[0, 8, 6, 1, 0x73, 1, 0, 0, 0x12]);
        want[133..136].copy_from_slice(&[1, 2, 3]);
        assert_eq!(sent[3], want);
        assert_eq!(sent.len(), 5);
    }

    #[test]
    fn the_k57_is_told_without_waiting() {
        let (t, l) = start(0x1B6E, |_, _| vec![]);
        let mut l = l.unwrap();
        assert_eq!(l.spots().len(), 114);
        l.show(&[[7, 8, 9]]).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent[0], message(65, &[0, 0x80, 1, 3, 0, 2]));
        assert_eq!(sent[2], message(65, &[0, 0x80, 0x0D, 1, 1]));
        // 137 places, 411 bytes; the first light is place 0, its green comes at 137 = 57 + 61 + 19.
        assert_eq!(sent[3], message(65, &[0, 0x80, 6, 1, 0x9B, 1, 0, 0, 7]));
        let mut green = message(65, &[0, 0x80, 7, 1]);
        green[4 + 19] = 8;
        assert_eq!(sent[5], green);
        assert_eq!(sent.len(), 2 + 1 + 7 + 1);
    }

    #[test]
    fn a_receiver_says_what_is_behind_it() {
        let (t, l) = start(0x1BDC, device(true, [0xF1, 0x1B]));
        let mut l = l.unwrap();
        l.show(&[[1, 2, 3], [4, 5, 6]]).unwrap();
        let t = t.lock().unwrap();
        let sent = t.sent(Way::Write);
        assert_eq!(sent[0], message(65, &[0, 9, 2, 0x12]));
        assert_eq!(sent[6], message(65, &[0, 9, 6, 1, 8, 0, 0, 0, 0x12, 0, 1, 2, 3, 4, 5, 6]));
        // Something unknown, something asleep, nonsense: nothing but the question goes out.
        for answer in [vec![0, 0, 0, 0x62, 0x1B, 0, 0], vec![0; 64], vec![0xFF; 64], vec![0, 0, 0, 0xF1, 0x1B, 1, 0], vec![0, 0]] {
            let (t, l) = start(0x1BA6, move |_, _| vec![answer.clone()]);
            assert!(l.is_err());
            assert!(t.lock().unwrap().log.iter().all(|(_, m)| m[2..4] == [2, 0x12]));
            assert!(t.lock().unwrap().log.len() <= 8);
        }
    }

    #[test]
    fn a_picture_that_stays_is_sent_once() {
        let (t, l) = start(0x1B9B, |_, _| vec![]);
        let mut l = l.unwrap();
        l.show(&[[1; 3]; 3]).unwrap();
        let n = t.lock().unwrap().log.len();
        l.show(&[[1; 3]; 3]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), n);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[2; 3]; 3]).is_err());
        t.lock().unwrap().gone = false;
        l.show(&[[1; 3]; 3]).unwrap();
        assert_eq!(t.lock().unwrap().log.len(), n + 3);
    }

    #[test]
    fn every_model_has_its_lights() {
        for m in MODELS.iter().filter(|m| !RECEIVERS.contains(&m.product)) {
            let (_, l) = start(m.product, device(true, [0, 0]));
            let n = l.unwrap().spots().len();
            assert!(n > 1 && n < 200, "{}", m.name);
        }
        for d in DEVICES {
            if let Shape::Keys(g) = d.1 {
                let (mut p, _) = keys(g);
                let n = p.len();
                p.sort();
                p.dedup();
                assert_eq!(p.len(), n, "a place twice on {:04X}", d.0);
            }
        }
    }
}
