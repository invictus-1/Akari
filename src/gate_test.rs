//! A made-up bus with made-up sticks: their light chips at 71 and 73, and their data chips at 51 and 53 that
//! end the test at the first write. Another program uses the same bus in between.

use super::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// A light chip: registers, and the one that is chosen.
#[derive(Clone, Default)]
pub struct Ene {
    pub chosen: u16,
    pub has: BTreeMap<u16, u8>,
    pub saved: bool,
}

impl Ene {
    pub fn new(name: &[u8], lights: u8) -> Self {
        let mut has: BTreeMap<u16, u8> = name.iter().enumerate().map(|(i, &b)| (0x1000 + i as u16, b)).collect();
        has.insert(0x1C02, lights);
        Self { has, ..Default::default() }
    }
    pub fn get(&self, r: u16) -> u8 {
        self.has.get(&r).copied().unwrap_or(0)
    }
    fn put(&mut self, v: u8) {
        self.saved |= self.chosen == 0x80A0 && v == 0xAA;
        self.has.insert(self.chosen, v);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    Error,
    Nobody,
    Wrong(u8),
    /// The lock isn't free, this often.
    Busy(usize),
    Orphaned,
    /// The bus itself can't be used.
    Broken,
    Slept,
    Panic,
}

#[derive(Default)]
pub struct Board {
    pub chips: BTreeMap<u8, Ene>,
    pub held: bool,
    /// Everything that was sent.
    pub sent: Vec<Pass>,
    /// At the how manieth transfer something goes wrong, and what; for the lock, at the how manieth hold. The
    /// PC sleeps before that transfer.
    pub trouble: Option<(usize, Trouble)>,
    pub holds: usize,
    pub happened: bool,
    /// Another program chooses this register in every chip whenever the lock is free.
    pub meddles: Option<u16>,
}

pub struct Made(pub Arc<Mutex<Board>>);

impl Board {
    fn now(&mut self, holding: bool) -> Option<Trouble> {
        let (at, t) = self.trouble?;
        let hit = match t {
            Trouble::Busy(n) => holding && (at..at + n).contains(&self.holds),
            Trouble::Orphaned | Trouble::Broken => holding && at == self.holds,
            Trouble::Slept => false,
            _ => !holding && at == self.sent.len(),
        };
        self.happened |= hit;
        hit.then_some(t)
    }
    fn meddle(&mut self) {
        if let Some(r) = self.meddles {
            self.chips.values_mut().for_each(|c| c.chosen = r);
        }
    }
}

impl Wires for Made {
    fn hold(&mut self) -> Hold {
        let mut b = self.0.lock().unwrap();
        assert!(!b.held, "held twice");
        b.meddle();
        b.holds += 1;
        match b.now(true) {
            Some(Trouble::Busy(_)) => return Hold::Busy,
            Some(Trouble::Orphaned) => return Hold::Orphaned,
            Some(Trouble::Broken) => return Hold::Broken("made up".into()),
            _ => b.held = true,
        }
        Hold::Ours
    }
    fn let_go(&mut self) {
        let mut b = self.0.lock().unwrap();
        assert!(std::mem::take(&mut b.held), "let go twice");
        b.meddle();
    }
    fn send(&mut self, p: &Pass) -> Result<u8, Option<String>> {
        let mut b = self.0.lock().unwrap();
        assert!(b.held, "sent without the lock");
        assert!([0x71, 0x73].contains(&p.at()), "{p:02X?}");
        b.sent.push(*p);
        let trouble = b.now(false);
        match trouble {
            Some(Trouble::Error) => return Err(Some("made up".into())),
            Some(Trouble::Nobody) => return Err(None),
            Some(Trouble::Panic) => {
                drop(b);
                panic!("made up")
            }
            _ => {}
        }
        let c = b.chips.get_mut(&p.at()).ok_or(None)?;
        let answer = match p.what() {
            What::Read(r @ 0xA0..=0xAF) => r - 0xA0,
            What::Read(0x81) => c.get(c.chosen),
            What::Word(0, v) => {
                c.chosen = v.swap_bytes();
                0
            }
            What::Byte(1, v) => {
                c.put(v);
                0
            }
            w => panic!("the chip doesn't know {w:02X?}"),
        };
        Ok(if let Some(Trouble::Wrong(x)) = trouble { answer ^ x } else { answer })
    }
    fn slept(&mut self) -> bool {
        let mut b = self.0.lock().unwrap();
        matches!(b.trouble, Some((at, Trouble::Slept)) if b.sent.len() + 1 >= at) && {
            b.happened = true;
            true
        }
    }
    fn rest(&mut self) {}
}

pub fn board() -> (Arc<Mutex<Board>>, Gate<Made>) {
    let b = Arc::new(Mutex::new(Board { chips: [0x71, 0x73].map(|a| (a, Ene::new(CHIP, 8))).into(), ..Default::default() }));
    (b.clone(), Gate::new(Made(b)))
}

/// Every address, every command and every value, in every state: what gets through is written down here a
/// second time, number by number.
#[test]
fn nothing_else_gets_through() {
    let names: Vec<u16> = (0x1000..=0x100F).chain([0x1C02]).collect();
    let colors: Vec<u16> = (0x8100..=0x8117).collect();
    let (mut yes, mut asked) = (0u64, 0u64);
    for sure in [Sure::Nothing, Sure::Maker, Sure::Chip] {
        for at in 0..=255u8 {
            let here = at == 0x71 || at == 0x73;
            for c in 0..=255u8 {
                for chosen in [None, Some(0x1000), Some(0x100F), Some(0x1010), Some(0x1C02), Some(0x1C03), Some(0x8020), Some(0x8021), Some(0x802F), Some(0x80A0), Some(0x80F8), Some(0x80F9), Some(0x8100), Some(0x8117), Some(0x8118)] {
                    let fine = here && ((0xA0..=0xAF).contains(&c) || (c == 0x81 && sure != Sure::Nothing && chosen.is_some_and(|r| names.contains(&r))));
                    assert_eq!(permitted(at, What::Read(c), sure, chosen), fine, "read {at:02X} {c:02X} {sure:?} {chosen:04X?}");
                    (asked, yes) = (asked + 1, yes + fine as u64);
                    for v in [0, 1, 2, 7, 0x55, 0xA9, 0xAA, 0xAB, 0xFF] {
                        let fine = here
                            && c == 1
                            && sure == Sure::Chip
                            && match chosen {
                                Some(0x8020) => v == 0 || v == 1,
                                Some(0x802F) => v == 1,
                                Some(r) => colors.contains(&r) && v != 0xAA,
                                None => false,
                            };
                        assert_eq!(permitted(at, What::Byte(c, v), sure, chosen), fine, "byte {at:02X} {c:02X} {v:02X} {sure:?} {chosen:04X?}");
                        (asked, yes) = (asked + 1, yes + fine as u64);
                    }
                }
            }
            for c in [0, 1, 3, 0x0B, 0x1A, 0x80, 0x81, 0xA0, 0xFF] {
                for r in 0..=0xFFFFu16 {
                    let fine = here && c == 0 && ((names.contains(&r) && sure != Sure::Nothing) || (sure == Sure::Chip && (colors.contains(&r) || r == 0x8020 || r == 0x802F)));
                    // The chip wants the high byte first, the bus sends the low one first.
                    assert_eq!(permitted(at, What::Word(c, r.rotate_left(8)), sure, None), fine, "word {at:02X} {c:02X} {r:04X} {sure:?}");
                    (asked, yes) = (asked + 1, yes + fine as u64);
                }
            }
        }
    }
    assert!(yes > 0 && asked > 400_000_000, "{yes} of {asked}");
}

/// The data chips and power supplies, and the value that saves: refused before anything is sent, and the gate
/// stays shut.
#[test]
fn the_forbidden_is_refused_and_shuts_the_gate() {
    for (at, what) in [
        (0x51, What::Read(0x31)),
        (0x51, What::Byte(0x0B, 0)),
        (0x53, What::Byte(0x80, 1)),
        (0x49, What::Byte(0x01, 1)),
        (0x77, What::Word(0x00, 0xF880)),
        (0x71, What::Word(0x00, 0xF980)),
        (0x71, What::Word(0x00, 0xA080)),
        (0x71, What::Word(0x03, 0)),
        (0x71, What::Byte(0x01, 0xAA)),
    ] {
        let (b, mut g) = board();
        assert!(g.look(0x71).unwrap());
        g.identify(0x71).unwrap();
        let before = b.lock().unwrap().sent.len();
        assert!(matches!(g.send(at, &[what]), Err(Fault::Shut(_))), "{at:02X} {what:02X?}");
        // Also as the second of two: the first isn't sent either.
        assert!(g.color(0x71, 0, 1).is_err() && g.direct(0x71, false).is_err() && g.look(0x73).is_err() && g.shut().is_some());
        assert_eq!(b.lock().unwrap().sent.len(), before);
    }
    let (b, mut g) = board();
    g.look(0x71).unwrap();
    g.identify(0x71).unwrap();
    let before = b.lock().unwrap().sent.len();
    assert!(g.write(0x71, 0x80A0, 0xAA).is_err());
    assert_eq!(b.lock().unwrap().sent.len(), before);
    for byte in [24, 25, 1000, 0x7F01, 0xFFFF, 0x1_0000, usize::MAX] {
        let (b, mut g) = board();
        g.look(0x71).unwrap();
        g.identify(0x71).unwrap();
        let before = b.lock().unwrap().sent.len();
        assert!(g.color(0x71, byte, 1).is_err(), "{byte}");
        assert_eq!(b.lock().unwrap().sent.len(), before);
    }
}

#[test]
fn nothing_is_written_before_it_is_known_who_is_there() {
    let (b, mut g) = board();
    assert!(g.color(0x71, 0, 1).is_err());
    assert!(b.lock().unwrap().sent.is_empty());
    let (b, mut g) = board();
    assert!(g.identify(0x71).is_err());
    assert!(b.lock().unwrap().sent.is_empty());
    // One stick says nothing about the other.
    let (b, mut g) = board();
    g.look(0x71).unwrap();
    g.identify(0x71).unwrap();
    let before = b.lock().unwrap().sent.len();
    assert!(g.color(0x73, 0, 1).is_err());
    assert_eq!(b.lock().unwrap().sent.len(), before);
}

/// Another program moves the chosen register whenever it can, to the worst place. Each time ours is chosen
/// anew under the same hold.
#[test]
fn another_program_that_takes_turns_does_no_harm() {
    for worst in [0x80A0, 0x80F9, 0x8020, 0x1000] {
        let (b, mut g) = board();
        b.lock().unwrap().meddles = Some(worst);
        g.look(0x71).unwrap();
        g.identify(0x71).unwrap();
        for i in 0..24 {
            g.color(0x71, i, 0xA8 + i as u8 % 5).unwrap();
        }
        g.direct(0x71, true).unwrap();
        let b = b.lock().unwrap();
        let c = &b.chips[&0x71];
        assert!((0..24).all(|i| c.get(0x8100 + i) == [0xA8, 0xA9, 0xAB, 0xAB, 0xAC][i as usize % 5]), "{:?}", c.has);
        assert!(c.get(0x8020) == 1 && c.get(0x802F) == 1 && !c.has.contains_key(&0x80A0) && !c.saved && !c.has.contains_key(&0x80F9) && c.get(0x1000) == b'A');
    }
}

/// And one that ignores the lock: the controller has one set of boxes for all programs (address with
/// direction, command, kind, value), and two that fill them at the same moment can mix. Each of our four
/// kinds of transfer can then spoil somebody's write to a data chip, the looking too. Nothing in our code
/// prevents that, only that everybody takes the lock. This test is here so that nobody forgets it.
#[test]
fn a_program_that_ignores_the_lock_stays_a_danger() {
    let (b, mut g) = board();
    g.look(0x71).unwrap();
    let looked = b.lock().unwrap().sent.len();
    g.identify(0x71).unwrap();
    g.color(0x71, 0, 9).unwrap();
    // Theirs: page 0 of the stick at 51.
    let (command, value) = (0x0B, 0u16);
    let mut spoiled = std::collections::BTreeSet::new();
    for (i, p) in b.lock().unwrap().sent.iter().enumerate() {
        let ours = match p.what() {
            What::Read(c) => (c, None),
            What::Byte(c, v) => (c, Some(v as u16)),
            What::Word(c, v) => (c, Some(v)),
        };
        // Their address and "write", with our command or our value.
        if ours.0 != command || ours.1.is_some_and(|v| v != value) {
            spoiled.insert(match p.what() {
                What::Read(0xA0..=0xAF) => {
                    assert!(i < looked && ours.0 >= 0x80, "a command from 80 on is stored data");
                    "look"
                }
                What::Read(_) => "read",
                What::Byte(..) => "set",
                What::Word(..) => "choose",
            });
        }
    }
    assert_eq!(spoiled.into_iter().collect::<Vec<_>>(), ["choose", "look", "read", "set"]);
}

/// Something of ours breaks down in the middle: the lock is free again.
#[test]
fn a_panic_lets_the_lock_go() {
    let (b, mut g) = board();
    b.lock().unwrap().trouble = Some((5, Trouble::Panic));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| g.look(0x71))).is_err());
    b.clear_poison();
    assert!(!b.lock().unwrap().held);
}

/// Nothing else in the source knows how to reach that bus.
#[test]
fn there_is_no_other_door() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut dirs, mut read) = (vec![src.clone()], 0);
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            let name = p.file_name().unwrap().to_str().unwrap().to_string();
            if !name.ends_with(".rs") || name.ends_with("_test.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            read += 1;
            for (word, homes) in [("ioctl_smbus", &["pawnio.rs"][..]), ("SmbusPIIX4.bin", &["pawnio.rs"]), ("Access_SMBUS", &["pawnio.rs"]), ("memory_gate(", &["pawnio.rs", "akari-cli.rs"]), ("Pass {", &["gate.rs"])] {
                assert!(!text.contains(word) || homes.contains(&&*name), "{word} in {name}");
            }
        }
    }
    assert!(read > 60);
}
