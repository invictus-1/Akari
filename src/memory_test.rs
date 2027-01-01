//! Made-up memory on the made-up bus of `gate_test.rs`.

use super::*;
use crate::gate::{CHIP, tests::{Ene, Trouble, board}};

#[test]
fn looking_writes_nothing() {
    use crate::gate::What;
    let (b, mut g) = board();
    assert_eq!(look(&mut g).unwrap(), [0x71, 0x73]);
    let b = b.lock().unwrap();
    assert_eq!(b.sent.len(), 32);
    assert!(b.sent.iter().all(|p| matches!(p.what(), What::Read(0xA0..=0xAF))));
}

#[test]
fn nobody_there_is_no_fault() {
    let (b, mut g) = board();
    b.lock().unwrap().chips.clear();
    assert_eq!(look(&mut g).unwrap(), [0u8; 0]);
    assert!(g.shut().is_none());
    assert_eq!(b.lock().unwrap().sent.len(), 2);
}

#[test]
fn two_sticks_light_up_and_get_their_own_effect_back() {
    let (b, g) = board();
    let mut m = Memory::open(g, &PLACES).unwrap();
    assert_eq!(m.spots().len(), 16);
    let mut picture = vec![[200, 10, 90]; 16];
    picture[15] = [1, 2, 3];
    m.show(&picture).unwrap();
    {
        let b = b.lock().unwrap();
        let bytes = |at: u8| (0..24).map(|i| b.chips[&at].get(0x8100 + i)).collect::<Vec<_>>();
        assert_eq!(bytes(0x71), [200, 90, 10].repeat(8));
        assert_eq!(bytes(0x73)[21..], [1, 3, 2]);
        assert!(b.chips.values().all(|c| c.get(0x8020) == 1 && c.get(0x802F) == 1));
    }
    // The same again sends nothing, and one other light only its three bytes and "show".
    let sent = b.lock().unwrap().sent.len();
    m.show(&picture).unwrap();
    assert_eq!(b.lock().unwrap().sent.len(), sent);
    picture[3] = [0, 0, 0];
    m.show(&picture).unwrap();
    assert_eq!(b.lock().unwrap().sent.len(), sent + 8);
    // Too few and too many colors.
    m.show(&[]).unwrap();
    m.show(&vec![[255; 3]; 500]).unwrap();
    m.release().unwrap();
    assert!(b.lock().unwrap().chips.values().all(|c| c.get(0x8020) == 0 && !c.saved && !c.has.contains_key(&0x80A0)));
    // Nothing of ours is left, so there is nothing to give back.
    let sent = b.lock().unwrap().sent.len();
    m.release().unwrap();
    assert_eq!(b.lock().unwrap().sent.len(), sent);
}

#[test]
fn who_isnt_known_for_sure_gets_no_color() {
    for (name, lights) in [(&b"AUMA0-E6K5-0107\0"[..], 8), (b"AUDA0-E6K5-0101X", 8), (b"DIMM_LED-0102\0", 5), (b"Micron\0", 8), (b"", 8), (CHIP, 0), (CHIP, 7), (CHIP, 10)] {
        for other in [0x71, 0x73] {
            let (b, g) = board();
            b.lock().unwrap().chips.insert(other, Ene::new(name, lights));
            let before = b.lock().unwrap().chips.clone();
            assert!(Memory::open(g, &PLACES).is_err(), "{name:?} {lights}");
            assert!(b.lock().unwrap().chips.iter().all(|(a, c)| c.has == before[a].has));
        }
    }
    for missing in [0x71, 0x73] {
        let (b, g) = board();
        b.lock().unwrap().chips.remove(&missing);
        assert!(Memory::open(g, &PLACES).is_err());
    }
}

/// Everything that can go wrong, at every single moment from the first question to giving the lights back.
#[test]
fn whatever_goes_wrong_whenever_it_does_no_harm() {
    let (mut times, mut shut, mut fine) = (0, 0, 0);
    for trouble in [Trouble::Error, Trouble::Nobody, Trouble::Wrong(1), Trouble::Wrong(0x80), Trouble::Busy(1), Trouble::Busy(1000), Trouble::Orphaned, Trouble::Broken, Trouble::Slept] {
        for n in 1.. {
            let (b, g) = board();
            {
                let mut b = b.lock().unwrap();
                (b.trouble, b.meddles) = (Some((n, trouble)), Some(0x80A0));
            }
            let all = Memory::open(g, &PLACES).and_then(|mut m| {
                // AA would save, if it got to 80A0, which the other program keeps choosing.
                let shown = m.show(&[[0xAA, 1, 0xAA]; 16]).and_then(|()| m.show(&[[1, 0xAA, 2]; 16]));
                shown.and(m.release())
            });
            let b = b.lock().unwrap();
            if !b.happened {
                assert!(n > 90, "{trouble:?} was never met after {n}");
                break;
            }
            times += 1;
            for c in b.chips.values() {
                assert!(!c.saved, "saved: {trouble:?} at {n}");
                assert!(c.has.keys().all(|r| [0x8020, 0x802F, 0x1C02].contains(r) || (0x1000..0x1010).contains(r) || (0x8100..0x8118).contains(r)), "astray: {trouble:?} at {n}");
                assert!(c.get(0x802F) <= 1 && c.get(0x8020) <= 1 && (0..16).all(|i| c.get(0x1000 + i) == CHIP[i as usize]));
            }
            assert!(!b.held, "the lock stayed ours: {trouble:?} at {n}");
            match trouble {
                // After one of these nothing more is sent, not even to give the lights back.
                Trouble::Error | Trouble::Nobody => {
                    // Only "nobody is there" at the first question goes on, to the other stick.
                    let first = trouble == Trouble::Nobody && n == 1;
                    assert!(all.is_err() && (b.sent.len() == n || (first && b.sent.len() == 17)), "{trouble:?} at {n}: {} sent", b.sent.len());
                }
                Trouble::Slept => assert!(all.is_err() && b.sent.len() == n - 1, "slept at {n}"),
                Trouble::Orphaned | Trouble::Broken => assert!(all.is_err() && b.holds == n, "orphaned at {n}"),
                _ => {}
            }
            shut += all.is_err() as usize;
            fine += all.is_ok() as usize;
        }
    }
    assert!(times > 1200 && shut > 1000, "{times} {shut} {fine}");
    println!("{times} troubles, {shut} ended it, {fine} didn't");
}

/// One stick alone: the other is only asked who it is, and a panic gives the light back too.
#[test]
fn one_stick_first() {
    let (b, g) = board();
    let broke = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut m = Memory::open(g, &[0x71]).unwrap();
        assert_eq!(m.spots().len(), 8);
        m.show(&[[255, 0, 0]; 8]).unwrap();
        assert_eq!(b.lock().unwrap().chips[&0x71].get(0x8020), 1);
        panic!("made up");
    }));
    assert!(broke.is_err());
    b.clear_poison();
    let b = b.lock().unwrap();
    assert_eq!(b.chips[&0x71].get(0x8020), 0);
    assert!(b.sent.iter().filter(|p| p.at() == 0x73).all(|p| matches!(p.what(), crate::gate::What::Read(0xA0..=0xAF))));
}
