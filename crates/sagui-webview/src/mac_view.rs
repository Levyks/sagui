//! The `WKWebView` side of the slot, through wry. **Never run**: it is only
//! compiled.
//!
//! An `NSView` cannot be clipped or have holes cut in it through wry, so the view
//! is hidden while anything would have to be cut from it.

use super::WebViewError;
use super::bridge::{Bridge, HANDLER};
use super::page::{Backend, Command, Handlers, Loaded, Start};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSString};
use objc2_web_kit::{WKScriptMessage, WKScriptMessageHandler, WKUserContentController};
use sagui_core::geometry::Rect;
use sagui_core::tree::{NativeEvents, NativeFocus, NativePlacement, NativeView};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{NewWindowResponse, WebView, WebViewBuilder, WebViewBuilderExtDarwin, WebViewExtMacOS};

/// The slot's focus ring, which `NativePlacement::bounds` includes and which may
/// be cut without cutting the page.
const RING: f64 = 2.0;

/// What the script's handler is made of.
struct Heard {
    bridge: Bridge,
    handlers: Rc<Handlers>,
    events: NativeEvents,
}

define_class!(
    // SAFETY: `NSObject` asks nothing of a subclass, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Heard]
    struct Listener;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: the method's signature is the protocol's.
    unsafe impl WKScriptMessageHandler for Listener {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _from: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: getters of the message WebKit hands over, on its thread.
            let (body, url) = unsafe {
                let url = message.frameInfo().request().URL();
                (message.body(), url.and_then(|url| url.absoluteString()))
            };
            let Ok(said) = body.downcast::<NSString>() else {
                return;
            };
            let url = url.map(|url| url.to_string()).unwrap_or_default();
            let heard = self.ivars();
            heard
                .bridge
                .heard(&said.to_string(), url, &heard.handlers, &heard.events);
        }
    }
);

/// Registers `heard` for what the view's script posts.
fn listen(view: &WebView, heard: Heard) -> Option<()> {
    let thread = MainThreadMarker::new()?;
    let listener = Listener::alloc(thread).set_ivars(heard);
    // SAFETY: the initializer of `NSObject`.
    let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
    // SAFETY: on the main thread; the controller keeps the handler it is given.
    unsafe {
        view.manager().addScriptMessageHandler_name(
            ProtocolObject::from_ref(&*listener),
            &NSString::from_str(HANDLER),
        );
    }
    Some(())
}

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
    let bridge = Bridge::new();
    let script = bridge.script(handlers.message.is_some(), true);
    let asked = Rc::new(RefCell::new(String::new()));
    let (navigate, app) = (handlers.clone(), asked.clone());
    let heard = Heard {
        bridge,
        handlers: handlers.clone(),
        events: events.clone(),
    };
    let (crash, lost) = (handlers, events.clone());
    let builder = WebViewBuilder::new()
        .with_visible(false)
        .with_focused(false)
        // Into the top frame only, which keeps the token from the others.
        .with_initialization_script(script)
        .with_navigation_handler(move |url| {
            let by_app = url.trim_end_matches('/') == app.borrow().trim_end_matches('/');
            navigate.allows(&url, by_app)
        })
        // A page could open the system's browser at will: wry does not say
        // whether the user asked.
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_web_content_process_terminate_handler(move || {
            let ended = "the web content process ended".to_owned();
            crash.fail(&WebViewError::Crashed(ended), &lost);
        });
    // Loaded after the handler is there for the script to find.
    let view = builder.build_as_child(host)?;
    // Without it the page would have no `window.ipc` and Tab would not leave it.
    let _ = listen(&view, heard);
    if source.html {
        view.load_html(&source.text)?;
    } else {
        source.text.clone_into(&mut asked.borrow_mut());
        view.load_url(&source.text)?;
    }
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
        // handles every NativeFocus
        let _ = match how {
            NativeFocus::First => self.view.evaluate_script("window.saguiFocus?.(false)"),
            NativeFocus::Last => self.view.evaluate_script("window.saguiFocus?.(true)"),
            NativeFocus::Restore => Ok(()),
            _ => Ok(()),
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
