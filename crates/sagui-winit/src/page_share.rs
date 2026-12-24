//! What the page around the canvas keeps of its own: scrolling by wheel and finger,
//! and the browser's shortcuts.
//!
//! winit cancels every `wheel`, `touchstart` and `keydown`. These listeners capture,
//! so they run first and decide whether winit's gets the event and whether the
//! browser still acts on it.

use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{
    AddEventListenerOptions, Element, Event, EventTarget, HtmlCanvasElement, KeyboardEvent,
    KeyboardEventInit, WheelEvent, WheelEventInit,
};

/// A wheel that rests this long ends its gesture, in milliseconds.
const PAUSE: f64 = 300.0;

#[derive(Default)]
struct Shared {
    /// Whether the application used the last wheel step or key press.
    used: Rc<Cell<bool>>,
    /// Whether the finger that is down is the application's, `None` until it moved.
    claimed: Cell<Option<bool>>,
    /// Whose the current wheel gesture is (`true`, the application's) and when it
    /// last moved.
    wheel: Cell<Option<(bool, f64)>>,
    /// Whether the canvas had the focus when the last press began.
    focused: Cell<bool>,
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

        // The browser pans with a finger the application has no use for, and then
        // cancels the application's touch.
        let _ = canvas.style().set_property("touch-action", "pan-x pan-y");
        let held = shared.clone();
        share.listen(target, "touchstart", move |event| {
            held.claimed.set(None);
            event.stop_immediate_propagation();
        });
        // A touch focused the canvas, and then only scrolled the page.
        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "pointerdown", move |_| {
            held.focused.set(own.matches(":focus").unwrap_or(false));
        });
        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "pointercancel", move |_| {
            if !held.focused.get() {
                let _ = own.blur();
            }
        });
        let (held, own) = (shared.clone(), canvas.clone());
        share.listen(target, "touchmove", move |event| {
            // The first move decides, and may come before the application could.
            if held.claimed.get() != Some(false) || !page_scrolls(&own) {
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

    /// Records whether the application used the wheel step or key press it was
    /// just given.
    pub(crate) fn used(&self, used: bool) {
        if used {
            self.shared.used.set(true);
        }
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
