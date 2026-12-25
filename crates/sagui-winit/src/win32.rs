//! Windows-specific helpers (Win11 DWM rounded corners + clean Ctrl+C handler).

use crate::TrayUserEvent;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use web_time::Instant;
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

static CTRL_C_PROXY: std::sync::OnceLock<std::sync::Mutex<Option<EventLoopProxy<TrayUserEvent>>>> =
    std::sync::OnceLock::new();

/// The loop has saved what has to outlive the process.
static SAVED: AtomicBool = AtomicBool::new(false);

/// Windows allows five seconds for a console to be closed.
const SAVING: Duration = Duration::from_secs(2);

/// Called by the loop once it has saved.
pub(crate) fn saved() {
    SAVED.store(true, Ordering::Release);
}

#[cfg(all(test, has_sw))]
pub(crate) fn has_saved() -> bool {
    SAVED.load(Ordering::Acquire)
}

/// Waits for `flag`, for `limit` at most. Says whether it came.
fn wait_for(flag: &AtomicBool, limit: Duration) -> bool {
    let start = Instant::now();
    while !flag.load(Ordering::Acquire) {
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

unsafe extern "system" fn win32_ctrl_handler(ctrl_type: u32) -> i32 {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT};
    if matches!(
        ctrl_type,
        CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT
    ) {
        let asked = CTRL_C_PROXY
            .get()
            .and_then(|lock| lock.lock().ok())
            .and_then(|guard| {
                guard
                    .as_ref()
                    .map(|p| p.send_event(TrayUserEvent::Shutdown).is_ok())
            });
        // Windows ends the process as soon as this returns from a close.
        if asked == Some(true) && ctrl_type == CTRL_CLOSE_EVENT {
            wait_for(&SAVED, SAVING);
        }
        return 1;
    }
    0
}

pub(crate) fn install_win32_ctrl_c_handler(proxy: EventLoopProxy<TrayUserEvent>) {
    let lock = CTRL_C_PROXY.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(proxy);
    }
    unsafe {
        // If launched from a terminal as a `windows_subsystem = "windows"` release binary,
        // attach to the parent console so Ctrl+C works (no-op when launched from Explorer).
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(win32_ctrl_handler), 1);
    }
}

pub(crate) fn apply_win11_rounded_corners(window: &Window) {
    // DWMWCP_ROUNDSMALL = 3 (matches ~6px menu radius + native shadow).
    apply_win11_corner_preference(window, 3);
}

pub(crate) fn apply_win11_corner_preference(window: &Window, pref: u32) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = window.window_handle()
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                win32.hwnd.get() as _,
                windows_sys::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&pref as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

pub(crate) fn apply_win11_backdrop(window: &Window, backdrop: sagui_core::style::WindowBackdrop) {
    use sagui_core::style::WindowBackdrop;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // handles every WindowBackdrop
    let backdrop_type: u32 = match backdrop {
        WindowBackdrop::None => return,
        WindowBackdrop::Mica => 2,    // DWMSBT_MAINWINDOW
        WindowBackdrop::Acrylic => 3, // DWMSBT_TRANSIENTWINDOW
        WindowBackdrop::Tabbed => 4,  // DWMSBT_TABBEDWINDOW
        _ => {
            debug_assert!(false, "a new WindowBackdrop is not handled here");
            return;
        }
    };
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    if let Ok(handle) = window.window_handle()
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                win32.hwnd.get() as _,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&backdrop_type as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

// Declared here rather than enabling another `windows-sys` feature.
#[link(name = "user32")]
unsafe extern "system" {
    fn GetCursorPos(point: *mut windows_sys::Win32::Foundation::POINT) -> i32;
    fn ScreenToClient(
        window: windows_sys::Win32::Foundation::HWND,
        point: *mut windows_sys::Win32::Foundation::POINT,
    ) -> i32;
}

/// The pointer relative to the window's content, in physical pixels. winit reports no
/// pointer movement while another application drags over the window.
pub(crate) fn cursor_position(window: &Window) -> Option<winit::dpi::PhysicalPosition<f64>> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return None;
    };
    let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    // SAFETY: `point` is a valid, writable POINT and the handle is this live window.
    let ok = unsafe {
        GetCursorPos(&mut point) != 0 && ScreenToClient(win32.hwnd.get() as _, &mut point) != 0
    };
    ok.then(|| winit::dpi::PhysicalPosition::new(point.x.into(), point.y.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_console_waits_for_the_loop_and_not_for_ever() {
        let limit = Duration::from_millis(50);
        let start = Instant::now();
        static FLAG: AtomicBool = AtomicBool::new(false);
        assert!(!wait_for(&FLAG, limit));
        assert!(start.elapsed() >= limit);
        let loop_thread = std::thread::spawn(|| FLAG.store(true, Ordering::Release));
        assert!(wait_for(&FLAG, Duration::from_secs(5)));
        loop_thread.join().unwrap();
    }
}
