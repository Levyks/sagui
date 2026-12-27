//! The examples in `docs/`, copied so that they are compiled and run.
#![cfg(feature = "headless")]

/// crates/sagui/docs/data-controls.md
mod cells {
    use sagui::prelude::*;

    struct Order {
        id: u64,
        customer: String,
        total: f64,
        late: bool,
    }

    fn money(value: f64) -> String {
        format!("$ {value:.2}")
    }

    fn orders(rows: Signal<Vec<Order>>, open: Signal<Option<u64>>) -> impl View {
        let state = table_state();
        table(rows, |o| o.id)
            .columns([
                Column::check(),
                Column::text("Customer", |o: &Order| &o.customer)
                    .id("customer")
                    .flex(2),
                Column::number("Total", |o: &Order| o.total)
                    .format(money)
                    .footer(|rows| money(rows.map(|o| o.total).sum())),
                Column::view("Status", |row: Row<Order>| {
                    text(move || row.with(|o| if o.late { "Late" } else { "On time" }.to_owned()))
                })
                .sort_key(|o| o.late)
                .as_text(|o| if o.late { "Late" } else { "On time" }.to_owned()),
            ])
            .state(state)
            .on_activate(move |id| open.set(Some(id)))
            .row_menu(move |o: &Order| {
                let id = o.id;
                vec![MenuItem::action("Open", move |_| open.set(Some(id)))]
            })
            .configurable_columns()
            .copy_headers()
            .flex(1)
    }

    #[test]
    fn the_orders_table_works() {
        let open = signal(None);
        let order = |id, customer: &str, late| Order {
            id,
            customer: customer.into(),
            total: 12.5,
            late,
        };
        let rows = signal(vec![order(7, "Ada", true), order(8, "Bob", false)]);
        let mut ui = sagui::headless::TestApp::new(orders(rows, open));
        ui.cell("Late").expect_visible();
        // The footer adds them up.
        ui.expect_text("$ 25.00");
        ui.row("Ada").double_click();
        assert_eq!(open.get(), Some(7));
    }
}

/// crates/sagui/docs/forms.md
mod search {
    use sagui::prelude::*;

    fn add_member(people: Signal<Vec<(u64, String)>>, added: Signal<Option<u64>>) -> impl View {
        let query = signal(String::new());
        let picked = signal(None::<u64>);

        form![
            // Consumes Enter, so typing a query and pressing Enter does not add anyone.
            text_input(query).label("Search").on_submit(|| ()),
            list(people, |person| person.0)
                .label(|person| &person.1)
                .filter(move |person| {
                    query.with(|q| person.1.to_lowercase().contains(&q.to_lowercase()))
                })
                .selected(picked)
                .height(160),
            submit_button("Add"),
        ]
        .on_submit(move || added.set(picked.get()))
    }

    #[test]
    fn enter_in_the_search_field_does_not_submit() {
        use sagui::core::event::{Key, Modifiers};
        let added = signal(None::<u64>);
        let people = signal(vec![(1, "Ada".to_owned())]);
        let mut ui = sagui::headless::TestApp::new(add_member(people, added));
        ui.option("Ada").click();
        ui.input("Search").fill("ad");
        ui.press_key(Key::Enter, Modifiers::empty());
        assert_eq!(added.get(), None);
        ui.button("Add").click();
        assert_eq!(added.get(), Some(1));
    }
}

/// crates/sagui/docs/reactivity.md
mod layers {
    use sagui::prelude::*;

    fn page(content: impl View, saving: Signal<bool>) -> impl View {
        stack![
            content,
            show(
                saving,
                text("Saving").align_self(Alignment::End, Alignment::Start)
            ),
        ]
    }

    #[test]
    fn the_message_shows_only_while_saving() {
        let saving = signal(true);
        let mut ui = sagui::headless::TestApp::new(page(text("Notes"), saving));
        ui.expect_text("Saving");
        saving.set(false);
        ui.pump_frame();
        ui.by_text("Saving").expect_count(0);
        ui.expect_text("Notes");
    }
}

/// crates/sagui/docs/data-controls.md
mod nothing_to_show {
    use sagui::prelude::*;

    fn tasks(tasks: Signal<Vec<String>>) -> impl View {
        virtual_list(tasks, |task: Row<String>| {
            text(move || task.with(String::clone))
        })
        .key(String::clone)
        .empty(|| text("Nothing to do"))
    }

    #[test]
    fn the_message_shows_only_while_empty() {
        let all = signal(Vec::new());
        let mut ui = sagui::headless::TestApp::new(tasks(all));
        ui.expect_text("Nothing to do");
        all.set(vec!["Tea".into()]);
        ui.pump_frame();
        ui.by_text("Nothing to do").expect_count(0);
        ui.expect_text("Tea");
    }
}

/// crates/sagui/docs/headless-testing.md
mod locate {
    use sagui::{
        headless::{Role, TestApp},
        prelude::*,
    };

    #[test]
    fn pick_a_person() {
        let selected = signal(None::<u32>);
        let mut ui = TestApp::builder().mount(|| {
            let people = signal(vec![(1u32, "Ada")]);
            table(people, |person| person.0)
                .columns([Column::text("Name", |person: &(u32, &str)| person.1)])
                .selected(selected)
        });

        // The row, its cell and the painted name are one match.
        ui.by_text("Ada").click();
        assert_eq!(selected.get(), Some(1));
        ui.by_role(Role::GridCell).name("Ada").expect_visible();
    }

    #[test]
    fn a_row_menu_and_a_form_error() {
        let name = signal(String::new());
        let rows = signal(vec![(1u32, "Ada")]);
        let mut ui = TestApp::builder().size(400, 400).mount(move || {
            col![
                text_input(name).label("Name").required(),
                button("Go"),
                table(rows, |r| r.0)
                    .columns([Column::check(), Column::text("Name", |r: &(u32, &str)| r.1),])
                    .row_menu(move |r| {
                        let id = r.0;
                        vec![MenuItem::action("Delete", move |_| {
                            rows.update(|rows| rows.retain(|r| r.0 != id))
                        })]
                    }),
            ]
        });

        // A required field says so once it was visited.
        ui.input("Name").click();
        ui.button("Go").click();
        ui.input("Name").expect_error("required");

        // The check box of the row has its name too, so ask for the cell.
        ui.by_text("Ada").expect_count(2);
        ui.row("Ada").checkbox("Ada").click();
        ui.cell("Ada").right_click();
        ui.menu_item("Delete").click();
        assert!(rows.get_untracked().is_empty());
    }
}

/// crates/sagui/docs/popups.md
mod popups {
    use sagui::prelude::*;

    fn help() -> impl View {
        let open = signal(false);
        popup(
            open,
            button("Help").on_click(move || open.set(true)),
            || card(text("Press F1 for the manual.")),
        )
        .placement(PopupPlacement::Top)
    }

    fn sizes(chosen: RwSignal<&'static str>) -> impl View {
        button(move || format!("Size: {}", chosen.get())).on_click_with(move |cx| {
            let choice = move |name: &'static str| {
                button(name).on_click_with(move |cx| {
                    chosen.set(name);
                    cx.choose_popup();
                })
            };
            cx.popup(card(col![choice("Small"), choice("Large")]))
                .side(Side::Bottom)
                .focus(PopupFocus::MoveInside)
                .open();
        })
    }

    fn suggestions(query: RwSignal<String>, row: RwSignal<usize>) -> impl View {
        popup(signal(false), text_box(query), || text("Suggestions")).on_key(move |_, key, _| {
            match key {
                Key::Down => {
                    row.update(|r| *r += 1);
                    true
                }
                Key::Up => {
                    row.update(|r| *r = r.saturating_sub(1));
                    true
                }
                _ => false,
            }
        })
    }

    fn rename(open: RwSignal<bool>, name: RwSignal<String>, dirty: RwSignal<bool>) -> impl View {
        dialog(open, move || {
            col![
                text_box(name),
                button("Save").primary().on_click(move || open.set(false)),
            ]
        })
        .title("Rename")
        .default_action(move |_| open.set(false))
        .cancel(move |_| name.set(String::new()))
        .on_close_request(move || !dirty.get())
    }

    #[test]
    fn popup_examples_build() {
        let text = signal(String::new());
        let off = signal(false);
        let _ui = sagui::headless::TestApp::new(col![
            help(),
            sizes(signal("Small")),
            suggestions(text, signal(0)),
            rename(off, text, off),
        ]);
    }
}

/// crates/sagui/docs/data-controls.md
mod lists {
    use sagui::prelude::*;

    struct Device {
        id: u64,
        name: String,
        site: String,
        retired: bool,
    }

    fn devices(rows: Signal<Vec<Device>>, picked: Signal<Vec<u64>>) -> impl View {
        list(rows, |d| d.id)
            .label(|d| &d.name)
            .item(|row| {
                col![
                    label(move || row.with(|d| d.name.clone())),
                    label(move || row.with(|d| d.site.clone())),
                ]
            })
            .group_by(|d| d.site.clone())
            .separators()
            .disabled_if(|d| d.retired)
            .selected_many(picked)
            .on_activate(|id| println!("open {id}"))
            .row_menu(|d| {
                let name = d.name.clone();
                vec![MenuItem::action("Print name", move |_| println!("{name}"))]
            })
    }

    #[test]
    fn the_list_example_mounts() {
        let rows = signal(vec![Device {
            id: 1,
            name: "Meter".into(),
            site: "North".into(),
            retired: false,
        }]);
        let picked = signal(Vec::new());
        sagui::headless::TestApp::builder()
            .mount(|| devices(rows, picked))
            .expect_text("Meter");
    }
}

/// crates/sagui/docs/data-controls.md
mod virtual_lists {
    use sagui::prelude::*;

    fn lines() -> impl View {
        virtual_list(100_000usize, |i| label(format!("Line {i}")))
    }

    fn photos(names: Signal<Vec<(u64, String)>>) -> impl View {
        virtual_grid(names, 120.0, 80.0, |photo| {
            label(move || photo.with(|p| p.1.clone()))
        })
        .key(|p| p.0)
    }

    #[test]
    fn the_virtual_examples_mount() {
        sagui::headless::TestApp::builder()
            .mount(lines)
            .expect_text("Line 0");
        let names = signal(vec![(1, "a.png".to_owned())]);
        sagui::headless::TestApp::builder()
            .mount(|| photos(names))
            .expect_text("a.png");
    }
}

/// crates/sagui/docs/data-controls.md
mod selects {
    mod address {
        use sagui::prelude::*;

        struct Country {
            code: u32,
            name: String,
            region: String,
        }

        fn address(countries: Signal<Vec<Country>>, chosen: Signal<Option<u32>>) -> impl View {
            select(countries, |c| c.code)
                .label(|c| &c.name)
                .group_by(|c| c.region.clone())
                .field_label("Country")
                .placeholder("Choose a country")
                .search()
                .clearable()
                .required()
                .selected(chosen)
        }

        #[test]
        fn renders() {
            let _ui = sagui::headless::TestApp::builder()
                .mount(|| address(signal(Vec::new()), signal(None)));
        }
    }
    mod labels {
        use sagui::prelude::*;

        fn labels(tags: Signal<Vec<String>>, chosen: Signal<Vec<String>>) -> impl View {
            select_of(tags)
                .field_label("Tags")
                .search()
                .select_all()
                .max_selected(5)
                .selected_many(chosen)
                .validate(|tags| (!tags.is_empty()).then_some(()).ok_or("Add a tag"))
        }

        #[test]
        fn renders() {
            let _ui = sagui::headless::TestApp::builder()
                .mount(|| labels(signal(vec!["a".to_owned()]), signal(Vec::new())));
        }
    }
    mod priority {
        use sagui::prelude::*;
        use std::borrow::Cow;

        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        enum Priority {
            Low,
            High,
        }

        impl Choice for Priority {
            type Key = Priority;

            fn key(&self) -> Priority {
                *self
            }

            fn label(&self) -> Cow<'_, str> {
                match self {
                    Priority::Low => "Low".into(),
                    Priority::High => "High".into(),
                }
            }
        }

        fn priority(value: Signal<Option<Priority>>) -> impl View {
            select_of(signal(vec![Priority::Low, Priority::High]))
                .field_label("Priority")
                .selected(value)
        }

        #[test]
        fn renders() {
            let _ui = sagui::headless::TestApp::builder().mount(|| priority(signal(None)));
        }
    }
    mod people {
        use sagui::{
            prelude::*,
            widgets::{Query, Reply, remote},
        };
        use std::thread;

        fn fetch(query: &Query) -> Result<Vec<String>, String> {
            Ok(vec![format!("{} {}", query.text, query.offset)])
        }

        fn people(value: Signal<Option<String>>) -> impl View {
            let source = remote(|query: Query, reply: Reply<String>| {
                thread::spawn(move || match fetch(&query) {
                    Ok(found) => reply.page(found, false),
                    Err(error) => reply.fail(error),
                });
            })
            .min_chars(2);
            select_of(source)
                .field_label("Owner")
                .search()
                .selected(value)
        }

        #[test]
        fn renders() {
            let _ui = sagui::headless::TestApp::builder().mount(|| people(signal(None)));
        }
    }
}

/// crates/sagui/docs/data-controls.md
#[test]
fn a_query_for_a_loader() {
    use sagui::widgets::{Query, Sort};
    let query = Query::default()
        .text("ad")
        .sort(Sort::new("name").descending());
    assert_eq!((query.text.as_str(), query.limit), ("ad", 50));
}

/// crates/sagui/docs/data-controls.md
mod suggestions {
    use sagui::prelude::*;

    fn address(city: Signal<String>) -> impl View {
        let cities = signal(vec!["Porto", "Recife", "Santos"]);
        text_input(city).label("City").suggestions(cities)
    }

    #[test]
    fn renders() {
        let _ui = sagui::headless::TestApp::builder().mount(|| address(signal(String::new())));
    }
}

/// crates/sagui/docs/forms.md
mod own_language {
    use sagui::prelude::syntax::{CLike, Language, LineState, Quote, Token, TokenKind};
    use sagui::prelude::*;

    /// `# comments`, `[section]` headers and `key = value`.
    fn ini(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
        let text = line.trim_start();
        let start = line.len() - text.len();
        if text.starts_with('#') {
            out.push(Token::new(start..line.len(), TokenKind::Comment));
        } else if text.starts_with('[') {
            out.push(Token::new(start..line.len(), TokenKind::TypeName));
        } else if let Some(equals) = line.find('=') {
            out.push(Token::new(start..equals, TokenKind::AttrName));
            out.push(Token::new(equals + 1..line.len(), TokenKind::StringLit));
        }
        state
    }

    const INI: Language = Language::new("ini", ini);

    static SQL_RULES: CLike = CLike::EMPTY
        .keywords(&["from", "select", "where"])
        .line_comment("--")
        .block_comment("/*", "*/")
        .quotes(&[Quote::new("'", "'").doubled()]);

    const SQL: Language = Language::c_like("sql", &SQL_RULES).indent_after("(");

    fn settings(text: Signal<String>) -> impl View {
        code_box(text).language(INI)
    }

    fn query() -> impl View {
        code_box("select name from users -- all of them").language(SQL)
    }

    #[test]
    fn both_show_their_text() {
        let text = signal(String::from("[a]\nb = 1"));
        let mut ui = sagui::headless::TestApp::new(vstack((settings(text), query())));
        ui.expect_text("[a]");
        ui.expect_text("select");
    }
}

/// crates/sagui/docs/forms.md
mod handle {
    use sagui::prelude::*;

    /// Puts each field of a flat object on its own line.
    fn format_json(source: &str) -> String {
        source.replace(',', ",\n")
    }

    fn json_editor(json: Signal<String>) -> impl View {
        let editor = text_handle();
        col![
            row![
                button("Format JSON")
                    .on_click(move || editor.replace_all(format_json(&json.get()))),
                button("Undo")
                    .enabled(move || editor.can_undo())
                    .on_click(move || editor.undo()),
                button("Redo")
                    .enabled(move || editor.can_redo())
                    .on_click(move || editor.redo()),
            ],
            code_box(json).language(syntax::JSON).text_handle(editor),
        ]
    }

    #[test]
    fn formatting_can_be_undone() {
        let json = signal(String::from("{\"a\":1,\"b\":2}"));
        let mut ui = sagui::headless::TestApp::new(json_editor(json));
        ui.button("Format JSON").click();
        assert_eq!(json.get(), "{\"a\":1,\n\"b\":2}");
        ui.button("Undo").click();
        assert_eq!(json.get(), "{\"a\":1,\"b\":2}");
        ui.button("Redo").click();
        assert_eq!(json.get(), "{\"a\":1,\n\"b\":2}");
    }
}

/// crates/sagui/docs/layout-contract.md and crates/sagui/docs/getting-started.md
mod centred_page {
    use sagui::headless::TestApp;
    use sagui::prelude::*;

    fn page(name: Signal<String>) -> impl View {
        scroll(
            col![
                col![text("Settings").heading(), text_input(name).label("Name")]
                    .gap(12)
                    .centered(560.)
            ]
            .padding(16),
        )
    }

    #[test]
    fn the_page_is_centred_and_takes_a_narrow_window() {
        for (window, expected) in [(900., (170., 730.)), (400., (16., 384.))] {
            let name = signal(String::new());
            let mut ui = TestApp::builder()
                .size(window, 400)
                .mount(move || page(name));
            let field = ui.input("Name").bounds();
            assert_eq!((field.x0, field.x1), expected, "window {window}");
        }
    }
}

/// docs/system.md
mod system_services {
    use sagui::headless::TestHarness;
    use sagui::prelude::*;

    fn view() -> impl View {
        let said = signal(String::new());
        col![
            button("Open the website").on_click(move || {
                if let Err(error) = system::open_url("https://example.com") {
                    said.set(error.to_string());
                }
            }),
            button("Choose a picture").on_click(move || {
                let picker = system::FilePicker::new().images();
                let asked = system::pick_files(picker, move |files| {
                    said.set(match files.first() {
                        Some(file) => file.name().to_owned(),
                        None => "Nothing chosen".to_owned(),
                    });
                });
                if let Err(error) = asked {
                    said.set(error.to_string());
                }
            }),
            text(move || said.get()),
        ]
    }

    #[test]
    fn links_and_pictures_work_and_say_when_they_cannot() {
        let mut app = TestHarness::new(view());
        let system = app.system();
        app.button("Open the website").click();
        assert_eq!(system.opened(), ["https://example.com"]);
        app.button("Choose a picture").click();
        app.run_tasks();
        assert!(app.drawn_texts().contains(&"Nothing chosen"));
        system.fail_with(system::SystemError::Unsupported);
        app.button("Choose a picture").click();
        assert!(
            app.drawn_texts()
                .contains(&"not supported on this platform")
        );
    }
}

/// docs/system.md, files and folders
mod dropped_files {
    use sagui::headless::{TestApp, TestHarness};
    use sagui::prelude::*;

    fn import(notes: RwSignal<Vec<String>>) -> impl View {
        // Dropped or chosen, the files are of one type.
        let add = move |files: Vec<system::PickedFile>| {
            for file in files {
                if let Ok(bytes) = file.read() {
                    notes.update(|n| n.push(String::from_utf8_lossy(&bytes).into_owned()));
                }
            }
        };
        let choose = move || {
            let picker = system::FilePicker::new().kinds([".txt"]).multiple();
            let _ = system::pick_files(picker, add);
        };
        drop_zone(col![
            text("Drop your notes here"),
            button("Choose files").on_click(choose),
        ])
        .accept_extensions(["txt"])
        .on_files(move |files, _| add(files))
    }

    #[test]
    fn notes_are_dropped_or_chosen() {
        let notes = signal(Vec::new());
        let note = |text: &str| system::PickedFile::from_bytes("a.txt", "", text);
        let mut ui: TestHarness = TestApp::builder()
            .size(300, 200)
            .mount(move || import(notes));
        let at = ui.by_text("Drop your notes here").center();
        let picture = system::PickedFile::from_bytes("b.png", "", *b"x");
        ui.drop_files(at, [note("dropped"), picture]);
        ui.system().pick(vec![note("chosen")]);
        ui.button("Choose files").click();
        ui.run_tasks();
        assert_eq!(notes.get(), ["dropped", "chosen"]);
    }
}

mod system_folders {
    use sagui::headless::TestHarness;
    use sagui::prelude::*;

    fn view() -> impl View {
        let folder = signal(None::<std::path::PathBuf>);
        col![
            button("Choose a folder").on_click(move || {
                let _ = system::pick_folder(move |chosen| folder.set(chosen));
            }),
            button("Show the report").on_click(move || {
                if let Some(folder) = folder.get() {
                    let _ = system::reveal_path(folder.join("report.pdf"));
                }
            }),
        ]
    }

    #[test]
    fn a_file_of_the_chosen_folder_is_shown() {
        let mut app = TestHarness::new(view());
        let system = app.system();
        system.pick_next_folder("reports");
        app.button("Choose a folder").click();
        app.run_tasks();
        app.button("Show the report").click();
        let report = std::path::Path::new("reports").join("report.pdf");
        assert_eq!(system.revealed_paths(), [report]);
    }
}

/// crates/sagui/docs/phone.md
mod phone {
    use sagui::core::accesskit::Role;
    use sagui::core::geometry::Vec2;
    use sagui::core::touch::TouchPhase::{Ended, Moved, Started};
    use sagui::headless::TestHarness;
    use sagui::prelude::*;
    use std::time::Duration;

    fn pages() -> impl View {
        let pages = Pages::new();
        page_stack(
            pages,
            button("Details").on_click(move || pages.push("Details", || label("More here"))),
        )
    }

    fn places() -> impl View {
        navigation_view(
            signal(0),
            vec![
                nav_item("Home", label("Home")),
                nav_item("Settings", label("Settings")),
            ],
        )
        .display_mode(PaneDisplayMode::Auto)
        .bottom_bar()
    }

    fn inbox(busy: RwSignal<bool>) -> impl View {
        let row = swipe_actions(row![label("Message")].padding(16)).trailing([swipe_action(
            "Delete",
            || println!("deleted"),
        )
        .danger()]);
        pull_to_refresh(busy, move || busy.set(true), scroll_viewer(row))
    }

    fn phone(view: impl View) -> TestHarness {
        let theme = Theme::sagui().density(Density::Touch);
        let ui = TestHarness::new(view).with_size(360.0, 720.0);
        let mut ui = ui.bind_theme(theme);
        ui.pump_frame();
        ui
    }

    #[test]
    fn the_examples_do_what_the_page_says() {
        let mut ui = phone(pages());
        ui.button("Details").click();
        ui.advance_time(Duration::from_secs(1));
        assert!(ui.drawn_texts().contains(&"More here"));
        assert!(ui.go_back());

        let mut ui = phone(places());
        assert!(ui.by_role(Role::Link).name("Settings").center().y > 600.0);

        let busy = signal(false);
        let mut ui = phone(inbox(busy));
        let top = Point::new(100.0, 20.0);
        ui.touch(Started, 0, top);
        for step in 1..=30 {
            ui.advance_time(Duration::from_millis(16));
            ui.touch(Moved, 0, top + Vec2::new(0.0, f64::from(step) * 10.0));
        }
        ui.touch(Ended, 0, top + Vec2::new(0.0, 300.0));
        assert!(busy.get());
    }
}

/// crates/sagui/docs/android.md
#[cfg(feature = "native")]
#[allow(dead_code)]
mod android {
    use sagui::prelude::*;

    sagui::android_main!(run);

    // Opens a window, so it is only compiled.
    pub fn run() {
        App::new().title("Hello").run(|| text("Hello"));
    }
}

/// crates/sagui/docs/theming.md
mod look {
    use sagui::prelude::*;

    fn paper() -> Theme {
        Theme::sagui().radius(2.0).configure(|t| {
            t.slider.thumb = 20.0;
            t.slider.track = 6.0;
            t.toggle.width = 44.0;
            t.toggle.height = 24.0;
            t.progress.height = 10.0;
            t.badge.radius = Some(2.0);
        })
    }

    fn network(volume: Signal<f64>, wifi: Signal<bool>) -> impl View {
        let form = col![
            toggle_switch("Wi-Fi", wifi).style(|style, theme, _state, on| ToggleStyle {
                track: if on {
                    theme.colors.success
                } else {
                    style.track
                },
                ..style
            }),
            slider(volume, 0.0, 100.0).style(|style, theme, _state| SliderStyle {
                fill: theme.colors.text,
                border: theme.colors.text,
                ..style
            }),
            progress_bar(volume),
            badge("Connected").success(),
        ]
        .gap(12.0);
        theme_scope(paper(), form)
    }

    fn strip_and_field(page: Signal<usize>, query: Signal<String>) -> impl View {
        let pages = vec![tab_item("One", label("1"))];
        col![
            tab_control(page, pages)
                .style(TabStyle::Pill)
                .strip_style(|style, theme, _state| TabsStyle {
                    selected_fill: theme.colors.accent,
                    selected_text: theme.colors.on_accent,
                    ..style
                }),
            text_box(query).style(|style, theme, _state| InputStyle {
                background: theme.colors.window,
                radius: 16.0,
                ..style
            }),
        ]
    }

    fn toolbar(actions: impl View) -> impl View {
        theme_scope_with(
            |theme: Theme| theme.configure(|t| t.button.padding_x = 8.0),
            actions,
        )
    }

    #[test]
    fn a_toolbar_has_narrow_buttons() {
        let view = vstack((toolbar(hstack((button("A"),))), hstack((button("B"),))));
        let mut ui = sagui::headless::TestApp::new(view);
        let mut width = |name| {
            let mut button = ui.by_role(sagui::headless::Role::Button).name(name);
            button.bounds().width()
        };
        assert!(width("A") < width("B"));
    }

    #[test]
    fn a_strip_and_a_field_take_a_style() {
        let view = strip_and_field(signal(0), signal(String::new()));
        let mut ui = sagui::headless::TestApp::new(view);
        ui.by_role(sagui::headless::Role::Tab).name("One").bounds();
    }

    #[test]
    fn the_look_reaches_the_controls() {
        let mut ui = sagui::headless::TestApp::new(network(signal(40.0), signal(true)));
        ui.expect_text("Connected");
        assert_eq!(
            ui.by_role(sagui::headless::Role::Switch).bounds().height(),
            32.0
        );
        ui.assert_accessible();
    }
}

/// docs/desktop.md
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
mod desktop {
    use sagui::prelude::*;

    fn notes(second: Signal<u32>) -> App {
        App::new()
            .title("Notes")
            .app_id("dev.example.notes")
            .remember_window()
            .single_instance(move |start| {
                for file in &start.args {
                    // A relative path is from the folder of the second start.
                    let path = start.cwd.join(file);
                    println!("open {}", path.display());
                }
                second.update(|n| *n += 1);
            })
    }

    #[test]
    fn both_are_asked_of_the_host() {
        let app = notes(signal(0));
        let identity = app.config().identity.as_ref().unwrap();
        assert_eq!(identity.app_id.as_deref(), Some("dev.example.notes"));
        assert!(identity.extension.is_some());
    }
}

/// crates/sagui/docs/controls.md
mod theme_button {
    use sagui::headless::TestApp;
    use sagui::prelude::*;

    fn theme_button(mode: RwSignal<ThemeMode>) -> impl View {
        let system = system_dark();
        let dark = memo(move || match mode.get() {
            ThemeMode::System => system.get(),
            mode => mode == ThemeMode::Dark,
        });
        let label = move || String::from(if dark.get() { "Light" } else { "Dark" });
        button(label).on_click(move || {
            mode.set(if dark.get_untracked() {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            });
        })
    }

    #[test]
    fn the_first_click_changes_the_theme() {
        let mode = signal(ThemeMode::System);
        let mut ui = TestApp::builder()
            .mount(move || theme_button(mode))
            .theme_mode(mode);
        ui.set_system_dark(true);
        ui.pump_frame();
        ui.button("Light").click();
        assert!(!ui.theme().dark);
        ui.button("Dark").click();
        assert!(ui.theme().dark);
    }
}

#[allow(dead_code)]
mod controls {
    use sagui::prelude::*;

    #[allow(dead_code, reason = "compiled, as the guide has it")]
    fn topic(name: RwSignal<String>, notes: RwSignal<String>) -> impl View {
        col![
            label(name)
                .trimming(TextTrimming::MiddleEllipsis)
                .tooltip_when_cut(),
            text_block(notes).wrap().line_height(24.0),
        ]
    }

    #[allow(dead_code)]
    fn checked(source: RwSignal<String>) -> impl View {
        code_box(source).language(syntax::JSON).marks(move || {
            let found = source.with(|text| text.find("ture"));
            found
                .map(|at| CodeMark::new(at..at + 4, MarkTone::Error).tooltip("Unknown word"))
                .into_iter()
                .collect::<Vec<_>>()
        })
    }

    fn payload(body: String) -> impl View {
        card(code_box(body).language(syntax::JSON).quiet().rows(1, 12))
    }
    // Only compiled. Not an attribute, which would break up the guide's block.
    const _: () = {
        let _ = payload;
    };

    fn note(title: RwSignal<String>, pinned: RwSignal<bool>) -> impl View {
        context_menu(
            button(move || title.get()),
            vec![
                MenuItem::checkable("Pinned", pinned),
                MenuItem::separator(),
                MenuItem::action("Delete", move |_| title.set("Deleted".into())).danger(),
            ],
        )
    }

    fn bar(saved: RwSignal<bool>) -> impl View {
        menu_bar(vec![
            (
                "File",
                vec![MenuItem::action("Save", move |_| saved.set(true))],
            ),
            ("Help", vec![MenuItem::disabled("About")]),
        ])
    }

    fn export(format: RwSignal<&'static str>) -> impl View {
        let choose = move |name: &'static str| MenuItem::action(name, move |_| format.set(name));
        row![
            split_button("Export", move |_| format.set("PDF"), vec![choose("CSV")]),
            drop_down_button("Export as", vec![choose("HTML"), choose("Text")]),
        ]
        .gap(8)
    }

    fn advanced(open: RwSignal<bool>, proxy: RwSignal<String>) -> impl View {
        expander("Advanced", open, text_input(proxy).label("Proxy"))
    }

    fn address(city: RwSignal<String>, street: RwSignal<String>) -> impl View {
        group_box(
            "Address",
            col![
                text_input(street).label("Street"),
                text_input(city).label("City"),
            ]
            .gap(8),
        )
    }

    fn tools(count: RwSignal<u32>) -> impl View {
        tool_bar((
            button("New").on_click(move || count.update(|n| *n += 1)),
            button("Reset").on_click(move || count.set(0)),
        ))
    }

    fn ink(color: RwSignal<Color>) -> impl View {
        color_picker(color)
            .label("Ink")
            .alpha()
            .swatches([Color::rgb(236, 72, 153), Color::rgb(15, 23, 42)])
    }

    fn meter(level: RwSignal<f64>) -> impl View {
        custom_paint(120.0, 8.0, move |cx, bounds| {
            let theme = cx.theme();
            cx.fill_rect(bounds, theme.colors.hairline);
            let filled = bounds.width() * level.get().clamp(0.0, 1.0);
            let bar = Rect::new(bounds.x0, bounds.y0, bounds.x0 + filled, bounds.y1);
            cx.fill_rect(bar, theme.colors.accent);
        })
        .accessible_label("Disk usage")
    }

    fn swatch() -> impl View {
        let pixels = [220, 40, 40, 255].repeat(16 * 16);
        image_view(ImageData::from_rgba(16, 16, pixels))
            .size(64.0, 64.0)
            .fit(ImageFit::Cover)
            .accessible_label("Red square")
    }

    #[test]
    fn the_controls_build() {
        let text = signal(String::new());
        let off = signal(false);
        let view = col![
            note(signal(String::from("Note")), off),
            bar(off),
            export(signal("PDF")),
            advanced(off, text),
            address(text, text),
            tools(signal(0)),
            ink(signal(Color::rgb(236, 72, 153))),
            meter(signal(0.5)),
            swatch(),
        ];
        let ui = sagui::headless::TestApp::new(scroll(view));
        ui.assert_accessible();
    }

    #[test]
    fn a_note_has_a_menu() {
        let title = signal(String::from("Call Ada"));
        let pinned = signal(false);
        let mut ui = sagui::headless::TestApp::new(col![note(title, pinned)]);
        let at = ui.button("Call Ada").bounds().center();
        ui.right_click_at(at);
        ui.menu_item("Delete").click();
        assert_eq!(title.get(), "Deleted");
        ui.button("Deleted").click();
        ui.press_key(Key::F(10), sagui::core::event::Modifiers::SHIFT);
        ui.menu_item("Delete").expect_visible();
    }
}

/// crates/sagui/docs/custom-widgets.md
mod own_widget {
    use sagui::core::accesskit::{Action, ActionData, ActionRequest, Node, Role};
    use sagui::widget_prelude::*;

    const DOT: f64 = 24.0;

    struct Rating(RwSignal<u8>);

    impl View for Rating {
        fn build(self, tree: &mut UiTree) -> NodeId {
            tree.insert_widget(self, Default::default())
        }
    }

    impl Widget for Rating {
        fn initial_flags(&self) -> NodeFlags {
            NodeFlags::FOCUSABLE
        }

        fn measure(
            &mut self,
            _: &mut TreeLayoutCx<'_>,
            _: &[NodeId],
            limits: BoxConstraints,
        ) -> Size {
            limits.constrain(Size::new(DOT * 5.0, DOT))
        }

        fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
            let theme = cx.theme();
            let value = self.0.get();
            for i in 0..5 {
                let center = Point::new(bounds.x0 + DOT * (f64::from(i) + 0.5), bounds.center().y);
                let color = if i < value {
                    theme.colors.accent
                } else {
                    theme.colors.hairline
                };
                cx.fill_circle(center, DOT * 0.35, color);
            }
            if state.contains(NodeFlags::FOCUS_VISIBLE) {
                let ring = RoundedRect::from_rect(bounds.inflate(2.0, 2.0), 4.0);
                cx.stroke_rounded_rect(ring, theme.colors.focus_ring, 2.0);
            }
        }

        fn event(
            &mut self,
            _: &mut Cx<'_>,
            event: &Event,
            bounds: Rect,
            state: NodeFlags,
        ) -> Propagation {
            if state.contains(NodeFlags::DISABLED) {
                return Propagation::Continue;
            }
            let value = self.0.get_untracked();
            let next = match event {
                Event::PointerUp { pos, .. } if bounds.contains(*pos) => {
                    ((pos.x - bounds.x0) / DOT) as u8 + 1
                }
                Event::KeyDown {
                    key: Key::Right, ..
                } => value + 1,
                Event::KeyDown { key: Key::Left, .. } => value.saturating_sub(1),
                _ => return Propagation::Continue,
            };
            self.0.set(next.min(5));
            Propagation::Stop
        }

        fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<Node> {
            let mut node = Node::new(Role::Slider);
            node.set_numeric_value(f64::from(self.0.get_untracked()));
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(5.0);
            node.add_action(Action::SetValue);
            Some(node)
        }

        fn on_accessibility_action(
            &mut self,
            _: &mut Cx<'_>,
            request: &ActionRequest,
            _: Rect,
            state: NodeFlags,
        ) {
            if let (false, Some(ActionData::NumericValue(value))) =
                (state.contains(NodeFlags::DISABLED), &request.data)
            {
                self.0.set(value.clamp(0.0, 5.0) as u8);
            }
        }
    }

    #[test]
    fn keys_and_clicks_set_the_rating() {
        let stars = signal(0);
        let mut ui = sagui::headless::TestApp::new(col![Rating(stars).accessible_label("Rating")]);
        let mut rating = ui.by_role(sagui::headless::Role::Slider).name("Rating");
        let bounds = rating.bounds();
        rating.click();
        assert_eq!(stars.get(), 3);
        ui.press_key(Key::Right, Default::default());
        assert_eq!(stars.get(), 4);
        ui.click_at(Point::new(bounds.x0 + 1.0, bounds.center().y));
        assert_eq!(stars.get(), 1);
        ui.expect_no_overflow();
        ui.assert_accessible();
    }
}

/// crates/sagui/docs/navigation-and-feedback.md
mod tabs {
    use sagui::prelude::*;

    fn files(open: RwSignal<Vec<u32>>, current: RwSignal<Option<u32>>) -> impl View {
        keyed_tabs(
            open,
            current,
            |id| *id,
            |id| format!("File {id}"),
            |id| text(format!("Contents of file {id}")),
        )
        .on_close(move |index| {
            open.update(|files| {
                files.remove(index);
            })
        })
    }

    #[test]
    fn a_tab_closes() {
        let open = signal(vec![1, 2]);
        let mut ui = sagui::headless::TestApp::new(files(open, signal(Some(1))));
        ui.tab("File 1").click();
        ui.press_key(Key::Delete, Default::default());
        assert_eq!(open.get(), [2]);
        ui.expect_text("Contents of file 2");
    }
}

/// crates/sagui/docs/localization.md
mod catalog {
    use sagui::localization::Message;

    fn untranslated(mine: &[(Message, &str)]) -> Vec<Message> {
        Message::ALL
            .into_iter()
            .filter(|key| !mine.iter().any(|(listed, _)| listed == key))
            .collect()
    }

    #[test]
    fn every_key_left_out_is_listed() {
        let missing = untranslated(&[(Message::Required, "Obrigatorio")]);
        assert_eq!(missing.len(), Message::ALL.len() - 1);
    }
}

/// README.md. Its programs open windows, so they are only compiled.
#[cfg(all(feature = "native", feature = "locale-pt-br"))]
#[allow(dead_code)]
mod readme {
    use sagui::prelude::*;

    fn counter() -> impl View {
        let count = signal(0);
        col![
            text(move || format!("Count: {}", count.get())).heading(),
            row![
                button("Increment")
                    .primary()
                    .on_click(move || count.update(|n| *n += 1)),
                button("Reset").on_click(move || count.set(0)),
            ]
            .gap(8),
        ]
        .gap(12)
        .padding(20)
    }

    fn main() {
        App::new().title("Counter").size(360, 160).run(counter);
    }

    #[test]
    fn increments() {
        let mut ui = sagui::headless::TestApp::builder()
            .size(360, 160)
            .scale(1.25)
            .mount(counter);
        ui.button("Increment").click();
        ui.expect_text("Count: 1");
        ui.expect_no_overflow();
    }

    mod languages {
        use sagui::{localization::packs, prelude::*};

        fn main() {
            let locale = RwSignal::new(packs::english());
            App::new().localization_signal(locale).run(move || {
                vstack((
                    hstack((
                        button("English").on_click(move || locale.set(packs::english())),
                        button("Português")
                            .on_click(move || locale.set(packs::brazilian_portuguese())),
                    )),
                    date_picker(RwSignal::new(SimpleDate::new(2026, 12, 31))),
                ))
            });
        }
    }
}

/// crates/sagui/docs/navigation.md
mod routes {
    use sagui::prelude::*;

    #[derive(Clone, PartialEq)]
    enum Route {
        Overview,
        Servers,
        Server(String),
        Settings,
        NotFound(String),
    }

    impl RoutePath for Route {
        fn to_path(&self) -> String {
            match self {
                Route::Overview => "/".into(),
                Route::Servers => "/servers".into(),
                Route::Server(name) => PathParts::new(["servers", name]).to_string(),
                Route::Settings => "/settings".into(),
                Route::NotFound(path) => path.clone(),
            }
        }

        fn from_path(path: &str) -> Option<Self> {
            match PathParts::parse(path).segments()[..] {
                [] => Some(Route::Overview),
                ["servers"] => Some(Route::Servers),
                ["servers", name] => Some(Route::Server(name.into())),
                ["settings"] => Some(Route::Settings),
                _ => None,
            }
        }
    }

    fn console(router: Router<Route>) -> impl View {
        let items = vec![
            nav_route(Route::Overview, "Overview"),
            nav_route(Route::Servers, "Servers").covers(|route| matches!(route, Route::Server(_))),
        ];
        nav_routes(router, items, move |route| match route {
            Route::Overview => text("All is well").boxed(),
            Route::Servers => link("nats-01", router, Route::Server("nats-01".into())).boxed(),
            Route::Server(name) => text(name).boxed(),
            Route::Settings => text("Settings").boxed(),
            Route::NotFound(path) => text(format!("Nothing at {path}")).boxed(),
        })
        .footer_items(vec![nav_route(Route::Settings, "Settings")])
    }

    fn app() -> App {
        let router = router(Route::Overview);
        App::new().routes(router, |path| Route::NotFound(path.into()))
    }

    #[test]
    fn the_sidebar_shows_the_page_of_the_route() {
        let router = router(Route::Overview);
        let mut ui = sagui::headless::TestApp::builder()
            .size(1200, 600)
            .mount(move || console(router));
        router.go(Route::Server("nats-01".into()));
        ui.pump_frame();
        ui.by_text("nats-01").expect_visible();
        let _linked = app;
    }
}

/// crates/sagui/docs/custom-widgets.md
mod own_log {
    use sagui::core::accesskit::{Node, Role};
    use sagui::core::tree::SemanticChild;
    use sagui::localization::Localization;
    use sagui::widget_prelude::*;
    use std::ops::Range;

    /// Lines of a log, in a scroll view. Give it a height.
    fn log_view(lines: Vec<String>, picked: RwSignal<usize>, anchor: RwSignal<usize>) -> impl View {
        let scroll = scroll_handle();
        scroll_viewer(Log {
            lines,
            picked,
            anchor,
            scroll,
            row: 20.0,
            name: "Log",
        })
        .scroll_handle(scroll)
    }

    struct Log {
        lines: Vec<String>,
        /// The selection runs from `anchor` to `picked`.
        picked: RwSignal<usize>,
        anchor: RwSignal<usize>,
        scroll: ScrollHandle,
        row: f64,
        name: &'static str,
    }

    impl Log {
        fn selected(&self) -> Range<usize> {
            let (a, b) = (self.anchor.get(), self.picked.get());
            a.min(b)..a.max(b) + 1
        }

        /// Only these are painted and described.
        fn visible(&self) -> Range<usize> {
            let top = self.scroll.offset().y;
            let end = top + self.scroll.viewport().height;
            let first = (top / self.row) as usize;
            first..((end / self.row).ceil() as usize).min(self.lines.len())
        }

        fn line_rect(&self, bounds: Rect, line: usize) -> Rect {
            let y = bounds.y0 + line as f64 * self.row;
            Rect::new(bounds.x0, y, bounds.x1, y + self.row)
        }

        /// The line at `pos`, or the nearest one in sight.
        fn line_at(&self, bounds: Rect, pos: Point) -> usize {
            let top = bounds.y0 + self.scroll.offset().y;
            let bottom = top + self.scroll.viewport().height;
            let y = pos.y.clamp(top, bottom - 1.0) - bounds.y0;
            ((y / self.row) as usize).min(self.lines.len().saturating_sub(1))
        }

        fn reveal(&self, line: usize) {
            let (top, offset) = (line as f64 * self.row, self.scroll.offset().y);
            let lowest = top + self.row - self.scroll.viewport().height;
            let next = offset.min(top).max(lowest);
            if next != offset {
                self.scroll.set(Point::new(0.0, next));
            }
        }
    }

    impl View for Log {
        fn build(self, tree: &mut UiTree) -> NodeId {
            tree.insert_widget(self, Default::default())
        }
    }

    impl Widget for Log {
        fn initial_flags(&self) -> NodeFlags {
            NodeFlags::FOCUSABLE
        }

        fn localization_changed(&mut self, localization: &Localization) {
            let tag = &localization.formats().language_tag;
            self.name = match tag.split('-').next() {
                Some("pt") => "Registro",
                Some("de") => "Protokoll",
                _ => "Log",
            };
        }

        fn measure(
            &mut self,
            cx: &mut TreeLayoutCx<'_>,
            _: &[NodeId],
            limits: BoxConstraints,
        ) -> Size {
            let size = f64::from(cx.theme().typography.body.size);
            self.row = (cx.measure_text("Ag", size).height + 4.0).ceil();
            let height = self.lines.len() as f64 * self.row;
            limits.constrain(Size::new(limits.max.width, height))
        }

        fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
            let theme = cx.theme();
            let size = f64::from(theme.typography.body.size);
            let fill = if state.contains(NodeFlags::FOCUSED) {
                theme.colors.selection
            } else {
                theme.colors.selection_inactive
            };
            let selected = self.selected();
            for line in self.visible() {
                let rect = self.line_rect(bounds, line);
                if selected.contains(&line) {
                    cx.fill_rect(rect, fill);
                }
                let at = Point::new(rect.x0 + 8.0, rect.y0 + 2.0);
                cx.draw_text(self.lines[line].as_str(), at, size, theme.colors.text);
            }
            if state.contains(NodeFlags::FOCUS_VISIBLE) {
                let rect = self.line_rect(bounds, self.picked.get());
                cx.stroke_rect(rect, theme.colors.focus_ring, 2.0);
            }
        }

        fn event(
            &mut self,
            cx: &mut Cx<'_>,
            event: &Event,
            bounds: Rect,
            state: NodeFlags,
        ) -> Propagation {
            if state.contains(NodeFlags::DISABLED) || self.lines.is_empty() {
                return Propagation::Continue;
            }
            let held = state.contains(NodeFlags::PRESSED);
            match *event {
                Event::PointerDown { pos, .. } => {
                    let line = self.line_at(bounds, pos);
                    self.anchor.set(line);
                    self.picked.set(line);
                    cx.autoscroll_while_held();
                }
                Event::PointerMove { pos, .. } if held => {
                    self.picked.set(self.line_at(bounds, pos))
                }
                // Passed on, so that the scroll view moves near its edges.
                Event::DragScroll { pos, .. } if held => {
                    self.picked.set(self.line_at(bounds, pos));
                    return Propagation::Continue;
                }
                Event::KeyDown { key, modifiers } => {
                    let line = self.picked.get_untracked();
                    let next = match key {
                        Key::Up => line.saturating_sub(1),
                        Key::Down => (line + 1).min(self.lines.len() - 1),
                        _ => return Propagation::Continue,
                    };
                    self.picked.set(next);
                    if !modifiers.contains(Modifiers::SHIFT) {
                        self.anchor.set(next);
                    }
                    self.reveal(next);
                }
                _ => return Propagation::Continue,
            }
            Propagation::Stop
        }

        fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<Node> {
            let mut node = Node::new(Role::ListBox);
            node.set_label(self.name);
            Some(node)
        }

        fn semantic_children(&self, bounds: Rect) -> Vec<SemanticChild> {
            let selected = self.selected();
            self.visible()
                .map(|line| {
                    let mut node = Node::new(Role::ListBoxOption);
                    node.set_label(self.lines[line].as_str());
                    node.set_selected(selected.contains(&line));
                    node.set_position_in_set(line + 1);
                    node.set_size_of_set(self.lines.len());
                    let rect = self.line_rect(bounds, line);
                    SemanticChild::new(format!("line:{line}"), rect, node)
                })
                .collect()
        }
    }

    #[test]
    fn a_drag_and_the_keys_select_lines() {
        let (picked, anchor) = (signal(0), signal(0));
        let lines = (0..100_000).map(|i| format!("line {i}")).collect();
        let view = log_view(lines, picked, anchor).height(200);
        let mut ui = sagui::headless::TestApp::new(view);
        ui.pump_frame();
        let first = ui.by_role(Role::ListBoxOption).name("line 0").center();
        ui.press_at(first);
        ui.move_to(Point::new(first.x, first.y + 400.0));
        for _ in 0..20 {
            ui.advance_time(std::time::Duration::from_millis(50));
        }
        ui.release_at(Point::new(first.x, first.y + 400.0));
        assert_eq!(anchor.get(), 0);
        assert!(picked.get() > 20, "{}", picked.get());
        ui.press_key(Key::Down, Modifiers::SHIFT);
        assert_eq!(anchor.get(), 0);
        ui.pump_frame();
        ui.expect_text(&format!("line {}", picked.get()));
        ui.assert_accessible();
    }
}

/// crates/sagui/docs/async-work.md
#[allow(dead_code, unused_variables)]
mod loading {
    use sagui::prelude::*;
    use std::time::Duration;

    #[derive(Clone, PartialEq)]
    struct Server;

    #[derive(Clone, Copy)]
    struct Api;

    impl Api {
        async fn server(self, _: u32) -> Result<Server, String> {
            Ok(Server)
        }
        async fn streams(self) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
        async fn delete_stream(self, _: String) -> Result<(), String> {
            Ok(())
        }
    }

    fn server_details(_: Server) -> impl View {
        label("Server")
    }

    fn one(api: Api) -> impl View {
        let selected = signal(1);
        let server = load(move || {
            let id = selected.get(); // a change loads again
            async move { api.server(id).await }
        });
        server.view(|info: Server| server_details(info))
    }

    fn timed(api: Api) {
        let streams = load(move || async move { api.streams().await })
            .every(Duration::from_secs(5))
            .loading_view(|| skeleton_text(4))
            .error_view(|message, retry| {
                col![
                    text(move || message.clone()),
                    button("Try again").on_click(move || retry())
                ]
            });
    }

    fn actions(
        api: Api,
        name: RwSignal<String>,
        streams: Load<Vec<String>>,
        notes: Toasts,
    ) -> impl View {
        let delete = task(move |()| {
            let name = name.get();
            async move { api.delete_stream(name).await }
        })
        .on_success(move |()| streams.refresh())
        .on_error(move |message| {
            notes.danger(message);
        });

        button("Delete stream").danger().action(delete)
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    fn on_tokio<V: View + 'static>(app: fn() -> V) -> std::io::Result<()> {
        let runtime = tokio::runtime::Runtime::new()?;
        let handle = runtime.handle().clone();
        App::new()
            .spawner(move |future| {
                handle.spawn(future);
            })
            .run(app);
        Ok(())
    }

    fn streams(read_line: fn() -> Option<String>) {
        let lines = signal(Vec::new());
        let sender = ui_dispatcher()
            .unwrap()
            .batches(1_000, move |batch: Batch<String>| {
                lines.update(|lines| lines.extend(batch));
            });
        let dropped = sender.dropped_signal();
        std::thread::spawn(move || {
            while let Some(line) = read_line() {
                if sender.send(line).is_err() {
                    break; // the view is gone
                }
            }
        });
    }

    fn page<F>(request: impl Fn() -> F + 'static) -> impl View
    where
        F: std::future::Future<Output = Result<String, String>> + Send + 'static,
    {
        load(request).view(|name: String| label(name))
    }

    #[test]
    fn the_test_example_passes() {
        use sagui::headless::{Replies, TestApp};
        let replies = Replies::<String>::new();
        let server = replies.clone();
        let mut ui = TestApp::builder().mount(move || page(move || server.request()));
        ui.by_text("Loading…").expect_count(1);
        replies.fail("no route to host");
        ui.run_tasks();
        ui.by_text("no route to host").expect_count(1);
        ui.button("Retry").click();
        replies.answer("orders".into());
        ui.run_tasks();
        ui.by_text("orders").expect_count(1);
    }
}

/// crates/sagui/docs/navigation.md
#[cfg(feature = "native")]
#[allow(dead_code)]
mod route_pages {
    use sagui::prelude::*;

    mod pages {
        use sagui::prelude::*;

        fn overview<R: 'static>(_: Router<R>) -> impl View {
            label("Overview")
        }
        fn servers<R: 'static>(_: Router<R>) -> impl View {
            label("Servers")
        }
        fn server<R: 'static>(_: Router<R>, name: String) -> impl View {
            label(name)
        }

        fn view() -> impl View {
            #[derive(Clone, PartialEq)]
            enum Route {
                Overview,
                Servers,
                Server(String),
            }

            let router = router(Route::Overview);

            router.view(move |route| match route {
                Route::Overview => overview(router).boxed(),
                Route::Servers => servers(router).boxed(),
                Route::Server(name) => server(router, name).boxed(),
            })
        }
    }

    #[derive(Clone, PartialEq)]
    enum Route {
        NotFound(String),
    }

    impl RoutePath for Route {
        fn to_path(&self) -> String {
            "/".into()
        }

        fn from_path(_: &str) -> Option<Self> {
            None
        }
    }

    fn guarded(router: Router<Route>, dirty: RwSignal<bool>) {
        let asking = signal(None::<Leaving<Route>>);
        router.guard(move |leaving| {
            if !dirty.get() {
                return true;
            }
            asking.set(Some(leaving));
            false
        });
    }

    fn console(_: Router<Route>) -> impl View {
        label("Console")
    }

    fn linked(router: Router<Route>) {
        App::new()
            .routes(router, |path| Route::NotFound(path.into()))
            .run(move || console(router))
    }
}

/// crates/sagui/docs/navigation-and-feedback.md
#[cfg(feature = "icons")]
#[allow(dead_code)]
mod feedback {
    use sagui::icons;
    use sagui::prelude::*;

    fn orders() -> impl View {
        label("Orders")
    }
    fn meters() -> impl View {
        label("Meters")
    }
    fn queue() -> impl View {
        label("Queue")
    }
    fn settings() -> impl View {
        label("Settings")
    }
    fn mark() -> impl View {
        label("R")
    }
    fn logo_and_name() -> impl View {
        label("Meters")
    }
    fn status_mark() -> impl View {
        label("·")
    }
    fn status_line() -> impl View {
        label("Connected")
    }

    fn sections(page: RwSignal<usize>) -> impl View {
        let mut items = vec![nav_item("Orders", orders()).icon(icons::INBOX)];
        items.extend(nav_section(
            "Data",
            [
                nav_item("Meters", meters()),
                nav_item("Queue", queue())
                    .badge("12 late")
                    .badge_tone(BadgeTone::Warning),
            ],
        ));
        navigation_view(page, items)
            .header(|folded| either(move || folded.get(), mark(), logo_and_name()))
            .footer_items(vec![nav_item("Settings", settings())])
            .footer(|folded| either(move || folded.get(), status_mark(), status_line()))
    }

    #[derive(Clone, Copy)]
    struct Settings {
        width: RwSignal<f64>,
    }

    fn device_list(_: RwSignal<Option<u32>>) -> impl View {
        label("Devices")
    }
    fn device_page(_: RwSignal<Option<u32>>) -> impl View {
        label("Device")
    }

    fn list_and_details(settings: Settings) -> impl View {
        let device = signal(None::<u32>);
        master_detail(
            Binding::new(move || device.get().is_some(), move |_| device.set(None)),
            device_list(device),
            device_page(device),
        )
        .empty(empty_state("Choose a device"))
        .list_width(Binding::new(
            move || settings.width.get(),
            move |w| settings.width.set(w),
        ))
    }

    fn bars(closed: RwSignal<bool>, read: fn()) -> impl View {
        col![
            info_bar("The device has not reported since yesterday.")
                .title("Out of date")
                .warning()
                .action(button("Read now").on_click(read)),
            show(
                move || !closed.get(),
                info_bar("Saved")
                    .success()
                    .on_close(move || closed.set(true))
            ),
        ]
    }

    #[derive(Clone, Copy)]
    struct State;

    impl State {
        fn name(self) -> String {
            "Online".into()
        }
        fn tone(self) -> BadgeTone {
            BadgeTone::Success
        }
    }

    fn dots(link: RwSignal<State>, busy: RwSignal<bool>) -> impl View {
        col![
            status_dot("Online").success(),
            status_dot(move || link.get().name())
                .tone(move || link.get().tone())
                .pulse(busy),
        ]
    }
}

/// crates/sagui/docs/data-controls.md, live data
#[allow(dead_code)]
mod following {
    mod log {
        use sagui::prelude::*;

        fn log(lines: RwSignal<Vec<(u64, String)>>) -> impl View {
            let at = scroll_handle();
            col![
                list(lines, |line| line.0)
                    .label(|line| &line.1)
                    .follow_end(true)
                    .scroll_handle(at)
                    .flex(1),
                button(move || format!("{} new messages", at.unseen()))
                    .on_click(move || at.scroll_to_bottom())
                    .visible(move || at.unseen() > 0),
            ]
        }
    }

    mod trimmed {
        use sagui::prelude::*;

        fn add(lines: RwSignal<Vec<(u64, String)>>, more: Vec<(u64, String)>) {
            lines.update(|lines| {
                lines.extend(more);
                let extra = lines.len().saturating_sub(10_000);
                lines.drain(..extra);
            });
        }
    }
}

/// docs/async-work.md, a future of your own, and docs/system.md, the user's clock
mod by_hand {
    use sagui::prelude::*;

    async fn save(draft: String) -> Result<(), String> {
        (!draft.is_empty()).then_some(()).ok_or_else(String::new)
    }

    fn saver(draft: String, saved: Signal<bool>) -> impl View {
        use sagui::core::{reactive::on_cleanup, task};

        let dispatcher = ui_dispatcher().expect("a mounted view");
        let running = task::start(&dispatcher, save(draft), move |result| {
            saved.set(matches!(result, Some(Ok(()))));
        });
        on_cleanup(move || drop(running));
        text("Saving")
    }

    #[test]
    fn a_future_is_started_by_hand() {
        let saved = signal(false);
        let _ui = sagui::headless::TestApp::builder().mount(move || saver("text".into(), saved));
        assert!(saved.get());
    }

    #[test]
    fn a_time_is_shown_on_the_clock_of_the_user() {
        let _ui = sagui::headless::TestApp::builder()
            .utc_offset(-3 * 3600)
            .mount(|| text(""));
        let at = 1_798_385_400;
        let local = at + i64::from(sagui::utc_offset(at));
        let (hour, minute) = (local.rem_euclid(86_400) / 3600, local.rem_euclid(3600) / 60);
        assert_eq!((hour, minute), (12, 30));
    }
}

/// The Rust in these files is copied above, so that it compiles. A change to one
/// of the two without the other fails here. Spaces and line breaks do not count.
#[test]
fn the_snippets_are_the_ones_compiled() {
    let squeeze = |s: &str| {
        let s = s.split_whitespace().collect::<String>();
        // rustfmt adds a comma where it breaks a list.
        s.replace(",)", ")").replace(",]", "]").replace(",}", "}")
    };
    let here = squeeze(include_str!("guides.rs"));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // Of the longer guides, only the sections named.
    for (file, sections) in [
        ("../../README.md", &[][..]),
        ("docs/controls.md", &[]),
        ("docs/custom-widgets.md", &[]),
        ("docs/async-work.md", &[]),
        ("docs/navigation.md", &[]),
        (
            "docs/drag-and-drop.md",
            &["## Files from other applications"],
        ),
        (
            "docs/navigation-and-feedback.md",
            &[
                "### Sections, header and footer",
                "## A list and its details",
                "## Info bar",
                "## Status dot",
            ],
        ),
        ("docs/data-controls.md", &["## Live data"]),
    ] {
        // The README is outside the package.
        let Ok(text) = std::fs::read_to_string(root.join(file)) else {
            continue;
        };
        let text = text.replace('\r', "");
        let mut rest = if sections.is_empty() {
            text
        } else {
            let section = |heading: &&str| {
                let (_, after) = text
                    .split_once(&format!("\n{heading}\n"))
                    .unwrap_or_else(|| panic!("{file}: no {heading}"));
                after.split("\n## ").next().unwrap_or(after)
            };
            sections.iter().map(section).collect()
        };
        while let Some(start) = rest.find("```rust\n") {
            let code = rest.split_off(start + 8);
            let (code, after) = code.split_once("```").expect("a closed block");
            assert!(
                here.contains(&squeeze(code)),
                "{file}: not in tests/guides.rs:\n{code}"
            );
            rest = after.to_owned();
        }
    }
}

/// controls.md: a dock panel, shapes and a repeat button.
mod parts {
    use sagui::headless::TestApp;
    use sagui::prelude::*;

    fn window(bar: impl View, side: impl View, page: impl View) -> impl View {
        dock_panel((bar.dock_top(), side.dock_left(), page)).spacing(8.0)
    }

    fn marks() -> impl View {
        let violet = Color::from_hex(0x674ACD);
        col![
            shape_rect(80.0, 60.0).radius(10.0).fill(violet),
            shape_ellipse(60.0, 60.0).stroke(violet, StrokeStyle::solid(2.0)),
            shape_line(Point::new(0.0, 0.0), Point::new(80.0, 0.0))
                .stroke(violet, StrokeStyle::dashed(1.0, [4.0, 4.0])),
            hseparator(),
        ]
    }

    fn louder(volume: RwSignal<i32>) -> impl View {
        repeat_button("Louder").on_click(move || volume.update(|v| *v += 1))
    }

    #[test]
    fn a_window_of_parts() {
        let volume = signal(0);
        let mut ui = TestApp::builder()
            .size(400, 400)
            .mount(move || window(louder(volume), label("Side"), marks()));
        ui.button("Louder").click();
        assert_eq!(volume.get(), 1);
        ui.expect_no_overflow();
    }
}
