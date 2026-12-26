//! Live semantic queries. Resolve again after each input or reactive update.
use super::*;
use sagui_core::{
    accesskit::{Action, ActionRequest, NodeId as SemanticId, Role, Toggled, TreeId},
    tree::{SemanticNode, WINDOW_ROOT_ID},
};
use std::fmt::Write;

#[derive(Debug, Clone, Default)]
struct Filter {
    role: Option<Role>,
    label: Option<String>,
    test_id: Option<String>,
    text: Option<String>,
    input: bool,
}
/// What a failure says was looked for, such as `CheckBox "Ada"`.
impl std::fmt::Display for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.role {
            Some(role) => write!(f, "{role:?}")?,
            None if self.input => f.write_str("input")?,
            None if self.test_id.is_some() => f.write_str("test id")?,
            None if self.text.is_some() => f.write_str("text")?,
            None => f.write_str("node")?,
        }
        for value in [&self.label, &self.test_id, &self.text]
            .into_iter()
            .flatten()
        {
            write!(f, " {value:?}")?;
        }
        Ok(())
    }
}
impl Filter {
    fn matches(&self, n: &SemanticNode) -> bool {
        self.role.is_none_or(|role| role == n.node.role())
            && self.label.as_ref().is_none_or(|label| label == n.name())
            && self
                .test_id
                .as_ref()
                .is_none_or(|id| Some(id) == n.test_id.as_ref())
            && self.text.as_ref().is_none_or(|text| {
                text == n.name()
                    || n.node.role() != Role::PasswordInput && n.node.value() == Some(text.as_str())
            })
            && (!self.input
                || matches!(
                    n.node.role(),
                    Role::TextInput
                        | Role::MultilineTextInput
                        | Role::PasswordInput
                        | Role::SpinButton
                ))
    }
}

pub struct Locator<'a> {
    ui: &'a mut TestHarness,
    parents: Vec<Filter>,
    filter: Filter,
}
macro_rules! named {
    ($name:ident,$role:ident) => {
        pub fn $name(&mut self, label: &str) -> Locator<'_> {
            self.by_role(Role::$role).name(label)
        }
    };
}
/// The same shortcuts inside what a locator finds, such as a button of a row.
macro_rules! scoped {
    ($name:ident,$role:ident) => {
        pub fn $name(self, label: &str) -> Self {
            self.by_role(Role::$role).name(label)
        }
    };
}
impl TestHarness {
    pub fn text_runs(&self) -> Vec<sagui_core::tree::TextRun> {
        self.tree.text_runs()
    }
    pub fn semantics(&self) -> Vec<SemanticNode> {
        self.tree.semantics()
    }
    pub fn dump(&self) -> String {
        let mut out = String::new();
        let mut depths = std::collections::HashMap::new();
        for item in self.semantics() {
            let depth = depths.get(&item.parent).copied().unwrap_or(0);
            depths.insert(item.id, depth + 1);
            let _ = writeln!(
                out,
                "{}{:?} {:?} id={:?} bounds={:?} enabled={} checked={:?} selected={:?} focused={} owner={} key={:?} clip={:?}",
                "  ".repeat(depth),
                item.node.role(),
                item.name(),
                item.test_id,
                item.bounds,
                !item.node.is_disabled(),
                item.node.toggled(),
                item.node.is_selected(),
                self.focused() == Some(item.owner) && (item.key.is_none() || item.current),
                self.tree.node_path(item.owner),
                item.key,
                item.clip
            );
        }
        out
    }
    fn locate(&mut self, filter: Filter) -> Locator<'_> {
        Locator {
            ui: self,
            parents: Vec::new(),
            filter,
        }
    }
    pub fn by_role(&mut self, role: Role) -> Locator<'_> {
        self.locate(Filter {
            role: Some(role),
            ..Default::default()
        })
    }
    pub fn by_test_id(&mut self, id: &str) -> Locator<'_> {
        self.locate(Filter {
            test_id: Some(id.into()),
            ..Default::default()
        })
    }
    pub fn by_text(&mut self, text: &str) -> Locator<'_> {
        self.locate(Filter {
            text: Some(text.into()),
            ..Default::default()
        })
    }
    pub fn input(&mut self, label: &str) -> Locator<'_> {
        self.locate(Filter {
            input: true,
            label: Some(label.into()),
            ..Default::default()
        })
    }
    named!(button, Button);
    named!(checkbox, CheckBox);
    // An option of a radio group or of a segmented control.
    named!(radio, RadioButton);
    named!(tab, Tab);
    named!(tree_item, TreeItem);
    named!(dialog, Dialog);
    named!(option, ListBoxOption);
    named!(row, Row);
    named!(cell, GridCell);
    named!(menu_item, MenuItem);
    /// Expects `text` on screen and in the semantic tree, where assistive
    /// technology finds it: as a name or a value, or within the description of a
    /// node, as a field's hint and error are. Text that is only painted fails;
    /// `by_text` still finds it, to click it.
    #[track_caller]
    pub fn expect_text(&mut self, text: &str) {
        let found = self.by_text(text).resolve();
        let described = || {
            self.semantics()
                .iter()
                .any(|n| n.node.description().is_some_and(|said| said.contains(text)))
        };
        // A node made up for painted text has nothing but it.
        let painted_only = !self.semantics().iter().any(|n| n.id == found.id);
        assert!(
            !painted_only || described(),
            "{text:?} is painted, but no node of the semantic tree carries it, so assistive \
             technology does not get it. Painted text of your own needs an accessible_label.\n{}",
            self.dump()
        );
        self.by_text(text).expect_visible();
    }
    /// Which one of several alike `node` is: its kind, its place, the name
    /// read before it and the first one inside it.
    fn whereabouts(&self, node: &SemanticNode) -> String {
        let all = self.semantics();
        let at = all.iter().position(|n| n.id == node.id).unwrap_or(0);
        let named = |n: &&SemanticNode| !n.name().trim().is_empty();
        let before = all[..at].iter().rev().find(named).map(|n| n.name());
        let inside = all[at + 1..]
            .iter()
            .find(|n| n.owner != node.owner && named(n))
            .map(|n| n.name());
        format!(
            "{:?} at {:?}, after {:?}, with {:?} next",
            node.node.role(),
            node.bounds,
            before.unwrap_or_default(),
            inside.unwrap_or_default(),
        )
    }
    #[track_caller]
    pub fn assert_accessible(&self) {
        let mut ids = std::collections::HashSet::from([WINDOW_ROOT_ID]);
        for n in self.semantics() {
            assert!(
                ids.insert(n.id),
                "duplicate semantic key {:?} in {}",
                n.key,
                self.dump()
            );
            assert!(
                ids.contains(&n.parent),
                "missing semantic parent in {}",
                self.dump()
            );
            if matches!(
                n.node.role(),
                Role::Button
                    | Role::CheckBox
                    | Role::RadioButton
                    | Role::TextInput
                    | Role::PasswordInput
                    | Role::Tab
                    | Role::TreeItem
            ) {
                assert!(
                    !n.name().trim().is_empty(),
                    "unnamed control\n{}",
                    self.dump()
                );
            }
            // A list in a dropdown takes no focus: its field names it.
            if matches!(
                n.node.role(),
                Role::Grid | Role::Table | Role::Tree | Role::ListBox | Role::List
            ) && n.node.supports_action(Action::Focus)
            {
                assert!(
                    !n.name().trim().is_empty(),
                    "unnamed table, list or tree: {}\n{}",
                    self.whereabouts(&n),
                    self.dump()
                );
            }
        }
        if let Some(id) = self.focused() {
            assert!(
                self.semantics()
                    .iter()
                    .any(|n| n.owner == id && visible(n) && !n.node.is_disabled()),
                "inaccessible focus\n{}",
                self.dump()
            );
        }
    }
}
fn visible(n: &SemanticNode) -> bool {
    n.visible_bounds().area() > 0. && !n.node.is_hidden()
}
/// Rows, cells and options that repeat the text of what they contain.
fn is_item(n: &SemanticNode) -> bool {
    matches!(
        n.node.role(),
        Role::Row | Role::GridCell | Role::ListBoxOption | Role::TreeItem
    )
}
/// One place on screen can have several nodes with the same text: a row, its cell
/// and the label or control inside the cell. Keeps the most specific interactive one.
fn one_per_place(tree: &UiTree, nodes: &[SemanticNode], found: &mut Vec<SemanticNode>) {
    // Table cells and list rows are virtual: the views inside them are not their
    // semantic children, only tree descendants drawn within their bounds.
    let inside = |n: &SemanticNode, item: &SemanticNode| {
        n.id != item.id
            && n.node.role() != item.node.role()
            && (within(nodes, n, item.id)
                || item.key.is_some()
                    && n.owner != item.owner
                    && tree.is_descendant_of(n.owner, item.owner)
                    && item.bounds.contains(n.bounds.center()))
    };
    let items: Vec<_> = found.iter().filter(|n| is_item(n)).cloned().collect();
    if items.is_empty() {
        return;
    }
    // Plain text belongs to the item around it.
    found.retain(|n| n.node.role() != Role::Label || !items.iter().any(|item| inside(n, item)));
    // An item gives way to a more specific item or control inside it.
    let rest = found.clone();
    found.retain(|item| !is_item(item) || !rest.iter().any(|n| inside(n, item)));
}
/// Roles and names from the root to `n`.
fn path(nodes: &[SemanticNode], n: &SemanticNode) -> String {
    let mut parts = Vec::new();
    let mut next = Some(n);
    while let Some(n) = next {
        let mut part = format!("{:?}", n.node.role());
        if !n.name().is_empty() {
            let mut name: String = n.name().chars().take(60).collect();
            if name.len() < n.name().len() {
                name.push_str("...");
            }
            let _ = write!(part, " {name:?}");
        }
        if let Some(id) = &n.test_id {
            let _ = write!(part, " [{id}]");
        }
        parts.push(part);
        next = nodes.iter().find(|p| p.id == n.parent);
    }
    parts.reverse();
    parts.join(" > ")
}
/// A bounded list for failure messages.
fn listing<'a>(
    nodes: &[SemanticNode],
    picks: impl IntoIterator<Item = &'a SemanticNode>,
) -> String {
    const LIMIT: usize = 10;
    let mut picks = picks.into_iter();
    let mut out = String::new();
    for n in picks.by_ref().take(LIMIT) {
        let _ = writeln!(out, "  {}", path(nodes, n));
    }
    let more = picks.count();
    if more > 0 {
        let _ = writeln!(out, "  and {more} more");
    }
    out.push_str("For the full tree, print ui.dump() before this call.");
    out
}
fn within(nodes: &[SemanticNode], n: &SemanticNode, scope: SemanticId) -> bool {
    let mut parent = n.parent;
    while parent != scope {
        if parent == WINDOW_ROOT_ID {
            return false;
        }
        let Some(p) = nodes.iter().find(|n| n.id == parent) else {
            return false;
        };
        parent = p.parent;
    }
    true
}

impl<'a> Locator<'a> {
    pub fn name(mut self, label: &str) -> Self {
        self.filter.label = Some(label.into());
        self
    }
    pub fn by_role(mut self, role: Role) -> Self {
        self.parents.push(std::mem::take(&mut self.filter));
        self.filter.role = Some(role);
        self
    }
    scoped!(button, Button);
    scoped!(checkbox, CheckBox);
    scoped!(radio, RadioButton);
    scoped!(tab, Tab);
    scoped!(tree_item, TreeItem);
    scoped!(dialog, Dialog);
    scoped!(option, ListBoxOption);
    scoped!(row, Row);
    scoped!(cell, GridCell);
    scoped!(menu_item, MenuItem);
    /// A text box, password box or number field inside this one.
    pub fn input(mut self, label: &str) -> Self {
        self.parents.push(std::mem::take(&mut self.filter));
        self.filter.input = true;
        self.name(label)
    }
    /// What shows `text` inside this one.
    pub fn by_text(mut self, text: &str) -> Self {
        self.parents.push(std::mem::take(&mut self.filter));
        self.filter.text = Some(text.into());
        self
    }
    /// The view with this `test_id` inside this one.
    pub fn by_test_id(mut self, id: &str) -> Self {
        self.parents.push(std::mem::take(&mut self.filter));
        self.filter.test_id = Some(id.into());
        self
    }
    #[track_caller]
    fn matches(&mut self) -> Vec<SemanticNode> {
        self.ui.pump_frame();
        let nodes = self.ui.semantics();
        let mut scope = WINDOW_ROOT_ID;
        for p in &self.parents {
            let candidates = nodes
                .iter()
                .filter(|n| p.matches(n) && within(&nodes, n, scope))
                .collect::<Vec<_>>();
            assert!(
                candidates.len() == 1,
                "expected one scope {p}, found {}\n{}",
                candidates.len(),
                listing(&nodes, candidates.iter().copied())
            );
            scope = candidates[0].id;
        }
        let mut matches = nodes
            .iter()
            .filter(|n| {
                self.filter.matches(n) && (scope == WINDOW_ROOT_ID || within(&nodes, n, scope))
            })
            .cloned()
            .collect::<Vec<_>>();
        if self.filter.text.is_some() && self.filter.role.is_none() {
            one_per_place(&self.ui.tree, &nodes, &mut matches);
        }
        if !matches.is_empty() {
            return matches;
        }
        let Some(text) = &self.filter.text else {
            return matches;
        };
        // Custom paint can have visible text even without a dedicated accessible
        // node. Preserve the owner and the command clip for a routed click.
        let root = nodes.iter().find(|n| n.id == scope).map(|n| n.owner);
        self.ui
            .text_runs()
            .into_iter()
            .filter(|r| {
                r.text == *text && root.is_none_or(|id| self.ui.tree.is_descendant_of(r.owner, id))
            })
            .map(|run| {
                let mut node = sagui_core::accesskit::Node::new(Role::Label);
                node.set_value(run.text);
                SemanticNode {
                    id: sagui_core::tree::node_id_to_a11y(run.owner),
                    parent: scope,
                    owner: run.owner,
                    key: None,
                    current: false,
                    test_id: None,
                    bounds: run.bounds,
                    clip: run.clip,
                    check_bounds: None,
                    disclosure_bounds: None,
                    node,
                }
            })
            .collect()
    }
    #[track_caller]
    pub fn resolve(&mut self) -> SemanticNode {
        let mut found = self.matches();
        if found.is_empty() {
            panic!("No match for {}. Nearest:\n{}", self.filter, self.nearest());
        }
        assert!(
            found.len() == 1,
            "expected one {}, found {}\n{}",
            self.filter,
            found.len(),
            listing(&self.ui.semantics(), &found)
        );
        found.pop().unwrap()
    }
    /// Nodes of the wanted role first, then by how close their name is.
    fn nearest(&self) -> String {
        let nodes = self.ui.semantics();
        let wanted = self.filter.label.as_ref().or(self.filter.text.as_ref());
        let other_role =
            |n: &SemanticNode| self.filter.role.is_some_and(|role| role != n.node.role());
        let mut picks: Vec<_> = nodes
            .iter()
            .filter(|n| !n.name().is_empty() || !other_role(n))
            .collect();
        picks.sort_by_cached_key(|n| {
            (
                other_role(n),
                wanted.map_or(0, |wanted| distance(wanted, n.name())),
            )
        });
        listing(&nodes, picks)
    }
    fn describe(&self, n: &SemanticNode) -> String {
        listing(&self.ui.semantics(), [n])
    }
    #[track_caller]
    fn point(&mut self, part: impl FnOnce(&SemanticNode) -> Rect) -> Point {
        let n = self.resolve();
        let bounds = part(&n).intersect(n.clip);
        assert!(
            visible(&n) && bounds.area() > 0. && !n.node.is_disabled(),
            "hidden, clipped or disabled {}\n{}",
            self.filter,
            self.describe(&n)
        );
        let p = bounds.center();
        let hit = self.ui.hit_test(p);
        assert!(
            hit.is_some_and(|id| self.ui.tree.is_descendant_of(id, n.owner)),
            "covered target {} at {p:?} by {}\n{}",
            self.filter,
            hit.map_or_else(|| "nothing".into(), |id| self.ui.tree.node_path(id)),
            self.describe(&n)
        );
        p
    }
    /// Scrolls a list or table to the row that `filter` names, unless it is
    /// there already. `scopes` is how many of the parents it is inside.
    #[track_caller]
    fn reveal(&mut self, filter: &Filter, scopes: usize) {
        self.ui.pump_frame();
        let nodes = self.ui.semantics();
        let mut root = WINDOW_ROOT_ID;
        let mut owner = None;
        for parent in &self.parents[..scopes] {
            let found: Vec<_> = nodes
                .iter()
                .filter(|n| parent.matches(n) && within(&nodes, n, root))
                .collect();
            assert!(
                found.len() == 1,
                "expected one scope {parent}, found {}\n{}",
                found.len(),
                listing(&nodes, found.iter().copied())
            );
            root = found[0].id;
            owner = Some(found[0].owner);
        }
        if nodes
            .iter()
            .any(|n| filter.matches(n) && within(&nodes, n, root))
        {
            return;
        }
        let (Some(role), Some(label)) = (filter.role, &filter.label) else {
            return;
        };
        let mut found = self.ui.tree.reveal_virtual(role, label, owner);
        // A cell is found by the name of its row.
        if found == 0 && role == Role::GridCell {
            found = self.ui.tree.reveal_virtual(Role::Row, label, owner);
        }
        assert_eq!(
            found, 1,
            "expected one virtual item {filter}, found {found}"
        );
    }

    #[track_caller]
    pub fn scroll_into_view(&mut self) {
        // The scopes first: a row has to be there before a cell of it can be.
        for scope in 0..self.parents.len() {
            let filter = self.parents[scope].clone();
            self.reveal(&filter, scope);
        }
        if self.matches().is_empty() {
            let filter = self.filter.clone();
            self.reveal(&filter, self.parents.len());
        }
        for _ in 0..16 {
            let n = self.resolve();
            if n.visible_bounds() == n.bounds {
                break;
            }
            self.ui.tree.reveal(n.owner, n.bounds);
            if !self.ui.tree.needs_redraw() {
                break;
            }
        }
        self.expect_visible();
    }

    #[track_caller]
    pub fn click(&mut self) {
        let p = self.point(|n| n.bounds);
        self.ui.click_at(p);
    }
    #[track_caller]
    pub fn double_click(&mut self) {
        let p = self.point(|n| n.bounds);
        self.ui.double_click_at(p);
    }
    /// A right click, which opens a context menu.
    #[track_caller]
    pub fn right_click(&mut self) {
        let p = self.point(|n| n.bounds);
        self.ui.right_click_at(p);
    }
    pub fn tap(&mut self) {
        let p = self.point(|n| n.bounds);
        self.ui.tap_at(p);
    }
    pub fn wheel(&mut self, dx: f64, dy: f64) {
        let p = self.point(|n| n.bounds);
        self.ui.wheel_at(p, dx, dy);
    }
    /// The middle of the element, such as to drag something else onto it:
    /// `let to = ui.by_test_id("target").center(); ui.button("A").drag_to(to);`
    #[track_caller]
    pub fn center(&mut self) -> Point {
        self.point(|n| n.bounds)
    }
    #[track_caller]
    pub fn drag_to(&mut self, end: Point) {
        let p = self.point(|n| n.bounds);
        self.ui.drag(p, end);
    }
    pub fn type_text(&mut self, text: &str) {
        self.click();
        self.expect_focused();
        self.ui.type_text(text);
    }
    pub fn fill(&mut self, text: &str) {
        self.click();
        self.expect_focused();
        self.ui.press_key(Key::Char('a'), Modifiers::CTRL);
        if text.is_empty() {
            self.ui.press_key(Key::Backspace, Modifiers::empty());
        } else {
            self.ui.type_text(text);
        }
    }
    pub fn perform(&mut self, action: Action) {
        let n = self.resolve();
        self.ui.perform_accessibility_action(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: n.id,
            data: None,
        });
    }
    pub fn select(&mut self) {
        // The leading gutter of a tree row is reserved for selection.
        let pos = self.point(|n| {
            if n.node.role() == Role::TreeItem {
                Rect::new(n.bounds.x0, n.bounds.y0, n.bounds.x0 + 2., n.bounds.y1)
            } else {
                n.bounds
            }
        });
        self.ui.click_at(pos);
        self.expect_selected();
    }
    pub fn check(&mut self) {
        self.set_checked(true);
    }
    pub fn uncheck(&mut self) {
        self.set_checked(false);
    }
    fn set_checked(&mut self, checked: bool) {
        let desired = if checked {
            Toggled::True
        } else {
            Toggled::False
        };
        let prior = self
            .resolve()
            .node
            .toggled()
            .expect("control does not expose checked state");
        if prior != desired {
            let p = self.point(|n| n.check_bounds.unwrap_or(n.bounds));
            self.ui.click_at(p);
            if !checked
                && prior == Toggled::Mixed
                && self.resolve().node.toggled() == Some(Toggled::True)
            {
                let p = self.point(|n| n.check_bounds.unwrap_or(n.bounds));
                self.ui.click_at(p);
            }
        }
        assert_eq!(self.resolve().node.toggled(), Some(desired));
    }
    pub fn expand(&mut self) {
        self.set_expanded(true);
    }
    pub fn collapse(&mut self) {
        self.set_expanded(false);
    }
    fn set_expanded(&mut self, expanded: bool) {
        if self.resolve().node.is_expanded() != Some(expanded) {
            let p = self.point(|n| n.disclosure_bounds.expect("no disclosure target"));
            self.ui.click_at(p);
        }
        assert_eq!(self.resolve().node.is_expanded(), Some(expanded));
    }
    pub fn bounds(&mut self) -> Rect {
        self.resolve().bounds
    }
    #[track_caller]
    pub fn expect_count(&mut self, count: usize) {
        let found = self.matches();
        assert_eq!(
            found.len(),
            count,
            "{}\n{}",
            self.filter,
            listing(&self.ui.semantics(), &found)
        );
    }
    #[track_caller]
    pub fn expect_visible(&mut self) {
        let n = self.resolve();
        assert!(visible(&n), "hidden {}\n{}", self.filter, self.describe(&n));
    }
    pub fn expect_hidden(&mut self) {
        assert!(self.matches().iter().all(|n| !visible(n)));
    }
    pub fn expect_focused(&mut self) {
        assert_eq!(Some(self.resolve().owner), self.ui.focused());
    }
    pub fn expect_enabled(&mut self) {
        assert!(!self.resolve().node.is_disabled());
    }
    pub fn expect_disabled(&mut self) {
        assert!(self.resolve().node.is_disabled());
    }
    pub fn expect_checked(&mut self) {
        assert_eq!(self.resolve().node.toggled(), Some(Toggled::True));
    }
    pub fn expect_unchecked(&mut self) {
        assert_eq!(self.resolve().node.toggled(), Some(Toggled::False));
    }
    pub fn expect_mixed(&mut self) {
        assert_eq!(self.resolve().node.toggled(), Some(Toggled::Mixed));
    }
    pub fn expect_selected(&mut self) {
        assert_eq!(self.resolve().node.is_selected(), Some(true));
    }
    /// Expects the field to be marked invalid, with `message` in its description,
    /// which is how assistive technology says it.
    #[track_caller]
    pub fn expect_error(&mut self, message: &str) {
        let n = self.resolve();
        let described = n.node.description().unwrap_or_default();
        assert!(
            n.node.invalid().is_some() && described.contains(message),
            "expected the error {message:?} on {}, described {described:?}\n{}",
            self.filter,
            self.describe(&n)
        );
    }
    #[track_caller]
    pub fn expect_value(&mut self, value: &str) {
        let n = self.resolve();
        assert_ne!(n.node.role(), Role::PasswordInput);
        assert_eq!(n.node.value(), Some(value));
    }
    pub fn expect_right_of(&mut self, other: Rect) {
        assert!(self.bounds().x0 >= other.x1);
    }
    pub fn expect_same_width_as(&mut self, other: Rect) {
        assert!((self.bounds().width() - other.width()).abs() < 0.5);
    }
    pub fn expect_unclipped(&mut self) {
        let n = self.resolve();
        assert_eq!(n.bounds, n.visible_bounds());
    }
}

fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.chars().take(100).count()).collect();
    for (i, x) in a.chars().take(100).enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.chars().take(100).enumerate() {
            let next = (row[j] + 1)
                .min(row[j + 1] + 1)
                .min(prev + usize::from(x != y));
            prev = std::mem::replace(&mut row[j + 1], next);
        }
    }
    *row.last().unwrap()
}
