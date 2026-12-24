use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::Localization;
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};

pub(crate) fn finite_range(min: f64, max: f64) -> (f64, f64) {
    let min = if min.is_finite() { min } else { 0.0 };
    let max = if max.is_finite() { max.max(min) } else { min };
    (min, max)
}

pub(crate) fn effective_value(value: f64, (min, max): (f64, f64)) -> f64 {
    if value.is_nan() {
        min
    } else {
        value.clamp(min, max)
    }
}

/// The developer warning for a value that the field cannot show as it is.
#[cfg(any(debug_assertions, test))]
fn range_warning(value: f64, range: (f64, f64)) -> Option<String> {
    let (min, max) = range;
    (!(min..=max).contains(&value)).then(|| {
        format!(
            "sagui: number input value {value} is outside its range {min}..={max}; \
             the field shows it clamped. Set the limits with .range(..)."
        )
    })
}

pub struct NumericUpDown {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<f64>,
    value: Binding<f64>,
    min: ReactiveProp<f64>,
    max: ReactiveProp<f64>,
    step: ReactiveProp<f64>,
    decimals: ReactiveProp<usize>,
    width: ReactiveProp<f64>,
}

/// Numeric input with plus/minus buttons, typing, Up/Down/PageUp/PageDown and mouse wheel.
///
/// **The range is 0 to 100 unless [`range`](NumericUpDown::range) says otherwise.** A bound
/// value outside it, such as a year or a port number, is shown clamped, while the binding
/// keeps the original value until the user steps or types. Set a range for any number that
/// is not a percentage.
///
/// A typed number is applied while typing if it is within the range. Enter or leaving the
/// field clamps it to the range and formats it; text that is not a number is discarded.
pub fn numeric_up_down(value: impl Bind<f64>) -> NumericUpDown {
    NumericUpDown {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        value: value.bind(),
        min: ReactiveProp::Static(0.0),
        max: ReactiveProp::Static(100.0),
        step: ReactiveProp::Static(1.0),
        decimals: ReactiveProp::Static(0),
        width: ReactiveProp::Static(130.0),
    }
}

impl NumericUpDown {
    crate::form::input_methods!(f64);
    /// Smallest and largest value the field accepts. The default is 0 to 100. A maximum
    /// below the minimum counts as the minimum.
    pub fn range(mut self, min: impl IntoReactive<f64>, max: impl IntoReactive<f64>) -> Self {
        self.min = min.into_reactive();
        self.max = max.into_reactive();
        self
    }

    pub fn step(mut self, step: impl IntoReactive<f64>) -> Self {
        self.step = step.into_reactive().map(|step| step.max(1e-6));
        self
    }

    pub fn decimals(mut self, decimals: impl IntoReactive<usize>) -> Self {
        self.decimals = decimals.into_reactive().map(|decimals| decimals.min(6));
        self
    }

    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|width| width.max(64.0));
        self.hug_width()
    }
}

struct NumericUpDownWidget {
    locale: Localization,
    editor: SingleLineEditor,
    /// The text was typed and may differ from the formatted value.
    typed: bool,
    source: NumericUpDown,
    cached: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    width: f64,
    layout_changed: bool,
    hover_btn: Option<bool>,
}

impl NumericUpDown {
    common_modifiers!();
    common_height!();
    common_size!();
}
impl View for NumericUpDown {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        #[cfg(debug_assertions)]
        reactive::untracked(|| {
            let range = finite_range(self.min.eval(), self.max.eval());
            if let Some(warning) = range_warning(self.value.get(), range) {
                eprintln!("{warning}");
            }
        });
        let id = {
            let mut editor = SingleLineEditor::new(
                RwSignal::new(String::new()),
                13.5,
                Insets::new(10.0, 0.0, 10.0, 0.0),
            );
            editor.accept = Some(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ','));
            editor.right_reserve = NumericUpDownWidget::BTN_W + 4.0;
            std::mem::take(&mut self.options).insert(
                tree,
                self.value.clone(),
                NumericUpDownWidget {
                    editor,
                    typed: false,
                    locale: tree.localization().clone(),
                    source: self,
                    cached: 0.0,
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    decimals: 0,
                    width: 130.0,
                    layout_changed: false,
                    hover_btn: None,
                },
            )
        };
        modifiers.apply(tree, id)
    }
}

impl NumericUpDownWidget {
    const BTN_W: f64 = 24.0;

    fn rounded(&self, value: f64) -> f64 {
        let scale = 10f64.powi(self.decimals as i32);
        (value * scale).round() / scale
    }

    /// Sets the value and shows it formatted.
    fn set_value(&mut self, cx: &mut Cx<'_>, value: f64) {
        self.cached = value.clamp(self.min, self.max);
        self.source.value.set(self.cached);
        self.show_value();
        let font_size = self.editor.font_size;
        self.editor.measure(|s| cx.measure_text(s, font_size));
        cx.request_layout();
    }

    fn bump(&mut self, cx: &mut Cx<'_>, delta: f64) {
        let next = (self.cached + delta).clamp(self.min, self.max);
        self.set_value(cx, self.rounded(next));
    }

    fn show_value(&mut self) {
        self.typed = false;
        let text = self.formatted();
        if text != self.editor.cached_text() {
            self.editor.buf.load(text);
            let end = self.editor.buf.char_len();
            self.editor.buf.select(end, end);
        }
    }

    /// Reads the typed text, in the format of the locale or with a plain decimal point.
    fn parse(&self) -> Option<f64> {
        let text = self.editor.cached_text();
        let separator = self.locale.formats().decimal_separator;
        let grouping = if separator == ',' { '.' } else { ',' };
        let plain = if text.contains(separator) || separator == '.' {
            text.replace(grouping, "").replace(separator, ".")
        } else {
            text.to_owned()
        };
        plain.parse().ok().filter(|v: &f64| v.is_finite())
    }

    /// Applies a number while it is being typed, leaving the text alone.
    fn apply_typed(&mut self) {
        self.typed = true;
        if let Some(value) = self.parse()
            && (self.min..=self.max).contains(&value)
        {
            self.cached = self.rounded(value).clamp(self.min, self.max);
            self.source.value.set(self.cached);
        }
    }

    fn commit(&mut self, cx: &mut Cx<'_>) {
        if self.typed {
            let value = self.parse().unwrap_or(self.cached);
            self.set_value(cx, self.rounded(value));
        }
    }

    fn formatted(&self) -> String {
        self.locale
            .formats()
            .format_decimal(self.cached, self.decimals)
    }

    fn hit_stepper(&self, bounds: Rect, pos: Point) -> Option<bool> {
        if pos.x >= bounds.x1 - Self::BTN_W
            && pos.x <= bounds.x1
            && pos.y >= bounds.y0
            && pos.y <= bounds.y1
        {
            let mid_y = (bounds.y0 + bounds.y1) * 0.5;
            Some(pos.y < mid_y)
        } else {
            None
        }
    }
}

impl Widget for NumericUpDownWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
        self.show_value();
    }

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

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (text_changed, text_deps) = self.editor.update_reactive();
        if text_changed {
            // Edited from the context menu.
            self.apply_typed();
        }
        let (changed, mut deps) = reactive::track_reads(|| {
            let source = &self.source;
            let range = finite_range(source.min.eval(), source.max.eval());
            let range_changed = range != (self.min, self.max);
            (self.min, self.max) = range;
            let value = effective_value(source.value.get(), range);
            let value_changed = value != self.cached;
            self.cached = value;
            self.layout_changed = source.width.update(&mut self.width);
            let format_changed = source.decimals.update(&mut self.decimals);
            let step_changed = source.step.update(&mut self.step);
            if value_changed || format_changed {
                self.show_value();
            }
            self.layout_changed |= text_changed || value_changed || format_changed;
            self.layout_changed || range_changed || step_changed
        });
        deps.extend(text_deps);
        (changed, deps)
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(if self.hover_btn.is_some() {
            CursorType::Default
        } else {
            CursorType::Text
        })
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.editor.arrange(bounds);
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        self.editor.tick(now)
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        Some(self.editor.caret_rect(bounds))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let font_size = self.editor.font_size;
        self.editor.measure(|s| cx.measure_text(s, font_size));
        Size::new(
            self.width.min(constraints.max.width),
            (self.editor.line_height + 8.).max(f64::from(cx.theme().input.height)),
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        let border =
            if state.contains(NodeFlags::FOCUS_VISIBLE) || state.contains(NodeFlags::FOCUSED) {
                theme.colors.accent
            } else {
                theme.colors.field
            };
        cx.stroke_rounded_rect(rr, border, 1.0);

        self.editor.paint_text(cx, bounds, state, "");

        // Stepper divider and up/down buttons
        let div_x = bounds.x1 - Self::BTN_W;
        let mid_y = (bounds.y0 + bounds.y1) * 0.5;
        let up_rect = Rect::new(div_x, bounds.y0 + 1.0, bounds.x1 - 1.0, mid_y);
        let dn_rect = Rect::new(div_x, mid_y, bounds.x1 - 1.0, bounds.y1 - 1.0);

        if self.hover_btn == Some(true) {
            cx.fill_rect(up_rect, theme.colors.hover);
        } else if self.hover_btn == Some(false) {
            cx.fill_rect(dn_rect, theme.colors.hover);
        }

        cx.fill_rect(
            Rect::new(div_x, bounds.y0 + 1.0, div_x + 1.0, bounds.y1 - 1.0),
            theme.colors.hairline,
        );
        cx.fill_rect(
            Rect::new(div_x, mid_y, bounds.x1 - 1.0, mid_y + 1.0),
            theme.colors.hairline,
        );

        let ink = if state.contains(NodeFlags::DISABLED) {
            theme.colors.muted
        } else {
            theme.colors.text
        };
        for (rect, plus) in [(up_rect, true), (dn_rect, false)] {
            let c = rect.center();
            let x = 4_f64.min((rect.width() * 0.5 - 1.).max(0.));
            let y = 4_f64.min((rect.height() * 0.5 - 1.).max(0.));
            cx.draw_line(Point::new(c.x - x, c.y), Point::new(c.x + x, c.y), ink, 1.5);
            if plus {
                cx.draw_line(Point::new(c.x, c.y - y), Point::new(c.x, c.y + y), ink, 1.5);
            }
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerLeave => {
                if self.hover_btn.take().is_some() {
                    cx.request_paint();
                }
            }
            Event::PointerMove { pos, .. } if !self.editor.buf.is_dragging() => {
                let next = self.hit_stepper(bounds, pos);
                if next != self.hover_btn {
                    self.hover_btn = next;
                    cx.request_paint();
                }
                return Propagation::Continue;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(is_up) = self.hit_stepper(bounds, pos) {
                    self.editor.fresh_focus = false;
                    self.bump(cx, if is_up { self.step } else { -self.step });
                    return Propagation::Stop;
                }
            }
            Event::PointerWheel { delta_y, .. } => {
                if delta_y.abs() > 0.01 {
                    self.bump(cx, self.step.copysign(delta_y));
                    return Propagation::Stop;
                }
                return Propagation::Continue;
            }
            Event::FocusLost => self.commit(cx),
            Event::KeyDown { key, modifiers }
                if state.contains(NodeFlags::FOCUSED) && modifiers.is_empty() =>
            {
                let steps = match key {
                    Key::Up => 1.0,
                    Key::Down => -1.0,
                    Key::PageUp => 10.0,
                    Key::PageDown => -10.0,
                    Key::Enter => {
                        // Not consumed: Enter may also trigger a default button.
                        self.commit(cx);
                        return Propagation::Continue;
                    }
                    _ => 0.0,
                };
                if steps != 0.0 {
                    self.bump(cx, steps * self.step);
                    return Propagation::Stop;
                }
            }
            _ => {}
        }
        let before = self.editor.cached_text().to_owned();
        let propagation = self.editor.handle_event(cx, event, bounds, state);
        if before != self.editor.cached_text() {
            self.apply_typed();
        }
        propagation
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::SpinButton);
        node.set_numeric_value(self.cached);
        node.set_min_numeric_value(self.min);
        node.set_max_numeric_value(self.max);
        node.set_value(self.formatted());
        node.add_action(sagui_core::accesskit::Action::Increment);
        node.add_action(sagui_core::accesskit::Action::Decrement);
        node.add_action(sagui_core::accesskit::Action::SetValue);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        _state: NodeFlags,
    ) {
        match req.action {
            sagui_core::accesskit::Action::Increment => {
                self.bump(cx, self.step);
            }
            sagui_core::accesskit::Action::Decrement => {
                self.bump(cx, -self.step);
            }
            sagui_core::accesskit::Action::SetValue => {
                if let Some(sagui_core::accesskit::ActionData::NumericValue(v)) = &req.data {
                    self.set_value(cx, *v);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::range_warning;

    #[test]
    fn warns_only_for_values_outside_the_range() {
        for value in [0., 50., 100.] {
            assert_eq!(range_warning(value, (0., 100.)), None);
        }
        for value in [-1., 8080., f64::NAN] {
            assert!(range_warning(value, (0., 100.)).is_some());
        }
        let warning = range_warning(8080., (0., 100.)).unwrap();
        for part in ["sagui:", "8080", "0..=100", ".range(..)"] {
            assert!(warning.contains(part), "{warning}");
        }
    }
}
