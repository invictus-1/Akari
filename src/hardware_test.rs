//! The service's rules with a made-up mainboard: nothing real is opened here.

use super::*;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Told {
    cpu: Option<f32>,
    pump: Vec<Option<f32>>,
    broken: bool,
    stuck: bool,
}
struct Made(Arc<Mutex<Told>>);

impl Machine for Made {
    fn cpu(&mut self) -> Option<f32> {
        self.0.lock().unwrap().cpu
    }
    fn readings(&mut self) -> Vec<Reading> {
        vec![Reading { group: "CPU".into(), label: "Package".into(), value: 61.5, unit: "°C" }]
    }
    fn pump(&mut self, percent: f32) -> Result<(), String> {
        let mut t = self.0.lock().unwrap();
        if t.broken {
            return Err("no".into());
        }
        t.pump.push(Some(percent));
        Ok(())
    }
    fn pump_release(&mut self) -> bool {
        let mut t = self.0.lock().unwrap();
        t.pump.push(None);
        !t.stuck
    }
}

fn made() -> (Arc<Mutex<Told>>, Keeper<Made>) {
    let t = Arc::new(Mutex::new(Told { cpu: Some(50.0), ..Told::default() }));
    (t.clone(), Keeper::new(Made(t)))
}
fn last(t: &Arc<Mutex<Told>>) -> Option<f32> {
    *t.lock().unwrap().pump.last().unwrap()
}

#[test]
fn the_pump_never_runs_too_slow_and_full_when_it_is_hot_or_unknown() {
    let (t, mut k) = made();
    assert_eq!(t.lock().unwrap().pump, [None], "whatever an earlier run left is given back first");
    for (asked, got) in [(70.0, 70.0), (0.0, 30.0), (-9.0, 30.0), (1e30, 100.0)] {
        assert_eq!(k.answer(&json!({ "ask": "pump", "percent": asked }))["ok"], true);
        assert_eq!(last(&t), Some(got));
    }
    k.answer(&json!({ "ask": "pump", "percent": 40 }));
    for cpu in [Some(85.0), Some(f32::NAN), None] {
        t.lock().unwrap().cpu = cpu;
        k.watch();
        assert_eq!(last(&t), Some(100.0), "{cpu:?}");
        // Nobody can talk it out of that.
        k.answer(&json!({ "ask": "pump", "percent": 30 }));
        assert_eq!(last(&t), Some(100.0));
        t.lock().unwrap().cpu = Some(50.0);
        for _ in 0..10 {
            k.watch();
        }
        assert_eq!(last(&t), Some(30.0));
        k.answer(&json!({ "ask": "pump", "percent": 40 }));
    }
}

#[test]
fn the_mainboard_gets_the_pump_back_when_nobody_cares_any_more() {
    let (t, mut k) = made();
    k.answer(&json!({ "ask": "pump", "percent": 60 }));
    k.watch();
    assert_eq!(last(&t), Some(60.0));
    k.told = Some((60.0, Instant::now() - FORGOTTEN));
    k.watch();
    assert_eq!(last(&t), None);
    let n = t.lock().unwrap().pump.len();
    k.watch();
    assert_eq!(t.lock().unwrap().pump.len(), n, "and then it is left alone");
    // Asked to let go; and a pump that stops listening.
    k.answer(&json!({ "ask": "pump", "percent": 60 }));
    k.answer(&json!({ "ask": "pump" }));
    assert_eq!(last(&t), None);
    k.answer(&json!({ "ask": "pump", "percent": 60 }));
    t.lock().unwrap().broken = true;
    k.watch();
    assert_eq!(last(&t), None);
    assert!(k.answer(&json!({ "ask": "pump", "percent": 60 }))["error"].is_string());
}

/// Another program can hold the chip just when the pump should go back.
#[test]
fn a_hand_back_that_failed_is_tried_again() {
    let (t, mut k) = made();
    let n = || t.lock().unwrap().pump.len();
    k.answer(&json!({ "ask": "pump", "percent": 60 }));
    t.lock().unwrap().stuck = true;
    k.answer(&json!({ "ask": "pump" }));
    let before = n();
    k.watch();
    assert_eq!(n(), before, "not every second");
    k.owed = Some(Instant::now() - OWED);
    k.watch();
    assert_eq!(n(), before + 1);
    t.lock().unwrap().stuck = false;
    k.owed = Some(Instant::now() - OWED);
    k.watch();
    k.watch();
    assert_eq!((n(), k.owed), (before + 2, None), "and then it is left alone");
    // At the very end there is no later.
    k.answer(&json!({ "ask": "pump", "percent": 60 }));
    t.lock().unwrap().stuck = true;
    let before = n();
    k.end();
    assert_eq!(n(), before + 4);
}

#[test]
fn nothing_else_can_be_asked() {
    let (t, mut k) = made();
    let n = t.lock().unwrap().pump.len();
    for req in [json!({}), json!([]), json!("pump"), json!({ "ask": "write" }), json!({ "ask": ["pump"] }), json!({ "cmd": "set_config" })] {
        assert!(k.answer(&req)["error"].is_string(), "{req}");
    }
    assert_eq!(t.lock().unwrap().pump.len(), n);
    let r = Reading::from_json(&k.answer(&json!({ "ask": "readings" }))["readings"][0]).unwrap();
    assert_eq!((r.group.as_str(), r.value, r.unit), ("CPU", 61.5, "°C"));
}

/// The pipe the service uses: it answers several at once, and a line without an end costs only the one who sent it.
#[test]
fn the_pipe_answers_and_cuts_off_endless_lines() {
    use std::io::{Read, Write};
    let name = format!(r"\\.\pipe\akari-test-{}", std::process::id());
    let (_, k) = made();
    let k = Mutex::new(k);
    ipc::serve_hardware(&name, move |q| k.lock().unwrap().answer(&q));
    let end = Instant::now() + Duration::from_secs(5);
    let mut a = loop {
        match ipc::Client::to(&name) {
            Ok(c) => break c,
            Err(e) if Instant::now() > end => panic!("{e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    let mut rude = ipc::open(&name).or_else(|_| { std::thread::sleep(Duration::from_millis(100)); ipc::open(&name) }).unwrap();
    assert_eq!(a.request(&json!({ "ask": "cpu" })).unwrap()["cpu"], 50.0);
    let _ = rude.write_all(&vec![b'x'; 100_000]);
    let mut b = vec![];
    let _ = rude.read_to_end(&mut b);
    assert!(b.len() < 200, "no answer to that");
    assert_eq!(a.request(&json!({ "ask": "cpu" })).unwrap()["cpu"], 50.0, "the other one is still served");
    // A second program can't put itself in the service's place.
    assert!(ipc::first(&name).is_err());
}
