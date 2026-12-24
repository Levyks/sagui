//! A web page in a sagui layout, like an iframe, drawn by the system's own web
//! engine (WebView2 on Windows). Nothing is shipped with the app.
//!
//! ```no_run
//! # use sagui_webview::web_view;
//! let page = web_view("https://example.com")
//!     .on_navigate(|url| url.starts_with("https://example.com/"))
//!     .on_message(|text| println!("{text}"));
//! ```
//!
//! The page calls `window.ipc.postMessage("..")` to reach `on_message`.

use sagui_core::tree::{NativeSlot, UiTree, View, native_view};
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(windows)]
mod windows_view;

/// Why a page could not be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebViewError {
    /// The system's web engine is not there, or would not start.
    Engine(String),
    /// This platform or host has no web view.
    Unsupported,
}

impl std::fmt::Display for WebViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Engine(why) => write!(f, "The web engine is not available: {why}"),
            Self::Unsupported => f.write_str("Web pages cannot be shown here"),
        }
    }
}

impl std::error::Error for WebViewError {}

/// The version of the installed web engine, or why there is none.
pub fn runtime_version() -> Result<String, WebViewError> {
    #[cfg(windows)]
    return wry::webview_version().map_err(|e| WebViewError::Engine(e.to_string()));
    #[cfg(not(windows))]
    Err(WebViewError::Unsupported)
}

#[derive(Clone)]
enum Source {
    Url(String),
    Html(String),
}

type Allow = Rc<dyn Fn(&str) -> bool>;
type Text = Rc<dyn Fn(&str)>;
type Failed = Rc<dyn Fn(&WebViewError)>;

#[derive(Clone)]
struct Page {
    source: Source,
    navigate: Option<Allow>,
    message: Option<Text>,
    error: Option<Failed>,
    data_directory: Option<PathBuf>,
}

/// A web page. See [`web_view`].
pub struct WebView(Page);

/// Shows the page at `url`. Sized like any view; 150 DIP tall unless told.
pub fn web_view(url: impl Into<String>) -> WebView {
    WebView::new(Source::Url(url.into()))
}

/// Shows a page written here.
pub fn web_view_html(html: impl Into<String>) -> WebView {
    WebView::new(Source::Html(html.into()))
}

impl WebView {
    fn new(source: Source) -> Self {
        Self(Page {
            source,
            navigate: None,
            message: None,
            error: None,
            data_directory: None,
        })
    }

    /// Asked before the page goes anywhere; `false` stops it.
    pub fn on_navigate(mut self, allow: impl Fn(&str) -> bool + 'static) -> Self {
        self.0.navigate = Some(Rc::new(allow));
        self
    }

    /// What the page sends with `window.ipc.postMessage`.
    pub fn on_message(mut self, f: impl Fn(&str) + 'static) -> Self {
        self.0.message = Some(Rc::new(f));
        self
    }

    pub fn on_error(mut self, f: impl Fn(&WebViewError) + 'static) -> Self {
        self.0.error = Some(Rc::new(f));
        self
    }

    /// Where the engine keeps cookies and cache. Default: a folder named after the
    /// program under `%LOCALAPPDATA%`.
    pub fn data_directory(mut self, path: impl Into<PathBuf>) -> Self {
        self.0.data_directory = Some(path.into());
        self
    }
}

impl View for WebView {
    fn build(self, tree: &mut UiTree) -> sagui_core::id::NodeId {
        let slot: NativeSlot = native_view(self.0);
        slot.build(tree)
    }
}

#[cfg(not(windows))]
impl sagui_core::tree::NativeContent for Page {
    fn attach(
        &self,
        _: &dyn std::any::Any,
        _: sagui_core::tree::NativeEvents,
        _: &sagui_core::tree::NativePlacement,
    ) -> Result<Box<dyn sagui_core::tree::NativeView>, String> {
        let error = WebViewError::Unsupported;
        if let Some(f) = &self.error {
            f(&error);
        }
        Err(error.to_string())
    }
}
