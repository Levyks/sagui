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

    fn products(names: Signal<Vec<String>>) -> impl View {
        let empty = move || names.with(Vec::is_empty);
        stack![
            list(names, |name| name.clone()).format_label(String::clone),
            show(empty, text("No products yet")),
        ]
    }

    #[test]
    fn the_message_shows_only_while_empty() {
        let names = signal(Vec::new());
        let mut ui = sagui::headless::TestApp::new(products(names));
        ui.expect_text("No products yet");
        names.set(vec!["Tea".into()]);
        ui.pump_frame();
        ui.by_text("No products yet").expect_count(0);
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

    static SQL_RULES: CLike = CLike {
        keywords: &["from", "select", "where"],
        line_comment: Some("--"),
        block_comment: Some(("/*", "*/")),
        quotes: &[Quote::new("'", "'").doubled()],
        ..CLike::EMPTY
    };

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
        pull_to_refresh(scroll_viewer(row), busy, move || busy.set(true))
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
