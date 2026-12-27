use crate::CheckState;
use crate::chrome::{Restyle, check_style, mix, paint_check};
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::RoundedRect;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use std::cell::Cell;
use std::rc::Rc;

/// What a check box or a radio button paints, for [`CheckBox::style`],
/// [`RadioButton::style`](crate::RadioButton::style) and
/// [`RadioGroup::style`](crate::radio::RadioGroup::style).
///
/// Each call gets the style that the theme gives for the state and returns the
/// one to paint. Later releases may add fields, so write a style from the given
/// one, with `..s`:
/// `CheckStyle { radius: 0.0, ..s }`.
#[derive(Clone, Copy, Debug)]
pub struct CheckStyle {
    /// Fill of the box or circle.
    pub background: Color,
    pub border: Option<Color>,
    /// The tick, the dash of a mixed box or the dot of a radio button.
    pub mark: Color,
    pub radius: f64,
}

/// The style with the pointer `hover` of the way over the box.
type Custom = dyn Fn(&sagui_core::style::Theme, NodeFlags, CheckState, f64) -> CheckStyle;

pub struct CheckBox {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    checked: Binding<bool>,
    indeterminate: Option<Binding<bool>>,
    /// `None` follows the theme.
    font_size: Option<ReactiveProp<f64>>,
    options: crate::form::InputOptions<bool>,
    style: Restyle<Custom>,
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
        style: None,
    }
}

impl CheckBox {
    crate::form::input_methods!(bool);

    /// Adjusts the look of the box. `f` receives the style of the theme, the
    /// state of the widget and whether the box is checked or mixed, and returns
    /// the style to paint. Under the pointer it is called for the hovered and
    /// the resting state and the two are blended. A disabled box keeps the
    /// disabled colours.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(CheckStyle, &sagui_core::style::Theme, NodeFlags, CheckState) -> CheckStyle + 'static,
    ) -> Self {
        self.style = Some(Rc::new(Box::new(move |theme: &_, state, check, hover| {
            let disabled = state.contains(NodeFlags::DISABLED);
            blended(
                |hover| check_style(theme, check, disabled, hover),
                |style, state| f(style, theme, state, check),
                state,
                hover,
            )
        })));
        self
    }

    #[inline(never)]
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive());
        self
    }

    /// Enables tri-state indeterminate mode (displays a horizontal dash while `indeterminate` is `true`).
    #[inline(never)]
    pub fn indeterminate(mut self, indeterminate: impl Bind<bool>) -> Self {
        self.indeterminate = Some(indeterminate.bind());
        self
    }
}

struct CheckBoxWidget {
    text_source: TextSource,
    text: String,
    checked: Binding<bool>,
    indeterminate: Option<Binding<bool>>,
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
    style: Restyle<Custom>,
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
                style: self.style,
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
        if let Some(mixed) = &self.indeterminate
            && mixed.get()
        {
            mixed.set(false);
            self.checked.set(true);
        } else {
            self.checked.update(|value| *value = !*value);
        }
    }
}
/// What `call` makes of the `plain` style of the theme, blended between resting
/// and hovered. A disabled box keeps the disabled colours.
pub(crate) fn blended(
    plain: impl Fn(f64) -> CheckStyle,
    call: impl Fn(CheckStyle, NodeFlags) -> CheckStyle,
    state: NodeFlags,
    hover: f64,
) -> CheckStyle {
    let call = |state, hover| {
        let mut style = call(plain(hover), state);
        style.radius = style.radius.max(0.0);
        style
    };
    if state.contains(NodeFlags::DISABLED) {
        let radius = call(state, 0.0).radius;
        return CheckStyle {
            radius,
            ..plain(0.0)
        };
    }
    let rest = call(state - NodeFlags::HOVERED, 0.0);
    if hover <= 0.0 {
        return rest;
    }
    let over = call(state | NodeFlags::HOVERED, 1.0);
    let border = (rest.border.is_some() || over.border.is_some()).then(|| {
        let none = Color::TRANSPARENT;
        mix(
            rest.border.unwrap_or(none),
            over.border.unwrap_or(none),
            hover,
        )
    });
    CheckStyle {
        background: mix(rest.background, over.background, hover),
        border,
        mark: mix(rest.mark, over.mark, hover),
        radius: rest.radius + (over.radius - rest.radius) * hover,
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
            let ind = self.indeterminate.as_ref().is_some_and(Binding::get);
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
            CheckState::Mixed
        } else if self.cached_checked {
            CheckState::Checked
        } else {
            CheckState::Unchecked
        };
        let disabled = state.contains(NodeFlags::DISABLED);
        let hover = self.hover.highlight(cx, state.contains(NodeFlags::HOVERED));
        let style = match &self.style {
            Some(custom) => custom(&theme, state, check, hover),
            None => check_style(&theme, check, disabled, hover),
        };
        paint_check(cx, center, check, style);
        let square = Rect::from_center_size(center, Size::new(box_size, box_size));
        if self.invalid.get() && !disabled {
            let outline = RoundedRect::from_rect(square, style.radius);
            cx.stroke_rounded_rect(outline, theme.colors.danger, 1.0);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, square, style.radius as f32);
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
