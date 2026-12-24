//! `DropDownButton` and `SplitButton` controls with attached `PopupMenu` overlays.

use crate::label::{IntoTextSource, TextSource};
use crate::menu::{MenuItem, popup_menu};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

// ---------------------------------------------------------------------------
// DropDownButton
// ---------------------------------------------------------------------------

pub struct DropDownButton {
    modifiers: sagui_core::tree::Modifiers,
    label: TextSource,
    items: Vec<MenuItem>,
}

/// Button with a trailing chevron that opens a `PopupMenu` below it on click.
pub fn drop_down_button(label: impl IntoTextSource, items: Vec<MenuItem>) -> DropDownButton {
    DropDownButton {
        modifiers: Default::default(),
        label: label.into_text_source(),
        items,
    }
}

impl DropDownButton {}

struct DropDownButtonWidget {
    label_source: TextSource,
    label: String,
    items: Vec<MenuItem>,
    text_size: Size,
}

impl DropDownButton {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for DropDownButton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                DropDownButtonWidget {
                    label_source: self.label,
                    label: String::new(),
                    items: self.items,
                    text_size: Size::ZERO,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for DropDownButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.label_source.eval();
            let changed = next != self.label;
            self.label = next;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.label, 14.0);
        Size::new(self.text_size.width + 38.0, self.text_size.height + 14.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        let bg = if state.contains(NodeFlags::PRESSED) {
            theme.colors.field
        } else if state.contains(NodeFlags::HOVERED) {
            theme.colors.hover
        } else {
            theme.colors.surface
        };
        cx.fill_rounded_rect(rr, bg);
        cx.stroke_rounded_rect(rr, theme.colors.field, 1.0);

        let ty = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.label.clone(),
            Point::new(bounds.x0 + 12.0, ty),
            14.0,
            theme.colors.text,
        );
        crate::icons::draw_chevron_down(
            cx,
            Point::new(bounds.x1 - 14.0, bounds.y0 + bounds.height() * 0.5),
            theme.colors.muted,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if state.contains(NodeFlags::HOVERED) => {
                cx.open_popup(
                    Point::new(bounds.x0, bounds.y1 + 2.0),
                    popup_menu(self.items.clone()).min_width(bounds.width().max(150.0)),
                );
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                cx.open_popup(
                    Point::new(bounds.x0, bounds.y1 + 2.0),
                    popup_menu(self.items.clone()).min_width(bounds.width().max(150.0)),
                );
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Button);
        node.set_label(self.label.clone());
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }
}

// ---------------------------------------------------------------------------
// SplitButton
// ---------------------------------------------------------------------------

pub struct SplitButton {
    modifiers: sagui_core::tree::Modifiers,
    label: TextSource,
    on_click: Option<crate::button::ClickHandler>,
    items: Vec<MenuItem>,
}

/// Primary action button paired with a separate dropdown chevron segment.
pub fn split_button(
    label: impl IntoTextSource,
    on_click: impl FnMut(&mut Cx<'_>) + 'static,
    items: Vec<MenuItem>,
) -> SplitButton {
    SplitButton {
        modifiers: Default::default(),
        label: label.into_text_source(),
        on_click: Some(Box::new(on_click)),
        items,
    }
}

impl SplitButton {}

struct SplitButtonWidget {
    label_source: TextSource,
    label: String,
    on_click: Option<crate::button::ClickHandler>,
    items: Vec<MenuItem>,
    text_size: Size,
    hover_arrow: bool,
}

impl SplitButton {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for SplitButton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                SplitButtonWidget {
                    label_source: self.label,
                    label: String::new(),
                    on_click: self.on_click,
                    items: self.items,
                    text_size: Size::ZERO,
                    hover_arrow: false,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl SplitButtonWidget {
    const ARROW_W: f64 = 28.0;

    fn divider_x(bounds: Rect) -> f64 {
        (bounds.x1 - Self::ARROW_W).max(bounds.x0)
    }
}

impl Widget for SplitButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.label_source.eval();
            let changed = next != self.label;
            self.label = next;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.label, 14.0);
        Size::new(
            self.text_size.width + 24.0 + Self::ARROW_W,
            self.text_size.height + 14.0,
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        let bg = if state.contains(NodeFlags::HOVERED) {
            theme.colors.hover
        } else {
            theme.colors.surface
        };
        cx.fill_rounded_rect(rr, bg);
        cx.stroke_rounded_rect(rr, theme.colors.field, 1.0);

        let div_x = Self::divider_x(bounds);
        cx.draw_line(
            Point::new(div_x, bounds.y0 + 4.0),
            Point::new(div_x, bounds.y1 - 4.0),
            theme.colors.field,
            1.0,
        );

        let ty = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.label.clone(),
            Point::new(bounds.x0 + 12.0, ty),
            14.0,
            theme.colors.text,
        );
        let arrow_col = if self.hover_arrow {
            theme.colors.accent
        } else {
            theme.colors.muted
        };
        crate::icons::draw_chevron_down(
            cx,
            Point::new(
                div_x + Self::ARROW_W * 0.5,
                bounds.y0 + bounds.height() * 0.5,
            ),
            arrow_col,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerMove { pos, .. } => {
                let over_arrow = pos.x >= Self::divider_x(bounds);
                if over_arrow != self.hover_arrow {
                    self.hover_arrow = over_arrow;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hover_arrow {
                    self.hover_arrow = false;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if state.contains(NodeFlags::HOVERED) => {
                if pos.x >= Self::divider_x(bounds) {
                    cx.open_popup(
                        Point::new(bounds.x0, bounds.y1 + 2.0),
                        popup_menu(self.items.clone()).min_width(bounds.width().max(150.0)),
                    );
                } else if let Some(cb) = &mut self.on_click {
                    cb(cx);
                }
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                if let Some(cb) = &mut self.on_click {
                    cb(cx);
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
