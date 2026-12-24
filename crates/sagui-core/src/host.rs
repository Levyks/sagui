//! Services a tree lends to the views it mounts: the UI dispatcher set by the host.
use crate::platform::UiDispatcher;
use std::cell::RefCell;

thread_local! {
    static CURRENT: RefCell<Option<UiDispatcher>> = const { RefCell::new(None) };
}

/// Restores the previous host services when dropped.
pub(crate) struct Entered(Option<UiDispatcher>);

impl Drop for Entered {
    fn drop(&mut self) {
        let previous = self.0.take();
        let _ = CURRENT.try_with(|current| current.replace(previous));
    }
}

pub(crate) fn enter(dispatcher: Option<UiDispatcher>) -> Entered {
    Entered(CURRENT.with(|current| current.replace(dispatcher)))
}

/// The dispatcher of the tree that is mounting the current view.
///
/// Call it while a view is built, then move the handle into callbacks or worker
/// threads. Returns `None` outside a mount and in a tree whose host set no
/// dispatcher. The desktop, browser and headless hosts all set one.
pub fn ui_dispatcher() -> Option<UiDispatcher> {
    CURRENT.with(|current| current.borrow().clone())
}
