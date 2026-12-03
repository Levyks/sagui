//! Windows-specific helpers (Win11 DWM rounded corners + clean Ctrl+C handler).

use crate::TrayUserEvent;
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

static CTRL_C_PROXY: std::sync::OnceLock<std::sync::Mutex<Option<EventLoopProxy<TrayUserEvent>>>> =
    std::sync::OnceLock::new();

unsafe extern "system" fn win32_ctrl_handler(ctrl_type: u32) -> i32 {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT};
    if matches!(
        ctrl_type,
        CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT
    ) {
        if let Some(lock) = CTRL_C_PROXY.get() {
            if let Ok(guard) = lock.lock() {
                if let Some(proxy) = guard.as_ref() {
                    let _ = proxy.send_event(TrayUserEvent::Shutdown);
                }
            }
        }
        // Give the UI thread a brief window to drop `LiveTray` cleanly, then force-exit if still alive.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(150));
            std::process::exit(130);
        });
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
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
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
}

pub(crate) fn apply_win11_backdrop(window: &Window, backdrop: sagui_core::style::WindowBackdrop) {
    use sagui_core::style::WindowBackdrop;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let backdrop_type: u32 = match backdrop {
        WindowBackdrop::None => return,
        WindowBackdrop::Mica => 2,    // DWMSBT_MAINWINDOW
        WindowBackdrop::Acrylic => 3, // DWMSBT_TRANSIENTWINDOW
        WindowBackdrop::Tabbed => 4,  // DWMSBT_TABBEDWINDOW
    };
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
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
}
