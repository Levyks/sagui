//! The browser's clipboard. What the application copies is written to it at once.
//! It is read only for a paste into a text field, and answers later: that paste gets
//! nothing, and the field is asked again, as by Ctrl+V, when the text is there.
//! A page that is not served over HTTPS has no such clipboard. There the text goes out
//! as by the browser's own Copy, and nothing can be read but by the browser's own Paste.
//! Where the browser refuses that too, the application keeps its own.

use crate::sys::dom::Listener;
use sagui_core::event::DataObject;
use sagui_core::id::NodeId;
use sagui_core::platform::{Clipboard, MemoryClipboard};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::js_sys::{Array, Function, Promise, Reflect};
use web_sys::{ClipboardEvent, HtmlDocument};

#[derive(Default)]
struct State {
    /// What the application copied last.
    kept: MemoryClipboard,
    /// The system has not taken it, so a paste must not read the system's.
    unwritten: bool,
    /// The text field that has the focus, or had it before a menu opened.
    field: Option<NodeId>,
    /// The text of the paste about to be made.
    given: Option<String>,
    /// What was read, and the field it was read for.
    read: Option<(NodeId, String)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Calls `done` with what `method` of `navigator.clipboard` came to, `None` if it was
/// refused. `false` if the browser has no such thing.
fn ask(method: &str, argument: &JsValue, done: impl FnOnce(Option<JsValue>) + 'static) -> bool {
    let started = || {
        let navigator = web_sys::window()?.navigator();
        let clipboard = Reflect::get(&navigator, &"clipboard".into()).ok()?;
        let function: Function = Reflect::get(&clipboard, &method.into())
            .ok()?
            .dyn_into()
            .ok()?;
        function
            .call1(&clipboard, argument)
            .ok()?
            .dyn_into::<Promise>()
            .ok()
    };
    let Some(promise) = started() else {
        return false;
    };
    // One callback for both outcomes, which frees itself when it runs.
    let settled = Promise::all_settled(&Array::of1(&promise));
    let done = Closure::once_into_js(move |results: JsValue| {
        let result = Array::from(&results).get(0);
        let fulfilled = Reflect::get(&result, &"status".into())
            .is_ok_and(|status| status.as_string().as_deref() == Some("fulfilled"));
        let value = Reflect::get(&result, &"value".into()).unwrap_or_default();
        done(fulfilled.then_some(value));
    });
    if let Ok(then) = Reflect::get(&settled, &"then".into())
        && let Some(then) = then.dyn_ref::<Function>()
    {
        let _ = then.call1(&settled, &done);
    }
    true
}

/// Has the browser copy `text` as if the user had chosen Copy, which it allows during a
/// press or a key. `false` if it did not. It takes the text from the event and not from a
/// selection, so the focus, what is selected and the keyboard of a phone stay as they are.
fn copy_as_the_user(text: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let Some(document) = window.document() else {
        return false;
    };
    let copied = Rc::new(Cell::new(false));
    // Without a selection there is something to copy only if `beforecopy` is answered.
    let _listeners = ["beforecopy", "copy"].map(|kind| {
        let (text, copied) = (text.to_owned(), copied.clone());
        Listener::new(&window, kind, true, move |event| {
            event.prevent_default();
            // Not for the listeners of the page, which would put in something else.
            event.stop_immediate_propagation();
            if kind == "copy"
                && let Some(data) = event.unchecked_ref::<ClipboardEvent>().clipboard_data()
            {
                copied.set(data.set_data("text/plain", &text).is_ok());
            }
        })
    });
    let document = document.unchecked_ref::<HtmlDocument>();
    document.exec_command("copy") == Ok(true) && copied.get()
}

pub(crate) struct WebClipboard {
    /// Makes the host come and [`take_read`].
    pub(crate) wake: Rc<dyn Fn()>,
}

impl Clipboard for WebClipboard {
    fn get_text(&mut self) -> Option<String> {
        STATE.with_borrow_mut(|state| state.kept.get_text())
    }

    fn set_text(&mut self, text: &str) {
        STATE.with_borrow_mut(|state| {
            state.kept.set_text(text);
            state.unwritten = true;
        });
        let asked = ask("writeText", &text.into(), |written| {
            // What was copied last, which may be something newer by now.
            let kept = STATE.with_borrow_mut(|state| state.kept.get_text());
            let unwritten = written.is_none() && !kept.is_some_and(|text| copy_as_the_user(&text));
            STATE.with_borrow_mut(|state| state.unwritten = unwritten);
        });
        // Now, as it is too late once this event of the browser is over.
        if !asked && copy_as_the_user(text) {
            STATE.with_borrow_mut(|state| state.unwritten = false);
        }
    }

    fn get_data(&mut self) -> DataObject {
        STATE.with_borrow_mut(|state| state.kept.get_data())
    }

    fn set_data(&mut self, data: &DataObject) {
        if let Some(text) = data.get_text() {
            self.set_text(&text);
        }
        STATE.with_borrow_mut(|state| state.kept.set_data(data));
    }

    fn paste_text(&mut self) -> Option<String> {
        let (given, field) = STATE.with_borrow_mut(|state| {
            let field = state.field.filter(|_| !state.unwritten);
            (state.given.take(), field)
        });
        if given.is_some() {
            return given;
        }
        let wake = self.wake.clone();
        let reading = field.is_some_and(|field| {
            ask("readText", &JsValue::UNDEFINED, move |text| {
                STATE.with_borrow_mut(|state| {
                    let text = text.and_then(|text| text.as_string());
                    let text = text.or_else(|| state.kept.get_text());
                    state.read = text.map(|text| (field, text));
                });
                wake();
            })
        });
        if reading { None } else { self.get_text() }
    }
}

/// The text that the browser's own paste brought, for the Ctrl+V that follows.
pub(crate) fn give(text: String) {
    STATE.with_borrow_mut(|state| {
        state.given = if state.unwritten {
            state.kept.get_text()
        } else {
            Some(text)
        };
    });
}

/// What a paste did not take is of no use to a later one.
pub(crate) fn drop_given() {
    STATE.with_borrow_mut(|state| state.given = None);
}

/// Whether text has been read for the field that still has the focus, which is then
/// to be asked to paste.
pub(crate) fn take_read(focused: Option<NodeId>) -> bool {
    STATE.with_borrow_mut(|state| {
        let read = state.read.take();
        let Some((_, text)) = read.filter(|&(field, _)| focused == Some(field)) else {
            return false;
        };
        state.given = Some(text);
        true
    })
}

/// Records the text field that has the focus.
pub(crate) fn set_field(field: Option<NodeId>) {
    STATE.with_borrow_mut(|state| state.field = field);
}
