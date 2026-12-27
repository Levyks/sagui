//! Where the pointer is, asked of the X server itself.

use crate::sys::dpi::PhysicalPosition;
use crate::sys::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use crate::sys::window::Window;
use std::cell::OnceCell;
use x11rb::protocol::xproto::ConnectionExt;
use x11rb::rust_connection::RustConnection;

/// The pointer relative to `window`, in physical pixels. `None` on Wayland,
/// which does not tell.
pub(crate) fn cursor_position(window: &Window) -> Option<PhysicalPosition<f64>> {
    thread_local! {
        static SERVER: OnceCell<Option<RustConnection>> = const { OnceCell::new() };
    }
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Xlib(xlib) = handle.as_raw() else {
        return None;
    };
    let id = u32::try_from(xlib.window).ok()?;
    SERVER.with(|server| {
        let server = server
            .get_or_init(|| x11rb::connect(None).ok().map(|(connection, _)| connection))
            .as_ref()?;
        let at = server.query_pointer(id).ok()?.reply().ok()?;
        Some(PhysicalPosition::new(at.win_x.into(), at.win_y.into()))
    })
}
