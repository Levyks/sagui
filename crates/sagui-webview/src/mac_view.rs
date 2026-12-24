//! The `WKWebView` side of the slot, through wry. **Never run**: it is only
//! compiled.
//!
//! An `NSView` cannot be clipped or have holes cut in it through wry, so the view
//! is hidden while anything would have to be cut from it.

use super::WebViewError;
use super::page::{Backend, Command, Handlers, Loaded, Start};
use sagui_core::geometry::Rect;
use sagui_core::tree::{NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{NewWindowResponse, WebView, WebViewBuilder, WebViewBuilderExtDarwin};

/// The slot's focus ring, which `NativePlacement::bounds` includes and which may
/// be cut without cutting the page.
const RING: f64 = 2.0;

/// Tells the slot when the page takes the keyboard and when Tab goes past either
/// end of it. `TOKEN` sets these apart from the page's own messages.
const BRIDGE: &str = r#"(() => {
  const post = window.ipc.postMessage.bind(window.ipc), say = t => post('TOKEN' + t);
  const list = () => [...document.querySelectorAll(
    'a[href],button,input,select,textarea,iframe,[tabindex],[contenteditable=true]')]
    .filter(e => !e.disabled && e.tabIndex >= 0 && e.getClientRects().length);
  addEventListener('mousedown', () => say('focus'), true);
  addEventListener('keydown', e => {
    if (e.key !== 'Tab') return;
    const all = list(), end = e.shiftKey ? all[0] : all[all.length - 1];
    if (all.length && document.activeElement !== end) return;
    e.preventDefault();
    say(e.shiftKey ? 'back' : 'next');
  }, true);
  Object.defineProperty(window, 'saguiFocus', {value: last => {
    const all = list();
    (last ? all[all.length - 1] : all[0])?.focus();
  }});
})()"#;

struct Frame {
    view: WebView,
    /// The address the app asked for, which `on_navigate` is not asked about.
    asked: Rc<RefCell<String>>,
    visible: Cell<bool>,
    focused: Cell<bool>,
}

pub(crate) fn start(start: Start<'_>) -> Result<Box<dyn Backend>, WebViewError> {
    let host = start
        .host
        .downcast_ref::<Arc<winit::window::Window>>()
        .ok_or(WebViewError::Unsupported)?;
    build(host, start.source, start.events, start.handlers)
        .map(|frame| Box::new(frame) as Box<dyn Backend>)
        .map_err(|e| WebViewError::Engine(e.to_string()))
}

fn build(
    host: &winit::window::Window,
    source: Loaded,
    events: NativeEvents,
    handlers: Rc<Handlers>,
) -> wry::Result<Frame> {
    let token = format!("sagui{:p}:", Rc::as_ptr(&handlers));
    let asked = Rc::new(RefCell::new(String::new()));
    let (navigate, app) = (handlers.clone(), asked.clone());
    let (message, leave, secret) = (handlers.clone(), events.clone(), token.clone());
    let (crash, lost) = (handlers, events.clone());
    let builder = WebViewBuilder::new()
        .with_visible(false)
        .with_focused(false)
        .with_initialization_script(BRIDGE.replace("TOKEN", &token))
        .with_navigation_handler(move |url| {
            let by_app = url.trim_end_matches('/') == app.borrow().trim_end_matches('/');
            navigate.allows(&url, by_app)
        })
        .with_ipc_handler(move |request| {
            let url = request.uri().to_string();
            let text = request.into_body();
            match text.strip_prefix(&secret) {
                Some("focus") => leave.focused(),
                Some("next") => leave.leave(false),
                Some("back") => leave.leave(true),
                _ => {
                    message.deliver(text, url);
                }
            }
        })
        // A page could open the system's browser at will: wry does not say
        // whether the user asked.
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_web_content_process_terminate_handler(move || {
            let ended = "the web content process ended".to_owned();
            crash.fail(&WebViewError::Crashed(ended), &lost);
        });
    let builder = if source.html {
        builder.with_html(source.text)
    } else {
        source.text.clone_into(&mut asked.borrow_mut());
        builder.with_url(source.text)
    };
    let view = builder.build_as_child(host)?;
    // wry does not say when a page cannot be loaded, so a view that waited for it
    // could load for ever.
    events.ready();
    Ok(Frame {
        view,
        asked,
        visible: Cell::new(false),
        focused: Cell::new(false),
    })
}

/// The part of the view to show, if it can be shown whole.
fn whole(p: &NativePlacement) -> Option<Rect> {
    let page = p.bounds.inset(-RING);
    let cut = p.clip.intersect(page) != page
        || p.holes
            .iter()
            .any(|hole| hole.rect.intersect(page).area() > 0.0);
    (p.visible && !cut).then(|| p.bounds.intersect(p.clip))
}

impl NativeView for Frame {
    fn place(&mut self, p: &NativePlacement) {
        let shown = whole(p);
        if let Some(r) = shown {
            let s = p.scale;
            let _ = self.view.set_bounds(wry::Rect {
                position: PhysicalPosition::new(r.x0 * s, r.y0 * s).into(),
                size: PhysicalSize::new(r.width() * s, r.height() * s).into(),
            });
        } else {
            self.release_focus();
        }
        self.visible.set(shown.is_some());
        let _ = self.view.set_visible(shown.is_some());
    }

    fn take_focus(&mut self, how: NativeFocus) {
        if !self.visible.get() {
            return;
        }
        self.focused.set(true);
        let _ = self.view.focus();
        let _ = match how {
            NativeFocus::First => self.view.evaluate_script("window.saguiFocus?.(false)"),
            NativeFocus::Last => self.view.evaluate_script("window.saguiFocus?.(true)"),
            NativeFocus::Restore => Ok(()),
        };
    }

    fn release_focus(&mut self) {
        // The view may also have taken the keyboard by a click, which the slot
        // then knows and this does not.
        if self.visible.get() || self.focused.replace(false) {
            let _ = self.view.focus_parent();
        }
    }
}

impl Backend for Frame {
    fn apply(&mut self, command: Command) {
        let _ = match command {
            Command::Load(source) if source.html => self.view.load_html(&source.text),
            Command::Load(source) => {
                source.text.clone_into(&mut self.asked.borrow_mut());
                self.view.load_url(&source.text)
            }
            Command::Reload => self.view.reload(),
            Command::Back => self.view.evaluate_script("history.back()"),
            Command::Forward => self.view.evaluate_script("history.forward()"),
            Command::Run(script) => self.view.evaluate_script(&script),
        };
    }
}
