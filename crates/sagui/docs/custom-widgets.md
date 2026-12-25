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
