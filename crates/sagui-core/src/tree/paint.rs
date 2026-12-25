//! Retained per-node paint caching and frame recording for `UiTree`.

use super::{NodeFlags, ReactivePhase, UiTree};
use crate::geometry::Rect;
use crate::id::NodeId;
use crate::reactive;
use crate::render::{PaintCx, RenderList};
use crate::style::Theme;
use smallvec::SmallVec;

impl UiTree {
    /// Records the full frame into `list`, reusing cached per-node `RenderList`s for unchanged widgets.
    pub fn paint(&mut self, list: &mut RenderList) {
        let paint_start = web_time::Instant::now();
        let deferred_snapshot_write = if let Some(epoch) = self.frozen_reactive_epoch {
            epoch != reactive::current_epoch()
        } else {
            self.process_reactive_updates();
            false
        };
        list.clear();
        let dpi_scale = self.dpi_scale;
        // One copy per frame; every node borrows it.
        let theme = self.theme;
        let diagnostics = self.diagnostics.published().clone();
        if let Some(root) = self.root {
            self.paint_node_cached(root, list, dpi_scale, &theme, &diagnostics);
        }
        let overlay_nodes: SmallVec<[NodeId; 4]> = self.overlays.iter().map(|o| o.node).collect();
        // The drop outline goes over everything but the drag preview.
        let preview = self
            .drag
            .as_ref()
            .and_then(|d| d.showing())
            .and_then(|s| s.preview);
        let passive = self.overlays.iter().filter(|o| o.is_passive()).count();
        // Tooltips go over what is kept above the popups; those are last.
        let split = overlay_nodes.len() - passive.min(overlay_nodes.len());
        for (i, node_id) in overlay_nodes.iter().copied().enumerate() {
            if i == split {
                self.paint_raised(list, dpi_scale, &theme, &diagnostics);
            }
            if let Some(sheet) = self.overlays.get(i).and_then(|o| o.sheet()) {
                (sheet.dim)(self, list, theme.colors.scrim);
            }
            if preview == Some(node_id) {
                self.paint_dnd(list, &theme);
            }
            self.paint_node_cached(node_id, list, dpi_scale, &theme, &diagnostics);
        }
        if split == overlay_nodes.len() {
            self.paint_raised(list, dpi_scale, &theme, &diagnostics);
        }
        if preview.is_none() {
            self.paint_dnd(list, &theme);
        }
        self.paint_finger(list, &theme);
        self.needs_paint = deferred_snapshot_write;
        self.frozen_reactive_epoch = None;
        let node_count = self.nodes.len();
        let primitives = list.stats();
        self.diagnostics.record_paint(
            paint_start.elapsed().as_secs_f64() * 1000.0,
            node_count,
            primitives,
        );
    }

    // A hidden ancestor may be much smaller than its descendants' ink.
    // Invalidate the previous union once, then leave the inactive branch asleep.
    fn hide_subtree(&mut self, id: NodeId) {
        if let Some(old) = self
            .nodes
            .get_mut(id)
            .and_then(|node| node.subtree_ink.take())
        {
            self.add_dirty_rect(old);
        }
    }

    fn paint_raised(
        &mut self,
        list: &mut RenderList,
        dpi_scale: f64,
        theme: &Theme,
        diagnostics: &crate::diagnostics::FramePerformanceStats,
    ) {
        for i in 0..self.raised.len() {
            let id = self.raised[i];
            if self.is_shown(id) {
                self.paint_node_cached(id, list, dpi_scale, theme, diagnostics);
            }
        }
    }

    fn paint_dnd(&mut self, list: &mut RenderList, theme: &Theme) {
        if let Some(driver) = self.dnd {
            (driver.paint)(self, list, theme);
        }
    }

    fn paint_node_cached(
        &mut self,
        id: NodeId,
        out: &mut RenderList,
        dpi_scale: f64,
        theme: &Theme,
        diagnostics: &crate::diagnostics::FramePerformanceStats,
    ) -> Option<Rect> {
        // Copied out only at the root of a `theme_scope`.
        let scoped;
        let theme = match self
            .nodes
            .get(id)
            .and_then(|n| n.props.scoped_theme.as_deref())
        {
            Some(own) => {
                scoped = *own;
                &scoped
            }
            None => theme,
        };
        let (now, motion) = (self.now, !self.reduced_motion);
        let mut moving = None;
        let (children, child_clips, move_child, visible_mask, paint_deps, mut ink) = {
            let node = self.nodes.get_mut(id)?;
            if !node.props.cached_visible {
                self.hide_subtree(id);
                return None;
            }
            let paint_deps = if node.flags.contains(NodeFlags::NEEDS_PAINT) {
                let ((), deps) = reactive::track_reads(|| {
                    node.cached_paint.clear();
                    node.cached_overlay.clear();
                    if let Some(widget) = &node.widget {
                        let mut pcx = PaintCx::with_theme(&mut node.cached_paint, dpi_scale, theme)
                            .with_diagnostics(diagnostics)
                            .with_clock(now, motion)
                            .with_measurer(&*self.text_measurer);
                        widget.paint(&mut pcx, node.bounds, node.flags);
                        let mut ocx =
                            PaintCx::with_theme(&mut node.cached_overlay, dpi_scale, theme)
                                .with_diagnostics(diagnostics)
                                .with_clock(now, motion)
                                .with_measurer(&*self.text_measurer);
                        widget.paint_overlay(&mut ocx, node.bounds, node.flags);
                        moving = [pcx.frame_wait(), ocx.frame_wait()]
                            .into_iter()
                            .flatten()
                            .min();
                        node.move_children = pcx.moves_children();
                    }
                });
                node.flags.remove(NodeFlags::NEEDS_PAINT);
                Some(deps)
            } else {
                None
            };
            out.extend_from(&node.cached_paint);
            // Per-child clips: the widget's semantic clip (e.g. scroll viewport,
            // splitter pane) wins; otherwise an explicit `clip_to_bounds` property
            // clips the child to this node's bounds. Rounded clips fall back to
            // their rectangle because no current backend implements rounded clipping.
            let child_clips: SmallVec<[Option<Rect>; 8]> = (0..node.children.len())
                .map(|i| {
                    node.widget
                        .as_ref()
                        .and_then(|w| w.child_clip(node.bounds, i))
                        .map(|c| c.rect)
                        .or(if node.props.cached_clip_to_bounds {
                            Some(node.bounds)
                        } else {
                            None
                        })
                })
                .collect();
            let visible_mask: SmallVec<[bool; 8]> = (0..node.children.len())
                .map(|i| {
                    node.widget
                        .as_ref()
                        .is_none_or(|w| w.is_child_visible(i) || w.paints_hidden_child(i))
                })
                .collect();
            let own = if node.cached_paint.is_empty() && node.cached_overlay.is_empty() {
                None
            } else {
                node.widget.as_ref().map(|w| w.paint_bounds(node.bounds))
            };
            (
                node.children.clone(),
                child_clips,
                node.move_children,
                visible_mask,
                paint_deps,
                own,
            )
        };

        let repainted = paint_deps.is_some();
        if repainted {
            // What it asked for the last time no longer holds.
            self.moving.retain(|&(other, _)| other != id);
        }
        if let Some(wait) = moving {
            self.moving.push((id, wait));
        }
        if let Some(deps) = paint_deps {
            self.replace_signal_dependencies(id, ReactivePhase::Paint, deps);
        }
        // Clip grouping: adjacent visible children that share the same clip rect are
        // painted inside a single Push/Pop pair (MewUI: `UIElement.Composition.cs`).
        let mut open_clip: Option<Rect> = None;
        for (idx, child) in children.into_iter().enumerate() {
            if !visible_mask[idx] {
                self.hide_subtree(child);
                continue;
            }
            // Painted after the popups.
            if self.raised.contains(&child) {
                continue;
            }
            let want = child_clips.get(idx).copied().flatten();
            if want != open_clip {
                if open_clip.is_some() {
                    out.push(crate::render::RenderCommand::PopClip);
                }
                if let Some(clip_rect) = want {
                    out.push(crate::render::RenderCommand::PushClip(clip_rect));
                }
                open_clip = want;
            }
            let start = out.len();
            let mut painted = self.paint_node_cached(child, out, dpi_scale, theme, diagnostics);
            if let Some(move_child) = move_child
                && let Some(parent) = self.nodes.get(id).and_then(|n| n.widget.as_deref())
            {
                let dy = move_child(out, start, parent, idx);
                painted = painted.map(|r| r + crate::geometry::Vec2::new(0.0, dy));
            }
            if let Some(r) = painted {
                let clipped = want.map_or(r, |clip| clip.intersect(r));
                if clipped.area() > 0. {
                    ink = Some(ink.map_or(clipped, |acc| acc.union(clipped)));
                }
            }
        }
        if open_clip.is_some() {
            out.push(crate::render::RenderCommand::PopClip);
        }

        let node = self.nodes.get_mut(id)?;
        out.extend_from(&node.cached_overlay);
        let previous = std::mem::replace(&mut node.subtree_ink, ink);
        // A changed local clip can expose or cover a descendant that was
        // never itself dirty. Unchanged ancestors only propagate the union.
        if previous != ink && (repainted || previous.is_none()) {
            if let Some(old) = previous {
                self.add_dirty_rect(old);
            }
            if let Some(new) = ink {
                self.add_dirty_rect(new);
            }
        }
        ink
    }
}

/// Text recorded by a single paint command, with its logical line box and
/// effective clip. Occlusion is checked separately by pointer locators.
#[derive(Clone, Debug)]
pub struct TextRun {
    pub owner: NodeId,
    pub text: String,
    pub bounds: Rect,
    pub clip: Rect,
    pub color: crate::color::Color,
}
impl TextRun {
    pub fn visible_bounds(&self) -> Rect {
        self.bounds.intersect(self.clip)
    }
}

impl UiTree {
    /// Inspect retained text lazily. Normal application frames do no extra copying.
    pub fn text_runs(&self) -> Vec<TextRun> {
        let mut runs = Vec::new();
        let viewport = Rect::from_origin_size(crate::geometry::Point::ORIGIN, self.viewport);
        for root in self
            .root
            .into_iter()
            .chain(self.overlays.iter().map(|o| o.node))
        {
            self.collect_runs(root, viewport, &mut runs);
        }
        runs
    }
    fn collect_runs(&self, id: NodeId, clip: Rect, out: &mut Vec<TextRun>) {
        use crate::render::RenderCommand;
        let Some(n) = self.nodes.get(id) else { return };
        let Some(w) = &n.widget else { return };
        if !n.props.cached_visible || w.is_collapsed() {
            return;
        }
        let append = |list: &RenderList, out: &mut Vec<TextRun>| {
            let mut clips = SmallVec::<[Rect; 4]>::new();
            let mut current = clip;
            for cmd in list.commands() {
                match cmd {
                    RenderCommand::PushClip(rect) => {
                        clips.push(current);
                        current = current.intersect(*rect);
                    }
                    RenderCommand::PopClip => current = clips.pop().unwrap_or(clip),
                    RenderCommand::DrawText {
                        text,
                        origin,
                        font_size,
                        font,
                        color,
                    } => {
                        let size = self
                            .text_measurer
                            .measure_text_styled(text, *font_size, font);
                        out.push(TextRun {
                            owner: id,
                            text: text.clone(),
                            bounds: Rect::from_origin_size(*origin, size),
                            clip: current,
                            color: *color,
                        });
                    }
                    _ => {}
                }
            }
        };
        append(&n.cached_paint, out);
        for (idx, &child) in n.children.iter().enumerate() {
            if !w.is_child_visible(idx) {
                continue;
            }
            let next = w
                .child_clip(n.bounds, idx)
                .map(|c| c.rect)
                .or(n.props.cached_clip_to_bounds.then_some(n.bounds));
            self.collect_runs(child, next.map_or(clip, |r| r.intersect(clip)), out);
        }
        append(&n.cached_overlay, out);
    }
}
