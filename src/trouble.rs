//! The problem log's place in Akari. The helper beside the clock keeps it, as only one program may; the
//! window asks it over the pipe and can only name a problem's number. The service, which has an
//! administrator's rights, has no log.

use crate::problem_list::Problem;
use crate::problems::{self, Detail};
use crate::words::key;
use serde_json::{Value, json};
use std::panic::Location;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// The last run ended without closing, and nobody was told yet.
static CRASHED: AtomicBool = AtomicBool::new(false);
static KEPT: AtomicBool = AtomicBool::new(false);

/// As early as possible, in the one helper that runs.
pub fn start(folder: &Path) {
    // Somebody else could lead an administrator's program to a folder of theirs.
    if crate::setup::elevated() {
        return;
    }
    CRASHED.store(problems::start(&folder.join("Problems")), SeqCst);
    KEPT.store(true, SeqCst);
}

pub fn crashed() -> bool {
    CRASHED.load(SeqCst)
}

/// Akari runs all day. A line or a count for every time something fails in the background would tell
/// when this PC was on, so those are noted once in 7 days.
fn quiet_days(p: Problem) -> i64 {
    use Problem::*;
    match p {
        Page | Autostart | UpdateCheck | UpdateGet | UpdateRefused | UpdateOpen => 1,
        _ => 7,
    }
}

/// Notes a problem with the place that called this, unless the list has the same one from the last days.
#[track_caller]
pub fn note(problem: Problem, detail: impl Into<Detail>) {
    let (detail, at) = (detail.into(), Location::caller());
    let file = at.file().rsplit(['/', '\\']).next().unwrap_or_default();
    // The list itself remembers, also after a restart, and an emptied one notes it again.
    let today = day(&crate::config::today());
    let known = problems::list().iter().any(|p| {
        let near = matches!((day(&p.when), today), (Some(d), Some(t)) if (t - d).abs() < quiet_days(problem));
        near && p.code == problem as u16 && p.detail == said(detail) && (p.spot == format!("{file} {}", at.line()) || p.spot == "other-code 0") && p.version == env!("CARGO_PKG_VERSION")
    });
    if !known {
        problems::note(problem, detail);
    }
}

/// What `said` gives, for the translators: the window shows it.
pub const DETAILS: [&str; 4] = [key("Windows error {n}"), key("web answer {n}"), key("files: {n}"), key("page {l}:{c}")];
/// The detail in the words the list shows it in.
fn said(d: Detail) -> String {
    match d {
        Detail::None => String::new(),
        Detail::System(n) => format!("Windows error {n}"),
        Detail::Http(n) => format!("web answer {n}"),
        Detail::Files(n) => format!("files: {n}"),
        Detail::Page(l, c) => format!("page {l}:{c}"),
    }
}

/// Days since a fixed day, from "2026-12-31 21:40".
fn day(when: &str) -> Option<i64> {
    let mut n = when.get(..10)?.split('-').map(|n| n.parse::<i64>().ok());
    let (y, m, d) = (n.next()??, n.next()??, n.next()??);
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    Some(y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d)
}

/// What the window asks about the log. `None`: it asked something else.
pub fn answer(req: &Value) -> Option<Value> {
    let mut failed = false;
    match req["cmd"].as_str()? {
        "problems" => {}
        "problems_clear" => failed = !problems::clear(),
        "problems_on" => failed = !problems::set_on(req["value"].as_bool()?),
        "problems_seen" => CRASHED.store(false, SeqCst),
        "problem" => {
            let n = |k: &str| req[k].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
            let detail = match (n("line"), n("http")) {
                (0, 0) => Detail::None,
                (0, h) => Detail::Http(h.try_into().unwrap_or(0)),
                (l, _) => Detail::Page(l, n("column")),
            };
            use Problem::*;
            let p = [Page, Autostart, UpdateCheck, UpdateGet, UpdateRefused, UpdateOpen].into_iter().find(|p| *p as u32 == n("code"));
            if let Some(p) = p {
                note(p, detail);
            }
        }
        _ => return None,
    }
    let list: Vec<Value> = problems::list()
        .into_iter()
        .map(|p| json!({ "when": p.when, "place": p.place, "what": p.what, "fix": p.fix, "code": p.code, "detail": p.detail, "times": p.times }))
        .collect();
    Some(json!({ "kept": KEPT.load(SeqCst), "on": problems::is_on(), "failed": failed, "list": list, "report": problems::report() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_over_months_and_years() {
        let n = |s| day(s).unwrap();
        assert_eq!(n("2027-01-01 00:05") - n("2026-12-31 23:55"), 1);
        assert_eq!(n("2028-03-01 00:00") - n("2028-02-28 00:00"), 2);
        assert_eq!(n("2027-03-01 00:00") - n("2027-02-28 00:00"), 1);
        assert_eq!(n("2027-12-31 00:00") - n("2026-12-31 00:00"), 365);
        assert!(day("nonsense").is_none() && day("").is_none());
    }
}
