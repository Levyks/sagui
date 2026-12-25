//! `App::app_id`, told to the system.

use winit::window::WindowAttributes;

/// Before the first window: Windows groups the taskbar by it, and shows notifications
/// under it.
#[cfg(windows)]
#[cold]
#[inline(never)]
pub(crate) fn name_process(id: &str) {
    // `App::app_id` lets in 128 ASCII characters at most. Written out by hand, since
    // every application carries this.
    let mut wide = [0_u16; 129];
    for (wide, byte) in wide.iter_mut().zip(id.bytes().take(128)) {
        *wide = byte.into();
    }
    // SAFETY: the string ends in a zero and lives through the call. If it fails, the
    // system goes by the program's path.
    unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

/// For the notifications of Linux.
#[cfg(x11)]
static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The application's title, for notifications: winit does not give it back on X11
/// and Wayland, and on Windows the window in front may bear another.
#[cfg(any(windows, x11))]
static TITLE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[cfg(any(windows, x11))]
pub(crate) fn keep_title(title: &str) {
    let _ = TITLE.set(title.to_owned());
}

#[cfg(any(windows, x11))]
pub(crate) fn title() -> &'static str {
    TITLE.get().map_or("", String::as_str)
}

#[cfg(x11)]
pub(crate) fn app_id() -> Option<&'static str> {
    ID.get().map(String::as_str)
}

#[cfg(x11)]
pub(crate) fn name_process(id: &str) {
    let _ = ID.set(id.to_owned());
}

#[cfg(not(any(windows, x11)))]
pub(crate) fn name_process(_: &str) {}

/// The class of a window on X11 and the application of one on Wayland, by which a
/// desktop finds the `.desktop` file, and with it the icon.
#[cfg(x11)]
pub(crate) fn name_window(attrs: WindowAttributes, id: Option<&str>) -> WindowAttributes {
    use winit::platform::{wayland, x11};
    let Some(id) = id else {
        return attrs;
    };
    let attrs = x11::WindowAttributesExtX11::with_name(attrs, id, id);
    wayland::WindowAttributesExtWayland::with_name(attrs, id, id)
}

#[cfg(not(x11))]
pub(crate) fn name_window(attrs: WindowAttributes, _: Option<&str>) -> WindowAttributes {
    attrs
}
