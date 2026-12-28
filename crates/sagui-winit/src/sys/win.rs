//! Windows and events of Windows.

mod drop;
pub mod event_loop;
mod icon;
mod ime;
mod keys;
mod proc;
#[cfg(test)]
mod tests;
mod theme;
pub mod window;

pub use super::names::{application, event, keyboard};
pub use dpi;
pub use raw_window_handle;

pub mod error {
    /// A call to Windows that failed, by its code.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OsError(pub(super) u32);

    impl OsError {
        pub(super) fn last() -> Self {
            // SAFETY: it only reads the thread's last error.
            Self(unsafe { windows_sys::Win32::Foundation::GetLastError() })
        }
    }

    impl std::fmt::Display for OsError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Windows error ")?;
            std::fmt::Display::fmt(&self.0, f)
        }
    }

    impl std::error::Error for OsError {}
}

/// `text` for Windows: UTF-16 with a zero at its end.
fn wide(text: &str) -> Vec<u16> {
    let mut units = sagui_core::utf16(text);
    units.push(0);
    units
}
