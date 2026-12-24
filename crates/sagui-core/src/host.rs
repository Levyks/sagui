//! Services a tree lends to the views it mounts: the UI dispatcher set by the
//! host and the tree's timers.
use crate::{platform::UiDispatcher, timer::Timers};
use std::cell::RefCell;

/// What a tree offers while one of its views is being built.
#[derive(Clone)]
pub(crate) struct Host {
    pub dispatcher: Option<UiDispatcher>,
    pub timers: Timers,
}

thread_local! {
    static CURRENT: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// Restores the previous host services when dropped.
pub(crate) struct Entered(Option<Host>);

impl Drop for Entered {
    fn drop(&mut self) {
        let previous = self.0.take();
        let _ = CURRENT.try_with(|current| current.replace(previous));
    }
}

pub(crate) fn enter(host: Host) -> Entered {
    Entered(CURRENT.with(|current| current.replace(Some(host))))
}

pub(crate) fn timers() -> Option<Timers> {
    CURRENT.with(|current| current.borrow().as_ref().map(|host| host.timers.clone()))
}

/// The dispatcher of the tree that is mounting the current view.
///
/// Call it while a view is built, then move the handle into callbacks or worker
/// threads. Returns `None` outside a mount and in a tree whose host set no
/// dispatcher. The desktop, browser and headless hosts all set one.
pub fn ui_dispatcher() -> Option<UiDispatcher> {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .and_then(|host| host.dispatcher.clone())
    })
}
