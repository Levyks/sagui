//! Small things about elements and their events.

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::js_sys::Reflect;
use web_sys::{Element, Event, EventTarget, FocusOptions, HtmlElement};

/// Listens to an event until it is dropped.
pub(crate) struct Listener {
    target: EventTarget,
    kind: &'static str,
    capture: bool,
    closure: Closure<dyn FnMut(Event)>,
}

impl Listener {
    pub fn new(
        target: &EventTarget,
        kind: &'static str,
        capture: bool,
        handler: impl FnMut(Event) + 'static,
    ) -> Self {
        let closure = Closure::<dyn FnMut(Event)>::new(handler);
        let _ = target.add_event_listener_with_callback_and_bool(
            kind,
            closure.as_ref().unchecked_ref(),
            capture,
        );
        Self {
            target: target.clone(),
            kind,
            capture,
            closure,
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback_and_bool(
            self.kind,
            self.closure.as_ref().unchecked_ref(),
            self.capture,
        );
    }
}

pub(crate) fn set(target: &JsValue, name: &str, value: impl Into<JsValue>) {
    let _ = Reflect::set(target, &name.into(), &value.into());
}

/// A property that is a text, or nothing.
pub(crate) fn text(target: &JsValue, name: &str) -> String {
    let value = Reflect::get(target, &name.into()).unwrap_or_default();
    value.as_string().unwrap_or_default()
}

#[cfg(feature = "a11y")]
pub(crate) fn number(target: &JsValue, name: &str) -> Option<f64> {
    Reflect::get(target, &name.into()).ok()?.as_f64()
}

/// Gives `element` the keyboard and leaves the page where it is.
pub(crate) fn focus(element: &HtmlElement) {
    let options = FocusOptions::new();
    options.set_prevent_scroll(true);
    let _ = element.focus_with_options(&options);
}

pub(crate) fn focused(element: &Element) -> bool {
    element.matches(":focus").unwrap_or(false)
}
