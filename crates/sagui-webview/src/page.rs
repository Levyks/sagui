//! What a web view does apart from the engine: following the app's URL and
//! handle, deciding where the page may go, and reporting failures. An engine is a
//! [`Backend`].

use super::{WebMessage, WebViewError, WebViewHandle};
use sagui_core::reactive::{ReactiveProp, ReactiveScope, untracked};
use sagui_core::tree::{NativeContent, NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Load(Loaded),
    Reload,
    Back,
    Forward,
    Run(String),
}

/// What to show: a URL, or markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Loaded {
    pub html: bool,
    pub text: String,
}

#[derive(Clone)]
pub(crate) struct Source {
    pub html: bool,
    pub text: ReactiveProp<String>,
}

impl Source {
    fn now(&self) -> Loaded {
        Loaded {
            html: self.html,
            text: untracked(|| self.text.eval()),
        }
    }
}

type Allow = Box<dyn Fn(&str) -> bool>;
type Receive = Box<dyn Fn(&WebMessage)>;
type Failed = Box<dyn Fn(&WebViewError)>;

/// The app's callbacks, shared with the engine's.
#[derive(Default)]
pub(crate) struct Handlers {
    pub navigate: Option<Allow>,
    pub message: Option<Receive>,
    pub error: Option<Failed>,
    /// The slot shows the failure and has no view.
    failed: Cell<bool>,
    /// It failed because nothing here can show a page.
    pub unsupported: Cell<bool>,
    /// The address the system's browser can be offered for, where there is no
    /// engine to show it.
    pub browser: RefCell<Option<String>>,
}

// Only an engine that hears of a page's moves asks these.
#[cfg_attr(
    not(any(windows, x11, target_os = "macos", feature = "headless")),
    allow(dead_code)
)]
impl Handlers {
    /// Whether the page may go to `url`; `by_app` if the app asked for it.
    pub fn allows(&self, url: &str, by_app: bool) -> bool {
        if by_app {
            return true;
        }
        if has_scheme(url, "file") {
            return false;
        }
        self.navigate.as_ref().is_none_or(|allow| allow(url))
    }

    pub fn deliver(&self, text: String, url: String) -> bool {
        let Some(f) = &self.message else { return false };
        f(&WebMessage { text, url });
        true
    }

    pub fn report(&self, error: &WebViewError) {
        if let Some(f) = &self.error {
            f(error);
        }
    }

    /// The view is of no more use: the slot drops it and offers a retry.
    pub fn fail(&self, error: &WebViewError, events: &NativeEvents) {
        self.failed.set(true);
        self.report(error);
        events.failed();
    }
}

fn has_scheme(url: &str, scheme: &str) -> bool {
    url.split_once(':')
        .is_some_and(|(s, _)| s.eq_ignore_ascii_case(scheme))
}

/// Whether a new window for `url` may be handed to the system, which would start
/// whatever program claims the address.
pub(crate) fn opens_outside(url: &str) -> bool {
    ["http", "https", "mailto"]
        .iter()
        .any(|scheme| has_scheme(url, scheme))
}

/// An engine's view. It is given the commands as they come and keeps what it
/// cannot do yet.
pub(crate) trait Backend: NativeView {
    fn apply(&mut self, command: Command);
}

/// What a backend is made from.
#[cfg_attr(not(any(windows, x11)), allow(dead_code))]
pub(crate) struct Start<'a> {
    pub host: &'a dyn Any,
    pub events: NativeEvents,
    pub placement: &'a NativePlacement,
    pub source: Loaded,
    pub handlers: Rc<Handlers>,
    pub data_folder: Option<PathBuf>,
}

type Queue = Rc<RefCell<Vec<Command>>>;

pub(crate) struct Page {
    source: Source,
    handlers: Rc<Handlers>,
    handle: Option<WebViewHandle>,
    data_folder: Option<PathBuf>,
    /// Commands on their way to the view.
    queue: Queue,
    /// Holds the effect that watches the URL and the handle. It lives as long as
    /// the slot, so that both are also heard while there is no view.
    scope: RefCell<Option<ReactiveScope>>,
}

impl Page {
    pub fn new(
        source: Source,
        handlers: Rc<Handlers>,
        handle: Option<WebViewHandle>,
        data_folder: Option<PathBuf>,
    ) -> Self {
        Self {
            source,
            handlers,
            handle,
            data_folder,
            queue: Queue::default(),
            scope: RefCell::new(None),
        }
    }

    fn watch(&self, events: NativeEvents) {
        let mut scope = self.scope.borrow_mut();
        if scope.is_some() {
            return;
        }
        let (source, handle) = (self.source.clone(), self.handle);
        let (handlers, queue) = (self.handlers.clone(), self.queue.clone());
        let mut last = None::<String>;
        let mut new = ReactiveScope::new();
        new.effect(move || {
            let text = source.text.eval();
            let mut commands = Vec::new();
            if let Some(handle) = handle
                && handle.queue.with(|q| !q.is_empty())
            {
                handle.queue.update(|q| commands = std::mem::take(q));
            }
            let changed = last.as_ref().is_some_and(|last| *last != text);
            last = Some(text.clone());
            if handlers.failed.get() {
                let again = changed || commands.contains(&Command::Reload);
                commands.retain(|c| *c != Command::Reload);
                queue.borrow_mut().append(&mut commands);
                if again {
                    handlers.failed.set(false);
                    events.retry();
                }
                return;
            }
            if changed {
                commands.insert(
                    0,
                    Command::Load(Loaded {
                        html: source.html,
                        text,
                    }),
                );
            }
            if !commands.is_empty() {
                queue.borrow_mut().append(&mut commands);
                events.changed();
            }
        });
        *scope = Some(new);
    }
}

struct Live {
    queue: Queue,
    backend: Box<dyn Backend>,
}

impl NativeView for Live {
    fn place(&mut self, placement: &NativePlacement) {
        let commands = std::mem::take(&mut *self.queue.borrow_mut());
        for command in commands {
            self.backend.apply(command);
        }
        self.backend.place(placement);
    }

    fn take_focus(&mut self, how: NativeFocus) {
        self.backend.take_focus(how);
    }

    fn release_focus(&mut self) {
        self.backend.release_focus();
    }
}

impl NativeContent for Page {
    fn attach(
        &self,
        host: &dyn Any,
        events: NativeEvents,
        placement: &NativePlacement,
    ) -> Result<Box<dyn NativeView>, String> {
        self.handlers.failed.set(false);
        // The view starts from the URL as it is now.
        self.queue
            .borrow_mut()
            .retain(|c| !matches!(c, Command::Load(_)));
        self.watch(events.clone());
        let source = self.source.now();
        let address = (!source.html && opens_outside(&source.text)).then(|| source.text.clone());
        self.handlers.browser.take();
        let start = Start {
            host,
            events,
            placement,
            source,
            handlers: self.handlers.clone(),
            data_folder: self.data_folder.clone(),
        };
        match backend(start) {
            Ok(backend) => Ok(Box::new(Live {
                queue: self.queue.clone(),
                backend,
            })),
            Err(error) => {
                self.handlers
                    .unsupported
                    .set(error == WebViewError::Unsupported);
                // Android opens no browser from here.
                if error == WebViewError::Unsupported
                    && cfg!(not(any(target_arch = "wasm32", target_os = "android")))
                {
                    *self.handlers.browser.borrow_mut() = address;
                }
                self.handlers.failed.set(true);
                self.handlers.report(&error);
                Err(error.to_string())
            }
        }
    }
}

/// Shows `url` in the system's browser.
pub(crate) fn open_in_system(url: String) {
    #[cfg(windows)]
    super::windows_view::open_in_system(url);
    #[cfg(all(unix, not(target_os = "android")))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        // Waited for on a thread, so that no dead process is left behind.
        std::thread::spawn(move || std::process::Command::new(program).arg(url).status());
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "android")))))]
    let _ = url;
}

fn backend(start: Start<'_>) -> Result<Box<dyn Backend>, WebViewError> {
    #[cfg(feature = "headless")]
    let start = match super::testing::attach(start) {
        Ok(stand_in) => return Ok(stand_in),
        Err(start) => start,
    };
    #[cfg(windows)]
    return super::windows_view::start(start);
    #[cfg(target_arch = "wasm32")]
    return super::web::start(start);
    #[cfg(target_os = "macos")]
    return super::mac_view::start(start);
    #[cfg(x11)]
    return super::linux_view::start(start);
    #[cfg(not(any(windows, x11, target_os = "macos", target_arch = "wasm32")))]
    {
        let _ = start;
        Err(WebViewError::Unsupported)
    }
}
