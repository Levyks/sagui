//! What the user does on the canvas, and what the page around it keeps of its own:
//! scrolling by wheel and finger, and the browser's shortcuts.
//!
//! The application is told of an event while the browser waits for the answer, so it
//! can say whether it used it, and the browser acts on the rest.

use super::dom::{self, Listener};
use super::dpi::{LogicalPosition, PhysicalPosition};
use super::event::{
    DeviceId, ElementState, KeyEvent, Modifiers, MouseButton, MouseScrollDelta, Touch, TouchPhase,
    WindowEvent,
};
use super::event_loop::{push, turn};
use super::keyboard::{Key, ModifiersState, NamedKey};
use sagui_core::geometry::Point;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::js_sys::{Array, Object, Reflect};
use web_sys::{
    Element, Event, EventTarget, FocusEvent, HtmlCanvasElement, HtmlElement, KeyboardEvent,
    MouseEvent, Node, PointerEvent, TouchEvent, WheelEvent, Window,
};

/// A wheel that rests this long ends its gesture, in milliseconds.
const PAUSE: f64 = 300.0;

/// A finger that has rested this long, in milliseconds, holds what it is on.
const HOLD: f64 = 250.0;

#[wasm_bindgen]
extern "C" {
    /// `PointerEvent` as `web-sys` does not have it.
    type Fine;
    /// Not rounded.
    #[wasm_bindgen(method, getter, js_name = offsetX)]
    fn x(this: &Fine) -> f64;
    #[wasm_bindgen(method, getter, js_name = offsetY)]
    fn y(this: &Fine) -> f64;
    /// An error in a Safari without it.
    #[wasm_bindgen(method, catch, js_name = getCoalescedEvents)]
    fn steps(this: &Fine) -> Result<Array, JsValue>;
}

/// What the listeners and the host share.
pub(crate) struct Page {
    canvas: HtmlCanvasElement,
    /// Elements that stand in for the canvas when they have the keyboard.
    own: RefCell<Vec<Element>>,
    /// The focus is moving between our own elements.
    pub quiet: Cell<bool>,
    focused: Cell<bool>,
    modifiers: Cell<ModifiersState>,
    /// Whether the application used the last wheel step or key press.
    used: Cell<bool>,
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
    wheel_at: Cell<Point>,
    /// Whether the canvas had the focus when the last press began.
    before: Cell<bool>,
    /// The last press was the middle button's, which is not for typing.
    middle: Cell<bool>,
    /// Whether the application took the last press of a side button of the mouse.
    side: Cell<bool>,
}

/// Whether anything but the application could scroll: the page, an element of it
/// around the canvas, or a page around this one. A canvas that is all there is
/// keeps every gesture, which also keeps the browser from reloading on a pull.
fn page_scrolls(canvas: &HtmlCanvasElement) -> bool {
    let Some(window) = canvas.owner_document().and_then(|d| d.default_view()) else {
        return false;
    };
    let top = window.parent().ok().flatten();
    if top.is_some_and(|parent| !Object::is(&parent, &window)) {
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
    Reflect::get(window, &"visualViewport".into())
        .and_then(|view| Reflect::get(&view, &"scale".into()))
        .ok()
        .and_then(|scale| scale.as_f64())
        .is_some_and(|scale| scale > 1.01)
}

/// Where the first finger is, in CSS pixels.
fn finger_at(event: &Event) -> Option<(f64, f64)> {
    let touch = event.dyn_ref::<TouchEvent>()?.touches();
    let first = Reflect::get_u32(&touch, 0).ok()?;
    let read = |name: &str| Reflect::get(&first, &name.into()).ok()?.as_f64();
    Some((read("clientX")?, read("clientY")?))
}

/// How many fingers are down.
fn fingers(event: &Event) -> u32 {
    event
        .dyn_ref::<TouchEvent>()
        .map_or(1, |touch| touch.touches().length())
}

/// A combination that browsers act on and applications seldom do.
fn browser_shortcut(event: &KeyboardEvent) -> bool {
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

/// A key by the name the browser gives it.
fn key(name: &str) -> Key {
    Key::Named(match name {
        "Tab" => NamedKey::Tab,
        "Enter" => NamedKey::Enter,
        " " => NamedKey::Space,
        "Escape" => NamedKey::Escape,
        "Backspace" => NamedKey::Backspace,
        "Delete" => NamedKey::Delete,
        "ArrowLeft" => NamedKey::ArrowLeft,
        "ArrowRight" => NamedKey::ArrowRight,
        "ArrowUp" => NamedKey::ArrowUp,
        "ArrowDown" => NamedKey::ArrowDown,
        "Home" => NamedKey::Home,
        "End" => NamedKey::End,
        "PageUp" => NamedKey::PageUp,
        "PageDown" => NamedKey::PageDown,
        "Insert" => NamedKey::Insert,
        "ContextMenu" => NamedKey::ContextMenu,
        "F1" => NamedKey::F1,
        "F2" => NamedKey::F2,
        "F3" => NamedKey::F3,
        "F4" => NamedKey::F4,
        "F5" => NamedKey::F5,
        "F6" => NamedKey::F6,
        "F7" => NamedKey::F7,
        "F8" => NamedKey::F8,
        "F9" => NamedKey::F9,
        "F10" => NamedKey::F10,
        "F11" => NamedKey::F11,
        "F12" => NamedKey::F12,
        // Names of other keys are English words.
        _ if name.is_ascii() && name.len() > 1 => return Key::Unidentified,
        typed => return Key::Character(typed.to_owned()),
    })
}

fn push_key(name: &str, state: ElementState, repeat: bool) {
    let logical_key = key(name);
    let text = match &logical_key {
        Key::Character(text) => Some(text.clone()),
        Key::Named(NamedKey::Space) => Some(" ".to_owned()),
        _ => None,
    };
    push(WindowEvent::KeyboardInput {
        device_id: DeviceId,
        event: KeyEvent {
            logical_key,
            text,
            state,
            repeat,
        },
        is_synthetic: false,
    });
}

impl Page {
    pub(super) fn new(canvas: &HtmlCanvasElement) -> Rc<Self> {
        // The browser pans with a finger the application has no use for, and zooms
        // with two, and then cancels the application's touch. A double tap stays a
        // double tap. A page whose application needs two fingers itself sets
        // `touch-action: pan-x pan-y !important` on the canvas.
        let _ = canvas.style().set_property("touch-action", "manipulation");
        Rc::new(Self {
            canvas: canvas.clone(),
            own: RefCell::default(),
            quiet: Cell::new(false),
            focused: Cell::new(false),
            modifiers: Cell::default(),
            used: Cell::new(false),
            claimed: Cell::new(None),
            ways: Cell::new(0),
            down: Cell::default(),
            pinching: Cell::new(false),
            wheel: Cell::new(None),
            wheel_at: Cell::default(),
            before: Cell::new(false),
            middle: Cell::new(false),
            side: Cell::new(false),
        })
    }

    pub(super) fn listen(self: &Rc<Self>) -> Vec<Listener> {
        let canvas = &self.canvas;
        let mut all = Vec::from(self.adopt(canvas));
        let mut on = |target: &EventTarget, kind, f: fn(&Self, &Event)| {
            let this = self.clone();
            all.push(Listener::new(target, kind, true, move |event| {
                f(&this, &event);
            }));
        };
        for kind in ["pointerdown", "pointermove", "pointerup", "pointercancel"] {
            on(canvas, kind, |this, event| {
                this.pointer(event.unchecked_ref());
            });
        }
        // The browser goes back or forward when a side button is let go, unless the
        // application has a use for it, such as closing a page of its own. A middle
        // click closes tabs. On Linux it also pastes the primary selection, and no
        // click may leave that in a hidden field or bring one forward.
        for kind in ["mousedown", "mouseup", "auxclick"] {
            on(canvas, kind, |this, event| {
                let button = event.unchecked_ref::<MouseEvent>().button();
                if button == 1 || this.side.get() && matches!(button, 3 | 4) {
                    event.prevent_default();
                }
            });
        }
        on(canvas, "contextmenu", |_, event| event.prevent_default());
        on(canvas, "touchstart", |this, event| {
            if fingers(event) < 2 {
                this.claimed.set(None);
                this.pinching.set(false);
                if let Some((x, y)) = finger_at(event) {
                    this.down.set((event.time_stamp(), x, y));
                }
            } else if this.claimed.get() != Some(true) {
                // A gesture the application has begun stays with it.
                this.pinching.set(true);
            }
        });
        on(canvas, "touchmove", |this, event| {
            let taken = || this.claimed.get().unwrap_or_else(|| this.expects(event));
            if !this.pinching.get() && (taken() || !page_scrolls(&this.canvas)) {
                event.prevent_default();
            }
        });
        on(canvas, "wheel", |this, event| {
            this.wheel(event.unchecked_ref());
        });
        if let Some(window) = canvas.owner_document().and_then(|d| d.default_view()) {
            on(&window, "wheel", |this, event| {
                if event.target().as_ref() != Some(&this.canvas) {
                    this.wheel.set(Some((false, event.time_stamp())));
                }
            });
        }
        for kind in ["keydown", "keyup"] {
            on(canvas, kind, |this, event| this.key(event.unchecked_ref()));
        }
        all
    }

    /// Makes the focus of `element`, or of one in it, that of the window.
    pub fn adopt(self: &Rc<Self>, element: &HtmlElement) -> [Listener; 2] {
        self.own.borrow_mut().push(element.clone().into());
        ["focusin", "focusout"].map(|kind| {
            let this = self.clone();
            Listener::new(element, kind, false, move |event| {
                let comes = kind == "focusin";
                let event: &FocusEvent = event.unchecked_ref();
                let other = event.related_target();
                let other = other.as_ref().and_then(|other| other.dyn_ref::<Node>());
                let ours = || this.own.borrow().iter().any(|own| own.contains(other));
                if this.quiet.get()
                    || !comes && other.is_some() && ours()
                    || this.focused.replace(comes) == comes
                {
                    return;
                }
                if !comes {
                    // They may be let go elsewhere.
                    this.hold(ModifiersState::default());
                }
                push(WindowEvent::Focused(comes));
                turn();
            })
        })
    }

    pub fn has_focus(&self) -> bool {
        self.focused.get()
    }

    /// Gives the canvas the keyboard, unless something stands in for it: a hidden field
    /// has to keep it, or a phone's keyboard closes and reopens.
    fn take_keyboard(&self) {
        let document = self.canvas.owner_document();
        let active = document.and_then(|document| document.active_element());
        let active = active.as_deref();
        if !self.own.borrow().iter().any(|own| own.contains(active)) {
            dom::focus(&self.canvas);
        }
    }

    /// The hidden fields that are typed in, which are all that is told not to complete.
    #[cfg(feature = "a11y")]
    pub fn fields(&self) -> Vec<HtmlElement> {
        let own = self.own.borrow();
        let fields = own.iter().filter(|own| own.has_attribute("autocomplete"));
        fields.map(|own| own.clone().unchecked_into()).collect()
    }

    fn hold(&self, state: ModifiersState) {
        if self.modifiers.replace(state) != state {
            push(WindowEvent::ModifiersChanged(Modifiers(state)));
        }
    }

    fn hold_with(&self, event: &MouseEvent) {
        self.hold(ModifiersState {
            shift: event.shift_key(),
            control: event.ctrl_key(),
            alt: event.alt_key(),
            logo: event.meta_key(),
        });
    }

    /// From CSS pixels to those of the screen.
    fn physical(&self, x: f64, y: f64) -> PhysicalPosition<f64> {
        let scale = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
        LogicalPosition::new(x, y).to_physical(scale)
    }

    fn pointer(&self, event: &PointerEvent) {
        let phase = match event.type_().as_str() {
            "pointerdown" => TouchPhase::Started,
            "pointermove" => TouchPhase::Moved,
            "pointerup" => TouchPhase::Ended,
            _ => TouchPhase::Cancelled,
        };
        let button = event.button();
        let touch = event.pointer_type() == "touch";
        match phase {
            TouchPhase::Started => {
                // A second finger comes after the first press focused the canvas.
                if event.is_primary() {
                    self.before.set(self.focused.get());
                }
                self.middle.set(button == 1);
            }
            TouchPhase::Ended if self.side.get() && matches!(button, 3 | 4) => {
                event.prevent_default();
            }
            // A touch focused the canvas, and then only scrolled the page.
            TouchPhase::Cancelled if !self.before.get() => {
                let _ = self.canvas.blur();
            }
            _ => {}
        }
        // A button pressed while another is held comes as a movement.
        let pressing = phase == TouchPhase::Started || phase == TouchPhase::Moved && button >= 0;
        if pressing {
            // No text of the page is selected, and what that also stops is done here.
            event.prevent_default();
            self.take_keyboard();
        }
        self.hold_with(event);

        // Every step since the last frame, for drawing by hand.
        let fine: &Fine = event.unchecked_ref();
        let steps = if phase == TouchPhase::Moved && !pressing {
            fine.steps().unwrap_or_default()
        } else {
            Array::new()
        };
        let at = |place: &Fine| {
            let position = self.physical(place.x(), place.y());
            push(if touch {
                WindowEvent::Touch(Touch {
                    phase,
                    location: position,
                    id: event.pointer_id() as u64,
                })
            } else {
                WindowEvent::CursorMoved {
                    device_id: DeviceId,
                    position,
                }
            });
        };
        if steps.length() == 0 {
            at(fine);
        }
        for step in steps.iter() {
            at(step.unchecked_ref());
        }
        if !touch && phase == TouchPhase::Cancelled {
            // The browser pans with a pen: let go where that presses nothing.
            push(WindowEvent::CursorMoved {
                device_id: DeviceId,
                position: PhysicalPosition::new(-1e6, -1e6),
            });
        }
        if !touch && (button >= 0 || phase == TouchPhase::Cancelled) {
            let (button, mask) = match button {
                1 => (MouseButton::Middle, 4),
                2 => (MouseButton::Right, 2),
                3 => (MouseButton::Back, 8),
                4 => (MouseButton::Forward, 16),
                ..=0 => (MouseButton::Left, 1),
                other => (MouseButton::Other(other as u16), 0),
            };
            let pressed = match phase {
                TouchPhase::Started => true,
                TouchPhase::Moved => event.buttons() & mask != 0,
                _ => false,
            };
            push(WindowEvent::MouseInput {
                device_id: DeviceId,
                state: if pressed {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                },
                button,
            });
        }
        turn();
        if phase == TouchPhase::Started && !touch {
            // Fails when the pointer is gone by now.
            let _ = self.canvas.set_pointer_capture(event.pointer_id());
        }
    }

    /// The application gets each wheel step, and the browser scrolls with it in its own
    /// way unless the application used it.
    fn wheel(&self, event: &WheelEvent) {
        let now = event.time_stamp();
        // Zooming, and a pinch on a touchpad, are the reader's unless the
        // application takes them, like its shortcuts.
        let zooms = event.ctrl_key();
        let running = self
            .wheel
            .get()
            .filter(|(_, at)| !zooms && now - at < PAUSE);
        // A gesture that began on the page stays with it.
        let used = running.is_none_or(|(own, _)| own) && self.step(event);
        if zooms {
            if used {
                event.prevent_default();
            }
            return;
        }
        let mine = running.map_or(used, |(own, _)| own);
        self.wheel.set(Some((mine, now)));
        if mine || !page_scrolls(&self.canvas) {
            event.prevent_default();
        }
    }

    /// Gives a wheel step to the application. Returns whether it used it.
    fn step(&self, event: &WheelEvent) -> bool {
        // Before the unit: Firefox gives pixels to who does not ask for it.
        let (x, y) = (-event.delta_x(), -event.delta_y());
        let delta = match event.delta_mode() {
            WheelEvent::DOM_DELTA_LINE => MouseScrollDelta::LineDelta(x as f32, y as f32),
            WheelEvent::DOM_DELTA_PIXEL => MouseScrollDelta::PixelDelta(self.physical(x, y)),
            _ => return false,
        };
        let fine: &Fine = event.unchecked_ref();
        self.wheel_at.set(Point::new(fine.x(), fine.y()));
        self.used.set(false);
        self.hold_with(event);
        push(WindowEvent::MouseWheel {
            device_id: DeviceId,
            delta,
            phase: TouchPhase::Moved,
        });
        turn();
        self.used.get()
    }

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

    /// Gives a key to the application, from the canvas or what stands in for it. The
    /// browser acts on its own shortcuts, if the application did not use them, and on
    /// nothing else.
    pub fn key(&self, event: &KeyboardEvent) {
        let state = if event.type_() == "keydown" {
            self.middle.set(false);
            ElementState::Pressed
        } else {
            ElementState::Released
        };
        self.used.set(false);
        self.hold(ModifiersState {
            shift: event.shift_key(),
            control: event.ctrl_key(),
            alt: event.alt_key(),
            logo: event.meta_key(),
        });
        push_key(&event.key(), state, event.repeat());
        turn();
        if self.used.get() || !browser_shortcut(event) {
            event.prevent_default();
        }
    }

    /// Presses and releases a key that nobody pressed.
    pub fn stroke(&self, name: &str, control: bool, shift: bool) {
        let held = self.modifiers.get();
        self.hold(ModifiersState {
            shift,
            control,
            ..ModifiersState::default()
        });
        push_key(name, ElementState::Pressed, false);
        push_key(name, ElementState::Released, false);
        self.hold(held);
        turn();
    }

    /// Whether the last press was the middle button's.
    pub fn middle(&self) -> bool {
        self.middle.get()
    }

    /// Where the wheel step being given to the application is. The pointer need not
    /// have moved there: the page may have scrolled under it.
    pub fn wheel_at(&self) -> Point {
        self.wheel_at.get()
    }

    /// Records whether the application used the wheel step or key press it was
    /// just given.
    pub fn used(&self, used: bool) {
        if used {
            self.used.set(true);
        }
    }

    /// Records whether the application took the press of a side button.
    pub fn side_button(&self, taken: bool) {
        self.side.set(taken);
    }

    /// Records which ways the finger that came down would be the application's.
    pub fn finger_down(&self, ways: u8) {
        self.ways.set(ways);
    }

    /// Records whose the moving finger is.
    pub fn claimed(&self, claimed: Option<bool>) {
        self.claimed.set(claimed);
    }
}
