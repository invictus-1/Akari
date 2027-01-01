//! The setup's window, and the setup without one (`--quiet`, how the hub runs it).

use crate::{SetupWindow, Theme};
use akari_core::setup::{self, Mode};
use akari_core::words::tr;
use akari_core::{pawnio, service};
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};
use std::time::{Duration, Instant};

const TITLE: &str = "Akari Setup";
/// Chōchin, the paper lanterns.
const LOOK: i32 = 9;

#[derive(Clone, Copy)]
struct Wish {
    with_windows: bool,
    desktop: bool,
    service: bool,
    forget: bool,
}

/// What is switched on when the setup opens: as it is now, or what suits a PC that never had Akari.
fn wish() -> Wish {
    let had = setup::is_installed();
    Wish { with_windows: !had || setup::starts_with_windows(), desktop: had && setup::on_desktop(), service: if had { service::there() } else { pawnio::installed() }, forget: false }
}

/// All of it: the administrator's part, then the person's.
fn work(mode: Mode, wish: Wish, step: impl FnMut(usize)) -> Option<u32> {
    let code = match mode {
        Mode::Install => setup::as_admin(&setup::install_args(wish.service, wish.desktop), step),
        Mode::Remove => setup::as_admin(setup::REMOVE_ARGS, step),
    };
    // Believe the files, not only the number: an antivirus can take one away again.
    let code = if setup::fine(code) && setup::is_installed() != (mode == Mode::Install) { Some(if mode == Mode::Install { setup::COPY } else { setup::LEFT }) } else { code };
    match mode {
        Mode::Install if setup::is_installed() && (setup::fine(code) || code == Some(setup::LISTED)) => {
            setup::start_with_windows(wish.with_windows);
            setup::start("--logon");
        }
        // It may have been closed for an update that then failed.
        Mode::Install if setup::is_installed() && code.is_some() => {
            setup::start("--helper");
        }
        Mode::Remove if setup::fine(code) => {
            setup::start_with_windows(false);
            setup::forget_problems();
            if wish.forget {
                setup::forget();
            }
        }
        _ => {}
    }
    code
}

pub fn run(mode: Mode, quiet: bool) -> i32 {
    if quiet {
        return work(mode, wish(), |_| {}).map_or(1, |c| c as i32);
    }
    // One at a time: a second one brings the first forward.
    let name: Vec<u16> = "Local\\Akari.Setup".encode_utf16().chain([0]).collect();
    let _one = unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if unsafe { windows_sys::Win32::Foundation::GetLastError() } == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS {
        if let Some(h) = crate::find_titled(TITLE) {
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(h) };
        }
        return 0;
    }
    window(mode).map_or(1, |()| 0)
}

fn window(mode: Mode) -> Result<(), slint::PlatformError> {
    let ui = SetupWindow::new()?;
    crate::speak(&ui.global::<crate::T>());
    ui.global::<Theme>().set_picked(LOOK);
    ui.set_dark_paper(lantern([56.0, 34.0, 26.0], [98.0, 64.0, 47.0], [40.0, 24.0, 18.0]));
    ui.set_lit_paper(lantern([228.0, 104.0, 38.0], [255.0, 224.0, 158.0], [176.0, 74.0, 24.0]));
    let first = wish();
    ui.set_removing(mode == Mode::Remove);
    ui.set_had(setup::is_installed());
    ui.set_version(setup::VERSION.into());
    ui.set_with_windows(first.with_windows);
    ui.set_desktop(first.desktop);
    ui.set_service(first.service);

    let w = ui.as_weak();
    ui.on_go(move || {
        let ui = w.unwrap();
        if ui.get_stage() == 1 {
            return;
        }
        let wish = Wish { with_windows: ui.get_with_windows(), desktop: ui.get_desktop(), service: ui.get_service(), forget: ui.get_forget() };
        ui.set_step(0);
        ui.set_said("".into());
        ui.set_stage(1);
        let w = ui.as_weak();
        std::thread::spawn(move || {
            let steps = w.clone();
            let code = work(mode, wish, move |n| {
                let _ = steps.upgrade_in_event_loop(move |ui| ui.set_step(n as i32));
            });
            let _ = w.upgrade_in_event_loop(move |ui| {
                let mut said = setup::explain(code, mode);
                if said.is_empty() && mode == Mode::Install && akari_core::engine::old_app_runs() {
                    said = tr("RGB Lighting System is still running, so Akari waits. Exit that one beside the clock, then choose Restart devices in Akari's menu there.");
                }
                if setup::fine(code) {
                    ui.set_step(setup::STEPS as i32);
                }
                ui.set_said(said.into());
                ui.set_stage(if setup::fine(code) { 2 } else { 3 });
            });
        });
    });
    ui.on_open(|| {
        setup::start("");
        let _ = slint::quit_event_loop();
    });
    let w = ui.as_weak();
    ui.on_leave(move || {
        if w.unwrap().get_stage() != 1 {
            let _ = slint::quit_event_loop();
        }
    });
    // Not while files are being changed.
    let w = ui.as_weak();
    ui.window().on_close_requested(move || if w.unwrap().get_stage() == 1 { CloseRequestResponse::KeepWindowShown } else { CloseRequestResponse::HideWindow });

    // A light wind while it works, for those who like things to move.
    let (moves, began, air) = (moves(), Instant::now(), Timer::default());
    let w = ui.as_weak();
    air.start(TimerMode::Repeated, Duration::from_millis(33), move || {
        let Some(ui) = w.upgrade() else { return };
        if ui.get_stage() == 1 && moves {
            ui.set_wind((began.elapsed().as_secs_f32() * 1.7).sin() * 5.0);
        } else if ui.get_wind() != 0.0 {
            let v = ui.get_wind() * 0.93;
            ui.set_wind(if v.abs() < 0.2 { 0.0 } else { v });
        }
    });
    ui.show()?;
    let w = ui.as_weak();
    Timer::single_shot(Duration::from_millis(30), move || {
        let t = w.unwrap();
        let t = t.global::<Theme>();
        // The night sky above the lanterns goes on into the title bar.
        crate::paint_title_bar(TITLE, true, slint::Color::from_rgb_u8(0x12, 0x0b, 0x1a), t.get_ink());
    });
    slint::run_event_loop()
}

/// The paper of one lantern, 92 x 116 drawn three times as large: a barrel, brightest in the middle,
/// with the bamboo hoops showing through.
fn lantern(ends: [f32; 3], middle: [f32; 3], hoop: [f32; 3]) -> slint::Image {
    let (w, h, k) = (276u32, 348u32, 3.0f32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = ((x as f32 + 0.5) / k - 46.0, (y as f32 + 0.5) / k - 58.0);
            let t = fy / 58.0;
            let half = 45.5 * (1.0 - 0.45 * t.abs().powf(3.4));
            let across = fx / half;
            let cover = ((half - fx.abs()) * k + 0.5).clamp(0.0, 1.0);
            // Hoops hang through a little, as seen from below.
            let at = (fy - 2.5 * (1.0 - across * across) + 58.0) / 11.6;
            let line = (1.0 - ((at - at.round()).abs() * 11.6 / 0.9)).clamp(0.0, 1.0) * 0.55;
            let bright = (1.0 - t * t) * (1.0 - 0.45 * across.abs().powi(3).min(1.0));
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                let paper = ends[c] + (middle[c] - ends[c]) * bright;
                px[i + c] = (paper + (hoop[c] - paper) * line) as u8;
            }
            px[i + 3] = (cover * 255.0) as u8;
        }
    }
    slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&px, w, h))
}

fn moves() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut on = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}
