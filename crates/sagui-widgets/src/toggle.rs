use crate::chrome::Restyle;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use std::cell::Cell;
use std::rc::Rc;

/// What a switch paints, for [`ToggleSwitch::style`].
///
/// Each call gets the style that the theme gives for the state and returns the
/// one to paint. Later releases may add fields, so write a style from the given
/// one, with `..s`:
/// `ToggleStyle { knob: Color::WHITE, ..s }`.
#[derive(Clone, Copy, Debug)]
pub struct ToggleStyle {
    pub track: Color,
    pub knob: Color,
}

/// Track and knob at `t` of the way from off to on.
type Custom = dyn Fn(&Theme, NodeFlags, f64, f64) -> ToggleStyle;

pub struct ToggleSwitch {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    on: Binding<bool>,
    /// `None` follows the theme.
    font_size: Option<ReactiveProp<f64>>,
    options: crate::form::InputOptions<bool>,
    style: Restyle<Custom>,
}

/// Creates a two-way reactive `ToggleSwitch` bound to `on`.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn toggle_switch(text: impl IntoTextSource, on: impl Bind<bool>) -> ToggleSwitch {
    ToggleSwitch {
        modifiers: Default::default(),
        text: text.into_text_source(),
        on: on.bind(),
        font_size: None,
        options: Default::default(),
        style: None,
    }
}

impl ToggleSwitch {
    crate::form::input_methods!(bool);

    /// Adjusts the colours. `f` receives the style of the theme, the state of
    /// the widget and whether the switch is on, and returns the style to paint.
    /// While the knob moves or the pointer comes over, it is called for both
    /// ends and the two are blended, so it never sees a state in between. A
    /// disabled switch keeps the disabled colours.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(ToggleStyle, &Theme, NodeFlags, bool) -> ToggleStyle + 'static,
    ) -> Self {
        self.style = Some(Rc::new(Box::new(
            move |theme: &Theme, state: NodeFlags, t, hover| {
                let look = |on, state: NodeFlags| {
                    let style = colors(theme, on, state);
                    if state.contains(NodeFlags::DISABLED) {
                        style
                    } else {
                        f(style, theme, state, on)
                    }
                };
                blend(look, state, t, hover)
            },
        )));
        self
    }

    #[inline(never)]
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive());
        self
    }
}

struct ToggleSwitchWidget {
    text_source: TextSource,
    text: String,
    on: Binding<bool>,
    cached_on: bool,
    font_size_prop: Option<ReactiveProp<f64>>,
    font_size: Option<f64>,
    scale: f64,
    layout_changed: bool,
    text_size: Size,
    knob: Transition,
    hover: Transition,
    /// Set while there is an error to show.
    invalid: Rc<Cell<bool>>,
    style: Restyle<Custom>,
}

impl ToggleSwitch {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for ToggleSwitch {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial = reactive::untracked(|| self.on.get());
            let mut options = self.options;
            let view = ToggleSwitchWidget {
                text_source: self.text,
                text: String::new(),
                on: self.on,
                cached_on: initial,
                font_size_prop: self.font_size,
                font_size: None,
                scale: 1.0,
                layout_changed: false,
                text_size: Size::ZERO,
                knob: Default::default(),
                hover: Default::default(),
                invalid: Default::default(),
                style: self.style,
            };
            options.invalid = Some(view.invalid.clone());
            options.insert(tree, view.on.clone(), view)
        };
        modifiers.apply(tree, id)
    }
}

impl ToggleSwitchWidget {
    fn text_font(&self, theme: &Theme) -> f64 {
        self.font_size
            .unwrap_or_else(|| f64::from(theme.typography.body.size))
    }
    fn flip(&mut self, cx: &mut Cx<'_>) {
        self.on.update(|v| *v = !*v);
        cx.request_paint();
    }
}

fn track_size(theme: &Theme) -> Size {
    Size::new(theme.toggle.width.into(), theme.toggle.height.into())
}

/// Track and knob.
fn colors(theme: &Theme, on: bool, state: NodeFlags) -> ToggleStyle {
    let c = theme.colors;
    let disabled = state.contains(NodeFlags::DISABLED);
    // A light knob on the grey track, in both modes.
    let light = if theme.dark { c.text } else { c.surface };
    let (track, knob) = match () {
        () if disabled && on => (c.field, c.surface),
        () if disabled => (c.disabled_fill, c.field),
        () if on => (c.accent, c.on_accent),
        () if state.contains(NodeFlags::HOVERED) => (c.muted, light),
        () => (c.control, light),
    };
    ToggleStyle { track, knob }
}

/// The colours at `t` of the way from off to on, the pointer `hover` of the way
/// over it. The track under the pointer is stronger while the switch is off.
fn blend(
    look: impl Fn(bool, NodeFlags) -> ToggleStyle,
    state: NodeFlags,
    t: f64,
    hover: f64,
) -> ToggleStyle {
    let idle = state - NodeFlags::HOVERED;
    let (rest, over) = (look(false, idle), look(false, idle | NodeFlags::HOVERED));
    let lit = look(true, state);
    let off = crate::chrome::mix(rest.track, over.track, hover);
    let knob = crate::chrome::mix(rest.knob, over.knob, hover);
    ToggleStyle {
        track: crate::chrome::mix(off, lit.track, t),
        knob: crate::chrome::mix(knob, lit.knob, t),
    }
}

impl Widget for ToggleSwitchWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn cursor(&self) -> Option<sagui_core::tree::CursorType> {
        Some(sagui_core::tree::CursorType::Pointer)
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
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
            let next = self.on.get();
            let state_changed = next != self.cached_on;
            self.cached_on = next;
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
        let track = track_size(&theme);
        self.scale = cx.dpi_scale();
        self.text_size = cx.measure_text(&self.text, self.text_font(&theme));
        constraints.constrain(Size::new(
            track.width + f64::from(theme.check.gap) + self.text_size.width,
            crate::chrome::labelled_height(
                &theme,
                self.text_size.height.max(track.height),
                &self.text,
            ),
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let size = track_size(&theme);
        let center = crate::chrome::mark_center(bounds, size.width, size.height, self.scale);
        let track = Rect::from_center_size(center, size);
        let radius = size.height * 0.5;
        let on = self.cached_on;
        let t = self.knob.toward(
            cx,
            u32::from(on),
            f64::from(u8::from(on)),
            theme.motion.slide,
        );
        let hover = self.hover.highlight(cx, state.contains(NodeFlags::HOVERED));
        let ToggleStyle { track: fill, knob } = match &self.style {
            Some(custom) => custom(&theme, state, t, hover),
            None => blend(|on, state| colors(&theme, on, state), state, t, hover),
        };
        cx.fill_rounded_rect(RoundedRect::from_rect(track, radius), fill);
        if self.invalid.get() && !state.contains(NodeFlags::DISABLED) {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(track, radius),
                theme.colors.danger,
                1.0,
            );
        }

        let inset = size.height / 6.0;
        let knob_d = size.height - inset * 2.0;
        let knob_x = track.x0 + radius + (size.width - size.height) * t;
        cx.fill_circle(Point::new(knob_x, center.y), knob_d * 0.5, knob);

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, track, radius as f32);
        }

        let color = if state.contains(NodeFlags::DISABLED) {
            theme.colors.disabled_text
        } else {
            theme.colors.text
        };
        crate::chrome::choice_text(
            cx,
            bounds,
            size.width + f64::from(theme.check.gap),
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
                self.flip(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.flip(cx);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Switch);
        node.set_label(self.text.clone());
        node.set_toggled(if self.cached_on {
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
            self.flip(cx);
        }
    }
}
