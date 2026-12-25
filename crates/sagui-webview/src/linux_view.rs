//! The `WebKitGTK` side of the slot, through wry, on X11: the view is a child of
//! the application's window, shaped to what may be seen of it. GTK runs beside
//! the window's event loop, see `sagui_winit::gtk_loop`.
//!
//! What the keyboard does between the two is in `linux_keys`.

use super::WebViewError;
use super::bridge::{Bridge, HANDLER};
use super::linux_keys::Keys;
use super::page::{Backend, Command, Handlers, Loaded, Start, open_in_system, opens_outside};
use gdkx11::X11Window;
use gtk::cairo::{RectangleInt, Region};
use gtk::gdk;
use gtk::glib::{self, object::Cast};
use gtk::prelude::{GtkWindowExt, WidgetExt};
use javascriptcore::ValueExt;
use sagui_core::geometry::Rect;
use sagui_core::tree::{NativeEvents, NativeFocus, NativePlacement, NativeView};
use sagui_winit::gtk_loop::{self, GtkLoop};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use webkit2gtk::{
    LoadEvent, NavigationAction, NavigationPolicyDecision, NavigationPolicyDecisionExt,
    NetworkError, PolicyDecisionExt, PolicyDecisionType, PolicyError, URIRequestExt,
    UserContentManagerExt, WebViewExt,
};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{WebContext, WebViewBuilder, WebViewExtUnix};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    ClipOrdering, ConnectionExt as _, InputFocus, QueryTreeReply, Rectangle,
};
use x11rb::rust_connection::RustConnection;

/// The view's X window, over a connection of its own.
struct Child {
    x: RustConnection,
    window: u32,
    view: u32,
    keys: Keys,
}

impl Child {
    fn input_focus(&self) -> Option<u32> {
        let asked = self.x.get_input_focus().ok()?;
        Some(asked.reply().ok()?.focus)
    }

    fn tree(&self, window: u32) -> Option<QueryTreeReply> {
        self.x.query_tree(window).ok()?.reply().ok()
    }

    /// Whether `window` is `top` or somewhere inside it.
    fn within(&self, mut window: u32, top: u32) -> bool {
        // 0 is no window and 1 is wherever the pointer is.
        while window > 1 {
            if window == top {
                return true;
            }
            let Some(tree) = self.tree(window) else {
                break;
            };
            window = tree.parent;
        }
        false
    }

    /// Whether the keyboard is with the application: its window or inside it.
    fn app_has_focus(&self) -> bool {
        let focus = self.input_focus();
        focus.is_some_and(|focus| self.within(focus, self.window))
    }

    /// The window `GTK` listens on, inside the one the view is moved and shaped
    /// with. Keys sent to the outer one are heard by nobody, unless the pointer
    /// happens to be over the page.
    fn keyboard(&self) -> u32 {
        let inner = self
            .tree(self.view)
            .and_then(|tree| tree.children.last().copied());
        inner.unwrap_or(self.view)
    }

    fn focus(&self, window: u32) {
        // Refused if the window is not viewable, which is as good as done.
        if let Ok(asked) = self
            .x
            .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)
        {
            asked.ignore_error();
        }
        let _ = self.x.flush();
    }

    /// Keeps the view to `region` of itself, and lets it be pressed there only
    /// if `input`. X's shape extension clips what is inside the view too.
    fn shape(&self, region: &Region, input: bool) {
        let rects: Vec<Rectangle> = (0..region.num_rectangles())
            .map(|i| {
                let r = region.rectangle(i);
                Rectangle {
                    x: r.x() as i16,
                    y: r.y() as i16,
                    width: r.width() as u16,
                    height: r.height() as u16,
                }
            })
            .collect();
        let none: &[Rectangle] = &[];
        for (kind, rects) in [
            (SK::BOUNDING, rects.as_slice()),
            (SK::INPUT, if input { rects.as_slice() } else { none }),
        ] {
            let _ = self.x.shape_rectangles(
                SO::SET,
                kind,
                ClipOrdering::UNSORTED,
                self.view,
                0,
                0,
                rects,
            );
        }
    }

    /// Waits for the server to have done what was asked of it here.
    fn sync(&self) {
        let _ = self.x.get_input_focus().map(|asked| asked.reply());
    }

    fn give(&self) {
        self.keys.give();
        self.focus(self.keyboard());
    }

    fn take(&self) {
        // Only if the view has it: the application may not be the active one.
        let focus = self.input_focus();
        if focus.is_some_and(|focus| self.within(focus, self.view)) {
            self.focus(self.window);
        }
        self.keys.take();
    }
}

struct Frame {
    // Dropped in this order: the page's handle, the view, its context, and GTK
    // last, which has to see the view go.
    page: webkit2gtk::WebView,
    view: Option<wry::WebView>,
    _context: Box<WebContext>,
    child: Rc<Child>,
    /// The next navigation is the app's.
    by_app: Rc<Cell<bool>>,
    loaded: Rc<Cell<bool>>,
    /// Scripts waiting for a page to run in.
    scripts: Vec<String>,
    shown: Option<Shown>,
    visible: bool,
    _gtk: GtkLoop,
}

/// What was last placed, in the screen's pixels.
#[derive(PartialEq)]
struct Shown {
    bounds: (i32, i32, i32, i32),
    clip: (i32, i32, i32, i32),
    holes: Vec<((i32, i32, i32, i32), i32)>,
    input: bool,
    zoom: f64,
}

/// What makes a page's pixel as large as a tree's: GTK has a scale of its own.
fn zoom(page: &webkit2gtk::WebView, scale: f64) -> f64 {
    scale / f64::from(page.scale_factor().max(1))
}

fn engine(error: impl std::fmt::Display) -> WebViewError {
    WebViewError::Engine(error.to_string())
}

pub(crate) fn start(start: Start<'_>) -> Result<Box<dyn Backend>, WebViewError> {
    let host = start
        .host
        .downcast_ref::<Arc<winit::window::Window>>()
        .ok_or(WebViewError::Unsupported)?;
    let window = match host.window_handle().map_err(engine)?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).map_err(engine)?,
        // Wayland has no child windows of another toolkit.
        _ => return Err(WebViewError::Unsupported),
    };
    let gtk = gtk_loop::start().map_err(|why| {
        eprintln!("sagui: no web view: {why}");
        WebViewError::Unsupported
    })?;
    build(host, window, gtk, start).map(|frame| Box::new(frame) as Box<dyn Backend>)
}

fn build(
    host: &Arc<winit::window::Window>,
    window: u32,
    gtk: GtkLoop,
    start: Start<'_>,
) -> Result<Frame, WebViewError> {
    let Start {
        events,
        handlers,
        source,
        data_folder,
        placement,
        ..
    } = start;
    // So that the page is its own size from the start.
    let size = PhysicalSize::new(
        (placement.bounds.width() * placement.scale).max(1.0),
        (placement.bounds.height() * placement.scale).max(1.0),
    );
    let bridge = Bridge::new();
    let by_app = Rc::new(Cell::new(false));
    let loaded = Rc::new(Cell::new(false));
    let mut context = Box::new(WebContext::new(data_folder));
    let (navigate, asked) = (handlers.clone(), by_app.clone());
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_focused(false)
        .with_bounds(wry::Rect {
            position: PhysicalPosition::new(0.0, 0.0).into(),
            size: size.into(),
        })
        .with_devtools(cfg!(debug_assertions))
        // Into the top frame only, which keeps the token from the others.
        .with_initialization_script(bridge.script(handlers.message.is_some(), false))
        .with_navigation_handler(move |url| navigate.allows(&url, asked.replace(false)))
        .build_as_child(host)
        .map_err(engine)?;
    let page = view.webview();
    let gdk = page
        .toplevel()
        .and_then(|top| top.window())
        .ok_or_else(|| engine("the view has no window"))?;
    let id = gdk
        .clone()
        .downcast::<X11Window>()
        .map_err(|_| engine("the view is not on X11"))?
        .xid();
    let view_id = u32::try_from(id).map_err(engine)?;
    let display = match host.display_handle().map_err(engine)?.as_raw() {
        RawDisplayHandle::Xlib(handle) => handle.display,
        _ => None,
    }
    .ok_or_else(|| engine("no X display"))?;
    // SAFETY: winit's connection, which lives as long as the window the view is
    // in, and everything here is on the window's thread.
    let keys = unsafe { Keys::new(display.as_ptr().cast(), window, view_id) }
        .ok_or_else(|| engine("Xlib cannot be loaded"))?;
    let child = Rc::new(Child {
        x: x11rb::connect(None).map_err(engine)?.0,
        window,
        view: view_id,
        keys,
    });
    let (pressed, focused) = (child.clone(), events.clone());
    page.connect_button_press_event(move |page, _| {
        pressed.give();
        page.grab_focus();
        focused.focused();
        glib::Propagation::Proceed
    });
    listen(&page, &handlers, &events, bridge, &loaded)?;
    let mut frame = Frame {
        page,
        view: Some(view),
        _context: context,
        child,
        by_app,
        loaded,
        scripts: Vec::new(),
        shown: None,
        visible: false,
        _gtk: gtk,
    };
    // Some views are not given a size by GTK until they are shown, and the page
    // should be its own size from the start.
    let gtks = f64::from(frame.page.scale_factor().max(1));
    let gtk_pixels = |v: f64| (v * placement.scale / gtks).round().max(1.0) as i32;
    frame.page.size_allocate(&gtk::Allocation::new(
        0,
        0,
        gtk_pixels(placement.bounds.width()),
        gtk_pixels(placement.bounds.height()),
    ));
    frame
        .page
        .set_zoom_level(zoom(&frame.page, placement.scale));
    frame.load(&source)?;
    Ok(frame)
}

fn listen(
    page: &webkit2gtk::WebView,
    handlers: &Rc<Handlers>,
    events: &NativeEvents,
    bridge: Bridge,
    loaded: &Rc<Cell<bool>>,
) -> Result<(), WebViewError> {
    let manager = page
        .user_content_manager()
        .ok_or_else(|| engine("the view takes no messages"))?;
    let (heard, leave) = (handlers.clone(), events.clone());
    let from = glib::object::ObjectExt::downgrade(page);
    manager.connect_script_message_received(Some(HANDLER), move |_, message| {
        let Some(value) = message.js_value().filter(ValueExt::is_string) else {
            return;
        };
        let url = from.upgrade().and_then(|page| page.uri());
        let url = url.map(Into::into).unwrap_or_default();
        bridge.heard(&value.to_str(), url, &heard, &leave);
    });
    manager.register_script_message_handler(HANDLER);

    // The first load decides whether there is a page to show. Later failures
    // are the engine's own error pages.
    let first = Rc::new(Cell::new(true));
    let (waiting, ready, done) = (first.clone(), events.clone(), loaded.clone());
    page.connect_load_changed(move |_, event| {
        if event == LoadEvent::Finished && waiting.replace(false) {
            done.set(true);
            ready.ready();
        }
    });
    let (waiting, lost, told) = (first, events.clone(), handlers.clone());
    page.connect_load_failed(move |_, _, _, error| {
        // Cancelled by the next load.
        if !error.matches(NetworkError::Cancelled) && waiting.replace(false) {
            // Only `on_navigate` interrupts a load of the app's own, at a redirect.
            let why = if error.matches(PolicyError::FrameLoadInterruptedByPolicyChange) {
                "on_navigate refused a redirect".to_owned()
            } else {
                error.to_string()
            };
            told.fail(&WebViewError::Load(why), &lost);
        }
        false
    });
    let (lost, told) = (events.clone(), handlers.clone());
    page.connect_web_process_terminated(move |_, why| {
        let why = format!("the web process ended: {why:?}");
        told.fail(&WebViewError::Crashed(why), &lost);
    });
    // A link to another window goes to the system's browser, if a user clicked.
    page.connect_decide_policy(|_, decision, kind| {
        if kind != PolicyDecisionType::NewWindowAction {
            return false;
        }
        let action = decision
            .downcast_ref::<NavigationPolicyDecision>()
            .and_then(NavigationPolicyDecisionExt::navigation_action);
        if let Some(mut action) = action {
            hand_outside(&mut action);
        }
        decision.ignore();
        true
    });
    // `window.open` asks here instead, and gets no window.
    page.connect_create(|_, action| {
        hand_outside(&mut action.clone());
        None
    });
    Ok(())
}

/// Sends the address of a new window to the system, if a user asked for it.
fn hand_outside(action: &mut NavigationAction) {
    if action.is_user_gesture()
        && let Some(url) = action.request().and_then(|request| request.uri())
        && opens_outside(&url)
    {
        open_in_system(url.into());
    }
}

impl Frame {
    fn load(&mut self, source: &Loaded) -> Result<(), WebViewError> {
        let Some(view) = &self.view else {
            return Ok(());
        };
        self.by_app.set(true);
        let asked = if source.html {
            view.load_html(&source.text)
        } else {
            view.load_url(&source.text)
        };
        asked.map_err(|error| {
            self.by_app.set(false);
            WebViewError::Load(error.to_string())
        })
    }

    fn run_scripts(&mut self) {
        if let Some(view) = &self.view
            && self.loaded.get()
        {
            for script in std::mem::take(&mut self.scripts) {
                let _ = view.evaluate_script(&script);
            }
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.child.take();
        drop(self.view.take());
        // The window goes when GTK's connection is written to.
        if let Some(display) = gdk::Display::default() {
            display.flush();
        }
    }
}

/// Takes the pixels of a rounded rectangle out of `region`.
fn cut(region: &Region, (x, y, width, height): (i32, i32, i32, i32), radius: i32) {
    let radius = radius.clamp(0, width.min(height) / 2);
    let cut = |x, y, width, height| {
        if width > 0 && height > 0 {
            let _ = region.subtract_rectangle(&RectangleInt::new(x, y, width, height));
        }
    };
    cut(x, y + radius, width, height - 2 * radius);
    for row in 0..radius {
        let across = f64::from(radius) - f64::from(row) - 0.5;
        let r = f64::from(radius);
        let inset = (r - (r * r - across * across).max(0.0).sqrt()).round() as i32;
        cut(x + inset, y + row, width - 2 * inset, 1);
        cut(x + inset, y + height - 1 - row, width - 2 * inset, 1);
    }
}

impl NativeView for Frame {
    fn place(&mut self, p: &NativePlacement) {
        self.run_scripts();
        let mut changed = false;
        if self.visible != p.visible {
            self.visible = p.visible;
            changed = true;
            if p.visible {
                // Showing lays the view out anew, at a size of GTK's choosing.
                self.shown = None;
            } else {
                self.child.take();
            }
            if let Some(view) = &self.view {
                let _ = view.set_visible(p.visible);
            }
        }
        if p.visible {
            // GTK counts in pixels of its own, a whole number of the screen's.
            let gtks = f64::from(self.page.scale_factor().max(1));
            let px = |r: Rect| {
                let at = |v: f64| (v * p.scale).round() as i32;
                (at(r.x0), at(r.y0), at(r.x1) - at(r.x0), at(r.y1) - at(r.y0))
            };
            let bounds = px(p.bounds);
            let within = |r: Rect| {
                let r = px(r);
                (r.0 - bounds.0, r.1 - bounds.1, r.2, r.3)
            };
            let shown = Shown {
                bounds,
                clip: within(p.clip),
                holes: p
                    .holes
                    .iter()
                    .map(|hole| {
                        let radius = (hole.corner_radius * p.scale).round() as i32;
                        (within(hole.rect), radius)
                    })
                    .collect(),
                input: p.input,
                zoom: zoom(&self.page, p.scale),
            };
            if self.shown.as_ref() != Some(&shown) {
                let (x, y, width, height) = shown.clip;
                let region = Region::create_rectangle(&RectangleInt::new(x, y, width, height));
                for &(hole, radius) in &shown.holes {
                    cut(&region, hole, radius);
                }
                // While something is over the page, a press goes to the window
                // under it and so to the tree.
                self.child.shape(&region, shown.input);
                if !shown.input {
                    self.child.take();
                }
                self.page.set_zoom_level(shown.zoom);
                let (.., width, height) = shown.bounds;
                // So that a later layout of GTK's keeps the size.
                if let Some(top) = self
                    .page
                    .toplevel()
                    .and_then(|top| top.downcast::<gtk::Window>().ok())
                {
                    let gtks = gtks as i32;
                    top.resize((width / gtks).max(1), (height / gtks).max(1));
                }
                if let Some(view) = &self.view {
                    let (x, y, width, height) = shown.bounds;
                    let whole = f64::from;
                    let _ = view.set_bounds(wry::Rect {
                        position: PhysicalPosition::new(whole(x), whole(y)).into(),
                        size: PhysicalSize::new(whole(width.max(1)), whole(height.max(1))).into(),
                    });
                }
                self.shown = Some(shown);
                changed = true;
            }
        }
        // The frame is presented on another connection, so the server has to
        // have done all this first, or what is uncovered is drawn too early.
        if changed {
            if let Some(display) = gdk::Display::default() {
                display.sync();
            }
            self.child.sync();
        }
    }

    fn take_focus(&mut self, how: NativeFocus) {
        if !self.visible {
            return;
        }
        // The window is told it got the focus also as the window manager lets go
        // of the keyboard after Alt+Tab, when it is another window that has it by
        // then, and taking it would take the user back.
        if how == NativeFocus::Restore && !self.child.app_has_focus() {
            return;
        }
        self.child.give();
        self.page.grab_focus();
        // handles every NativeFocus
        let script = match how {
            NativeFocus::First => "window.saguiFocus?.(false)",
            NativeFocus::Last => "window.saguiFocus?.(true)",
            NativeFocus::Restore => return,
            _ => return,
        };
        if let Some(view) = &self.view {
            let _ = view.evaluate_script(script);
        }
    }

    fn release_focus(&mut self) {
        self.child.take();
    }
}

impl Backend for Frame {
    fn apply(&mut self, command: Command) {
        match command {
            Command::Load(source) => {
                let _ = self.load(&source);
            }
            Command::Reload => {
                self.by_app.set(true);
                self.page.reload();
            }
            Command::Back if self.page.can_go_back() => {
                self.by_app.set(true);
                self.page.go_back();
            }
            Command::Forward if self.page.can_go_forward() => {
                self.by_app.set(true);
                self.page.go_forward();
            }
            Command::Back | Command::Forward => {}
            Command::Run(script) => {
                self.scripts.push(script);
                self.run_scripts();
            }
        }
    }
}
