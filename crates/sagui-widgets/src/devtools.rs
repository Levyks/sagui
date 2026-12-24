//! Live `WindowDevTools` inspector overlay (equivalent to MewUI's `Diagnostics/DevTools/WindowDevTools`).
//!
//! The HUD reads the tree's published frame diagnostics through `PaintCx::diagnostics`
//! at paint time — a pull-based, out-of-band snapshot that never flows through the
//! reactive graph, so updating it cannot invalidate the overlay itself. While visible
//! the HUD drives continuous small-region repaints through the animation tick, which is
//! what makes the numbers live; while hidden it costs nothing.

use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

/// The size of the panel: a title and five lines of caption text.
fn hud_size(theme: &sagui_core::style::Theme) -> Size {
    let caption = theme.typography.caption;
    Size::new(
        f64::from(caption.size) * 28.0,
        f64::from(caption.line_height) * 6.0 + f64::from(theme.floating.padding) * 4.0,
    )
}

/// Wraps `content` and renders a live floating DevTools HUD (FPS, frame ms, draw commands,
/// node count) whenever `visible` is `true`. `visible` accepts a static `bool` or any
/// reactive boolean source.
pub struct DevToolsOverlay<C> {
    modifiers: sagui_core::tree::Modifiers,
    visible: ReactiveProp<bool>,
    content: C,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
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
            let size = hud_size(cx.theme());
            let margin = f64::from(cx.theme().floating.padding) * 2.0;
            let x = (bounds.x1 - size.width - margin).max(bounds.x0 + margin);
            cx.arrange_child(
                hud,
                Rect::from_origin_size(Point::new(x, bounds.y0 + margin), size),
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
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        hud_size(cx.theme())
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
        let theme = *cx.theme();
        let c = theme.colors;
        let overflow_color = if overflow_count > 0 {
            c.danger
        } else {
            c.success
        };
        let hud = Rect::from_origin_size(bounds.origin(), hud_size(&theme));
        crate::chrome::floating(cx, hud);

        let caption = theme.typography.caption;
        let size = f64::from(caption.size);
        let line_height = f64::from(caption.line_height);
        let pad = f64::from(theme.floating.padding) * 2.0;
        let at = |row: f64| Point::new(hud.x0 + pad, hud.y0 + pad + row * line_height);
        let mono = FontSpec::new(FontFamily::Monospace, FontWeight::Normal);
        let bold = FontSpec::new(FontFamily::Monospace, FontWeight::Bold);
        cx.draw_text_styled("sagui DevTools", at(0.0), size, bold, c.accent_ink);
        for (i, line) in lines.into_iter().enumerate() {
            cx.draw_text_styled(line, at(1.0 + i as f64), size, mono.clone(), c.text);
        }
        // Overflow warnings are a sagui addition MewUI does not have: visible children
        // escaping non-clipping parents. Red when present, green when clean.
        cx.draw_text_styled(
            first.map_or_else(
                || format!("overflow: {overflow_count}"),
                |(id, x, y)| format!("{overflow_count} overflow {id:?} +{x:.1}×{y:.1}"),
            ),
            at(5.0),
            size,
            mono,
            overflow_color,
        );
    }
    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::chrome::SHADOW, crate::chrome::SHADOW)
    }
}
