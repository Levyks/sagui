//! One function per page. Each shows its controls in the states worth seeing.

use sagui::core::render::PaintCx;
use sagui::icons;
use sagui::prelude::*;
use sagui::widgets::popup_menu;
use std::time::Duration;

pub fn navigation(page: RwSignal<usize>, toasts: Toasts, search: RwSignal<bool>) -> impl View {
    navigation_view(
        page,
        vec![
            nav_item("Actions", actions(toasts, search)).icon(icons::PLAY),
            nav_item("Inputs", inputs(toasts)).icon(icons::TYPE),
            nav_item("Choices", choices()).icon(icons::SQUARE_CHECK),
            nav_item("Dates", dates()).icon(icons::CALENDAR),
            nav_item("Data", data()).icon(icons::TABLE),
            nav_item("Feedback", feedback(toasts))
                .icon(icons::BELL)
                .badge("3"),
            nav_item("Layout", layout()).icon(icons::LAYOUT_GRID),
            nav_item("Drawing", drawing()).icon(icons::PEN_LINE),
            nav_item("Overlays", overlays(toasts, search)).icon(icons::PANEL_TOP),
        ],
    )
    .pane_width(180.0)
}

// ----- the frame of a page ----------------------------------------------------

fn page(title: &'static str, about: &'static str, body: impl View + 'static) -> impl View {
    scroll_viewer(
        col![
            col![text(title).title(), text(about).description()].gap(2),
            body
        ]
        .gap(16)
        .padding(4)
        .stretch(),
    )
}

/// A labelled group of controls.
fn section(title: &'static str, body: impl View + 'static) -> impl View {
    col![text(title).field_label(), body].gap(8).stretch()
}

/// Sections side by side, sharing the width equally.
fn columns(left: impl View + 'static, right: impl View + 'static) -> impl View {
    row![col![left].stretch().flex(1), col![right].stretch().flex(1),]
        .gap(24)
        .align(Alignment::Start)
}

/// Controls in a line, wrapping when the column is narrow.
macro_rules! line {
    ($($child:expr),* $(,)?) => {
        wrap_panel(($($child),*,)).spacing(8.0)
    };
}

// ----- actions ----------------------------------------------------------------

/// The button kinds in one row, so their states can be compared.
fn kinds(enabled: bool) -> impl View {
    line![
        button("Save").primary().enabled(enabled),
        button("Export").enabled(enabled),
        button("Clear").quiet().enabled(enabled),
        button("Remove").danger().enabled(enabled),
        button("Learn more").link().enabled(enabled),
    ]
}

fn run_items(toasts: Toasts) -> Vec<MenuItem> {
    vec![
        MenuItem::action("Run with logging", move |_| {
            toasts.show("Running with logging");
        })
        .icon(icons::TERMINAL),
        MenuItem::action("Run release", move |_| {
            toasts.show("Running release");
        })
        .icon(icons::ZAP),
    ]
}

fn export_items(toasts: Toasts) -> Vec<MenuItem> {
    ["PDF", "Spreadsheet"]
        .map(|kind| {
            MenuItem::action(kind, move |_| {
                toasts.show(format!("Exported as {kind}"));
            })
        })
        .into()
}

fn actions(toasts: Toasts, search: RwSignal<bool>) -> impl View {
    let bold = signal(true);
    let italic = signal(false);
    let count = signal(0);
    let refresh = action("Refresh")
        .icon(icons::REFRESH_CW)
        .shortcut(KeyChord::ctrl(Key::Char('r')))
        .run(move || {
            toasts.show("Refreshed");
        });

    let buttons = col![
        section("Kinds", kinds(true)),
        section("Disabled", kinds(false)),
        section(
            "Busy",
            line![
                button("Saving").icon(icons::SAVE).primary().busy(true),
                button("Loading").icon(icons::REFRESH_CW).busy(true),
            ]
        ),
        section(
            "Icons and shortcuts",
            wrap_panel((
                button("New").icon(icons::PLUS),
                button("Next").trailing_icon(icons::ARROW_RIGHT),
                button("Save").primary().shortcut_hint("Ctrl S"),
                icon_button(icons::SETTINGS, "Settings"),
                icon_button(icons::TRASH_2, "Delete").quiet(),
                icon_button(icons::LOCK, "Locked").enabled(false),
            ))
            .spacing(8.0)
        ),
    ]
    .gap(16)
    .stretch();

    let groups = col![
        section(
            "Toggle buttons and groups",
            line![
                toggle_button("Bold", bold),
                toggle_button("Italic", italic),
                button_group((button("Cut"), button("Copy"), button("Paste"))),
            ]
        ),
        section(
            "Split and drop-down buttons",
            line![
                split_button(
                    "Run",
                    move |_| {
                        toasts.show("Running");
                    },
                    run_items(toasts)
                ),
                drop_down_button("Export", export_items(toasts)),
            ]
        ),
        section(
            "Repeats while held",
            row![
                repeat_button("Add one")
                    .delay(Duration::from_millis(250))
                    .on_click(move || count.update(|n| *n += 1)),
                text(move || format!("{} added", count.get())).muted(),
            ]
            .gap(8)
            .align(Alignment::Center)
        ),
        section(
            "Commands",
            wrap_panel((
                button(refresh).shortcut_hint("Ctrl R"),
                button("Command palette")
                    .shortcut_hint("Ctrl K")
                    .on_click(move || search.set(true)),
                localized_button(sagui::localization::Message::Paste),
            ))
            .spacing(8.0)
        ),
    ]
    .gap(16)
    .stretch();

    let bar = section(
        "Tool bar",
        tool_bar_host((tool_bar((
            icon_button(icons::FILE_PLUS, "New file").quiet(),
            icon_button(icons::FOLDER_OPEN, "Open").quiet(),
            icon_button(icons::SAVE, "Save").quiet(),
            vseparator(),
            toggle_button("Wrap lines", signal(true)),
            button("Share").icon(icons::SHARE_2).quiet(),
        )),)),
    );

    page(
        "Actions",
        "Buttons of every kind, and the commands behind them.",
        col![columns(buttons, groups), bar].gap(16).stretch(),
    )
}

// ----- inputs -----------------------------------------------------------------

fn inputs(toasts: Toasts) -> impl View {
    let device = signal("Zeus NG".to_owned());
    let port = signal("99999".to_owned());
    let city = signal(String::new());
    let price = signal(1250.0);

    let text_fields = col![
        text_input(device)
            .label("Device")
            .hint("Shown in the licence"),
        text_input(port).label("Port").validation_error(move || {
            let good = port.with(|p| matches!(p.parse(), Ok(1..=65535)));
            (!good).then(|| sagui::core::reactive::ValidationError::from("Use 1 to 65535"))
        }),
        text_input(signal(String::new()))
            .label("Search")
            .icon(icons::SEARCH)
            .placeholder("Search devices")
            .clearable(true),
        text_input(city)
            .label("City")
            .placeholder("Type to see suggestions")
            .suggestions(signal(vec!["Curitiba", "Fortaleza", "Recife"])),
        text_input(signal("example".to_owned()))
            .label("Site")
            .prefix("https://")
            .suffix(".com"),
        text_input(signal(String::new()))
            .label("Date of birth")
            .mask("00/00/0000")
            .placeholder("dd/mm/yyyy"),
        row![
            text_input(signal("ZN-2041".to_owned()))
                .label("Read only")
                .read_only(true)
                .flex(1),
            text_input(signal("Unavailable".to_owned()))
                .label("Disabled")
                .enabled(false)
                .flex(1),
        ]
        .gap(12),
        // The button stands beside the boxes, whatever is above and below them.
        row![
            text_input(signal(String::new()))
                .label("Product")
                .hint("As in the catalog")
                .flex(1),
            number_input(signal(1)).label("Quantity").width(110),
            button("Add").on_click(move || {
                toasts.success("Line added");
            }),
        ]
        .gap(12)
        .align_controls(),
    ]
    .gap(12)
    .stretch();

    let name = signal(String::new());
    let agree = signal(false);
    let other = col![
        row![
            number_input(signal(3))
                .label("Licences")
                .range(1, 50)
                .flex(1),
            number_input(price)
                .label("Price")
                .prefix("$")
                .decimals(2)
                .range(0.0, 10_000.0)
                .flex(1),
        ]
        .gap(12),
        password_box(signal("s3cr3t".to_owned())).label("Password"),
        text_input(signal("Ada".to_owned()))
            .label("Short name")
            .max_length(12)
            .show_count(),
        multi_line_text_box(signal(
            "Grows from two to four lines.\nPress Enter for one more.".to_owned()
        ))
        .label("Notes")
        .rows(2, 4),
        section(
            "Form",
            card(
                form![
                    field(
                        "Name",
                        text_input(name).placeholder("Ada Lovelace").required()
                    ),
                    form_field(agree, checkbox("I agree to the terms", agree))
                        .required_when(|agree| !agree),
                    row![spacer(), reset_button("Clear"), submit_button("Send")].gap(8),
                ]
                .gap(12)
                .on_submit(move || {
                    toasts.success("Form sent");
                }),
            )
        ),
    ]
    .gap(12)
    .stretch();

    page(
        "Inputs",
        "Text, numbers and forms, with their labels, hints and errors.",
        columns(text_fields, other),
    )
}

// ----- choices ----------------------------------------------------------------

fn choices() -> impl View {
    let read = signal(true);
    let write = signal(false);
    let some = signal(false);
    let mixed = signal(true);
    let pick = signal(2);
    let alerts = signal(true);
    let sync = signal(false);
    let period = signal("Week");
    let volume = signal(65.0);
    let span = signal((20.0, 70.0));

    let toggles = col![
        section(
            "Check boxes",
            row![
                checkbox("Read", read),
                checkbox("Some", some).indeterminate(mixed),
                checkbox("Write", write),
                checkbox("Locked", signal(true)).enabled(false),
            ]
            .gap(16)
        ),
        section(
            "Radio buttons",
            col![
                radio_group([1, 2, 3], pick)
                    .label(|n| ["", "Daily", "Weekly", "Monthly"][*n as usize])
                    .accessible_label("Report"),
                radio_button("Never", 4, pick),
            ]
            // The single one follows the group at the same pitch.
            .gap(0)
        ),
        section(
            "Switches",
            row![
                toggle_switch("Alerts", alerts),
                toggle_switch("Sync", sync),
                toggle_switch("Locked", signal(true)).enabled(false),
            ]
            .gap(16)
        ),
        section(
            "Segmented",
            line![
                segmented(["Day", "Week", "Month"], period)
                    .label(|p| p)
                    .accessible_label("Period")
            ]
        ),
        section(
            "Slider",
            row![
                slider(volume, 0.0, 100.0)
                    .accessible_label("Volume")
                    .width(280.0),
                text(move || format!("{:.0}%", volume.get())).muted(),
            ]
            .gap(8)
            .align(Alignment::Center)
        ),
        section(
            "Range slider",
            row![
                range_slider(span, 0.0, 100.0)
                    .accessible_label("Range")
                    .width(280.0),
                text(move || {
                    let (low, high) = span.get();
                    format!("{low:.0} to {high:.0}")
                })
                .muted(),
            ]
            .gap(8)
            .align(Alignment::Center)
        ),
    ]
    .gap(16)
    .stretch();

    let tags = signal(vec!["design", "docs", "infra", "research"]);
    let selects = col![
        select(signal(vec!["Engineer", "Designer", "Manager"]), |s| *s)
            .label(|s| s)
            .field_label("One")
            .placeholder("Choose a role")
            .selected(signal(Some("Engineer"))),
        select(tags, |s| *s)
            .label(|s| s)
            .field_label("Several, as chips")
            .search()
            .select_all()
            .selected_many(signal(vec!["design", "docs"])),
        select(
            signal(vec![("Americas", "Brazil"), ("Europe", "Portugal")]),
            |c| c.1
        )
        .label(|c| c.1)
        .group_by(|c| c.0)
        .field_label("Grouped and searchable")
        .placeholder("Choose a country")
        .search()
        .clearable()
        .selected(signal(None)),
        select(signal(vec!["Engineer"]), |s| *s)
            .label(|s| s)
            .field_label("Disabled")
            .selected(signal(Some("Engineer")))
            .enabled(false),
        section(
            "Colour",
            line![
                color_picker(signal(Color::rgb(103, 74, 205)))
                    .accessible_label("Colour")
                    .width(160.0)
            ]
        ),
    ]
    .gap(12)
    .stretch();

    page(
        "Choices",
        "Picking one, several or a value on a scale.",
        columns(toggles, selects),
    )
}

// ----- dates ------------------------------------------------------------------

fn dates() -> impl View {
    let day = signal(SimpleDate::new(2026, 12, 14));
    let due = signal(Some(SimpleDate::new(2026, 12, 18)));
    let week = (SimpleDate::new(2026, 12, 7), SimpleDate::new(2026, 12, 13));
    let stay = signal(Some(week));
    let time = signal(Some(SimpleTime {
        hour: 9,
        minute: 30,
        second: 0,
    }));

    let calendars = row![
        col![text("Calendar").field_label(), calendar(day)].gap(8),
        col![
            text("Choosing a month").field_label(),
            calendar(day).mode(CalendarMode::Year)
        ]
        .gap(8),
    ]
    .gap(24)
    .align(Alignment::Start);

    let fields = col![
        date_picker(due).label("Due date").clearable(),
        date_picker(signal(None::<SimpleDate>))
            .label("Weekdays of December")
            .placeholder("Choose a day")
            .min(SimpleDate::new(2026, 12, 1))
            .max(SimpleDate::new(2026, 12, 31)),
        date_range_picker(stay)
            .label("Range, with presets")
            .presets([("That week", week)]),
        time_input(time).label("Time"),
        date_picker(signal(SimpleDate::new(2026, 12, 1)))
            .label("Disabled")
            .enabled(false),
    ]
    .gap(12)
    .stretch()
    .flex(1);

    page(
        "Dates",
        "Calendars, single dates, ranges and times.",
        row![calendars, fields].gap(24).align(Alignment::Start),
    )
}

// ----- data -------------------------------------------------------------------

struct Package {
    name: &'static str,
    kind: &'static str,
    files: u32,
}

#[derive(Clone)]
struct Folder {
    name: &'static str,
    children: Vec<Folder>,
}

fn folder(name: &'static str, children: Vec<Folder>) -> Folder {
    Folder { name, children }
}

fn data() -> impl View {
    let packages = signal(
        [
            ("sagui-core", "Core", 14),
            ("sagui-widgets", "Widgets", 22),
            ("sagui-headless", "Testing", 27),
            ("sagui-winit", "Host", 2),
            ("sagui-sw", "Backend", 1),
        ]
        .map(|(name, kind, files)| Package { name, kind, files })
        .into_iter()
        .collect::<Vec<_>>(),
    );
    let table = table(packages, |p| p.name)
        .columns([
            Column::check(),
            Column::text("Crate", |p: &Package| p.name).flex(1),
            Column::view("Kind", |row: Row<Package>| badge(row.with(|p| p.kind))).width(88),
            Column::number("Files", |p: &Package| p.files)
                .width(64)
                .footer(|rows| rows.map(|p| p.files).sum::<u32>().to_string()),
        ])
        .selected_many(signal(vec!["sagui-widgets"]))
        .height(232.0);

    let folders = signal(vec![
        folder(
            "crates",
            vec![
                folder("sagui-core", vec![folder("src", vec![])]),
                folder("sagui-widgets", vec![]),
            ],
        ),
        folder("docs", vec![folder("theming.md", vec![])]),
    ]);
    let tree = tree(folders, |f: &Folder| f.name)
        .children(|f| &f.children)
        .label(|f| f.name)
        .icon(|f| {
            Some(if f.name.ends_with(".md") {
                icons::FILE_TEXT
            } else {
                icons::FOLDER
            })
        })
        .lines(true)
        .checkboxes()
        .expanded(signal(["crates", "sagui-core", "docs"].into()))
        .selected(signal(Some("sagui-widgets")))
        .trailing(|row| {
            if row.branch {
                count_pill(row.leaf_count).boxed()
            } else {
                ().boxed()
            }
        })
        .height(232.0);

    let tasks = signal(vec![
        ("Today", "Write the report"),
        ("Today", "Call the supplier"),
        ("Later", "Fix the door"),
        ("Later", "Order paper"),
    ]);
    let list = list(tasks, |t| t.1)
        .label(|t| t.1)
        .group_by(|t| t.0)
        .collapsible_groups()
        .selected(signal(Some("Call the supplier")))
        .on_reorder(move |moved| {
            tasks.update(|rows| {
                moved.apply(rows, |t| t.1);
            })
        })
        .reorder_in_any_view(true)
        .height(232.0);

    let virtual_views = col![
        card(
            virtual_list(10_000usize, |i| text(format!("Line {i}")))
                .height(96.0)
                .accessible_label("Virtual list")
        )
        .padding(Insets::uniform(8.0)),
        card(
            virtual_grid(10_000usize, 72.0, 56.0, |i| card(
                text(format!("{i}")).caption()
            )
            .padding(Insets::uniform(8.0))
            .margin(2.0))
            .height(112.0)
            .accessible_label("Virtual grid")
        )
        .padding(Insets::uniform(8.0)),
    ]
    .gap(8)
    .stretch();

    page(
        "Data",
        "Table, tree and list share keys, selection and keyboard rules.",
        col![
            columns(
                section("Table", table),
                section("Tree with lines and counts", tree)
            ),
            columns(
                section("Grouped list, drag to reorder", list),
                section("Virtual list and grid, 10,000 items", virtual_views)
            ),
        ]
        .gap(16)
        .stretch(),
    )
}

// ----- feedback ---------------------------------------------------------------

fn feedback(toasts: Toasts) -> impl View {
    let badges = col![
        section(
            "Badges",
            line![
                badge("Draft"),
                badge("New").accent(),
                badge("Active").success(),
                badge("Expiring").warning(),
                badge("Revoked").danger(),
            ]
        ),
        section(
            "With an icon, and counts",
            line![
                badge("Verified").success().icon(icons::CHECK),
                badge("Offline").danger().icon(icons::WIFI_OFF),
                count_pill(7usize),
                count_pill(128usize).accent(),
            ]
        ),
        section("Progress", progress_bar(65.0).width(320.0)),
        section(
            "Of unknown length",
            row![
                progress_bar(0.0).indeterminate(true).width(280.0),
                progress_ring().size(24.0)
            ]
            .gap(8)
            .align(Alignment::Center)
        ),
        section(
            "Toasts",
            line![
                button("Info").on_click(move || {
                    toasts.show("Copied to the clipboard");
                }),
                button("Success").on_click(move || {
                    toasts.success("Saved");
                }),
                button("Warning").on_click(move || {
                    toasts.warning("The licence expires soon");
                }),
                button("With action").on_click(move || {
                    toasts.danger("Item deleted").action("Undo", move || {
                        toasts.success("Restored");
                    });
                }),
            ]
        ),
        section(
            "Prompt icons",
            line![
                prompt_icon(PromptIconKind::Info),
                prompt_icon(PromptIconKind::Success),
                prompt_icon(PromptIconKind::Warning),
                prompt_icon(PromptIconKind::Error),
                prompt_icon(PromptIconKind::Question),
            ]
        ),
    ]
    .gap(16)
    .stretch();

    let states = col![
        section(
            "Skeleton, while loading",
            card(
                col![skeleton().height(32.0), skeleton_text(3)]
                    .gap(12)
                    .stretch()
            )
        ),
        section(
            "Empty state",
            card(
                empty_state("No devices yet")
                    .icon(icons::INBOX)
                    .description("Devices show up here once they connect.")
                    .action(button("Add device").primary()),
            )
        ),
        section(
            "Busy indicator",
            busy_indicator(
                true,
                card(
                    col![
                        text("The content underneath waits."),
                        text("It takes no input until the work is done.").muted(),
                        row![button("Apply").primary(), button("Cancel")].gap(8)
                    ]
                    .gap(12)
                )
            )
            .message("Working")
        ),
    ]
    .gap(16)
    .stretch();

    page(
        "Feedback",
        "What happened, what is happening and what is missing.",
        columns(badges, states),
    )
}

// ----- layout -----------------------------------------------------------------

/// A block that shows where a panel puts its children.
fn block(name: &'static str) -> impl View + use<> {
    card(text(name).caption()).padding(Insets::uniform(8.0))
}

fn layout() -> impl View {
    let tab = signal(0usize);
    let files = signal(vec!["main.rs", "lib.rs", "theme.rs"]);
    let file = signal(Some("lib.rs"));
    let open = signal(true);
    let across = signal(0.4);
    let down = signal(0.5);

    let navigating = col![
        section(
            "Tabs with icons and badges",
            tab_control(
                tab,
                vec![
                    tab_item("Home", block("Home page")).icon(icons::INBOX),
                    tab_item("Alerts", block("Alerts page")).badge("4"),
                    tab_item("Disabled", block("Never shown")).enabled(false),
                ],
            )
            .height(88.0)
        ),
        section(
            "Closable tabs, drag to reorder",
            keyed_tabs(files, file, |f| *f, |f| f.to_string(), block)
                .closable(true)
                .on_reorder(move |moved| files.update(|f| {
                    moved.apply(f, |f| *f);
                }))
                .height(88.0)
        ),
        section(
            "Breadcrumbs",
            breadcrumbs(vec![
                crumb("Home"),
                crumb("Sites"),
                crumb("Curitiba"),
                crumb("Meters"),
            ])
        ),
        section(
            "Expander",
            expander(
                "Advanced settings",
                open,
                text("Shown only when asked for.").muted()
            )
        ),
        section(
            "Splitters",
            card(
                hsplitter(
                    across,
                    block("Left"),
                    vsplitter(down, block("Top"), block("Bottom"))
                )
                .height(88.0)
            )
        ),
    ]
    .gap(16)
    .stretch();

    let panels = col![
        section(
            "Group box",
            group_box("Connection", text("A title on a border.").muted())
        ),
        section(
            "Grid",
            grid![
                block("Fixed 80"),
                block("1 part").grid_cell(0, 1),
                block("2 parts").grid_cell(0, 2),
                block("Spans all three").grid_cell(1, 0).col_span(3),
            ]
            .columns([
                GridLength::Px(80.0),
                GridLength::Star(1.0),
                GridLength::Star(2.0)
            ])
            .rows([GridLength::Auto, GridLength::Auto])
            .gap(4.0)
        ),
        section(
            "Uniform grid",
            uniform_grid((block("One"), block("Two"), block("Three")))
                .columns(3)
                .spacing(4.0)
        ),
        section(
            "Wrap panel",
            wrap_panel((
                block("Alpha"),
                block("Beta"),
                block("Gamma"),
                block("Delta"),
                block("Epsilon"),
                block("Zeta"),
                block("Eta"),
                block("Theta"),
            ))
            .spacing(4.0)
        ),
    ]
    .gap(16)
    .stretch();

    let more = col![
        section(
            "Dock panel",
            dock_panel((
                block("Top").dock_top(),
                block("Left").dock_left(),
                block("The rest"),
            ))
            .height(88.0)
        ),
        section(
            "Layers, with a spacer in a row",
            stack![
                shape_rect(240.0, 40.0)
                    .radius(8.0)
                    .fill(Color::from_hex(0x674ACD).with_alpha(48)),
                row![text("Start"), spacer(), text("End")].padding(10),
            ]
        ),
        section(
            "Responsive",
            responsive(|size| {
                text(move || format!("{:.0} DIP wide", size.get().width)).muted()
            })
            .height(20.0)
        ),
        section(
            "Breakpoints",
            breakpoints(|| text("Narrow").muted())
                .at(320.0, || text("At least 320 DIP").muted())
                .height(20.0)
        ),
    ]
    .gap(16)
    .stretch();

    page(
        "Layout",
        "Moving between pages and arranging what is on them.",
        row![navigating.flex(1), panels.flex(1), more.flex(1),]
            .gap(20)
            .align(Alignment::Start),
    )
}

// ----- drawing and text -------------------------------------------------------

/// A small gradient made in memory.
fn sample_image() -> ImageData {
    let pixels: Vec<u8> = (0..32u32 * 32)
        .flat_map(|i| {
            let (x, y) = (i % 32, i / 32);
            [(x * 8) as u8, (y * 8) as u8, 200, 255]
        })
        .collect();
    ImageData::from_rgba(32, 32, pixels)
}

fn drawing() -> impl View {
    let inspect = signal(false);
    let roles = col![
        section(
            "Text roles",
            col![
                text("Title").title(),
                text("Heading").heading(),
                text("Field label").field_label(),
                text("Body text, the default."),
                text("Description, under a title.").description(),
                text("Caption").caption(),
                text("Muted").muted(),
                text("Danger").danger(),
                access_text("_Access key, shown with Alt"),
            ]
            .gap(4)
        ),
        section(
            "Selectable text",
            text_block("Drag across this text to copy it.").selectable(true)
        ),
        section(
            "Markup",
            markup_text_block(vec![
                Run::new("Runs can be "),
                Run::new("bold").bold(),
                Run::new(", "),
                Run::new("underlined").underline(),
                Run::new(" or "),
                Run::new("monospace").monospace(),
                Run::new("."),
            ])
        ),
        section(
            "Code",
            code_box("let count = signal(0);\ncount.update(|n| *n += 1);")
                .language(syntax::RUST)
                .accessible_label("Example")
                .size(360.0, 72.0)
        ),
        section(
            "Icons and glyphs",
            line![
                icon(icons::STAR),
                icon(icons::HEART).danger(),
                icon(icons::SHIELD).accent(),
                icon(icons::CLOCK).muted(),
                glyph(GlyphKind::ChevronDown),
                glyph(GlyphKind::Check),
                glyph(GlyphKind::Folder),
                glyph(GlyphKind::File),
            ]
        ),
    ]
    .gap(16)
    .stretch();

    let accent = |cx: &PaintCx<'_>| cx.theme().colors.accent;
    let gradient = Brush::linear(
        Point::new(0.0, 0.0),
        Point::new(160.0, 0.0),
        vec![
            GradientStop::new(0.0, Color::from_hex(0x674ACD)),
            GradientStop::new(1.0, Color::from_hex(0x3B82F6)),
        ],
    );
    let drawn = col![
        section(
            "Shapes",
            line![
                shape_rect(160.0, 40.0).radius(8.0).fill(gradient),
                shape_ellipse(40.0, 40.0).fill(Color::from_hex(0x3B82F6)),
                shape_line(Point::new(0.0, 40.0), Point::new(80.0, 0.0))
                    .stroke(Color::from_hex(0x674ACD), StrokeStyle::default()),
                path_shape(PathGeometry::new().move_to(Point::new(0.0, 40.0)).cubic_to(
                    Point::new(10.0, -10.0),
                    Point::new(30.0, 50.0),
                    Point::new(40.0, 0.0),
                ))
                .stroke(Color::from_hex(0x674ACD), StrokeStyle::default()),
            ]
        ),
        section(
            "Custom paint",
            line![custom_paint(320.0, 56.0, move |cx, area| {
                let colour = accent(cx);
                let middle = area.center().y;
                cx.draw_line(
                    Point::new(area.x0, middle),
                    Point::new(area.x1, middle),
                    colour,
                    2.0,
                );
                cx.fill_circle(Point::new(area.x0 + 64.0, middle), 16.0, colour);
                cx.stroke_circle(Point::new(area.x0 + 160.0, middle), 24.0, colour, 2.0);
            })]
        ),
        section(
            "Canvas, placed by hand, under the developer overlay",
            col![
                toggle_switch("Show the frame rate and widget count", inspect),
                dev_tools_overlay(
                    inspect,
                    card(
                        canvas(vec![
                            badge("at 0, 0").canvas_pos(0.0, 0.0),
                            badge("at 96, 24").accent().canvas_pos(96.0, 24.0),
                            badge("bottom right").canvas_right(0.0).bottom(0.0),
                        ])
                        .size(320.0, 64.0)
                    )
                ),
            ]
            .gap(8)
            .stretch()
        ),
        section(
            "Image and viewbox",
            line![
                image_view(sample_image()).size(64.0, 64.0).bordered(),
                viewbox(badge("Scaled to fit").accent()).size(160.0, 64.0),
            ]
        ),
        section(
            "Shadow and adorner",
            line![
                shadow_decorator(block("Raised")),
                adorner_layer(block("Outlined"), move |cx, area| {
                    let colour = accent(cx);
                    cx.fill_circle(Point::new(area.x1, area.y0), 4.0, colour);
                }),
            ]
        ),
    ]
    .gap(16)
    .stretch();

    page(
        "Drawing",
        "Text, icons, shapes and your own painting.",
        columns(roles, drawn),
    )
}

// ----- overlays ---------------------------------------------------------------

fn overlays(toasts: Toasts, search: RwSignal<bool>) -> impl View {
    let dropped = signal(String::from("Drop files here"));
    let asking = signal(false);
    let popped = signal(false);
    let browsing = signal(false);
    let menu = move || {
        vec![
            MenuItem::action("Rename", move |_| {
                toasts.show("Rename");
            })
            .icon(icons::PENCIL),
            MenuItem::action("Duplicate", |_| {}).icon(icons::COPY),
            MenuItem::checkable("Pinned", signal(true)),
            MenuItem::submenu("Move to", vec![MenuItem::action("Archive", |_| {})]),
            MenuItem::separator(),
            MenuItem::action("Remove", |_| {}).icon(icons::TRASH_2),
            MenuItem::disabled("Restore"),
        ]
    };

    let openers = col![
        section(
            "Dialog and popup",
            col![
                wrap_panel((
                    button("Open dialog").on_click(move || asking.set(true)),
                    popup(
                        popped,
                        button("Open popup").on_click(move || popped.set(true)),
                        || card(
                            col![
                                text("Anchored to its button.").muted(),
                                button("A control inside")
                            ]
                            .gap(8)
                        )
                        .padding(Insets::uniform(12.0)),
                    ),
                    button("File dialog").on_click(move || browsing.set(true)),
                    button("Command palette").on_click(move || search.set(true)),
                    button("New window").on_click_with(|cx| {
                        cx.open_window(
                            "Second window",
                            Size::new(320.0, 160.0),
                            col![
                                text("Opened with Cx::open_window."),
                                button("Close").on_click_with(|cx| cx.close_window()),
                            ]
                            .gap(12)
                            .padding(20),
                        );
                    }),
                ))
                .spacing(8.0),
                dialog(browsing, move || {
                    file_dialog_view(
                        "Open a file",
                        signal("C:/projects".to_owned()),
                        signal(vec!["licence.txt".to_owned(), "meters.csv".to_owned()]),
                        signal(Some(0)),
                        move |_, _| browsing.set(false),
                        move |_| browsing.set(false),
                    )
                })
                .width(560.0),
                dialog(asking, move || {
                    col![
                        text("The meter and its history will be removed.").wrap(),
                        dialog_buttons((
                            button("Cancel").on_click(move || asking.set(false)),
                            button("Remove")
                                .danger()
                                .on_click(move || asking.set(false)),
                        )),
                    ]
                    .gap(16)
                })
                .title("Remove meter?"),
            ]
        ),
        section(
            "Tooltips",
            line![
                tooltip(button("Plain"), "Says what the button does"),
                tooltip_view(button("Rich"), || {
                    col![
                        text("Any view").field_label(),
                        text("Even several lines.").caption()
                    ]
                    .gap(4)
                }),
            ]
        ),
        section(
            "Context menu",
            context_menu(
                card(text("Right-click here, or focus it and press Shift+F10."))
                    .padding(Insets::uniform(12.0)),
                menu(),
            )
        ),
    ]
    .gap(16)
    .stretch();

    let boxes = col![
        section(
            "Message box",
            message_box_view(
                "Unsaved changes",
                "Save them before closing?",
                PromptIconKind::Question,
                Some(("Do not ask again", signal(false))),
                vec![
                    MessageButton::new("Discard", MessageButtonRole::Destructive, |_| {}),
                    MessageButton::new("Save", MessageButtonRole::Accept, |_| {}),
                ],
            )
        ),
        section(
            "Menu",
            line![popup_menu(menu()).accessible_label("Row menu")]
        ),
        section(
            "Drop files",
            drop_zone(
                card(text(move || dropped.get()).muted().wrap()).padding(Insets::uniform(16.0))
            )
            .on_files(move |files, _| {
                let names: Vec<_> = files
                    .iter()
                    .filter_map(|path| path.file_name())
                    .map(|name| name.to_string_lossy())
                    .collect();
                dropped.set(format!("Dropped {}", names.join(", ")));
            })
        ),
    ]
    .gap(16)
    .stretch();

    page(
        "Overlays",
        "What opens above the page.",
        columns(openers, boxes),
    )
}
