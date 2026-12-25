//! A web page in a sagui layout, drawn by the system's own web engine: WebView2
//! on Windows, an `iframe` in the web build. Nothing is shipped with the app.
//!
//! ```no_run
//! # use sagui_webview::{web_view, web_view_handle};
//! let handle = web_view_handle();
//! let page = web_view("https://example.com")
//!     .handle(handle)
//!     .on_navigate(|url| url.starts_with("https://example.com/"))
//!     .on_message(|message| {
//!         if message.url.starts_with("https://example.com/") {
//!             println!("{}", message.text);
//!         }
//!     });
//! handle.run_script("document.title = 'Hello'");
//! ```
//!
//! # Messages
//!
//! The page calls `window.ipc.postMessage("..")` to reach
//! [`on_message`](WebView::on_message). **Check [`WebMessage::url`] before acting
//! on a message.** A web view goes where links, redirects and scripts take it, so
//! the page talking to you may not be the one you asked for, and whatever it says
//! is input from a stranger. Compare the whole origin (scheme, host and port), with
//! the `/` after it: `https://example.com.evil.test/` also starts with
//! `https://example.com`. [`on_navigate`](WebView::on_navigate) keeps the view on
//! your own pages in the first place. A
//! frame from elsewhere inside the page cannot send. A frame of the page's own
//! origin can do all the page can.
//!
//! # What a page cannot do
//!
//! Developer tools are only there in debug builds. A page cannot take the view to
//! a `file:` address, and files cannot be dropped onto it. A link that asks for a
//! new window opens in the system's browser, if the user clicked it and it is an
//! `http`, `https` or `mailto` address; nothing else opens one. Without an
//! `on_message` handler, messages go nowhere.
//!
//! What the engine itself asks the user about stays the engine's: camera,
//! microphone and location prompts, and downloads.
//!
//! # Limits
//!
//! The system draws the page in a window of its own, above the app's pixels:
//!
//! - Popups, tooltips, toasts and drag previews show through holes cut in the
//!   page. Their shadows and see-through parts do not blend with it, and a
//!   dialog hides the page, because its dimmed backdrop cannot cover it.
//! - While the page has the keyboard, keys go to the page: app shortcuts and Esc
//!   do not reach sagui. Tab and Shift+Tab still leave the page at its ends.
//! - The mouse wheel over the page scrolls the page only; at the page's end it
//!   does not go on to scroll what is around it.
//! - Transforms, opacity and animations do not apply to the page.
//! - The engine's processes take memory of their own, about 300 MB of working
//!   set for one page.
//! - [`html`](WebView::html) takes up to 2 MB of markup.
//!
//! On Windows the engine keeps its cache and cookies in
//! `%LOCALAPPDATA%\<program name>\WebView2`, unless
//! [`data_folder`](WebView::data_folder) says otherwise.
//!
//! # In the web build
//!
//! The view is an `iframe` over the canvas, clipped around popups. The browser
//! keeps the page apart from the app, which also means:
//!
//! - **A page can refuse to be framed** (`X-Frame-Options`, `frame-ancestors`).
//!   The browser does not say so: the view counts as loaded and shows what the
//!   browser shows. No load failure reaches
//!   [`on_error`](WebView::on_error) and there is no Retry.
//! - [`on_navigate`](WebView::on_navigate) is never asked: a browser does not
//!   tell where a frame is going. The sandbox stops the page from taking the app
//!   itself anywhere.
//! - Markup given to [`html`](WebView::html) sends with `window.ipc.postMessage`
//!   as elsewhere. Other pages use `window.parent.postMessage(text, "*")`, and
//!   only texts arrive. [`WebMessage::url`] is then the sender's origin followed
//!   by `/`, not the whole address, or `null` for a page without an origin, which
//!   includes every page reached from markup of the app's own.
//! - [`run_script`](WebViewHandle::run_script) only reaches markup of the app's
//!   own. [`back`](WebViewHandle::back) and [`forward`](WebViewHandle::forward)
//!   do nothing, and [`reload`](WebViewHandle::reload) loads what the app last
//!   gave, not where the page has gone since.
//! - Tab goes through the page and leaves it at either end, also for a page of
//!   another origin, but cannot be told to start at its last control: it goes in
//!   where the page last had the focus, or at its start.
//! - A page cannot use alerts, downloads, the camera or the microphone, or move
//!   the app's window. A page on the app's own origin is shut out of that origin,
//!   so it has no cookies or storage.
//! - New windows are up to the browser's popup blocker.
//! - A canvas that the host page moves without resizing it takes the page along
//!   at the next frame.
//! - [`data_folder`](WebView::data_folder) does nothing.
//!
//! # On Linux
//!
//! Pages show on X11, in `WebKitGTK`, clipped around popups as on Windows. An
//! application with a web view needs GTK 3 and `libwebkit2gtk-4.1` to start at
//! all, and to be built, their development packages. It has been run on Debian 13
//! under WSL2 on a virtual X server without a window manager, **not on a real
//! desktop**.
//!
//! - On Wayland there is no view: it fails with
//!   [`WebViewError::Unsupported`] and, for a web address, offers to open it in
//!   the system's browser. So does the X11 window of a session where GTK will not
//!   start.
//! - While no page has the keyboard, the application grabs its keys on its own
//!   window, so that the pointer resting over a page does not take what is typed
//!   beside it.
//! - [`on_navigate`](WebView::on_navigate) is asked about where frames inside a
//!   page go too, which on Windows it is not.
//! - A script run by the first page of a second or later view may see it at
//!   200 by 200 pixels while it loads; its size follows at once.
//!
//! # On macOS
//!
//! **It has not been run.** On macOS pages show in a `WKWebView`, with less than
//! on Windows: the view is hidden while it is partly scrolled out of sight or
//! anything is drawn over it, a page that cannot be loaded is left blank, new
//! windows do not open and [`data_folder`](WebView::data_folder) does nothing.
//!
//! # Tests
//!
//! With the `headless` feature, `testing::install` puts a stand-in in place of
//! the engine, so that a headless test can see what a view was told and play the
//! page's part.

use sagui_core::localization::Message;
use sagui_core::reactive::{IntoReactive, ReactiveProp, RwSignal, signal};
use sagui_core::tree::{NativeCover, NativeStatus, UiTree, View, ViewExt, native_view};
use sagui_widgets::{label, localized_button, vstack};
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(any(test, x11, target_os = "macos"))]
mod bridge;
#[cfg(any(test, target_arch = "wasm32"))]
mod clip;
#[cfg(x11)]
mod linux_keys;
#[cfg(x11)]
mod linux_view;
#[cfg(target_os = "macos")]
mod mac_view;
mod page;
#[cfg(feature = "headless")]
pub mod testing;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(windows)]
mod windows_view;

use page::{Command, Handlers, Page, Source, open_in_system};

/// Why a page could not be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WebViewError {
    /// The system's web engine is not there, or would not start.
    Engine(String),
    /// The page could not be loaded. The text is the engine's reason.
    Load(String),
    /// A process of the engine ended while the page was up.
    Crashed(String),
    /// This platform or host has no web view.
    Unsupported,
}

impl std::fmt::Display for WebViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Engine(why) => write!(f, "The web engine is not available: {why}"),
            Self::Load(why) => write!(f, "The page could not be loaded: {why}"),
            Self::Crashed(why) => write!(f, "The page stopped working: {why}"),
            Self::Unsupported => f.write_str("Web pages cannot be shown here"),
        }
    }
}

impl std::error::Error for WebViewError {}

/// What a page sent with `window.ipc.postMessage`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WebMessage {
    pub text: String,
    /// The address of the page that sent it. Check it, see the
    /// [crate docs](crate#messages).
    pub url: String,
}

/// The version of the installed web engine, or why there is none.
pub fn runtime_version() -> Result<String, WebViewError> {
    #[cfg(any(windows, x11, target_os = "macos"))]
    return wry::webview_version().map_err(|e| WebViewError::Engine(e.to_string()));
    #[cfg(target_arch = "wasm32")]
    return Ok("the browser".to_owned());
    #[cfg(not(any(windows, x11, target_os = "macos", target_arch = "wasm32")))]
    Err(WebViewError::Unsupported)
}

/// Tells a web view what to do. Create one with [`web_view_handle`] and give it to
/// [`WebView::handle`].
///
/// It is `Copy` and belongs to the component that made it, like a signal. What is
/// asked before the view exists, or while its page is loading, waits for it. Use
/// one handle per view.
#[derive(Debug, Clone, Copy)]
pub struct WebViewHandle {
    queue: RwSignal<Vec<Command>>,
}

/// Creates a [`WebViewHandle`].
pub fn web_view_handle() -> WebViewHandle {
    WebViewHandle {
        queue: signal(Vec::new()),
    }
}

impl WebViewHandle {
    /// Loads the page again. A view that failed starts over.
    pub fn reload(self) {
        self.ask(Command::Reload);
    }

    /// Goes to the page before, if there is one.
    pub fn back(self) {
        self.ask(Command::Back);
    }

    /// Goes to the page after, if there is one.
    pub fn forward(self) {
        self.ask(Command::Forward);
    }

    /// Runs JavaScript in the page. What it returns is not reported; let the script
    /// send it with `window.ipc.postMessage`. Never build a script out of text you
    /// did not write without encoding it.
    /// The engine counts it as the user's doing, so it may open a new window.
    pub fn run_script(self, script: impl Into<String>) {
        self.ask(Command::Run(script.into()));
    }

    fn ask(self, command: Command) {
        self.queue.update(|queue| queue.push(command));
    }
}

/// A web page. See [`web_view`].
pub struct WebView {
    source: Source,
    handlers: Handlers,
    handle: Option<WebViewHandle>,
    data_folder: Option<PathBuf>,
}

/// Shows the page at `url`, a text or anything reactive that gives one; the view
/// follows it when it changes. It fills the width and is 150 DIP tall unless sized.
///
/// Until the page has loaded the slot says so; if the engine or the page fails it
/// says that instead, with a button to try again. The raw reason only goes to
/// [`on_error`](WebView::on_error).
pub fn web_view(url: impl IntoReactive<String>) -> WebView {
    WebView::new(url.into_reactive())
}

impl WebView {
    fn new(url: ReactiveProp<String>) -> Self {
        Self {
            source: Source {
                html: false,
                text: url,
            },
            handlers: Handlers::default(),
            handle: None,
            data_folder: None,
        }
    }

    /// Shows this markup instead of the page at the URL.
    pub fn html(mut self, html: impl IntoReactive<String>) -> Self {
        self.source = Source {
            html: true,
            text: html.into_reactive(),
        };
        self
    }

    /// Reload, back, forward and scripts.
    pub fn handle(mut self, handle: WebViewHandle) -> Self {
        self.handle = Some(handle);
        self
    }

    /// Asked before the page goes anywhere by itself, through a link, a redirect
    /// or a script; `false` stops it. Not asked about what the app loads.
    pub fn on_navigate(mut self, allow: impl Fn(&str) -> bool + 'static) -> Self {
        self.handlers.navigate = Some(Box::new(allow));
        self
    }

    /// What the page sends. **Check [`WebMessage::url`]**, see the
    /// [crate docs](crate#messages).
    pub fn on_message(mut self, f: impl Fn(&WebMessage) + 'static) -> Self {
        self.handlers.message = Some(Box::new(f));
        self
    }

    /// Called when the engine or the page fails, with why.
    pub fn on_error(mut self, f: impl Fn(&WebViewError) + 'static) -> Self {
        self.handlers.error = Some(Box::new(f));
        self
    }

    /// Where the engine keeps cookies and cache. Default: a folder named after the
    /// program under `%LOCALAPPDATA%`.
    pub fn data_folder(mut self, path: impl Into<PathBuf>) -> Self {
        self.data_folder = Some(path.into());
        self
    }
}

/// What the slot shows while there is no page to show.
fn cover(cx: &NativeCover<'_>, handlers: &Rc<Handlers>) -> impl View + use<> {
    let failed = cx.status == NativeStatus::Failed;
    let unsupported = failed && handlers.unsupported.get();
    let text = cx.localization.message(match (failed, unsupported) {
        (_, true) => Message::PageUnsupported,
        (true, _) => Message::PageFailed,
        _ => Message::Loading,
    });
    let text = text.to_owned();
    let retry = cx.retry.clone();
    let button = failed.then(|| {
        if handlers.browser.borrow().is_some() {
            // Trying again would not bring an engine.
            let handlers = handlers.clone();
            localized_button(Message::OpenInBrowser).on_click(move || {
                if let Some(url) = handlers.browser.borrow().clone() {
                    open_in_system(url);
                }
            })
        } else {
            localized_button(Message::Retry).on_click(move || retry())
        }
    });
    vstack((
        label(text),
        button.map(ViewExt::boxed).unwrap_or_else(|| ().boxed()),
    ))
    .gap(8.0)
    .align(sagui_core::style::Alignment::Center)
}

impl View for WebView {
    fn build(self, tree: &mut UiTree) -> sagui_core::id::NodeId {
        let handlers = Rc::new(self.handlers);
        let page = Page::new(self.source, handlers.clone(), self.handle, self.data_folder);
        native_view(page)
            .cover(move |cx| cover(cx, &handlers))
            .build(tree)
    }
}
