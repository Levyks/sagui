//! Says why an application in a browser stopped. Without this, the console has
//! only the word "unreachable".

use std::panic::{set_hook, take_hook};

/// Writes panics to the console, unless the application set a hook of its own.
pub(crate) fn report() {
    let hook = take_hook();
    // The hook is gone now, so what is taken next is the one of the standard
    // library, which writes nothing in a browser.
    let default = take_hook();
    #[allow(ambiguous_wide_pointer_comparisons)]
    if std::ptr::eq(&*hook, &*default) {
        set_hook(Box::new(|panic| {
            web_sys::console::error_1(&panic.to_string().into());
        }));
    } else {
        set_hook(hook);
    }
}
