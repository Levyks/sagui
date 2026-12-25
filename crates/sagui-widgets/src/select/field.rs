//! The closed control of a select: the field, its text or chips, and the keys
//! that open the dropdown. Not generic over the items.

use super::{chips::Strip, search::Editor};
use crate::label::TextSource;
use crate::rich_text::{TextTrimming, trim_line};
use rustc_hash::FxHashSet;
use sagui_core::tree::TextInputState;
use sagui_core::{
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    reactive::{self, RwSignal},
    render::PaintCx,
    tree::{
        CloseReason, Cx, NodeFlags, PopupHandle, ReactiveInvalidation, TreeLayoutCx, UiTree, View,
        Widget,
    },
};
use std::{cell::Cell, rc::Rc, time::Duration};

/// The text of one chosen item.
#[derive(PartialEq, Clone)]
pub(crate) struct Chosen {
    pub text: String,
    /// False while the item is not known, and `text` stands in for it.
    pub known: bool,
}

/// What the field and its dropdown pane tell each other.
#[derive(Clone)]
pub(crate) struct Link {
    /// The search text.
    pub query: RwSignal<String>,
    /// Set while there is search text.
    pub editing: Rc<Cell<bool>>,
    /// Typed without search: a counter and the character.
    pub typed: RwSignal<(u32, char)>,
}

/// The values of a select, as the field sees them.
pub(crate) trait Model {
    /// Picks up changes. Tracked. `closed` when no dropdown is taking them.
    /// Returns whether what the field shows changed.
    fn sync(&mut self, closed: bool) -> bool;
    fn chosen(&self) -> &[Chosen];
    fn remove(&mut self, index: usize);
    fn clear(&mut self);
    fn set_query(&mut self, text: &str);
    /// The dropdown closed, and its search with it.
    fn end_search(&mut self);
    fn busy(&self) -> bool;
    /// Builds the dropdown pane.
    fn pane(&self, link: Link, searching: bool) -> Box<dyn FnOnce(&mut UiTree) -> NodeId>;
    /// The application's view of the chosen item, mounted when it is needed.
    fn view(&mut self, _cx: &mut TreeLayoutCx<'_>) -> Option<NodeId> {
        None
    }
}

struct Pane(Box<dyn FnOnce(&mut UiTree) -> NodeId>);

impl View for Pane {
    fn build(self, tree: &mut UiTree) -> NodeId {
        (self.0)(tree)
    }
}

/// Shared with the popup's close handler.
pub(crate) struct Open {
    open: Cell<bool>,
    /// The press being handled closed the dropdown.
    dismissed: Cell<bool>,
    changed: RwSignal<u32>,
}

impl Open {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            open: Cell::new(false),
            dismissed: Cell::new(false),
            changed: reactive::signal(0),
        })
    }
}

/// Where the parts of the field are.
#[derive(Default, Clone, Copy)]
struct Parts {
    /// Text, chips, editor or view.
    content: Rect,
    editor: Rect,
    chevron: Rect,
    clear: Rect,
    spinner: Rect,
}

const TEXTS: [Message; 2] = [Message::ClearText, Message::Remove];

pub(crate) struct SelectField {
    pub model: Box<dyn Model>,
    pub link: Link,
    pub open: Rc<Open>,
    pub editor: Option<Box<dyn Editor>>,
    pub chips: Option<Box<dyn Strip>>,
    pub clearable: bool,
    /// What `placeholder` shows, evaluated again when a signal it read changes.
    pub placeholder_source: TextSource,
    pub placeholder: String,
    pub placeholder_key: Option<Message>,
    pub style: crate::textbox::InputRestyle,
    /// Set by the form field around it while it shows an error.
    pub invalid: Rc<Cell<bool>>,
    handle: Option<PopupHandle>,
    /// The search text the model was last given.
    query: String,
    /// The chip Backspace is about to remove.
    highlighted: Option<usize>,
    /// Shortened label or placeholder.
    shown: String,
    text_height: f64,
    /// Space between the field and its dropdown.
    gap: f64,
    parts: Parts,
    view: Option<NodeId>,
    busy: bool,
    phase: f64,
    measured: f64,
    texts: [String; 2],
}

impl SelectField {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        tree: &UiTree,
        model: Box<dyn Model>,
        link: Link,
        open: Rc<Open>,
        editor: Option<Box<dyn Editor>>,
        chips: Option<Box<dyn Strip>>,
        clearable: bool,
        placeholder_source: TextSource,
    ) -> Self {
        Self {
            model,
            link,
            open,
            editor,
            chips,
            clearable,
            placeholder_source,
            placeholder: String::new(),
            placeholder_key: None,
            style: None,
            invalid: Rc::default(),
            handle: None,
            query: String::new(),
            highlighted: None,
            shown: String::new(),
            text_height: 0.,
            gap: 0.,
            parts: Parts::default(),
            view: None,
            busy: false,
            phase: 0.,
            measured: 0.,
            texts: TEXTS.map(|m| match tree.language_tag() {
                Some(_) => tree.localization().message(m).to_owned(),
                None => String::new(),
            }),
        }
    }

    fn is_open(&self) -> bool {
        self.open.open.get()
    }

    fn searching(&self) -> bool {
        self.editor.is_some() && self.is_open()
    }

    fn can_clear(&self) -> bool {
        self.clearable && !self.model.chosen().is_empty()
    }

    fn show(&mut self, cx: &mut Cx<'_>) {
        if self.is_open() {
            return;
        }
        self.highlighted = None;
        let pane = self.model.pane(self.link.clone(), self.editor.is_some());
        let open = self.open.clone();
        let gap = self.gap;
        open.open.set(true);
        let popup = cx.popup(Pane(pane)).gap(gap).match_width();
        // One that is typed in stays with its text, over the keyboard.
        let popup = if self.editor.is_none() {
            popup.sheet_on_phone()
        } else {
            popup
        };
        self.handle = Some(
            popup
                .on_close(move |reason| {
                    open.open.set(false);
                    open.dismissed.set(reason == CloseReason::OutsidePress);
                    if open.changed.is_alive() {
                        open.changed.update(|n| *n += 1);
                    }
                })
                .open(),
        );
        cx.request_layout();
    }

    fn hide(&mut self, cx: &mut Cx<'_>) {
        if let Some(handle) = self.handle.take().filter(|_| self.is_open()) {
            cx.close_popup_of(handle);
        }
    }

    /// Hands a new search text to the model. Returns whether there is one.
    fn apply_query(&mut self) -> bool {
        let text = reactive::untracked(|| self.link.query.get());
        if text == self.query {
            return false;
        }
        self.link.editing.set(!text.is_empty());
        self.model.set_query(&text);
        self.query = text;
        true
    }

    /// Gives an event to the text editor, and opens for what it typed.
    fn edit(&mut self, cx: &mut Cx<'_>, event: &Event, state: NodeFlags) -> Propagation {
        let Some(editor) = &mut self.editor else {
            return Propagation::Continue;
        };
        let taken = editor.event(cx, event, self.parts.editor, state);
        if self.apply_query() {
            self.highlighted = None;
            self.show(cx);
            cx.request_layout();
        }
        taken
    }

    /// Backspace on chips: highlight the last one, then remove it.
    fn backspace(&mut self, cx: &mut Cx<'_>) -> bool {
        let len = self.model.chosen().len();
        if self.chips.is_none() || len == 0 || !self.query.is_empty() {
            return false;
        }
        match self.highlighted.take() {
            Some(chip) if chip < len => self.model.remove(chip),
            _ => self.highlighted = Some(len - 1),
        }
        cx.request_layout();
        true
    }

    fn key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> bool {
        let alt = modifiers.contains(Modifiers::ALT);
        if key == Key::Backspace && self.backspace(cx) {
            return true;
        }
        self.highlighted = None;
        if self.is_open() {
            if key == Key::F(4) || key == Key::Up && alt {
                self.hide(cx);
                return true;
            }
            return false;
        }
        match key {
            Key::Enter | Key::Space | Key::Up | Key::Down | Key::F(4)
                if key != Key::F(4) || !alt =>
            {
                self.show(cx);
                true
            }
            Key::Delete if self.can_clear() => {
                self.model.clear();
                cx.request_layout();
                true
            }
            _ => false,
        }
    }

    fn press(&mut self, cx: &mut Cx<'_>, event: &Event, pos: Point, state: NodeFlags) {
        // This press may have just closed the dropdown by landing outside it.
        let dismissed = self.open.dismissed.replace(false);
        if self.can_clear() && self.parts.clear.contains(pos) {
            self.model.clear();
            self.link.query.set(String::new());
            cx.request_layout();
            return;
        }
        if let Some(chips) = &self.chips {
            let at = pos - self.parts.content.origin().to_vec2();
            if let Some(chip) = chips.remove_at(at) {
                self.model.remove(chip);
                if dismissed {
                    self.show(cx);
                }
                cx.request_layout();
                return;
            }
        }
        if self.editor.is_some() && self.parts.chevron.x0 > pos.x {
            // The text stays put and the caret follows the pointer.
            self.show(cx);
            self.edit(cx, event, state);
        } else if !dismissed {
            self.show(cx);
        }
    }

    fn paint_spinner(&self, cx: &mut PaintCx<'_>) {
        let theme = *cx.theme();
        let (center, size) = (self.parts.spinner.center(), self.parts.spinner.width());
        let dots = 8;
        for i in 0..dots {
            let share = f64::from(i) / f64::from(dots);
            let angle = self.phase - share * std::f64::consts::TAU;
            let at = Point::new(
                center.x + angle.cos() * size * 0.36,
                center.y + angle.sin() * size * 0.36,
            );
            let alpha = ((1. - share * 0.82) * 255.) as u8;
            cx.fill_circle(at, size * 0.09, theme.colors.accent.with_alpha(alpha));
        }
    }
}

impl Widget for SelectField {
    fn wants_focus_on_press(&self) -> bool {
        true
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn localization_changed(&mut self, localization: &Localization) {
        for (text, message) in self.texts.iter_mut().zip(TEXTS) {
            *text = localization.message(message).to_owned();
        }
        if let Some(key) = self.placeholder_key {
            localization.message(key).clone_into(&mut self.placeholder);
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (edited, mut deps) = match &mut self.editor {
            Some(editor) => editor.update_reactive(),
            None => (false, FxHashSet::default()),
        };
        let (changed, more) = reactive::track_reads(|| {
            let hinted = self.placeholder_key.is_none() && {
                let next = self.placeholder_source.eval();
                let changed = next != self.placeholder;
                self.placeholder = next;
                changed
            };
            let _ = self.open.changed.get();
            let _ = self.link.query.get();
            self.open.dismissed.set(false);
            let closed = !self.is_open();
            hinted | self.model.sync(closed) | (self.busy != self.model.busy())
        });
        deps.extend(more);
        self.busy = self.model.busy();
        if !self.is_open() && self.handle.take().is_some() {
            // The search ends with the dropdown.
            self.link.query.set(String::new());
            self.link.typed.set((0, ' '));
            self.link.editing.set(false);
            self.query.clear();
            self.model.end_search();
            self.highlighted = None;
        }
        let queried = self.apply_query();
        (edited | changed | queried, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let mut height = f64::from(theme.input.height);
        let natural = f64::from(theme.typography.body.size) * 15.;
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            natural
        };
        if self.chips.is_some() {
            let parts = self.split(&theme, Rect::new(0., 0., width, height));
            let editor = if self.searching() { height * 2. } else { 0. };
            if let Some(chips) = &mut self.chips {
                let used = chips.layout(cx, self.model.chosen(), parts.content.width(), editor);
                height = height.max(used + 2. * f64::from(theme.metrics.gap_label));
            }
        }
        self.measured = height;
        constraints.constrain(Size::new(natural, height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let mut parts = self.split(&theme, bounds);
        let size = f64::from(theme.typography.body.size);
        self.text_height = cx.measure_text("Ag", size).height;
        self.gap = f64::from(theme.metrics.gap_label) * 0.5;
        let searching = self.searching();
        parts.editor = parts.content;
        let mut ids = Vec::new();
        if let Some(chips) = &mut self.chips {
            let gap = f64::from(theme.metrics.gap_label);
            let editor = if searching {
                f64::from(theme.input.height) * 2.
            } else {
                0.
            };
            let used = chips.layout(cx, self.model.chosen(), parts.content.width(), editor);
            let top = bounds.y0 + (bounds.height() - used) * 0.5;
            parts.content = Rect::new(parts.content.x0, top, parts.content.x1, top + used);
            parts.editor = if self.model.chosen().is_empty() {
                parts.content
            } else {
                chips.editor() + parts.content.origin().to_vec2()
            };
            // Chips of another height than measured: the field must grow.
            if (used + 2. * gap).max(f64::from(theme.input.height)) > self.measured + 0.5 {
                cx.request_second_pass();
            }
        }
        if let Some(editor) = &mut self.editor {
            editor.layout(cx, parts.editor);
        }
        self.view = if searching || self.chips.is_some() {
            None
        } else {
            self.model.view(cx)
        };
        if let Some(view) = self.view {
            let size = cx.measure_child(view, BoxConstraints::loose(parts.content.size()));
            let y = parts.content.center().y - size.height * 0.5;
            cx.arrange_child(
                view,
                Rect::new(parts.content.x0, y, parts.content.x1, y + size.height),
            );
            ids.push(view);
        }
        cx.realize(ids);
        let text = match self.model.chosen().first() {
            Some(chosen) => &chosen.text,
            None => &self.placeholder,
        };
        let measure = |s: &str| cx.measure_text(s, size).width;
        self.shown = trim_line(
            text,
            parts.content.width(),
            TextTrimming::CharacterEllipsis,
            &measure,
        );
        self.parts = parts;
        cx.request_paint();
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        let typing = match &mut self.editor {
            Some(editor) => editor.tick(now),
            None => (false, false),
        };
        if !self.busy {
            return typing;
        }
        self.phase = (now.as_secs_f64() / 1.1).fract() * std::f64::consts::TAU;
        (true, true)
    }

    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        let editor = self.editor.as_ref().filter(|_| self.is_open());
        sagui_core::tree::TouchInfo::selection(
            editor.and_then(|editor| editor.selection_ends(self.parts.editor)),
        )
    }

    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        self.editor.as_ref()?.input_state()
    }

    fn ime_cursor_area(&self, _: Rect) -> Option<Rect> {
        self.editor
            .as_ref()
            .map(|editor| editor.caret(self.parts.editor))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let invalid = self.invalid.get();
        crate::chrome::field_with(cx, bounds, state, invalid, false, &self.style, |_, _| {});
        let theme = *cx.theme();
        let colors = theme.colors;
        let size = f64::from(theme.typography.body.size);
        let disabled = state.contains(NodeFlags::DISABLED);
        let chosen = self.model.chosen();
        let parts = self.parts;
        let searching = self.searching();
        let at = Point::new(
            parts.content.x0,
            parts.content.center().y - self.text_height * 0.5,
        );
        if let Some(chips) = &self.chips {
            chips.paint(
                cx,
                parts.content.origin(),
                chosen,
                self.highlighted,
                disabled,
            );
        }
        if searching {
            let placeholder = if self.chips.is_some() && !chosen.is_empty() {
                ""
            } else {
                &self.shown
            };
            if let Some(editor) = &self.editor {
                editor.paint(cx, parts.editor, state, placeholder);
            }
        } else if self.view.is_none() && (self.chips.is_none() || chosen.is_empty()) {
            let ink = match chosen.first() {
                _ if disabled => colors.disabled_text,
                Some(chosen) if chosen.known => colors.text,
                _ => colors.muted,
            };
            cx.draw_text(self.shown.clone(), at, size, ink);
        }
        if self.can_clear() && !disabled {
            crate::icons::draw_close_x(
                cx,
                parts.clear.center(),
                parts.clear.width() * 0.25,
                colors.muted,
            );
        }
        if self.busy {
            self.paint_spinner(cx);
        }
        let ink = if disabled {
            colors.disabled_text
        } else {
            colors.muted
        };
        crate::icons::draw_chevron_down(cx, parts.chevron.center(), ink);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        let focused = state.contains(NodeFlags::FOCUSED);
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.press(cx, event, pos, state);
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown { key, modifiers } if focused => {
                if self.key(cx, key, modifiers) {
                    cx.request_paint();
                    Propagation::Stop
                } else {
                    self.edit(cx, event, state)
                }
            }
            Event::TextInput(ref text) if focused => {
                // A space that opened the dropdown is not part of a search.
                if self.query.is_empty() && text.trim().is_empty() {
                    return Propagation::Continue;
                }
                if self.editor.is_some() {
                    // The text first: opening then knows there is a search.
                    let taken = self.edit(cx, event, state);
                    self.show(cx);
                    return taken;
                }
                let Some(typed) = text.chars().next() else {
                    return Propagation::Continue;
                };
                let count = reactive::untracked(|| self.link.typed.get().0);
                self.link.typed.set((count.wrapping_add(1).max(1), typed));
                self.show(cx);
                Propagation::Stop
            }
            Event::Ime(_) if focused && self.editor.is_some() => self.edit(cx, event, state),
            Event::ReplaceText { ref text, .. } if focused && self.editor.is_some() => {
                let typed = !text.is_empty();
                let taken = self.edit(cx, event, state);
                if typed {
                    self.show(cx);
                }
                taken
            }
            Event::FocusLost => {
                self.highlighted = None;
                self.edit(cx, event, state);
                self.hide(cx);
                cx.request_paint();
                Propagation::Continue
            }
            Event::PointerMove { .. } => {
                self.open.dismissed.set(false);
                if self.searching() {
                    self.edit(cx, event, state)
                } else {
                    Propagation::Continue
                }
            }
            // Closed, it shows what is chosen and not a text.
            Event::LongPress { .. } if !self.searching() => Propagation::Continue,
            _ => self.edit(cx, event, state),
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, HasPopup, Node, Role};
        let mut node = Node::new(Role::ComboBox);
        node.set_has_popup(HasPopup::Listbox);
        let chosen = self.model.chosen();
        if !chosen.is_empty() {
            let names: Vec<&str> = chosen.iter().map(|c| c.text.as_str()).collect();
            node.set_value(names.join(", "));
        }
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        if self.busy {
            node.set_busy();
        }
        node.add_action(Action::Click);
        node.add_action(Action::Expand);
        node.add_action(Action::Collapse);
        if self.editor.is_some() {
            node.add_action(Action::SetValue);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _: NodeFlags,
    ) {
        use sagui_core::accesskit::{Action, ActionData};
        match req.action {
            Action::Click | Action::Expand => self.show(cx),
            Action::Collapse => self.hide(cx),
            Action::SetValue if self.editor.is_some() => {
                if let Some(ActionData::Value(text)) = &req.data {
                    self.link.query.set(text.to_string());
                    self.show(cx);
                }
            }
            _ => {}
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        use sagui_core::tree::SemanticChild;
        let mut nodes = Vec::new();
        let button = |key: String, name: String, bounds: Rect| {
            let mut node = Node::new(Role::Button);
            node.set_label(name);
            node.add_action(Action::Click);
            SemanticChild::new(key, bounds, node)
        };
        if let Some(chips) = &self.chips {
            let origin = self.parts.content.origin().to_vec2();
            for (i, (rect, chosen)) in chips.buttons().iter().zip(self.model.chosen()).enumerate() {
                let name = self.texts[1].replace("{}", &chosen.text);
                let mut child = button(format!("chip:{i}"), name, *rect + origin);
                child.node.set_description(chosen.text.clone());
                nodes.push(child);
            }
        }
        if self.can_clear() {
            nodes.push(button(
                "clear".into(),
                self.texts[0].clone(),
                self.parts.clear,
            ));
        }
        nodes
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        if action != sagui_core::accesskit::Action::Click {
            return;
        }
        if key == "clear" {
            self.model.clear();
        } else if let Some(chip) = key.strip_prefix("chip:").and_then(|i| i.parse().ok()) {
            self.model.remove(chip);
        }
        cx.request_layout();
    }
}

impl SelectField {
    /// Places the chevron, the clear button and the spinner from the right.
    fn split(&self, theme: &sagui_core::style::Theme, bounds: Rect) -> Parts {
        let pad = f64::from(theme.input.padding_x);
        let icon = f64::from(theme.metrics.icon_size);
        let gap = f64::from(theme.metrics.gap_label);
        // One row of the field, where the buttons sit when chips wrap.
        let first = bounds
            .y0
            .midpoint(bounds.y0 + bounds.height().min(f64::from(theme.input.height)));
        let mut right = bounds.x1 - pad;
        let mut slot = |wanted: bool| {
            if !wanted {
                return Rect::ZERO;
            }
            let rect = Rect::new(right - icon, first - icon * 0.5, right, first + icon * 0.5);
            right -= icon + gap;
            rect
        };
        let chevron = slot(true);
        let clear = slot(self.can_clear());
        let spinner = slot(self.busy);
        let start = bounds.x0 + pad;
        let content = Rect::new(start, bounds.y0, right.max(start), bounds.y1);
        Parts {
            content,
            editor: content,
            chevron,
            clear,
            spinner,
        }
    }
}
