//! What the page around the canvas keeps of its own: scrolling by wheel and finger,
//! and the browser's shortcuts.
//!
//! winit cancels every `wheel`, `touchstart` and `keydown`. These listeners capture,
//! so they run first and decide whether winit's gets the event and whether the
//! browser still acts on it.

use sagui_core::geometry::Point;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{
    AddEventListenerOptions, Element, Event, EventTarget, HtmlCanvasElement, KeyboardEvent,
    KeyboardEventInit, TouchEvent, WheelEvent, WheelEventInit, Window,
};

/// A wheel that rests this long ends its gesture, in milliseconds.
const PAUSE: f64 = 300.0;

#[derive(Default)]
struct Shared {
    /// Whether the application used the last wheel step or key press.
    used: Rc<Cell<bool>>,
    /// Whether the finger that is down is the application's, `None` until it moved.
    claimed: Cell<Option<bool>>,
    /// The ways in which a finger from where this one came down would be the
    /// application's, see `UiTree::finger_directions`.
    ways: Cell<u8>,
    /// When and where it came down, in milliseconds and CSS pixels.
    down: Cell<(f64, f64, f64)>,
    /// Whether a second finger came, so that the fingers zoom the page.
    pinching: Cell<bool>,
    /// Whose the current wheel gesture is (`true`, the application's) and when it
    /// last moved.
    wheel: Cell<Option<(bool, f64)>>,
    /// Where the last wheel step was, from the canvas's corner in CSS pixels.
    wheel_at: Cell<(i32, i32)>,
    /// Whether the canvas had the focus when the last press began.
    focused: Cell<bool>,
    /// Whether the application took the last press of a side button of the mouse.
    side: Cell<bool>,
}

type Listener = (EventTarget, &'static str, Closure<dyn Fn(Event)>);

pub(crate) struct PageShare {
    shared: Rc<Shared>,
    listeners: Vec<Listener>,
}

/// Whether anything but the application could scroll: the page, an element of it
/// around the canvas, or a page around this one. A canvas that is all there is
/// keeps every gesture, which also keeps the browser from reloading on a pull.
fn page_scrolls(canvas: &HtmlCanvasElement) -> bool {
    let Some(window) = canvas.owner_document().and_then(|d| d.default_view()) else {
        return false;
    };
    let top = window.parent().ok().flatten();
    if top.is_some_and(|parent| !js_sys::Object::is(&parent, &window)) {
        return true;
    }
    if zoomed(&window) {
        return true;
    }
    let larger = |e: &Element| {
        e.scroll_height() > e.client_height() + 1 || e.scroll_width() > e.client_width() + 1
    };
    let root = window.document().and_then(|d| d.document_element());
    if root.as_ref().is_some_and(larger) {
        return true;
    }
    let mut at = canvas.parent_element();
    while let Some(element) = at {
        if Some(&element) != root.as_ref()
            && larger(&element)
            && let Ok(Some(style)) = window.get_computed_style(&element)
            && ["overflow-x", "overflow-y"].iter().any(|axis| {
                matches!(
                    style.get_property_value(axis).as_deref(),
                    Ok("auto" | "scroll")
                )
            })
        {
            return true;
        }
        at = element.parent_element();
    }
    false
}

/// Whether the reader has zoomed in, and so has somewhere to pan to.
fn zoomed(window: &Window) -> bool {
    js_sys::Reflect::get(window, &"visualViewport".into())
        .and_then(|view| js_sys::Reflect::get(&view, &"scale".into()))
        .ok()
        .and_then(|scale| scale.as_f64())
        .is_some_and(|scale| scale > 1.01)
}

/// A finger that has rested this long, in milliseconds, holds what it is on.
const HOLD: f64 = 250.0;

/// Where the first finger is, in CSS pixels.
fn finger_at(event: &Event) -> Option<(f64, f64)> {
    let touch = event.dyn_ref::<TouchEvent>()?.touches();
    let first = js_sys::Reflect::get_u32(&touch, 0).ok()?;
    let read = |name: &str| js_sys::Reflect::get(&first, &name.into()).ok()?.as_f64();
    Some((read("clientX")?, read("clientY")?))
}

impl Shared {
    /// Whose a finger is that has moved less than the application waits for. Safari asks
    /// once, at the very first movement, and does not take a finger later on.
    fn expects(&self, event: &Event) -> bool {
        let (since, x0, y0) = self.down.get();
        let Some((x, y)) = finger_at(event) else {
            return true;
        };
        let (dx, dy) = (x - x0, y - y0);
        if event.time_stamp() - since > HOLD || dx == 0.0 && dy == 0.0 {
            return true;
        }
        let way = (dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() as i32;
        self.ways.get() >> way.rem_euclid(8) & 1 == 1
    }
}

/// How many fingers are down.
fn fingers(event: &Event) -> u32 {
    event
        .dyn_ref::<TouchEvent>()
        .map_or(1, |touch| touch.touches().length())
}

/// A combination that browsers act on and applications seldom do.
pub(crate) fn browser_shortcut(event: &KeyboardEvent) -> bool {
    let key = event.key();
    let function = key.len() > 1
        && key
            .strip_prefix('F')
            .is_some_and(|n| n.parse::<u8>().is_ok());
    let command = (event.ctrl_key() || event.meta_key()) && !event.alt_key();
    let letter = key.len() == 1 && "rtwnlfpsohjdugik+-=0".contains(&key.to_ascii_lowercase());
    let history = event.alt_key() && matches!(key.as_str(), "ArrowLeft" | "ArrowRight");
    function || command && letter || history
}

fn key_copy(event: &KeyboardEvent) -> Option<KeyboardEvent> {
    let init = KeyboardEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_key(&event.key());
    init.set_code(&event.code());
    init.set_location(event.location());
    init.set_repeat(event.repeat());
    init.set_ctrl_key(event.ctrl_key());
    init.set_shift_key(event.shift_key());
    init.set_alt_key(event.alt_key());
    init.set_meta_key(event.meta_key());
    KeyboardEvent::new_with_keyboard_event_init_dict(&event.type_(), &init).ok()
}

fn wheel_copy(event: &WheelEvent) -> Option<WheelEvent> {
    let init = WheelEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_delta_x(event.delta_x());
    init.set_delta_y(event.delta_y());
    init.set_delta_z(event.delta_z());
    init.set_delta_mode(event.delta_mode());
    init.set_ctrl_key(event.ctrl_key());
    init.set_shift_key(event.shift_key());
    init.set_alt_key(event.alt_key());
    init.set_meta_key(event.meta_key());
    init.set_client_x(event.client_x());
    init.set_client_y(event.client_y());
    WheelEvent::new_with_event_init_dict(&event.type_(), &init).ok()
}

impl PageShare {
    pub(crate) fn new(canvas: &HtmlCanvasElement) -> Self {
        let shared = Rc::<Shared>::default();
        let mut share = Self {
            shared: shared.clone(),
            listeners: Vec::new(),
        };
        let target: &EventTarget = canvas;

        // The browser pans with a finger the application has no use for, and zooms
        // with two, and then cancels the application's touch. A double tap stays a
        // double tap. A page whose application needs two fingers itself sets
        // `touch-action: pan-x pan-y !important` on the canvas.
        let _ = canvas.style().set_property("touch-action", "manipulation");
        let held = shared.clone();
        share.listen(target, "touchstart", move |event| {
            if fingers(&event) < 2 {
                held.claimed.set(None);
                held.pinching.set(false);
                if let Some((x, y)) = finger_at(&event) {
                    held.down.set((event.time_stamp(), x, y));
                }
            } else if held.claimed.get() != Some(true) {
                // A gesture the application has begun stays with it.
                held.pinching.set(true);
            }
            event.stop_immediate_propagation();
        });
        // A touch focused the canvas, and then only scrolled the page.
        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "pointerdown", move |event| {
            // A second finger comes after the first press focused the canvas.
            let primary = js_sys::Reflect::get(&event, &"isPrimary".into());
            if primary.ok().and_then(|p| p.as_bool()) != Some(false) {
                held.focused.set(own.matches(":focus").unwrap_or(false));
            }
        });
        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "pointercancel", move |_| {
            if !held.focused.get() {
                let _ = own.blur();
            }
        });
        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "touchmove", move |event| {
            let taken = || held.claimed.get().unwrap_or_else(|| held.expects(&event));
            if !held.pinching.get() && (taken() || !page_scrolls(&own)) {
                event.prevent_default();
            }
        });

        // The application gets a copy of each wheel step, and the browser keeps the
        // original, to scroll with in its own way, unless the application used it.
        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "wheel", move |event| {
            if !event.is_trusted() {
                return;
            }
            let Some(wheel) = event.dyn_ref::<WheelEvent>() else {
                return;
            };
            event.stop_immediate_propagation();
            held.wheel_at.set((wheel.offset_x(), wheel.offset_y()));
            // Zooming, and a pinch on a touchpad, are the reader's unless the
            // application takes them, like its shortcuts.
            if wheel.ctrl_key() {
                held.used.set(false);
                if let Some(copy) = wheel_copy(wheel) {
                    let _ = own.dispatch_event(&copy);
                }
                if held.used.get() {
                    event.prevent_default();
                }
                return;
            }
            let now = event.time_stamp();
            let running = held.wheel.get().filter(|(_, at)| now - at < PAUSE);
            // A gesture that began on the page stays with it.
            let used = if running.is_some_and(|(own, _)| !own) {
                false
            } else {
                held.used.set(false);
                if let Some(copy) = wheel_copy(wheel) {
                    let _ = own.dispatch_event(&copy);
                }
                held.used.get()
            };
            let mine = running.map_or(used, |(own, _)| own);
            held.wheel.set(Some((mine, now)));
            if mine || !page_scrolls(&own) {
                event.prevent_default();
            }
        });
        if let Some(window) = canvas.owner_document().and_then(|d| d.default_view()) {
            let (held, own) = (shared.clone(), EventTarget::from(canvas.clone()));
            share.listen(&window, "wheel", move |event| {
                if event.is_trusted() && event.target().as_ref() != Some(&own) {
                    held.wheel.set(Some((false, event.time_stamp())));
                }
            });
        }

        // The browser goes back or forward when a side button is let go, unless the
        // application has a use for it, such as closing a page of its own.
        for kind in ["mousedown", "pointerup", "mouseup"] {
            let held = shared.clone();
            share.listen(target, kind, move |event| {
                let button = js_sys::Reflect::get(&event, &"button".into());
                let button = button.ok().and_then(|button| button.as_f64());
                if held.side.get() && matches!(button, Some(3.0 | 4.0)) {
                    event.prevent_default();
                }
            });
        }

        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "keydown", move |event| {
            let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                return;
            };
            if !event.is_trusted() || !browser_shortcut(key) {
                return;
            }
            event.stop_immediate_propagation();
            held.used.set(false);
            if let Some(copy) = key_copy(key) {
                let _ = own.dispatch_event(&copy);
            }
            if held.used.get() {
                event.prevent_default();
            }
        });
        share
    }

    fn listen(
        &mut self,
        target: &EventTarget,
        kind: &'static str,
        handler: impl Fn(Event) + 'static,
    ) {
        let closure = Closure::<dyn Fn(Event)>::new(handler);
        let options = AddEventListenerOptions::new();
        options.set_capture(true);
        options.set_passive(false);
        let _ = target.add_event_listener_with_callback_and_add_event_listener_options(
            kind,
            closure.as_ref().unchecked_ref(),
            &options,
        );
        self.listeners.push((target.clone(), kind, closure));
    }

    /// Where [`used`](Self::used) is kept, for who else sends the canvas keys.
    pub(crate) fn used_flag(&self) -> Rc<Cell<bool>> {
        self.shared.used.clone()
    }

    /// Where the wheel step being given to the application is. winit does not
    /// say, and the pointer need not have moved there: the page may have scrolled
    /// under it.
    pub(crate) fn wheel_at(&self) -> Point {
        let (x, y) = self.shared.wheel_at.get();
        Point::new(x.into(), y.into())
    }

    /// Records whether the application used the wheel step or key press it was
    /// just given.
    pub(crate) fn used(&self, used: bool) {
        if used {
            self.shared.used.set(true);
        }
    }

    /// Records whether the application took the press of a side button.
    pub(crate) fn side_button(&self, taken: bool) {
        self.shared.side.set(taken);
    }

    /// Records which ways the finger that came down would be the application's.
    pub(crate) fn finger_down(&self, ways: u8) {
        self.shared.ways.set(ways);
    }

    /// Records whose the moving finger is.
    pub(crate) fn claimed(&self, claimed: Option<bool>) {
        self.shared.claimed.set(claimed);
    }
}

impl Drop for PageShare {
    fn drop(&mut self) {
        for (target, kind, closure) in &self.listeners {
            let callback = closure.as_ref().unchecked_ref();
            let _ = target.remove_event_listener_with_callback_and_bool(kind, callback, true);
        }
    }
}
