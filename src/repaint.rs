//! Brings the whole window back when Windows has lost its picture.
//!
//! The window library draws only what has changed since the last frame, and sends only that to the
//! screen. When Windows itself loses the picture (the screen goes off and on, the PC sleeps, the
//! graphics driver starts again) it asks for a repaint with WM_PAINT. The library then finds that
//! nothing has changed, sends nothing, and reports the window as painted: everything stays
//! invisible, and only what the mouse touches comes back, piece by piece.
//!
//! So this listens in on the window's messages and, when a part of it really has to be painted
//! again, has the app count everything as changed (the veil in app.slint).

use std::cell::RefCell;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::GetUpdateRect;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, WM_DISPLAYCHANGE, WM_NCDESTROY, WM_PAINT, WM_POWERBROADCAST,
};

const ID: usize = 1;

thread_local! {
    static LOST: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Calls `lost` whenever all of the window has to be drawn again. It is called in the middle of a
/// window message, so it may only leave a note for the event loop, never draw by itself.
/// Says no when the window is not one of this thread.
pub fn watch(hwnd: HWND, lost: impl Fn() + 'static) -> bool {
    LOST.with(|l| *l.borrow_mut() = Some(Box::new(lost)));
    unsafe { SetWindowSubclass(hwnd, Some(listen), ID, 0) != 0 }
}

/// The app's own redraws come as WM_PAINT too, but without a part that Windows wants painted.
fn lost_picture(hwnd: HWND, msg: u32, wp: WPARAM) -> bool {
    match msg {
        WM_PAINT => unsafe { GetUpdateRect(hwnd, std::ptr::null_mut(), 0) != 0 },
        WM_DISPLAYCHANGE => true,
        WM_POWERBROADCAST => matches!(wp as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND),
        _ => false,
    }
}

unsafe extern "system" fn listen(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    if lost_picture(hwnd, msg, wp) {
        LOST.with(|l| {
            if let Ok(l) = l.try_borrow()
                && let Some(lost) = l.as_ref()
            {
                lost();
            }
        });
    }
    if msg == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(hwnd, Some(listen), id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}
