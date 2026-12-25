//! The examples in `crates/sagui/docs/migrating-to-0.5.md`, copied so that they are compiled
//! and run.
#![cfg(feature = "headless")]
use sagui::{
    core::{accesskit::Role, event::Modifiers},
    headless::TestApp,
    prelude::*,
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

    fn after(chosen: Signal<Option<u32>>) -> impl View {
        select(fruits(), |f| f.id)
            .label(|f| &f.name)
            .format_label(|f| format!("Fruit: {}", f.name))
            .search()
            .selected(chosen)
            .width(220)
    }

    fn by_name(chosen: Signal<Option<String>>) -> impl View {
        select_of(signal(names())).selected(chosen)
    }

    #[test]
    fn the_closed_field_shows_the_chosen_fruit() {
        let mut new = TestApp::new(after(signal(Some(1))));
        new.by_role(Role::ComboBox).expect_value("Fruit: Banana");
    }

    /// Plain strings need no key function: the text is the key.
    #[test]
    fn strings_are_their_own_key() {
        let chosen = signal(Some("Cherry".to_owned()));
        let mut ui = TestApp::new(by_name(chosen));
        ui.by_role(Role::ComboBox).expect_value("Cherry");
    }
}

mod plain_list {
    use super::*;

    fn after(chosen: Signal<Option<u32>>) -> impl View {
        list(fruits(), |f| f.id)
            .label(|f| &f.name)
            .row_height(|f| if f.big { 48.0 } else { 28.0 })
            .selected(chosen)
            .size(240, 200)
    }

    #[test]
    fn each_row_has_its_height() {
        let height = |ui: &mut TestApp| {
            ui.by_role(Role::ListBoxOption)
                .name("Banana")
                .bounds()
                .height()
        };
        let chosen = signal(None);
        let mut new = TestApp::new(after(chosen));
        assert_eq!(height(&mut new), 48.0);
        new.by_role(Role::ListBoxOption).name("Cherry").click();
        assert_eq!(chosen.get(), Some(2));
    }

    fn multi_after(chosen: Signal<HashSet<u32>>) -> impl View {
        list(fruits(), |f| f.id)
            .label(|f| &f.name)
            .selected_many(chosen)
            .checkboxes()
    }

    #[test]
    fn a_click_toggles() {
        let click = |ui: &mut TestApp, name: &str, modifiers| {
            let at = ui.by_role(Role::ListBoxOption).name(name).bounds().center();
            ui.click_at_with_modifiers(at, modifiers);
        };
        let chosen = signal(HashSet::new());
        let mut new = TestApp::new(multi_after(chosen));
        click(&mut new, "Apple", Modifiers::empty());
        click(&mut new, "Cherry", Modifiers::empty());
        assert_eq!(chosen.get(), HashSet::from([0, 2]));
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
    fn a_view_paints_its_own_row() {
        TestApp::new(painted_after())
            .by_text("2. Banana")
            .expect_visible();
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
    fn a_header_click_sorts() {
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

    /// What `enabled(false)` did to the width.
    #[test]
    fn a_column_can_be_kept_from_resizing() {
        let mut ui = TestApp::new(
            table(signal(rows()), |row| row[0].clone())
                .columns([Column::text("Name", |row: &Vec<String>| &row[0])
                    .width(140)
                    .resizable(false)
                    .movable(false)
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
    fn an_open_branch_shows_its_own_rows() {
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

mod other_changes {
    use super::*;

    fn theming() {
        let theme = signal(Theme::sagui().dark().accent(Accent::Teal));
        let _ = App::new().theme(theme);
        theme.update(|t| {
            t.colors.window = t.colors.hover;
            t.colors.on_accent = t.colors.accent;
            t.metrics.radius = 4.0;
            t.typography.body.size = 16.0;
            t.metrics.control_height = 28.0;
        });
        let _ = Theme::sagui().dark();
        let _ = Theme::sagui().light();
    }

    fn styled() -> impl View {
        button("Flat").style(|_, theme, _flags| ButtonStyle {
            background: theme.colors.surface,
            foreground: theme.colors.danger,
            border: None,
            radius: 0.0,
        })
    }

    fn toast(messages: Toasts) -> impl View {
        toast_host(
            messages,
            button("Save").on_click(move || {
                messages.success("Saved");
            }),
        )
    }

    fn view_switch(period: Signal<usize>) -> impl View {
        const NAMES: [&str; 3] = ["Day", "Week", "Month"];
        segmented([0, 1, 2], period).label(|i| NAMES[*i])
    }

    fn volume(value: Signal<f64>) -> impl View {
        number_input(value).range(0.0, 100.0)
    }

    fn name_field(name: Signal<String>) -> impl View {
        text_input(name).label("Name").validate(|s| {
            if s.is_empty() {
                Err("Enter a name")
            } else {
                Ok(())
            }
        })
    }

    fn toggle(theme: Signal<Theme>) -> impl View {
        button("Toggle").on_click(move || {
            theme.update(|t| {
                let next = Theme::sagui();
                *t = if t.dark { next.light() } else { next.dark() };
            });
        })
    }

    #[test]
    fn the_button_toggles_the_theme() {
        let theme = signal(Theme::sagui().light());
        let mut ui = TestApp::new(toggle(theme));
        ui.button("Toggle").click();
        assert!(theme.get().dark);
        ui.button("Toggle").click();
        assert!(!theme.get().dark);
    }

    fn notes(text: Signal<String>) -> impl View {
        multi_line_text_box(text).word_wrap(false)
    }

    /// How many lines the text of a box is drawn on.
    fn lines(view: impl View) -> usize {
        let ui = TestApp::new(view);
        let runs = ui.text_runs();
        let mut tops: Vec<i64> = runs
            .iter()
            .filter(|run| run.text.contains("long"))
            .map(|run| run.bounds.y0 as i64)
            .collect();
        tops.sort_unstable();
        tops.dedup();
        tops.len()
    }

    #[test]
    fn a_text_box_can_keep_long_lines() {
        let text = signal("a long line ".repeat(20));
        assert!(lines(multi_line_text_box(text)) > 1);
        assert_eq!(lines(notes(text)), 1);
    }

    #[test]
    fn the_new_forms_work() {
        theming();
        let _ = styled();

        let mut ui = TestApp::new(toast(toasts()));
        ui.button("Save").click();
        ui.by_text("Saved").expect_visible();

        let period = signal(0);
        let mut ui = TestApp::new(view_switch(period));
        ui.by_role(Role::RadioButton).name("Week").click();
        assert_eq!(period.get(), 1);

        let value = signal(250.0);
        let _ui = TestApp::new(volume(value));
        assert_eq!(value.get(), 250.0, "the value is left as it was");

        let mut ui = TestApp::new(name_field(signal("a".to_string())));
        ui.input("Name").fill("");
        ui.press_key(sagui::core::event::Key::Tab, Modifiers::default());
        ui.by_text("Enter a name").expect_visible();
    }
}

mod kept {
    use super::*;

    fn columns(many: Signal<HashSet<u32>>) -> impl View {
        table(fruits(), |f| f.id)
            .columns([
                Column::text("Name", |f: &Fruit| &f.name)
                    .width(60)
                    .sort_by(|a, b| a.id.cmp(&b.id)),
                Column::view("Size", |row: Row<Fruit>| {
                    label(move || row.with(|f| f.big).to_string())
                }),
            ])
            .selected_many(many)
    }

    fn with_text() -> impl View {
        table(fruits(), |f| f.id).columns([Column::view("Name", |row: Row<Fruit>| {
            label(move || row.with(|f| f.name.clone())).bold()
        })
        .as_text(|f| f.name.clone())])
    }

    fn rows() -> impl View {
        list(fruits(), |f| f.id)
            .label(|f| &f.name)
            .item(|row| label(move || row.with(|f| f.name.clone())))
    }

    fn chosen(value: Signal<Option<u32>>) -> impl View {
        select(fruits(), |f| f.id)
            .label(|f| &f.name)
            .selected(value)
    }

    #[test]
    fn the_new_columns_and_rows_show_the_items() {
        let mut ui = TestApp::new(columns(signal(HashSet::new())));
        ui.cell("Apple").expect_visible();
        ui.by_text("true").expect_visible();

        let mut ui = TestApp::new(with_text());
        ui.cell("Cherry").expect_visible();

        let mut ui = TestApp::new(rows());
        ui.by_text("Banana").expect_visible();

        let value = signal(Some(2));
        let _ui = TestApp::new(chosen(value));
        assert_eq!(value.get(), Some(2));
    }
}

fn viewer(source: Signal<String>) -> impl View {
    // Read-only, because what a closure returns cannot be written back. The default
    // language is now none, so name Rust.
    code_box(move || source.get()).language(syntax::RUST)
}

fn editor(source: Signal<String>) -> impl View {
    // Line numbers are on unless you turn them off.
    code_box(source).language(syntax::JSON)
}

fn read_only(source: Signal<String>) -> impl View {
    code_box(source)
        .language(syntax::XML)
        .line_numbers(false)
        .highlight_placeholders(true)
        .read_only(true)
}

#[test]
fn code_boxes_show_their_source() {
    let source = signal(String::from("fn"));
    let mut ui = TestApp::new(vstack((viewer(source), editor(source), read_only(source))));
    ui.by_role(Role::MultilineTextInput).expect_count(3);
}

/// The rows of the table about types that may grow, and about names.
mod types_that_may_grow {
    use super::*;
    use sagui::core::localization::LocaleFormats;

    #[test]
    fn a_match_has_an_arm_for_what_comes_later() {
        let height = match TabPlacement::Top {
            TabPlacement::Top => 1,
            _ => 0,
        };
        assert_eq!(height, 1);
    }

    #[test]
    fn locale_formats_and_menu_items_are_made_by_their_methods() {
        let mut formats = LocaleFormats::default();
        formats.hour12 = false;
        assert_eq!(formats.language_tag, "en-US");

        let item = MenuItem::action("Save", |_| {}).shortcut("Ctrl+S").danger();
        assert!(matches!(item, MenuItem::Action { danger: true, .. }));
    }

    #[test]
    fn names_are_given_without_into() {
        let name = String::from("City");
        let value = signal(String::new());
        let mut ui = TestApp::new(col![
            field(&name, text_box(value)),
            button("x").accessible_label(name.clone()),
        ]);
        ui.input("City").expect_visible();
        ui.button("City").expect_visible();
    }

    #[test]
    fn the_maximized_signal_is_bound() {
        let maximized = signal(false);
        let config = sagui::core::platform::AppConfig {
            maximized_signal: Some(maximized.bind()),
            ..Default::default()
        };
        assert!(config.maximized_signal.is_some());
    }

    #[test]
    fn what_was_a_literal_has_a_constructor() {
        use sagui::core::platform::{DispatcherMergeKey, TrayClickDisambiguator};
        use sagui::core::render::RenderPrimitiveStats;
        let _ = (DispatcherMergeKey(1), TrayClickDisambiguator::default());
        let mut row = TreeRow::new(1u32, "One");
        row.leaf_count = 2;
        assert_eq!((row.leaf_count, row.depth), (2, 0));
        let mut stats = RenderPrimitiveStats::default();
        stats.texts = 1;
        assert_eq!(stats.texts, 1);
        let busy = signal(true);
        let mut ui = TestApp::new(progress_bar(0.5).indeterminate(busy));
        ui.pump_frame();
    }
}
