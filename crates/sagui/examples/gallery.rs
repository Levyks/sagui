#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sagui::prelude::*;
#[cfg(feature = "sw")]
mod support;

struct Entry {
    id: &'static str,
    name: &'static str,
    children: Vec<Entry>,
}

fn entry(id: &'static str, name: &'static str, children: Vec<Entry>) -> Entry {
    Entry { id, name, children }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Density {
    Compact,
    Comfortable,
    Spacious,
}

fn build_gallery(theme_sig: RwSignal<Theme>, initial_tab: usize) -> impl View {
    let active_tab = RwSignal::new(initial_tab);
    let clicks = RwSignal::new(0);
    let name = RwSignal::new("sagui".to_owned());
    let notes = RwSignal::new("Multi-line editor!\nTry Enter, Up/Down, Ctrl+A/C/V.".to_owned());
    let agree = RwSignal::new(true);
    let notifications = RwSignal::new(true);
    let density = RwSignal::new(Density::Comfortable);
    let volume = RwSignal::new(65.0);
    let backend = RwSignal::new(Some("Software (tiny-skia)".to_owned()));
    let quantity = RwSignal::new(12.0);
    let picked_date = RwSignal::new(SimpleDate::new(2026, 12, 1));
    let picked_color = RwSignal::new(Color::rgb(37, 99, 235));
    let status =
        RwSignal::new("Ready — try Dark Mode, MenuBar, Tabs, ToolTip, or Data & Split!".to_owned());

    // Slice 4 data signals
    let split_ratio = RwSignal::new(0.36);
    let exp_open = RwSignal::new(true);
    let list_items = RwSignal::new(
        (0..10_000)
            .map(|i| format!("Virtualized Item #{i:04}"))
            .collect::<Vec<_>>(),
    );
    let list_selected = RwSignal::new(Some("Virtualized Item #0000".to_owned()));
    let tree_roots = RwSignal::new(vec![
        entry(
            "sagui",
            "sagui",
            vec![
                entry(
                    "crates",
                    "crates",
                    vec![
                        entry("core", "sagui-core", vec![]),
                        entry("widgets", "sagui-widgets", vec![]),
                        entry("sw", "sagui-sw", vec![]),
                        entry("gdi", "tiny-gdi", vec![]),
                    ],
                ),
                entry("cargo", "Cargo.toml", vec![]),
            ],
        ),
        entry("readme", "README.md", vec![]),
    ]);
    let tree_selected = RwSignal::new(Some("widgets"));
    let tree_open = RwSignal::new(std::collections::HashSet::from(["sagui", "crates"]));
    let grid_rows: RwSignal<Vec<Vec<String>>> = RwSignal::new(vec![
        vec!["sagui-core".into(), "Core".into(), "14".into()],
        vec!["sagui-widgets".into(), "Widgets".into(), "22".into()],
        vec!["sagui-headless".into(), "Testing".into(), "27".into()],
        vec!["sagui-winit".into(), "Host".into(), "2".into()],
        vec!["sagui-sw".into(), "Backend".into(), "1".into()],
        vec!["tiny-gdi".into(), "Win32".into(), "1".into()],
    ]);
    let grid_selected = RwSignal::new(Some("sagui-widgets".to_owned()));

    let top_menu = menu_bar(vec![
        (
            "File",
            vec![
                MenuItem::action("Reset Controls", move |_| {
                    name.set("sagui".to_owned());
                    volume.set(65.0);
                    clicks.set(0);
                    status.set("Reset all controls".to_owned());
                }),
                MenuItem::separator(),
                MenuItem::action("Exit", |cx| cx.close_window()),
            ],
        ),
        (
            "View",
            vec![
                MenuItem::action("Light Theme", move |_| theme_sig.update(|t| *t = t.light())),
                MenuItem::action("Dark Theme", move |_| theme_sig.update(|t| *t = t.dark())),
                MenuItem::separator(),
                MenuItem::action("Controls Tab", move |_| active_tab.set(0)),
                MenuItem::action("Layouts Tab", move |_| active_tab.set(1)),
                MenuItem::action("Data & Split Tab", move |_| active_tab.set(2)),
            ],
        ),
    ]);

    let footer = border(
        hstack((label(move || {
            format!(
                "{}  |  Name: {}  |  Vol: {:.0}%  |  Clicks: {}",
                status.get(),
                name.get(),
                volume.get(),
                clicks.get()
            )
        })
        .font_size(12.5)
        .muted(),))
        .align(Alignment::Center),
    )
    .padding(Insets::new(14.0, 7.0, 14.0, 7.0));

    let forms_card = card(
        vstack((
            hstack((
                label("Form Controls").font_size(15.0),
                tooltip(
                    button("Toggle Light / Dark").primary().on_click(move || {
                        theme_sig.update(|t| {
                            *t = if t.dark { t.light() } else { t.dark() };
                        });
                    }),
                    "Switches the live reactive Theme across all widgets",
                ),
            ))
            .align(Alignment::Center)
            .spacing(16.0),
            hstack((
                label("Name:").font_size(14.0),
                text_box(name)
                    .placeholder("Enter your name...")
                    .width(210.0),
                checkbox("Enabled", agree),
                toggle_switch("Alerts", notifications),
            ))
            .align(Alignment::Center)
            .spacing(14.0),
            hstack((
                label("Density:").font_size(14.0),
                radio_button("Compact", Density::Compact, density),
                radio_button("Comfortable", Density::Comfortable, density),
                radio_button("Spacious", Density::Spacious, density),
            ))
            .align(Alignment::Center)
            .spacing(14.0),
            hstack((
                label("Backend:").font_size(14.0),
                select_of(RwSignal::new(vec![
                    "Software (tiny-skia)".to_owned(),
                    "Native GDI (tiny-gdi)".to_owned(),
                    "GPU (wgpu)".to_owned(),
                ]))
                .selected(backend)
                .width(210.0),
            ))
            .align(Alignment::Center)
            .spacing(14.0),
            hstack((
                label(move || format!("Volume: {:>3.0}%", volume.get())).font_size(14.0),
                slider(volume, 0.0, 100.0).step(1.0).width(220.0),
                progress_bar(volume).max(100.0).width(180.0),
            ))
            .align(Alignment::Center)
            .spacing(14.0),
            hstack((
                label("Notes:").font_size(14.0),
                multi_line_text_box(notes).size(380.0, 74.0),
            ))
            .spacing(14.0),
        ))
        .spacing(12.0),
    );

    let ctx_card = context_menu(
        card(
            vstack((
                label("ContextMenu Target").font_size(15.0),
                label("Right-click anywhere inside this card to open a floating ContextMenu.")
                    .font_size(13.5)
                    .muted(),
            ))
            .spacing(6.0),
        ),
        vec![
            MenuItem::action("Increment Clicks", move |_| {
                clicks.update(|c| *c += 1);
                status.set("Incremented from ContextMenu".to_owned());
            }),
            MenuItem::action("Set Volume 100%", move |_| {
                volume.set(100.0);
                status.set("Volume maxed from ContextMenu".to_owned());
            }),
            MenuItem::separator(),
            MenuItem::disabled("Disabled Action"),
        ],
    );

    let pickers_card = card(
        vstack((
            label("Pickers & Numeric Input").font_size(15.0),
            hstack((
                label("Qty:").font_size(13.5),
                numeric_up_down(quantity)
                    .range(0.0, 999.0)
                    .step(1.0)
                    .width(110.0),
                label("Date:").font_size(13.5),
                date_picker(picked_date).width(140.0),
                label("Color:").font_size(13.5),
                color_picker(picked_color).width(135.0),
            ))
            .align(Alignment::Center)
            .spacing(12.0),
            label(move || {
                let c = picked_color.get();
                format!(
                    "Selected: qty={:.0} | date={} | color=#{:02X}{:02X}{:02X}",
                    quantity.get(),
                    picked_date.get().format_iso(),
                    c.r,
                    c.g,
                    c.b
                )
            })
            .font_size(12.5)
            .muted(),
        ))
        .spacing(10.0),
    );

    let controls_page = scroll_viewer(
        vstack((forms_card, pickers_card, ctx_card))
            .spacing(14.0)
            .padding(Insets::uniform(16.0)),
    );

    let grid_card = card(
        vstack((
            label("Grid (Px + 1* + 2* + ColSpan)").font_size(15.0),
            grid((
                card(label("100px"))
                    .padding(Insets::uniform(8.0))
                    .grid_cell(0, 0),
                card(label("1* column"))
                    .padding(Insets::uniform(8.0))
                    .grid_cell(0, 1),
                card(label("2* column (wider)"))
                    .padding(Insets::uniform(8.0))
                    .grid_cell(0, 2),
                card(label("Full-width col_span(3) row"))
                    .padding(Insets::uniform(8.0))
                    .grid_cell(1, 0)
                    .col_span(3),
            ))
            .rows([GridLength::Px(38.0), GridLength::Px(38.0)])
            .columns([
                GridLength::Px(100.0),
                GridLength::Star(1.0),
                GridLength::Star(2.0),
            ])
            .spacing(8.0),
        ))
        .spacing(10.0),
    );

    let wrap_card = card(
        vstack((
            label("WrapPanel + Tab Focus").font_size(15.0),
            wrap_panel((
                button("Alpha").on_click(move || clicks.update(|c| *c += 1)),
                button("Beta").on_click(move || clicks.update(|c| *c += 1)),
                button("Gamma").on_click(move || clicks.update(|c| *c += 1)),
                button("Delta").on_click(move || clicks.update(|c| *c += 1)),
                button("Epsilon").on_click(move || clicks.update(|c| *c += 1)),
                button("Disabled").disabled(true),
            ))
            .spacing(8.0),
        ))
        .spacing(10.0),
    );

    let layouts_page = scroll_viewer(
        vstack((grid_card, wrap_card))
            .spacing(14.0)
            .padding(Insets::uniform(16.0)),
    );

    let data_page = hsplitter(
        split_ratio,
        vstack((
            label("Tree (click a chevron or use the arrows)")
                .font_size(13.5)
                .muted(),
            tree(tree_roots, |e: &Entry| e.id)
                .label(|e| e.name)
                .children(|e| &e.children)
                .expanded(tree_open)
                .selected(tree_selected)
                .size(260.0, 210.0),
            expander(
                "Virtualized list (10,000 items)",
                exp_open,
                list(list_items, String::clone)
                    .label(|item| item)
                    .selected(list_selected)
                    .size(240.0, 140.0),
            ),
        ))
        .spacing(10.0)
        .padding(Insets::uniform(12.0)),
        vstack((
            label("Table (click headers to sort, drag dividers to resize)")
                .font_size(13.5)
                .muted(),
            table(grid_rows, |row| row[0].clone())
                .columns([
                    Column::text("Crate", |row: &Vec<String>| &row[0]).width(150),
                    Column::text("Role", |row: &Vec<String>| &row[1]).width(100),
                    Column::text("Files", |row: &Vec<String>| &row[2]).width(80),
                ])
                .selected(grid_selected)
                .size(440.0, 230.0),
            label(move || {
                format!(
                    "Tree: {:?}  |  List: {:?}  |  Table row: {:?}",
                    tree_selected.get(),
                    list_selected.get(),
                    grid_selected.get()
                )
            })
            .font_size(12.5)
            .muted(),
        ))
        .spacing(10.0)
        .padding(Insets::uniform(12.0)),
    )
    // Absolute pane minimums in DIPs: at narrow widths the divider now stops at a
    // usable size instead of producing degenerate tiny panes (MewUI MinFirst/MinSecond).
    .min_first(180.0)
    .min_second(280.0);

    let password_sig = RwSignal::new("s3cr3t!".to_owned());
    let bold_toggle = RwSignal::new(true);
    let italic_toggle = RwSignal::new(false);
    let seg_idx = RwSignal::new("Week");
    let spinner_on = RwSignal::new(true);
    let nav_idx = RwSignal::new(0usize);
    let toast_msg = toasts();

    // Generate a tiny 32x32 procedural gradient checkerboard for Image demo.
    let mut img_rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32u32 {
        for x in 0..32u32 {
            let checker = ((x / 4) + (y / 4)) % 2 == 0;
            let r = (x * 8) as u8;
            let g = (y * 8) as u8;
            let b = if checker { 220 } else { 110 };
            img_rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    let sample_img = ImageData::from_rgba(32, 32, img_rgba);

    let more_page = scroll_viewer(
        vstack((
            tool_bar((
                toggle_button("Bold", bold_toggle),
                toggle_button("Italic", italic_toggle),
                vseparator(),
                drop_down_button(
                    "Export",
                    vec![
                        MenuItem::action("Export PNG", move |_| {
                            toast_msg.show("Exported PNG!");
                        }),
                        MenuItem::action("Export SVG", move |_| {
                            toast_msg.show("Exported SVG!");
                        }),
                    ],
                ),
                split_button(
                    "Run",
                    move |_| {
                        toast_msg.show("Primary action triggered!");
                    },
                    vec![
                        MenuItem::action("Run with Debug", move |_| {
                            toast_msg.show("Running with Debug...");
                        }),
                        MenuItem::action("Run Release", move |_| {
                            toast_msg.show("Running Release...");
                        }),
                    ],
                ),
            )),
            group_box(
                "Auth & Indicators",
                vstack((
                    hstack((
                        password_box(password_sig)
                            .placeholder("Password")
                            .width(200.0),
                        segmented(["Day", "Week", "Month"], seg_idx).label(|p| p),
                        progress_ring().size(28.0).active(spinner_on),
                    ))
                    .spacing(12.0),
                    hseparator(),
                    hstack((
                        button("Show Toast").on_click(move || {
                            toast_msg.show("Hello from sagui Toast!");
                        }),
                        button("Open Window").on_click_with(|cx| {
                            cx.open_window(
                                "Secondary Window",
                                Size::new(320.0, 180.0),
                                vstack((
                                    label("Hello from a secondary window!").bold(),
                                    label("Opened via Cx::open_window().").muted(),
                                    button("Close").on_click_with(|cx| cx.close_window()),
                                ))
                                .spacing(10.0)
                                .padding(Insets::uniform(18.0)),
                            );
                        }),
                        toggle_button("Spinner", spinner_on),
                    ))
                    .spacing(8.0),
                ))
                .spacing(10.0),
            ),
            group_box(
                "2D Canvas & Image",
                hstack((
                    image_view(sample_img).size(64.0, 64.0).bordered(),
                    custom_paint(220.0, 64.0, |cx, bounds| {
                        let accent = cx.theme().colors.accent;
                        cx.draw_line(
                            Point::new(bounds.x0 + 8.0, bounds.y1 - 12.0),
                            Point::new(bounds.x1 - 8.0, bounds.y0 + 12.0),
                            accent,
                            2.5,
                        );
                        cx.fill_circle(
                            Point::new(bounds.x0 + 50.0, bounds.y0 + 32.0),
                            18.0,
                            Color::rgba(accent.r, accent.g, accent.b, 140),
                        );
                        cx.stroke_circle(
                            Point::new(bounds.x0 + 120.0, bounds.y0 + 32.0),
                            20.0,
                            accent,
                            2.5,
                        );
                    }),
                ))
                .spacing(16.0),
            ),
            navigation_view(
                nav_idx,
                vec![
                    nav_item("Home", label("NavigationView — Home page").bold()).icon("H"),
                    nav_item("Profile", label("NavigationView — Profile page").bold()).icon("P"),
                    nav_item("Settings", label("NavigationView — Settings page").bold()).icon("S"),
                ],
            )
            .pane_width(140.0),
        ))
        .spacing(12.0)
        .padding(Insets::uniform(14.0)),
    );

    let tabs = tab_control(
        active_tab,
        vec![
            tab_item("Controls", controls_page),
            tab_item("Layouts", layouts_page),
            tab_item("Data & Split", data_page),
            tab_item("More Controls", more_page),
        ],
    );

    toast_host(
        toast_msg,
        dock_panel((top_menu.dock_top(), footer.dock_bottom(), tabs)),
    )
}

fn parse_backend(args: &[String]) -> RenderBackend {
    let requested = args
        .windows(2)
        .find(|w| w[0] == "--backend")
        .map(|w| w[1].as_str());

    match requested {
        #[cfg(feature = "sw")]
        Some("sw" | "software") => RenderBackend::Software,
        #[cfg(all(feature = "gdi", windows))]
        Some("gdi") => RenderBackend::Gdi,
        #[cfg(all(feature = "d2d", windows))]
        Some("d2d" | "direct2d") => RenderBackend::Direct2D,
        #[cfg(feature = "wgpu")]
        Some("wgpu" | "gpu") => RenderBackend::Wgpu,
        Some(other) => {
            eprintln!("Backend '{other}' is not enabled in this build; using default backend.");
            RenderBackend::default_backend().expect("no render backend enabled")
        }
        None => RenderBackend::default_backend().expect("no render backend enabled"),
    }
}

fn main() {
    let theme_sig = RwSignal::new(Theme::indigo());
    let args: Vec<String> = std::env::args().collect();

    #[cfg(feature = "sw")]
    if support::capture_if_requested(780., 560., || {
        if args.iter().any(|a| a == "--dark") {
            theme_sig.set(Theme::indigo().dark());
        }
        build_gallery(
            theme_sig,
            if args.iter().any(|a| a == "--data-tab") {
                2
            } else {
                0
            },
        )
    }) {
        return;
    }

    let backend = parse_backend(&args);
    let title = format!("sagui — Gallery ({})", backend.name());
    App::new()
        .title(title)
        .size(780.0, 560.0)
        .theme(theme_sig)
        .run_with_backend(backend, move || build_gallery(theme_sig, 0));
}
