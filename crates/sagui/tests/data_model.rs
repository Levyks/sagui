//! Random clicks, keys, data changes and drags on a list, a table and a tree,
//! each step compared with a model: the rows shown and their text, the
//! selection, the cursor, the checks, the open branches and the scroll.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Role, Toggled},
    core::event::{Key, Modifiers},
    core::geometry::Rect,
    core::style::Density,
    headless::TestApp,
    prelude::*,
    widgets::{Query, Reply, remote},
};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

const SEEDS: [u64; 3] = [3, 17, 2024];
const STEPS: usize = 120;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[derive(Clone)]
struct Item(u32, String);

fn item(id: u32) -> Item {
    Item(id, format!("I{id}"))
}

/// What is chosen, as a list, table or tree keeps it.
#[derive(Default)]
struct Model {
    picked: HashSet<u32>,
    anchor: Option<u32>,
    cursor: Option<u32>,
}

impl Model {
    fn choose(&mut self, rows: &[u32], key: u32, toggle: bool, range: bool) {
        let at = |k| rows.iter().position(|&r| r == k);
        match self.anchor.and_then(at).filter(|_| range) {
            Some(from) => {
                let to = at(key).unwrap();
                if !toggle {
                    self.picked.clear();
                }
                self.picked.extend(&rows[from.min(to)..=from.max(to)]);
            }
            None if toggle => {
                if !self.picked.remove(&key) {
                    self.picked.insert(key);
                }
            }
            None => self.picked = HashSet::from([key]),
        }
        if !range || self.anchor.is_none() {
            self.anchor = Some(key);
        }
    }

    fn keep(&mut self, present: &[u32]) {
        self.picked.retain(|k| present.contains(k));
        self.cursor = self.cursor.filter(|k| present.contains(k));
        self.anchor = self.anchor.filter(|k| present.contains(k));
    }
}

/// The nodes of `role` from top to bottom.
fn nodes(ui: &mut TestApp, role: Role) -> Vec<(Rect, String, Option<bool>, Option<Toggled>)> {
    let mut found: Vec<_> = ui
        .accessibility_tree()
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == role)
        .map(|(_, n)| {
            let b = n.bounds().unwrap_or_default();
            (
                Rect::new(b.x0, b.y0, b.x1, b.y1),
                n.label().unwrap_or("").to_owned(),
                n.is_selected(),
                n.toggled(),
            )
        })
        .collect();
    found.sort_by(|a, b| a.0.y0.total_cmp(&b.0.y0));
    found
}

/// The rows shown are a run of `rows`, in order, with no scroll past an end.
/// Gives back the ones wholly inside `view`.
fn shown(ui: &mut TestApp, role: Role, rows: &[u32], view: Rect, at: &str) -> Vec<(u32, Rect)> {
    let found: Vec<(u32, Rect)> = nodes(ui, role)
        .into_iter()
        .filter_map(|(r, label, ..)| {
            let id = label.split_whitespace().next()?.strip_prefix('I')?;
            Some((id.parse().ok()?, r))
        })
        .collect();
    let ids: Vec<u32> = found.iter().map(|f| f.0).collect();
    if rows.is_empty() {
        assert!(ids.is_empty(), "{at}: {ids:?} of no rows");
        return found;
    }
    let from = rows.iter().position(|&r| Some(&r) == ids.first());
    let from = from.unwrap_or_else(|| panic!("{at}: shows {ids:?} of {rows:?}"));
    assert_eq!(
        ids,
        rows[from..(from + ids.len()).min(rows.len())],
        "{at}: order"
    );
    if from == 0 {
        assert!(
            found[0].1.y0 <= view.y0 + 10.0,
            "{at}: scrolled above the top"
        );
    }
    if from + ids.len() == rows.len() && from > 0 {
        let end = found.last().unwrap().1.y1;
        assert!(end >= view.y1 - 40.0, "{at}: scrolled past the end, {end}");
    }
    found
        .into_iter()
        .filter(|(_, r)| r.y0 >= view.y0 && r.y1 <= view.y1 - 4.0)
        .collect()
}

fn look(ui: &mut TestApp, rng: &mut Rng, size: &mut (f64, f64)) {
    match rng.below(3) {
        0 => {
            let theme = Theme::default();
            let theme = [theme, theme.dark()][rng.below(2)];
            let density = [Density::Compact, Density::Comfortable][rng.below(2)];
            ui.set_theme(theme.density(density));
        }
        1 => {
            *size = (260.0 + rng.below(200) as f64, 160.0 + rng.below(240) as f64);
            ui.resize(size.0, size.1);
        }
        _ => {
            let dy = rng.below(9) as f64 - 4.0;
            ui.wheel_at((size.0 / 2.0, size.1 / 2.0).into(), 0.0, dy);
        }
    }
    ui.pump_frame();
}

fn held(rng: &mut Rng) -> Modifiers {
    [Modifiers::empty(), Modifiers::CTRL, Modifiers::SHIFT][rng.below(3)]
}

const ARROWS: [Key; 4] = [Key::Up, Key::Down, Key::Home, Key::End];

fn step_key(rows: &[u32], cursor: u32, key: &Key) -> u32 {
    let at = rows.iter().position(|&r| r == cursor).unwrap();
    rows[match key {
        Key::Up => at.saturating_sub(1),
        Key::Down => (at + 1).min(rows.len() - 1),
        Key::Home => 0,
        _ => rows.len() - 1,
    }]
}

#[test]
fn list_with_check_boxes_and_reordering() {
    for seed in SEEDS {
        for ticks in [false, true] {
            list_run(seed, ticks);
        }
    }
}

fn list_run(seed: u64, ticks: bool) {
    let mut rng = Rng(seed);
    let items = signal((0..30).map(item).collect::<Vec<_>>());
    let picked: RwSignal<HashSet<u32>> = signal(HashSet::new());
    let activated = Rc::new(RefCell::new(None));
    let got = activated.clone();
    let moved = Rc::new(RefCell::new(Vec::new()));
    let seen = moved.clone();
    let mut size = (300.0, 280.0);
    let mut ui = TestApp::builder().size(300, 280).mount(move || {
        let view = sagui::widgets::list(items, |i: &Item| i.0)
            .label(|i| &i.1)
            .selected_many(picked)
            .on_activate(move |k| *got.borrow_mut() = Some(*k))
            .on_reorder(move |r: Reorder<u32>| {
                seen.borrow_mut().clone_from(&r.moved);
                items.update(|all| {
                    r.apply(all, |i| i.0);
                });
            });
        if ticks { view.checkboxes() } else { view }
    });
    let mut model = Model::default();
    let mut next = 30;
    for step in 0..STEPS {
        let at = format!("list seed {seed} ticks {ticks} step {step}");
        let rows: Vec<u32> = items.get().iter().map(|i| i.0).collect();
        let view = Rect::new(0.0, 0.0, size.0, size.1);
        let full = shown(&mut ui, Role::ListBoxOption, &rows, view, &at);
        match rng.below(8) {
            0 | 1 if !full.is_empty() => {
                let (key, rect) = full[rng.below(full.len())];
                let mods = held(&mut rng);
                ui.click_at_with_modifiers(rect.center(), mods);
                let range = mods == Modifiers::SHIFT;
                let toggle = ticks || mods == Modifiers::CTRL;
                model.choose(&rows, key, toggle, range);
                model.cursor = Some(key);
            }
            2 if model.cursor.is_some() => {
                let key = ARROWS[rng.below(4)];
                let mods = held(&mut rng);
                let to = step_key(&rows, model.cursor.unwrap(), &key);
                ui.press_key(key, mods);
                let range = mods == Modifiers::SHIFT;
                let only_moves = (ticks || mods == Modifiers::CTRL) && !range;
                if !only_moves {
                    model.choose(&rows, to, ticks, range);
                }
                model.cursor = Some(to);
            }
            3 if model.cursor.is_some() => {
                let cursor = model.cursor.unwrap();
                ui.press_key(Key::Enter, Modifiers::empty());
                if !model.picked.contains(&cursor) {
                    model.choose(&rows, cursor, false, false);
                }
                assert_eq!(activated.borrow_mut().take(), Some(cursor), "{at}: cursor");
            }
            4 => {
                items.update(|all| match rng.below(3) {
                    0 if all.len() > 3 => drop(all.remove(rng.below(all.len()))),
                    1 if all.len() > 1 => {
                        let one = all.remove(rng.below(all.len()));
                        all.insert(rng.below(all.len() + 1), one);
                    }
                    _ => {
                        all.insert(rng.below(all.len() + 1), item(next));
                        next += 1;
                    }
                });
                ui.pump_frame();
                let rows: Vec<u32> = items.get().iter().map(|i| i.0).collect();
                model.keep(&rows);
            }
            5 if full.len() > 1 => {
                let (from, a) = full[rng.below(full.len())];
                let (to, b) = full[rng.below(full.len())];
                if from != to {
                    moved.borrow_mut().clear();
                    ui.drag(a.center(), b.center());
                    // A selected row drags the selection. Another goes alone, and
                    // its press chooses it, unless that would change a tick.
                    let expected: Vec<u32> = if model.picked.contains(&from) {
                        rows.iter()
                            .copied()
                            .filter(|k| model.picked.contains(k))
                            .collect()
                    } else {
                        if !ticks {
                            model.choose(&rows, from, false, false);
                        }
                        vec![from]
                    };
                    let got = moved.borrow().clone();
                    assert!(
                        got.is_empty() || got == expected,
                        "{at}: moved {got:?} of {from} to {to}, expected {expected:?}, {rows:?}"
                    );
                    model.cursor = None;
                }
            }
            _ => look(&mut ui, &mut rng, &mut size),
        }
        assert_eq!(picked.get(), model.picked, "{at}: selection");
    }
}

#[derive(Clone, Copy)]
enum Data {
    Local,
    Remote,
}

#[test]
fn table_sorted_here_and_by_the_server() {
    for seed in SEEDS {
        table_run(seed, Data::Local);
        table_run(seed, Data::Remote);
    }
}

fn table_run(seed: u64, data: Data) {
    let mut rng = Rng(seed);
    let all: Vec<Item> = (0..30).map(|i| item(i * 7 % 30)).collect();
    let items = signal(all.clone());
    let picked: RwSignal<HashSet<u32>> = signal(HashSet::new());
    let state = table_state();
    let activated = Rc::new(RefCell::new(None));
    let got = activated.clone();
    let mut size = (320.0, 300.0);
    let mut ui = TestApp::builder().size(320, 300).mount(move || {
        let columns = [
            Column::check(),
            Column::text("Name", |i: &Item| &i.1).sortable(true),
        ];
        let table = match data {
            Data::Local => table(items, |i: &Item| i.0),
            Data::Remote => table(
                remote(move |q: Query, reply: Reply<Item>| {
                    let mut all = all.clone();
                    if let Some(sort) = q.sort.first() {
                        all.sort_by(|a, b| a.1.cmp(&b.1));
                        if sort.descending {
                            all.reverse();
                        }
                    }
                    reply.page(all, false);
                }),
                |i: &Item| i.0,
            ),
        };
        table
            .columns(columns)
            .state(state)
            .selected_many(picked)
            .on_activate(move |k| *got.borrow_mut() = Some(k))
    });
    ui.run_tasks();
    let mut model = Model::default();
    for step in 0..STEPS {
        let at = format!(
            "table seed {seed} remote {} step {step}",
            matches!(data, Data::Remote)
        );
        let mut sorted = match data {
            Data::Local => items.get(),
            Data::Remote => (0..30).map(|i| item(i * 7 % 30)).collect(),
        };
        if let Some(sort) = state.sort().first() {
            sorted.sort_by(|a, b| a.1.cmp(&b.1));
            if sort.descending {
                sorted.reverse();
            }
        }
        let rows: Vec<u32> = sorted.iter().map(|i| i.0).collect();
        // Under the header.
        let view = Rect::new(0.0, 34.0, size.0, size.1);
        let full = shown(&mut ui, Role::Row, &rows, view, &at);
        match rng.below(8) {
            0 | 1 if !full.is_empty() => {
                let (key, rect) = full[rng.below(full.len())];
                let mods = held(&mut rng);
                // The box is at the left edge, the name past it.
                let tick = rng.below(2) == 0;
                let pos = Point::new(if tick { 20.0 } else { 120.0 }, rect.center().y);
                ui.click_at_with_modifiers(pos, mods);
                let range = mods == Modifiers::SHIFT;
                model.choose(&rows, key, tick || mods == Modifiers::CTRL, range);
                model.cursor = Some(key);
            }
            2 if model.cursor.is_some() => {
                let key = ARROWS[rng.below(4)];
                let mods = held(&mut rng);
                let from = model.cursor.unwrap();
                let to = step_key(&rows, from, &key);
                // Up from the first row goes to the header.
                if !(key == Key::Up && from == rows[0]) {
                    ui.press_key(key, mods);
                    if mods != Modifiers::CTRL {
                        model.choose(&rows, to, false, mods == Modifiers::SHIFT);
                    }
                    model.cursor = Some(to);
                }
            }
            3 if model.cursor.is_some() => {
                let cursor = model.cursor.unwrap();
                ui.press_key(Key::Enter, Modifiers::empty());
                if !model.picked.contains(&cursor) {
                    model.choose(&rows, cursor, false, false);
                }
                assert_eq!(activated.borrow_mut().take(), Some(cursor), "{at}: cursor");
            }
            4 if matches!(data, Data::Local) && rows.len() > 3 => {
                let gone = rng.below(rows.len());
                items.update(|all| drop(all.remove(gone)));
                ui.pump_frame();
                let rows: Vec<u32> = items.get().iter().map(|i| i.0).collect();
                model.keep(&rows);
            }
            5 => {
                ui.by_role(Role::ColumnHeader).name("Name").click();
                ui.run_tasks();
                model.cursor = None;
            }
            _ => look(&mut ui, &mut rng, &mut size),
        }
        ui.run_tasks();
        assert_eq!(picked.get(), model.picked, "{at}: selection");
    }
}

/// Three roots with four leaves each: a leaf's key is its root's times ten, and on.
#[derive(Clone)]
struct Node(u32, String, Vec<Node>);

fn forest() -> Vec<Node> {
    let node = |id, children| Node(id, format!("I{id}"), children);
    (1..4)
        .map(|r| node(r, (0..4).map(|c| node(r * 10 + c, Vec::new())).collect()))
        .collect()
}

#[test]
fn tree_with_check_boxes() {
    for seed in SEEDS {
        tree_run(seed);
    }
}

fn tree_run(seed: u64) {
    let mut rng = Rng(seed);
    let roots = signal(forest());
    let picked: RwSignal<HashSet<u32>> = signal(HashSet::new());
    let expanded: RwSignal<HashSet<u32>> = signal(HashSet::new());
    let checks = signal(CheckSet::default());
    let mut size = (300.0, 260.0);
    let mut ui = TestApp::builder().size(300, 260).mount(move || {
        sagui::widgets::tree(roots, |n: &Node| n.0)
            .label(|n| &n.1)
            .children(|n| &n.2)
            .expanded(expanded)
            .selected_many(picked)
            .checkboxes()
            .checked(checks)
    });
    let mut model = Model::default();
    let mut ticked: HashSet<u32> = HashSet::new();
    for step in 0..STEPS {
        let at = format!("tree seed {seed} step {step}");
        let all = roots.get();
        let rows: Vec<u32> = all
            .iter()
            .flat_map(|r| {
                let open = expanded.get().contains(&r.0);
                std::iter::once(r.0).chain(r.2.iter().filter(move |_| open).map(|c| c.0))
            })
            .collect();
        let view = Rect::new(0.0, 0.0, size.0, size.1);
        let full = shown(&mut ui, Role::TreeItem, &rows, view, &at);
        match rng.below(8) {
            0 | 1 if !full.is_empty() => {
                let (key, rect) = full[rng.below(full.len())];
                let mods = held(&mut rng);
                // Past the arrow and the box, on the name.
                let pos = Point::new(rect.x1 - 8.0, rect.center().y);
                ui.click_at_with_modifiers(pos, mods);
                let range = mods == Modifiers::SHIFT;
                model.choose(&rows, key, mods == Modifiers::CTRL, range);
                model.cursor = Some(key);
            }
            2 if model.cursor.is_some() => {
                let key = ARROWS[rng.below(4)];
                let to = step_key(&rows, model.cursor.unwrap(), &key);
                ui.press_key(key, Modifiers::empty());
                model.cursor = Some(to);
            }
            3 if model.cursor.is_some() => {
                let cursor = model.cursor.unwrap();
                ui.press_key(Key::Enter, Modifiers::empty());
                if !model.picked.contains(&cursor) {
                    model.choose(&rows, cursor, false, false);
                }
            }
            4 if model.cursor.is_some() => {
                let cursor = model.cursor.unwrap();
                ui.press_key(Key::Space, Modifiers::empty());
                let under: Vec<u32> = all
                    .iter()
                    .flat_map(|r| {
                        let whole = r.0 == cursor;
                        r.2.iter()
                            .filter(move |c| whole || c.0 == cursor)
                            .map(|c| c.0)
                    })
                    .collect();
                if under.iter().all(|k| ticked.contains(k)) {
                    ticked.retain(|k| !under.contains(k));
                } else {
                    ticked.extend(under);
                }
            }
            5 => {
                let root = 1 + rng.below(3) as u32;
                expanded.update(|open| {
                    if !open.remove(&root) {
                        open.insert(root);
                    }
                });
                ui.pump_frame();
                model.cursor = None;
            }
            6 => {
                roots.update(|roots| {
                    let r = rng.below(roots.len());
                    let children = &mut roots[r].2;
                    if rng.below(2) == 0 && children.len() > 1 {
                        children.remove(rng.below(children.len()));
                    } else {
                        children.reverse();
                    }
                });
                ui.pump_frame();
                let present: Vec<u32> = roots
                    .get()
                    .iter()
                    .flat_map(|r| std::iter::once(r.0).chain(r.2.iter().map(|c| c.0)))
                    .collect();
                model.keep(&present);
                ticked.retain(|k| present.contains(k));
                model.cursor = None;
            }
            _ => look(&mut ui, &mut rng, &mut size),
        }
        assert_eq!(picked.get(), model.picked, "{at}: selection");
        for root in roots.get() {
            let on = root.2.iter().filter(|c| ticked.contains(&c.0)).count();
            let state = match on {
                0 => CheckState::Unchecked,
                n if n == root.2.len() => CheckState::Checked,
                _ => CheckState::Mixed,
            };
            assert_eq!(checks.get().state(&root.0), state, "{at}: root {}", root.0);
            for leaf in &root.2 {
                let on = checks.get().state(&leaf.0) == CheckState::Checked;
                assert_eq!(on, ticked.contains(&leaf.0), "{at}: leaf {}", leaf.0);
            }
        }
    }
}

/// Asking for every row first would show rows that do not match.
#[test]
fn search_text_there_from_the_start_is_the_only_question() {
    use std::{cell::RefCell, rc::Rc, time::Duration};
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    let mut ui = TestApp::builder().size(500, 400).mount(move || {
        let source = remote(move |query: Query, reply: Reply<(u32, String)>| {
            log.borrow_mut().push(query.text.clone());
            reply.page(vec![(1, "abc".to_owned())], false);
        });
        table(source, |row: &(u32, String)| row.0)
            .columns([Column::text("Name", |row: &(u32, String)| &row.1)])
            .filter_text(signal("abc".to_owned()))
            .height(300)
    });
    for _ in 0..10 {
        ui.advance_time(Duration::from_millis(100));
        ui.pump_frame();
    }
    assert_eq!(*asked.borrow(), ["abc"]);
}
