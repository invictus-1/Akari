//! Settings, Updates, and the Problems page: what the window shows of `update.rs` and of the log the helper keeps.

use crate::{AppWindow, ProblemRow, Tag, TITLE, model, save_prefs, send};
use akari_core::problem_list::Problem;
use akari_core::update::{self, Fail, Receipt, Release, Who};
use akari_core::words::{again, tr};
use akari_core::{count, fill};
use serde_json::{Value, json};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const WHO: Who = Who { app: "Akari", setup: "Akari-Setup-", version: env!("CARGO_PKG_VERSION") };

#[derive(Clone, Default)]
enum Up {
    #[default]
    Idle,
    Asking,
    /// Nothing newer.
    Fresh,
    Newer(Release),
    Loading(Release),
    Ready(Release, Receipt),
    /// With a release, it failed after it was found.
    Failed(Fail, Option<Release>),
}

thread_local! {
    static UP: RefCell<Up> = RefCell::default();
    /// When it last asked, in seconds since 1970.
    static LOOKED: RefCell<u64> = const { RefCell::new(0) };
    /// The newest version GitHub named, so that a window opened again the same day still knows it.
    static NEWEST: RefCell<String> = const { RefCell::new(String::new()) };
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn why(f: Fail) -> String {
    match f {
        Fail::Reach => tr("GitHub couldn't be reached. Is the internet connected?").into(),
        Fail::Limit => tr("GitHub gets too many questions from this connection just now. Try again in an hour.").into(),
        Fail::Http(n) => fill!("GitHub answered with error {n}. Try again later.", n = n),
        Fail::Answer => tr("GitHub's answer couldn't be read. Try again later.").into(),
        Fail::Sent | Fail::Big | Fail::Unsigned | Fail::NotNewer => tr("What came isn't Akari's own setup, so it wasn't kept. Nothing was changed.").into(),
        Fail::NoSetup => tr("The new version has no setup yet. Try again later.").into(),
        Fail::Save => tr("The setup couldn't be saved. Is there room on the drive with Windows?").into(),
        Fail::Open => tr("The setup couldn't be opened. An antivirus may have taken it. Look again to download it again.").into(),
    }
}

/// Names a problem to the helper, which keeps the log.
pub fn tell(p: Problem, http: u32) {
    send(json!({ "cmd": "problem", "code": p as u32, "http": http }), Tag::Quiet);
}

fn note(f: Fail, found: bool) {
    let http = if let Fail::Http(n) = f { n } else { 0 };
    let p = match f {
        Fail::Sent | Fail::Big | Fail::Unsigned | Fail::NotNewer => Problem::UpdateRefused,
        Fail::Open => Problem::UpdateOpen,
        _ if found => Problem::UpdateGet,
        _ => Problem::UpdateCheck,
    };
    tell(p, http);
}

/// A window with a stand-in for the helper never goes online: what "GitHub" says is in the file
/// `AKARI_RELEASE` names, and nothing can be downloaded.
fn made_up() -> bool {
    std::env::var_os("AKARI_PIPE").is_some()
}

fn ask() -> Result<Option<Release>, Fail> {
    if !made_up() {
        return update::latest(&WHO);
    }
    let Some(f) = std::env::var_os("AKARI_RELEASE") else { return Err(Fail::Reach) };
    std::fs::read(f).ok().and_then(|b| update::release_of(&WHO, &b)).map(Some).ok_or(Fail::Answer)
}

fn get(r: &Release) -> Result<Receipt, Fail> {
    if made_up() {
        return Err(Fail::Unsigned);
    }
    let tmp = std::env::temp_dir();
    update::sweep(&WHO, &tmp, Duration::from_secs(24 * 3600));
    update::fetch(&WHO, r, &tmp)
}

/// On a thread of its own; the window gets the answer.
fn behind(ui: &AppWindow, daily: bool, f: impl FnOnce() -> Up + Send + 'static) {
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let up = f();
        let _ = w.upgrade_in_event_loop(move |ui| {
            let up = match up {
                // A daily look that didn't work is no news: there may just be no internet.
                Up::Failed(..) if daily => Up::Idle,
                Up::Failed(e, r) => {
                    note(e, r.is_some());
                    Up::Failed(e, r)
                }
                up => up,
            };
            if let (true, Up::Newer(r)) = (daily, &up) {
                ui.set_notice_update(fill!("Akari {v} is there.", v = r.version).into());
            }
            if let Up::Newer(r) = &up {
                NEWEST.with(|n| *n.borrow_mut() = r.version.clone());
                save_prefs(&ui);
            }
            set(&ui, up);
        });
    });
}

fn look(ui: &AppWindow, daily: bool) {
    if UP.with(|u| matches!(*u.borrow(), Up::Asking | Up::Loading(_))) {
        return;
    }
    LOOKED.with(|l| *l.borrow_mut() = now());
    save_prefs(ui);
    set(ui, Up::Asking);
    behind(ui, daily, || match ask() {
        Ok(Some(r)) if r.newer(&WHO) => Up::Newer(r),
        Ok(_) => Up::Fresh,
        Err(e) => Up::Failed(e, None),
    });
}

/// Called every few seconds while the window is open.
pub fn daily(ui: &AppWindow) {
    let idle = UP.with(|u| matches!(*u.borrow(), Up::Idle | Up::Fresh | Up::Failed(..)));
    if idle && update::due(ui.get_daily(), LOOKED.with(|l| *l.borrow()), now()) {
        look(ui, true);
    }
}

/// Keeps and shows where the update stands.
fn set(ui: &AppWindow, up: Up) {
    let (text, button, primary) = match &up {
        Up::Idle => (
            match NEWEST.with(|n| n.borrow().clone()) {
                v if update::parse(&v) > update::parse(WHO.version) => fill!("Akari {v} is there. Check again to download it.", v = v),
                _ if LOOKED.with(|l| *l.borrow()) == 0 => tr("Not looked yet.").into(),
                _ => tr("No newer one is known.").into(),
            },
            tr("Check for updates"),
            false,
        ),
        Up::Asking => (tr("Looking…").into(), "", false),
        Up::Fresh => (tr("This is the newest one.").into(), tr("Check for updates"), false),
        Up::Newer(r) => (fill!("Akari {v} is there.", v = r.version), tr("Download"), true),
        Up::Loading(r) => (fill!("Akari {v} is being downloaded and checked…", v = r.version), "", false),
        Up::Ready(r, _) => (fill!("Akari {v} is downloaded, and its signature is right. The setup closes Akari and opens it again.", v = r.version), tr("Open the setup"), true),
        Up::Failed(f, None) => (why(*f), tr("Check for updates"), false),
        Up::Failed(f, Some(_)) => (why(*f), tr("Look again"), true),
    };
    ui.set_update_text(text.into());
    ui.set_update_button(button.into());
    ui.set_update_primary(primary);
    ui.set_update_bad(matches!(up, Up::Failed(..)));
    ui.set_update_news(matches!(up, Up::Newer(_) | Up::Loading(_) | Up::Ready(..) | Up::Failed(_, Some(_))));
    UP.with(|u| *u.borrow_mut() = up);
}

/// The same in another language.
pub fn speak(ui: &AppWindow) {
    set(ui, UP.with(|u| u.borrow().clone()));
    send(json!({ "cmd": "problems" }), Tag::Problems);
}

/// The one button: what it does is what it says.
fn act(ui: &AppWindow) {
    match UP.with(|u| u.borrow().clone()) {
        // After a failed download too: the release may have been changed since.
        Up::Idle | Up::Fresh | Up::Failed(..) => look(ui, false),
        Up::Newer(r) => {
            set(ui, Up::Loading(r.clone()));
            behind(ui, false, move || match get(&r) {
                Ok(p) => Up::Ready(r, p),
                Err(e) => Up::Failed(e, Some(r)),
            });
        }
        Up::Ready(r, p) => {
            // Whatever it was: what we had checked is gone or was changed, or Windows didn't want it.
            if p.launch().is_err() {
                note(Fail::Open, true);
                set(ui, Up::Failed(Fail::Open, Some(r)));
            }
        }
        Up::Asking | Up::Loading(_) => {}
    }
}

/// The page of the release, which `release_of` only takes from Akari's own.
fn news() {
    let page = UP.with(|u| match &*u.borrow() {
        Up::Newer(r) | Up::Loading(r) | Up::Ready(r, _) | Up::Failed(_, Some(r)) => Some(r.page.clone()),
        _ => None,
    });
    let Some(page) = page.filter(|_| !made_up()) else { return };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, page) = (wide("open"), wide(&page));
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), page.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

/// The window's own settings about it, kept in ui.json with the others.
pub fn prefs(ui: &AppWindow, v: &mut Value) {
    v["daily"] = ui.get_daily().into();
    v["newest"] = NEWEST.with(|n| n.borrow().clone()).into();
    v["looked"] = LOOKED.with(|l| *l.borrow()).into();
}

pub fn start(ui: &AppWindow, saved: &Value) {
    ui.set_own_version(WHO.version.into());
    ui.set_daily(saved["daily"].as_bool().unwrap_or(true));
    LOOKED.with(|l| *l.borrow_mut() = saved["looked"].as_u64().unwrap_or(0));
    NEWEST.with(|n| *n.borrow_mut() = saved["newest"].as_str().filter(|v| v.len() < 20 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')).unwrap_or("").into());
    set(ui, Up::Idle);
    let on = |f: fn(&AppWindow)| {
        let w = ui.as_weak();
        move || f(&w.unwrap())
    };
    ui.on_update_act(on(act));
    ui.on_update_news_open(news);
    let w = ui.as_weak();
    ui.on_set_daily(move |v| {
        let ui = w.unwrap();
        ui.set_daily(v);
        save_prefs(&ui);
    });
    ui.on_problems_clear(|| send(json!({ "cmd": "problems_clear" }), Tag::Problems));
    ui.on_problems_on(|v| send(json!({ "cmd": "problems_on", "value": v }), Tag::Problems));
    let w = ui.as_weak();
    ui.on_crash_seen(move || {
        // At once, not only with the helper's next answer.
        w.unwrap().set_crashed(false);
        crate::with(|a| {
            if a.state.is_object() {
                a.state["crashed"] = false.into();
            }
        });
        send(json!({ "cmd": "problems_seen" }), Tag::Problems);
    });
    let w = ui.as_weak();
    ui.on_problems_copy(move || {
        let ui = w.unwrap();
        let ok = copy(&ui.get_report());
        ui.set_problems_said(if ok { tr("Copied.") } else { tr("Couldn't copy it. Another program may be using the clipboard. Try again.") }.into());
    });
}

/// The helper's answer about its log.
pub fn problems(ui: &AppWindow, v: &Value) {
    let kept = v["kept"].as_bool().unwrap_or(false);
    ui.set_problems_kept(kept);
    ui.set_problems_keep(v["on"].as_bool().unwrap_or(false));
    ui.set_problems_note(
        match (v["error"].as_str(), kept) {
            (Some("Akari's helper isn't running."), _) => tr("The list is with Akari's helper beside the clock, which isn't running."),
            (Some(_), _) => tr("The list can't be read just now. Come back in a moment."),
            (_, false) => tr("Akari runs as administrator and keeps no list then."),
            _ => "",
        }
        .into(),
    );
    ui.set_problems_said(if v["failed"] == true { tr("That didn't work, so nothing has changed. Wait a moment and try again.") } else { "" }.into());
    ui.set_report(v["report"].as_str().unwrap_or("").into());
    let s = |p: &Value, k: &str| p[k].as_str().unwrap_or("").to_string();
    let rows = v["list"].as_array().into_iter().flatten().map(|p| {
        let times = p["times"].as_u64().unwrap_or(1);
        let more = [again(&s(p, "detail")), if times > 1 { count!("{n} times", times) } else { String::new() }].into_iter().filter(|t| !t.is_empty());
        ProblemRow {
            head: std::iter::once(s(p, "when")).chain([again(&s(p, "place"))]).chain(more).collect::<Vec<_>>().join(" · ").into(),
            what: again(&s(p, "what")).into(),
            fix: again(&s(p, "fix")).into(),
        }
    });
    ui.set_problem_rows(model(rows.collect()));
}

fn copy(text: &str) -> bool {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    const CF_UNICODETEXT: u32 = 13;
    let text: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    let Some(hwnd) = crate::find_titled(TITLE) else { return false };
    unsafe {
        if !(0..5).any(|_| OpenClipboard(hwnd) != 0 || { std::thread::sleep(Duration::from_millis(10)); false }) {
            return false;
        }
        EmptyClipboard();
        let g = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        let p = if g.is_null() { std::ptr::null_mut() } else { GlobalLock(g) as *mut u16 };
        let ok = !p.is_null() && {
            std::ptr::copy_nonoverlapping(text.as_ptr(), p, text.len());
            GlobalUnlock(g);
            !SetClipboardData(CF_UNICODETEXT, g).is_null()
        };
        CloseClipboard();
        ok
    }
}

/// A crash of the window goes into the log by its line alone, never with its message.
pub fn watch_crashes() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        let (line, column) = info.location().map_or((0, 0), |l| (l.line(), l.column()));
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let req = json!({ "cmd": "problem", "code": Problem::Page as u32, "line": line, "column": column });
            let _ = akari_core::ipc::Client::connect().and_then(|mut c| c.request(&req));
            let _ = done.send(());
        });
        // The window goes away right after this.
        let _ = wait.recv_timeout(Duration::from_secs(2));
    }));
}
