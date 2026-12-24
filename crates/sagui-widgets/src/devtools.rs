//! Live `WindowDevTools` inspector overlay (equivalent to MewUI's `Diagnostics/DevTools/WindowDevTools`).
//!
//! The HUD reads the tree's published frame diagnostics through `PaintCx::diagnostics`
//! at paint time — a pull-based, out-of-band snapshot that never flows through the
//! reactive graph, so updating it cannot invalidate the overlay itself. While visible
//! the HUD drives continuous small-region repaints through the animation tick, which is
//! what makes the numbers live; while hidden it costs nothing.

use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

const HUD_WIDTH: f64 = 250.0;
const HUD_HEIGHT: f64 = 130.0;

/// Wraps `content` and renders a live floating DevTools HUD (FPS, frame ms, draw commands,
/// node count) whenever `visible` is `true`. `visible` accepts a static `bool` or any
/// reactive boolean source.
pub struct DevToolsOverlay<C> {
    modifiers: sagui_core::tree::Modifiers,
    visible: ReactiveProp<bool>,
    content: C,
}

pub fn dev_tools_overlay<C: View>(
    visible: impl IntoReactive<bool>,
    content: C,
) -> DevToolsOverlay<C> {
    DevToolsOverlay {
        modifiers: Default::default(),
        visible: visible.into_reactive(),
        content,
    }
}

struct DevToolsOverlayWidget {
    visible: ReactiveProp<bool>,
    cached_visible: bool,
}

struct DevToolsHudWidget {
    visible: ReactiveProp<bool>,
    cached_visible: bool,
}

impl<C: View> DevToolsOverlay<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for DevToolsOverlay<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child = self.content.build(tree);
            let hud = tree.insert_widget(
                DevToolsHudWidget {
                    visible: self.visible.clone(),
                    cached_visible: false,
                },
                smallvec![],
            );
            tree.insert_widget(
                DevToolsOverlayWidget {
                    visible: self.visible,
                    cached_visible: false,
                },
                smallvec![child, hud],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for DevToolsOverlayWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::PaintOnly
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (vis, deps) = reactive::track_reads(|| self.visible.eval());
        let changed = vis != self.cached_visible;
        self.cached_visible = vis;
        (changed, deps)
    }

    fn is_child_visible(&self, index: usize) -> bool {
        index == 0 || self.cached_visible
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if let Some(&hud) = children.get(1) {
            let _ = cx.measure_child(hud, BoxConstraints::loose(constraints.max));
        }
        children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
        if let Some(&hud) = children.get(1) {
            let x = (bounds.x1 - HUD_WIDTH - 10.0).max(bounds.x0 + 6.0);
            cx.arrange_child(
                hud,
                Rect::from_origin_size(
                    Point::new(x, bounds.y0 + 10.0),
                    Size::new(HUD_WIDTH, HUD_HEIGHT),
                ),
            );
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}

impl Widget for DevToolsHudWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::PaintOnly
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (vis, deps) = reactive::track_reads(|| self.visible.eval());
        let changed = vis != self.cached_visible;
        self.cached_visible = vis;
        (changed, deps)
    }

    /// While visible the HUD re-records its (tiny) paint every frame and keeps the
    /// animation pump alive so the numbers stay live; while hidden it is inert.
    fn tick(&mut self, _now: std::time::Duration) -> (bool, bool) {
        (self.cached_visible, self.cached_visible)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        Size::new(HUD_WIDTH, HUD_HEIGHT)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if !self.cached_visible {
            return;
        }
        let s = cx.diagnostics();
        let lines = [
            format!("FPS: {:.1} (cost {:.2} ms)", s.fps(), s.avg_frame_ms()),
            format!("p95: {:.2} ms  nodes: {}", s.p95_frame_ms(), s.node_count),
            format!(
                "Cmds: {} (R:{} T:{} P:{})",
                s.primitives.total_commands,
                s.primitives.fill_rects + s.primitives.stroke_rects,
                s.primitives.texts,
                s.primitives.paths
            ),
            format!(
                "Layout: {:.2} | Paint: {:.2} | Render: {:.2} ms",
                s.last_layout_ms, s.last_paint_ms, s.last_render_ms
            ),
        ];
        let overflow_count = s.overflow_count;
        let first = s.first_overflow;
        let overflow_color = if overflow_count > 0 {
            Color::from_hex(0xF87171)
        } else {
            Color::from_hex(0x4ADE80)
        };
        let hud = Rect::from_origin_size(bounds.origin(), Size::new(HUD_WIDTH, HUD_HEIGHT));
        let rr = RoundedRect::from_rect(hud, 8.0);
        cx.fill_rounded_rect(rr, Color::rgba(15, 23, 42, 230));
        cx.stroke_rounded_rect(rr, Color::rgba(148, 163, 184, 140), 1.0);

        let mono = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        let bold = FontSpec::new(FontFamily::Monospace, FontWeight::Bold);
        cx.draw_text_styled(
            "sagui DevTools",
            Point::new(hud.x0 + 10.0, hud.y0 + 8.0),
            12.0,
            bold,
            Color::from_hex(0x38BDF8),
        );
        for (i, line) in lines.into_iter().enumerate() {
            cx.draw_text_styled(
                line,
                Point::new(hud.x0 + 10.0, hud.y0 + 28.0 + i as f64 * 18.0),
                11.0,
                mono.clone(),
                Color::from_hex(0xE2E8F0),
            );
        }
        // Overflow warnings are a sagui addition MewUI does not have: visible children
        // escaping non-clipping parents. Red when present, green when clean.
        cx.draw_text_styled(
            first.map_or_else(
                || format!("overflow: {overflow_count}"),
                |(id, x, y)| format!("{overflow_count} overflow {id:?} +{x:.1}×{y:.1}"),
            ),
            Point::new(hud.x0 + 10.0, hud.y0 + 28.0 + 4.0 * 18.0),
            11.0,
            mono,
            overflow_color,
        );
    }
}
