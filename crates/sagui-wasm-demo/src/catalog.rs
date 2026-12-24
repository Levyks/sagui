//! Interactive live showcase views for every component & layout in `sagui`.
//! Slot indices here match `docs/catalog-data.js` 1-to-1.

use crate::switcher::ViewSwitcher;
use sagui::prelude::*;

struct Package {
    name: &'static str,
    children: Vec<Package>,
}

fn package(name: &'static str, children: Vec<Package>) -> Package {
    Package { name, children }
}

fn sample_image_data() -> ImageData {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32u32 {
        for x in 0..32u32 {
            let chk = ((x / 4) + (y / 4)) % 2 == 0;
            rgba.extend_from_slice(&[
                (x * 8) as u8,
                (y * 8) as u8,
                if chk { 235 } else { 110 },
                255,
            ]);
        }
    }
    ImageData::from_rgba(32, 32, rgba)
}

fn stage<V: View + 'static>(title: &'static str, content: V) -> impl View {
    vstack((label(title).font_size(12.5).muted(), hseparator(), content))
        .spacing(12.0)
        .padding(Insets::uniform(22.0))
}

pub fn build_catalog_switcher(active_slot: RwSignal<usize>) -> ViewSwitcher {
    let mut sw = ViewSwitcher::new(active_slot);

    // 0: Button — Default
    let btn_clicks_0 = RwSignal::new(0i32);
    sw.push(stage(
        "Button — Default",
        hstack((
            button("Click me").on_click(move || btn_clicks_0.update(|c| *c += 1)),
            label(move || format!("Clicked {} times", btn_clicks_0.get())).muted(),
        ))
        .spacing(12.0)
        .align(Alignment::Center),
    ));

    // 1: Button — Pill / Rounded
    let btn_clicks_1 = RwSignal::new(0i32);
    sw.push(stage(
        "Button — Pill / Rounded",
        hstack((
            button("Save Changes")
                .primary()
                .corner_radius(20.0)
                .on_click(move || btn_clicks_1.update(|c| *c += 1)),
            label(move || format!("Saved {} times", btn_clicks_1.get())).muted(),
        ))
        .spacing(12.0)
        .align(Alignment::Center),
    ));

    // 2: Button — Disabled
    sw.push(stage(
        "Button — Disabled",
        hstack((
            button("Disabled").disabled(true),
            button("Rounded Disabled")
                .corner_radius(20.0)
                .disabled(true),
        ))
        .spacing(12.0),
    ));

    // 3: ToggleButton
    let tb_bold = RwSignal::new(true);
    let tb_italic = RwSignal::new(false);
    let tb_under = RwSignal::new(false);
    sw.push(stage(
        "ToggleButton",
        vstack((
            hstack((
                toggle_button("Bold", tb_bold),
                toggle_button("Italic", tb_italic),
                toggle_button("Underline", tb_under),
            ))
            .spacing(8.0),
            label(move || {
                format!(
                    "State: Bold={}, Italic={}, Underline={}",
                    tb_bold.get(),
                    tb_italic.get(),
                    tb_under.get()
                )
            })
            .muted(),
        ))
        .spacing(12.0),
    ));

    // 4: DropDownButton
    let dd_status = RwSignal::new("Choose an export format...".to_owned());
    sw.push(stage(
        "DropDownButton",
        vstack((
            drop_down_button(
                "Export",
                vec![
                    MenuItem::action("Export PNG", move |_| dd_status.set("Exported PNG".into())),
                    MenuItem::action("Export SVG", move |_| dd_status.set("Exported SVG".into())),
                    MenuItem::separator(),
                    MenuItem::action("Export PDF", move |_| dd_status.set("Exported PDF".into())),
                ],
            ),
            label(move || dd_status.get()).muted(),
        ))
        .spacing(12.0),
    ));

    // 5: SplitButton
    let sb_status = RwSignal::new("Click Run or open the chevron menu".to_owned());
    sw.push(stage(
        "SplitButton",
        vstack((
            split_button(
                "Run",
                move |_| sb_status.set("Primary action: Run!".into()),
                vec![
                    MenuItem::action("Run with Debug", move |_| {
                        sb_status.set("Menu: Run with Debug".into());
                    }),
                    MenuItem::action("Run Release", move |_| {
                        sb_status.set("Menu: Run Release".into());
                    }),
                ],
            ),
            label(move || sb_status.get()).muted(),
        ))
        .spacing(12.0),
    ));

    // 6: ToolBar
    let bar_b = RwSignal::new(true);
    let bar_i = RwSignal::new(false);
    let bar_msg = RwSignal::new("Ready".to_owned());
    sw.push(stage(
        "ToolBar",
        vstack((
            tool_bar((
                button("New").on_click(move || bar_msg.set("Action: New".into())),
                button("Save").on_click(move || bar_msg.set("Action: Save".into())),
                vseparator(),
                toggle_button("Bold", bar_b),
                toggle_button("Italic", bar_i),
                vseparator(),
                drop_down_button(
                    "More",
                    vec![
                        MenuItem::action("Preferences", move |_| {
                            bar_msg.set("Opened Preferences".into())
                        }),
                        MenuItem::action("About", move |_| {
                            bar_msg.set(concat!("sagui v", env!("CARGO_PKG_VERSION")).into())
                        }),
                    ],
                ),
            )),
            label(move || bar_msg.get()).muted(),
        ))
        .spacing(12.0),
    ));

    // 7: Label — Normal
    sw.push(stage(
        "Label — Normal",
        label("The quick brown fox jumps over the lazy dog."),
    ));

    // 8: Label — Bold & Heading
    sw.push(stage(
        "Label — Bold & Heading",
        vstack((
            label("Dashboard Overview").font_size(22.0).bold(),
            label("Subheading in bold weight").font_size(15.0).bold(),
        ))
        .spacing(8.0),
    ));

    // 9: Label — Monospace
    sw.push(stage(
        "Label — Monospace",
        label("let count = RwSignal::new(42);").monospace(),
    ));

    // 10: Label — Muted
    sw.push(stage(
        "Label — Muted",
        label("Secondary helper text rendered with theme.colors.muted.").muted(),
    ));

    // 11: TextBox
    let tb_text = RwSignal::new("Hello sagui!".to_owned());
    sw.push(stage(
        "TextBox (supports Ctrl+Z/Y & right-click Cut/Copy/Paste)",
        vstack((
            text_box(tb_text)
                .placeholder("Type something...")
                .width(300.0),
            label(move || format!("Value: \"{}\"", tb_text.get())).muted(),
        ))
        .spacing(10.0),
    ));

    // 12: PasswordBox — Default bullet
    let pw_1 = RwSignal::new("s3cr3t-pass".to_owned());
    sw.push(stage(
        "PasswordBox — Default (•)",
        vstack((
            password_box(pw_1)
                .placeholder("Enter password")
                .width(280.0),
            label(move || format!("Length: {} chars", pw_1.get().chars().count())).muted(),
        ))
        .spacing(10.0),
    ));

    // 13: PasswordBox — Custom mask '*'
    let pw_2 = RwSignal::new("custom-mask".to_owned());
    sw.push(stage(
        "PasswordBox — Custom Mask (*)",
        password_box(pw_2)
            .placeholder("Enter PIN")
            .mask_char('*')
            .width(280.0),
    ));

    // 14: MultiLineTextBox
    let ml_text = RwSignal::new(
        "Line 1: Multi-line editor\nLine 2: Press Enter, arrows, or Ctrl+Z/Y\nLine 3: Right-click for Cut/Copy/Paste"
            .to_owned(),
    );
    sw.push(stage(
        "MultiLineTextBox",
        multi_line_text_box(ml_text)
            .placeholder("Write notes...")
            .size(460.0, 140.0),
    ));

    // 15: NumericUpDown — Integer
    let num_int = RwSignal::new(42.0);
    sw.push(stage(
        "NumericUpDown — Integer",
        vstack((
            numeric_up_down(num_int)
                .range(0.0, 100.0)
                .step(1.0)
                .width(140.0),
            label(move || format!("Value: {:.0}", num_int.get())).muted(),
        ))
        .spacing(10.0),
    ));

    // 16: NumericUpDown — Decimal
    let num_dec = RwSignal::new(1.5);
    sw.push(stage(
        "NumericUpDown — Decimal (step 0.25)",
        vstack((
            numeric_up_down(num_dec)
                .range(0.0, 10.0)
                .step(0.25)
                .decimals(2)
                .width(140.0),
            label(move || format!("Value: {:.2}", num_dec.get())).muted(),
        ))
        .spacing(10.0),
    ));

    // 17: CheckBox
    let chk_a = RwSignal::new(true);
    let chk_b = RwSignal::new(false);
    sw.push(stage(
        "CheckBox",
        vstack((
            checkbox("Enable hardware acceleration", chk_a),
            checkbox("Start minimized to tray", chk_b),
            label(move || format!("A={}  |  B={}", chk_a.get(), chk_b.get())).muted(),
        ))
        .spacing(10.0),
    ));

    // 18: RadioButton
    let radio_sel = RwSignal::new("GDI+".to_owned());
    sw.push(stage(
        "RadioButton",
        vstack((
            radio_button("Software (tiny-skia)", "Software".to_owned(), radio_sel),
            radio_button("Win32 GDI+ (tiny-gdi)", "GDI+".to_owned(), radio_sel),
            radio_button("Direct2D (sagui-d2d)", "Direct2D".to_owned(), radio_sel),
            radio_button("WebGPU / DX12 (sagui-wgpu)", "wgpu".to_owned(), radio_sel),
            label(move || format!("Selected: {}", radio_sel.get())).muted(),
        ))
        .spacing(8.0),
    ));

    // 19: ToggleSwitch
    let sw_1 = RwSignal::new(true);
    let sw_2 = RwSignal::new(false);
    sw.push(stage(
        "ToggleSwitch (smooth clock-animated knob)",
        vstack((
            toggle_switch("Auto-save documents", sw_1),
            toggle_switch("Telemetry", sw_2),
        ))
        .spacing(12.0),
    ));

    // 20: Segmented
    let seg = RwSignal::new("Week");
    sw.push(stage(
        "Segmented",
        vstack((
            segmented(["Day", "Week", "Month", "Year"], seg).label(|p| p),
            label(move || format!("Selected: {}", seg.get())).muted(),
        ))
        .spacing(12.0),
    ));

    // 21: Slider — Smooth (step 1)
    let sl_1 = RwSignal::new(62.0);
    sw.push(stage(
        "Slider — Continuous (0..100, step 1)",
        vstack((
            slider(sl_1, 0.0, 100.0).width(320.0),
            label(move || format!("Value: {:.0}%", sl_1.get())).muted(),
        ))
        .spacing(10.0),
    ));

    // 22: Slider — Stepped (step 10)
    let sl_2 = RwSignal::new(40.0);
    sw.push(stage(
        "Slider — Stepped (0..100, step 10)",
        vstack((
            slider(sl_2, 0.0, 100.0).step(10.0).width(320.0),
            label(move || format!("Snapped value: {:.0}", sl_2.get())).muted(),
        ))
        .spacing(10.0),
    ));

    // 23: Select
    let cb_sel = RwSignal::new(Some("Rust 2024".to_owned()));
    sw.push(stage(
        "Select",
        vstack((
            select_of(RwSignal::new(vec![
                "Rust 2024".to_owned(),
                "WebAssembly".to_owned(),
                "Win32 GDI+".to_owned(),
                "Direct2D".to_owned(),
            ]))
            .selected(cb_sel)
            .width(240.0),
            label(move || format!("Selected: {:?}", cb_sel.get())).muted(),
        ))
        .spacing(10.0),
    ));

    // 24: DatePicker
    let date_sig = RwSignal::new(SimpleDate::new(2026, 12, 1));
    sw.push(stage(
        "DatePicker (click to open calendar popup)",
        vstack((
            date_picker(date_sig).width(180.0),
            label(move || format!("Picked: {}", date_sig.get().format_iso())).muted(),
        ))
        .spacing(10.0),
    ));

    // 25: ColorPicker
    let color_sig = RwSignal::new(Color::rgb(37, 99, 235));
    sw.push(stage(
        "ColorPicker (click swatch to open HSV picker)",
        vstack((
            color_picker(color_sig),
            label(move || {
                let c = color_sig.get();
                format!("RGB({}, {}, {})", c.r, c.g, c.b)
            })
            .muted(),
        ))
        .spacing(10.0),
    ));

    // 26: ProgressBar
    let prog = RwSignal::new(68.0);
    sw.push(stage(
        "ProgressBar",
        vstack((
            progress_bar(prog).width(340.0),
            hstack((
                button("0%").on_click(move || prog.set(0.0)),
                button("35%").on_click(move || prog.set(35.0)),
                button("68%").on_click(move || prog.set(68.0)),
                button("100%").on_click(move || prog.set(100.0)),
            ))
            .spacing(8.0),
        ))
        .spacing(12.0),
    ));

    // 27: ProgressRing — Active
    sw.push(stage(
        "ProgressRing — Active",
        hstack((
            progress_ring().size(24.0),
            progress_ring().size(36.0),
            progress_ring().size(48.0),
        ))
        .spacing(20.0)
        .align(Alignment::Center),
    ));

    // 28: ProgressRing — Toggleable
    let ring_on = RwSignal::new(true);
    sw.push(stage(
        "ProgressRing — Reactive Active Signal",
        hstack((
            progress_ring().size(36.0).active(ring_on),
            toggle_switch("Loading", ring_on),
        ))
        .spacing(16.0)
        .align(Alignment::Center),
    ));

    // 29: Image — Contain
    let img = sample_image_data();
    sw.push(stage(
        "Image — ImageFit::Contain",
        image_view(img.clone())
            .size(180.0, 100.0)
            .fit(ImageFit::Contain)
            .bordered(),
    ));

    // 30: Image — Cover
    sw.push(stage(
        "Image — ImageFit::Cover",
        image_view(img.clone())
            .size(180.0, 100.0)
            .fit(ImageFit::Cover)
            .bordered(),
    ));

    // 31: Image — Fill
    sw.push(stage(
        "Image — ImageFit::Fill",
        image_view(img)
            .size(180.0, 100.0)
            .fit(ImageFit::Fill)
            .bordered(),
    ));

    // 32: Canvas
    sw.push(stage(
        "Canvas — Custom 2D PaintCx Primitives",
        custom_paint(420.0, 140.0, |cx, bounds| {
            let theme = *cx.theme();
            cx.fill_rounded_rect(
                sagui_core::geometry::RoundedRect::from_rect(bounds, 8.0),
                theme.colors.surface,
            );
            cx.stroke_rounded_rect(
                sagui_core::geometry::RoundedRect::from_rect(bounds, 8.0),
                theme.colors.hairline,
                1.0,
            );
            cx.draw_line(
                Point::new(bounds.x0 + 20.0, bounds.y1 - 24.0),
                Point::new(bounds.x1 - 20.0, bounds.y0 + 24.0),
                theme.colors.accent,
                3.0,
            );
            cx.fill_circle(
                Point::new(bounds.x0 + 90.0, bounds.y0 + 70.0),
                32.0,
                Color::rgba(
                    theme.colors.accent.r,
                    theme.colors.accent.g,
                    theme.colors.accent.b,
                    140,
                ),
            );
            cx.stroke_circle(
                Point::new(bounds.x0 + 210.0, bounds.y0 + 70.0),
                36.0,
                theme.colors.accent,
                3.0,
            );
            cx.fill_circle(
                Point::new(bounds.x0 + 330.0, bounds.y0 + 70.0),
                24.0,
                Color::rgb(16, 185, 129),
            );
        }),
    ));

    // 33: Separator — Horizontal
    sw.push(stage(
        "Separator — Horizontal (hseparator)",
        vstack((label("Section Above"), hseparator(), label("Section Below"))).spacing(8.0),
    ));

    // 34: Separator — Vertical
    sw.push(stage(
        "Separator — Vertical (vseparator)",
        hstack((
            label("Left"),
            vseparator(),
            label("Center"),
            vseparator(),
            label("Right"),
        ))
        .spacing(12.0)
        .align(Alignment::Center),
    ));

    // 35: ToastHost
    let toast_sig = toasts();
    toast_sig.success("File saved successfully!").persistent();
    sw.push(toast_host(
        toast_sig,
        stage(
            "ToastHost (close a toast, or press the button to add one)",
            hstack((
                button("Show Toast").on_click(move || {
                    toast_sig.show("New notification from sagui!");
                }),
                button("With undo").on_click(move || {
                    toast_sig.show("Deleted").action("Undo", || {});
                }),
            ))
            .spacing(10.0),
        ),
    ));

    // 36: ToolTip
    sw.push(stage(
        "ToolTip (hover over the button)",
        tooltip(button("Hover me"), "Saves the active project (Ctrl+S)"),
    ));

    // 37: List
    let list_sel = RwSignal::new(Some("Virtualized Row #2".to_owned()));
    let list_items = RwSignal::new(
        (0..10_000)
            .map(|i| format!("Virtualized Row #{i}"))
            .collect::<Vec<_>>(),
    );
    sw.push(stage(
        "List (10,000 virtualized items + draggable scrollbar)",
        vstack((
            list(list_items, String::clone)
                .label(|row| row)
                .selected(list_sel)
                .size(340.0, 170.0),
            label(move || format!("Selected: {:?}", list_sel.get())).muted(),
        ))
        .spacing(8.0),
    ));

    // 38: Tree
    let tree_sel = RwSignal::new(Some("sagui-core".to_owned()));
    let tree_nodes = RwSignal::new(vec![
        package(
            "crates",
            vec![
                package("sagui-core", vec![]),
                package("sagui-widgets", vec![]),
                package("sagui-sw", vec![]),
                package("sagui-gdi", vec![]),
                package("sagui-d2d", vec![]),
                package("sagui-wgpu", vec![]),
            ],
        ),
        package(
            "examples",
            vec![package("gallery.rs", vec![]), package("counter.rs", vec![])],
        ),
    ]);
    sw.push(stage(
        "Tree (expand, check or select)",
        vstack((
            tree(tree_nodes, |node: &Package| node.name.to_owned())
                .children(|node| &node.children)
                .label(|node| node.name)
                .selected(tree_sel)
                .expanded(signal(std::collections::HashSet::from([
                    "crates".to_owned()
                ])))
                .checkboxes()
                .size(320, 170),
            label(move || format!("Selected: {:?}", tree_sel.get())).muted(),
        ))
        .spacing(8.0),
    ));

    // 39: Table
    let gv_sel = RwSignal::new(Some("sagui (GDI)".to_owned()));
    let gv_rows: RwSignal<Vec<Vec<String>>> = RwSignal::new(vec![
        vec!["sagui (GDI)".into(), "1.16 MB".into(), "8.8 MB".into()],
        vec!["sagui (D2D)".into(), "1.16 MB".into(), "44.7 MB".into()],
        vec!["MewUI (GDI)".into(), "6.25 MB".into(), "17.1 MB".into()],
        vec!["MewUI (D2D)".into(), "6.32 MB".into(), "94.0 MB".into()],
    ]);
    sw.push(stage(
        "Table (click headers to sort, drag dividers to resize)",
        table(gv_rows, |row| row[0].clone())
            .columns([
                Column::text("Framework", |row: &Vec<String>| &row[0]).width(160),
                Column::text("Binary", |row: &Vec<String>| &row[1]).width(110),
                Column::text("RAM", |row: &Vec<String>| &row[2]).width(110),
            ])
            .selected(gv_sel)
            .size(420.0, 175.0),
    ));

    // 40: TabControl
    let tab_idx = RwSignal::new(0usize);
    sw.push(stage(
        "TabControl",
        tab_control(
            tab_idx,
            vec![
                tab_item(
                    "Overview",
                    label("Overview tab content — fast reactive switching!"),
                ),
                tab_item(
                    "Settings",
                    label("Settings tab content — only the active tab is rendered."),
                ),
                tab_item("About", label("sagui — tiny cross-platform Rust GUI.")),
            ],
        ),
    ));

    // 41: NavigationView — Expanded
    let nav_1 = RwSignal::new(0usize);
    sw.push(
        navigation_view(
            nav_1,
            vec![
                nav_item("Home", label("Home Page Content").bold()).icon("H"),
                nav_item("Analytics", label("Analytics Dashboard").bold()).icon("A"),
                nav_item("Settings", label("Application Settings").bold()).icon("S"),
            ],
        )
        .pane_width(150.0),
    );

    // 42: NavigationView — Collapsed
    let nav_2 = RwSignal::new(1usize);
    sw.push(
        navigation_view(
            nav_2,
            vec![
                nav_item("Home", label("Home Page Content").bold()).icon("H"),
                nav_item("Analytics", label("Analytics Dashboard").bold()).icon("A"),
                nav_item("Settings", label("Application Settings").bold()).icon("S"),
            ],
        )
        .pane_width(150.0)
        .collapsed(true),
    );

    // 43: MenuBar & ContextMenu
    let menu_msg = RwSignal::new("Use the MenuBar above or right-click the card below".to_owned());
    sw.push(vstack((
        menu_bar(vec![
            (
                "File",
                vec![
                    MenuItem::action("New", move |_| menu_msg.set("File → New".into())),
                    MenuItem::action("Open", move |_| menu_msg.set("File → Open".into())),
                    MenuItem::separator(),
                    MenuItem::action("Exit", move |_| menu_msg.set("File → Exit".into())),
                ],
            ),
            (
                "Edit",
                vec![
                    MenuItem::action("Undo", move |_| menu_msg.set("Edit → Undo".into())),
                    MenuItem::action("Redo", move |_| menu_msg.set("Edit → Redo".into())),
                ],
            ),
        ]),
        vstack((
            context_menu(
                card(label("Right-click anywhere inside this card!"))
                    .padding(Insets::uniform(20.0)),
                vec![
                    MenuItem::action("Copy", move |_| menu_msg.set("Context → Copy".into())),
                    MenuItem::action("Paste", move |_| menu_msg.set("Context → Paste".into())),
                ],
            ),
            label(move || menu_msg.get()).muted(),
        ))
        .spacing(12.0)
        .padding(Insets::uniform(18.0)),
    )));

    // 44: Expander
    let exp_open = RwSignal::new(true);
    sw.push(stage(
        "Expander (click header to collapse/expand)",
        expander(
            "Advanced Options",
            exp_open,
            vstack((
                label("Hidden details live inside this collapsible container."),
                label("Layout recalculates automatically on toggle.").muted(),
            ))
            .spacing(6.0),
        ),
    ));

    // 45: StackPanel — Vertical (vstack)
    sw.push(stage(
        "StackPanel — Vertical (vstack)",
        vstack((
            card(label("Row 1")).padding(Insets::uniform(10.0)),
            card(label("Row 2")).padding(Insets::uniform(10.0)),
            card(label("Row 3")).padding(Insets::uniform(10.0)),
        ))
        .spacing(8.0),
    ));

    // 46: StackPanel — Horizontal (hstack)
    sw.push(stage(
        "StackPanel — Horizontal (hstack)",
        hstack((
            card(label("Col 1")).padding(Insets::uniform(12.0)),
            card(label("Col 2")).padding(Insets::uniform(12.0)),
            card(label("Col 3")).padding(Insets::uniform(12.0)),
        ))
        .spacing(10.0),
    ));

    // 47: Grid
    sw.push(stage(
        "Grid (Px + Star tracks + col_span)",
        grid((
            card(label("Px(100)"))
                .padding(Insets::uniform(8.0))
                .grid_cell(0, 0),
            card(label("Star(1)"))
                .padding(Insets::uniform(8.0))
                .grid_cell(0, 1),
            card(label("Star(2)"))
                .padding(Insets::uniform(8.0))
                .grid_cell(0, 2),
            card(label("Full-width col_span(3)"))
                .padding(Insets::uniform(8.0))
                .grid_cell(1, 0)
                .col_span(3),
        ))
        .rows([GridLength::Px(42.0), GridLength::Px(42.0)])
        .columns([
            GridLength::Px(100.0),
            GridLength::Star(1.0),
            GridLength::Star(2.0),
        ])
        .spacing(8.0),
    ));

    // 48: DockPanel
    sw.push(dock_panel((
        card(label("Top Dock"))
            .padding(Insets::uniform(10.0))
            .dock_top(),
        card(label("Left"))
            .padding(Insets::uniform(12.0))
            .dock_left(),
        card(label("Bottom Status"))
            .padding(Insets::uniform(8.0))
            .dock_bottom(),
        card(label("Fill Center Content")).padding(Insets::uniform(16.0)),
    )));

    // 49: WrapPanel
    sw.push(stage(
        "WrapPanel (auto-wraps onto next row)",
        wrap_panel((
            button("Alpha"),
            button("Beta"),
            button("Gamma"),
            button("Delta"),
            button("Epsilon"),
            button("Zeta"),
            button("Eta"),
            button("Theta"),
        ))
        .spacing(8.0),
    ));

    // 50: Splitter — Horizontal (hsplitter)
    let hs_ratio = RwSignal::new(0.45);
    sw.push(hsplitter(
        hs_ratio,
        card(label("Left Pane (drag divider →)")).padding(Insets::uniform(14.0)),
        card(label("Right Pane")).padding(Insets::uniform(14.0)),
    ));

    // 51: Splitter — Vertical (vsplitter)
    let vs_ratio = RwSignal::new(0.48);
    sw.push(vsplitter(
        vs_ratio,
        card(label("Top Pane (drag divider ↓)")).padding(Insets::uniform(14.0)),
        card(label("Bottom Pane")).padding(Insets::uniform(14.0)),
    ));

    // 52: Border & Card
    sw.push(stage(
        "Border & Card",
        hstack((
            card(label("Default themed card()")).padding(Insets::uniform(16.0)),
            border(label("Custom accent border"))
                .border_color(Color::rgb(37, 99, 235))
                .border_width(2.0)
                .corner_radius(10.0)
                .padding(Insets::uniform(16.0)),
        ))
        .spacing(16.0),
    ));

    // 53: GroupBox
    sw.push(stage(
        "GroupBox",
        group_box(
            "Connection Settings",
            vstack((label("Host: localhost:5432"), label("TLS: Enabled").muted())).spacing(6.0),
        ),
    ));

    // 54: ScrollViewer
    sw.push(stage(
        "ScrollViewer (scroll with mouse wheel or drag scrollbar)",
        border(
            scroll_viewer(
                vstack((
                    label("Scrollable item 1"),
                    label("Scrollable item 2"),
                    label("Scrollable item 3"),
                    label("Scrollable item 4"),
                    label("Scrollable item 5"),
                    label("Scrollable item 6"),
                    label("Scrollable item 7"),
                    label("Scrollable item 8"),
                    label("Scrollable item 9"),
                    label("Scrollable item 10"),
                    label("Scrollable item 11"),
                    label("Scrollable item 12"),
                ))
                .spacing(12.0)
                .padding(Insets::uniform(12.0)),
            )
            .size(420.0, 175.0),
        )
        .padding(Insets::uniform(0.0)),
    ));

    // 55: ProgressBar — Indeterminate
    let ind_val = RwSignal::new(0.0);
    let ind_active = RwSignal::new(true);
    sw.push(stage(
        "ProgressBar — Indeterminate",
        vstack((
            progress_bar(ind_val)
                .width(340.0)
                .indeterminate_signal(ind_active),
            toggle_switch("Indeterminate sweep", ind_active),
        ))
        .spacing(12.0),
    ));

    // 56: Animations Showcase
    sw.push(crate::demo_app::build_animations_showcase());

    // 57: Full Production App Demo
    sw.push(crate::demo_app::build_full_app_demo());

    // 58: MultiLineTextBox — XML editor
    let xml_text = RwSignal::new(
        "<?xml version=\"1.0\"?>\n<!-- SOAP template -->\n<Request id=\"{{requestId}}\">\n  <Meter>{{meterId}}</Meter>\n  <Note><![CDATA[ a < b ]]> &amp; more</Note>\n</Request>"
            .to_owned(),
    );
    sw.push(stage(
        "MultiLineTextBox — XML editor",
        multi_line_text_box(xml_text)
            .language(SyntaxLanguage::Xml)
            .line_numbers(true)
            .size(460.0, 160.0),
    ));

    // 59: MultiLineTextBox — Read-only wrapped view
    let ro_text = RwSignal::new(
        "<Response status=\"OK\">A long read-only response line that wraps at the box width; select it and press Ctrl+C.</Response>"
            .to_owned(),
    );
    sw.push(stage(
        "MultiLineTextBox — Read-only",
        multi_line_text_box(ro_text)
            .language(SyntaxLanguage::Xml)
            .read_only(true)
            .word_wrap(true)
            .size(460.0, 120.0),
    ));

    sw
}
