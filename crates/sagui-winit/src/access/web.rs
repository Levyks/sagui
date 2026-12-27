//! Screen readers in a browser: they read the elements of a page, so there is one for
//! each node of the application, over the canvas, where nobody sees it and no pointer
//! meets it.
//!
//! A page is not told whether somebody reads it with a screen reader, and keeping the
//! elements takes time in every frame. So there are none until somebody presses a button
//! that only screen readers find, before the canvas. Until then this costs that button.
//!
//! The focus of the application is that of the page: the element of the focused node has
//! it, or the hidden field of `text_agent` for one that is typed in, which then has the
//! node's name and its place among the elements.

use super::aria::{self, Attributes, Kind};
use super::{Event, WindowEvent};
use crate::sys::dom::{self, Listener};
use crate::sys::event_loop::{ActiveEventLoop, EventLoopProxy};
use crate::sys::page::Page;
use crate::sys::window::Window;
use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, TreeId, TreeUpdate};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement, Text};

/// What covers the canvas shows nothing and does not take part in the page's layout.
const COVER: &str = "position:absolute;opacity:0;pointer-events:none;margin:0;padding:0;border:0;\
                     overflow:hidden;overflow:clip;contain:strict;white-space:nowrap;";
const PART: &str = "position:absolute;margin:0;padding:0;border:0;";

/// A node as the page has it.
struct Shown {
    node: Node,
    kind: Kind,
    size: Option<usize>,
    /// Has the elements of the children.
    element: HtmlElement,
    /// What the node is to a reader: a field in `element`, or that itself.
    control: HtmlElement,
    attributes: Attributes,
    text: Option<Text>,
    /// From the corner of the parent, and its size, in CSS pixels.
    place: [i32; 4],
    /// What was last said of a node that speaks up.
    said: String,
    /// The update it was last in.
    update: u32,
}

/// The elements, once there are any.
struct Cover {
    element: HtmlElement,
    /// Where messages are said, politely and at once.
    voices: [HtmlElement; 2],
    nodes: sagui_core::map::Map<u64, Shown>,
    update: u32,
    /// Where the canvas is.
    place: [i32; 4],
    /// Attributes of the focused node on the hidden fields.
    typing: Attributes,
    /// The node whose place a hidden field has.
    typed: Option<u64>,
}

struct Shared {
    document: Document,
    page: Rc<Page>,
    canvas: HtmlElement,
    /// What the ids of the elements start with: there may be other applications.
    prefix: String,
    cover: RefCell<Option<Cover>>,
    /// The node with the focus, as far as the page was told.
    focus: Cell<u64>,
    tell: Box<dyn Fn(WindowEvent)>,
}

/// Keeps the elements in step with the application, until it is dropped.
pub struct Adapter {
    shared: Rc<Shared>,
    start: HtmlElement,
    /// Has the listeners of the elements too.
    _start_pressed: Listener,
}

fn patch(element: &Element, old: &Attributes, new: &Attributes) {
    for (name, value) in aria::changes(old, new) {
        let _ = match value {
            Some(value) => element.set_attribute(name, value),
            None => element.remove_attribute(name),
        };
    }
}

fn css([x, y, width, height]: [i32; 4]) -> String {
    format!("left:{x}px;top:{y}px;width:{width}px;height:{height}px")
}

impl Shared {
    fn create(&self, tag: &str) -> Option<HtmlElement> {
        let element = self.document.create_element(tag).ok()?;
        Some(element.unchecked_into())
    }

    fn id(&self, id: u64) -> String {
        format!("{}{id:x}", self.prefix)
    }

    /// The node an event is of.
    fn node(&self, event: &web_sys::Event) -> Option<u64> {
        let mut at = event.target()?.dyn_into::<Element>().ok();
        while let Some(element) = at {
            if let Some(id) = element.id().strip_prefix(&self.prefix) {
                return u64::from_str_radix(id, 16).ok();
            }
            at = element.parent_element();
        }
        None
    }

    fn request(&self, node: u64, action: Action, data: Option<ActionData>) {
        (self.tell)(WindowEvent::ActionRequested(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: NodeId(node),
            data,
        }));
        // The answer is read right after it, before there is a frame.
        (self.tell)(WindowEvent::InitialTreeRequested);
    }

    /// Asks for what `of` says of the node of an event.
    fn ask(&self, event: &web_sys::Event, of: impl Fn(&Node) -> Option<Action>) {
        if let Some(id) = self.node(event)
            && let Some(cover) = &*self.cover.borrow()
            && let Some(shown) = cover.nodes.get(&id)
            && let Some(action) = of(&shown.node)
        {
            self.request(id, action, None);
        }
    }

    /// Somebody reads the page.
    fn begin(self: &Rc<Self>) -> Option<Vec<Listener>> {
        let element = self.create("div")?;
        let voices = [self.create("div")?, self.create("div")?];
        for (voice, how) in voices.iter().zip(["polite", "assertive"]) {
            voice.set_attribute("aria-live", how).ok()?;
            element.append_child(voice).ok()?;
        }
        for (at, field) in self.page.fields().iter().enumerate() {
            field.set_id(&format!("{}field{at}", self.prefix));
        }
        let after = self.canvas.next_sibling();
        let parent = self.canvas.parent_node()?;
        parent.insert_before(&element, after.as_ref()).ok()?;

        let mut listeners = Vec::from(self.page.adopt(&element));
        for kind in ["keydown", "keyup"] {
            let page = self.page.clone();
            listeners.push(Listener::new(&element, kind, false, move |event| {
                page.key(event.unchecked_ref());
            }));
        }
        let this = self.clone();
        listeners.push(Listener::new(&element, "click", false, move |event| {
            // A field would take or lose the focus by itself.
            event.prevent_default();
            this.ask(&event, aria::press);
        }));
        let this = self.clone();
        listeners.push(Listener::new(
            &element,
            "contextmenu",
            false,
            move |event| {
                event.prevent_default();
                let menu = Action::ShowContextMenu;
                this.ask(&event, |node| node.supports_action(menu).then_some(menu));
            },
        ));
        let this = self.clone();
        listeners.push(Listener::new(&element, "focusin", false, move |event| {
            if let Some(id) = this.node(&event)
                && this.focus.get() != id
            {
                this.request(id, Action::Focus, None);
            }
        }));
        let this = self.clone();
        listeners.push(Listener::new(&element, "input", false, move |event| {
            this.input(&event);
        }));

        *self.cover.borrow_mut() = Some(Cover {
            element,
            voices,
            nodes: Default::default(),
            update: 0,
            place: [0; 4],
            typing: Attributes::new(),
            typed: None,
        });
        dom::focus(&self.canvas);
        (self.tell)(WindowEvent::InitialTreeRequested);
        Some(listeners)
    }

    /// The value of a field was changed, not by a key.
    fn input(&self, event: &web_sys::Event) {
        let Some(id) = self.node(event) else {
            return;
        };
        let mut cover = self.cover.borrow_mut();
        let Some(shown) = cover.as_mut().and_then(|cover| cover.nodes.get_mut(&id)) else {
            return;
        };
        let node = &shown.node;
        let sets = node.supports_action(Action::SetValue);
        let (action, data) = if shown.kind != Kind::Range {
            let value = dom::text(&shown.control, "value");
            (Action::SetValue, Some(ActionData::Value(value.into())))
        } else {
            let value = dom::number(&shown.control, "valueAsNumber").unwrap_or_default();
            if sets {
                (Action::SetValue, Some(ActionData::NumericValue(value)))
            } else if Some(value) > node.numeric_value() {
                (Action::Increment, None)
            } else {
                (Action::Decrement, None)
            }
        };
        // Written again with the next update, whatever the application made of it.
        shown.update = 0;
        drop(cover);
        self.request(id, action, data);
    }

    fn update(&self, update: TreeUpdate) {
        let mut cover = self.cover.borrow_mut();
        let Some(cover) = &mut *cover else {
            return;
        };
        // What moves in the page and loses the focus gets it back below.
        let quiet = self.page.quiet.replace(true);
        self.arrange(cover, &update);
        self.speak(cover, &update);
        self.type_for(cover, update.focus.0);
        self.focus(cover, update.focus.0);
        self.page.quiet.set(quiet);
    }

    /// Makes the elements those of `update`.
    fn arrange(&self, cover: &mut Cover, update: &TreeUpdate) {
        const NONE: usize = usize::MAX;
        let nodes = &update.nodes;
        cover.update += 1;
        let now = cover.update;
        let places: sagui_core::map::Map<u64, usize> =
            (0..).zip(nodes).map(|(i, (id, _))| (id.0, i)).collect();
        let mut parents = vec![NONE; nodes.len()];
        for (i, (_, node)) in nodes.iter().enumerate() {
            for child in node.children() {
                if let Some(&child) = places.get(&child.0) {
                    parents[child] = i;
                }
            }
        }

        // Whether the elements in one are to be put in order.
        let mut stirred = vec![false; nodes.len()];
        for (i, (id, node)) in nodes.iter().enumerate() {
            let kind = aria::kind(node);
            let size = node.position_in_set().and_then(|_| {
                let mut at = i;
                while at != NONE {
                    if let Some(size) = nodes[at].1.size_of_set() {
                        return Some(size);
                    }
                    at = parents[at];
                }
                None
            });
            let old = cover.nodes.get_mut(&id.0).filter(|old| old.kind == kind);
            if let Some(old) = old {
                // Zero after the value was changed in the page.
                let same = old.update != 0 && old.size == size && old.node == *node;
                old.update = now;
                if !same {
                    stirred[i] |= old.node.children() != node.children();
                    self.write(old, node, size);
                }
                continue;
            }
            let Some(mut shown) = self.show(id.0, kind) else {
                continue;
            };
            shown.update = now;
            self.write(&mut shown, node, size);
            stirred[i] = true;
            match parents[i] {
                NONE => {
                    let _ = cover.element.append_child(&shown.element);
                }
                parent => stirred[parent] = true,
            }
            if let Some(old) = cover.nodes.insert(id.0, shown) {
                old.element.remove();
            }
        }
        cover.nodes.retain(|_, shown| {
            let stays = shown.update == now;
            if !stays {
                shown.element.remove();
            }
            stays
        });

        let scale = web_sys::window().map_or(1.0, |window| window.device_pixel_ratio());
        let corner = |i: usize| {
            let bounds = nodes[i].1.bounds().unwrap_or_default();
            let css = |x: f64| (x / scale).round() as i32;
            [bounds.x0, bounds.y0, bounds.x1, bounds.y1].map(css)
        };
        for (i, (id, node)) in nodes.iter().enumerate() {
            let [x0, y0, x1, y1] = corner(i);
            let (px, py) = match parents[i] {
                NONE => (0, 0),
                parent => (corner(parent)[0], corner(parent)[1]),
            };
            if stirred[i]
                && let Some(shown) = cover.nodes.get(&id.0)
            {
                let mut next = if shown.control != shown.element {
                    shown.control.next_sibling()
                } else {
                    shown.element.first_child()
                };
                for child in node.children() {
                    let Some(child) = cover.nodes.get(&child.0) else {
                        continue;
                    };
                    let child: &web_sys::Node = &child.element;
                    if next.as_ref() == Some(child) {
                        next = child.next_sibling();
                    } else {
                        let _ = shown.element.insert_before(child, next.as_ref());
                    }
                }
            }
            let place = [x0 - px, y0 - py, x1 - x0, y1 - y0];
            if let Some(shown) = cover.nodes.get_mut(&id.0)
                && shown.place != place
            {
                shown.place = place;
                let style = shown.element.style();
                style.set_css_text(&format!("{PART}{}", css(place)));
            }
        }

        let canvas = &self.canvas;
        let place = [
            canvas.offset_left(),
            canvas.offset_top(),
            canvas.offset_width(),
            canvas.offset_height(),
        ];
        if cover.place != place {
            cover.place = place;
            let style = cover.element.style();
            style.set_css_text(&format!("{COVER}{}", css(place)));
        }
    }

    /// An element for a node, with nothing in it.
    fn show(&self, id: u64, kind: Kind) -> Option<Shown> {
        let element = self.create("div")?;
        let field = match kind {
            Kind::Plain => None,
            Kind::Lines => Some(self.create("textarea")?),
            _ => Some(self.create("input")?),
        };
        if let Some(field) = &field {
            let name = match kind {
                Kind::Password => "password",
                Kind::Range => "range",
                _ => "text",
            };
            if kind != Kind::Lines {
                field.set_attribute("type", name).ok()?;
            }
            // What is typed goes to another field.
            field.set_attribute("autocomplete", "off").ok()?;
            let style = field.style();
            style.set_css_text(&format!("{PART}width:100%;height:100%"));
            element.append_child(field).ok()?;
        }
        let control = field.unwrap_or_else(|| element.clone());
        control.set_id(&self.id(id));
        Some(Shown {
            node: Node::default(),
            kind,
            size: None,
            element,
            control,
            attributes: Attributes::new(),
            text: None,
            place: [i32::MIN; 4],
            said: String::new(),
            update: 0,
        })
    }

    /// Writes what `node` says of itself.
    fn write(&self, shown: &mut Shown, node: &Node, size: Option<usize>) {
        let attributes = aria::attributes(node, size, |id| self.id(id.0));
        patch(&shown.control, &shown.attributes, &attributes);
        shown.attributes = attributes;
        match (aria::text(node), &shown.text) {
            (Some(text), Some(old)) => {
                if old.data() != text {
                    old.set_data(text);
                }
            }
            (Some(text), None) => {
                let text = self.document.create_text_node(text);
                let first = shown.element.first_child();
                let _ = shown.element.insert_before(&text, first.as_ref());
                shown.text = Some(text);
            }
            (None, _) => {
                if let Some(old) = shown.text.take() {
                    old.remove();
                }
            }
        }
        // After the ends of a range, which bound it.
        if let Some(value) = aria::value(node)
            && dom::text(&shown.control, "value") != value
        {
            dom::set(&shown.control, "value", value);
        }
        shown.node = node.clone();
        shown.size = size;
    }

    /// Says what nodes that speak up have to say now.
    fn speak(&self, cover: &mut Cover, update: &TreeUpdate) {
        for (id, node) in &update.nodes {
            let Some((mut text, now)) = aria::live(node) else {
                continue;
            };
            if text.is_empty() {
                let children = node.children().iter();
                let texts = children.filter_map(|id| aria::text(&cover.nodes.get(&id.0)?.node));
                text = texts.collect::<Vec<_>>().join(", ");
            }
            let Some(shown) = cover.nodes.get_mut(&id.0) else {
                continue;
            };
            if shown.said == text {
                continue;
            }
            shown.said.clone_from(&text);
            // What was there before somebody read the page is no news.
            if text.is_empty() || cover.update == 1 {
                continue;
            }
            let voice = &cover.voices[usize::from(now)];
            // The same words again are a change too.
            if voice.text_content().as_ref() == Some(&text) {
                text.push('\u{a0}');
            }
            voice.set_text_content(Some(&text));
        }
    }

    /// Has the hidden fields speak for the focused node, if it is typed in.
    fn type_for(&self, cover: &mut Cover, focus: u64) {
        let fields = self.page.fields();
        let shown = cover.nodes.get(&focus).filter(|shown| shown.kind.is_text());
        let typing = shown.map_or_else(Attributes::new, |shown| {
            let mut all = shown.attributes.clone();
            all.retain(|(name, _)| *name != "tabindex");
            all
        });
        for field in &fields {
            patch(field, &cover.typing, &typing);
        }
        cover.typing = typing;

        let typed = shown.is_some()
            && fields
                .iter()
                .any(|field| !field.has_attribute("aria-hidden"));
        let typed = typed.then_some(focus);
        if typed == cover.typed {
            return;
        }
        if let Some(shown) = cover.typed.and_then(|id| cover.nodes.get(&id)) {
            let _ = shown.element.remove_attribute("aria-owns");
            let _ = shown.control.remove_attribute("aria-hidden");
        }
        cover.typed = typed;
        if let Some(shown) = typed.and_then(|id| cover.nodes.get(&id)) {
            let ids: Vec<_> = fields.iter().map(|field| field.id()).collect();
            let _ = shown.element.set_attribute("aria-owns", &ids.join(" "));
            let _ = shown.control.set_attribute("aria-hidden", "true");
        }
    }

    /// Moves the focus of the page to where that of the application is.
    fn focus(&self, cover: &Cover, focus: u64) {
        self.focus.set(focus);
        if !self.page.has_focus() {
            return;
        }
        let target = match cover.nodes.get(&focus) {
            // `text_agent` gives it to a hidden field.
            Some(shown)
                if shown.kind.is_text()
                    && !shown.node.is_read_only()
                    && !shown.node.is_disabled() =>
            {
                return;
            }
            // The window itself has no element that takes it.
            Some(shown) if shown.element.parent_element().as_ref() != Some(&cover.element) => {
                &shown.control
            }
            _ => &self.canvas,
        };
        if !dom::focused(target) {
            if target.tab_index() < 0 && !target.has_attribute("tabindex") {
                target.set_tab_index(-1);
            }
            dom::focus(target);
        }
    }
}

impl Adapter {
    /// Once the canvas is in the page.
    pub fn with_event_loop_proxy<T: From<Event> + Send>(
        _: &ActiveEventLoop,
        window: &Window,
        proxy: EventLoopProxy<T>,
    ) -> Self {
        let window_id = window.id();
        let canvas: &HtmlElement = window.canvas();
        // The canvas was made in it.
        let document = canvas.owner_document().unwrap();
        let random = (web_sys::js_sys::Math::random() * f64::from(u32::MAX)) as u32;
        let shared = Rc::new(Shared {
            document,
            page: window.page().clone(),
            canvas: canvas.clone(),
            prefix: format!("sagui{random:x}-"),
            cover: RefCell::default(),
            focus: Cell::new(0),
            tell: Box::new(move |window_event| {
                let event = Event {
                    window_id,
                    window_event,
                };
                let _ = proxy.send_event(event.into());
            }),
        });

        // Not for Tab, which would stop where nothing shows. Who comes to the canvas
        // with it is told of the button.
        let start = shared.create("button").unwrap_or_else(|| canvas.clone());
        start.set_id(&format!("{}start", shared.prefix));
        start.set_text_content(Some("Enable accessibility"));
        start.set_tab_index(-1);
        let style = start.style();
        style.set_css_text(&format!("{COVER}width:1px;height:1px"));
        if let Some(parent) = canvas.parent_node() {
            let _ = parent.insert_before(&start, Some(canvas));
        }
        let _ = canvas.set_attribute("aria-describedby", &start.id());

        let (this, button) = (shared.clone(), start.clone());
        let mut listeners = None;
        let start_pressed = Listener::new(&start, "click", false, move |_| {
            if listeners.is_none() {
                listeners = this.begin();
                let _ = this.canvas.remove_attribute("aria-describedby");
                button.remove();
            }
        });
        Self {
            shared,
            start,
            _start_pressed: start_pressed,
        }
    }

    pub fn process_event(&mut self, _: &Window, _: &crate::sys::event::WindowEvent) {}

    /// Nothing until somebody reads the page.
    pub fn update_if_active(&mut self, update: impl FnOnce() -> TreeUpdate) {
        let active = self.shared.cover.borrow().is_some();
        if active {
            self.shared.update(update());
        }
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        self.start.remove();
        if let Some(cover) = self.shared.cover.take() {
            cover.element.remove();
        }
    }
}
