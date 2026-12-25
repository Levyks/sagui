//! Keeping the keyboard with the application's window while no page has it.
//!
//! X sends a key to the window under the pointer when that is inside the window
//! with the keyboard, so the pointer resting over a page would give the page
//! what is typed into a text box beside it. A passive grab of every key on the
//! application's window sends it there instead. It is taken on winit's own
//! connection, which is the one that has to receive the keys.
//!
//! The modifiers are left out. A grab holds the whole keyboard while its key is
//! down, so one on Alt or Super would keep the window manager from seeing
//! Alt+Tab and the like.

use std::cell::RefCell;
use std::collections::HashMap;
use x11_dl::xlib;

/// The views of one window.
#[derive(Default)]
struct Window {
    views: usize,
    /// The view which has the keyboard.
    holder: Option<u32>,
}

thread_local! {
    static WINDOWS: RefCell<HashMap<u32, Window>> = RefCell::default();
}

pub(crate) struct Keys {
    x: xlib::Xlib,
    display: *mut xlib::Display,
    window: u32,
    view: u32,
}

impl Keys {
    /// # Safety
    /// `display` is the connection of the application's window, used on this
    /// thread only and open for as long as this value lives.
    pub unsafe fn new(display: *mut xlib::Display, window: u32, view: u32) -> Option<Self> {
        let keys = Self {
            x: xlib::Xlib::open().ok()?,
            display,
            window,
            view,
        };
        WINDOWS.with_borrow_mut(|windows| {
            let state = windows.entry(window).or_default();
            state.views += 1;
            if state.holder.is_none() {
                keys.grab(true);
            }
        });
        Some(keys)
    }

    /// The view is about to get the keyboard.
    pub fn give(&self) {
        WINDOWS.with_borrow_mut(|windows| {
            if let Some(state) = windows.get_mut(&self.window) {
                state.holder = Some(self.view);
                self.grab(false);
            }
        });
    }

    /// The view has given it back, if it was the one that had it.
    pub fn take(&self) {
        WINDOWS.with_borrow_mut(|windows| {
            if let Some(state) = windows.get_mut(&self.window)
                && state.holder == Some(self.view)
            {
                state.holder = None;
                self.grab(true);
            }
        });
    }

    fn grab(&self, wanted: bool) {
        let window = self.window.into();
        // SAFETY: as promised to `new`; both take any window and report a gone
        // one through the error handler.
        unsafe {
            if wanted {
                (self.x.XGrabKey)(
                    self.display,
                    xlib::AnyKey,
                    xlib::AnyModifier,
                    window,
                    xlib::False,
                    xlib::GrabModeAsync,
                    xlib::GrabModeAsync,
                );
                self.leave_modifiers();
            } else {
                (self.x.XUngrabKey)(self.display, xlib::AnyKey, xlib::AnyModifier, window);
            }
            (self.x.XFlush)(self.display);
        }
    }

    /// # Safety
    /// As `grab`.
    unsafe fn leave_modifiers(&self) {
        // SAFETY: the mapping is read within its length of eight rows, and freed
        // once.
        unsafe {
            let map = (self.x.XGetModifierMapping)(self.display);
            if map.is_null() {
                return;
            }
            let len = 8 * usize::try_from((*map).max_keypermod).unwrap_or(0);
            for i in 0..len {
                let code = *(*map).modifiermap.add(i);
                // Zero is an empty place, and also `AnyKey`.
                if code != 0 {
                    let window = self.window.into();
                    (self.x.XUngrabKey)(self.display, code.into(), xlib::AnyModifier, window);
                }
            }
            (self.x.XFreeModifiermap)(map);
        }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.take();
        WINDOWS.with_borrow_mut(|windows| {
            if let Some(state) = windows.get_mut(&self.window) {
                state.views -= 1;
                if state.views == 0 {
                    self.grab(false);
                    windows.remove(&self.window);
                }
            }
        });
    }
}
