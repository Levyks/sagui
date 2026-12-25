//! `App::app_id`, told to the system.

use winit::window::WindowAttributes;

/// Before the first window: Windows groups the taskbar by it, and shows notifications
/// under it.
#[cfg(windows)]
pub(crate) fn name_process(id: &str, icon: Option<&Icon>) {
    let _ = ICON.set(icon.cloned());
    let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
    // SAFETY: the string ends in a zero and lives through the call. If it fails, the
    // system goes by the program's path.
    unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

/// Straight-alpha RGBA8 pixels, their width and their height.
type Icon = (Vec<u8>, u32, u32);

/// The window icon, for the notifications of Windows.
#[cfg(windows)]
static ICON: std::sync::OnceLock<Option<Icon>> = std::sync::OnceLock::new();

#[cfg(windows)]
pub(crate) fn icon() -> Option<Icon> {
    ICON.get().cloned().flatten()
}

/// For the notifications of Linux.
#[cfg(x11)]
static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The application's title, which winit does not give back on X11 and Wayland.
#[cfg(x11)]
static TITLE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[cfg(x11)]
pub(crate) fn keep_title(title: &str) {
    let _ = TITLE.set(title.to_owned());
}

#[cfg(x11)]
pub(crate) fn title() -> &'static str {
    TITLE.get().map_or("", String::as_str)
}

#[cfg(x11)]
pub(crate) fn app_id() -> Option<&'static str> {
    ID.get().map(String::as_str)
}

#[cfg(x11)]
pub(crate) fn name_process(id: &str, _: Option<&Icon>) {
    let _ = ID.set(id.to_owned());
}

#[cfg(not(any(windows, x11)))]
pub(crate) fn name_process(_: &str, _: Option<&Icon>) {}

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
