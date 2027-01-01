//! Every driver against a made-up twin of its device, which keeps what it was told.

use super::known::{Driver, Found, Seen, open, sort};
use super::*;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Twin {
    /// Everything that was written to it, feature messages included.
    log: Vec<Vec<u8>>,
    answers: VecDeque<Vec<u8>>,
    /// What lights up, by channel.
    lit: BTreeMap<u8, Vec<u8>>,
    waiting: BTreeMap<u8, Vec<u8>>,
    asked: u8,
    gone: bool,
    /// Answers this to everything instead of something sensible.
    babble: Option<Vec<u8>>,
}

type Shared = Arc<Mutex<Twin>>;
struct Line(Shared, fn(&mut Twin, &[u8]));

impl Wire for Line {
    fn set_feature(&mut self, m: &[u8]) -> Result<(), String> {
        self.write(m)
    }
    fn write(&mut self, m: &[u8]) -> Result<(), String> {
        let mut t = self.0.lock().unwrap();
        if t.gone {
            return Err("unplugged".into());
        }
        t.log.push(m.to_vec());
        match t.babble.clone() {
            Some(b) => t.answers.push_back(b),
            None => self.1(&mut t, m),
        }
        Ok(())
    }
    fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.lock().unwrap().answers.pop_front())
    }
}

/// A board with 5 lights of its own and 3 headers, as its firmware tells it.
fn aura(t: &mut Twin, m: &[u8]) {
    assert_eq!((m.len(), m[0]), (65, 0xEC));
    let mut a = vec![0; 65];
    a[0] = 0xEC;
    match m[1] {
        0xB0 => {
            a[1] = 0x30;
            (a[4 + 0x02], a[4 + 0x1B], a[4 + 0x1D]) = (3, 5, 2);
            t.answers.push_back(a);
        }
        0x31 => t.asked = m[2],
        0xB1 => {
            a[1] = 0x31;
            a[2] = t.asked;
            (a[3], a[5]) = match t.asked {
                c @ 0..=2 => (0x10 | c, 5),
                c @ 3..=5 => (0x20 | (c - 3), 120),
                _ => (0, 0),
            };
            t.answers.push_back(a);
        }
        0x40 => {
            let (channel, first, n) = (m[2] & 0x0F, m[3] as usize, m[4] as usize);
            assert!(n <= 20 && m[2] & 0x70 == 0);
            let w = t.waiting.entry(channel).or_default();
            assert_eq!(w.len(), first * 3, "parts come in order and without holes");
            w.extend(&m[5..5 + 3 * n]);
            if m[2] & 0x80 != 0 {
                let w = t.waiting.remove(&channel).unwrap();
                t.lit.insert(channel, w);
            }
        }
        0x52 | 0x35 => {}
        other => panic!("message {other:02X} has no business here (3F would wear out the board's memory)"),
    }
}

fn hub(t: &mut Twin, m: &[u8]) {
    assert_eq!(m[0], 0xE0);
    match (m.len(), m[1], m[2]) {
        (65, 0x10, 0x62) | (65, 0x20..=0x23, 0) => {}
        (65, 0x10, 0x60) => assert!((1..=4).contains(&m[3]) && m[4] == 4),
        (353, r @ 0x30..=0x37, _) => {
            t.waiting.insert(r & 7, m[2..].to_vec());
        }
        (65, r @ 0x10..=0x17, 1) => {
            let w = t.waiting.remove(&(r & 7)).expect("colors first");
            t.lit.insert(r & 7, w);
        }
        other => panic!("the hub doesn't know {other:02X?}"),
    }
}

fn keyboard(t: &mut Twin, m: &[u8]) {
    match m {
        // The older and the newer way, with the command noted down.
        [0, 0xD0, 0xDA, c @ (32 | 33), 0, 0, 0, 0] | [1, 0xD1, 0xDA, c @ (32 | 33), 0, 0, 0, 0] => drop(t.lit.insert(200 + (m[0] == 1) as u8, vec![*c])),
        [0, 0xD0, 0xDA, 11, ..] if m.len() == 257 => drop(t.lit.insert(0, m[4..].to_vec())),
        [_, 0xD1, 0xDA, 11, ..] if m.len() >= 256 => drop(t.lit.insert(0, m[4..].to_vec())),
        _ => panic!("the keyboard doesn't know {:02X?}", &m[..8]),
    }
}

fn plug(driver: Driver, product: u16, how: fn(&mut Twin, &[u8]), babble: Option<Vec<u8>>, about: &[u8]) -> (Shared, Result<Box<dyn Light>, String>) {
    let twin: Shared = Arc::new(Mutex::new(Twin { babble, ..Default::default() }));
    let found = Found { name: "x".into(), driver, seen: Seen { product, ..Default::default() } };
    let light = open(&found, Box::new(Line(twin.clone(), how)), about);
    (twin, light)
}

/// A different color for every light.
fn many(n: usize) -> Vec<Color> {
    (0..n).map(|i| [i as u8, (i >> 8) as u8 + 1, 7]).collect()
}

fn lit(t: &Shared, channel: u8) -> Vec<Color> {
    t.lock().unwrap().lit[&channel].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

#[test]
fn the_board_lights_up_part_by_part() {
    let (t, light) = plug(Driver::AsusAura, 0x19AF, aura, None, &[]);
    let mut light = light.unwrap();
    let zones: Vec<(String, usize, usize)> = light.zones().iter().map(|z| (z.name.clone(), z.count, z.most)).collect();
    assert_eq!(zones[0], ("Board".into(), 5, 5));
    assert_eq!(zones[1..], [1, 2, 3].map(|n| (format!("Header {n}"), 60, 120)));
    set_counts(&mut *light, &[5, 45, 0, 999]);
    let n = light.spots().len();
    assert_eq!(n, 5 + 45 + 120);
    let c = many(n);
    light.show(&c).unwrap();
    assert_eq!((lit(&t, 4), lit(&t, 0), lit(&t, 2)), (c[..5].to_vec(), c[5..50].to_vec(), c[50..].to_vec()));
    assert!(!t.lock().unwrap().lit.contains_key(&1), "an empty header is left alone");
    // All six effect channels were handed over to us.
    let direct: Vec<u8> = t.lock().unwrap().log.iter().filter(|m| m[1] == 0x35).map(|m| m[2]).collect();
    assert_eq!(direct, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn the_hub_gets_red_blue_green_and_never_too_much() {
    let (t, light) = plug(Driver::SlInfinity, 0xA102, hub, None, &[]);
    let mut light = light.unwrap();
    set_counts(&mut *light, &[33, 0, 64, 9999]);
    let counts: Vec<usize> = light.zones().iter().map(|z| z.count).collect();
    assert_eq!(counts, [64, 0, 64, 192], "whole fans, and not more than six");
    let spots = light.spots();
    let n = spots.len();
    assert_eq!(n, 320);
    assert!(spots.iter().all(|(u, v)| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v)));
    light.show(&vec![[200, 10, 30]; n]).unwrap();
    assert_eq!(lit(&t, 0)[31..33], [[200, 30, 10], [0, 0, 0]]);
    assert!(!t.lock().unwrap().lit.contains_key(&2), "an empty port is left alone");
    // Every light where it belongs: middle and edge of each port.
    let c = many(n);
    light.show(&c).unwrap();
    for (row, from) in [(0, 0), (1, 32), (4, 64), (5, 96), (6, 128), (7, 224)] {
        let [r, g, b] = c[from];
        assert_eq!(lit(&t, row)[0], [r, b, g], "row {row}");
    }
    light.show(&vec![[255; 3]; n]).unwrap();
    for row in [0, 1, 7] {
        assert!(lit(&t, row).iter().all(|c| c.iter().map(|v| *v as u32).sum::<u32>() <= 460));
    }
    // A picture that stays the same isn't sent again and again.
    let before = t.lock().unwrap().log.len();
    for _ in 0..20 {
        light.show(&vec![[255; 3]; n]).unwrap();
    }
    assert!(t.lock().unwrap().log.len() - before <= 12, "only the reminders");
}

#[test]
fn fans_get_their_speed_port_by_port_and_never_stand_still() {
    for (ask, byte) in [(50.0, 54), (100.0, 100), (0.0, 27), (-5.0, 27), (900.0, 100), (f32::NAN, 100)] {
        let (t, light) = plug(Driver::SlInfinity, 0xA102, hub, None, &[]);
        let mut light = light.unwrap();
        let end = std::time::Instant::now() + Duration::from_millis(1700);
        while std::time::Instant::now() < end && t.lock().unwrap().log.len() < 8 {
            light.fans(ask).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        let log: Vec<Vec<u8>> = t.lock().unwrap().log.iter().map(|m| m[1..4].to_vec()).collect();
        let want: Vec<Vec<u8>> = (0..4u8).flat_map(|p| [vec![0x10, 0x62, 0x10 << p], vec![0x20 + p, 0, byte]]).collect();
        assert_eq!(log, want, "{ask} %");
        light.fans_to_board().unwrap();
        let back: Vec<u8> = t.lock().unwrap().log[8..].iter().map(|m| m[3]).collect();
        assert_eq!(back, [0x11, 0x22, 0x44, 0x88]);
    }
}

/// A description with one message of each of these lengths (number, bytes after the number).
fn messages(all: &[(u8, u16)]) -> Vec<u8> {
    let mut d = vec![0x06, 0x55, 0xFF, 0x09, 0x01, 0xA1, 0x01];
    for (id, len) in all {
        d.extend([0x85, *id, 0x09, 0x01, 0x75, 0x08, 0x96]);
        d.extend(len.to_le_bytes());
        d.extend([0x91, 0x02]);
    }
    d.push(0xC0);
    d
}

#[test]
fn every_key_of_both_kinds_of_wooting() {
    let some = messages(&[(1, 32), (2, 62), (3, 254), (4, 2046), (5, 510)]);
    let cases: [(u16, bool, (usize, usize), &[u8], (u8, usize)); 7] = [
        (0x1402, true, (6, 17), &some, (5, 511)),
        (0x1402, true, (6, 17), &messages(&[(1, 32), (4, 2045)]), (4, 2046)),
        (0x1402, true, (6, 17), &[], (4, 2046)),
        (0x1400, false, (6, 17), &[], (0, 257)),
        (0x1321, true, (5, 14), &some, (5, 511)),
        (0x1210, false, (6, 21), &[], (0, 257)),
        (0x1510, true, (5, 7), &[0xFF; 300], (4, 2046)),
    ];
    for (product, newer, size, about, message) in cases {
        let (t, light) = plug(Driver::Wooting { newer }, product, keyboard, None, about);
        let mut light = light.unwrap();
        let spots = light.spots();
        assert_eq!(spots.len(), size.0 * size.1);
        let mut c = vec![[0; 3]; spots.len()];
        // Row 3, place 2 in full red; the last place in white.
        c[2 * size.1 + 1] = [255, 0, 0];
        *c.last_mut().unwrap() = [255; 3];
        light.show(&c).unwrap();
        let sent = t.lock().unwrap().log.last().unwrap().clone();
        assert_eq!((sent[0], sent.len()), message);
        let word = |r: usize, k: usize| u16::from_le_bytes([sent[4 + 2 * (r * 21 + k)], sent[5 + 2 * (r * 21 + k)]]);
        assert_eq!((word(2, 1), word(size.0 - 1, size.1 - 1), word(0, 0)), (0xF800, 0xFFFF, 0));
        light.release().unwrap();
        assert_eq!(t.lock().unwrap().log.last().unwrap()[3], 32);
        assert_eq!(t.lock().unwrap().lit[&(200 + newer as u8)], [32], "{product:04X}");
    }
}

#[test]
fn nonsense_and_pulled_plugs_are_faults_and_nothing_worse() {
    for babble in [vec![], vec![0xEC], vec![0xEC, 0x30], vec![0xFF; 65], { let mut v = vec![0; 65]; v[1] = 0x30; v }] {
        assert!(plug(Driver::AsusAura, 0x19AF, aura, Some(babble), &[]).1.is_err());
    }
    for (driver, how) in [(Driver::AsusAura, aura as fn(&mut Twin, &[u8])), (Driver::SlInfinity, hub), (Driver::Wooting { newer: true }, keyboard)] {
        let (t, light) = plug(driver, 0x1402, how, None, &[]);
        let mut light = light.unwrap();
        let n = light.spots().len();
        // Too few, too many and no colors at all.
        for k in [0, 1, n - 1, n, n + 500] {
            light.show(&many(k)).unwrap();
        }
        t.lock().unwrap().gone = true;
        assert!(light.show(&vec![[9; 3]; n]).is_err());
    }
}

fn seen(vendor: u16, product: u16, page: u16, usage: u16, interface: i32, name: &str, serial: &str) -> Seen {
    Seen { vendor, product, page, usage, interface, name: name.into(), serial: serial.into(), path: Default::default() }
}

#[test]
fn a_device_is_found_once_and_strangers_are_named() {
    let all = [
        seen(0x0B05, 0x19AF, 0xFF72, 0xA1, 2, "AURA LED Controller", "a"),
        seen(0x0B05, 0x19AF, 0x0C, 1, 0, "AURA LED Controller", "a"),
        seen(0x0CF2, 0xA102, 0xFF72, 0xA1, 1, "LianLi-SL-infinity-v1.4", ""),
        seen(0x0CF2, 0xA102, 0xFF72, 0xA1, 0, "LianLi-SL-infinity-v1.4", ""),
        seen(0x31E3, 0x1402, 0x01, 6, 0, "Wooting 80HE", "w1"),
        seen(0x31E3, 0x1402, 0xFF55, 1, 3, "Wooting 80HE", "w1"),
        seen(0x31E3, 0x1402, 0x59, 1, 4, "Wooting 80HE", "w1"),
        seen(0x31E3, 0x1400, 0x1337, 1, 3, "Wooting 80HE", "w2"),
        seen(0x1234, 0x0001, 0x59, 1, 0, " Some Lamp ", "s"),
        seen(0x1234, 0x0002, 0x59, 1, 0, "", "s"),
        seen(0x3434, 0x0A06, 0x01, 6, 0, "Keychron K0 Max", ""),
        seen(0x046D, 0xC099, 0x01, 2, 0, "G502 X", ""),
        seen(0x152A, 0x88FA, 0x0C, 1, 0, "Some headphone amplifier", ""),
    ];
    let (found, unknown) = sort(&all);
    let names: Vec<(&str, Driver)> = found.iter().map(|f| (f.name.as_str(), f.driver)).collect();
    assert_eq!(
        names,
        [
            ("ASUS Aura mainboard", Driver::AsusAura),
            ("Lian Li SL Infinity hub", Driver::SlInfinity),
            ("Wooting 80HE", Driver::Wooting { newer: true }),
            ("Wooting 80HE (2)", Driver::Wooting { newer: false }),
            ("Some Lamp", Driver::Standard),
            ("Light", Driver::Standard),
        ]
    );
    assert_eq!(unknown, ["Keychron K0 Max", "Logitech G502 X"]);
}

/// Every model of every maker: silent, babbling, pulled out, too few and too many colors.
#[test]
fn no_model_of_any_maker_falls_over() {
    use super::known::FAMILIES;
    for (family, f) in FAMILIES.iter().enumerate() {
        for (model, m) in f.models.iter().enumerate() {
            assert!(!m.name.is_empty() && m.vendor != 0, "{m:04X?}");
            let s = Seen { vendor: m.vendor, product: m.product, interface: m.interface.unwrap_or(0), page: m.page.unwrap_or(0), usage: m.usage.unwrap_or(0), ..Default::default() };
            let (found, _) = sort(&[s]);
            assert_eq!(found.len(), 1, "{} isn't found", m.name);
            // Another entry with the same numbers would hide it.
            assert_eq!(found[0].driver, Driver::Maker { family, model }, "{} ({:04X}:{:04X}) is taken for {}", m.name, m.vendor, m.product, found[0].name);
            for babble in [None, Some(vec![]), Some(vec![0u8; 65]), Some(vec![0xFF; 65]), Some(vec![0xFF; 1024]), Some((0..=255u8).collect())] {
                let (t, wire) = twin::twin(move |_, _| babble.clone().into_iter().collect());
                let Ok(mut light) = open(&Found { name: "x".into(), driver: Driver::Maker { family, model }, seen: found[0].seen.clone() }, wire, &[]) else { continue };
                let most: Vec<usize> = light.zones().iter().map(|z| z.most).collect();
                set_counts(&mut *light, &most);
                let spots = light.spots();
                assert!(spots.iter().all(|(u, v)| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v)), "{}: a light outside", m.name);
                assert!(spots.len() <= 4096, "{}: {} lights", m.name, spots.len());
                for k in [0, 1, spots.len(), spots.len() + 500] {
                    let _ = light.show(&many(k));
                }
                let _ = light.release();
                t.lock().unwrap().gone = true;
                let _ = light.show(&vec![[9; 3]; spots.len()]);
            }
        }
    }
}

#[test]
fn the_second_line_is_one_of_the_same_device() {
    let at = |serial: &str, page, usage, path: &str| Seen { path: std::ffi::CString::new(path).unwrap(), ..seen(0x046D, 0xC33C, page, usage, 1, "G513", serial) };
    let all = [at("b", 0xFF43, 0x0604, "b4"), at("a", 0xFF43, 0x0602, "a2"), at("a", 0xFF43, 0x0604, "a4")];
    let other = |s: &Seen, usage| s.beside(&all, Some(1), Some(0xFF43), Some(usage)).map(|s| s.path.to_str().unwrap().to_string());
    assert_eq!(other(&all[1], 0x0604).as_deref(), Some("a4"));
    assert_eq!(other(&all[1], 0x0602), None, "not itself");
    assert_eq!(other(&all[0], 0x0602), None, "not its neighbor's");
}

#[test]
fn only_what_somebody_saw_counts_as_tried() {
    let msi = |product| {
        let (found, _) = sort(&[Seen { vendor: 0x1038, product, interface: 0, ..Default::default() }]);
        found[0].driver.tried()
    };
    assert!(msi(0x1167));
    assert!(!msi(0x1122));
}
