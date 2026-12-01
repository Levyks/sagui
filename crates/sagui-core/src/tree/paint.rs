//! Retained per-node paint caching and frame recording for `UiTree`.

use super::{NodeFlags, UiTree};
use crate::geometry::Rect;
use crate::id::NodeId;
use crate::render::{PaintCx, RenderList};
use crate::style::Theme;
use smallvec::SmallVec;

impl UiTree {
    /// Records the full frame into `list`, reusing cached per-node `RenderList`s for unchanged widgets.
    pub fn paint(&mut self, list: &mut RenderList) {
        self.process_reactive_updates();
        list.clear();
        let dpi_scale = self.dpi_scale;
        let theme = self.theme;
        if let Some(root) = self.root {
            self.paint_node_cached(root, list, dpi_scale, theme);
        }
        let overlay_nodes: SmallVec<[NodeId; 4]> = self.overlays.iter().map(|o| o.node).collect();
        for node_id in overlay_nodes {
            self.paint_node_cached(node_id, list, dpi_scale, theme);
        }
        self.needs_paint = false;
    }

    fn paint_node_cached(
        &mut self,
        id: NodeId,
        out: &mut RenderList,
        dpi_scale: f64,
        theme: Theme,
    ) {
        let (children, clip, visible_mask): (SmallVec<[NodeId; 8]>, Option<Rect>, SmallVec<[bool; 8]>) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            if node.flags.contains(NodeFlags::NEEDS_PAINT) {
                node.cached_paint.clear();
                node.cached_overlay.clear();
                if let Some(widget) = &node.widget {
                    {
                        let mut pcx = PaintCx::with_theme(&mut node.cached_paint, dpi_scale, theme);
                        widget.paint(&mut pcx, node.bounds, node.flags);
                    }
                    {
                        let mut ocx =
                            PaintCx::with_theme(&mut node.cached_overlay, dpi_scale, theme);
                        widget.paint_overlay(&mut ocx, node.bounds, node.flags);
                    }
                }
                node.flags.remove(NodeFlags::NEEDS_PAINT);
            }
            out.extend_from(&node.cached_paint);
            let clip = node
                .widget
                .as_ref()
                .and_then(|w| w.child_clip_rect(node.bounds));
            let visible_mask = (0..node.children.len())
                .map(|i| node.widget.as_ref().is_none_or(|w| w.is_child_visible(i)))
                .collect();
            (node.children.clone(), clip, visible_mask)
        };

        if let Some(clip_rect) = clip {
            out.push(crate::render::RenderCommand::PushClip(clip_rect));
            for (idx, child) in children.into_iter().enumerate() {
                if visible_mask[idx] {
                    self.paint_node_cached(child, out, dpi_scale, theme);
                }
            }
            out.push(crate::render::RenderCommand::PopClip);
        } else {
            for (idx, child) in children.into_iter().enumerate() {
                if visible_mask[idx] {
                    self.paint_node_cached(child, out, dpi_scale, theme);
                }
            }
        }

        if let Some(node) = self.nodes.get(id) {
            out.extend_from(&node.cached_overlay);
        }
    }
}
