# Writing a widget

Most new controls are a function that returns other views. Write a `Widget` when
you need your own drawing together with input, or a layout of your own. For
drawing alone, `custom_paint` in [controls](controls.md) is enough.

This one is a rating of one to five dots. Import `sagui::widget_prelude`, and
`sagui::core::accesskit` for the accessibility node.

```rust
use sagui::core::accesskit::{Action, ActionData, ActionRequest, Node, Role};
use sagui::widget_prelude::*;

const DOT: f64 = 24.0;

struct Rating(RwSignal<u8>);

impl View for Rating {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Rating {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], limits: BoxConstraints) -> Size {
        limits.constrain(Size::new(DOT * 5.0, DOT))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let value = self.0.get();
        for i in 0..5 {
            let center = Point::new(bounds.x0 + DOT * (f64::from(i) + 0.5), bounds.center().y);
            let color = if i < value {
                theme.colors.accent
            } else {
                theme.colors.hairline
            };
            cx.fill_circle(center, DOT * 0.35, color);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let ring = RoundedRect::from_rect(bounds.inflate(2.0, 2.0), 4.0);
            cx.stroke_rounded_rect(ring, theme.colors.focus_ring, 2.0);
        }
    }

    fn event(
        &mut self,
        _: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        let value = self.0.get_untracked();
        let next = match event {
            Event::PointerUp { pos, .. } if bounds.contains(*pos) => {
                ((pos.x - bounds.x0) / DOT) as u8 + 1
            }
            Event::KeyDown { key: Key::Right, .. } => value + 1,
            Event::KeyDown { key: Key::Left, .. } => value.saturating_sub(1),
            _ => return Propagation::Continue,
        };
        self.0.set(next.min(5));
        Propagation::Stop
    }

    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<Node> {
        let mut node = Node::new(Role::Slider);
        node.set_numeric_value(f64::from(self.0.get_untracked()));
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(5.0);
        node.add_action(Action::SetValue);
        Some(node)
    }

    fn on_accessibility_action(
        &mut self,
        _: &mut Cx<'_>,
        request: &ActionRequest,
        _: Rect,
        state: NodeFlags,
    ) {
        if let (false, Some(ActionData::NumericValue(value))) =
            (state.contains(NodeFlags::DISABLED), &request.data)
        {
            self.0.set(value.clamp(0.0, 5.0) as u8);
        }
    }
}
```

Use it like any view: `Rating(stars).accessible_label("Rating")`.

## Measure

`measure` says how large the widget wants to be within `limits`, in DIPs. Return
a size within them, or a parent reports an overflow. A widget with children
measures them with `cx.measure_child` and places them in `arrange`.

In a column a widget is as wide as it measured. `prefers_fill_width` asks for all
of the width instead. A widget that only wraps a view measures it with
`cx.measure_wrapped`, or calls `cx.wraps` after measuring, to fill the width when
that view does.

A parent may give more than was asked, as to the root view, which fills the
window: work from `bounds`.

## Paint

`bounds` is in window coordinates. A signal read in `paint` repaints the widget
when it changes. A change that alters the **size** must be read in
`update_reactive` instead, inside `reactive::track_reads`, returning whether it
changed. Take colours from `cx.theme()`.

## Events

Return `Propagation::Stop` for what you used and `Continue` for the rest, so that
scrolling and shortcuts still work. Check `DISABLED`: events reach disabled
widgets. Write signals with `set`; read them with `get_untracked`.

### Dragging with a finger

A finger that moves scrolls the page, also when it began on your widget: the widget then
gets `Event::PointerCancel` and no more moves. A widget that is dragged says so with
`claims_touch_drag`, which is asked once, with where the finger came down and the way it
first moves:

```rust,ignore
fn claims_touch_drag(&self, _: Point, dx: f64, dy: f64, _: Rect) -> bool {
    dx.abs() > dy.abs()    // sideways is ours, up and down still scrolls the page
}
```

A widget that scrolls by itself, with `Event::PointerPan`, also says which way it still
can: Safari gives the finger to the page or to the application at its first movement.

```rust,ignore
fn touch_info(&self, bounds: Rect) -> TouchInfo {
    TouchInfo::scrolls(bounds, false, self.max > 0.5)
        .at(Point::new(0.0, self.offset), Point::new(0.0, self.max))
}
```

Claim no more than you need, or people cannot scroll past the widget on a phone. A mouse
never needs this, so try such a widget with touch.

## Focus

`NodeFlags::FOCUSABLE` puts the widget in the Tab order, and a press focuses it.
Draw a ring on `FOCUS_VISIBLE`, not on `FOCUSED`: it is set only when the keyboard
moved the focus there. Everything the pointer does needs a key.

## Accessibility

Without a node, assistive technology and tests do not see the widget. Give it the
role that behaves like it, its value and the actions it takes. The name comes
from `accessible_label`. `accessibility` exists only with the `a11y` feature,
which is on by default.

## A test

```rust
#[test]
fn keys_and_clicks_set_the_rating() {
    let stars = signal(0);
    let mut ui = sagui::headless::TestApp::new(col![Rating(stars).accessible_label("Rating")]);
    let mut rating = ui.by_role(sagui::headless::Role::Slider).name("Rating");
    let bounds = rating.bounds();
    rating.click();
    assert_eq!(stars.get(), 3);
    ui.press_key(Key::Right, Default::default());
    assert_eq!(stars.get(), 4);
    ui.click_at(Point::new(bounds.x0 + 1.0, bounds.center().y));
    assert_eq!(stars.get(), 1);
    ui.expect_no_overflow();
    ui.assert_accessible();
}
```

## Content larger than its view

A widget with a million lines does not scroll by itself. Make it as tall as all
of them, put it in a `scroll_viewer` with a `scroll_handle`, and paint only what
`ScrollHandle::offset` and `ScrollHandle::viewport` say is in sight. The viewer
gives the scroll bar, the wheel and touch. This log does that, and selects lines
by dragging and by the keys:

```rust
use sagui::core::accesskit::{Node, Role};
use sagui::core::tree::SemanticChild;
use sagui::localization::Localization;
use sagui::widget_prelude::*;
use std::ops::Range;

/// Lines of a log, in a scroll view. Give it a height.
fn log_view(lines: Vec<String>, picked: RwSignal<usize>, anchor: RwSignal<usize>) -> impl View {
    let scroll = scroll_handle();
    scroll_viewer(Log {
        lines,
        picked,
        anchor,
        scroll,
        row: 20.0,
        name: "Log",
    })
    .scroll_handle(scroll)
}

struct Log {
    lines: Vec<String>,
    /// The selection runs from `anchor` to `picked`.
    picked: RwSignal<usize>,
    anchor: RwSignal<usize>,
    scroll: ScrollHandle,
    row: f64,
    name: &'static str,
}

impl Log {
    fn selected(&self) -> Range<usize> {
        let (a, b) = (self.anchor.get(), self.picked.get());
        a.min(b)..a.max(b) + 1
    }

    /// Only these are painted and described.
    fn visible(&self) -> Range<usize> {
        let top = self.scroll.offset().y;
        let end = top + self.scroll.viewport().height;
        let first = (top / self.row) as usize;
        first..((end / self.row).ceil() as usize).min(self.lines.len())
    }

    fn line_rect(&self, bounds: Rect, line: usize) -> Rect {
        let y = bounds.y0 + line as f64 * self.row;
        Rect::new(bounds.x0, y, bounds.x1, y + self.row)
    }

    /// The line at `pos`, or the nearest one in sight.
    fn line_at(&self, bounds: Rect, pos: Point) -> usize {
        let top = bounds.y0 + self.scroll.offset().y;
        let bottom = top + self.scroll.viewport().height;
        let y = pos.y.clamp(top, bottom - 1.0) - bounds.y0;
        ((y / self.row) as usize).min(self.lines.len().saturating_sub(1))
    }

    fn reveal(&self, line: usize) {
        let (top, offset) = (line as f64 * self.row, self.scroll.offset().y);
        let lowest = top + self.row - self.scroll.viewport().height;
        let next = offset.min(top).max(lowest);
        if next != offset {
            self.scroll.set(Point::new(0.0, next));
        }
    }
}

impl View for Log {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Log {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        let tag = &localization.formats().language_tag;
        self.name = match tag.split('-').next() {
            Some("pt") => "Registro",
            Some("de") => "Protokoll",
            _ => "Log",
        };
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        limits: BoxConstraints,
    ) -> Size {
        let size = f64::from(cx.theme().typography.body.size);
        self.row = (cx.measure_text("Ag", size).height + 4.0).ceil();
        let height = self.lines.len() as f64 * self.row;
        limits.constrain(Size::new(limits.max.width, height))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let size = f64::from(theme.typography.body.size);
        let fill = if state.contains(NodeFlags::FOCUSED) {
            theme.colors.selection
        } else {
            theme.colors.selection_inactive
        };
        let selected = self.selected();
        for line in self.visible() {
            let rect = self.line_rect(bounds, line);
            if selected.contains(&line) {
                cx.fill_rect(rect, fill);
            }
            let at = Point::new(rect.x0 + 8.0, rect.y0 + 2.0);
            cx.draw_text(self.lines[line].as_str(), at, size, theme.colors.text);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let rect = self.line_rect(bounds, self.picked.get());
            cx.stroke_rect(rect, theme.colors.focus_ring, 2.0);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) || self.lines.is_empty() {
            return Propagation::Continue;
        }
        let held = state.contains(NodeFlags::PRESSED);
        match *event {
            Event::PointerDown { pos, .. } => {
                let line = self.line_at(bounds, pos);
                self.anchor.set(line);
                self.picked.set(line);
                cx.autoscroll_while_held();
            }
            Event::PointerMove { pos, .. } if held => {
                self.picked.set(self.line_at(bounds, pos))
            }
            // Passed on, so that the scroll view moves near its edges.
            Event::DragScroll { pos, .. } if held => {
                self.picked.set(self.line_at(bounds, pos));
                return Propagation::Continue;
            }
            Event::KeyDown { key, modifiers } => {
                let line = self.picked.get_untracked();
                let next = match key {
                    Key::Up => line.saturating_sub(1),
                    Key::Down => (line + 1).min(self.lines.len() - 1),
                    _ => return Propagation::Continue,
                };
                self.picked.set(next);
                if !modifiers.contains(Modifiers::SHIFT) {
                    self.anchor.set(next);
                }
                self.reveal(next);
            }
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }

    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<Node> {
        let mut node = Node::new(Role::ListBox);
        node.set_label(self.name);
        Some(node)
    }

    fn semantic_children(&self, bounds: Rect) -> Vec<SemanticChild> {
        let selected = self.selected();
        self.visible()
            .map(|line| {
                let mut node = Node::new(Role::ListBoxOption);
                node.set_label(self.lines[line].as_str());
                node.set_selected(selected.contains(&line));
                node.set_position_in_set(line + 1);
                node.set_size_of_set(self.lines.len());
                let rect = self.line_rect(bounds, line);
                SemanticChild::new(format!("line:{line}"), rect, node)
            })
            .collect()
    }
}
```

What to take from it:

- **Selections that scroll.** `Cx::autoscroll_while_held` in `PointerDown` sends
  `Event::DragScroll` while the press is dragged and something scrolls. Extend
  the selection and return `Continue`: the scroll view moves near its edges. A
  widget that scrolls itself uses `Event::drag_scroll` and returns `Stop`.
- **The keys** scroll to what they select. Tab keeps the position of a widget
  taller than its view.
- **Your own words.** sagui's messages are for its own controls. Keep yours in
  your crate and pick them in `localization_changed` from
  `formats().language_tag`, which also formats numbers, dates and times.
- **The theme.** Take colours and text sizes from it in `measure` and `paint`,
  so that dark mode, density and text scale work. `BadgeTone::colors` gives the
  fill and ink of the tones. Measure with `measure_text_styled` to centre or
  right-align text.
- **What is painted** has no nodes of its own. Describe the part in sight in
  `semantic_children`, so that screen readers and tests find it.

## Movement that never ends

A widget that moves on its own asks for frames while it is painted. A short
transition uses `Transition` or `cx.progress`, which draw every frame. A slow one
that goes on, such as a pulse, says how soon it needs the next frame, so that the
window can sleep in between:

```rust,ignore
if cx.repaint_after(Duration::from_millis(50)) {
    let phase = cx.now().as_secs_f64().fract();
    // paint the phase
}
```

It is `false` with reduced motion: paint the resting state then. Nothing is asked
for while the widget is hidden, scrolled away or its window is minimised.
