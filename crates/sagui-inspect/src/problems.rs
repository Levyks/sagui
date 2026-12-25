//! Finds what a user would trip over. Few checks that are right beat many that are not.

use crate::engine::{edges, id_text, interactive, is_editor, kind_of, source_of};
use crate::protocol::Problem;
use sagui_core::accesskit::Role;
use sagui_core::color::Color;
use sagui_core::geometry::{Point, Rect};
use sagui_core::id::NodeId;
use sagui_core::style::Theme;
use sagui_core::tree::{NodeFlags, SemanticNode, TextRun, UiTree};
use std::collections::{HashMap, HashSet};

/// A picture of the window, to compare colours in.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    /// Red, green, blue, opacity.
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// The colour that fills most of `area`.
    fn ground(&self, area: Rect) -> Option<Color> {
        let edge = |v: f64, max: u32| (v * self.scale).round().clamp(0.0, f64::from(max)) as usize;
        let (x0, x1) = (edge(area.x0, self.width), edge(area.x1, self.width));
        let (y0, y1) = (edge(area.y0, self.height), edge(area.y1, self.height));
        let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let at = (y * self.width as usize + x) * 4;
                let p = self.rgba.get(at..at + 3)?;
                *counts.entry([p[0], p[1], p[2]]).or_default() += 1;
            }
        }
        let (color, _) = counts.into_iter().max_by_key(|(_, n)| *n)?;
        Some(Color {
            r: color[0],
            g: color[1],
            b: color[2],
            a: 255,
        })
    }
}

struct Look<'a> {
    tree: &'a UiTree,
    nodes: &'a [SemanticNode],
    /// Places in `nodes` by widget.
    by_owner: HashMap<NodeId, Vec<usize>>,
    /// Buttons that are busy.
    busy: HashSet<NodeId>,
    whole: Rect,
}

/// Problems in one answer.
const MOST: usize = 300;

impl<'a> Look<'a> {
    fn new(tree: &'a UiTree, nodes: &'a [SemanticNode]) -> Self {
        let mut by_owner: HashMap<NodeId, Vec<usize>> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            by_owner.entry(n.owner).or_default().push(i);
        }
        Self {
            tree,
            nodes,
            by_owner,
            busy: nodes
                .iter()
                .filter(|n| n.node.role() == Role::Button && n.node.is_busy())
                .map(|n| n.owner)
                .collect(),
            whole: Rect::from_origin_size(Point::ORIGIN, tree.viewport()),
        }
    }

    fn of(&self, id: NodeId) -> impl Iterator<Item = &SemanticNode> {
        let places = self.by_owner.get(&id).map_or(&[][..], Vec::as_slice);
        places.iter().map(|i| &self.nodes[*i])
    }
}

impl Look<'_> {
    fn problem(
        &self,
        kind: &str,
        id: NodeId,
        widget: String,
        bounds: Rect,
        what: String,
        fix: &str,
    ) -> Problem {
        Problem {
            kind: kind.into(),
            target: id_text(id),
            widget,
            what,
            fix: fix.into(),
            source: source_of(self.tree, id),
            bounds: edges(bounds),
        }
    }

    fn above(&self, id: NodeId) -> impl Iterator<Item = (NodeId, Option<NodeId>)> + '_ {
        // Each ancestor with the child of it that leads down to `id`.
        let mut below = id;
        std::iter::from_fn(move || {
            let parent = self.tree.node_info(below)?.parent?;
            let step = (parent, Some(below));
            below = parent;
            Some(step)
        })
    }

    fn scrolls(&self, id: NodeId) -> bool {
        self.tree.node_info(id).is_some_and(|i| {
            ["Scroll", "Virtual", "List", "Table", "Tree"]
                .iter()
                .any(|n| i.name.contains(n))
        })
    }

    /// Whether the user can bring hidden parts of `id` into view sideways.
    fn scrolls_sideways(&self, id: NodeId) -> bool {
        self.above(id).any(|(parent, child)| {
            let wide = |id| self.tree.bounds(id).map_or(0.0, |b| b.width());
            // A strip of tabs has a list for those that do not fit.
            self.tree
                .node_info(id)
                .is_some_and(|i| i.name.contains("Tab"))
                || self.scrolls(parent) && child.is_some_and(|c| wide(c) > wide(parent) + 1.0)
        })
    }

    fn role(&self, id: NodeId) -> Option<Role> {
        self.of(id).find(|n| n.key.is_none()).map(|n| n.node.role())
    }

    /// Disabled, or a button that is busy: nobody has to read it now.
    fn off(&self, id: NodeId) -> bool {
        if self.busy.contains(&id) || self.above(id).any(|(up, _)| self.busy.contains(&up)) {
            return true;
        }
        self.tree
            .node_info(id)
            .is_some_and(|i| i.flags.contains(NodeFlags::DISABLED))
    }

    /// The part of a line whose letters are all in `clip`. `None` for a script that runs
    /// from right to left, where the letters are in another order than their places.
    fn readable(&self, run: &TextRun, clip: Rect) -> Option<String> {
        let backwards = |c: char| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fefc}');
        if run.text.chars().any(backwards) {
            return None;
        }
        // The font of the line is not known here, but its width is.
        let width = |text: &str| self.tree.measure_plain(text, 14.0).width;
        let scale = run.bounds.width() / width(&run.text).max(1.0);
        let at = |end: usize| run.bounds.x0 + width(&run.text[..end]) * scale;
        let mut part = String::new();
        let mut left = run.bounds.x0;
        for (i, c) in run.text.char_indices() {
            let right = at(i + c.len_utf8());
            if left >= clip.x0 - 0.5 && right <= clip.x1 + 0.5 {
                part.push(c);
            }
            left = right;
            if left > clip.x1 || i > 1000 {
                break;
            }
        }
        let part = part.trim();
        Some(if part.chars().count() > 80 {
            part.chars().take(77).collect::<String>() + "..."
        } else {
            part.to_owned()
        })
    }

    fn text(&self, run: &TextRun) -> Option<Problem> {
        let seen = run.visible_bounds();
        let text = run.text.trim();
        if text.is_empty() || run.clip.width() <= 0.0 || seen.height() <= 0.5 {
            return None;
        }
        // Scrolled out at the top or bottom.
        if run.bounds.y0 >= run.clip.y1 || run.bounds.y1 <= run.clip.y0 {
            return None;
        }
        // A field shows the part around the caret.
        if self.role(run.owner).is_some_and(is_editor) || self.scrolls_sideways(run.owner) {
            return None;
        }
        let says = format!("text {:?}", text.chars().take(80).collect::<String>());
        let clip = run.clip.intersect(self.whole);
        let cut = (run.bounds.x1 - clip.x1).max(clip.x0 - run.bounds.x0);
        if cut > 1.0 {
            let gone = seen.intersect(self.whole).width() <= 0.0;
            let what = if gone {
                "is cut off completely".into()
            } else {
                // Cut between two words it looks whole, so the number alone explains little.
                match self.readable(run, clip) {
                    Some(part) if part.is_empty() => {
                        format!("is cut off by {cut:.0} px: not one letter shows whole")
                    }
                    Some(part) => format!("is cut off by {cut:.0} px: shows only {part:?}"),
                    None => format!("is cut off by {cut:.0} px"),
                }
            };
            return Some(self.problem(
                "cut_off",
                run.owner,
                says,
                run.bounds,
                what,
                "Give it more room, .wrap() it, or let it end in \"...\" with label(..).trimming(..).",
            ));
        }
        let own = self.tree.bounds(run.owner)?;
        let out = (run.bounds.x1 - own.x1).max(own.x0 - run.bounds.x0);
        if out > 3.0 && own.width() > 0.0 {
            return Some(self.problem(
                "outside",
                run.owner,
                says,
                run.bounds,
                format!("sticks out of its widget by {out:.0} px"),
                "The widget is narrower than its text: look at why with `show`.",
            ));
        }
        // A line of its own above or below, where it covers something else. Less can be
        // the room around the letters.
        let out = (run.bounds.y1 - own.y1).max(own.y0 - run.bounds.y0);
        if out > run.bounds.height() / 2.0 && own.height() > 0.0 {
            return Some(self.problem(
                "outside",
                run.owner,
                says,
                run.bounds,
                format!("is drawn {out:.0} px above or below its widget"),
                "The widget has no room for all lines of its text: give it more height.",
            ));
        }
        None
    }

    fn contrast(&self, run: &TextRun, pixels: &Pixels) -> Option<Problem> {
        let seen = run.visible_bounds().intersect(self.whole);
        if seen.width() < 4.0
            || seen.height() < 6.0
            || run.text.trim().is_empty()
            || run.color.a < 255
            || self.off(run.owner)
            // A row or item that its widget draws itself.
            || self
                .of(run.owner)
                .any(|n| n.node.is_disabled() && n.bounds.contains(run.bounds.center()))
        {
            return None;
        }
        // Drawn on top by something else, such as a dialog.
        let hit = self.tree.node_at(seen.center());
        if !hit.is_some_and(|h| {
            h == run.owner
                || self.tree.is_descendant_of(h, run.owner)
                || self.tree.is_descendant_of(run.owner, h)
        }) {
            return None;
        }
        if !self.tree.can_interact(run.owner) {
            return None;
        }
        let ground = pixels.ground(seen)?;
        let ratio = Theme::contrast(run.color, ground);
        // Text that fills its box would be taken for the ground.
        if ratio >= 3.0 || ratio < 1.05 {
            return None;
        }
        let hex = |c: Color| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
        Some(self.problem(
            "contrast",
            run.owner,
            format!(
                "text {:?}",
                run.text.trim().chars().take(80).collect::<String>()
            ),
            run.bounds,
            format!(
                "is hard to read: {} on {}, contrast {ratio:.1} of at least 4.5",
                hex(run.color),
                hex(ground)
            ),
            "Use the theme's text colours, such as text(..).muted(), or a stronger colour.",
        ))
    }

    fn control(&self, n: &SemanticNode) -> Option<Problem> {
        let role = n.node.role();
        if !interactive(role) || n.node.is_hidden() {
            return None;
        }
        let kind = kind_of(role).to_owned();
        let widget = if n.name().is_empty() {
            kind
        } else {
            format!("{kind} {:?}", n.name())
        };
        let key = n.key.as_deref();
        let new = |kind: &str, what: String, fix: &str| {
            let mut problem = self.problem(kind, n.owner, widget.clone(), n.bounds, what, fix);
            if let Some(key) = key {
                problem.target += &format!("/{}", crate::engine::key_text(key));
            }
            Some(problem)
        };
        if n.name().trim().is_empty() {
            return new(
                "unnamed",
                "has no name for screen readers and tests".into(),
                "Give it a label, or .accessible_label(\"..\").",
            );
        }
        if n.bounds.width() < 0.5 || n.bounds.height() < 0.5 {
            return new(
                "empty",
                "has no size, so nobody can see it".into(),
                "Look at why with `show`.",
            );
        }
        let seen = n.visible_bounds().intersect(self.whole);
        let scrolled = self.above(n.owner).any(|(id, _)| self.scrolls(id))
            || (key.is_some() && self.scrolls(n.owner));
        if seen.width() <= 0.0 || seen.height() <= 0.0 {
            if scrolled {
                return None;
            }
            return new(
                "unreachable",
                "is outside the window, and nothing scrolls to it".into(),
                "Put the content in scroll(..), or let it wrap with wrap_panel((..)).",
            );
        }
        if n.node.is_disabled() || !self.tree.can_interact(n.owner) {
            return None;
        }
        let at = seen.center();
        let hit = self.tree.hit_test(at);
        if !hit.is_some_and(|h| {
            self.tree.is_descendant_of(h, n.owner) || self.tree.is_descendant_of(n.owner, h)
        }) {
            let by = hit.map_or("nothing that takes clicks".into(), id_text);
            return new(
                "covered",
                format!("is covered by {by}"),
                "Move one of them, or raise the control.",
            );
        }
        let small = n.bounds.width().min(n.bounds.height());
        if small < 16.0 && key.is_none() && seen == n.bounds {
            return new(
                "small",
                format!(
                    "is only {:.0} x {:.0} px, which is hard to hit",
                    n.bounds.width(),
                    n.bounds.height()
                ),
                "Make it at least 24 px each way.",
            );
        }
        None
    }
}

/// All problems on show, the worst kinds first. Colours are only looked at with a picture.
pub fn all(tree: &UiTree, pixels: Option<&Pixels>) -> Vec<Problem> {
    find(tree, &tree.semantics(), pixels, |_| true, |_| true)
}

/// The problems of one widget, without its colours.
pub fn of(tree: &UiTree, nodes: &[SemanticNode], id: NodeId, key: Option<&str>) -> Vec<Problem> {
    find(
        tree,
        nodes,
        None,
        |owner| owner == id && key.is_none(),
        |n| n.owner == id && n.key.as_deref() == key,
    )
}

fn find(
    tree: &UiTree,
    nodes: &[SemanticNode],
    pixels: Option<&Pixels>,
    widget: impl Fn(NodeId) -> bool,
    control: impl Fn(&SemanticNode) -> bool,
) -> Vec<Problem> {
    let look = Look::new(tree, nodes);
    let mut runs = tree.text_runs();
    runs.retain(|run| widget(run.owner));
    let mut out: Vec<Problem> = runs.iter().filter_map(|run| look.text(run)).collect();
    out.extend(
        nodes
            .iter()
            .filter(|n| control(n))
            .filter_map(|n| look.control(n)),
    );
    for &(parent, child) in tree
        .overflowing()
        .iter()
        .filter(|(_, child)| widget(*child))
        .take(MOST)
    {
        let (Some(p), Some(c)) = (tree.bounds(parent), tree.bounds(child)) else {
            continue;
        };
        let x = (p.x0 - c.x0).max(c.x1 - p.x1).max(0.0);
        let y = (p.y0 - c.y0).max(c.y1 - p.y1).max(0.0);
        let mut ways = Vec::new();
        if x > 0.5 {
            ways.push(format!("{x:.0} px sideways"));
        }
        if y > 0.5 {
            ways.push(format!("{y:.0} px down"));
        }
        out.push(look.problem(
            "overflow",
            child,
            crate::engine::line_of(tree, nodes, child),
            c,
            format!(
                "sticks out of {} by {}",
                id_text(parent),
                ways.join(" and ")
            ),
            "Put it in scroll(..), wrap it with wrap_panel((..)), or give a sibling .flex(1).",
        ));
    }
    if let Some(pixels) = pixels {
        out.extend(runs.iter().filter_map(|run| look.contrast(run, pixels)));
    }
    // A control out of reach takes its texts along.
    let lost: HashSet<String> = out
        .iter()
        .filter(|p| p.kind == "unreachable")
        .map(|p| p.target.split('/').next().unwrap_or("").to_owned())
        .collect();
    out.retain(|p| {
        p.kind != "cut_off" || !p.what.ends_with("completely") || !lost.contains(&p.target)
    });
    // The same text can be painted twice, and a widget can overflow with its text.
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert((p.kind.clone(), p.target.clone(), p.widget.clone())));
    out.truncate(MOST);
    out
}
