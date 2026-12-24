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
//! - A scroll viewer does not scroll a focused page into view (nor any control).
//! - The engine's processes take memory of their own, about 300 MB of working
//!   set for one page.
//!
//! Only Windows shows pages so far. The engine keeps its cache and cookies in
//! `%LOCALAPPDATA%\<program name>\WebView2`, unless
//! [`data_folder`](WebView::data_folder) says otherwise.

use sagui_core::localization::Message;
use sagui_core::tree::{NativeCover, NativeStatus, UiTree, View, ViewExt, native_view};
use sagui_widgets::{label, localized_button, vstack};
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(windows)]
mod windows_view;

/// Why a page could not be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebViewError {
    /// The system's web engine is not there, or would not start.
    Engine(String),
    /// The page could not be loaded. The text is the engine's reason.
    Load(String),
    /// This platform or host has no web view.
    Unsupported,
}

impl std::fmt::Display for WebViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Engine(why) => write!(f, "The web engine is not available: {why}"),
            Self::Load(why) => write!(f, "The page could not be loaded: {why}"),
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
    data_folder: Option<PathBuf>,
}

/// A web page. See [`web_view`].
pub struct WebView(Page);

/// Shows the page at `url`. It fills the width and is 150 DIP tall unless sized.
///
/// Until the page has loaded the slot says so; if the engine or the page fails it
/// says that instead, with a button to try again. The raw reason only goes to
/// [`on_error`](WebView::on_error).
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
            data_folder: None,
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

    /// Called when the engine or the page fails, with why.
    pub fn on_error(mut self, f: impl Fn(&WebViewError) + 'static) -> Self {
        self.0.error = Some(Rc::new(f));
        self
    }

    /// Where the engine keeps cookies and cache. Default: a folder named after the
    /// program under `%LOCALAPPDATA%`.
    pub fn data_folder(mut self, path: impl Into<PathBuf>) -> Self {
        self.0.data_folder = Some(path.into());
        self
    }
}

/// What the slot shows while there is no page to show.
fn cover(cx: &NativeCover<'_>) -> impl View + use<> {
    let text = cx.localization.message(match cx.status {
        NativeStatus::Failed => Message::PageFailed,
        _ => Message::Loading,
    });
    let text = text.to_owned();
    let retry = cx.retry.clone();
    let failed = cx.status == NativeStatus::Failed;
    let button = failed.then(|| localized_button(Message::Retry).on_click(move || retry()));
    vstack((
        label(text),
        button.map(ViewExt::boxed).unwrap_or_else(|| ().boxed()),
    ))
    .gap(8.0)
    .align(sagui_core::style::Alignment::Center)
}

impl View for WebView {
    fn build(self, tree: &mut UiTree) -> sagui_core::id::NodeId {
        native_view(self.0).cover(cover).build(tree)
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
