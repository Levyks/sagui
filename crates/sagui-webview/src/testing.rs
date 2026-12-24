//! A stand-in for the web engine, for headless tests. It shows nothing and loads
//! nothing: it records what a view is told, and the test plays the page.
//!
//! ```
//! # use sagui_webview::testing;
//! let pages = testing::install();
//! // Mount a view, render a frame, then:
//! assert_eq!(pages.count(), 0);
//! ```
//!
//! Views appear in the order they are first shown, and are numbered from 0. A view
//! that is retried is a new one, with a new number.

use super::WebViewError;
use super::page::{Backend, Command, Handlers, Loaded, Start, opens_outside};
use sagui_core::geometry::Rect;
use sagui_core::tree::{NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static INSTALLED: RefCell<Option<Records>> = const { RefCell::new(None) };
}

type Records = Rc<RefCell<Vec<Record>>>;

struct Record {
    state: PageState,
    handlers: Rc<Handlers>,
    events: NativeEvents,
}

/// What one view has been told.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct PageState {
    /// The address it is at. Empty when it shows markup.
    pub url: String,
    /// The markup it was given, if that is what it shows.
    pub html: String,
    /// Where the whole view is, in window coordinates.
    pub bounds: Rect,
    /// The part of `bounds` that shows.
    pub clip: Rect,
    pub visible: bool,
    /// Parts covered by popups, tooltips and toasts.
    pub holes: Vec<Rect>,
    pub has_focus: bool,
    pub scripts: Vec<String>,
    pub reloads: u32,
    pub backs: u32,
    pub forwards: u32,
    /// Addresses handed to the system's browser.
    pub opened_outside: Vec<String>,
    /// The view is gone: the slot was removed, failed or retried.
    pub dropped: bool,
}

/// The views of the stand-in. Dropping it puts the real engine back.
pub struct Pages(Records);

/// Puts the stand-in in place of the engine on this thread.
pub fn install() -> Pages {
    let records = Records::default();
    INSTALLED.with(|i| *i.borrow_mut() = Some(records.clone()));
    Pages(records)
}

impl Drop for Pages {
    fn drop(&mut self) {
        INSTALLED.with(|i| *i.borrow_mut() = None);
    }
}

impl Pages {
    /// How many views were made so far.
    pub fn count(&self) -> usize {
        self.0.borrow().len()
    }

    pub fn page(&self, index: usize) -> PageState {
        self.0.borrow()[index].state.clone()
    }

    fn of(&self, index: usize) -> (Rc<Handlers>, NativeEvents) {
        let records = self.0.borrow();
        (
            records[index].handlers.clone(),
            records[index].events.clone(),
        )
    }

    /// The page has loaded. Render a frame to see it shown.
    pub fn finish_loading(&self, index: usize) {
        self.of(index).1.ready();
    }

    /// The page cannot be loaded, or its engine crashed.
    pub fn fail(&self, index: usize, error: WebViewError) {
        let (handlers, events) = self.of(index);
        handlers.fail(&error, &events);
    }

    /// The page sends a message. Whether anything listens.
    pub fn send_message(&self, index: usize, text: &str) -> bool {
        let url = self.page(index).url;
        self.of(index).0.deliver(text.to_owned(), url)
    }

    /// The page tries to go to `url`, as by a link. Whether it may.
    pub fn follow_link(&self, index: usize, url: &str) -> bool {
        let allowed = self.of(index).0.allows(url, false);
        if allowed {
            let state = &mut self.0.borrow_mut()[index].state;
            url.clone_into(&mut state.url);
            state.html.clear();
        }
        allowed
    }

    /// The user clicks a link to `url` that asks for a new window.
    pub fn open_window(&self, index: usize, url: &str) {
        if opens_outside(url) {
            self.0.borrow_mut()[index]
                .state
                .opened_outside
                .push(url.to_owned());
        }
    }
}

struct StandIn {
    records: Records,
    index: usize,
}

impl StandIn {
    fn state<R>(&self, f: impl FnOnce(&mut PageState) -> R) -> R {
        f(&mut self.records.borrow_mut()[self.index].state)
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.state(|s| s.dropped = true);
    }
}

fn load(state: &mut PageState, source: Loaded) {
    (state.url, state.html) = if source.html {
        (String::new(), source.text)
    } else {
        (source.text, String::new())
    };
}

impl NativeView for StandIn {
    fn place(&mut self, p: &NativePlacement) {
        self.state(|s| {
            s.bounds = p.bounds;
            s.clip = p.clip;
            s.visible = p.visible;
            s.holes = p.holes.iter().map(|h| h.rect).collect();
        });
    }

    fn take_focus(&mut self, _: NativeFocus) {
        self.state(|s| s.has_focus = true);
    }

    fn release_focus(&mut self) {
        self.state(|s| s.has_focus = false);
    }
}

impl Backend for StandIn {
    fn apply(&mut self, command: Command) {
        self.state(|s| match command {
            Command::Load(source) => load(s, source),
            Command::Reload => s.reloads += 1,
            Command::Back => s.backs += 1,
            Command::Forward => s.forwards += 1,
            Command::Run(script) => s.scripts.push(script),
        });
    }
}

/// The stand-in's view, or `start` back when none is installed.
pub(crate) fn attach(start: Start<'_>) -> Result<Box<dyn Backend>, Start<'_>> {
    let Some(records) = INSTALLED.with(|i| i.borrow().clone()) else {
        return Err(start);
    };
    let mut state = PageState::default();
    load(&mut state, start.source);
    let index = {
        let mut records = records.borrow_mut();
        records.push(Record {
            state,
            handlers: start.handlers,
            events: start.events,
        });
        records.len() - 1
    };
    Ok(Box::new(StandIn { records, index }))
}
