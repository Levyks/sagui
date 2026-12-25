//! Typing with an input method or an on-screen keyboard in the browser. winit 0.30
//! supports neither (rust-windowing/winit#4424), and a browser gives them only to
//! a form field. So a hidden one stands next to the canvas and has the keyboard
//! while a text field of the application has the focus.
//!
//! The field holds the text around the application's caret ([`Mirror`]), so that the
//! keyboard can suggest, correct and delete in it. What it does there reaches the
//! application as [`Event::ReplaceText`], and the field is written again only when
//! the application's text or selection differs from it.
//!
//! Keys go on to the canvas as they came, so winit handles them as it always has.

use crate::mirror::{Mirror, byte_at, units_at};
use sagui_core::event::{Event, ImeEvent};
use sagui_core::geometry::{Point, Rect, Vec2};
use sagui_core::id::NodeId;
use sagui_core::tree::{TextInputKind, TextInputState, UiTree};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{
    CompositionEvent, Element, FocusEvent, HtmlCanvasElement, HtmlElement, InputEvent,
    KeyboardEvent, KeyboardEventInit, MouseEvent,
};

/// What the field holds where the text is not mirrored, a password or a widget that
/// does not give its text: something to delete, so that the keyboard says Backspace.
const FILLER: &str = "  ";

/// How far a finger may move and still have tapped, as in `sagui_core::touch`.
const TAP_SLOP: f64 = 8.0;

/// What the listeners share with the host.
struct Shared {
    canvas: HtmlCanvasElement,
    /// The field for text and the one for passwords.
    fields: [HtmlElement; 2],
    /// Text and compositions on their way to the tree.
    queue: RefCell<Vec<Event>>,
    wake: Box<dyn Fn()>,
    /// Whether the application used the key it was just sent.
    used: Rc<Cell<bool>>,
    composing: Cell<bool>,
    /// The composition that ends now belongs to a field that lost the focus.
    dropped: Cell<bool>,
    /// An edit was taken from `beforeinput` and could not be prevented there.
    taken: Cell<bool>,
    /// The focus is moving between our own elements.
    quiet: Cell<bool>,
    /// The part of the page that can be seen changed size, as when a keyboard
    /// opens or closes.
    resized: Cell<bool>,
    /// What the focused field holds, `None` while that is [`FILLER`].
    mirror: RefCell<Option<Mirror>>,
    /// The text the keyboard is composing.
    composed: RefCell<String>,
    /// The last press was the middle button's, which is not for typing.
    middle: Cell<bool>,
}

/// A listener to take off again: where it is, on what event, and its closure.
type Listener = (
    web_sys::EventTarget,
    &'static str,
    Closure<dyn FnMut(web_sys::Event)>,
);

pub(crate) struct TextAgent {
    shared: Rc<Shared>,
    /// The canvas's own `focus`, which does not scroll the page.
    focus_canvas: js_sys::Function,
    node: Option<NodeId>,
    kind: TextInputKind,
    place: Option<Rect>,
    /// The focused node, its selection and its text's length when the caret was
    /// last brought into view: it moves then, not as the user scrolls.
    seen: Option<(Option<NodeId>, (usize, usize), usize)>,
    /// Where a finger went down, and whether a field already had the keyboard.
    touch: Option<(Point, bool)>,
    reopen: bool,
    listeners: Vec<Listener>,
}

fn set(target: &wasm_bindgen::JsValue, name: &str, value: impl Into<wasm_bindgen::JsValue>) {
    let _ = js_sys::Reflect::set(target, &name.into(), &value.into());
}

/// `focus()` on `element` that leaves the page where it is.
fn still_focus(element: &HtmlElement) -> js_sys::Function {
    let options = js_sys::Object::new();
    set(&options, "preventScroll", true);
    js_sys::Reflect::get(element, &"focus".into())
        .unwrap_or_default()
        .unchecked_into::<js_sys::Function>()
        .bind1(element, &options)
        .unchecked_into()
}

/// Makes the canvas's own `focus` leave the page where it is.
pub(crate) fn keep_page_still(canvas: &HtmlCanvasElement) {
    set(canvas, "focus", still_focus(canvas));
}

/// Tells the on-screen keyboard what it is typing into.
fn describe(field: &HtmlElement, kind: TextInputKind) {
    let multiline = matches!(kind, TextInputKind::Multiline | TextInputKind::Code);
    let words = matches!(kind, TextInputKind::Text | TextInputKind::Multiline);
    for (name, value) in [
        (
            "inputmode",
            if kind == TextInputKind::Decimal {
                "decimal"
            } else {
                "text"
            },
        ),
        ("enterkeyhint", if multiline { "enter" } else { "done" }),
        ("autocorrect", if words { "on" } else { "off" }),
        // A line may hold a name or an address; prose starts sentences.
        (
            "autocapitalize",
            if kind == TextInputKind::Multiline {
                "sentences"
            } else {
                "off"
            },
        ),
    ] {
        let _ = field.set_attribute(name, value);
    }
}

/// The part of the page that shows, in the coordinates of the canvas's bounding
/// rectangle: what an on-screen keyboard leaves of the window.
fn visible_part(canvas: &HtmlCanvasElement) -> Option<Rect> {
    let window = canvas.owner_document()?.default_view()?;
    let view = js_sys::Reflect::get(&window, &"visualViewport".into()).ok()?;
    let number = |name: &str| js_sys::Reflect::get(&view, &name.into()).ok()?.as_f64();
    let (x, y) = (number("offsetLeft")?, number("offsetTop")?);
    Some(Rect::new(x, y, x + number("width")?, y + number("height")?))
}

/// Whether the browser pastes on this key. Apple's keyboards do it with Command, and
/// their Ctrl+V stays an ordinary key.
fn pastes(event: &KeyboardEvent) -> bool {
    let apple = || {
        let platform = web_sys::window()
            .and_then(|window| window.navigator().platform().ok())
            .unwrap_or_default();
        platform.starts_with("Mac") || platform.starts_with("iP")
    };
    let key = event.key();
    let v = key.eq_ignore_ascii_case("v")
        && !event.alt_key()
        && (event.meta_key() || event.ctrl_key() && !apple());
    v || key == "Insert" && event.shift_key() && !event.ctrl_key()
}

/// The size of what shows as if the page were not zoomed.
fn window_size(window: &web_sys::Window) -> (f64, f64) {
    let size = || {
        let view = js_sys::Reflect::get(window, &"visualViewport".into()).ok()?;
        let number = |name: &str| js_sys::Reflect::get(&view, &name.into()).ok()?.as_f64();
        let scale = number("scale")?;
        Some((number("width")? * scale, number("height")? * scale))
    };
    size().unwrap_or_default()
}

fn focused(element: &Element) -> bool {
    element.matches(":focus").unwrap_or(false)
}

impl Shared {
    fn field(&self) -> Option<&HtmlElement> {
        self.fields.iter().find(|field| focused(field))
    }

    fn ours(&self, other: Option<web_sys::EventTarget>) -> bool {
        other.is_some_and(|other| {
            other.loose_eq(&self.canvas) || self.fields.iter().any(|f| other.loose_eq(f))
        })
    }

    fn push(&self, event: Event) {
        self.queue.borrow_mut().push(event);
        (self.wake)();
    }

    fn write(&self, field: &HtmlElement, value: &str, (anchor, caret): (usize, usize)) {
        if self.value(field) != value {
            set(field, "value", value);
        }
        let from = units_at(value, anchor.min(caret));
        let to = units_at(value, anchor.max(caret));
        let direction = if caret < anchor {
            "backward"
        } else {
            "forward"
        };
        if let Ok(select) = js_sys::Reflect::get(field, &"setSelectionRange".into())
            && let Some(select) = select.dyn_ref::<js_sys::Function>()
        {
            let _ = select.call3(field, &from.into(), &to.into(), &direction.into());
        }
    }

    fn reset(&self, field: &HtmlElement) {
        let end = FILLER.len();
        self.write(field, FILLER, (end, end));
    }

    fn property(field: &HtmlElement, name: &str) -> wasm_bindgen::JsValue {
        js_sys::Reflect::get(field, &name.into()).unwrap_or_default()
    }

    fn value(&self, field: &HtmlElement) -> String {
        Self::property(field, "value")
            .as_string()
            .unwrap_or_default()
    }

    /// Anchor and caret of `field`, in bytes of its `value`.
    fn selection(field: &HtmlElement, value: &str) -> (usize, usize) {
        let at = |name| {
            let units = Self::property(field, name).as_f64().unwrap_or_default();
            byte_at(value, units as u32)
        };
        let (from, to) = (at("selectionStart"), at("selectionEnd"));
        if Self::property(field, "selectionDirection")
            .as_string()
            .as_deref()
            == Some("backward")
        {
            (to, from)
        } else {
            (from, to)
        }
    }

    /// Tells the application what the keyboard did to a mirrored field, if that is
    /// the kind the field is. `always` also reports an unchanged field, for the
    /// sake of the composition's underline.
    fn report(&self, field: &HtmlElement, always: bool) -> bool {
        let value = self.value(field);
        let selection = Self::selection(field, &value);
        let event = {
            let mut mirror = self.mirror.borrow_mut();
            let Some(mirror) = mirror.as_mut() else {
                return false;
            };
            if !always && (mirror.value != value || mirror.selection == selection) {
                return true;
            }
            let edit = mirror.change(value, selection);
            Event::ReplaceText {
                range: edit.range,
                text: edit.text,
                selection: edit.selection,
                composing: mirror.composing(&self.composed.borrow()),
            }
        };
        self.push(event);
        true
    }

    /// Sends the canvas a key event, which winit handles like the browser's own.
    fn send(&self, kind: &str, init: &KeyboardEventInit) {
        init.set_bubbles(true);
        init.set_cancelable(true);
        if let Ok(event) = KeyboardEvent::new_with_keyboard_event_init_dict(kind, init) {
            let _ = self.canvas.dispatch_event(&event);
        }
    }

    /// Presses and releases a key that the keyboard only described as an edit.
    fn stroke(&self, key: &str, ctrl: bool, shift: bool) {
        let event = |key: &str, ctrl: bool, shift: bool| {
            let init = KeyboardEventInit::new();
            init.set_key(key);
            init.set_code(key);
            init.set_ctrl_key(ctrl);
            init.set_shift_key(shift);
            init
        };
        // winit reads the modifiers of a key event after the key itself.
        if ctrl {
            self.send("keydown", &event("Control", true, false));
        }
        if shift {
            self.send("keydown", &event("Shift", ctrl, true));
        }
        self.send("keydown", &event(key, ctrl, shift));
        self.send("keyup", &event(key, ctrl, shift));
        if shift {
            self.send("keyup", &event("Shift", ctrl, false));
        }
        if ctrl {
            self.send("keyup", &event("Control", false, false));
        }
    }

    fn key(&self, event: &KeyboardEvent) {
        let key = event.key();
        // The browser's own paste, which brings the system's text without asking the
        // reader. It fires `paste` on the field.
        if event.type_() == "keydown" && pastes(event) {
            return;
        }
        // The input method or the on-screen keyboard is busy with this one.
        if event.is_composing()
            || event.key_code() == 229
            || matches!(key.as_str(), "Process" | "Dead" | "Unidentified")
        {
            return;
        }
        let init = KeyboardEventInit::new();
        init.set_key(&key);
        init.set_code(&event.code());
        init.set_location(event.location());
        init.set_repeat(event.repeat());
        init.set_ctrl_key(event.ctrl_key());
        init.set_shift_key(event.shift_key());
        init.set_alt_key(event.alt_key());
        init.set_meta_key(event.meta_key());
        set(
            &init,
            "modifierAltGraph",
            event.get_modifier_state("AltGraph"),
        );
        self.used.set(false);
        self.send(&event.type_(), &init);
        // The field must not act on it as well. Of the browser's shortcuts, the
        // application's copy says whether it wants this one.
        if !crate::page_share::browser_shortcut(event) || self.used.get() {
            event.prevent_default();
        }
    }

    fn before_input(&self, event: &InputEvent) {
        let kind = event.input_type();
        if event.is_composing() || kind.contains("Composition") {
            return;
        }
        // What is a key to the application stays one. The rest happens in a mirrored
        // field, and is reported from there.
        let key = matches!(
            kind.as_str(),
            "insertLineBreak" | "insertParagraph" | "historyUndo" | "historyRedo"
        );
        if !key && self.mirror.borrow().is_some() {
            return;
        }
        match kind.as_str() {
            "insertLineBreak" | "insertParagraph" => self.stroke("Enter", false, false),
            "deleteContentBackward" => self.stroke("Backspace", false, false),
            "deleteContentForward" => self.stroke("Delete", false, false),
            "deleteWordBackward" => self.stroke("Backspace", true, false),
            "deleteWordForward" => self.stroke("Delete", true, false),
            "deleteSoftLineBackward" | "deleteHardLineBackward" => {
                self.stroke("Home", false, true);
                self.stroke("Backspace", false, false);
            }
            "historyUndo" => self.stroke("z", true, false),
            "historyRedo" => self.stroke("y", true, false),
            kind if kind.starts_with("insert") => {
                let text = event.data().or_else(|| {
                    event
                        .data_transfer()
                        .and_then(|data| data.get_data("text/plain").ok())
                });
                if let Some(text) = text.filter(|text| !text.is_empty()) {
                    self.push(Event::TextInput(text));
                }
            }
            _ => {}
        }
        if event.cancelable() {
            event.prevent_default();
        } else {
            self.taken.set(true);
        }
    }

    /// Something changed the field after all: an edit that could not be prevented,
    /// the end of a composition, or text filled in without `beforeinput`.
    fn input(&self, field: &HtmlElement, event: &web_sys::Event) {
        if self.quiet.get() || self.report(field, true) {
            return;
        }
        let input = event.dyn_ref::<InputEvent>();
        if self.composing.get() || input.is_some_and(InputEvent::is_composing) {
            return;
        }
        let composed = input.is_some_and(|i| i.input_type().contains("Composition"));
        if !self.taken.replace(false) && !composed {
            let value = self.value(field);
            let text = value.strip_prefix(FILLER).unwrap_or(&value);
            if !text.is_empty() && !FILLER.starts_with(text) {
                self.push(Event::TextInput(text.to_owned()));
            }
        }
        self.reset(field);
    }

    fn composition(&self, field: &HtmlElement, event: &CompositionEvent) {
        if self.quiet.get() {
            return;
        }
        let text = event.data().unwrap_or_default();
        let mirrored = self.mirror.borrow().is_some();
        match event.type_().as_str() {
            "compositionstart" => {
                self.composing.set(true);
                self.dropped.set(false);
                return;
            }
            "compositionupdate" if mirrored => {
                // The `input` that follows reports it.
                *self.composed.borrow_mut() = text;
                return;
            }
            "compositionupdate" => {
                self.push(Event::Ime(ImeEvent::Preedit { text, cursor: None }));
                return;
            }
            _ => {}
        }
        self.composing.set(false);
        self.composed.borrow_mut().clear();
        if self.report(field, true) {
            return;
        }
        if !self.dropped.replace(false) {
            self.push(Event::Ime(ImeEvent::Preedit {
                text: String::new(),
                cursor: None,
            }));
            if !text.is_empty() {
                self.push(Event::Ime(ImeEvent::Commit(text)));
            }
        }
        self.reset(field);
    }
}

impl TextAgent {
    /// Puts the hidden fields next to `canvas`, which is already in the page.
    /// `wake` makes the host come and [`take`](Self::take) what was typed.
    pub(crate) fn new(
        canvas: HtmlCanvasElement,
        used: Rc<Cell<bool>>,
        wake: impl Fn() + 'static,
    ) -> Option<Self> {
        let document = canvas.owner_document()?;
        let parent = canvas.parent_node()?;
        let create = |tag: &str| -> Option<HtmlElement> {
            let field: HtmlElement = document.create_element(tag).ok()?.unchecked_into();
            if tag == "input" {
                field.set_attribute("type", "password").ok()?;
            }
            for (name, value) in [
                ("tabindex", "-1"),
                ("aria-hidden", "true"),
                ("autocomplete", "off"),
                ("autocorrect", "off"),
                ("autocapitalize", "off"),
                ("spellcheck", "false"),
                ("wrap", "off"),
            ] {
                field.set_attribute(name, value).ok()?;
            }
            // 16px or more, or iOS zooms in on the field.
            field
                .set_attribute(
                    "style",
                    "position:absolute;left:0;top:0;width:1px;height:1em;margin:0;padding:0;\
                     border:0;outline:0;opacity:0;resize:none;overflow:hidden;\
                     pointer-events:none;caret-color:transparent;font-size:16px;\
                     scroll-margin:24px 8px",
                )
                .ok()?;
            parent
                .insert_before(&field, canvas.next_sibling().as_ref())
                .ok()?;
            Some(field)
        };
        let fields = [create("textarea")?, create("input")?];
        let focus_canvas = still_focus(&canvas);
        let shared = Rc::new(Shared {
            canvas: canvas.clone(),
            fields,
            queue: RefCell::default(),
            wake: Box::new(wake),
            used,
            composing: Cell::new(false),
            dropped: Cell::new(false),
            taken: Cell::new(false),
            quiet: Cell::new(false),
            resized: Cell::new(false),
            mirror: RefCell::default(),
            composed: RefCell::default(),
            middle: Cell::new(false),
        });
        let mut agent = Self {
            shared: shared.clone(),
            focus_canvas: focus_canvas.clone(),
            node: None,
            kind: TextInputKind::Text,
            place: None,
            seen: None,
            touch: None,
            reopen: false,
            listeners: Vec::new(),
        };

        // winit focuses the canvas when it is pressed. While a hidden field has the
        // keyboard it has to keep it, or a phone's keyboard closes and reopens.
        let holder = shared.clone();
        let focus = Closure::<dyn FnMut()>::new(move || {
            if holder.field().is_none() {
                let _ = focus_canvas.call0(&holder.canvas);
            }
        });
        set(&canvas, "focus", focus.into_js_value());

        // The application has not lost the focus when a hidden field takes it. This
        // listener captures, so it runs before winit's and can stop the event.
        let holder = shared.clone();
        agent.listen(&canvas, "blur", true, move |event| {
            if let Some(event) = event.dyn_ref::<FocusEvent>()
                && holder.ours(event.related_target())
            {
                event.stop_immediate_propagation();
            }
        });

        // A middle click closes tabs. On Linux it also pastes the primary selection,
        // and no click may leave that in a hidden field or bring one forward.
        for kind in ["pointerdown", "keydown", "mousedown", "mouseup", "auxclick"] {
            let holder = shared.clone();
            agent.listen(&canvas, kind, true, move |event| {
                let button = event.dyn_ref::<MouseEvent>().map(MouseEvent::button);
                match event.type_().as_str() {
                    "pointerdown" => holder.middle.set(button == Some(1)),
                    "keydown" => holder.middle.set(false),
                    _ if button == Some(1) => event.prevent_default(),
                    _ => {}
                }
            });
        }

        for field in &shared.fields {
            for kind in ["keydown", "keyup"] {
                let holder = shared.clone();
                agent.listen(field, kind, false, move |event| {
                    if let Some(event) = event.dyn_ref::<KeyboardEvent>() {
                        holder.key(event);
                    }
                });
            }
            let holder = shared.clone();
            agent.listen(field, "paste", false, move |event| {
                let get = |of: &wasm_bindgen::JsValue, name: &str| {
                    js_sys::Reflect::get(of, &name.into()).unwrap_or_default()
                };
                let data = get(&event, "clipboardData");
                let read = get(&data, "getData").dyn_into::<js_sys::Function>().ok();
                let text = read.and_then(|read| read.call1(&data, &"text/plain".into()).ok());
                event.prevent_default();
                // The application pastes it, with its own rules and undo.
                crate::web_clipboard::give(text.and_then(|t| t.as_string()).unwrap_or_default());
                holder.stroke("v", true, false);
                crate::web_clipboard::drop_given();
            });
            let holder = shared.clone();
            agent.listen(field, "beforeinput", false, move |event| {
                if let Some(event) = event.dyn_ref::<InputEvent>() {
                    holder.before_input(event);
                }
            });
            let (holder, own) = (shared.clone(), field.clone());
            agent.listen(field, "input", false, move |event| {
                holder.input(&own, &event);
            });
            // The keyboard moved the caret, as by a swipe on its space bar.
            let (holder, own) = (shared.clone(), field.clone());
            agent.listen(field, "selectionchange", false, move |_| {
                if !holder.quiet.get() && !holder.composing.get() && focused(&own) {
                    holder.report(&own, false);
                }
            });
            for kind in ["compositionstart", "compositionupdate", "compositionend"] {
                let (holder, own) = (shared.clone(), field.clone());
                agent.listen(field, kind, false, move |event| {
                    if let Some(event) = event.dyn_ref::<CompositionEvent>() {
                        holder.composition(&own, event);
                    }
                });
            }
            // Leaving the page from a hidden field, or coming back to it, is leaving
            // or entering the canvas as far as winit is concerned.
            for kind in ["blur", "focus"] {
                let holder = shared.clone();
                agent.listen(field, kind, false, move |event| {
                    if let Some(event) = event.dyn_ref::<FocusEvent>()
                        && !holder.quiet.get()
                        && !holder.ours(event.related_target())
                        && let Ok(copy) = FocusEvent::new(&event.type_())
                    {
                        let _ = holder.canvas.dispatch_event(&copy);
                    }
                });
            }
        }
        if let Some(window) = document.default_view()
            && let Ok(view) = js_sys::Reflect::get(&window, &"visualViewport".into())
            && let Ok(view) = view.dyn_into::<web_sys::EventTarget>()
        {
            let holder = shared.clone();
            let at_start = window_size(&window);
            let last = Cell::new(at_start);
            let own = window.clone();
            agent.listen(&view, "resize", false, move |_| {
                // A pinch resizes what shows too, and the reader chose where to
                // look: only a keyboard, or the window, calls for the caret.
                let now = window_size(&own);
                let before = last.replace(now);
                let moved = (now.0 - before.0).abs() > 2.0 || (now.1 - before.1).abs() > 2.0;
                if moved && holder.field().is_some() {
                    holder.resized.set(true);
                    (holder.wake)();
                }
            });
        }
        Some(agent)
    }

    fn listen(
        &mut self,
        target: &web_sys::EventTarget,
        kind: &'static str,
        capture: bool,
        handler: impl FnMut(web_sys::Event) + 'static,
    ) {
        let closure = Closure::<dyn FnMut(web_sys::Event)>::new(handler);
        let target: &web_sys::EventTarget = target;
        let _ = target.add_event_listener_with_callback_and_bool(
            kind,
            closure.as_ref().unchecked_ref(),
            capture,
        );
        self.listeners.push((target.clone(), kind, closure));
    }

    pub(crate) fn take(&self) -> Vec<Event> {
        std::mem::take(&mut self.shared.queue.borrow_mut())
    }

    /// Follows a finger, so that a tap on the focused field can bring back a
    /// keyboard that was put away.
    pub(crate) fn touch(&mut self, started: bool, ended: bool, cancelled: bool, at: Point) {
        if started {
            self.touch = Some((at, self.shared.field().is_some()));
        } else if ended
            && let Some((from, held)) = self.touch.take()
            && held
            && !cancelled
            && from.distance(at) < TAP_SLOP
        {
            self.reopen = true;
        }
    }

    /// Gives the keyboard to the right element for what has the focus in `tree`.
    /// Called while the browser's event is still being handled, which iOS needs
    /// before it shows a keyboard.
    pub(crate) fn sync(&mut self, tree: &mut UiTree) {
        let reopen = std::mem::take(&mut self.reopen);
        let held = self.shared.field().cloned();
        let area = tree.ime_cursor_area();
        let Some(area) = area else {
            self.node = None;
            if held.is_some() {
                let _ = self.focus_canvas.call0(&self.shared.canvas);
            }
            return;
        };
        // The application takes the keyboard only if the page gave it to us, and
        // not for a finger that may be about to scroll.
        if held.is_none()
            && (self.shared.middle.get() || self.touch.is_some() || !focused(&self.shared.canvas))
        {
            return;
        }
        let kind = tree.text_input_kind();
        let field = self.shared.fields[usize::from(kind == TextInputKind::Password)].clone();
        let moved_on = self.node != tree.focused();
        self.node = tree.focused();
        if held.as_ref() != Some(&field) || self.kind != kind {
            describe(&field, kind);
        }
        let state = (kind != TextInputKind::Password)
            .then(|| tree.text_input_state())
            .flatten();
        let stale = match (&*self.shared.mirror.borrow(), state) {
            (Some(mirror), Some(state)) => !mirror.agrees(state),
            (None, None) => false,
            _ => true,
        };
        let held_here = held.as_ref() == Some(&field);
        // The keyboard's word is given up when the application moved on, or changed
        // or refused what was composed.
        let give_up = self.shared.composing.get() && (moved_on || stale);
        // A keyboard reads how it should look when its field gets the focus.
        let again = held_here && (reopen || give_up || self.kind != kind);
        self.kind = kind;
        if again || !held_here {
            self.shared.dropped.set(give_up);
            self.shared.quiet.set(true);
            if again {
                let _ = field.blur();
            }
            if give_up {
                self.shared.composing.set(false);
                self.shared.composed.borrow_mut().clear();
                if let Some(state) = state {
                    let caret = state.selection.1;
                    self.shared.push(Event::ReplaceText {
                        range: caret..caret,
                        text: String::new(),
                        selection: state.selection,
                        composing: None,
                    });
                }
            }
            self.fill(&field, state);
            // A browser that moves the page for the focused field must find it at
            // the caret already.
            self.place = None;
            self.place(&field, area);
            let _ = still_focus(&field).call0(&field);
            self.shared.quiet.set(false);
        } else if stale {
            self.fill(&field, state);
        }
        self.place(&field, area);
        self.follow(tree, &field);
    }

    /// Brings the caret into view when it moved or the keyboard opened: with the
    /// application's own scrolling first, then the page's.
    fn follow(&mut self, tree: &mut UiTree, field: &HtmlElement) {
        // A finger is down: it may be scrolling.
        let Some(area) = tree.ime_cursor_area() else {
            return;
        };
        if self.touch.is_some() {
            return;
        }
        let (selection, length) = match tree.text_input_state() {
            Some(state) => (state.selection, state.text.len()),
            // All that is known of a password is where its caret is.
            None => ((area.x0 as usize, 0), 0),
        };
        let now = Some((self.node, selection, length));
        let resized = self.shared.resized.take();
        if self.seen == now && !resized {
            return;
        }
        self.seen = now;
        let canvas = self.shared.canvas.get_bounding_client_rect();
        let Some(visible) = visible_part(&self.shared.canvas) else {
            return;
        };
        let visible = visible - Vec2::new(canvas.left(), canvas.top());
        if tree.reveal_ime_caret(visible)
            && let Some(area) = tree.ime_cursor_area()
        {
            self.place(field, area);
        }
        if let Some(area) = tree.ime_cursor_area()
            && (area.y0 < visible.y0 - 0.5 || area.y1 > visible.y1 + 0.5)
        {
            let options = web_sys::ScrollIntoViewOptions::new();
            options.set_block(web_sys::ScrollLogicalPosition::Nearest);
            options.set_inline(web_sys::ScrollLogicalPosition::Nearest);
            field.scroll_into_view_with_scroll_into_view_options(&options);
        }
    }

    /// Writes the field anew: the text around the caret, or the filler.
    fn fill(&self, field: &HtmlElement, state: Option<TextInputState<'_>>) {
        let mirror = state.map(Mirror::of);
        match &mirror {
            Some(mirror) => self.shared.write(field, &mirror.value, mirror.selection),
            None => self.shared.reset(field),
        }
        *self.shared.mirror.borrow_mut() = mirror;
    }

    /// Puts the field at the caret, where an input method shows its candidates,
    /// without leaving the canvas.
    fn place(&mut self, field: &HtmlElement, area: Rect) {
        if self.place == Some(area) {
            return;
        }
        self.place = Some(area);
        let canvas = &self.shared.canvas;
        let x = area.x0.min(f64::from(canvas.client_width()) - 1.0).max(0.0);
        let y = area
            .y0
            .min(f64::from(canvas.client_height()) - area.height())
            .max(0.0);
        let style = field.style();
        let left = f64::from(canvas.offset_left()) + x;
        let top = f64::from(canvas.offset_top()) + y;
        let _ = style.set_property("left", &format!("{left}px"));
        let _ = style.set_property("top", &format!("{top}px"));
        let _ = style.set_property("height", &format!("{}px", area.height()));
    }
}

impl Drop for TextAgent {
    fn drop(&mut self) {
        for (target, kind, closure) in &self.listeners {
            let callback = closure.as_ref().unchecked_ref();
            let _ = target.remove_event_listener_with_callback(kind, callback);
            let _ = target.remove_event_listener_with_callback_and_bool(kind, callback, true);
        }
        for field in &self.shared.fields {
            field.remove();
        }
    }
}
