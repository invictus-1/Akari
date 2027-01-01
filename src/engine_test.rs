//! The workers with made-up devices: nothing real is opened here.

use super::*;
use crate::config::Config;
use std::sync::mpsc;

/// What a made-up device was told.
#[derive(Debug, PartialEq, Clone)]
enum Told {
    Picture(Vec<Color>),
    Speed(f32),
    ToBoard,
    Released,
}

struct Made {
    zones: Vec<Zone>,
    tell: mpsc::Sender<Told>,
    /// Refuses everything while set.
    broken: Arc<AtomicBool>,
}

impl Light for Made {
    fn spots(&self) -> Vec<(f32, f32)> {
        (0..self.zones[0].count).map(|i| (i as f32 / 9.0, 0.5)).collect()
    }
    fn again(&self) -> Duration {
        if self.zones[0].name == "Forgets" { Duration::from_millis(50) } else { Duration::from_secs(2) }
    }
    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }
    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        if self.broken.load(Ordering::SeqCst) {
            return Err("unplugged".into());
        }
        let _ = self.tell.send(Told::Picture(colors.to_vec()));
        Ok(())
    }
    fn has_fans(&self) -> bool {
        self.zones[0].name == "Hub"
    }
    fn fans(&mut self, percent: f32) -> Result<(), String> {
        let _ = self.tell.send(Told::Speed(percent));
        Ok(())
    }
    fn fans_to_board(&mut self) -> Result<(), String> {
        if self.broken.load(Ordering::SeqCst) {
            return Err("unplugged".into());
        }
        let _ = self.tell.send(Told::ToBoard);
        Ok(())
    }
    fn release(&mut self) -> Result<(), String> {
        let _ = self.tell.send(Told::Released);
        Ok(())
    }
}

fn made(name: &str) -> (Job, mpsc::Receiver<Told>, Arc<AtomicBool>) {
    let (tell, told) = mpsc::channel();
    let broken = Arc::new(AtomicBool::new(false));
    let b = broken.clone();
    let part = if name == "Forgets" || name == "Hub" { name } else { "Strip" }.to_string();
    let open = move || Ok(Box::new(Made { zones: vec![Zone { name: part, count: 4, most: 10, group: 1 }], tell, broken: b }) as Box<dyn Light>);
    (Job { name: name.into(), open: Box::new(open) }, told, broken)
}

fn settings(json: serde_json::Value) -> Settings {
    Config::merged(&Config::default(), &json).0.settings()
}

/// The next picture that is not the same as `not`.
fn next(told: &mpsc::Receiver<Told>, not: &[Color]) -> Vec<Color> {
    let end = Instant::now() + Duration::from_secs(5);
    while let Ok(t) = told.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if let Told::Picture(p) = t
            && p != not
        {
            return p;
        }
    }
    panic!("no new picture came");
}

#[test]
fn every_device_gets_the_look_or_its_own_and_changes_at_once() {
    let ((a, told_a, _), (b, told_b, _)) = (made("Strip"), made("Fans"));
    let look = |color: &str| serde_json::json!({ "effect": "static", "color": color, "device_effects": { "Fans": { "effect": "static", "color": "#00FF00" } } });
    let e = Engine::with(settings(look("#FF0000")), vec![a, b], None).unwrap();
    assert_eq!((next(&told_a, &[]), next(&told_b, &[])), (vec![[255, 0, 0]; 4], vec![[0, 255, 0]; 4]));
    e.apply(settings(look("#0000FF")));
    let t = Instant::now();
    assert_eq!(next(&told_a, &[[255, 0, 0]; 4]), vec![[0, 0, 255]; 4]);
    assert!(t.elapsed() < Duration::from_millis(700), "not only with the next keepalive");
    // The person says how long the strip is.
    let mut longer = look("#0000FF");
    longer["zones"] = serde_json::json!({ "Strip": [99] });
    e.apply(settings(longer));
    assert_eq!(next(&told_a, &[[0, 0, 255]; 4]).len(), 10);
    assert_eq!(e.zones()["Strip"][0].count, 10);
    // Sleep: everything dark.
    e.stop(StopMode::Sleep);
    assert_eq!(told_a.try_iter().last(), Some(Told::Picture(vec![[0; 3]; 10])));
}

#[test]
fn a_still_picture_is_quiet_and_a_moving_one_moves() {
    let (a, told, _) = made("Strip");
    let e = Engine::with(settings(serde_json::json!({ "effect": "static" })), vec![a], None).unwrap();
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(told.try_iter().count(), 1);
    e.apply(settings(serde_json::json!({ "effect": "rainbow", "fps": 30.0, "step": 1, "speed": 2.0 })));
    std::thread::sleep(Duration::from_millis(1000));
    let n = told.try_iter().count();
    assert!((5..=34).contains(&n), "{n} pictures in a second");
    e.stop(StopMode::Leave);
}

#[test]
fn an_unplugged_device_is_noticed_and_comes_back_and_hurts_nobody() {
    let ((a, told_a, broken), (b, told_b, _)) = (made("Strip"), made("Fans"));
    let bad = Job { name: "Broken".into(), open: Box::new(|| Err("no answer".into())) };
    let worse = Job { name: "Worse".into(), open: Box::new(|| std::panic::resume_unwind(Box::new("a fault of ours"))) }; // Without the panic hook, which writes into the problem log another test may be counting in.
    let e = Engine::with(settings(serde_json::json!({ "effect": "rainbow", "step": 1 })), vec![bad, a, worse, b], None).unwrap();
    next(&told_a, &[]);
    // The broken one may get its turn later than the others.
    let end = Instant::now() + Duration::from_secs(5);
    while !(e.init_failed() && e.lost_device()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    // One that stopped over a fault of ours counts as gone, so that it gets a fresh start.
    assert!(e.init_failed() && e.lost_device());
    let wrong = [("Broken".to_string(), "no answer".to_string()), ("Worse".to_string(), STOPPED.to_string())].into();
    assert_eq!(e.troubles(), wrong);
    broken.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(400));
    (told_a.try_iter().count(), told_b.try_iter().count());
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(told_a.try_iter().count(), 0);
    assert_eq!(e.troubles().get("Strip").map(String::as_str), Some(STOPPED), "the Devices page says so");
    assert!(told_b.try_iter().count() > 2, "the other one goes on");
    broken.store(false, Ordering::SeqCst);
    next(&told_a, &[]);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(e.troubles(), wrong, "and takes it back");
    e.stop(StopMode::Leave);
}

#[test]
fn fans_never_stay_at_a_speed_nobody_looks_after() {
    let back = |told: &mpsc::Receiver<Told>| told.try_iter().filter(|t| *t == Told::ToBoard).count();
    let look = || settings(serde_json::json!({ "effect": "static" }));
    // Whatever ends fan control gives them back; a restart keeps them, and whoever comes next knows.
    for (mode, want) in [(StopMode::HandFans, true), (StopMode::LeaveFansToBoard, true), (StopMode::Sleep, true), (StopMode::PowerOff, true), (StopMode::Leave, false), (StopMode::LeaveFans, false)] {
        for fails in [false, true] {
            let (a, told, broken) = made("Hub");
            let e = Engine::run(look(), vec![a], Some(FanShared::made(40.0)), true).unwrap();
            next(&told, &[]);
            assert_eq!(e.fans_on(), ["Hub"]);
            broken.store(fails, Ordering::SeqCst);
            assert_eq!(e.stop(mode).2, want && !fails, "{mode:?}");
            let all: Vec<Told> = told.try_iter().collect();
            assert_eq!(all.iter().filter(|t| **t == Told::ToBoard).count(), (want && !fails) as usize, "{mode:?}");
            assert!(!want || fails || !matches!(all.last(), Some(Told::Speed(_))), "no speed after that");
        }
    }
    // No fan control this time. If fans were ours, they go back at once, otherwise they are none of our business.
    for (ours, fails) in [(true, false), (true, true), (false, false)] {
        let (a, told, broken) = made("Hub");
        broken.store(fails, Ordering::SeqCst);
        let e = Engine::run(look(), vec![a], None, ours).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(back(&told), (ours && !fails) as usize);
        assert_eq!(e.stop(StopMode::Leave).2, ours && !fails);
    }
    // A device without fans is never asked.
    let (a, told, _) = made("Strip");
    let e = Engine::run(look(), vec![a], None, true).unwrap();
    next(&told, &[]);
    assert!(e.fans_on().is_empty());
    e.stop(StopMode::LeaveFansToBoard);
    assert_eq!(back(&told), 0);
}

#[test]
fn an_exit_gives_the_lights_back_and_a_restart_does_not() {
    for (mode, back) in [(StopMode::Leave, false), (StopMode::Sleep, false), (StopMode::LeaveFans, true), (StopMode::LeaveFansToBoard, true)] {
        let (a, told, _) = made("Strip");
        let e = Engine::with(settings(serde_json::json!({ "effect": "static" })), vec![a], None).unwrap();
        next(&told, &[]);
        e.stop(mode);
        assert_eq!(told.try_iter().any(|t| matches!(t, Told::Released)), back, "{mode:?}");
    }
}

#[test]
fn a_device_that_forgets_gets_a_still_picture_again_in_time() {
    let ((a, told_a, _), (b, told_b, _)) = (made("Forgets"), made("Strip"));
    let e = Engine::with(settings(serde_json::json!({ "effect": "static" })), vec![a, b], None).unwrap();
    (next(&told_a, &[]), next(&told_b, &[]));
    std::thread::sleep(Duration::from_secs(1));
    let (often, rarely) = (told_a.try_iter().count(), told_b.try_iter().count());
    assert!(often >= 8 && rarely <= 1, "{often} and {rarely}");
    e.stop(StopMode::Leave);
}

/// A device that is left alone never gets a job, so nothing ever opens it.
#[test]
fn a_device_left_alone_is_never_opened() {
    let seen = |vendor, product, page, usage, name: &str| known::Seen { vendor, product, page, usage, interface: 1, name: name.into(), serial: String::new(), path: Default::default() };
    let (present, _) = known::sort(&[seen(0x0B05, 0x19AF, 0xFF72, 0xA1, "AURA"), seen(0x3434, 0x0A06, 0xFF60, 0x61, "Keychron K0 Max"), seen(0x0CF2, 0xA102, 0xFF72, 0xA1, "hub")]);
    let all: Vec<String> = present.iter().map(|f| f.name.clone()).collect();
    assert_eq!(all.len(), 3, "{all:?}");
    let pad = all.iter().find(|n| n.contains("Keychron")).unwrap().clone();
    let (mine, left) = choose(&present, None, std::slice::from_ref(&pad));
    assert!(mine.len() == 2 && mine.iter().all(|f| f.name != pad), "{pad}");
    assert_eq!((left, pad.as_str()), (vec![pad.clone()], "Keychron K0 Max RGB"));
    // Not even when it is asked for by name.
    assert!(choose(&present, Some("keychron"), &[pad]).0.is_empty());
    assert_eq!(choose(&present, None, &[]).0.len(), 3);
}
