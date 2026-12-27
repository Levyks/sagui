//! The canvas of a page as a window, and the events of the browser.

pub(crate) mod dom;
pub mod event_loop;
pub(crate) mod page;
pub mod window;

pub use super::names::{application, event, keyboard};
pub use dpi;

pub mod error {
    /// What the browser did not have or not do.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OsError(pub(super) &'static str);

    impl std::fmt::Display for OsError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for OsError {}
}
