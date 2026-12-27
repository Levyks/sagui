//! What only some applications ask for: one function, told the moments it may care
//! about, so that an application which asks for none links none of it and pays one
//! test at each.

use crate::sys::event_loop::ActiveEventLoop;
use crate::sys::window::{Window, WindowAttributes, WindowId};
use sagui_core::app::App;
use sagui_core::geometry::Size;
use sagui_core::platform::{Identity, UiDispatcher};
use std::sync::{Arc, OnceLock};
use web_time::Instant;

pub(crate) enum Moment<'a> {
    /// Before there is any window.
    Start {
        app_id: Option<&'a str>,
        dispatcher: &'a UiDispatcher,
    },
    /// Before the main window is made, or a secondary one with a name.
    Make {
        name: Option<&'a str>,
        attrs: &'a mut WindowAttributes,
        event_loop: &'a ActiveEventLoop,
        min: Option<Size>,
        max: Option<Size>,
    },
    /// The window of the last `Make` is there, and shown.
    Made(&'a Arc<Window>),
    /// A window moved or changed its size.
    Changed(WindowId),
    /// A secondary window is about to be closed.
    Closing(WindowId),
    /// The loop has nothing to do; the time to be woken may be brought nearer.
    Idle(&'a mut Option<Instant>),
    /// The application is ending.
    Exit,
}

pub(crate) type Extra = Box<dyn FnMut(&mut Moment<'_>)>;

/// What `is_first_instance` adds, which an `App` does not know of.
pub(crate) static EARLY: OnceLock<fn(&mut Identity)> = OnceLock::new();

/// Tells a moment to what was asked for, if anything was.
#[inline(never)]
pub(crate) fn tell(identity: &mut Option<Box<Identity>>, moment: &mut Moment<'_>) {
    let extension = identity.as_mut().and_then(|i| i.extension.as_mut());
    if let Some(extra) = extension.and_then(|e| e.downcast_mut::<Extra>()) {
        extra(moment);
    }
}

/// Adds `more` after what is there.
pub(crate) fn chain(extra: &mut Option<Extra>, mut more: impl FnMut(&mut Moment<'_>) + 'static) {
    *extra = Some(match extra.take() {
        Some(mut before) => Box::new(move |moment| {
            before(moment);
            more(moment);
        }),
        None => Box::new(more),
    });
}

/// [`chain`] in what the configuration holds.
pub(crate) fn extend(identity: &mut Identity, more: impl FnMut(&mut Moment<'_>) + 'static) {
    let mut extra = identity
        .extension
        .take()
        .and_then(|e| e.downcast::<Extra>().ok())
        .map(|e| *e);
    chain(&mut extra, more);
    identity.extension = extra.map(|e| Box::new(e) as _);
}

pub(crate) fn add(app: App, more: impl FnMut(&mut Moment<'_>) + 'static) -> App {
    app.configure_host(|config| extend(config.identity.get_or_insert_default(), more))
}
