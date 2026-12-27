//! A viewport over many items that builds only the ones in sight, shared by
//! `list`, `virtual_list`, `virtual_grid` and dropdowns.
//!
//! It knows positions and sizes, never items: the owner answers questions about
//! them through [`RowViews`]. All lengths are along the scrolling axis ("main")
//! or across it ("cross"), so vertical and horizontal share the arithmetic.

use crate::scroll::{
    Arrivals, Reveal, RowKey, ScrollHandle, ScrollLink, Scrollbar, ScrollbarOutcome, reveal_offset,
};
use rustc_hash::FxHashSet;
use sagui_core::held::BoxFn;
use sagui_core::{
    event::{Event, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    id::{NodeId, SignalId},
    render::PaintCx,
    tree::{Cx, TreeLayoutCx},
};
use std::ops::Range;

/// Lines built beyond each end of the visible ones.
const OVERSCAN: usize = 2;

/// A built item view, and how to tell it that its item may have changed.
pub(crate) struct Built {
    pub node: NodeId,
    pub touch: Option<BoxFn<dyn Fn()>>,
}

/// What the viewport needs to know about the items.
pub(crate) trait RowViews {
    /// The identity of an item. A built view stays with it while it is in sight.
    fn id(&self, item: usize) -> u64;
    /// These two in sight have the same identity. Both are shown.
    fn repeated(&self, _first: usize, _second: usize) {}
    /// Builds the view of an item. `None` for items the owner paints itself.
    fn mount(&mut self, item: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built>;
    /// The item a [`ScrollHandle::scroll_to_key`] request means.
    fn find(&self, _key: RowKey<'_>) -> Option<usize> {
        None
    }
    /// Remembers the identity of these items: with `newest`, for counting new
    /// rows (see [`Arrivals::mark`]), else for holding the view in place.
    fn hold(&mut self, _newest: bool, _items: &[usize]) {}
    /// The first of those still there: which, and its place now. With `newest`,
    /// the answer of [`Arrivals::through`] instead of the place.
    fn held(&self, _newest: bool) -> Option<(usize, usize)> {
        None
    }
}

struct Newest<'a>(&'a mut dyn RowViews);

impl Arrivals for Newest<'_> {
    fn mark(&mut self, rows: &[usize]) {
        self.0.hold(true, rows);
    }

    fn through(&self) -> Option<usize> {
        self.0.held(true).map(|(_, through)| through)
    }
}

/// The length of each line, without headers.
enum Extents {
    Uniform(f64),
    /// One size per line (NaN until measured) and their running sums.
    Sizes {
        sizes: Vec<f64>,
        /// `prefix[i]` is the length before line `i`; valid up to `valid`.
        prefix: Vec<f64>,
        valid: usize,
        estimate: f64,
    },
}

impl Extents {
    fn size(&self, line: usize) -> f64 {
        match self {
            Self::Uniform(size) => *size,
            Self::Sizes {
                sizes, estimate, ..
            } => {
                let size = sizes.get(line).copied().unwrap_or(*estimate);
                if size.is_nan() { *estimate } else { size }
            }
        }
    }

    fn before(&self, line: usize) -> f64 {
        match self {
            Self::Uniform(size) => line as f64 * size,
            Self::Sizes { prefix, .. } => prefix
                .get(line.min(prefix.len().saturating_sub(1)))
                .copied()
                .unwrap_or(0.),
        }
    }

    /// Brings the running sums up to date.
    fn settle(&mut self) {
        let Self::Sizes {
            sizes,
            prefix,
            valid,
            estimate,
        } = self
        else {
            return;
        };
        prefix.resize(sizes.len() + 1, 0.);
        for line in *valid..sizes.len() {
            let size = sizes[line];
            prefix[line + 1] = prefix[line] + if size.is_nan() { *estimate } else { size };
        }
        *valid = sizes.len();
    }
}

struct Slot {
    node: NodeId,
    touch: Option<BoxFn<dyn Fn()>>,
}

pub(crate) struct VirtualRows {
    pub horizontal: bool,
    /// Items side by side in one line: more than one makes a grid.
    pub lanes: usize,
    /// Space between items, both ways.
    pub gap: f64,
    /// Space before and after an item view across the axis.
    pub padding: f64,
    /// More space before a view, for what the owner paints there.
    pub lead: f64,
    /// Item views take their own length, at least `min_extent`.
    pub measured: bool,
    pub min_extent: f64,
    /// Space above and below a measured view inside its item.
    pub margin: f64,
    /// First item of each group, ascending. Only with one lane.
    pub groups: Vec<usize>,
    /// Length of a group header.
    pub header: f64,
    /// Length of whatever follows the last line.
    pub footer: f64,
    /// The footer of the last layout.
    footer_seen: f64,
    count: usize,
    extents: Extents,
    scroll: f64,
    pub viewport: Rect,
    /// Taken off the right of every item of a vertical list: while it scrolls,
    /// and while it does not.
    pub gutter: (f64, f64),
    /// Room taken across the axis from everything while the content scrolls, so
    /// that the bar lies beside the views and not over them.
    pub bar_room: f64,
    /// The `bar_room` in effect at the last layout.
    taken: f64,
    bar: Scrollbar,
    link: ScrollLink,
    mounted: sagui_core::map::Map<u64, Slot>,
    /// What the items in `realized` are mounted as.
    names: Vec<u64>,
    /// Items with a place on screen or in the overscan.
    pub realized: Range<usize>,
    reveal: Option<usize>,
    dpi: f64,
    /// Keep what is on screen in place when the items change.
    pub holds: bool,
    /// The items changed since the last layout.
    pub changed: bool,
    /// Items held by the owner and where each started.
    held: Vec<(usize, f64)>,
}

impl VirtualRows {
    pub fn new(horizontal: bool, handle: Option<ScrollHandle>) -> Self {
        Self {
            horizontal,
            lanes: 1,
            gap: 0.,
            padding: 0.,
            lead: 0.,
            measured: false,
            min_extent: 0.,
            margin: 0.,
            groups: Vec::new(),
            header: 0.,
            footer: 0.,
            footer_seen: 0.,
            count: 0,
            extents: Extents::Uniform(1.),
            scroll: 0.,
            viewport: Rect::ZERO,
            gutter: (0., 0.),
            bar_room: 0.,
            taken: 0.,
            bar: if horizontal {
                Scrollbar::horizontal()
            } else {
                Scrollbar::default()
            },
            link: ScrollLink::new(handle),
            mounted: sagui_core::map::Map::default(),
            names: Vec::new(),
            realized: 0..0,
            reveal: None,
            dpi: 1.,
            holds: false,
            changed: false,
            held: Vec::new(),
        }
        .along()
    }

    fn along(mut self) -> Self {
        self.link.sideways(self.horizontal);
        self
    }

    /// Stays at the end while items arrive.
    pub fn follow_end(&mut self) {
        self.link.follow_end();
    }

    pub fn following(&self) -> bool {
        self.link.following()
    }

    fn follow(&mut self) {
        if self.link.following() {
            self.scroll = self.snapped(f64::MAX);
        }
    }

    /// How long the first `rows` rows are, a group header counting as one of
    /// them, as in a table.
    pub fn span(&self, rows: usize) -> f64 {
        if rows >= self.lines() + self.groups.len() {
            return self.content();
        }
        // The header of group `g` is the row at `groups[g] + g`.
        let headers = (0..self.groups.len())
            .take_while(|&g| self.groups[g] + g < rows)
            .count();
        self.extents.before(rows - headers) + headers as f64 * self.header - self.gap
    }

    /// Items added or removed above the view do not move what is being read.
    /// At the very top the view stays at the top.
    fn hold_position(&mut self, views: &dyn RowViews) {
        if !std::mem::take(&mut self.changed) || self.lanes != 1 {
            return;
        }
        let Some((nth, now)) = views.held(false) else {
            return;
        };
        let Some(&(before, start)) = self.held.get(nth) else {
            return;
        };
        // Measured lengths are kept by position: move them with their items,
        // as when rows are dropped at the front.
        if self.measured
            && now != before
            && let Extents::Sizes { sizes, valid, .. } = &mut self.extents
        {
            let len = sizes.len();
            if now < before {
                sizes.drain(..(before - now).min(len));
            } else {
                sizes.splice(0..0, std::iter::repeat_n(f64::NAN, now - before));
            }
            sizes.resize(len, f64::NAN);
            *valid = 0;
            self.extents.settle();
        }
        if self.scroll > 0. && now < self.lines() {
            self.scroll += self.line_start(now) - start;
        }
    }

    /// Remembers the items on screen, and some far below them in case all of
    /// those are removed.
    fn save_position(&mut self, views: &mut dyn RowViews) {
        self.held.clear();
        if !self.holds || self.lanes != 1 {
            return;
        }
        let lines = self.lines();
        let first = self.line_at(self.scroll);
        let end = self.line_at(self.scroll + self.view_length()) + 1;
        let mut items: Vec<usize> = (first..end.min(lines)).collect();
        let mut ahead = items.len().max(1);
        while first + ahead < lines {
            items.push(first + ahead);
            ahead *= 2;
        }
        // And the last one, which outlives anything dropped from the front.
        if end < lines {
            items.push(lines - 1);
        }
        self.held = items.iter().map(|&i| (i, self.line_start(i))).collect();
        views.hold(false, &items);
    }

    fn lines(&self) -> usize {
        self.count.div_ceil(self.lanes)
    }

    /// All lines are this long. Cheap for any number of items.
    pub fn set_uniform(&mut self, count: usize, extent: f64) {
        self.count = count;
        self.extents = Extents::Uniform(extent.max(1.));
    }

    /// A grid's columns, and its lines, all `extent` long. The first item in
    /// view stays there when the columns change.
    pub fn set_lanes(&mut self, lanes: usize, count: usize, extent: f64) {
        if lanes != self.lanes {
            let line = self.line_at(self.scroll);
            let into = (self.scroll - self.line_start(line)).min(extent);
            self.scroll = (line * self.lanes / lanes) as f64 * extent + into;
            self.lanes = lanes;
        }
        self.set_uniform(count, extent);
    }

    /// One length per item (one lane only). `None` means "measure it", starting
    /// from `estimate`. Lengths measured before are kept by position.
    pub fn set_sizes(&mut self, count: usize, estimate: f64, size: impl Fn(usize) -> Option<f64>) {
        self.count = count;
        let lines = self.lines();
        let mut sizes = match std::mem::replace(&mut self.extents, Extents::Uniform(1.)) {
            Extents::Sizes { sizes, .. } => sizes,
            Extents::Uniform(_) => Vec::new(),
        };
        sizes.resize(lines, f64::NAN);
        for (line, slot) in sizes.iter_mut().enumerate() {
            if let Some(size) = size(line) {
                *slot = size.max(1.);
            }
        }
        self.extents = Extents::Sizes {
            sizes,
            prefix: Vec::new(),
            valid: 0,
            estimate: estimate.max(1.),
        };
        self.extents.settle();
    }

    fn headers_through(&self, line: usize) -> usize {
        self.groups.partition_point(|&first| first <= line)
    }

    fn line_start(&self, line: usize) -> f64 {
        self.extents.before(line) + self.headers_through(line) as f64 * self.header
    }

    /// Where a group's header starts.
    fn header_start(&self, group: usize) -> f64 {
        self.extents.before(self.groups[group]) + group as f64 * self.header
    }

    /// The last line that starts at or before `pos`.
    fn line_at(&self, pos: f64) -> usize {
        let (mut low, mut high) = (0, self.lines());
        while low + 1 < high {
            let mid = low + (high - low) / 2;
            if self.line_start(mid) <= pos {
                low = mid;
            } else {
                high = mid;
            }
        }
        low
    }

    pub fn content(&self) -> f64 {
        let lines = self.extents.before(self.lines()) + self.groups.len() as f64 * self.header;
        // The gap after the last line is not part of the content.
        let gap = if self.lines() > 0 { self.gap } else { 0. };
        lines - gap + self.footer
    }

    fn view_length(&self) -> f64 {
        if self.horizontal {
            self.viewport.width()
        } else {
            self.viewport.height()
        }
    }

    fn cross_length(&self) -> f64 {
        let cross = if self.horizontal {
            self.viewport.height()
        } else {
            self.viewport.width()
        };
        (cross - self.taken).max(0.)
    }

    pub fn max_scroll(&self) -> f64 {
        (self.content() - self.view_length()).max(0.)
    }

    fn snapped(&self, scroll: f64) -> f64 {
        // Whole device pixels keep text crisp while scrolling.
        let max = self.max_scroll();
        ((scroll.clamp(0., max) * self.dpi).round() / self.dpi).min(max)
    }

    /// The rect with `main..main + length` along the axis, in window space.
    fn rect(&self, main: f64, length: f64, cross: f64, width: f64) -> Rect {
        let v = self.viewport;
        if self.horizontal {
            let x = v.x0 + main - self.scroll;
            Rect::new(x, v.y0 + cross, x + length, v.y0 + cross + width)
        } else {
            let y = v.y0 + main - self.scroll;
            Rect::new(v.x0 + cross, y, v.x0 + cross + width, y + length)
        }
    }

    /// The box of an item, in window coordinates.
    pub fn item_rect(&self, item: usize) -> Rect {
        let line = item / self.lanes;
        let width = (self.cross_length() + self.gap) / self.lanes as f64;
        self.rect(
            self.line_start(line),
            self.extents.size(line) - self.gap,
            (item % self.lanes) as f64 * width,
            (width - self.gap - self.gutter_now()).max(0.),
        )
    }

    fn gutter_now(&self) -> f64 {
        if self.horizontal {
            0.
        } else if self.content() > self.viewport.height() + 0.5 {
            self.gutter.0
        } else {
            self.gutter.1
        }
    }

    /// The footer's box.
    pub fn footer_rect(&self) -> Rect {
        self.rect(
            self.content() - self.footer,
            self.footer,
            0.,
            self.cross_length(),
        )
    }

    /// The group headers in sight. The first one stays at the top until the next
    /// one pushes it out.
    pub fn headers(&self) -> Vec<(usize, Rect)> {
        let mut shown = Vec::new();
        if self.groups.is_empty() {
            return shown;
        }
        // The last group that starts above the top edge. Groups may be empty.
        let (mut current, mut above) = (0, self.groups.len());
        while current + 1 < above {
            let mid = current + (above - current) / 2;
            if self.header_start(mid) <= self.scroll {
                current = mid;
            } else {
                above = mid;
            }
        }
        let end = self.scroll + self.view_length();
        for group in current..self.groups.len() {
            let mut start = self.header_start(group);
            if start >= end {
                break;
            }
            if start < self.scroll {
                start = self.scroll;
                if group + 1 < self.groups.len() {
                    start = start.min(self.header_start(group + 1) - self.header);
                }
            }
            shown.push((
                group,
                self.rect(start, self.header, 0., self.cross_length()),
            ));
        }
        shown
    }

    /// Scrolls so that the header of a group is in sight. One stuck over its
    /// rows stays where it is on screen.
    pub fn bring_group(&mut self, group: usize) {
        let start = self.header_start(group);
        let lowest = start + self.header - self.view_length();
        self.scroll = self.snapped(self.scroll.max(lowest).min(start));
        self.link
            .moved(self.point(self.scroll), self.point(self.max_scroll()));
    }

    /// The part of the viewport items are seen through: below a header that is
    /// stuck at the top.
    pub fn clip(&self) -> Rect {
        let mut clip = self.viewport;
        // Headers that reach the top edge cover what is under them.
        for (_, header) in self.headers() {
            if header.y0 <= self.viewport.y0 + 0.5 {
                clip.y0 = clip.y0.max(header.y1.min(clip.y1));
            }
        }
        clip
    }

    /// The item under a point, not counting headers, gaps or the footer.
    pub fn item_at(&self, point: Point) -> Option<usize> {
        if !self.clip().contains(point) || self.count == 0 {
            return None;
        }
        let (main, cross) = if self.horizontal {
            (point.x - self.viewport.x0, point.y - self.viewport.y0)
        } else {
            (point.y - self.viewport.y0, point.x - self.viewport.x0)
        };
        let line = self.line_at(main + self.scroll);
        let width = (self.cross_length() + self.gap) / self.lanes as f64;
        let item = line * self.lanes + ((cross / width) as usize).min(self.lanes - 1);
        (item < self.count && self.item_rect(item).contains(point)).then_some(item)
    }

    /// Scrolls as little as needed to show the item, at the next layout.
    pub fn reveal(&mut self, item: usize) {
        self.reveal = Some(item);
    }

    /// The offset that shows `item`.
    fn offset_showing(&self, item: usize) -> f64 {
        let line = item / self.lanes;
        let start = self.line_start(line);
        // Keep the group's header above it, not on top of it.
        let top = if self.groups.is_empty() {
            start
        } else {
            start - self.header
        };
        // The footer comes into sight with the last line.
        let end = if line + 1 == self.lines() {
            self.content()
        } else {
            start + self.extents.size(line) - self.gap
        };
        self.scroll
            .min(top)
            .max((end - self.view_length()).min(top))
    }

    /// Lines in one page at the current position, at least one.
    pub fn page(&self) -> usize {
        let size = self.extents.size(self.line_at(self.scroll));
        ((self.view_length() / size) as usize).max(1) * self.lanes
    }

    /// Moves the content. Returns whether it moved.
    pub fn scroll_to(&mut self, scroll: f64) -> bool {
        let next = self.snapped(scroll);
        let moved = next != self.scroll;
        self.scroll = next;
        if moved {
            self.reveal = None;
            self.link
                .user_scrolled(self.point(next), self.point(self.max_scroll()));
        }
        moved
    }

    pub fn offset(&self) -> f64 {
        self.scroll
    }

    fn point(&self, main: f64) -> Point {
        if self.horizontal {
            Point::new(main, 0.)
        } else {
            Point::new(0., main)
        }
    }

    fn main(&self, point: Point) -> f64 {
        if self.horizontal { point.x } else { point.y }
    }

    /// Call from `update_reactive`: whether a scroll handle asked for something.
    pub fn poll(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.link.poll()
    }

    /// Tells built views whose items survive to read them again.
    pub fn touch(&self, removed: &sagui_core::map::Set<u64>) {
        for (id, slot) in &self.mounted {
            if let Some(touch) = &slot.touch
                && !removed.contains(id)
            {
                touch();
            }
        }
    }

    fn visible_lines(&self) -> Range<usize> {
        let lines = self.lines();
        if lines == 0 {
            return 0..0;
        }
        let first = self.line_at(self.scroll);
        let end = self.scroll + self.view_length();
        let mut last = first;
        while last < lines && self.line_start(last) < end {
            last += 1;
        }
        first.saturating_sub(OVERSCAN)..(last + OVERSCAN).min(lines)
    }

    /// Builds what is in sight, drops the rest and places it. Returns the views,
    /// which the caller passes to `cx.realize` along with its own children.
    pub fn layout(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        viewport: Rect,
        views: &mut dyn RowViews,
    ) -> Vec<NodeId> {
        let before = (self.scroll, self.realized.clone(), self.viewport);
        self.viewport = viewport;
        self.dpi = cx.dpi_scale().max(0.01);
        let mut offset = self.point(self.scroll);
        let first = self.link.restore(&mut offset);
        self.scroll = self.main(offset);
        // Nothing to place a remembered position in yet.
        if first && self.count == 0 {
            self.link.restore_again();
        }
        self.hold_position(views);
        // Scrolled to the end, a footer that appears is brought into sight.
        let grown = self.footer - std::mem::replace(&mut self.footer_seen, self.footer);
        if grown > 0. && !first && self.scroll >= self.max_scroll() - grown - 0.5 {
            self.scroll = self.max_scroll();
        }
        let waiting = self.scroll;
        let max = self.point(self.max_scroll());
        let at = self.point(self.scroll);
        let asked = self.link.requested(at, max, |reveal| match reveal {
            Reveal::Key(key) => views.find(key).map(|item| {
                self.reveal = Some(item);
                at
            }),
            Reveal::View(node) => cx
                .descendant_bounds(node)
                .map(|target| reveal_offset(at, viewport, target)),
        });
        if let Some(asked) = asked {
            self.scroll = self.main(asked);
        }
        let reveal = self.reveal.take().filter(|&item| item < self.count);

        // Try with the bar first: a long list is then measured once. If it all fits,
        // take the room back, and keep the bar should it not fit after all.
        let asked = self.scroll;
        self.taken = if self.count > 0 { self.bar_room } else { 0. };
        let mut ids = self.settle(cx, views, reveal);
        if self.taken > 0. && self.max_scroll() <= 0.5 {
            self.taken = 0.;
            self.scroll = asked;
            ids = self.settle(cx, views, reveal);
            if self.max_scroll() > 0.5 {
                self.taken = self.bar_room;
                self.scroll = asked;
                ids = self.settle(cx, views, reveal);
            }
        }
        if let Some(item) = reveal {
            self.scroll = self.snapped(self.offset_showing(item));
            self.link
                .moved(self.point(self.scroll), self.point(self.snapped(f64::MAX)));
        } else {
            self.follow();
        }
        if first && self.count == 0 {
            self.scroll = waiting;
        }
        self.arrange(cx);
        if self.count > 0 {
            self.link
                .publish(self.point(self.scroll), self.point(self.snapped(f64::MAX)));
            self.link.publish_viewport(self.viewport.size());
            let seen = self.last_seen();
            self.link.arrivals(&mut Newest(views), self.count, seen);
            self.save_position(views);
        } else if !first {
            self.link.emptied();
        }
        if before != (self.scroll, self.realized.clone(), self.viewport) {
            cx.request_paint();
        }
        ids
    }

    /// Builds and measures what is in sight until the sizes hold still.
    fn settle(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        views: &mut dyn RowViews,
        reveal: Option<usize>,
    ) -> Vec<NodeId> {
        let mut ids = Vec::new();
        // Measuring changes sizes, which can change what is in sight.
        for _ in 0..4 {
            self.follow();
            if let Some(item) = reveal {
                self.scroll = self.offset_showing(item);
            }
            self.scroll = self.snapped(self.scroll);
            ids = self.build(cx, views);
            if !self.measure(cx) {
                break;
            }
        }
        ids
    }

    /// The last item whose end is in sight.
    fn last_seen(&self) -> usize {
        let line = self.line_at(self.scroll + self.view_length());
        let cut = self.line_start(line) + self.extents.size(line) - self.gap
            > self.scroll + self.view_length() + 0.5;
        (line + usize::from(!cut))
            .saturating_mul(self.lanes)
            .min(self.count)
            .saturating_sub(1)
    }

    fn build(&mut self, cx: &mut TreeLayoutCx<'_>, views: &mut dyn RowViews) -> Vec<NodeId> {
        let lines = self.visible_lines();
        self.realized =
            (lines.start * self.lanes).min(self.count)..(lines.end * self.lanes).min(self.count);
        let mut previous = std::mem::take(&mut self.mounted);
        let mut ids = Vec::new();
        self.names.clear();
        for item in self.realized.clone() {
            let mut id = views.id(item);
            if self.mounted.contains_key(&id) {
                let first = self.names.iter().position(|&name| name == id);
                views.repeated(self.realized.start + first.unwrap_or(0), item);
                // One of its own, the same one as long as the first stays in sight.
                while self.mounted.contains_key(&id) {
                    id = crate::list::key_id(&id);
                }
            }
            self.names.push(id);
            let slot = previous.remove(&id).or_else(|| {
                views.mount(item, cx).map(|built| Slot {
                    node: built.node,
                    touch: built.touch,
                })
            });
            if let Some(slot) = slot {
                ids.push(slot.node);
                self.mounted.insert(id, slot);
            }
        }
        ids
    }

    /// The view of a mounted item.
    pub fn node_of(&self, id: u64) -> Option<NodeId> {
        self.mounted.get(&id).map(|slot| slot.node)
    }

    /// The item whose view `node` is.
    #[cfg(feature = "a11y")]
    pub fn id_of(&self, node: NodeId) -> Option<u64> {
        self.mounted
            .iter()
            .find_map(|(&id, slot)| (slot.node == node).then_some(id))
    }

    fn view_constraints(&self, cell: Rect) -> BoxConstraints {
        let cross_padding = 2. * self.padding;
        let (width, height) = (cell.width(), cell.height());
        if self.measured {
            if self.horizontal {
                let h = (height - cross_padding).max(0.);
                BoxConstraints::new(Size::new(0., h), Size::new(f64::INFINITY, h))
            } else {
                let w = (width - cross_padding - self.lead).max(0.);
                BoxConstraints::new(Size::new(w, 0.), Size::new(w, f64::INFINITY))
            }
        } else if self.horizontal {
            let h = (height - cross_padding).max(0.);
            BoxConstraints::new(Size::new(width, 0.), Size::new(width, h))
        } else {
            let w = (width - cross_padding - self.lead).max(0.);
            BoxConstraints::new(Size::new(w, 0.), Size::new(w, height))
        }
    }

    /// Records the sizes of measured views. Returns whether any changed.
    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>) -> bool {
        if !self.measured {
            return false;
        }
        // Keep the first line in sight where it is while sizes above it change.
        let anchor = self.line_at(self.scroll);
        let within = self.scroll - self.line_start(anchor);
        let mut changed = None;
        for (item, name) in self.realized.clone().zip(&self.names) {
            let Some(slot) = self.mounted.get(name) else {
                continue;
            };
            let size = cx.measure_child(slot.node, self.view_constraints(self.item_rect(item)));
            let length = if self.horizontal {
                size.width
            } else {
                size.height
            };
            let length = (length + 2. * self.margin).max(self.min_extent).max(1.) + self.gap;
            if let Extents::Sizes { sizes, valid, .. } = &mut self.extents
                && let Some(known) = sizes.get_mut(item)
                && *known != length
            {
                *known = length;
                *valid = (*valid).min(item);
                changed = Some(item);
            }
        }
        if changed.is_none() {
            return false;
        }
        self.extents.settle();
        if anchor < self.lines() {
            self.scroll = self.line_start(anchor) + within;
        }
        true
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>) {
        for (item, name) in self.realized.clone().zip(&self.names) {
            let Some(slot) = self.mounted.get(name) else {
                continue;
            };
            let cell = self.item_rect(item);
            let size = cx.measure_child(slot.node, self.view_constraints(cell));
            let rect = if self.horizontal {
                let y = cell.center().y - size.height * 0.5;
                Rect::new(cell.x0, y, cell.x1, y + size.height)
            } else {
                let y = cell.center().y - size.height.min(cell.height()) * 0.5;
                Rect::new(
                    cell.x0 + self.padding + self.lead,
                    y,
                    cell.x1 - self.padding,
                    y + size.height.min(cell.height()),
                )
            };
            cx.arrange_child(slot.node, rect);
        }
    }

    /// Scrollbar, wheel and touch. `None` when the event is not about scrolling,
    /// or there is nothing further to scroll to.
    pub fn event(&mut self, cx: &mut Cx<'_>, event: &Event) -> Option<Propagation> {
        match self
            .bar
            .handle_event(event, self.viewport, self.scroll, self.content())
        {
            ScrollbarOutcome::Consumed(next) => {
                if matches!(event, Event::PointerDown { .. }) {
                    cx.keep_pointer();
                }
                if let Some(next) = next
                    && self.scroll_to(next)
                {
                    cx.request_layout();
                }
                cx.request_paint();
                return Some(Propagation::Stop);
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            ScrollbarOutcome::Ignored => {}
        }
        let step = self.extents.size(self.line_at(self.scroll)) * 2.;
        let (dx, dy) = event.scroll_delta(step)?;
        // A plain wheel also moves a horizontal list.
        let delta = match (self.horizontal, event) {
            (false, _) => dy,
            (true, Event::PointerWheel { .. }) if dx == 0. => dy,
            (true, _) => dx,
        };
        if delta != 0. && self.scroll_to(self.scroll - delta) {
            cx.request_layout();
            Some(Propagation::Stop)
        } else {
            None
        }
    }

    /// For `Widget::scroll_to_rect`: shows a view inside the viewport.
    pub fn scroll_to_rect(&mut self, viewport: Rect, target: Rect) -> bool {
        let next = self.main(reveal_offset(self.point(self.scroll), viewport, target));
        self.scroll_to(next)
    }

    pub fn touch_info(&self) -> sagui_core::tree::TouchInfo {
        let more = self.content() > self.main(self.viewport.size().to_vec2().to_point()) + 0.5;
        let sideways = self.horizontal;
        let along = |v: f64| {
            if sideways {
                Point::new(v, 0.0)
            } else {
                Point::new(0.0, v)
            }
        };
        sagui_core::tree::TouchInfo::scrolls(self.viewport, sideways && more, !sideways && more)
            .at(along(self.scroll), along(self.max_scroll()))
    }

    pub fn on_scrollbar(&self, pos: Point) -> bool {
        self.bar
            .hit_track(self.viewport, pos, self.scroll, self.content())
    }

    pub fn on_thumb(&self, pos: Point) -> bool {
        self.bar
            .hit_thumb(self.viewport, pos, self.scroll, self.content())
    }

    pub fn paint_scrollbar(&self, cx: &mut PaintCx<'_>) {
        self.bar
            .paint(cx, self.viewport, self.scroll, self.content());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(count: usize) -> VirtualRows {
        let mut rows = VirtualRows::new(false, None);
        rows.viewport = Rect::new(0., 0., 100., 100.);
        rows.set_uniform(count, 20.);
        rows
    }

    #[test]
    fn headers_add_length_stick_and_push_each_other() {
        let mut rows = rows(20);
        rows.groups = vec![0, 3];
        rows.header = 10.;
        assert_eq!(rows.content(), 420.);
        assert_eq!(rows.item_rect(0).y0, 10.);
        assert_eq!(rows.item_rect(3).y0, 80.);
        assert_eq!(rows.item_at(Point::new(5., 75.)), None);
        assert_eq!(rows.item_at(Point::new(5., 85.)), Some(3));
        // Scrolled inside the first group, its header stays on top.
        rows.scroll = 25.;
        assert_eq!(rows.headers()[0].1.y0, 0.);
        assert_eq!(rows.clip().y0, 10.);
        // The next header pushes it out.
        rows.scroll = 65.;
        let shown = rows.headers();
        assert_eq!((shown[0].0, shown[0].1.y0), (0, -5.));
        assert_eq!((shown[1].0, shown[1].1.y0), (1, 5.));
    }

    #[test]
    fn sizes_add_up_and_find_lines() {
        let mut rows = rows(0);
        rows.set_sizes(100_000, 20., |i| (i % 2 == 0).then_some(30.));
        assert_eq!(rows.content(), 50_000. * 30. + 50_000. * 20.);
        assert_eq!(rows.line_at(0.), 0);
        assert_eq!(rows.line_at(30.), 1);
        assert_eq!(rows.line_at(rows.content() - 1.), 99_999);
        assert_eq!(rows.offset_showing(99_999), rows.content() - 100.);
    }

    #[test]
    fn grid_items_share_a_line() {
        let mut rows = VirtualRows::new(false, None);
        rows.viewport = Rect::new(0., 0., 92., 100.);
        rows.lanes = 3;
        rows.gap = 4.;
        rows.set_uniform(7, 24.);
        assert_eq!(rows.content(), 3. * 24. - 4.);
        assert_eq!(rows.item_rect(4), Rect::new(32., 24., 60., 44.));
        assert_eq!(rows.item_at(Point::new(33., 25.)), Some(4));
        assert_eq!(rows.item_at(Point::new(33., 45.)), None, "gap");
        assert_eq!(rows.item_at(Point::new(70., 50.)), None, "past the end");
    }
}
