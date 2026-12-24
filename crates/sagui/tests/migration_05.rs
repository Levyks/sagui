//! The examples in `docs/migrating-to-0.5.md`, copied so that they are compiled
//! and run. The `before` functions go when the old controls do.
#![cfg(feature = "headless")]
use sagui::{
    core::{accesskit::Role, event::Modifiers, render::PaintCx},
    headless::TestApp,
    prelude::*,
    widgets::{GridColumn, SelectionSet, TreeNode, combo_box, grid_view, list_box, tree_view},
};
use std::collections::HashSet;

#[derive(Clone)]
struct Fruit {
    id: u32,
    name: String,
    big: bool,
}

fn fruits() -> Signal<Vec<Fruit>> {
    signal(
        ["Apple", "Banana", "Cherry"]
            .into_iter()
            .zip(0..)
            .map(|(name, id)| Fruit {
                id,
                name: name.into(),
                big: id == 1,
            })
            .collect(),
    )
}

fn names() -> Vec<String> {
    vec!["Apple".into(), "Banana".into(), "Cherry".into()]
}

mod combo {
    use super::*;

    fn before(chosen: Signal<usize>) -> impl View {
        combo_box(chosen, names())
            .item_formatter(|_, name| format!("Fruit: {name}"))
            .editable(true)
            .width(220)
    }

    fn after(chosen: Signal<Option<u32>>) -> impl View {
        select(fruits(), |f| f.id)
            .label(|f| &f.name)
            .format_label(|f| format!("Fruit: {}", f.name))
            .search()
            .selected(chosen)
            .width(220)
    }

    #[test]
    fn both_show_the_chosen_fruit() {
        let mut old = TestApp::new(before(signal(1)));
        old.by_role(Role::ComboBox).expect_value("Fruit: Banana");
        let mut new = TestApp::new(after(signal(Some(1))));
        new.by_role(Role::ComboBox).expect_value("Fruit: Banana");
    }

    /// Plain strings need no key function: the text is the key.
    #[test]
    fn strings_are_their_own_key() {
        let chosen = signal(Some("Cherry".to_owned()));
        let mut ui = TestApp::new(select_of(signal(names())).selected(chosen));
        ui.by_role(Role::ComboBox).expect_value("Cherry");
    }
}

mod plain_list {
    use super::*;

    fn before(chosen: Signal<Option<usize>>) -> impl View {
        list_box(chosen, signal(names()))
            .row_heights(|index, _| if index == 1 { 48.0 } else { 28.0 })
            .size(240, 200)
    }

    fn after(chosen: Signal<Option<u32>>) -> impl View {
        list(fruits(), |f| f.id)
            .label(|f| &f.name)
            .row_height(|f| if f.big { 48.0 } else { 28.0 })
            .selected(chosen)
            .size(240, 200)
    }

    #[test]
    fn both_give_each_row_its_height() {
        let chosen = signal(None);
        let mut old = TestApp::new(before(chosen));
        let height = |ui: &mut TestApp| {
            ui.by_role(Role::ListBoxOption)
                .name("Banana")
                .bounds()
                .height()
        };
        assert_eq!(height(&mut old), 48.0);
        let chosen = signal(None);
        let mut new = TestApp::new(after(chosen));
        assert_eq!(height(&mut new), 48.0);
        new.by_role(Role::ListBoxOption).name("Cherry").click();
        assert_eq!(chosen.get(), Some(2));
    }

    fn multi_before(chosen: Signal<SelectionSet>) -> impl View {
        list_box(signal(None), signal(names())).multi_selection(chosen)
    }

    fn multi_after(chosen: Signal<HashSet<u32>>) -> impl View {
        list(fruits(), |f| f.id)
            .label(|f| &f.name)
            .selected_many(chosen)
    }

    #[test]
    fn several_need_ctrl_now() {
        let click = |ui: &mut TestApp, name: &str, modifiers| {
            let at = ui.by_role(Role::ListBoxOption).name(name).bounds().center();
            ui.click_at_with_modifiers(at, modifiers);
        };
        let old_chosen = signal(SelectionSet::default());
        let mut old = TestApp::new(multi_before(old_chosen));
        click(&mut old, "Apple", Modifiers::empty());
        click(&mut old, "Cherry", Modifiers::empty());
        assert_eq!(old_chosen.with(SelectionSet::len), 2);

        let chosen = signal(HashSet::new());
        let mut new = TestApp::new(multi_after(chosen));
        click(&mut new, "Apple", Modifiers::empty());
        click(&mut new, "Cherry", Modifiers::empty());
        assert_eq!(chosen.get(), HashSet::from([2]));
        click(&mut new, "Apple", Modifiers::CTRL);
        assert_eq!(chosen.get(), HashSet::from([0, 2]));
    }

    fn painted_before() -> impl View {
        list_box(signal(None), signal(names())).row_painter(
            |cx: &mut PaintCx<'_>, index, text, row, _selected, _hovered| {
                let color = cx.theme().colors.accent;
                cx.draw_text(
                    format!("{}. {text}", index + 1),
                    Point::new(row.x0 + 8.0, row.y0 + 6.0),
                    14.0,
                    color,
                );
            },
        )
    }

    /// The list paints selection and hover; the view paints the rest.
    fn painted_after() -> impl View {
        list(fruits(), |f| f.id).label(|f| &f.name).item(|row| {
            custom_paint(200, 28, move |cx, area| {
                let color = cx.theme().colors.accent;
                cx.draw_text(
                    row.with(|f| format!("{}. {}", f.id + 1, f.name)),
                    Point::new(area.x0 + 8.0, area.y0 + 6.0),
                    14.0,
                    color,
                );
            })
        })
    }

    #[test]
    fn both_paint_their_own_rows() {
        TestApp::new(painted_before()).expect_text("2. Banana");
        TestApp::new(painted_after()).expect_text("2. Banana");
    }
}

mod grid {
    use super::*;

    fn rows() -> Vec<Vec<String>> {
        vec![
            vec!["pear".into(), "3".into()],
            vec!["fig".into(), "12".into()],
        ]
    }

    fn before(chosen: Signal<Option<usize>>) -> impl View {
        grid_view(
            vec![
                GridColumn::new("Name", 140.0).key("name"),
                GridColumn::new("Count", 90.0).key("count"),
            ],
            signal(rows()),
            chosen,
        )
        .row_key(|row| row[0].clone())
        .reorderable_columns(true)
        .cell_painter(|cx, _row, column, text, cell, _selected| {
            let colors = cx.theme().colors;
            let color = if column == 1 {
                colors.accent
            } else {
                colors.text
            };
            cx.draw_text(
                text.to_owned(),
                Point::new(cell.x0 + 8.0, cell.y0 + 5.0),
                13.0,
                color,
            );
        })
        .size(320, 200)
    }

    fn after(chosen: Signal<Option<String>>) -> impl View {
        table(signal(rows()), |row| row[0].clone())
            .columns([
                Column::text("Name", |row: &Vec<String>| &row[0])
                    .id("name")
                    .width(140),
                Column::view("Count", |row: Row<Vec<String>>| {
                    custom_paint(60, 20, move |cx, area| {
                        let color = cx.theme().colors.accent;
                        cx.draw_text(
                            row.with(|r| r[1].clone()),
                            Point::new(area.x0, area.y0),
                            13.0,
                            color,
                        );
                    })
                })
                .id("count")
                .width(90)
                .sort_key(|row| row[1].parse::<u32>().unwrap_or(0))
                .as_text(|row| row[1].clone()),
            ])
            .configurable_columns()
            .selected(chosen)
            .size(320, 200)
    }

    #[test]
    fn both_sort_by_a_header_click() {
        let top = |ui: &mut TestApp| {
            let y = |ui: &mut TestApp, text: &str| {
                let runs = ui.text_runs();
                runs.iter().find(|r| r.text == text).unwrap().bounds.y0
            };
            if y(ui, "fig") < y(ui, "pear") {
                "fig"
            } else {
                "pear"
            }
        };
        let mut old = TestApp::new(before(signal(None)));
        assert_eq!(top(&mut old), "pear");
        old.click_at(Point::new(20.0, 10.0));
        assert_eq!(top(&mut old), "fig");

        let chosen = signal(None);
        let mut new = TestApp::new(after(chosen));
        new.by_role(Role::ColumnHeader).name("Name").click();
        assert_eq!(top(&mut new), "fig");
        new.row("pear").click();
        assert_eq!(chosen.get().as_deref(), Some("pear"));
    }

    /// Columns are fixed when a table is built. To change the set, build the
    /// table again. The state keeps sort, widths and order, the scroll handle
    /// keeps the position, and the selection is your own signal.
    fn changing_columns(
        headers: Signal<Vec<String>>,
        state: TableState,
        scroll: ScrollHandle,
    ) -> impl View {
        let rows = signal(
            (0..100)
                .map(|n| vec![format!("row {n:02}"), n.to_string()])
                .collect::<Vec<_>>(),
        );
        dyn_view(
            move || headers.get(),
            move |headers| {
                let columns = headers.iter().enumerate().map(|(at, title)| {
                    Column::computed(title.clone(), move |row: &Vec<String>| row[at].clone())
                        .id(title.clone())
                });
                table(rows, |row| row[0].clone())
                    .columns(columns)
                    .state(state)
                    .scroll_handle(scroll)
                    .size(320, 200)
            },
        )
    }

    #[test]
    fn a_new_set_of_columns_keeps_the_sort_and_the_position() {
        let headers = signal(vec!["Name".to_owned()]);
        let (state, scroll) = (table_state(), scroll_handle());
        let mut ui = TestApp::new(changing_columns(headers, state, scroll));
        ui.by_role(Role::ColumnHeader).name("Name").click();
        scroll.set(Point::new(0.0, 400.0));
        ui.pump_frame();
        headers.set(vec!["Name".into(), "Count".into()]);
        ui.pump_frame();
        ui.by_role(Role::ColumnHeader)
            .name("Count")
            .expect_visible();
        assert_eq!(state.sort().len(), 1);
        assert_eq!(scroll.offset().y, 400.0);
        // What is on screen, not only the number.
        assert!(ui.text_runs().iter().all(|run| run.text != "row 00"));
    }

    /// The nearest thing to `enabled(false)`: a width that cannot change.
    #[test]
    fn equal_limits_stop_resizing() {
        let mut ui = TestApp::new(
            table(signal(rows()), |row| row[0].clone())
                .columns([Column::text("Name", |row: &Vec<String>| &row[0])
                    .width(140)
                    .min_width(140)
                    .max_width(140)
                    .sortable(false)])
                .size(320, 200),
        );
        let header = ui.by_role(Role::ColumnHeader).name("Name").bounds();
        let grip = Point::new(header.x1, header.center().y);
        ui.drag(grip, Point::new(grip.x + 60.0, grip.y));
        let after = ui.by_role(Role::ColumnHeader).name("Name").bounds();
        assert_eq!(after.width(), header.width());
    }
}

mod tree_control {
    use super::*;

    struct Folder {
        id: &'static str,
        name: &'static str,
        children: Vec<Folder>,
    }

    fn folders() -> Signal<Vec<Folder>> {
        signal(vec![Folder {
            id: "src",
            name: "src",
            children: vec![Folder {
                id: "main",
                name: "main.rs",
                children: vec![],
            }],
        }])
    }

    fn before(chosen: Signal<Option<String>>) -> impl View {
        let roots = signal(vec![
            TreeNode::group("src", "src", vec![TreeNode::leaf("main", "main.rs")]).expanded(true),
        ]);
        tree_view(chosen, roots)
            .node_painter(|cx, _id, label, depth, row, _selected| {
                let color = cx.theme().colors.text;
                let x = row.x0 + 8.0 + depth as f64 * 18.0;
                cx.draw_text(
                    format!("[{label}]"),
                    Point::new(x, row.y0 + 5.0),
                    13.0,
                    color,
                );
            })
            .size(260, 200)
    }

    fn after(
        chosen: Signal<Option<&'static str>>,
        open: Signal<HashSet<&'static str>>,
    ) -> impl View {
        tree(folders(), |f: &Folder| f.id)
            .label(|f| f.name)
            .children(|f| &f.children)
            .expanded(open)
            .selected(chosen)
            .row(|row| text(format!("[{}]", row.label)))
            .size(260, 200)
    }

    #[test]
    fn both_show_an_open_branch_with_their_own_rows() {
        let mut old = TestApp::new(before(signal(None)));
        old.expect_text("[main.rs]");
        let chosen = signal(None);
        let mut new = TestApp::new(after(chosen, signal(HashSet::from(["src"]))));
        new.expect_text("[main.rs]");
        new.tree_item("main.rs").click();
        assert_eq!(chosen.get(), Some("main"));
    }

    struct Node {
        id: String,
        branch: bool,
    }

    fn node(id: &str, branch: bool) -> Node {
        Node {
            id: id.into(),
            branch,
        }
    }

    /// `on_expand`: answer at once. `on_expand_async`: keep the [`TreeLoad`] and
    /// complete it later, or use `load_children` to answer from a thread.
    fn lazy() -> impl View {
        tree(signal(vec![node("root", true)]), |n: &Node| n.id.clone())
            .label(|n| &n.id)
            .lazy(
                |n| n.branch,
                |id, load| {
                    load.complete(vec![node(&format!("{id}/leaf"), false)]);
                },
            )
            .size(260, 200)
    }

    #[test]
    fn a_branch_can_load_at_once() {
        let mut ui = TestApp::new(lazy());
        ui.tree_item("root").click();
        ui.press_key(sagui::core::event::Key::Right, Modifiers::empty());
        ui.pump_frame();
        ui.tree_item("root/leaf").expect_visible();
    }
}
