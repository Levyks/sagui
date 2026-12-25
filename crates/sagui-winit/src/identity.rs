//! `App::app_id`, told to the system.

use winit::window::WindowAttributes;

/// Before the first window: Windows groups the taskbar by it, and shows notifications
/// under it.
#[cfg(windows)]
pub(crate) fn name_process(id: &str) {
    let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
    // SAFETY: the string ends in a zero and lives through the call. If it fails, the
    // system goes by the program's path.
    unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

#[cfg(not(windows))]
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
