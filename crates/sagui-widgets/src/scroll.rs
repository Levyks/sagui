use sagui_core::color::Color;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

/// Axis a [`Scrollbar`] scrolls along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ScrollAxis {
    #[default]
    Vertical,
    Horizontal,
}

/// Reusable scrollbar state + hit-testing + painting shared by `ScrollViewer`,
/// `ListBox`, `TreeView`, `GridView`, `SyntaxViewer`, and `MultiLineTextBox`.
///
/// The bar hugs the right edge (vertical) or bottom edge (horizontal) of the
/// `track_bounds` passed to each call; the track length along the axis is also the
/// viewport length used for the thumb ratio, and `scroll` / `content` are measured in
/// the same units along that axis.
#[derive(Debug, Default)]
pub(crate) struct Scrollbar {
    axis: ScrollAxis,
    hovered: bool,
    dragging: bool,
    grab_offset: f64,
}

/// Vertical [`Scrollbar`] (the default axis).
pub(crate) type VScrollbar = Scrollbar;

pub(crate) enum ScrollbarOutcome {
    /// Event was not on the scrollbar; let the host widget handle it.
    Ignored,
    /// Visual state changed (hover/release) — repaint requested, event not consumed.
    VisualChanged,
    /// Scrollbar consumed the event (with optional updated scroll offset).
    Consumed(Option<f64>),
}

impl Scrollbar {
    pub(crate) const HIT_WIDTH: f64 = 12.0;
    const MARGIN: f64 = 3.0;
    const MIN_THUMB_H: f64 = 20.0;

    pub(crate) fn horizontal() -> Self {
        Self {
            axis: ScrollAxis::Horizontal,
            ..Self::default()
        }
    }

    /// Coordinate of `p` along the scroll axis.
    fn along(&self, p: Point) -> f64 {
        match self.axis {
            ScrollAxis::Vertical => p.y,
            ScrollAxis::Horizontal => p.x,
        }
    }

    /// `(start, end)` of `r` along the scroll axis.
    fn span(&self, r: Rect) -> (f64, f64) {
        match self.axis {
            ScrollAxis::Vertical => (r.y0, r.y1),
            ScrollAxis::Horizontal => (r.x0, r.x1),
        }
    }

    fn metrics(
        &self,
        track_bounds: Rect,
        scroll: f64,
        content: f64,
    ) -> Option<(f64, f64, f64, f64, f64)> {
        let (start, end) = self.span(track_bounds);
        let viewport = end - start;
        let max_scroll = (content - viewport).max(0.0);
        if max_scroll <= 0.5 || viewport <= 16.0 {
            return None;
        }
        let track_start = start + Self::MARGIN;
        let track_len = (viewport - Self::MARGIN * 2.0).max(1.0);
        let ratio = (viewport / content).clamp(0.08, 1.0);
        let thumb_len = (track_len * ratio).max(Self::MIN_THUMB_H).min(track_len);
        let progress = (scroll / max_scroll).clamp(0.0, 1.0);
        let thumb_pos = track_start + (track_len - thumb_len) * progress;
        Some((track_start, track_len, thumb_pos, thumb_len, max_scroll))
    }

    pub(crate) fn hit_track(
        &self,
        track_bounds: Rect,
        pos: Point,
        scroll: f64,
        content: f64,
    ) -> bool {
        if self.metrics(track_bounds, scroll, content).is_none() {
            return false;
        }
        match self.axis {
            ScrollAxis::Vertical => {
                pos.x >= track_bounds.x1 - Self::HIT_WIDTH
                    && pos.x <= track_bounds.x1
                    && pos.y >= track_bounds.y0
                    && pos.y <= track_bounds.y1
            }
            ScrollAxis::Horizontal => {
                pos.y >= track_bounds.y1 - Self::HIT_WIDTH
                    && pos.y <= track_bounds.y1
                    && pos.x >= track_bounds.x0
                    && pos.x <= track_bounds.x1
            }
        }
    }

    /// Whether `pos` is on the thumb itself rather than elsewhere on the track.
    pub(crate) fn hit_thumb(
        &self,
        track_bounds: Rect,
        pos: Point,
        scroll: f64,
        content: f64,
    ) -> bool {
        self.hit_track(track_bounds, pos, scroll, content)
            && self.metrics(track_bounds, scroll, content).is_some_and(
                |(_, _, thumb_pos, thumb_len, _)| {
                    let p = self.along(pos);
                    p >= thumb_pos && p <= thumb_pos + thumb_len
                },
            )
    }

    pub(crate) fn handle_event(
        &mut self,
        event: &Event,
        track_bounds: Rect,
        scroll: f64,
        content: f64,
    ) -> ScrollbarOutcome {
        let Some((track_start, track_len, thumb_pos, thumb_len, max_scroll)) =
            self.metrics(track_bounds, scroll, content)
        else {
            if self.dragging || self.hovered {
                self.dragging = false;
                self.hovered = false;
                return ScrollbarOutcome::VisualChanged;
            }
            return ScrollbarOutcome::Ignored;
        };

        let travel = (track_len - thumb_len).max(1.0);

        match *event {
            Event::PointerLeave => {
                if self.hovered && !self.dragging {
                    self.hovered = false;
                    return ScrollbarOutcome::VisualChanged;
                }
                ScrollbarOutcome::Ignored
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !self.hit_track(track_bounds, pos, scroll, content) {
                    return ScrollbarOutcome::Ignored;
                }
                self.dragging = true;
                self.hovered = true;
                let p = self.along(pos);
                if p >= thumb_pos && p <= thumb_pos + thumb_len {
                    // Grabbed directly on the thumb: preserve grab offset so it doesn't jump.
                    self.grab_offset = p - thumb_pos;
                    ScrollbarOutcome::Consumed(None)
                } else {
                    // Clicked on the track: jump thumb center to pointer and start dragging.
                    self.grab_offset = thumb_len * 0.5;
                    let target = (p - self.grab_offset).clamp(track_start, track_start + travel);
                    let next_scroll = ((target - track_start) / travel) * max_scroll;
                    ScrollbarOutcome::Consumed(Some(next_scroll.clamp(0.0, max_scroll)))
                }
            }
            Event::PointerMove { pos, .. } => {
                if self.dragging {
                    let target = (self.along(pos) - self.grab_offset)
                        .clamp(track_start, track_start + travel);
                    let next_scroll = ((target - track_start) / travel) * max_scroll;
                    return ScrollbarOutcome::Consumed(Some(next_scroll.clamp(0.0, max_scroll)));
                }
                let next_hov = self.hit_track(track_bounds, pos, scroll, content);
                if next_hov != self.hovered {
                    self.hovered = next_hov;
                    return ScrollbarOutcome::VisualChanged;
                }
                ScrollbarOutcome::Ignored
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.dragging => {
                self.dragging = false;
                ScrollbarOutcome::Consumed(None)
            }
            // Capture-loss ends a thumb drag (MewUI: IsMouseCaptured loss) —
            // otherwise the thumb keeps following the pointer forever.
            Event::PointerCancel if self.dragging => {
                self.dragging = false;
                ScrollbarOutcome::Consumed(None)
            }
            _ => ScrollbarOutcome::Ignored,
        }
    }

    pub(crate) fn paint(
        &self,
        cx: &mut PaintCx<'_>,
        track_bounds: Rect,
        scroll: f64,
        content: f64,
    ) {
        let Some((_, _, thumb_pos, thumb_len, _)) = self.metrics(track_bounds, scroll, content)
        else {
            return;
        };
        let active = self.dragging || self.hovered;
        let bar_w = if active { 8.0 } else { 6.0 };
        let margin = if active { 2.0 } else { Self::MARGIN };
        let thumb_rect = match self.axis {
            ScrollAxis::Vertical => Rect::from_origin_size(
                Point::new(track_bounds.x1 - bar_w - margin, thumb_pos),
                Size::new(bar_w, thumb_len),
            ),
            ScrollAxis::Horizontal => Rect::from_origin_size(
                Point::new(thumb_pos, track_bounds.y1 - bar_w - margin),
                Size::new(thumb_len, bar_w),
            ),
        };
        let color = if self.dragging {
            cx.theme().accent
        } else {
            cx.theme().scrollbar_thumb
        };
        cx.fill_rounded_rect(RoundedRect::from_rect(thumb_rect, bar_w * 0.5), color);
    }
}

pub struct ScrollViewer<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    background: Option<Color>,
    scroll_step: f64,
    fixed_width: Option<f64>,
    fixed_height: Option<f64>,
    h_vis: ScrollBarVisibility,
    v_vis: ScrollBarVisibility,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollBarVisibility {
    #[default]
    Auto,
    Visible,
    Hidden,
    Disabled,
}

/// Scrollable viewport that clips its child and handles mouse-wheel + scrollbar dragging.
pub fn scroll_viewer<C: View>(child: C) -> ScrollViewer<C> {
    ScrollViewer {
        modifiers: Default::default(),
        child,
        background: None,
        scroll_step: 36.0,
        fixed_width: None,
        fixed_height: None,
        h_vis: ScrollBarVisibility::Disabled,
        v_vis: ScrollBarVisibility::Auto,
    }
}

impl<C: View> ScrollViewer<C> {
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn scroll_step(mut self, px_per_notch: f64) -> Self {
        self.scroll_step = px_per_notch;
        self
    }

    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Self {
        let (width, height) = (width.into(), height.into());
        self.fixed_width = Some(width);
        self.fixed_height = Some(height);
        self.hug_width()
    }

    pub fn height(mut self, height: impl Into<f64>) -> Self {
        let height = height.into();
        self.fixed_height = Some(height);
        self
    }

    pub fn horizontal(self) -> Self {
        self.horizontal_scrollbar(ScrollBarVisibility::Auto)
            .vertical_scrollbar(ScrollBarVisibility::Disabled)
    }
    pub fn both_axes(self) -> Self {
        self.horizontal_scrollbar(ScrollBarVisibility::Auto)
            .vertical_scrollbar(ScrollBarVisibility::Auto)
    }

    pub fn horizontal_scrollbar(mut self, vis: ScrollBarVisibility) -> Self {
        self.h_vis = vis;
        self
    }

    pub fn vertical_scrollbar(mut self, vis: ScrollBarVisibility) -> Self {
        self.v_vis = vis;
        self
    }
}

struct ScrollViewerWidget {
    background: Option<Color>,
    scroll_step: f64,
    fixed_width: Option<f64>,
    fixed_height: Option<f64>,
    h_vis: ScrollBarVisibility,
    v_vis: ScrollBarVisibility,
    offset_x: f64,
    offset_y: f64,
    content_size: Size,
    viewport_size: Size,
    scrollbar: VScrollbar,
}

impl<C: View> ScrollViewer<C> {
    common_modifiers!();
    common_width!();
}
impl<C: View> View for ScrollViewer<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.child.build(tree);
            tree.insert_widget(
                ScrollViewerWidget {
                    background: self.background,
                    scroll_step: self.scroll_step,
                    fixed_width: self.fixed_width,
                    fixed_height: self.fixed_height,
                    h_vis: self.h_vis,
                    v_vis: self.v_vis,
                    offset_x: 0.0,
                    offset_y: 0.0,
                    content_size: Size::ZERO,
                    viewport_size: Size::ZERO,
                    scrollbar: VScrollbar::default(),
                },
                smallvec![child_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl ScrollViewerWidget {
    fn max_scroll_y(&self) -> f64 {
        if self.v_vis == ScrollBarVisibility::Disabled {
            0.0
        } else {
            (self.content_size.height - self.viewport_size.height).max(0.0)
        }
    }

    fn max_scroll_x(&self) -> f64 {
        if self.h_vis == ScrollBarVisibility::Disabled {
            0.0
        } else {
            (self.content_size.width - self.viewport_size.width).max(0.0)
        }
    }
}

impl Widget for ScrollViewerWidget {
    fn scrolls_when_short(&self) -> bool {
        true
    }
    fn scroll_to_rect(&mut self, viewport: Rect, target: Rect) -> bool {
        fn delta(lo: f64, hi: f64, start: f64, end: f64) -> f64 {
            if start < lo {
                start - lo
            } else if end > hi {
                (end - hi).min(start - lo)
            } else {
                0.
            }
        }
        let old = (self.offset_x, self.offset_y);
        self.offset_x = (old.0 + delta(viewport.x0, viewport.x1, target.x0, target.x1))
            .clamp(0., self.max_scroll_x());
        self.offset_y = (old.1 + delta(viewport.y0, viewport.y1, target.y0, target.y1))
            .clamp(0., self.max_scroll_y());
        old != (self.offset_x, self.offset_y)
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn hit_test_overlay(&self, bounds: Rect, pos: Point) -> bool {
        matches!(
            self.v_vis,
            ScrollBarVisibility::Auto | ScrollBarVisibility::Visible
        ) && self
            .scrollbar
            .hit_track(bounds, pos, self.offset_y, self.content_size.height)
    }

    fn child_clip(&self, bounds: Rect, _child_index: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(bounds))
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::ScrollView,
        ))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let avail_w = if self.h_vis != ScrollBarVisibility::Disabled {
            f64::INFINITY
        } else {
            match self.fixed_width {
                Some(fw) => fw.min(constraints.max.width),
                None => constraints.max.width,
            }
        };
        let avail_h = if self.v_vis != ScrollBarVisibility::Disabled {
            f64::INFINITY
        } else {
            self.fixed_height.unwrap_or(constraints.max.height)
        };
        let child_constraints = BoxConstraints::loose(Size::new(avail_w, avail_h));
        let old_content_size = self.content_size;
        self.content_size = children
            .first()
            .map(|&c| cx.measure_child(c, child_constraints))
            .unwrap_or(Size::ZERO);

        if old_content_size != self.content_size {
            cx.request_paint();
        }
        let w = if let Some(fw) = self.fixed_width {
            fw.min(constraints.max.width)
        } else if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            self.content_size.width
        };
        let h = if let Some(fh) = self.fixed_height {
            fh.min(constraints.max.height)
        } else if constraints.max.height.is_finite() {
            constraints.max.height.min(self.content_size.height)
        } else {
            self.content_size.height
        };
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.viewport_size = bounds.size();
        self.offset_x = self.offset_x.clamp(0.0, self.max_scroll_x());
        self.offset_y = self.offset_y.clamp(0.0, self.max_scroll_y());

        // Pixel-align scroll offsets in physical pixels (MewUI does the same):
        // fractional DIP offsets make every glyph rasterize at subpixel positions,
        // exploding text-cache misses and blurring text while scrolling. Alignment is
        // a no-op visually at rest and a large cache-reuse win in motion.
        let dpi = cx.dpi_scale().max(0.01);
        self.offset_x = ((self.offset_x * dpi).round() / dpi).clamp(0.0, self.max_scroll_x());
        self.offset_y = ((self.offset_y * dpi).round() / dpi).clamp(0.0, self.max_scroll_y());

        if let Some(&child) = children.first() {
            let child_w = self.content_size.width.max(bounds.width());
            let child_h = self.content_size.height.max(bounds.height());
            cx.arrange_child(
                child,
                Rect::from_origin_size(
                    Point::new(bounds.x0 - self.offset_x, bounds.y0 - self.offset_y),
                    Size::new(child_w, child_h),
                ),
            );
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if let Some(bg) = self.background {
            cx.fill_rect(bounds, bg);
        }
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if matches!(
            self.v_vis,
            ScrollBarVisibility::Auto | ScrollBarVisibility::Visible
        ) {
            self.scrollbar
                .paint(cx, bounds, self.offset_y, self.content_size.height);
        }
        if matches!(
            self.h_vis,
            ScrollBarVisibility::Auto | ScrollBarVisibility::Visible
        ) {
            let max_x = self.max_scroll_x();
            if max_x > 0.5 || self.h_vis == ScrollBarVisibility::Visible {
                let track_w = (bounds.width() - 16.0).max(1.0);
                let ratio = (bounds.width() / self.content_size.width.max(1.0)).clamp(0.08, 1.0);
                let thumb_w = (track_w * ratio).max(20.0).min(track_w);
                let progress = if max_x > 0.0 {
                    (self.offset_x / max_x).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let thumb_x = bounds.x0 + 3.0 + (track_w - thumb_w) * progress;
                let thumb_rect = Rect::from_origin_size(
                    Point::new(thumb_x, bounds.y1 - 8.0),
                    Size::new(thumb_w, 5.0),
                );
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(thumb_rect, 2.5),
                    cx.theme().scrollbar_thumb,
                );
            }
        }
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.v_vis != ScrollBarVisibility::Disabled
            && self
                .scrollbar
                .hit_thumb(bounds, pos, self.offset_y, self.content_size.height)
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if self.v_vis != ScrollBarVisibility::Disabled {
            match self.scrollbar.handle_event(
                event,
                bounds,
                self.offset_y,
                self.content_size.height,
            ) {
                ScrollbarOutcome::Consumed(Some(next)) => {
                    if (next - self.offset_y).abs() > 0.01 {
                        self.offset_y = next;
                        cx.request_layout();
                    }
                    cx.request_paint();
                    return Propagation::Stop;
                }
                ScrollbarOutcome::Consumed(None) => {
                    cx.request_paint();
                    return Propagation::Stop;
                }
                ScrollbarOutcome::VisualChanged => {
                    cx.request_paint();
                }
                ScrollbarOutcome::Ignored => {}
            }
        }

        if let Some((dx, dy)) = event.scroll_delta(self.scroll_step) {
            let mut changed = false;
            let max_y = self.max_scroll_y();
            if max_y > 0.0 && dy.abs() > 0.01 {
                let next = (self.offset_y - dy).clamp(0.0, max_y);
                if (next - self.offset_y).abs() > 0.01 {
                    self.offset_y = next;
                    changed = true;
                }
            }
            let max_x = self.max_scroll_x();
            if max_x > 0.0 && dx.abs() > 0.01 {
                let next = (self.offset_x - dx).clamp(0.0, max_x);
                if (next - self.offset_x).abs() > 0.01 {
                    self.offset_x = next;
                    changed = true;
                }
            }
            if changed {
                cx.request_paint();
                cx.request_layout();
                return Propagation::Stop;
            }
        }
        Propagation::Continue
    }
}
