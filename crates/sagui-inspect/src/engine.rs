//! Reads a widget tree, finds widgets in it and acts on them.

use crate::protocol::{Action, Details, Item, Performance};
use sagui_core::accesskit::{Role, Toggled};
use sagui_core::event::{Event, Key, Modifiers, MouseButton};
use sagui_core::geometry::{Point, Rect};
use sagui_core::id::NodeId;
use sagui_core::render::RenderList;
use sagui_core::tree::inspect::{NodeInfo, in_sagui};
use sagui_core::tree::{SemanticNode, UiTree, a11y_to_node_id, node_id_to_a11y};
use std::cell::Cell;
use std::collections::HashMap;

/// Brings layout, semantics and painted text up to date, as before a frame.
pub fn settle(tree: &mut UiTree) {
    for _ in 0..3 {
        tree.process_reactive_updates();
        let viewport = tree.viewport();
        if viewport.width > 0.0 {
            tree.layout(viewport);
        }
        // Kept in the nodes. The host draws its own list from them later.
        tree.paint(&mut RenderList::new());
    }
}

thread_local! {
    /// The number of the window that is read, which is part of its ids.
    static WINDOW: Cell<u32> = const { Cell::new(0) };
}

/// Runs `f` for the window with this number: ids made in it name the window, and ids of
/// other windows are refused.
pub fn in_window<R>(number: u32, f: impl FnOnce() -> R) -> R {
    let before = WINDOW.replace(number);
    let result = f();
    WINDOW.set(before);
    result
}

/// `#12`, or `#2:12` in the window with number 2.
pub fn id_text(id: NodeId) -> String {
    let raw = node_id_to_a11y(id).0;
    let (version, index) = (raw >> 32, raw & 0xffff_ffff);
    let window = match WINDOW.get() {
        0 => String::new(),
        number => format!("{number}:"),
    };
    if version == 1 {
        format!("#{window}{index}")
    } else {
        format!("#{window}{index}.{version}")
    }
}

/// The number of the window that an id names. `None` for anything else than an id.
pub fn window_of(target: &str) -> Option<u32> {
    let text = target.trim().strip_prefix('#')?;
    let node = text.split(['/', ' ']).next()?;
    match node.split_once(':') {
        Some((number, _)) => number.parse().ok(),
        None => Some(0),
    }
}

/// A key as part of an id: without signs that would end it, or that nobody can see or type.
pub fn key_text(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let last = key.chars().count().saturating_sub(1);
    for (i, c) in key.chars().enumerate() {
        if matches!(c, '%' | '>')
            || crate::limits::is_odd(c)
            || (c.is_whitespace() && (c != ' ' || i == last))
        {
            let mut bytes = [0; 4];
            for b in c.encode_utf8(&mut bytes).bytes() {
                out += &format!("%{b:02X}");
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn key_of(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, more @ ..] = rest {
        let hex = more
            .get(..2)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex.filter(|_| *first == b'%') {
            Some(byte) => {
                out.push(byte);
                rest = &more[2..];
            }
            None => {
                out.push(*first);
                rest = more;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_id(text: &str) -> Option<(NodeId, Option<String>)> {
    let text = text.strip_prefix('#')?;
    let (node, key) = match text.split_once('/') {
        Some((node, key)) => (node, Some(key)),
        None => (text, None),
    };
    let node = node.split_once(':').map_or(node, |(_, node)| node);
    let (index, version) = node.split_once('.').unwrap_or((node, "1"));
    let raw =
        (u64::from(version.parse::<u32>().ok()?) << 32) | u64::from(index.parse::<u32>().ok()?);
    Some((
        a11y_to_node_id(sagui_core::accesskit::NodeId(raw)),
        key.map(key_of),
    ))
}

pub fn edges(r: Rect) -> [f64; 4] {
    [r.x0, r.y0, r.x1, r.y1].map(|v| (v * 10.0).round() / 10.0)
}

pub fn kind_of(role: Role) -> &'static str {
    match role {
        Role::Button | Role::DefaultButton => "button",
        Role::TextInput | Role::MultilineTextInput | Role::SearchInput => "input",
        Role::PasswordInput => "password",
        Role::SpinButton => "number",
        Role::CheckBox => "checkbox",
        Role::Switch => "switch",
        Role::RadioButton => "radio",
        Role::RadioGroup => "choices",
        Role::ComboBox | Role::EditableComboBox => "select",
        Role::ListBox | Role::List => "list",
        Role::ListBoxOption | Role::ListItem => "option",
        Role::Grid | Role::Table | Role::TreeGrid => "table",
        Role::Row => "row",
        Role::GridCell | Role::Cell => "cell",
        Role::ColumnHeader => "column",
        Role::Tree => "tree",
        Role::TreeItem => "tree_item",
        Role::Tab => "tab",
        Role::TabList => "tabs",
        Role::Label => "text",
        Role::Heading => "heading",
        Role::Dialog | Role::AlertDialog => "dialog",
        Role::Menu | Role::MenuBar => "menu",
        Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio => "menu_item",
        Role::Slider => "slider",
        Role::DateInput | Role::DateTimeInput => "date",
        Role::TimeInput => "time",
        Role::Link => "link",
        Role::Image => "image",
        Role::ProgressIndicator => "progress",
        Role::Status | Role::Alert => "message",
        Role::ScrollView | Role::ScrollBar => "scroll",
        Role::Tooltip => "tooltip",
        Role::Splitter => "splitter",
        _ => "group",
    }
}

/// Whether a user can do something with it.
pub fn interactive(role: Role) -> bool {
    matches!(
        kind_of(role),
        "button"
            | "input"
            | "password"
            | "number"
            | "checkbox"
            | "switch"
            | "radio"
            | "select"
            | "tab"
            | "menu_item"
            | "slider"
            | "link"
    )
}

pub fn is_editor(role: Role) -> bool {
    matches!(kind_of(role), "input" | "password" | "number")
}

/// `TextBlockWidget` as `text_block`.
fn plain_name(widget: &str) -> String {
    let widget = widget.split('<').next().unwrap_or(widget);
    let widget = widget.trim_end_matches('>');
    let widget = widget.strip_suffix("Widget").unwrap_or(widget);
    let mut out = String::new();
    for (i, c) in widget.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    if out.is_empty() { "view".into() } else { out }
}

fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 120 {
        text.chars().take(117).collect::<String>() + "..."
    } else {
        text
    }
}

/// The line of the application a widget comes from: its own, or that of the nearest
/// view around it which the application made.
pub fn source_of(tree: &UiTree, mut id: NodeId) -> Option<String> {
    loop {
        let info = tree.node_info(id)?;
        if let Some(source) = info.source
            && !in_sagui(source)
        {
            return Some(format!(
                "{}:{}",
                source.file().replace('\\', "/"),
                source.line()
            ));
        }
        id = info.parent?;
    }
}

fn states(tree: &UiTree, n: &SemanticNode) -> Vec<String> {
    let node = &n.node;
    let mut out = Vec::new();
    let mut add = |on: bool, text: &str| {
        if on {
            out.push(text.to_owned());
        }
    };
    add(node.is_disabled(), "disabled");
    add(
        tree.focused() == Some(n.owner) && (n.key.is_none() || n.current),
        "focused",
    );
    // The field that opened a list keeps the focus, while the arrows move in the list.
    let popup = || {
        let roots = tree.roots();
        let mut above = roots.iter().skip(1);
        above.any(|root| n.owner == *root || tree.is_descendant_of(n.owner, *root))
    };
    add(
        n.key.is_some() && n.current && tree.focused() != Some(n.owner) && popup(),
        "highlighted",
    );
    match node.toggled() {
        Some(Toggled::True) => add(true, "checked"),
        Some(Toggled::False) => add(true, "unchecked"),
        Some(Toggled::Mixed) => add(true, "partly checked"),
        None => {}
    }
    add(node.is_selected() == Some(true), "selected");
    add(node.is_expanded() == Some(true), "open");
    add(node.is_expanded() == Some(false), "closed");
    add(node.is_required(), "required");
    add(node.is_read_only(), "read only");
    if node.invalid().is_some() {
        add(
            true,
            &format!(
                "error: {:?}",
                short(node.description().unwrap_or("invalid"))
            ),
        );
    }
    if node.invalid().is_none()
        && let Some(hint) = node.description().filter(|d| !n.name().contains(d.trim()))
    {
        add(true, &format!("hint: {:?}", short(hint)));
    }
    let seen = n.visible_bounds();
    add(seen.width() <= 0.0 || seen.height() <= 0.0, "out of view");
    out
}

/// What a widget is and says, without its place in the tree.
fn describe(tree: &UiTree, info: &NodeInfo<'_>, semantic: Option<&SemanticNode>) -> Item {
    let mut item = Item {
        id: id_text(info.id),
        kind: plain_name(info.name),
        bounds: edges(info.bounds),
        source: source_of(tree, info.id),
        widget: info.name.to_owned(),
        ..Item::default()
    };
    if item.kind == "stack_panel" {
        let kids = tree.shown_children(info.id);
        let at = |i: usize| kids.get(i).and_then(|k| tree.bounds(k.0));
        item.kind = match (at(0), at(1)) {
            (Some(a), Some(b)) if b.x0 >= a.x1 - 0.5 && a.y0 < b.y1 && b.y0 < a.y1 => "row",
            _ => "col",
        }
        .into();
    }
    if let Some(n) = semantic {
        speak(tree, n, &mut item);
    }
    item
}

fn speak(tree: &UiTree, n: &SemanticNode, item: &mut Item) {
    let role = n.node.role();
    if role != Role::Group && role != Role::GenericContainer {
        item.kind = kind_of(role).into();
    }
    item.name = short(n.name());
    item.state = states(tree, n);
    if role == Role::PasswordInput {
        item.value = n.node.value().map(|v| "•".repeat(v.chars().count()));
    } else if role != Role::Label {
        item.value = n
            .node
            .value()
            .map(short)
            .or_else(|| n.node.numeric_value().map(|v| v.to_string()))
            .filter(|v| !v.is_empty() && *v != item.name);
    }
}

struct Reader<'a> {
    tree: &'a UiTree,
    own: HashMap<NodeId, SemanticNode>,
    drawn: HashMap<NodeId, Vec<SemanticNode>>,
    /// What fields draw, such as a counter or a placeholder.
    texts: HashMap<NodeId, Vec<String>>,
}

/// What a field shows besides what it is called and what is in it.
fn also_shows(n: &SemanticNode, item: &Item, texts: &[String]) -> Option<String> {
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let value = one_line(n.node.value().unwrap_or(""));
    let told = |text: &str| {
        value.contains(text)
            || n.name().contains(text)
            || n.node.description().is_some_and(|d| d.contains(text))
            || item.value.as_ref().is_some_and(|v| v.contains(text))
    };
    let mut extra: Vec<String> = Vec::new();
    for text in texts {
        let text = one_line(text);
        // Icons are letters of a font of their own.
        let icon = text.chars().any(|c| matches!(c, '\u{e000}'..='\u{f8ff}'));
        // The mark of a required field, in whatever language.
        let mark =
            text == "*" || n.node.is_required() && text.starts_with('(') && text.ends_with(')');
        if !text.is_empty() && !mark && !icon && !told(&text) && !extra.contains(&text) {
            extra.push(text);
        }
    }
    extra.truncate(3);
    let extra: Vec<String> = extra.iter().map(|t| format!("{:?}", short(t))).collect();
    (!extra.is_empty()).then(|| format!("shows {}", extra.join(" ")))
}

/// An item with the items inside it.
struct Branch {
    item: Item,
    /// Has a meaning of its own to a user.
    spoken: bool,
    children: Vec<Branch>,
}

impl<'a> Reader<'a> {
    fn new(tree: &'a UiTree) -> Self {
        Self::of(tree, tree.semantics())
    }

    /// Reading what all widgets mean takes most of the time, so it is done once.
    fn of(tree: &'a UiTree, nodes: Vec<SemanticNode>) -> Self {
        let (mut own, mut drawn) = (HashMap::new(), HashMap::<_, Vec<_>>::new());
        let mut texts = HashMap::<_, Vec<_>>::new();
        for n in &nodes {
            // Never of a password, which may be on show.
            let field = matches!(kind_of(n.node.role()), "input" | "number" | "select");
            if field && n.key.is_none() {
                texts.insert(n.owner, Vec::new());
            }
        }
        if !texts.is_empty() {
            for run in tree.text_runs() {
                let seen = run.visible_bounds();
                if let Some(texts) = texts.get_mut(&run.owner)
                    && seen.width() > 0.0
                    && seen.height() > 0.0
                {
                    texts.push(run.text);
                }
            }
        }
        for n in nodes {
            if n.key.is_some() {
                drawn.entry(n.owner).or_default().push(n);
            } else {
                own.insert(n.owner, n);
            }
        }
        Self {
            tree,
            own,
            drawn,
            texts,
        }
    }

    fn branch(&self, id: NodeId) -> Option<Branch> {
        let info = self.tree.node_info(id)?;
        let semantic = self.own.get(&id);
        let mut item = describe(self.tree, &info, semantic);
        if let (Some(n), Some(texts)) = (semantic, self.texts.get(&id)) {
            item.state.extend(also_shows(n, &item, texts));
        }
        let mut children = self.virtual_children(id, node_id_to_a11y(id), &item);
        children.extend(
            self.tree
                .shown_children(id)
                .into_iter()
                .filter_map(|(child, _)| self.branch(child)),
        );
        Some(Branch {
            spoken: semantic.is_some(),
            item,
            children,
        })
    }

    fn virtual_children(
        &self,
        owner: NodeId,
        parent: sagui_core::accesskit::NodeId,
        host: &Item,
    ) -> Vec<Branch> {
        let Some(all) = self.drawn.get(&owner) else {
            return Vec::new();
        };
        let ids: std::collections::HashSet<_> = all.iter().map(|n| n.id).collect();
        let known = |id| ids.contains(&id);
        all.iter()
            .filter(|n| {
                n.parent == parent || (parent == node_id_to_a11y(owner) && !known(n.parent))
            })
            .map(|n| {
                let mut item = Item {
                    id: format!("{}/{}", host.id, key_text(n.key.as_deref().unwrap_or(""))),
                    bounds: edges(n.bounds),
                    source: host.source.clone(),
                    widget: host.widget.clone(),
                    kind: "part".into(),
                    ..Item::default()
                };
                speak(self.tree, n, &mut item);
                Branch {
                    item,
                    spoken: true,
                    children: self.virtual_children(owner, n.id, host),
                }
            })
            .collect()
    }
}

/// Leaves out what only holds something else.
fn prune(branch: Branch) -> Vec<Branch> {
    let children: Vec<Branch> = branch.children.into_iter().flat_map(prune).collect();
    let quiet = !branch.spoken
        || (branch.item.kind == "text" && branch.item.name.is_empty())
        || (branch.item.name.is_empty() && branch.item.kind == "scroll" && children.len() == 1);
    if quiet && children.len() < 2 {
        return children;
    }
    // The name of a control is often drawn by a text inside it.
    let children = if children.len() == 1
        && children[0].children.is_empty()
        && children[0].item.kind == "text"
        && children[0].item.name == branch.item.name
    {
        Vec::new()
    } else {
        children
    };
    vec![Branch {
        item: branch.item,
        spoken: branch.spoken,
        children,
    }]
}

fn flatten(branches: Vec<Branch>, depth: usize, out: &mut Vec<Item>) {
    for mut b in branches {
        b.item.depth = depth;
        out.push(b.item);
        flatten(b.children, depth + 1, out);
    }
}

/// The tree as a list, parents first.
pub fn outline(tree: &UiTree, under: Option<NodeId>, full: bool) -> Vec<Item> {
    list(&Reader::new(tree), under, full)
}

/// The tree to compare with another one. What is behind a dialog is there as well, since it
/// is not gone.
pub fn everything(tree: &UiTree) -> Vec<Item> {
    list(&Reader::of(tree, tree.semantics_of_all()), None, false)
}

fn list(reader: &Reader<'_>, under: Option<NodeId>, full: bool) -> Vec<Item> {
    let tree = reader.tree;
    let roots = under.map_or_else(|| tree.roots(), |id| vec![id]);
    let branches = roots.into_iter().filter_map(|id| reader.branch(id));
    let branches: Vec<Branch> = if full {
        branches.collect()
    } else {
        branches.flat_map(prune).collect()
    };
    let mut out = Vec::new();
    flatten(branches, 0, &mut out);
    let more = out.len().saturating_sub(MOST);
    if more > 0 {
        out.truncate(MOST);
        out.push(Item {
            id: MORE.into(),
            kind: "more".into(),
            name: format!(
                "{more} widgets are left out, so nothing here tells of them. Look under one of those above."
            ),
            ..Item::default()
        });
    }
    out
}

/// The id of the last line of a tree that is not whole.
pub const MORE: &str = crate::protocol::MORE;

/// Widgets in one answer.
const MOST: usize = 5000;

/// The line of one widget, without looking at any other.
pub(crate) fn line_of(tree: &UiTree, nodes: &[SemanticNode], id: NodeId) -> String {
    let own = nodes.iter().find(|n| n.owner == id && n.key.is_none());
    tree.node_info(id)
        .map_or(String::new(), |info| describe(tree, &info, own).line())
}

/// What the outline in the application says about a widget: its kind and name.
pub fn title(tree: &UiTree, id: NodeId) -> String {
    let nodes = tree.semantics();
    let own = nodes.iter().find(|n| n.owner == id && n.key.is_none());
    let Some(info) = tree.node_info(id) else {
        return String::new();
    };
    let item = describe(tree, &info, own);
    if item.name.is_empty() {
        item.kind
    } else {
        let name: String = item.name.chars().take(30).collect();
        format!("{} {name:?}", item.kind)
    }
}

/// A place to act on.
#[derive(Debug, Clone)]
pub struct Spot {
    pub id: NodeId,
    pub key: Option<String>,
    pub bounds: Rect,
    pub clip: Rect,
    pub check: Option<Rect>,
    pub text: String,
}

impl Spot {
    pub fn target(&self) -> String {
        let id = id_text(self.id);
        self.key
            .as_ref()
            .map_or(id.clone(), |key| format!("{id}/{}", key_text(key)))
    }
}

/// Finds one widget: `#12`, `Save`, `button Save`, or `dialog Delete > button Delete`.
pub fn find(tree: &UiTree, target: &str) -> Result<Spot, String> {
    find_among(tree, &tree.semantics(), target)
}

fn find_among(tree: &UiTree, nodes: &[SemanticNode], target: &str) -> Result<Spot, String> {
    let mut within: Option<Spot> = None;
    for part in target.split(" > ") {
        within = Some(find_in(tree, nodes, part.trim(), within.as_ref())?);
    }
    within.ok_or_else(|| "Name a widget, such as Save, \"button Save\" or #12.".into())
}

fn spot(n: &SemanticNode) -> Spot {
    Spot {
        id: n.owner,
        key: n.key.clone(),
        bounds: n.bounds,
        clip: n.clip,
        check: n.check_bounds,
        text: format!("{} {:?}", kind_of(n.node.role()), n.name()),
    }
}

/// Without quotes around the whole of it.
fn unquote(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(text)
}

fn find_in(
    tree: &UiTree,
    nodes: &[SemanticNode],
    target: &str,
    within: Option<&Spot>,
) -> Result<Spot, String> {
    if target.starts_with('#') {
        if window_of(target).is_some_and(|w| w != WINDOW.get()) {
            return Err(format!(
                "{target} is in another window. Look at its tree again."
            ));
        }
        let (id, key) = parse_id(target).ok_or(format!("{target} is not an id"))?;
        if let Some(n) = nodes.iter().find(|n| n.owner == id && n.key == key) {
            return Ok(spot(n));
        }
        let info = tree
            .node_info(id)
            .filter(|_| key.is_none())
            .ok_or_else(|| format!("{target} is gone. Look at the tree again."))?;
        let whole = Rect::from_origin_size(Point::ORIGIN, tree.viewport());
        return Ok(Spot {
            id,
            key: None,
            bounds: info.bounds,
            clip: whole,
            check: None,
            text: plain_name(info.name),
        });
    }
    let wanted = unquote(target);
    let (kind, rest) = match target.split_once(' ') {
        Some((kind, rest)) => (Some(kind), unquote(rest.trim())),
        None => (None, wanted),
    };
    let inside = |n: &SemanticNode| {
        within.is_none_or(|w| {
            n.owner != w.id && tree.is_descendant_of(n.owner, w.id)
                || n.owner == w.id && n.key.is_some() && w.key.is_none()
                || w.key.is_some() && w.bounds.contains(n.bounds.center()) && n.key != w.key
        })
    };
    let candidates: Vec<&SemanticNode> = nodes.iter().filter(|n| inside(n)).collect();
    let holds = |n: &SemanticNode, text: &str| {
        n.node.role() != Role::PasswordInput && n.node.value() == Some(text)
    };
    let lower = wanted.to_lowercase();
    let of_kind = |n: &SemanticNode| kind == Some(kind_of(n.node.role()));
    type Try<'a> = Box<dyn Fn(&SemanticNode) -> bool + 'a>;
    let tries: [Try<'_>; 6] = [
        Box::new(|n| n.name() == wanted),
        Box::new(|n| of_kind(n) && n.name() == rest),
        Box::new(|n| kind.is_none() && kind_of(n.node.role()) == wanted),
        Box::new(|n| holds(n, wanted)),
        Box::new(|n| of_kind(n) && holds(n, rest)),
        Box::new(|n| !lower.is_empty() && n.name().to_lowercase().contains(&lower)),
    ];
    for matches in &tries {
        let mut found: Vec<&SemanticNode> =
            candidates.iter().copied().filter(|n| matches(n)).collect();
        if found.len() > 1 {
            // A text inside a control or row that says the same is the same place, and so
            // is a cell of a row.
            let all = found.clone();
            found.retain(|n| {
                !all.iter().any(|o| {
                    o.id != n.id
                        && matches!(n.node.role(), Role::Label | Role::Row | Role::Group)
                        && !matches!(o.node.role(), Role::Label | Role::Group)
                        && (o.bounds.contains(n.bounds.center())
                            || n.bounds.contains(o.bounds.center()))
                })
            });
        }
        match found[..] {
            [] => {}
            [one] => return Ok(spot(one)),
            _ => {
                let mut message = format!("{} widgets match {target:?}:\n", found.len());
                for n in found.iter().take(8) {
                    message += &format!("  {}  {}\n", spot(n).target(), place(tree, nodes, n));
                }
                return Err(message
                    + "Give the id, or a widget around it: \"dialog Delete > button Delete\".");
            }
        }
    }
    let mut near: Vec<&SemanticNode> = candidates
        .iter()
        .copied()
        .filter(|n| !n.name().is_empty())
        .collect();
    near.sort_by_cached_key(|n| distance(&lower, &n.name().to_lowercase()));
    let mut message = format!("Nothing matches {target:?}. Closest:\n");
    for n in near.iter().take(6) {
        let s = spot(n);
        message += &format!("  {}  {}\n", s.target(), s.text);
    }
    Err(message.trim_end().to_owned())
}

/// A widget with what tells it from others of the same name.
fn place(tree: &UiTree, nodes: &[SemanticNode], n: &SemanticNode) -> String {
    let mut item = Item {
        kind: kind_of(n.node.role()).into(),
        ..Item::default()
    };
    speak(tree, n, &mut item);
    let mut out = item.line();
    let mut parent = n.parent;
    let around = std::iter::from_fn(|| {
        let up = nodes.iter().find(|o| o.id == parent)?;
        parent = up.parent;
        Some(up)
    })
    .take(100)
    .find(|o| !o.name().is_empty());
    let at = nodes.iter().position(|o| o.id == n.id).unwrap_or(0);
    let before = || {
        nodes[..at].iter().rev().take(200).find(|o| {
            let control = nodes
                .iter()
                .any(|p| p.id == o.parent && interactive(p.node.role()));
            matches!(o.node.role(), Role::Label | Role::Heading)
                && !o.name().trim().is_empty()
                && !control
        })
    };
    if let Some(o) = around {
        out += &format!(", in {} {:?}", kind_of(o.node.role()), short(o.name()));
    } else if let Some(o) = before() {
        out += &format!(", after {:?}", short(o.name()));
    }
    if let Some(source) = source_of(tree, n.owner) {
        out += &format!("  {source}");
    }
    out
}

/// Letters to change to get from one text to the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().take(60).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().take(60).enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (last + usize::from(x != *y))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            last = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

/// Scrolls until the whole widget shows, as far as it can.
pub fn reveal(tree: &mut UiTree, target: &str) -> Result<Spot, String> {
    let mut spot = find(tree, target)?;
    for _ in 0..16 {
        if spot.bounds.intersect(spot.clip) == spot.bounds {
            break;
        }
        let before = spot.bounds;
        tree.reveal(spot.id, spot.bounds);
        settle(tree);
        spot = find(tree, &spot.target())?;
        if spot.bounds == before {
            break;
        }
    }
    Ok(spot)
}

/// Where a widget and all around it are, to scroll back to later.
pub struct Places {
    target: String,
    spot: Rect,
    /// From the widget up.
    path: Vec<(NodeId, Rect)>,
}

pub fn places(tree: &UiTree, target: &str) -> Option<Places> {
    let spot = find(tree, target).ok()?;
    let mut path = Vec::new();
    let mut at = Some(spot.id);
    while let Some(info) = at.and_then(|id| tree.node_info(id)) {
        path.push((info.id, info.bounds));
        at = info.parent;
    }
    Some(Places {
        target: spot.target(),
        spot: spot.bounds,
        path,
    })
}

/// Undoes what [`reveal`] scrolled.
pub fn scroll_back(tree: &mut UiTree, before: &Places) {
    let Ok(spot) = find(tree, &before.target) else {
        return;
    };
    let moved = |was: Rect, is: Rect| (is.x0 - was.x0, is.y0 - was.y0);
    let mut inner = moved(before.spot, spot.bounds);
    let mut scrolled = Vec::new();
    for (id, was) in &before.path {
        let Some(is) = tree.bounds(*id) else { return };
        let own = moved(*was, is);
        // What is inside moved, and this did not: it scrolled.
        let by = (inner.0 - own.0, inner.1 - own.1);
        if by.0.abs() > 0.5 || by.1.abs() > 0.5 {
            scrolled.push((*id, by));
        }
        inner = own;
    }
    for (id, (x, y)) in scrolled {
        if let Some(b) = tree.bounds(id) {
            tree.scroll_inside(id, Rect::new(b.x0 + x, b.y0 + y, b.x1 + x, b.y1 + y));
        }
        settle(tree);
    }
}

/// The point to press, if the pointer can get there.
fn reach(tree: &mut UiTree, target: &str) -> Result<(Spot, Point), String> {
    let spot = reveal(tree, target)?;
    let seen = spot.check.unwrap_or(spot.bounds).intersect(spot.clip);
    let whole = Rect::from_origin_size(Point::ORIGIN, tree.viewport());
    let seen = seen.intersect(whole);
    if seen.width() <= 0.0 || seen.height() <= 0.0 {
        return Err(format!(
            "{} is not visible, and scrolling does not bring it into view.",
            spot.text
        ));
    }
    let at = seen.center();
    if tree
        .semantics()
        .iter()
        .any(|n| n.owner == spot.id && n.key == spot.key && n.node.is_disabled())
    {
        return Err(format!("{} is disabled.", spot.text));
    }
    let hit = tree.hit_test(at);
    if !hit.is_some_and(|h| tree.is_descendant_of(h, spot.id) || tree.is_descendant_of(spot.id, h))
    {
        let what = hit
            .and_then(|h| tree.node_info(h))
            .map_or("nothing".into(), |i| {
                format!("{} {}", plain_name(i.name), id_text(i.id))
            });
        return Err(format!(
            "{} is covered by {what} at {:.0}, {:.0}.",
            spot.text, at.x, at.y
        ));
    }
    Ok((spot, at))
}

fn press(tree: &mut UiTree, at: Point, button: MouseButton, count: u8) {
    let modifiers = Modifiers::empty();
    tree.dispatch_event(&Event::PointerDown {
        pos: at,
        button,
        click_count: count,
        modifiers,
    });
    tree.dispatch_event(&Event::PointerUp {
        pos: at,
        button,
        modifiers,
    });
}

fn hover(tree: &mut UiTree, at: Point) {
    tree.dispatch_event(&Event::PointerMove {
        pos: at,
        modifiers: Modifiers::empty(),
    });
}

/// `Ctrl+Shift+S` and the like.
pub fn parse_keys(text: &str) -> Result<(Key, Modifiers), String> {
    let mut modifiers = Modifiers::empty();
    let mut rest = text.trim();
    while let Some((first, after)) = rest.split_once('+').filter(|(_, after)| !after.is_empty()) {
        modifiers |= match first.trim().to_lowercase().as_str() {
            "ctrl" | "control" => Modifiers::CTRL,
            "shift" => Modifiers::SHIFT,
            "alt" | "option" => Modifiers::ALT,
            "cmd" | "meta" | "win" | "super" => Modifiers::META,
            other => return Err(format!("{other:?} is not Ctrl, Shift, Alt or Cmd.")),
        };
        rest = after.trim();
    }
    let mut letters = rest.chars();
    let key = match (letters.next(), letters.next(), rest.to_lowercase().as_str()) {
        (Some(c), None, _) => Key::Char(c.to_ascii_lowercase()),
        (_, _, "tab") => Key::Tab,
        (_, _, "enter" | "return") => Key::Enter,
        (_, _, "space") => Key::Space,
        (_, _, "escape" | "esc") => Key::Escape,
        (_, _, "backspace") => Key::Backspace,
        (_, _, "delete" | "del") => Key::Delete,
        (_, _, "left") => Key::Left,
        (_, _, "right") => Key::Right,
        (_, _, "up") => Key::Up,
        (_, _, "down") => Key::Down,
        (_, _, "home") => Key::Home,
        (_, _, "end") => Key::End,
        (_, _, "pageup") => Key::PageUp,
        (_, _, "pagedown") => Key::PageDown,
        (_, _, "insert") => Key::Insert,
        (_, _, "menu") => Key::ContextMenu,
        (Some('f' | 'F'), _, k) if k[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => {
            Key::F(k[1..].parse().unwrap_or(1))
        }
        _ => {
            return Err(format!(
                "{rest:?} is not a key. Try Enter, Tab, Escape, Down, F5 or a letter."
            ));
        }
    };
    Ok((key, modifiers))
}

fn stroke(tree: &mut UiTree, key: Key, modifiers: Modifiers) {
    tree.dispatch_event(&Event::KeyDown { key, modifiers });
    tree.dispatch_event(&Event::KeyUp { key, modifiers });
}

fn enter_text(tree: &mut UiTree, text: &str) {
    for c in text.chars() {
        if c == '\n' {
            stroke(tree, Key::Enter, Modifiers::empty());
        } else {
            tree.dispatch_event(&Event::TextInput(c.to_string()));
        }
        tree.process_reactive_updates();
    }
}

/// Does what a user would, with the same events.
pub fn act(tree: &mut UiTree, target: Option<&str>, action: &Action) -> Result<(), String> {
    settle(tree);
    let need = || target.ok_or_else(|| "This needs a widget to act on.".to_owned());
    match action {
        Action::Click | Action::DoubleClick | Action::RightClick | Action::Hover => {
            let (_, at) = reach(tree, need()?)?;
            hover(tree, at);
            match action {
                Action::Click => press(tree, at, MouseButton::Left, 1),
                Action::DoubleClick => {
                    press(tree, at, MouseButton::Left, 1);
                    settle(tree);
                    press(tree, at, MouseButton::Left, 2);
                }
                Action::RightClick => press(tree, at, MouseButton::Right, 1),
                _ => {}
            }
        }
        Action::Focus => {
            let spot = reveal(tree, need()?)?;
            tree.set_focus(Some(spot.id));
            if tree.focused() != Some(spot.id) {
                return Err(format!("{} does not take the focus.", spot.text));
            }
        }
        Action::Type { text } => {
            if let Some(target) = target {
                focus_editor(tree, target)?;
                stroke(tree, Key::End, Modifiers::CTRL);
            }
            enter_text(tree, text);
        }
        Action::Fill { text } => {
            focus_editor(tree, need()?)?;
            let all = if cfg!(target_os = "macos") {
                Modifiers::META
            } else {
                Modifiers::CTRL
            };
            stroke(tree, Key::Char('a'), all);
            if text.is_empty() {
                stroke(tree, Key::Backspace, Modifiers::empty());
            }
            enter_text(tree, text);
        }
        Action::Press { keys } => {
            if let Some(target) = target {
                act(tree, Some(target), &Action::Focus)?;
            }
            for keys in keys.split_whitespace() {
                let (key, modifiers) = parse_keys(keys)?;
                stroke(tree, key, modifiers);
                // What a keyboard sends as text besides the key.
                if modifiers.is_empty() || modifiers == Modifiers::SHIFT {
                    match key {
                        Key::Char(c) => enter_text(tree, &c.to_string()),
                        Key::Space => enter_text(tree, " "),
                        _ => {}
                    }
                }
                settle(tree);
            }
        }
        Action::Scroll { dx, dy } => {
            let at = match target {
                Some(target) => {
                    let spot = find(tree, target)?;
                    spot.bounds.intersect(spot.clip).center()
                }
                None => Rect::from_origin_size(Point::ORIGIN, tree.viewport()).center(),
            };
            hover(tree, at);
            tree.dispatch_event(&Event::PointerWheel {
                pos: at,
                delta_x: -dx,
                delta_y: -dy,
                modifiers: Modifiers::empty(),
            });
        }
        Action::Drag { to } => {
            let (_, from) = reach(tree, need()?)?;
            let end = find(tree, to)?;
            let end = end.bounds.intersect(end.clip).center();
            let modifiers = Modifiers::empty();
            hover(tree, from);
            tree.dispatch_event(&Event::PointerDown {
                pos: from,
                button: MouseButton::Left,
                click_count: 1,
                modifiers,
            });
            for step in 1..=8 {
                hover(tree, from.lerp(end, f64::from(step) / 8.0));
                settle(tree);
            }
            tree.dispatch_event(&Event::PointerUp {
                pos: end,
                button: MouseButton::Left,
                modifiers,
            });
        }
        Action::Reveal => {
            reveal(tree, need()?)?;
        }
    }
    settle(tree);
    Ok(())
}

fn focus_editor(tree: &mut UiTree, target: &str) -> Result<(), String> {
    let (spot, at) = reach(tree, target)?;
    if tree.focused() != Some(spot.id) {
        hover(tree, at);
        press(tree, at, MouseButton::Left, 1);
        settle(tree);
    }
    let Some(focused) = tree.focused() else {
        return Err(format!("{} does not take text.", spot.text));
    };
    let nodes = tree.semantics();
    let takes = nodes.iter().any(|n| {
        n.owner == focused
            && (is_editor(n.node.role())
                || matches!(n.node.role(), Role::ComboBox | Role::EditableComboBox))
    });
    if takes || tree.ime_cursor_area().is_some() {
        Ok(())
    } else {
        Err(format!("{} does not take text.", spot.text))
    }
}

/// `input "Email": "ada", error: Enter an address, no longer focused`
fn change(was: &Item, now: &Item) -> String {
    let mut news = Vec::new();
    if was.kind != now.kind || was.name != now.name {
        news.push(format!("was {} {:?}", was.kind, was.name));
    }
    if was.value != now.value {
        news.push(
            now.value
                .as_ref()
                .map_or("empty".into(), |v| format!("{v:?}")),
        );
    }
    news.extend(now.state.iter().filter(|s| !was.state.contains(s)).cloned());
    // The opposite says it already.
    let told = |s: &str| {
        [
            ("checked", "unchecked"),
            ("unchecked", "checked"),
            ("open", "closed"),
            ("closed", "open"),
        ]
        .iter()
        .any(|(a, b)| *a == s && now.state.iter().any(|n| n == b))
            // A hint gives way to an error, and a placeholder to what is typed.
            || s.starts_with("hint: ")
            || s.starts_with("shows ")
            || s.starts_with("error") && now.state.iter().any(|n| n.starts_with("error"))
    };
    for s in was
        .state
        .iter()
        .filter(|s| !now.state.contains(s) && !told(s))
    {
        news.push(match s.as_str() {
            "disabled" => "enabled".into(),
            s if s.starts_with("error") => "no error".into(),
            s => format!("no longer {s}"),
        });
    }
    let name = if now.name.is_empty() {
        String::new()
    } else {
        format!(" {:?}", now.name)
    };
    format!("{}{name} {}: {}", now.kind, now.id, news.join(", "))
}

/// What a user would notice between two outlines.
pub fn differences(before: &[Item], after: &[Item]) -> Vec<String> {
    let old: HashMap<&str, &Item> = before.iter().map(|i| (i.id.as_str(), i)).collect();
    let new: HashMap<&str, &Item> = after.iter().map(|i| (i.id.as_str(), i)).collect();
    // What is numbered by its place gets the id of another one when that goes.
    let mates = |a: &Item, b: &Item| {
        let owner = |i: &Item| i.id.split_once('/').map(|(owner, _)| owner.to_owned());
        a.id != b.id && a.kind == b.kind && a.name == b.name && owner(a) == owner(b)
    };
    let renamed = |other: Option<&&Item>, i: &Item| other.is_none_or(|o| o.name != i.name);
    let moved: std::collections::HashSet<&str> = after
        .iter()
        .filter(|i| i.id.contains('/'))
        .filter(|i| {
            old.get(i.id.as_str()).is_some_and(|was| {
                was.name != i.name
                    && (before
                        .iter()
                        .any(|o| mates(o, i) && renamed(new.get(o.id.as_str()), o))
                        || after
                            .iter()
                            .any(|o| mates(o, was) && renamed(old.get(o.id.as_str()), o)))
            })
        })
        .map(|i| i.id.as_str())
        .collect();
    let stays = |there: &HashMap<&str, &Item>, i: &Item| {
        there.contains_key(i.id.as_str()) && !moved.contains(i.id.as_str())
    };
    // Containers say nothing by themselves.
    let tells = |i: &&Item| !i.name.is_empty() || i.value.is_some() || !i.state.is_empty();
    let gone: Vec<&Item> = before
        .iter()
        .filter(|i| !stays(&new, i))
        .filter(tells)
        .collect();
    let came: Vec<&Item> = after
        .iter()
        .filter(|i| !stays(&old, i))
        .filter(tells)
        .collect();
    let mut out = Vec::new();
    // Views that were only built again are not news.
    let same = |list: &[&Item], line: &str| list.iter().filter(|i| i.line() == line).count();
    for i in after {
        if let Some(was) = old.get(i.id.as_str())
            && was.line() != i.line()
            && !moved.contains(i.id.as_str())
        {
            out.push(change(was, i));
        }
    }
    for i in &came {
        let line = i.line();
        if same(&came, &line) > same(&gone, &line) {
            out.push(format!("new: {line}  {}", i.id));
        }
    }
    for i in &gone {
        let line = i.line();
        if same(&gone, &line) > same(&came, &line) {
            out.push(format!("gone: {line}"));
        }
    }
    let whole = |items: &[Item]| items.last().is_none_or(|i| i.id != MORE);
    if !whole(before) || !whole(after) {
        out.retain(|line| !line.contains(MORE));
        out.insert(
            0,
            "(This window has too many widgets to compare them all.)".into(),
        );
    }
    let more = out.len().saturating_sub(40);
    if more > 0 {
        out.truncate(40);
        out.push(format!("and {more} more"));
    }
    out
}

fn number(v: f64) -> String {
    if v.is_infinite() {
        return "no limit".into();
    }
    let text = format!("{v:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

/// Why a widget is as wide or as high as it is.
fn reason(tree: &UiTree, info: &NodeInfo<'_>, wide: bool) -> String {
    let p = info.props;
    let pick = |r: Rect| if wide { r.width() } else { r.height() };
    let got = pick(info.bounds);
    let near = |v: f64| (v - got).abs() < 0.75;
    let (fixed, least, most) = if wide {
        (p.width, p.min_width, p.max_width)
    } else {
        (p.height, p.min_height, p.max_height)
    };
    let word = if wide { "width" } else { "height" };
    let wants = if wide {
        info.measured.width
    } else {
        info.measured.height
    };
    let margin = if wide {
        p.margin.x_value()
    } else {
        p.margin.y_value()
    };
    let wants = wants - margin;
    let room = info
        .constraints
        .map(|c| if wide { c.max.width } else { c.max.height } - margin);
    if let Some(fixed) = fixed {
        return if near(fixed) {
            format!("fixed by {word}({})", number(fixed))
        } else {
            format!(
                "{word}({}) asks for more than there is room for",
                number(fixed)
            )
        };
    }
    if most.is_some_and(near) {
        return format!("limited by max_{word}({})", number(got));
    }
    if least.is_some_and(near) {
        return format!("kept at min_{word}({})", number(got));
    }
    let parent = info.parent.and_then(|id| tree.node_info(id));
    if let Some(parent) = &parent
        && p.flex > 0.0
        && parent.name.starts_with("StackPanel")
    {
        let row = describe(tree, parent, None).kind == "row";
        if row == wide {
            let total: f64 = tree
                .shown_children(parent.id)
                .iter()
                .filter_map(|(c, _)| tree.node_info(*c).map(|i| i.props.flex))
                .sum();
            return format!(
                "flex({}): {:.0}% of the free space in its {}",
                number(p.flex),
                100.0 * p.flex / total.max(p.flex),
                if row { "row" } else { "col" }
            );
        }
    }
    if got + 0.75 < wants {
        return format!("less than its content needs ({})", number(wants));
    }
    if near(wants) && !room.is_some_and(near) {
        return "from its content".into();
    }
    if room.is_some_and(near) {
        return "all the room its parent gives".into();
    }
    "stretched by its parent".into()
}

pub fn details(tree: &UiTree, target: &str) -> Result<Details, String> {
    let nodes = tree.semantics();
    let spot = find_among(tree, &nodes, target)?;
    let info = tree.node_info(spot.id).ok_or("This widget is gone.")?;
    let problems = crate::problems::of(tree, &nodes, spot.id, spot.key.as_deref());
    let reader = Reader::of(tree, nodes);
    let mut item = describe(tree, &info, reader.own.get(&spot.id));
    let mut spoken = reader.own.get(&spot.id);
    if let Some(key) = &spot.key {
        spoken = reader
            .drawn
            .get(&spot.id)
            .and_then(|all| all.iter().find(|n| n.key.as_ref() == Some(key)));
        if let Some(n) = spoken {
            item.id = spot.target();
            item.bounds = edges(n.bounds);
            speak(tree, n, &mut item);
        }
    }
    let p = info.props;
    let mut layout = vec![
        (
            "position".into(),
            format!("{}, {}", number(spot.bounds.x0), number(spot.bounds.y0)),
        ),
        (
            "size".into(),
            format!(
                "{} x {}",
                number(spot.bounds.width()),
                number(spot.bounds.height())
            ),
        ),
    ];
    if spot.key.is_none() {
        layout.push(("width".into(), reason(tree, &info, true)));
        layout.push(("height".into(), reason(tree, &info, false)));
        if let Some(c) = info.constraints {
            layout.push((
                "allowed".into(),
                format!(
                    "{} to {} wide, {} to {} high",
                    number(c.min.width),
                    number(c.max.width),
                    number(c.min.height),
                    number(c.max.height)
                ),
            ));
        }
        let m = p.margin;
        if m.x_value() + m.y_value() > 0.0 {
            layout.push((
                "margin".into(),
                format!(
                    "{}, {}, {}, {}",
                    number(m.x0),
                    number(m.y0),
                    number(m.x1),
                    number(m.y1)
                ),
            ));
        }
        layout.push(("align".into(), format!("{:?}, {:?}", p.h_align, p.v_align)));
        if p.flex > 0.0 {
            layout.push(("flex".into(), number(p.flex)));
        }
        let padding = tree
            .shown_children(spot.id)
            .iter()
            .filter_map(|(c, _)| tree.bounds(*c))
            .reduce(|a, b| a.union(b));
        if let Some(inner) = padding {
            let b = info.bounds;
            layout.push((
                "around content".into(),
                format!(
                    "{} left, {} top, {} right, {} bottom",
                    number(inner.x0 - b.x0),
                    number(inner.y0 - b.y0),
                    number(b.x1 - inner.x1),
                    number(b.y1 - inner.y1)
                ),
            ));
        }
    }
    let seen = spot.bounds.intersect(spot.clip);
    if seen != spot.bounds {
        let text = if seen.width() > 0.0 && seen.height() > 0.0 {
            format!("{} x {} of it", number(seen.width()), number(seen.height()))
        } else {
            "nothing of it".into()
        };
        layout.push(("visible".into(), text));
    }
    let mut about = vec![
        ("kind".to_owned(), item.kind.clone()),
        ("widget".into(), item.widget.clone()),
    ];
    if let Some(value) = &item.value {
        about.push(("value".into(), value.clone()));
    }
    if !item.state.is_empty() {
        about.push(("state".into(), item.state.join(", ")));
    }
    if let Some(n) = spoken {
        about.push(("role".into(), format!("{:?}", n.node.role())));
        if let Some(text) = n.node.description() {
            about.push(("description".into(), short(text)));
        }
    }
    if let Some(id) = &p.test_id {
        about.push(("test id".into(), id.clone()));
    }
    let mut updates = vec![("signals".to_owned(), info.signals.to_string())];
    updates.push(("widgets inside".into(), count(tree, spot.id).to_string()));
    let mut path = Vec::new();
    let mut at = Some(spot.id);
    while let Some(id) = at {
        let Some(i) = tree.node_info(id) else { break };
        let step = describe(tree, &i, reader.own.get(&id));
        let name = if step.name.is_empty() {
            step.kind
        } else {
            format!("{} {:?}", step.kind, step.name)
        };
        path.push((step.id, name));
        at = i.parent;
    }
    path.reverse();
    Ok(Details {
        item,
        sections: vec![
            ("About".into(), about),
            ("Layout".into(), layout),
            ("Updates".into(), updates),
        ],
        path,
        problems,
    })
}

fn count(tree: &UiTree, id: NodeId) -> usize {
    tree.shown_children(id)
        .iter()
        .map(|(c, _)| 1 + count(tree, *c))
        .sum()
}

pub fn performance(tree: &UiTree) -> Performance {
    let s = tree.performance_stats();
    Performance {
        frames: s.frame_count,
        fps: s.fps(),
        frame_ms: s.avg_frame_ms(),
        p95_ms: s.p95_frame_ms(),
        tick_ms: s.last_tick_ms,
        layout_ms: s.last_layout_ms,
        paint_ms: s.last_paint_ms,
        render_ms: s.last_render_ms,
        present_ms: s.last_present_ms,
        widgets: s.node_count,
        commands: s.primitives.total_commands,
        texts: s.primitives.texts,
        overflowing: s.overflow_count,
    }
}

/// Runs `f` with every password masked, also one that is shown now. For everything that
/// looks at what is drawn. It does not look for passwords first, since it could miss one:
/// behind a dialog, on a page that is hidden.
pub fn without_secrets<R>(tree: &mut UiTree, f: impl FnOnce(&mut UiTree) -> R) -> R {
    tree.set_redact_secrets(true);
    settle(tree);
    let result = f(tree);
    tree.set_redact_secrets(false);
    settle(tree);
    result
}
