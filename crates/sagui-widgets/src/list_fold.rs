//! Collapsible groups of a `list`: the headings, the keys, the slide and the
//! rows kept while they leave. Only `.collapsible_groups()` links any of it.

use crate::{
    collapse::Closed,
    engine::{Engine, Move, hide},
    list::{Ghost, ListPane, PaneFold},
};
use rustc_hash::FxHashSet;
use sagui_core::{
    animation::{RevealFrame, RowReveal},
    color::Color,
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{Point, Rect, RoundedRect, Vec2},
    id::NodeId,
    reactive::{self, RwSignal},
    render::PaintCx,
    tree::{Cx, NodeFlags},
};
use std::{cell::RefCell, hash::Hash, rc::Rc};

/// The first row and name of each group. A closed one has no rows, so it starts
/// where the next one does.
type Groups = [(usize, Rc<str>)];

/// Where a key takes the keyboard in a list with collapsible groups.
enum Step {
    /// Not about headers: the list handles the key.
    Pass,
    Taken,
    Row(usize),
    Header(usize),
    Toggle(usize),
}

/// The slide of the one group the user just opened or closed.
#[derive(Default)]
struct Motion {
    reveal: RowReveal,
    /// Toggled, to be started by the next layout.
    pending: Option<Pending>,
    /// The group that moves, and where its rows start on screen.
    group: usize,
    top: f64,
    /// The distance it travels.
    travel: f64,
    /// The scroll position it was started at.
    scroll: f64,
    /// Rows and headings that were in sight and are no longer in the layout,
    /// where they were.
    ghosts: Vec<Ghost>,
    headings: Vec<(Rc<str>, Rect)>,
}

/// What was on screen when the group was toggled.
struct Pending {
    name: Rc<str>,
    opening: bool,
    /// Where its header was, and where its last row ended.
    header: f64,
    end: f64,
}

struct Folding {
    /// Shared with the engine, which leaves their rows out.
    closed: Rc<RefCell<Closed>>,
    /// The search text. While there is some, every group shows.
    query: Option<RwSignal<String>>,
    /// Makes the list read `closed` again.
    refresh: Box<dyn Fn()>,
    /// The group whose heading has the keyboard.
    current: Option<Rc<str>>,
    hover: Option<usize>,
    motion: Motion,
    /// A heading was just toggled.
    toggled: bool,
    /// Views of rows that left the list and are still painted.
    kept: Vec<(u64, NodeId)>,
    /// Children from this one on are those.
    first_kept: usize,
}

pub(crate) fn install<T: 'static, K: Clone + Eq + Hash + 'static>(
    engine: Engine<T, K>,
    query: Option<RwSignal<String>>,
) -> Box<dyn PaneFold> {
    let closed: Rc<RefCell<Closed>> = Rc::default();
    let state = closed.clone();
    let refresh = move || {
        let closed = state.clone();
        engine.set_fold(Some(Rc::new(move |rows, groups, unloaded| {
            let closed = closed.borrow();
            let hidden = |name: &str| !searching(query) && closed.contains(name);
            hide(rows, groups, &hidden, unloaded)
        })));
    };
    refresh();
    Box::new(Folding {
        closed,
        query,
        refresh: Box::new(refresh),
        current: None,
        hover: None,
        motion: Motion::default(),
        toggled: false,
        kept: Vec::new(),
        first_kept: usize::MAX,
    })
}

fn searching(query: Option<RwSignal<String>>) -> bool {
    query.is_some_and(|text| !reactive::untracked(|| text.get()).is_empty())
}

/// What to add to the former place of a row that left the layout.
fn leaving_offset(motion: &Motion, frame: RevealFrame) -> f64 {
    // Closing, it goes up into its header. Opening, it was below and goes down.
    if frame.count == 0 {
        frame.ghost_offset()
    } else {
        frame.shown.min(motion.travel)
    }
}

impl Folding {
    fn is_open(&self, name: &str) -> bool {
        searching(self.query) || !self.closed.borrow().contains(name)
    }

    fn current_in(&self, groups: &Groups) -> Option<usize> {
        let current = self.current.as_ref()?;
        groups.iter().position(|(_, name)| name == current)
    }

    fn header_at(pane: &ListPane, pos: Point) -> Option<usize> {
        let headers = pane.rows.headers();
        let found = headers.iter().find(|(_, rect)| rect.contains(pos));
        found.map(|(group, _)| *group)
    }

    fn focus_header(&mut self, pane: &mut ListPane, group: usize) {
        self.current = Some(pane.groups[group].1.clone());
        pane.rows.bring_group(group);
    }

    /// Opens or closes a group at once, and slides what is in sight there.
    /// `repeated` keys do not wait for a slide, so they end it.
    fn toggle(&mut self, pane: &mut ListPane, group: usize, by_key: bool) {
        // While searching every group shows.
        if searching(self.query) {
            self.current = Some(pane.groups[group].1.clone());
            return;
        }
        let repeated = by_key && self.motion.reveal.is_running();
        // Ghosts are taken where they are on screen now.
        let shown = pane.rows.headers();
        let header = shown
            .iter()
            .find(|(g, _)| *g == group)
            .map(|(_, rect)| *rect);
        let name = pane.groups[group].1.clone();
        let opening = !self.is_open(&name);
        let end = pane.groups.get(group + 1).map_or(pane.model.len(), |g| g.0);
        let end = if opening || end == pane.groups[group].0 {
            0.
        } else {
            pane.rows.item_rect(end - 1).y1
        };
        // What is below the header now: it may leave the layout.
        let mut ghosts = Vec::new();
        let mut headings = Vec::new();
        let mut kept = Vec::new();
        if let Some(header) = header.filter(|_| !repeated) {
            let viewport = pane.rows.viewport;
            let below = |rect: Rect| rect.y0 < viewport.y1 && rect.y1 > header.y1;
            for row in pane.rows.realized.clone() {
                if row >= pane.groups[group].0 && below(pane.rows.item_rect(row)) {
                    let ghost = pane.ghost(row);
                    kept.extend(pane.rows.node_of(ghost.id).map(|node| (ghost.id, node)));
                    ghosts.push(ghost);
                }
            }
            for &(g, rect) in shown.iter().filter(|&&(g, rect)| g > group && below(rect)) {
                headings.push((pane.groups[g].1.clone(), rect));
            }
        }
        self.focus_header(pane, group);
        self.closed.borrow_mut().toggle(&name);
        (self.refresh)();
        self.toggled = true;
        self.motion.pending = header.filter(|_| !repeated).map(|header| Pending {
            name,
            opening,
            header: header.y0,
            end,
        });
        if self.motion.pending.is_none() {
            self.motion.reveal.stop();
        }
        self.motion.ghosts = ghosts;
        self.motion.headings = headings;
        self.kept = kept;
    }

    /// Starts the pending slide from the layout just made, or ends one that no
    /// longer fits it.
    fn settle(&mut self, pane: &mut ListPane) {
        let shown = pane.rows.headers();
        let motion = &mut self.motion;
        let Some(pending) = motion.pending.take() else {
            if motion.reveal.is_running() && motion.scroll != pane.rows.offset() {
                motion.reveal.stop();
            }
            if !motion.reveal.is_running() {
                motion.ghosts.clear();
                motion.headings.clear();
                self.kept.clear();
            }
            return;
        };
        let group = pane.groups.iter().position(|(_, n)| *n == pending.name);
        let header = group.and_then(|group| shown.iter().find(|(g, _)| *g == group));
        // A list that had to scroll moved more than the group.
        let Some(&(group, header)) = header.filter(|(_, r)| (r.y0 - pending.header).abs() < 0.5)
        else {
            motion.reveal.stop();
            return;
        };
        let first = pane.groups[group].0;
        let end = pane.groups.get(group + 1).map_or(pane.model.len(), |g| g.0);
        let room = pane.rows.viewport.y1 - header.y1;
        let height = if !pending.opening {
            pending.end - header.y1
        } else if end > first {
            pane.rows.item_rect(end - 1).y1 - header.y1
        } else {
            0.
        };
        if height <= 0. || room <= 0. {
            motion.reveal.stop();
            return;
        }
        // Turning round on the same group carries on from where the rows are.
        // A closed group starts where the next one does, so the reveal alone
        // cannot tell those two apart.
        if motion.group != group {
            motion.reveal.stop();
        }
        if pending.opening {
            motion.reveal.open(first, end - first, height, room);
        } else {
            motion.reveal.close(first, height, room);
        }
        motion.group = group;
        motion.top = header.y1;
        motion.travel = height.min(room);
        motion.scroll = pane.rows.offset();
        // Rows still in the layout are drawn from it.
        let realized: FxHashSet<u64> = pane
            .rows
            .realized
            .clone()
            .map(|row| pane.model.id(row))
            .collect();
        motion.ghosts.retain(|ghost| !realized.contains(&ghost.id));
        self.kept.retain(|(id, _)| !realized.contains(id));
        let names: Vec<&Rc<str>> = shown.iter().map(|&(g, _)| &pane.groups[g].1).collect();
        motion.headings.retain(|(name, _)| !names.contains(&name));
    }

    fn step(
        &self,
        key: Key,
        groups: &Groups,
        rows: usize,
        cursor: Option<usize>,
        stepped: Option<usize>,
        enabled: &dyn Fn(usize) -> bool,
    ) -> Step {
        if groups.is_empty() {
            return Step::Pass;
        }
        let end = |group: usize| groups.get(group + 1).map_or(rows, |next| next.0);
        if let Some(group) = self.current_in(groups) {
            let open = self.is_open(&groups[group].1);
            let start = groups[group].0;
            return match key {
                Key::Enter | Key::Space => Step::Toggle(group),
                Key::Left if open => Step::Toggle(group),
                Key::Right if !open => Step::Toggle(group),
                Key::Left | Key::Right | Key::ContextMenu => Step::Taken,
                Key::Down => match (start..end(group)).find(|&row| enabled(row)) {
                    Some(row) => Step::Row(row),
                    None if group + 1 < groups.len() => Step::Header(group + 1),
                    None => Step::Taken,
                },
                Key::Up if group > 0 => {
                    match (groups[group - 1].0..start).rfind(|&row| enabled(row)) {
                        Some(row) => Step::Row(row),
                        None => Step::Header(group - 1),
                    }
                }
                Key::Up => match (0..start).rfind(|&row| enabled(row)) {
                    Some(row) => Step::Row(row),
                    None => Step::Taken,
                },
                Key::Home if groups[0].0 == 0 => Step::Header(0),
                Key::End if end(groups.len() - 1) == groups[groups.len() - 1].0 => {
                    Step::Header(groups.len() - 1)
                }
                _ => Step::Pass,
            };
        }
        match key {
            Key::Down => {
                let next = match cursor {
                    Some(row) => groups.iter().position(|(start, _)| *start > row),
                    None => (groups[0].0 == 0).then_some(0),
                };
                let stepped = stepped.filter(|&to| cursor.is_none_or(|row| to > row));
                match next {
                    Some(group) if stepped.is_none_or(|to| groups[group].0 <= to) => {
                        Step::Header(group)
                    }
                    _ => Step::Pass,
                }
            }
            Key::Up => {
                let Some(row) = cursor else { return Step::Pass };
                let Some(group) = groups.iter().rposition(|(start, _)| *start <= row) else {
                    return Step::Pass;
                };
                match stepped.filter(|&to| to < row && to >= groups[group].0) {
                    Some(_) => Step::Pass,
                    None => Step::Header(group),
                }
            }
            Key::Home if groups[0].0 == 0 => Step::Header(0),
            Key::End if groups[groups.len() - 1].0 == rows => Step::Header(groups.len() - 1),
            _ => Step::Pass,
        }
    }

    /// Keys that move onto a header or act on one. Returns whether it was taken.
    fn key(&mut self, pane: &mut ListPane, key: Key, modifiers: Modifiers) -> bool {
        let by = match key {
            Key::Up => Some(Move::Up),
            Key::Down => Some(Move::Down),
            Key::PageUp => Some(Move::PageUp),
            Key::PageDown => Some(Move::PageDown),
            Key::Home => Some(Move::Home),
            Key::End => Some(Move::End),
            _ => None,
        };
        let stepped = by.and_then(|by| pane.step_to(by));
        let model = &pane.model;
        let step = self.step(
            key,
            &pane.groups,
            model.len(),
            model.cursor(),
            stepped,
            &|row| model.enabled(row),
        );
        match step {
            Step::Pass => {
                // The pane moves a row: the keyboard leaves the heading.
                if by.is_some() {
                    self.current = None;
                }
                return false;
            }
            Step::Taken => {}
            Step::Row(row) => {
                self.current = None;
                pane.go(row, modifiers);
            }
            Step::Header(group) => {
                self.focus_header(pane, group);
                pane.keyboard = true;
            }
            Step::Toggle(group) => self.toggle(pane, group, true),
        }
        true
    }

    fn heading(
        &self,
        pane: &ListPane,
        cx: &mut PaintCx<'_>,
        rect: Rect,
        // The group is `None` for a heading that has left the list.
        (name, group): (&str, Option<usize>),
        ring: bool,
        surface: Color,
    ) {
        let theme = *cx.theme();
        let colors = theme.colors;
        cx.fill_rect(rect, surface);
        if group.is_some() && self.hover == group {
            cx.fill_rect(rect, colors.hover);
        }
        let size = f64::from(theme.check.size);
        let x = rect.x0 + f64::from(theme.row.padding_x);
        let center = Point::new(x + size * 0.5, rect.center().y);
        let frame = self.motion.reveal.painted();
        match frame.filter(|_| group == Some(self.motion.group)) {
            Some(frame) => crate::icons::disclosure_turning(
                cx,
                center,
                frame.shown / self.motion.travel,
                colors.muted,
            ),
            None => crate::icons::disclosure(cx, center, self.is_open(name), colors.muted),
        }
        if ring && group.is_some() && self.current_in(&pane.groups) == group {
            let width = f64::from(theme.button.focus_width);
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(rect.inset(-width * 0.5), f64::from(theme.row.radius)),
                colors.focus_ring,
                width,
            );
        }
        let x = x + size + f64::from(theme.check.gap);
        pane.paint_heading(cx, rect, name, x, group != Some(0));
    }
}

impl PaneFold for Folding {
    fn event(
        &mut self,
        pane: &mut ListPane,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        match *event {
            Event::PointerMove { pos, .. } => {
                let header = Self::header_at(pane, pos);
                if header != self.hover {
                    self.hover = header;
                    cx.request_paint();
                }
            }
            Event::PointerLeave => self.hover = None,
            Event::PointerDown { pos, button, .. } => {
                if let Some(group) = Self::header_at(pane, pos) {
                    if button != MouseButton::Left {
                        return Some(Propagation::Stop);
                    }
                    pane.keyboard = false;
                    self.toggle(pane, group, false);
                    cx.request_layout();
                    cx.request_paint();
                    return Some(Propagation::Stop);
                }
                if pane.rows.item_at(pos).is_some() {
                    self.current = None;
                }
            }
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                if self.key(pane, key, modifiers) {
                    cx.request_layout();
                    cx.request_paint();
                    return Some(Propagation::Stop);
                }
            }
            // Typing jumps to a row.
            Event::TextInput(_) => self.current = None,
            _ => {}
        }
        None
    }

    fn changed(&mut self) -> bool {
        // Anything but the toggle itself: items, filter, search or loading.
        if self.motion.pending.is_none() {
            self.motion.reveal.stop();
        }
        std::mem::take(&mut self.toggled)
    }

    fn arranged(&mut self, pane: &mut ListPane, ids: &mut Vec<NodeId>) {
        self.settle(pane);
        self.first_kept = ids.len();
        ids.extend(self.kept.iter().map(|&(_, node)| node));
    }

    fn holds_cursor(&self, pane: &ListPane) -> bool {
        self.current_in(&pane.groups).is_some()
    }

    fn paint_rows(
        &self,
        pane: &ListPane,
        cx: &mut PaintCx<'_>,
        state: NodeFlags,
        ring: bool,
        cursor: Option<usize>,
    ) -> bool {
        let motion = &self.motion;
        let Some(frame) = motion.reveal.frame(cx) else {
            return false;
        };
        cx.move_children();
        let clip = pane.rows.clip();
        cx.with_clip(clip, |cx| {
            for row in pane.rows.realized.clone().take_while(|&r| r < frame.first) {
                let rect = pane.rows.item_rect(row);
                pane.paint_row(cx, row, rect, ring, cursor, state);
            }
            // What moves comes out from under the header.
            let below = Rect::new(clip.x0, motion.top.max(clip.y0), clip.x1, clip.y1);
            cx.with_clip(below, |cx| {
                for row in pane.rows.realized.clone().skip_while(|&r| r < frame.first) {
                    let rect = pane.rows.item_rect(row) + Vec2::new(0., frame.offset(row));
                    pane.paint_row(cx, row, rect, ring, cursor, state);
                }
                let offset = Vec2::new(0., leaving_offset(motion, frame));
                for ghost in &motion.ghosts {
                    pane.paint_ghost(cx, ghost, ghost.rect + offset, state);
                }
            });
        });
        true
    }

    fn paint_headings(
        &self,
        pane: &ListPane,
        cx: &mut PaintCx<'_>,
        state: NodeFlags,
        surface: Color,
    ) {
        let ring = pane.keyboard && state.contains(NodeFlags::FOCUSED);
        let viewport = pane.rows.viewport;
        let motion = &self.motion;
        let moving = motion.reveal.painted();
        let shown = pane.rows.headers();
        cx.with_clip(viewport, |cx| {
            let still = moving.map_or(usize::MAX, |_| motion.group);
            for &(group, rect) in shown.iter().filter(|h| h.0 <= still) {
                let name = &pane.groups[group].1;
                self.heading(pane, cx, rect, (name, Some(group)), ring, surface);
            }
            let Some(frame) = moving else {
                return;
            };
            let below = Rect::new(viewport.x0, motion.top, viewport.x1, viewport.y1);
            cx.with_clip(below, |cx| {
                let offset = Vec2::new(0., frame.offset(frame.first + frame.count));
                for &(group, rect) in shown.iter().filter(|h| h.0 > motion.group) {
                    let name = &pane.groups[group].1;
                    self.heading(pane, cx, rect + offset, (name, Some(group)), ring, surface);
                }
                let offset = Vec2::new(0., leaving_offset(motion, frame));
                for (name, rect) in &motion.headings {
                    self.heading(pane, cx, *rect + offset, (name, None), ring, surface);
                }
            });
        });
    }

    fn child_clip(&self, pane: &ListPane, child: usize, mut clip: Rect) -> Rect {
        if let Some(frame) = self.motion.reveal.painted()
            && (child >= self.first_kept || pane.rows.realized.start + child >= frame.first)
        {
            clip.y0 = clip.y0.max(self.motion.top.min(clip.y1));
        }
        clip
    }

    fn child_offset(&self, pane: &ListPane, child: usize) -> f64 {
        match self.motion.reveal.painted() {
            Some(frame) if child >= self.first_kept => leaving_offset(&self.motion, frame),
            Some(frame) => frame.offset(pane.rows.realized.start + child),
            None => 0.,
        }
    }

    fn leaving(&self, child: usize) -> bool {
        child >= self.first_kept
    }

    fn sliding(&self) -> bool {
        self.motion.reveal.is_running()
    }

    #[cfg(feature = "a11y")]
    fn semantics(&self, pane: &ListPane, nodes: &mut Vec<sagui_core::tree::SemanticChild>) {
        use sagui_core::accesskit::{Action, Node, Role};
        let current = self.current_in(&pane.groups);
        if current.is_some() {
            nodes.iter_mut().for_each(|node| node.current = false);
        }
        for (group, rect) in pane.rows.headers() {
            let mut node = Node::new(Role::Button);
            let name = &pane.groups[group].1;
            node.set_label(name.to_string());
            node.set_expanded(self.is_open(name));
            node.add_action(Action::Click);
            let key = format!("head:{group}");
            let mut child = sagui_core::tree::SemanticChild::new(key, rect, node);
            child.current = current == Some(group);
            nodes.push(child);
        }
    }

    #[cfg(feature = "a11y")]
    fn action(&mut self, pane: &mut ListPane, cx: &mut Cx<'_>, key: &str) -> bool {
        let Some(group) = key.strip_prefix("head:").and_then(|g| g.parse().ok()) else {
            self.current = None;
            return false;
        };
        if group < pane.groups.len() {
            self.toggle(pane, group, false);
            cx.request_layout();
        }
        true
    }
}
