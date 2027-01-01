//! Made-up memory on a made-up bus. Anything that isn't a light chip ends the test when it is written to.

use super::*;
use crate::smbus::{Bus, BusInfo, BusKind};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Ene {
    chosen: u16,
    memory: BTreeMap<u16, u8>,
    saved: bool,
    writes: usize,
}

impl Ene {
    fn new(name: &str, lights: u8) -> Self {
        let mut memory: BTreeMap<u16, u8> = name.bytes().enumerate().map(|(i, b)| (NAME + i as u16, b)).collect();
        memory.insert(TABLE + 2, lights);
        Self { chosen: 0, memory, saved: false, writes: 0 }
    }
    fn colors(&self, from: u16, n: u16) -> Vec<u8> {
        (from..from + n).map(|r| self.memory.get(&r).copied().unwrap_or(0)).collect()
    }
    fn put(&mut self, data: &[u8]) {
        for (i, &b) in data.iter().enumerate() {
            let r = self.chosen + i as u16;
            self.saved |= r == APPLY && b != 1;
            self.memory.insert(r, b);
            self.writes += 1;
        }
    }
}

#[derive(Default)]
struct Board {
    chips: BTreeMap<u8, Ene>,
    asked: Vec<u8>,
    /// Every one of these from now on goes wrong, 0 for the next.
    fails_in: Option<usize>,
    told: usize,
}

struct Wires(Arc<Mutex<Board>>, BusInfo);

impl Wires {
    fn write(&self, at: u8, f: impl FnOnce(&mut Ene)) -> Result<(), i32> {
        let mut b = self.0.lock().unwrap();
        assert!((0x70..=0x76).contains(&at), "{at:02X} was written to");
        b.told += 1;
        match &mut b.fails_in {
            Some(0) => return Err(-1),
            Some(n) => *n -= 1,
            None => {}
        }
        f(b.chips.get_mut(&at).expect("nobody there was written to"));
        Ok(())
    }
}

impl Bus for Wires {
    fn info(&self) -> &BusInfo {
        &self.1
    }
    fn read_byte_data(&mut self, at: u8, reg: u8) -> Result<u8, i32> {
        let mut b = self.0.lock().unwrap();
        assert!((0x70..=0x77).contains(&at), "{at:02X} was asked");
        b.asked.push(at);
        let c = b.chips.get(&at).ok_or(-1)?;
        Ok(match reg {
            0xA0..=0xAF => reg - 0xA0,
            0x81 => c.memory.get(&c.chosen).copied().unwrap_or(0),
            _ => 0xFF,
        })
    }
    fn write_word_data(&mut self, at: u8, reg: u8, val: u16) -> Result<(), i32> {
        assert_eq!(reg, 0);
        self.write(at, |c| c.chosen = val.swap_bytes())
    }
    fn write_byte_data(&mut self, at: u8, reg: u8, val: u8) -> Result<(), i32> {
        assert_eq!(reg, 1);
        self.write(at, |c| c.put(&[val]))
    }
    fn write_block_data(&mut self, at: u8, reg: u8, data: &[u8]) -> Result<(), i32> {
        assert!(reg == 3 && data.len() <= 3);
        self.write(at, |c| c.put(data))
    }
    fn write_quick(&mut self, _: u8) -> Result<(), i32> {
        panic!("never")
    }
    fn read_byte(&mut self, _: u8) -> Result<u8, i32> {
        panic!("never")
    }
    fn read_word_data(&mut self, _: u8, _: u8) -> Result<u16, i32> {
        panic!("never")
    }
    fn write_i2c_block(&mut self, _: u8, _: u8, _: &[u8]) -> Result<(), i32> {
        panic!("never")
    }
    fn read_i2c_block(&mut self, _: u8, _: u8, _: usize) -> Result<Vec<u8>, i32> {
        panic!("never")
    }
    fn i2c_write(&mut self, _: u8, _: &[u8]) -> Result<(), i32> {
        panic!("never")
    }
    fn i2c_read(&mut self, _: u8, _: usize) -> Result<Vec<u8>, i32> {
        panic!("never")
    }
}

fn board(chips: &[(u8, Ene)]) -> (Arc<Mutex<Board>>, SharedBus) {
    let b = Arc::new(Mutex::new(Board { chips: chips.iter().cloned().collect(), ..Board::default() }));
    let info = BusInfo { name: "made up".into(), kind: BusKind::System, vendor: 0, device: 0, sub_vendor: 0, sub_device: 0, port: 0 };
    (b.clone(), Arc::new(Mutex::new(Box::new(Wires(b, info)))))
}

fn trident(lights: u8) -> Ene {
    Ene::new("AUDA0-E6K5-0101", lights)
}

#[test]
fn looking_writes_nothing() {
    let (b, bus) = board(&[(0x71, trident(8)), (0x73, trident(8))]);
    assert_eq!(look(&bus), (vec![0x71, 0x73], false));
    assert_eq!(b.lock().unwrap().told, 0);
}

#[test]
fn two_sticks_light_up_and_get_their_own_effect_back() {
    let (b, bus) = board(&[(0x71, trident(8)), (0x73, trident(8))]);
    let (mut m, found) = Memory::open(&bus);
    assert_eq!(found.sticks, [(0x71, "AUDA0-E6K5-0101".to_string(), 8), (0x73, "AUDA0-E6K5-0101".to_string(), 8)]);
    assert_eq!((m.spots().len(), found.together, found.strange.len()), (16, false, 0));
    // Asking what they are changed nothing in them.
    assert!(b.lock().unwrap().chips.values().all(|c| c.writes == 0));
    let mut picture = vec![[200, 10, 90]; 16];
    picture[15] = [1, 2, 3];
    m.show(&picture).unwrap();
    {
        let b = b.lock().unwrap();
        assert_eq!(b.chips[&0x71].colors(COLORS, 24), [200, 90, 10].repeat(8));
        assert_eq!(b.chips[&0x73].colors(COLORS + 21, 3), [1, 3, 2]);
        assert!(b.chips.values().all(|c| c.memory[&DIRECT] == 1 && c.memory[&APPLY] == 1 && c.chosen != APPLY));
    }
    // The same picture again costs nothing.
    let told = b.lock().unwrap().told;
    m.show(&picture).unwrap();
    assert_eq!(b.lock().unwrap().told, told);
    // Too few and too many colors.
    m.show(&[]).unwrap();
    m.show(&vec![[255; 3]; 500]).unwrap();
    m.release().unwrap();
    let b = b.lock().unwrap();
    assert!(b.chips.values().all(|c| c.memory[&DIRECT] == 0 && !c.saved && c.chosen != APPLY));
}

#[test]
fn who_isnt_known_for_sure_is_left_alone() {
    let mut micron = trident(8);
    for (i, c) in b"Micron".iter().enumerate() {
        micron.memory.insert(MICRON + i as u16, *c);
    }
    let (b, bus) = board(&[(0x70, micron), (0x71, Ene::new("AUMA0-E6K5-0107", 8)), (0x72, trident(0)), (0x73, trident(11)), (0x74, Ene::new("", 8)), (0x75, Ene::new("DIMM_LED-0102", 6)), (0x77, trident(8))]);
    let (mut m, found) = Memory::open(&bus);
    assert!(found.sticks.is_empty() && found.together, "{found:?}");
    assert_eq!(found.strange.len(), 6);
    m.show(&[[255; 3]; 50]).unwrap();
    m.release().unwrap();
    assert!(b.lock().unwrap().chips.values().all(|c| c.writes == 0));
}

#[test]
fn nothing_but_colors_and_the_switch_can_be_written() {
    for (register, data, yes) in [
        (APPLY, &[0xAA][..], false),
        (APPLY, &[1], true),
        (APPLY, &[1, 1], false),
        (0x809F, &[1], false),
        (DIRECT, &[2], false),
        (DIRECT, &[1, 1], false),
        (0x801F, &[1, 1, 1], false),
        (0x800E, &[1], true),
        (0x800F, &[1], false),
        (0x80F8, &[1], false),
        (0x80F9, &[0xA0], false),
        (TABLE + 2, &[1], false),
        (NAME, &[1], false),
        (0x8021, &[1], false),
        (COLORS + 27, &[1, 2, 3], true),
        (COLORS + 28, &[1, 2, 3], false),
        (0xFFFF, &[1], false),
    ] {
        assert_eq!(Chip::allowed(register, data), yes, "{register:04X} {data:02X?}");
    }
    let (b, bus) = board(&[(0x71, trident(8)), (0x77, trident(8))]);
    assert!(Chip::at(&bus, 0x77).is_none() && Chip::at(&bus, 0x51).is_none() && Chip::at(&bus, 0x49).is_none());
    assert!(Chip::at(&bus, 0x71).unwrap().write(APPLY, &[0xAA]).is_err());
    assert_eq!(b.lock().unwrap().told, 0);
}

/// The bus gives up at any point, for good: no value lands in a place it wasn't meant for.
#[test]
fn a_bus_that_fails_halfway_harms_nothing() {
    for n in 0..120 {
        let (b, bus) = board(&[(0x71, trident(8)), (0x73, trident(8))]);
        let (mut m, _) = Memory::open(&bus);
        b.lock().unwrap().fails_in = Some(n);
        // AA is the color that would save if it went astray.
        let _ = m.show(&[[0xAA; 3]; 16]);
        let _ = m.release();
        b.lock().unwrap().fails_in = None;
        m.show(&[[0xAA; 3]; 16]).unwrap();
        m.release().unwrap();
        let b = b.lock().unwrap();
        for c in b.chips.values() {
            assert!(!c.saved, "saved after {n}");
            assert!(c.memory.keys().all(|r| [DIRECT, APPLY, TABLE + 2].contains(r) || (NAME..NAME + 16).contains(r) || (COLORS..COLORS + 24).contains(r)), "astray after {n}");
        }
    }
}
