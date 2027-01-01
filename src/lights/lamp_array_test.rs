use super::*;
use std::{cell::RefCell, rc::Rc};

/// A descriptor in the shape the standard describes, built here piece by piece.
fn descriptor(room: u8, range: bool) -> Vec<u8> {
    let mut d = vec![0x05, 0x59, 0x09, 0x01, 0xA1, 0x01];
    let mut report = |id: u8, usage: u8, parts: &[(&[u8], u8, u8, u8)]| {
        d.extend([0x85, id, 0x09, usage, 0xA1, 0x02]);
        for (usages, size, count, flags) in parts {
            usages.iter().for_each(|u| d.extend([0x09, *u]));
            d.extend([0x75, *size, 0x95, *count, 0xB1, *flags]);
        }
        d.push(0xC0);
    };
    report(1, 0x02, &[(&[0x03], 16, 1, 2), (&[0x04, 0x05, 0x06, 0x07, 0x08], 32, 5, 2)]);
    report(2, 0x20, &[(&[0x21], 16, 1, 2)]);
    report(3, 0x22, &[(&[0x21], 16, 1, 2), (&[0x23, 0x24, 0x25, 0x27, 0x26], 32, 5, 2), (&[0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D], 8, 6, 2)]);
    let channels: Vec<u8> = (0..room).flat_map(|_| [0x51, 0x52, 0x53, 0x54]).collect();
    report(4, 0x50, &[(&[0x03], 8, 1, 2), (&[0x55], 1, 1, 2), (&[], 7, 1, 3), (&[0x21], 16, room, 2), (&channels, 8, room * 4, 2)]);
    if range {
        report(5, 0x60, &[(&[0x55], 1, 1, 2), (&[], 7, 1, 3), (&[0x61, 0x62], 16, 2, 2), (&[0x51, 0x52, 0x53, 0x54], 8, 4, 2)]);
    }
    report(6, 0x70, &[(&[0x71], 1, 1, 2), (&[], 7, 1, 3)]);
    d.push(0xC0);
    d
}

/// A made-up keyboard. It keeps what it is told apart from what it shows, as real ones do.
#[derive(Default)]
struct Keyboard {
    lamps: u16,
    next: u16,
    stuck: bool,
    own_light: bool,
    waiting: Vec<[u8; 4]>,
    shown: Vec<[u8; 4]>,
    messages: usize,
    unplugged: bool,
}
struct Line(Rc<RefCell<Keyboard>>);

impl Wire for Line {
    fn get_feature(&mut self, id: u8, _: usize) -> Result<Vec<u8>, String> {
        let mut k = self.0.borrow_mut();
        if k.unplugged {
            return Err("gone".into());
        }
        let mut r = vec![id];
        match id {
            1 => {
                r.extend(k.lamps.to_le_bytes());
                for v in [400_000u32, 100_000, 30_000, 1, 33_000] {
                    r.extend(v.to_le_bytes());
                }
            }
            3 => {
                r.extend(k.next.to_le_bytes());
                for v in [k.next as u32 * 20_000, 50_000, 0, 1000, 1] {
                    r.extend(v.to_le_bytes());
                }
                r.extend([255, 255, 15, 1, 1, 0]);
                if !k.stuck {
                    k.next = (k.next + 1) % k.lamps;
                }
            }
            _ => return Err("can't be read".into()),
        }
        Ok(r)
    }
    fn set_feature(&mut self, r: &[u8]) -> Result<(), String> {
        let mut k = self.0.borrow_mut();
        if k.unplugged {
            return Err("gone".into());
        }
        k.messages += 1;
        let id = |i: usize| u16::from_le_bytes([r[i], r[i + 1]]) as usize;
        match r[0] {
            2 => k.next = id(1) as u16,
            4 => {
                let room = (r.len() - 3) / 6;
                for n in 0..r[1] as usize {
                    let at = 3 + room * 2 + n * 4;
                    k.waiting[id(3 + n * 2)] = r[at..at + 4].try_into().unwrap();
                }
                if r[2] & 1 == 1 {
                    k.shown = k.waiting.clone();
                }
            }
            5 => {
                (id(2)..=id(4)).for_each(|n| k.waiting[n] = r[6..10].try_into().unwrap());
                k.shown = k.waiting.clone();
            }
            6 => k.own_light = r[1] & 1 == 1,
            _ => panic!("a message no one knows: {r:?}"),
        }
        Ok(())
    }
}

/// Answers everything, always with nonsense, sometimes too short.
struct Babble(u32);
impl Wire for Babble {
    fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, String> {
        let mut r = vec![id];
        r.extend((1..len).map(|_| {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 24) as u8 & if self.0 & 0x300 == 0 { 0xFF } else { 1 }
        }));
        r.truncate(1 + (self.0 >> 8) as usize % (len * 4));
        Ok(r)
    }
    fn set_feature(&mut self, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

fn keyboard(lamps: u16) -> Rc<RefCell<Keyboard>> {
    let n = lamps as usize;
    Rc::new(RefCell::new(Keyboard { lamps, next: 7 % lamps.max(1), own_light: true, waiting: vec![[9; 4]; n], shown: vec![[9; 4]; n], ..Default::default() }))
}

#[test]
fn it_learns_everything_from_the_device() {
    let k = keyboard(20);
    let a = LampArray::open(Line(k.clone()), &descriptor(8, true)).unwrap();
    assert_eq!(a.lamps.len(), 20);
    assert_eq!((a.lamps[0].u, a.lamps[10].u, a.lamps[3].v), (0.0, 0.5, 0.5));
    assert_eq!(a.interval, Duration::from_micros(33_000));
    drop(a);
    assert!(k.borrow().own_light && k.borrow().shown.iter().all(|c| *c == [9; 4]), "looking changes nothing");
}

#[test]
fn every_lamp_gets_its_own_color_and_all_change_at_once() {
    let k = keyboard(20);
    let mut a = LampArray::open(Line(k.clone()), &descriptor(8, true)).unwrap();
    let colors: Vec<[u8; 3]> = (0..20).map(|i| [i * 10, 255 - i, 255]).collect();
    let before = k.borrow().messages;
    a.show(&colors).unwrap();
    let want: Vec<[u8; 4]> = colors.iter().map(|c| [c[0], c[1], 15, 1]).collect();       // blue has only 15 steps here
    assert_eq!(k.borrow().shown, want);
    assert!(!k.borrow().own_light);
    assert_eq!(k.borrow().messages - before, 1 + 3, "taken over once, then 8 + 8 + 4");
    a.show(&colors[..5]).unwrap();
    assert_eq!(k.borrow().shown[5..], [[0; 4]; 15], "lamps without a color are dark");
}

#[test]
fn one_color_is_one_message() {
    let k = keyboard(104);
    let mut a = LampArray::open(Line(k.clone()), &descriptor(8, true)).unwrap();
    a.show(&[[255, 0, 0]; 104]).unwrap();
    let before = k.borrow().messages;
    a.show(&[[0, 255, 0]; 104]).unwrap();
    assert_eq!(k.borrow().messages - before, 1);
    assert!(k.borrow().shown.iter().all(|c| *c == [0, 255, 0, 1]));
    assert!(!a.ready(), "it says it wants 33 ms");
}

#[test]
fn a_device_without_that_message_gets_the_others() {
    let k = keyboard(9);
    let mut a = LampArray::open(Line(k.clone()), &descriptor(4, false)).unwrap();
    a.show(&[[0, 0, 255]; 9]).unwrap();
    assert!(k.borrow().shown.iter().all(|c| *c == [0, 0, 15, 1]));
}

#[test]
fn letting_go_brings_its_own_light_back() {
    let k = keyboard(3);
    let mut a = LampArray::open(Line(k.clone()), &descriptor(8, true)).unwrap();
    a.show(&[[1, 2, 3]; 3]).unwrap();
    drop(a);
    assert!(k.borrow().own_light);
}

#[test]
fn a_device_that_does_not_count_on_is_asked_each_time() {
    let k = keyboard(6);
    k.borrow_mut().stuck = true;
    assert_eq!(LampArray::open(Line(k), &descriptor(8, true)).unwrap().lamps[5].u, 0.25);
}

#[test]
fn strange_devices_are_refused_and_none_breaks_it() {
    for lamps in [0, 5000] {
        assert!(LampArray::open(Line(keyboard(lamps)), &descriptor(8, true)).is_err());
    }
    let k = keyboard(5);
    let mut a = LampArray::open(Line(k.clone()), &descriptor(8, true)).unwrap();
    k.borrow_mut().unplugged = true;
    assert!(a.show(&[[1; 3]; 5]).is_err());
    let good = descriptor(8, true);
    assert!(is_one(&good) && !is_one(&[]) && !is_one(&good[..good.len() / 2]));
    // Every byte of the description wrong in turn: refused or understood, never a crash or a hang.
    for i in 0..good.len() {
        for v in [0x00, 0x7F, 0x80, 0xFE, 0xFF, good[i] ^ 1] {
            let mut d = good.clone();
            d[i] = v;
            for seed in 0..4 {
                if let Ok(mut a) = LampArray::open(Babble(seed), &d) {
                    let _ = a.show(&[[1, 2, 3], [200, 0, 9]]);
                }
            }
        }
    }
}
