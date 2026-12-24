use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use std::cell::Cell;
use std::rc::Rc;

pub struct CheckBox {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    checked: Binding<bool>,
    indeterminate: Option<RwSignal<bool>>,
    /// `None` follows the theme.
    font_size: Option<ReactiveProp<f64>>,
    options: crate::form::InputOptions<bool>,
}

/// Creates a two-way reactive `CheckBox` bound to `checked`.
#[inline(never)]
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn checkbox(text: impl IntoTextSource, checked: impl Bind<bool>) -> CheckBox {
    CheckBox {
        modifiers: Default::default(),
        text: text.into_text_source(),
        checked: checked.bind(),
        indeterminate: None,
        font_size: None,
        options: Default::default(),
    }
}

impl CheckBox {
    crate::form::input_methods!(bool);

    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive());
        self
    }

    /// Enables tri-state indeterminate mode (displays a horizontal dash while `indeterminate` is `true`).
    pub fn indeterminate(mut self, indeterminate: RwSignal<bool>) -> Self {
        self.indeterminate = Some(indeterminate);
        self
    }
}

struct CheckBoxWidget {
    text_source: TextSource,
    text: String,
    checked: Binding<bool>,
    indeterminate: Option<RwSignal<bool>>,
    cached_checked: bool,
    cached_indeterminate: bool,
    font_size_prop: Option<ReactiveProp<f64>>,
    font_size: Option<f64>,
    layout_changed: bool,
    text_size: Size,
    scale: f64,
    hover: Transition,
    /// Set while there is an error to show.
    invalid: Rc<Cell<bool>>,
}

impl CheckBox {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for CheckBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let mut options = self.options;
            let view = CheckBoxWidget {
                text_source: self.text,
                text: String::new(),
                checked: self.checked,
                indeterminate: self.indeterminate,
                cached_checked: false,
                cached_indeterminate: false,
                font_size_prop: self.font_size,
                font_size: None,
                layout_changed: false,
                text_size: Size::ZERO,
                scale: 1.0,
                hover: Default::default(),
                invalid: Default::default(),
            };
            options.invalid = Some(view.invalid.clone());
            options.insert(tree, view.checked.clone(), view)
        };
        modifiers.apply(tree, id)
    }
}

impl CheckBoxWidget {
    fn text_font(&self, theme: &sagui_core::style::Theme) -> f64 {
        self.font_size
            .unwrap_or_else(|| f64::from(theme.typography.body.size))
    }

    fn toggle(&mut self) {
        if let Some(mixed) = self.indeterminate
            && mixed.get()
        {
            mixed.set(false);
            self.checked.set(true);
        } else {
            self.checked.update(|value| *value = !*value);
        }
    }
}
impl Widget for CheckBoxWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_text = self.text_source.eval();
            let text_changed = next_text != self.text;
            self.text = next_text;
            let font = self.font_size_prop.as_ref().map(ReactiveProp::eval);
            let font_changed = font != self.font_size;
            self.font_size = font;
            self.layout_changed = text_changed || font_changed;
            let next = self.checked.get();
            let ind = self.indeterminate.map(|s| s.get()).unwrap_or(false);
            let state_changed = next != self.cached_checked || ind != self.cached_indeterminate;
            self.cached_checked = next;
            self.cached_indeterminate = ind;
            self.layout_changed || state_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let box_size = f64::from(theme.check.size);
        self.scale = cx.dpi_scale();
        self.text_size = cx.measure_text(&self.text, self.text_font(&theme));
        let height =
            crate::chrome::labelled_height(&theme, self.text_size.height.max(box_size), &self.text);
        // Leaf-control contract: never report desired size beyond the offered
        // constraints; paint clips text overflow to the arranged bounds.
        constraints.constrain(Size::new(
            box_size + f64::from(theme.check.gap) + self.text_size.width,
            height,
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let box_size = f64::from(theme.check.size);
        let center = crate::chrome::mark_center(bounds, box_size, box_size, self.scale);
        let check = if self.cached_indeterminate {
            crate::CheckState::Mixed
        } else if self.cached_checked {
            crate::CheckState::Checked
        } else {
            crate::CheckState::Unchecked
        };
        let disabled = state.contains(NodeFlags::DISABLED);
        let hover = self.hover.highlight(cx, state.contains(NodeFlags::HOVERED));
        crate::chrome::check_box_lit(cx, center, check, disabled, hover);
        let square = Rect::from_center_size(center, Size::new(box_size, box_size));
        if self.invalid.get() && !disabled {
            let outline = crate::chrome::rounded(square, theme.check.radius);
            cx.stroke_rounded_rect(outline, theme.colors.danger, 1.0);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, square, theme.check.radius);
        }
        let color = if disabled {
            theme.colors.disabled_text
        } else {
            theme.colors.text
        };
        crate::chrome::choice_text(
            cx,
            bounds,
            box_size + f64::from(theme.check.gap),
            &self.text,
            self.text_size,
            self.text_font(&theme),
            color,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.toggle();
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.toggle();
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::CheckBox);
        node.set_label(self.text.clone());
        node.set_toggled(if self.cached_indeterminate {
            sagui_core::accesskit::Toggled::Mixed
        } else if self.cached_checked {
            sagui_core::accesskit::Toggled::True
        } else {
            sagui_core::accesskit::Toggled::False
        });
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        state: NodeFlags,
    ) {
        if !state.contains(NodeFlags::DISABLED)
            && req.action == sagui_core::accesskit::Action::Click
        {
            self.toggle();
            cx.request_paint();
        }
    }
}
