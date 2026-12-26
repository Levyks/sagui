use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{FxHashSet, RwSignal, signal, track_reads};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, NodeRef, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;

/// Reads and moves the position of a scroll view. Create one with [`scroll_handle`].
///
/// The handle is `Copy` and works before the view exists. It belongs to the component
/// that created it, like a signal, so it can outlive the view: a view that is removed and
/// built again with the same handle comes back at the same position.
///
/// Requests ([`set`](Self::set), [`scroll_to`](Self::scroll_to), ...) take effect at the
/// next layout, or at the first one if the view is not mounted yet. Each is carried out
/// once, the latest one wins, and scrolling by the user cancels one that is still
/// waiting. Positions are clamped to the content and rounded to whole device pixels.
///
/// Use one handle per view. If two views hold the same one, requests move both and
/// [`offset`](Self::offset) reports whichever moved last; they do not follow each other.
///
/// ```
/// use sagui_widgets::{scroll_handle, scroll_viewer, label, vstack};
/// let log = scroll_handle();
/// let view = vstack((
///     label(move || format!("at {}", log.offset().y)),
///     scroll_viewer(label("...")).scroll_handle(log),
/// ));
/// log.scroll_to_bottom();
/// ```
#[derive(Debug, Clone, Copy)]
pub struct ScrollHandle {
    offset: RwSignal<Point>,
    max: RwSignal<Point>,
    viewport: RwSignal<Size>,
    request: RwSignal<Request>,
    /// Id of the last request some view carried out, so a new view does not repeat it.
    done: RwSignal<u64>,
    at_end: RwSignal<bool>,
    unseen: RwSignal<usize>,
}

/// Creates a [`ScrollHandle`] at the top left.
pub fn scroll_handle() -> ScrollHandle {
    ScrollHandle {
        offset: signal(Point::ZERO),
        max: signal(Point::ZERO),
        viewport: signal(Size::ZERO),
        request: signal(Request::default()),
        done: signal(0),
        at_end: signal(true),
        unseen: signal(0),
    }
}

/// How many rows are below what the user has seen.
type Count = fn(&mut dyn Arrivals, &mut bool, usize, usize, bool) -> usize;

/// Set by [`ScrollHandle::unseen`], so that an application that never asks
/// links none of the counting.
static COUNT: OnceLock<Count> = OnceLock::new();

/// The rows of a data widget, as far as counting new ones goes.
pub(crate) trait Arrivals {
    /// Remembers these rows, the newest first.
    fn mark(&mut self, rows: &[usize]);
    /// How many rows are at or before the newest remembered one that is still
    /// there. `None` when none is.
    fn through(&self) -> Option<usize>;
}

/// `seen` is the last row in sight.
fn count(
    rows: &mut dyn Arrivals,
    marked: &mut bool,
    len: usize,
    seen: usize,
    at_end: bool,
) -> usize {
    let known = if *marked { rows.through() } else { None };
    // What was there when the view first showed rows is not new.
    let through = if at_end || !*marked {
        len
    } else {
        known.unwrap_or(0).max(seen + 1).min(len)
    };
    // Only when it advances: a filter that hides the newest rows seen must not
    // make them new again.
    if at_end || known.is_none_or(|known| through > known) {
        let last = through - 1;
        // Some way back, in case rows are removed: one of these survives.
        let mut marks = vec![last];
        let mut back = 1;
        while back <= last {
            marks.push(last - back);
            back *= 2;
        }
        marks.push(0);
        rows.mark(&marks);
    }
    *marked = true;
    len - through
}

#[derive(Default)]
struct Request {
    id: u64,
    target: Option<Target>,
}

#[derive(Clone)]
enum Target {
    Offset(Point),
    Top,
    Bottom,
    View(NodeRef),
    Key(Rc<dyn Any>, &'static str),
}

impl ScrollHandle {
    /// Where the view is, in DIPs from the top left of the content. Tracked.
    pub fn offset(self) -> Point {
        self.offset.get()
    }

    /// The farthest the view can scroll: content size minus viewport size. Tracked.
    pub fn max_offset(self) -> Point {
        self.max.get()
    }

    /// The size of the part in sight at the last layout, without scroll bars.
    /// Zero before the first one. Tracked.
    ///
    /// ```
    /// # use sagui_widgets::scroll_handle;
    /// let log = scroll_handle();
    /// let lines = move || (log.viewport().height / 20.0).floor();
    /// ```
    pub fn viewport(self) -> Size {
        self.viewport.get()
    }

    /// Scrolls to `offset`. `f64::INFINITY` means the end of that axis.
    pub fn set(self, offset: Point) {
        self.ask(Target::Offset(offset));
    }

    /// Scrolls to the top, keeping the horizontal position.
    pub fn scroll_to_top(self) {
        self.ask(Target::Top);
    }

    /// Whether the view is at the end of its content: the bottom, or the right
    /// end of a horizontal list. Tracked.
    ///
    /// ```
    /// use sagui_widgets::{label, scroll_handle};
    /// let log = scroll_handle();
    /// let status = label(move || {
    ///     let state = if log.at_end() { "Live" } else { "Paused" };
    ///     state.to_string()
    /// });
    /// ```
    pub fn at_end(self) -> bool {
        self.at_end.get()
    }

    /// The number of rows of a list, table or virtual list that arrived below
    /// what the user has seen: 0 at the end, and fewer as they scroll down.
    /// Rows removed from the front at the same time do not disturb it. Tracked.
    ///
    /// Rows are told apart by their key, so a virtual list of a count without
    /// `key` cannot see rows that were dropped from the front. In a sorted or
    /// grouped table it counts the rows below the last one seen.
    ///
    /// ```
    /// use sagui_widgets::{button, scroll_handle};
    /// let log = scroll_handle();
    /// let jump = button(move || format!("{} new messages", log.unseen()))
    ///     .on_click(move || log.scroll_to_bottom());
    /// ```
    pub fn unseen(self) -> usize {
        COUNT.get_or_init(|| count);
        self.unseen.get()
    }

    /// Scrolls to the current end, keeping the horizontal position. It does not stick
    /// there when more content arrives later, unless the widget has `follow_end`,
    /// which this makes follow again.
    pub fn scroll_to_bottom(self) {
        self.ask(Target::Bottom);
    }

    /// Scrolls as little as needed to show the view bound to `target`, which must be
    /// inside the scroll view. If it is not there yet, this waits for it. Only this view
    /// scrolls: scroll views around it stay where they are.
    pub fn scroll_to(self, target: &NodeRef) {
        self.ask(Target::View(target.clone()));
    }

    /// Scrolls to the row with `key` in a data widget that holds this handle, waiting
    /// for the row to exist. A plain scroll view has no keys and ignores it. `K` must be
    /// the widget's key type exactly (`&str` is not `String`); debug builds warn if not.
    pub fn scroll_to_key<K: 'static>(self, key: K) {
        self.ask(Target::Key(Rc::new(key), std::any::type_name::<K>()));
    }

    fn ask(self, target: Target) {
        self.request.update(|request| {
            request.id += 1;
            request.target = Some(target);
        });
    }
}

/// A target that only the widget holding the content can place.
pub(crate) enum Reveal<'a> {
    View(&'a NodeRef),
    /// The key given to [`ScrollHandle::scroll_to_key`]. Only data widgets have keys.
    Key(#[allow(dead_code)] RowKey<'a>),
}

/// A requested row key, not yet known to have the widget's key type.
pub(crate) struct RowKey<'a> {
    key: &'a dyn Any,
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    given: &'static str,
    warned: &'a mut bool,
}

impl<'a> RowKey<'a> {
    /// The key as `K`. Warns once per request in debug builds if it is something else.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn get<K: 'static>(self) -> Option<&'a K> {
        let key = self.key.downcast_ref::<K>();
        if key.is_none() && !std::mem::replace(self.warned, true) {
            #[cfg(debug_assertions)]
            eprintln!(
                "sagui: `scroll_to_key` was given a `{}`, but the rows are keyed by `{}`.",
                self.given,
                std::any::type_name::<K>()
            );
        }
        key
    }
}

/// The offset that shows `target` with the least movement, given both in window coordinates.
pub(crate) fn reveal_offset(offset: Point, viewport: Rect, target: Rect) -> Point {
    fn delta(lo: f64, hi: f64, start: f64, end: f64) -> f64 {
        // A target that covers the viewport is as much in sight as it can be.
        if start <= lo && end >= hi {
            0.
        } else if start < lo {
            start - lo
        } else if end > hi {
            (end - hi).min(start - lo)
        } else {
            0.
        }
    }
    Point::new(
        offset.x + delta(viewport.x0, viewport.x1, target.x0, target.x1),
        offset.y + delta(viewport.y0, viewport.y1, target.y0, target.y1),
    )
}

/// The side of a [`ScrollHandle`] that a scrolling widget keeps. Every widget that scrolls
/// and accepts a handle uses it in the same order:
///
/// 1. `poll` from `update_reactive`, so a request wakes the widget.
/// 2. In `arrange`: `restore`, clamp the offset, place the content, then `requested`
///    (place the content again if the offset changed) and `publish`.
/// 3. `user_scrolled` when input moves the content.
#[derive(Default)]
pub(crate) struct ScrollLink {
    handle: Option<ScrollHandle>,
    seen: u64,
    pending: Option<Target>,
    restored: bool,
    published: Option<(Point, Point)>,
    /// The waiting key was already reported as having the wrong type.
    warned: bool,
    /// The end is along x.
    sideways: bool,
    /// The widget was asked to stay at the end.
    follows: bool,
    /// And the user has not left it.
    following: bool,
    /// Rows were remembered for [`Arrivals`].
    marked: bool,
}

impl ScrollLink {
    pub(crate) fn new(handle: Option<ScrollHandle>) -> Self {
        Self {
            handle,
            seen: handle.map_or(0, |h| h.done.get_untracked()),
            ..Self::default()
        }
    }

    pub(crate) fn sideways(&mut self, sideways: bool) {
        self.sideways = sideways;
    }

    /// Stays at the end while content arrives.
    pub(crate) fn follow_end(&mut self) {
        self.follows = true;
        self.following = self.handle.is_none_or(|h| h.at_end.get_untracked());
    }

    /// Whether the widget should put itself at the end at this layout.
    pub(crate) fn following(&self) -> bool {
        self.follows && self.following
    }

    fn ends(&self, offset: Point, max: Point) -> bool {
        if self.sideways {
            offset.x >= max.x - 0.5
        } else {
            offset.y >= max.y - 0.5
        }
    }

    /// The view was moved on purpose: it follows if that was to the end.
    pub(crate) fn moved(&mut self, offset: Point, max: Point) {
        self.following = self.ends(offset, max);
    }

    /// There are no rows: nothing is left to read or to count.
    pub(crate) fn emptied(&mut self) {
        self.following = true;
        self.marked = false;
        self.published = None;
        if let Some(handle) = self.handle {
            handle.at_end.set_if_changed(true);
            handle.unseen.set_if_changed(0);
        }
    }

    /// Counts new rows for [`ScrollHandle::unseen`]. Call after `publish`, with
    /// the last row in sight.
    pub(crate) fn arrivals(&mut self, rows: &mut dyn Arrivals, len: usize, seen: usize) {
        let (Some(count), Some(handle), Some((offset, max))) =
            (COUNT.get(), self.handle, self.published)
        else {
            return;
        };
        if len > 0 {
            let at_end = self.ends(offset, max);
            let unseen = count(rows, &mut self.marked, len, seen.min(len - 1), at_end);
            handle.unseen.set_if_changed(unseen);
        }
    }

    /// Picks up a new request. Returns whether there is one, and what to subscribe to.
    pub(crate) fn poll(&mut self) -> (bool, FxHashSet<SignalId>) {
        track_reads(|| {
            let Some(handle) = self.handle else {
                return false;
            };
            handle.request.with(|request| {
                if request.id == self.seen {
                    return false;
                }
                self.seen = request.id;
                self.pending = request.target.clone();
                self.warned = false;
                true
            })
        })
    }

    /// On the first layout, takes the position the handle remembers. Returns whether
    /// this was that layout.
    pub(crate) fn restore(&mut self, offset: &mut Point) -> bool {
        let first = !std::mem::replace(&mut self.restored, true);
        if first && let Some(handle) = self.handle {
            *offset = handle.offset.get_untracked();
            self.following = handle.at_end.get_untracked();
        }
        first
    }

    /// Undoes `restore` when the content of that first layout is about to change, so the
    /// position is not clamped against something that will not be painted.
    pub(crate) fn restore_again(&mut self) {
        self.restored = false;
    }

    /// The unclamped offset a waiting request asks for. `resolve` places a view or a key
    /// and returns `None` while it does not exist, which keeps the request waiting.
    pub(crate) fn requested(
        &mut self,
        offset: Point,
        max: Point,
        resolve: impl FnOnce(Reveal<'_>) -> Option<Point>,
    ) -> Option<Point> {
        let next = match self.pending.as_ref()? {
            Target::Offset(to) => Point::new(
                if to.x.is_nan() { offset.x } else { to.x },
                if to.y.is_nan() { offset.y } else { to.y },
            ),
            Target::Top => Point::new(offset.x, 0.),
            Target::Bottom => Point::new(offset.x, max.y),
            Target::View(node) => resolve(Reveal::View(node))?,
            Target::Key(key, given) => resolve(Reveal::Key(RowKey {
                key: key.as_ref(),
                given,
                warned: &mut self.warned,
            }))?,
        };
        self.finish();
        self.moved(next, max);
        Some(next)
    }

    fn finish(&mut self) {
        self.pending = None;
        if let Some(handle) = self.handle {
            handle.done.set_if_changed(self.seen);
        }
    }

    /// Tells the handle where the view is. Only writes when this view moved or resized, so
    /// an idle window stays idle and two views never answer each other.
    pub(crate) fn publish(&mut self, offset: Point, max: Point) {
        // With everything in sight there is no place to lose.
        let along = if self.sideways { max.x } else { max.y };
        if along <= 0.5 {
            self.following = true;
        }
        let Some(handle) = self.handle else {
            return;
        };
        if self.published.replace((offset, max)) != Some((offset, max)) {
            handle.offset.set_if_changed(offset);
            handle.max.set_if_changed(max);
            handle.at_end.set_if_changed(self.ends(offset, max));
        }
    }

    pub(crate) fn publish_viewport(&self, size: Size) {
        if let Some(handle) = self.handle {
            handle.viewport.set_if_changed(size);
        }
    }

    pub(crate) fn user_scrolled(&mut self, offset: Point, max: Point) {
        if self.pending.is_some() {
            self.finish();
        }
        self.moved(offset, max);
        self.publish(offset, max);
    }
}

/// Axis a [`Scrollbar`] scrolls along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ScrollAxis {
    #[default]
    Vertical,
    Horizontal,
}

/// Reusable scrollbar state + hit-testing + painting shared by `ScrollViewer`,
/// `List`, `Tree`, `Table`, and the multi-line text boxes.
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
    /// How far from the edge a thumb was painted under the pointer, for a theme
    /// with one wider than [`Scrollbar::HIT_WIDTH`].
    reach: Cell<f64>,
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
                pos.x >= track_bounds.x1 - self.breadth()
                    && pos.x <= track_bounds.x1
                    && pos.y >= track_bounds.y0
                    && pos.y <= track_bounds.y1
            }
            ScrollAxis::Horizontal => {
                pos.y >= track_bounds.y1 - self.breadth()
                    && pos.y <= track_bounds.y1
                    && pos.x >= track_bounds.x0
                    && pos.x <= track_bounds.x1
            }
        }
    }

    /// The width along the edge that belongs to the bar.
    pub(crate) fn breadth(&self) -> f64 {
        Self::HIT_WIDTH.max(self.reach.get())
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
        let theme = cx.theme();
        // Thin at rest so it covers as little content as it can; twice as wide
        // under the pointer so it is easy to grab.
        let sizes = theme.scrollbar;
        let bar_w = f64::from(if self.dragging || self.hovered {
            sizes.hover_width
        } else {
            sizes.width
        });
        let margin = f64::from(sizes.width) * 0.5;
        self.reach.set(f64::from(sizes.hover_width) + margin);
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
            theme.colors.muted
        } else {
            theme.colors.scrollbar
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
    handle: Option<ScrollHandle>,
    overlay: bool,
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
///
/// While a scrollbar is shown, the content gets the width (or height) beside it, so
/// nothing lies under it. See [`overlay_scrollbars`](ScrollViewer::overlay_scrollbars).
///
/// A control focused by keyboard or assistive technology is scrolled into view; one
/// clicked is left where it is.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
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
        handle: None,
        overlay: false,
    }
}

impl<C: View> ScrollViewer<C> {
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    /// Lets the app read and move the position. See [`ScrollHandle`].
    pub fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.handle = Some(handle);
        self
    }

    /// Draws the scrollbars over the content, which then takes the whole view. For
    /// pictures and other content that runs to the edges. Default `false`.
    pub fn overlay_scrollbars(mut self, overlay: bool) -> Self {
        self.overlay = overlay;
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
    offset: Point,
    link: ScrollLink,
    /// Device pixels per DIP at the last layout.
    dpi: f64,
    content_size: Size,
    /// The part of the view beside the bars.
    viewport_size: Size,
    overlay: bool,
    /// Room set aside for the bars: the width of the vertical one and the height of
    /// the horizontal one.
    room: Size,
    scrollbar: VScrollbar,
    h_scrollbar: Scrollbar,
}

impl<C: View> ScrollViewer<C> {
    common_modifiers!();
    common_width!();
}
impl<C: View> View for ScrollViewer<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let child_id = self.child.build(tree);
        place(
            tree,
            ScrollViewerWidget {
                background: self.background,
                scroll_step: self.scroll_step,
                fixed_width: self.fixed_width,
                fixed_height: self.fixed_height,
                h_vis: self.h_vis,
                v_vis: self.v_vis,
                offset: Point::ZERO,
                dpi: 1.0,
                link: ScrollLink::new(self.handle),
                content_size: Size::ZERO,
                viewport_size: Size::ZERO,
                overlay: self.overlay,
                room: Size::ZERO,
                scrollbar: VScrollbar::default(),
                h_scrollbar: Scrollbar::horizontal(),
            },
            child_id,
            modifiers,
        )
    }
}

/// Once, not for every type of child.
#[inline(never)]
fn place(
    tree: &mut UiTree,
    widget: ScrollViewerWidget,
    child: NodeId,
    modifiers: sagui_core::tree::Modifiers,
) -> NodeId {
    let id = tree.insert_widget(widget, smallvec![child]);
    modifiers.apply(tree, id)
}

impl ScrollViewerWidget {
    /// Moves to `next`, as the user's doing. `false` if that is where it is.
    fn scroll_by_user(&mut self, cx: &mut Cx<'_>, next: Point) -> bool {
        let next = self.clamped(next);
        if (next.x - self.offset.x).abs() < 0.01 && (next.y - self.offset.y).abs() < 0.01 {
            return false;
        }
        self.offset = next;
        self.link
            .user_scrolled(self.snapped(self.offset), self.end());
        cx.request_paint();
        cx.request_layout();
        true
    }

    fn scroll_by_key(&mut self, cx: &mut Cx<'_>, key: Key) -> bool {
        let step = self.scroll_step;
        let max = self.max_offset();
        // A page keeps a line of what was there.
        let page = (self.viewport_size.height - step).max(step);
        let Point { x, y } = self.offset;
        // Home, End and the pages go along the only way there is.
        let across = max.y <= 0.0;
        let next = match key {
            Key::Up => Point::new(x, y - step),
            Key::Down => Point::new(x, y + step),
            Key::Left => Point::new(x - step, y),
            Key::Right => Point::new(x + step, y),
            Key::PageUp if across => Point::new(x - self.viewport_size.width + step, y),
            Key::PageDown if across => Point::new(x + self.viewport_size.width - step, y),
            Key::PageUp => Point::new(x, y - page),
            Key::PageDown => Point::new(x, y + page),
            Key::Home if across => Point::new(0.0, y),
            Key::End if across => Point::new(max.x, y),
            Key::Home => Point::new(x, 0.0),
            Key::End => Point::new(x, max.y),
            _ => return false,
        };
        self.scroll_by_user(cx, next)
    }

    fn max_offset(&self) -> Point {
        let max = |vis, content: f64, viewport: f64| {
            if vis == ScrollBarVisibility::Disabled {
                0.0
            } else {
                (content - viewport).max(0.0)
            }
        };
        Point::new(
            max(
                self.h_vis,
                self.content_size.width,
                self.viewport_size.width,
            ),
            max(
                self.v_vis,
                self.content_size.height,
                self.viewport_size.height,
            ),
        )
    }

    fn clamped(&self, offset: Point) -> Point {
        let max = self.max_offset();
        Point::new(offset.x.clamp(0.0, max.x), offset.y.clamp(0.0, max.y))
    }

    // Offsets land on whole physical pixels (MewUI does the same): fractional ones make
    // every glyph rasterize at subpixel positions, exploding text-cache misses and
    // blurring text while scrolling.
    fn snapped(&self, offset: Point) -> Point {
        let offset = self.clamped(offset);
        self.clamped(Point::new(
            (offset.x * self.dpi).round() / self.dpi,
            (offset.y * self.dpi).round() / self.dpi,
        ))
    }

    /// The end as a position the view can be at, so "offset equals maximum" means the end.
    fn end(&self) -> Point {
        self.snapped(self.max_offset())
    }

    /// Track and content length of each scrollbar that is drawn, vertical first. With
    /// both, each track stops short of the corner; shortening the content by the same
    /// amount keeps the range.
    fn tracks(&self, bounds: Rect) -> [Option<(Rect, f64)>; 2] {
        let max = self.max_offset();
        let shown = |vis, max: f64| match vis {
            ScrollBarVisibility::Auto => max > 0.5,
            ScrollBarVisibility::Visible => true,
            _ => false,
        };
        let (v, h) = (shown(self.v_vis, max.y), shown(self.h_vis, max.x));
        let corner = if v && h {
            self.scrollbar.breadth()
        } else {
            0.0
        };
        // The thumb works from its track's length, so the content is given as that
        // much more than the range.
        [
            v.then(|| {
                let track = Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1 - corner);
                (track, track.height() + max.y)
            }),
            h.then(|| {
                let track = Rect::new(bounds.x0, bounds.y0, bounds.x1 - corner, bounds.y1);
                (track, track.width() + max.x)
            }),
        ]
    }

    /// Whether `pos` is on a scrollbar, or only on its thumb.
    fn on_scrollbar(&self, bounds: Rect, pos: Point, thumb: bool) -> bool {
        let [v, h] = self.tracks(bounds);
        let on = |bar: &Scrollbar, track: Option<(Rect, f64)>, scroll: f64| {
            track.is_some_and(|(track, content)| {
                if thumb {
                    bar.hit_thumb(track, pos, scroll, content)
                } else {
                    bar.hit_track(track, pos, scroll, content)
                }
            })
        };
        on(&self.scrollbar, v, self.offset.y) || on(&self.h_scrollbar, h, self.offset.x)
    }

    /// The room the bars need for `content` in a view of `limit`, when `room` is
    /// what was set aside while measuring it.
    fn needed(&self, content: Size, limit: Size, room: Size, gutter: f64) -> Size {
        let bar = |vis, content: f64, view: f64| {
            let shown = match vis {
                ScrollBarVisibility::Visible => true,
                ScrollBarVisibility::Auto => content > view + 0.5,
                _ => false,
            };
            if shown { gutter } else { 0.0 }
        };
        Size::new(
            bar(self.v_vis, content.height, limit.height - room.height),
            bar(self.h_vis, content.width, limit.width - room.width),
        )
    }

    /// Measures the content for a view of at most `limit`, beside the bars it needs.
    fn fit(&mut self, cx: &mut TreeLayoutCx<'_>, child: NodeId, limit: Size) {
        let gutter = if self.overlay {
            0.0
        } else {
            crate::chrome::scrollbar_gutter(cx.theme())
        };
        let h = self.h_vis != ScrollBarVisibility::Disabled;
        let v = self.v_vis != ScrollBarVisibility::Disabled;
        let mut measure = |room: Size| {
            let available = |scrolls, limit: f64, room: f64| {
                if scrolls {
                    f64::INFINITY
                } else {
                    (limit - room).max(0.0)
                }
            };
            let size = Size::new(
                available(h, limit.width, room.width),
                available(v, limit.height, room.height),
            );
            cx.measure_child(child, BoxConstraints::loose(size))
        };
        if h && v {
            // The content does not depend on the room. One bar can call for the other.
            let content = measure(Size::ZERO);
            let mut room = self.needed(content, limit, Size::ZERO, gutter);
            room = self.needed(content, limit, room, gutter);
            self.content_size = content;
            self.room = room;
            return;
        }
        // Try with the bar first: while content overflows, as it does whenever it
        // is scrolled, it is then measured once and at one width.
        let most = |vis, limit: f64| {
            let possible = match vis {
                ScrollBarVisibility::Visible => true,
                ScrollBarVisibility::Auto => limit.is_finite(),
                _ => false,
            };
            if possible { gutter } else { 0.0 }
        };
        let mut room = Size::new(
            most(self.v_vis, limit.height),
            most(self.h_vis, limit.width),
        );
        let mut content = measure(room);
        let need = self.needed(content, limit, room, gutter);
        if need != room {
            content = measure(need);
            let again = self.needed(content, limit, need, gutter);
            // The bar stays if it is needed either with its room or without, so that
            // content that overflows only without it does not flip between the two.
            room = Size::new(need.width.max(again.width), need.height.max(again.height));
            if room != need {
                content = measure(room);
            }
        }
        self.content_size = content;
        self.room = room;
    }

    /// The part of `bounds` beside the bars.
    fn beside_bars(&self, bounds: Rect) -> Rect {
        Rect::new(
            bounds.x0,
            bounds.y0,
            (bounds.x1 - self.room.width).max(bounds.x0),
            (bounds.y1 - self.room.height).max(bounds.y0),
        )
    }

    fn place_content(&self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&child) = children.first() {
            let view = self.beside_bars(bounds);
            let size = Size::new(
                self.content_size.width.max(view.width()),
                self.content_size.height.max(view.height()),
            );
            let origin = Point::new(bounds.x0 - self.offset.x, bounds.y0 - self.offset.y);
            cx.arrange_child(child, Rect::from_origin_size(origin, size));
        }
    }
}

impl Widget for ScrollViewerWidget {
    fn keeps_focus_on_press(&self, pos: Point, bounds: Rect) -> bool {
        self.on_scrollbar(bounds, pos, false)
    }
    fn scrolls_when_short(&self) -> bool {
        true
    }
    fn scroll_to_rect(&mut self, viewport: Rect, target: Rect) -> bool {
        let old = self.offset;
        let view = Rect::from_origin_size(viewport.origin(), self.viewport_size);
        self.offset = self.clamped(reveal_offset(old, view, target));
        old != self.offset
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.link.poll()
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn hit_test_overlay(&self, bounds: Rect, pos: Point) -> bool {
        self.on_scrollbar(bounds, pos, false)
    }

    fn child_clip(&self, bounds: Rect, _child_index: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(bounds))
    }

    fn focus_to_scroll(&self) -> bool {
        let max = self.max_offset();
        max.x > 0.5 || max.y > 0.5
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::ScrollView);
        let (at, max) = (self.offset, self.max_offset());
        if max.x > 0.5 {
            node.set_scroll_x(at.x);
            node.set_scroll_x_min(0.0);
            node.set_scroll_x_max(max.x);
        }
        if max.y > 0.5 {
            node.set_scroll_y(at.y);
            node.set_scroll_y_min(0.0);
            node.set_scroll_y_max(max.y);
        }
        for (action, can) in [
            (Action::ScrollUp, at.y > 0.5),
            (Action::ScrollDown, at.y < max.y - 0.5),
            (Action::ScrollLeft, at.x > 0.5),
            (Action::ScrollRight, at.x < max.x - 0.5),
        ] {
            if can {
                node.add_action(action);
            }
        }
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
        use sagui_core::accesskit::Action;
        let key = match req.action {
            Action::ScrollUp => Key::PageUp,
            Action::ScrollDown => Key::PageDown,
            Action::ScrollLeft => Key::Left,
            Action::ScrollRight => Key::Right,
            _ => return,
        };
        self.scroll_by_key(cx, key);
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let limit = Size::new(
            self.fixed_width
                .map_or(constraints.max.width, |w| w.min(constraints.max.width)),
            self.fixed_height
                .map_or(constraints.max.height, |h| h.min(constraints.max.height)),
        );
        let old_content_size = self.content_size;
        match children.first() {
            Some(&child) => self.fit(cx, child, limit),
            None => (self.content_size, self.room) = (Size::ZERO, Size::ZERO),
        }

        if old_content_size != self.content_size {
            cx.request_paint();
        }
        // A view that takes the size of its content has the bar's room on top.
        let w = if let Some(fw) = self.fixed_width {
            fw.min(constraints.max.width)
        } else if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            self.content_size.width + self.room.width
        };
        let h = if let Some(fh) = self.fixed_height {
            fh.min(constraints.max.height)
        } else {
            constraints
                .max
                .height
                .min(self.content_size.height + self.room.height)
        };
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let before = self.offset;
        self.dpi = cx.dpi_scale().max(0.01);
        // Given another size than it was measured for, the view may gain or lose a bar.
        if let Some(&child) = children.first() {
            let gutter = if self.overlay {
                0.0
            } else {
                crate::chrome::scrollbar_gutter(cx.theme())
            };
            let size = bounds.size();
            if self.needed(self.content_size, size, self.room, gutter) != self.room {
                self.fit(cx, child, size);
            }
        }
        let view = self.beside_bars(bounds);
        self.viewport_size = view.size();
        let first = self.link.restore(&mut self.offset);
        self.offset = self.snapped(self.offset);
        self.place_content(cx, children, bounds);
        if first && cx.second_pass_requested() {
            // Content still being built. Decide in the pass that gets painted.
            self.link.restore_again();
            return;
        }

        // A request is resolved after placing the content: a view's position is only
        // known then.
        let (offset, max) = (self.offset, self.end());
        let next = self.link.requested(offset, max, |reveal| match reveal {
            Reveal::View(node) => cx
                .descendant_bounds(node)
                .map(|target| reveal_offset(offset, view, target)),
            Reveal::Key(_) => None,
        });
        if let Some(next) = next {
            self.offset = self.snapped(next);
            if self.offset != offset {
                self.place_content(cx, children, bounds);
            }
        }
        if self.offset != before {
            // The scrollbar thumb is this node's own ink.
            cx.request_paint();
        }
        self.link.publish(self.offset, max);
        self.link.publish_viewport(self.viewport_size);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if let Some(bg) = self.background {
            cx.fill_rect(bounds, bg);
        }
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            // Inside its own edge: around it may be clipped away.
            let theme = cx.theme();
            let width = f64::from(theme.button.focus_width);
            let radius = theme.floating.row_radius;
            crate::chrome::focus_ring(cx, bounds.inset(-width), radius);
        }
        let [v, h] = self.tracks(bounds);
        if let Some((track, content)) = v {
            self.scrollbar.paint(cx, track, self.offset.y, content);
        }
        if let Some((track, content)) = h {
            self.h_scrollbar.paint(cx, track, self.offset.x, content);
        }
    }

    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        let max = self.max_offset();
        sagui_core::tree::TouchInfo::scrolls(bounds, max.x > 0.5, max.y > 0.5)
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.on_scrollbar(bounds, pos, true)
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        // Keys that nothing inside had a use for.
        if let Event::KeyDown { key, modifiers } = *event
            && modifiers.is_empty()
            && !state.contains(NodeFlags::DISABLED)
            && self.scroll_by_key(cx, key)
        {
            return Propagation::Stop;
        }
        // Near an edge of a drag: move toward it, leaving the bars out of the viewport.
        let viewport = Rect::from_origin_size(bounds.origin(), self.viewport_size);
        if let Some(next) = event.drag_scroll(viewport, self.offset, self.max_offset()) {
            if next != self.offset {
                self.offset = next;
                self.link
                    .user_scrolled(self.snapped(self.offset), self.end());
                cx.request_paint();
                cx.request_layout();
            }
            return Propagation::Stop;
        }

        let tracks = self.tracks(bounds);
        for (vertical, track) in [true, false].into_iter().zip(tracks) {
            // A bar that went away still has to drop its hover and drag.
            let (track, content) = track.unwrap_or((bounds, 0.0));
            let (bar, scroll) = if vertical {
                (&mut self.scrollbar, self.offset.y)
            } else {
                (&mut self.h_scrollbar, self.offset.x)
            };
            match bar.handle_event(event, track, scroll, content) {
                ScrollbarOutcome::Consumed(next) => {
                    if matches!(event, Event::PointerDown { .. }) {
                        cx.keep_pointer();
                    }
                    if let Some(next) = next
                        && (next - scroll).abs() > 0.01
                    {
                        if vertical {
                            self.offset.y = next;
                        } else {
                            self.offset.x = next;
                        }
                        self.link
                            .user_scrolled(self.snapped(self.offset), self.end());
                        cx.request_layout();
                    }
                    cx.request_paint();
                    return Propagation::Stop;
                }
                ScrollbarOutcome::VisualChanged => cx.request_paint(),
                ScrollbarOutcome::Ignored => {}
            }
        }

        if let Some((dx, dy)) = event.scroll_delta(self.scroll_step) {
            let max = self.max_offset();
            let next = self.clamped(Point::new(self.offset.x - dx, self.offset.y - dy));
            // The end it can be at may be less than a pixel short of the maximum. That
            // rest is nothing to scroll: what is around takes over, or the pull shows.
            let end = self.end();
            let next = Point::new(next.x.min(end.x), next.y.min(end.y));
            let mut changed = false;
            if max.y > 0.0 && dy.abs() > 0.01 && (next.y - self.offset.y).abs() > 0.01 {
                self.offset.y = next.y;
                changed = true;
            }
            if max.x > 0.0 && dx.abs() > 0.01 && (next.x - self.offset.x).abs() > 0.01 {
                self.offset.x = next.x;
                changed = true;
            }
            if changed {
                self.link
                    .user_scrolled(self.snapped(self.offset), self.end());
                cx.request_paint();
                cx.request_layout();
                return Propagation::Stop;
            }
        }
        Propagation::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_of_the_wrong_type_is_reported_and_keeps_waiting() {
        let handle = scroll_handle();
        let mut link = ScrollLink::new(Some(handle));
        let ask = |link: &mut ScrollLink| {
            link.requested(Point::ZERO, Point::ZERO, |reveal| match reveal {
                Reveal::Key(key) => key.get::<String>().map(|_| Point::new(0., 7.)),
                Reveal::View(_) => None,
            })
        };
        handle.scroll_to_key("a");
        assert!(link.poll().0);
        assert_eq!(ask(&mut link), None);
        assert!(link.warned);
        handle.scroll_to_key(String::from("a"));
        assert!(link.poll().0);
        assert!(!link.warned);
        assert_eq!(ask(&mut link), Some(Point::new(0., 7.)));
        assert!(!link.warned);
    }
}
