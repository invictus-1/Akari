//! The problem log as the window and the helper use it.

use akari_core::problem_list::Problem;
use akari_core::problems::{self, Detail};
use akari_core::setup;
use akari_core::trouble::{answer, crashed, note, start};
use serde_json::{Value, json};

/// One test for all of it, and a program of its own for it: a program has one log, and the tests in `problems_test.rs` use theirs.
#[test]
fn the_window_can_only_name_numbers_and_the_same_problem_is_noted_once() {
    let dir = std::env::temp_dir().join(format!("akari trouble {}", std::process::id()));
    assert!(answer(&json!({ "cmd": "state" })).is_none() && answer(&json!({})).is_none());
    // As on a PC where the log can't be kept.
    assert_eq!(answer(&json!({ "cmd": "problems" })).unwrap()["kept"], false);
    if setup::elevated() {
        return;
    }
    std::fs::create_dir_all(&dir).unwrap();
    start(&dir);
    assert!(!crashed());
    let list = |v: &Value| v["list"].as_array().unwrap().len();
    for _ in 0..3 {
        for code in [40, 3] {
            answer(&json!({ "cmd": "problem", "code": code, "http": 503, "text": "hunter2", "line": if code == 3 { 812 } else { 0 }, "column": 5 })).unwrap();
        }
        note(Problem::DeviceStart, Detail::None);
    }
    // What only the helper itself may note, what doesn't exist, and no number at all.
    for code in [json!(1), json!(11), json!(999), json!("40"), json!(-1), json!(1u64 << 40)] {
        answer(&json!({ "cmd": "problem", "code": code })).unwrap();
    }
    let v = answer(&json!({ "cmd": "problems" })).unwrap();
    // The third kind comes from this file too, once.
    assert_eq!((list(&v), v["on"].as_bool(), v["kept"].as_bool()), (3, Some(true), Some(true)), "{v}");
    let report = v["report"].as_str().unwrap();
    assert!(report.contains("web answer 503") && report.contains("page 812:5") && !report.contains("hunter2"), "{report}");
    assert!(v["list"].as_array().unwrap().iter().all(|p| p["times"] == 1));
    let v = answer(&json!({ "cmd": "problems_clear" })).unwrap();
    assert_eq!((list(&v), v["failed"].as_bool()), (0, Some(false)));
    // Emptied, it is noted again; off, nothing is.
    note(Problem::DeviceStart, Detail::None);
    assert_eq!(list(&answer(&json!({ "cmd": "problems" })).unwrap()), 1);
    assert_eq!(answer(&json!({ "cmd": "problems_on", "value": false })).unwrap()["on"], false);
    note(Problem::DeviceLost, Detail::None);
    assert_eq!(list(&answer(&json!({ "cmd": "problems" })).unwrap()), 0);
    problems::finish();
    std::fs::remove_dir_all(dir).unwrap();
}
