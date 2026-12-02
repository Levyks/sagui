use super::*;
use sagui_core::geometry::Insets;
use sagui_core::platform::TrayClickDisambiguator;
use sagui_core::reactive::RwSignal;
use sagui_core::style::{Alignment, Theme};
use sagui_core::tree::WindowCommand;
use sagui_widgets::{
    DockExt, GridCellExt, GridColumn, GridLength, MenuItem, SimpleDate, TreeNode, border, button,
    canvas, card, checkbox, color_picker, combo_box, context_menu, date_picker, dock_panel,
    drop_down_button, expander, grid, grid_view, group_box, hseparator, hsplitter, hstack,
    image_view, label, list_box, menu_bar, multi_line_text_box, nav_item, navigation_view,
    numeric_up_down, password_box, progress_bar, progress_ring, radio_button, scroll_viewer,
    segmented_control, slider, split_button, tab_control, tab_item, text_box, toast_host,
    toggle_button, toggle_switch, tool_bar, tooltip, tree_view, vseparator, vstack,
    window_drag_area, wrap_panel,
};

#[test]
fn virtual_clock_advances_deterministically() {
    let mut clock = VirtualClock::new();
    assert_eq!(clock.now(), Duration::ZERO);
    clock.advance(Duration::from_millis(299));
    assert_eq!(clock.now(), Duration::from_millis(299));
    clock.advance(Duration::from_millis(1));
    assert_eq!(clock.now(), Duration::from_millis(300));
}

#[test]
fn headless_counter_clicks_update_reactive_label() {
    let count = RwSignal::new(0);
    let mut inc_btn = NodeId::default();
    let mut reset_btn = NodeId::default();

    let mut app = TestHarness::new(
        vstack((
            label(move || format!("Count: {}", count.get())).font_size(24.0),
            button("Increment")
                .capture_id(&mut inc_btn)
                .on_click(move |_| count.update(|c| *c += 1)),
            button("Reset")
                .capture_id(&mut reset_btn)
                .on_click(move |_| count.set(0)),
        ))
        .spacing(12.0)
        .padding(20.0),
    );

    assert_eq!(app.drawn_texts(), vec!["Count: 0", "Increment", "Reset"]);
    assert_eq!(app.frames_rendered(), 1);

    app.click(inc_btn);
    assert_eq!(count.get(), 1);
    assert_eq!(app.drawn_texts(), vec!["Count: 1", "Increment", "Reset"]);

    app.click(reset_btn);
    assert_eq!(count.get(), 0);
    assert_eq!(app.drawn_texts(), vec!["Count: 0", "Increment", "Reset"]);
}

#[test]
fn border_insets_child_by_padding_and_stroke() {
    let mut inner_id = NodeId::default();
    let app = TestHarness::new(
        border(label("Inside").capture_id(&mut inner_id))
            .padding(Insets::uniform(10.0))
            .border_color(Theme::LIGHT.border)
            .border_width(2.0),
    )
    .with_size(200.0, 100.0);

    let b = app.bounds_of(inner_id);
    assert_eq!(b.x0, 12.0);
    assert_eq!(b.y0, 12.0);
    assert_eq!(b.width(), 176.0);
    assert_eq!(b.height(), 76.0);
}

#[test]
fn dock_panel_docks_edges_and_fills_last_child() {
    let mut top_id = NodeId::default();
    let mut bottom_id = NodeId::default();
    let mut left_id = NodeId::default();
    let mut center_id = NodeId::default();

    let app = TestHarness::new(
        dock_panel((
            border(label("Top")).capture_id(&mut top_id).dock_top(),
            border(label("Bottom")).capture_id(&mut bottom_id).dock_bottom(),
            border(label("Left")).capture_id(&mut left_id).dock_left(),
            border(label("Center")).capture_id(&mut center_id),
        ))
        .spacing(4.0),
    )
    .with_size(400.0, 300.0);

    let top = app.bounds_of(top_id);
    let bottom = app.bounds_of(bottom_id);
    let left = app.bounds_of(left_id);
    let center = app.bounds_of(center_id);

    assert_eq!(top.y0, 0.0);
    assert_eq!(top.width(), 400.0);
    assert_eq!(bottom.y1, 300.0);
    assert_eq!(bottom.width(), 400.0);
    assert_eq!(left.x0, 0.0);
    assert_eq!(left.y0, top.y1 + 4.0);
    assert_eq!(left.y1, bottom.y0 - 4.0);
    assert_eq!(center.x0, left.x1 + 4.0);
    assert_eq!(center.x1, 400.0);
    assert_eq!(center.y0, top.y1 + 4.0);
    assert_eq!(center.y1, bottom.y0 - 4.0);
}

#[test]
fn grid_resolves_px_auto_star_and_spans() {
    let mut a = NodeId::default();
    let mut b = NodeId::default();
    let mut c = NodeId::default();
    let mut span = NodeId::default();

    let app = TestHarness::new(
        grid((
            border(label("A")).capture_id(&mut a).grid_cell(0, 0),
            border(label("B")).capture_id(&mut b).grid_cell(0, 1),
            border(label("C")).capture_id(&mut c).grid_cell(0, 2),
            border(label("Span"))
                .capture_id(&mut span)
                .grid_cell(1, 0)
                .col_span(3),
        ))
        .rows([GridLength::Px(50.0), GridLength::STAR])
        .columns([
            GridLength::Px(100.0),
            GridLength::Star(1.0),
            GridLength::Star(2.0),
        ])
        .col_spacing(10.0)
        .row_spacing(10.0),
    )
    .with_size(420.0, 200.0);

    // 420 - 20 (gaps) - 100 (px) = 300 remaining -> 1*: 100, 2*: 200
    assert_eq!(app.bounds_of(a), Rect::new(0.0, 0.0, 100.0, 50.0));
    assert_eq!(app.bounds_of(b), Rect::new(110.0, 0.0, 210.0, 50.0));
    assert_eq!(app.bounds_of(c), Rect::new(220.0, 0.0, 420.0, 50.0));
    assert_eq!(app.bounds_of(span), Rect::new(0.0, 60.0, 420.0, 200.0));
}

#[test]
fn wrap_panel_wraps_children_onto_second_row() {
    let mut b1 = NodeId::default();
    let mut b2 = NodeId::default();
    let mut b3 = NodeId::default();

    let app = TestHarness::new(
        wrap_panel((
            button("Button One").capture_id(&mut b1),
            button("Button Two").capture_id(&mut b2),
            button("Button Three").capture_id(&mut b3),
        ))
        .spacing(8.0),
    )
    .with_size(270.0, 200.0);

    let r1 = app.bounds_of(b1);
    let r2 = app.bounds_of(b2);
    let r3 = app.bounds_of(b3);

    assert_eq!(r1.y0, r2.y0);
    assert!(r2.x0 > r1.x1);
    assert!(r3.y0 > r1.y1, "third button should wrap to next row");
    assert_eq!(r3.x0, r1.x0);
}

#[test]
fn scroll_viewer_scrolls_clamps_and_clips_hits() {
    let mut sv_id = NodeId::default();
    let mut first_btn = NodeId::default();
    let mut last_btn = NodeId::default();
    let last_clicks = RwSignal::new(0);

    let mut app = TestHarness::new(
        scroll_viewer(
            vstack((
                button("Item 1").capture_id(&mut first_btn),
                button("Item 2"),
                button("Item 3"),
                button("Item 4"),
                button("Item 5"),
                button("Item 6")
                    .capture_id(&mut last_btn)
                    .on_click(move |_| last_clicks.update(|c| *c += 1)),
            ))
            .spacing(12.0),
        )
        .scroll_step(40.0)
        .capture_id(&mut sv_id),
    )
    .with_size(200.0, 100.0);

    let initial_first_y = app.bounds_of(first_btn).y0;
    let initial_last_y = app.bounds_of(last_btn).y0;
    assert!(initial_last_y > 100.0, "last button should start below viewport");

    // Scrolling down (negative delta_y) moves content up.
    app.wheel_at(Point::new(50.0, 50.0), 0.0, -5.0);
    let scrolled_first_y = app.bounds_of(first_btn).y0;
    let scrolled_last_y = app.bounds_of(last_btn).y0;
    assert!(scrolled_first_y < initial_first_y);
    assert!(scrolled_last_y < 100.0, "last button should now be visible");

    app.click(last_btn);
    assert_eq!(last_clicks.get(), 1);

    // Scrolling way back up clamps at 0.
    app.wheel_at(Point::new(50.0, 50.0), 0.0, 100.0);
    assert_eq!(app.bounds_of(first_btn).y0, 0.0);
}

#[test]
fn tab_and_shift_tab_cycle_focus_skipping_disabled_and_enter_activates() {
    let mut b1 = NodeId::default();
    let mut b2_disabled = NodeId::default();
    let mut b3 = NodeId::default();
    let b1_clicks = RwSignal::new(0);
    let b3_clicks = RwSignal::new(0);

    let mut app = TestHarness::new(vstack((
        button("First")
            .capture_id(&mut b1)
            .on_click(move |_| b1_clicks.update(|c| *c += 1)),
        button("Disabled")
            .disabled(true)
            .capture_id(&mut b2_disabled),
        button("Third")
            .capture_id(&mut b3)
            .on_click(move |_| b3_clicks.update(|c| *c += 1)),
    )));

    assert_eq!(app.focused(), None);

    // Tab -> First
    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(b1));

    // Enter activates First
    app.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(b1_clicks.get(), 1);

    // Tab skips Disabled -> Third
    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(b3));

    // Space activates Third
    app.press_key(Key::Space, Modifiers::empty());
    assert_eq!(b3_clicks.get(), 1);

    // Shift+Tab -> back to First
    app.press_key(Key::Tab, Modifiers::SHIFT);
    assert_eq!(app.focused(), Some(b1));
}

#[test]
fn checkbox_and_toggle_switch_toggle_on_click_and_space() {
    let checked = RwSignal::new(false);
    let toggled = RwSignal::new(false);
    let mut cb = NodeId::default();
    let mut tg = NodeId::default();

    let mut app = TestHarness::new(
        vstack((
            checkbox("Agree", checked).capture_id(&mut cb),
            toggle_switch("Dark mode", toggled).capture_id(&mut tg),
        ))
        .spacing(8.0),
    );

    app.click(cb);
    assert!(checked.get());
    app.press_key(Key::Space, Modifiers::empty());
    assert!(!checked.get());

    app.click(tg);
    assert!(toggled.get());
    app.press_key(Key::Space, Modifiers::empty());
    assert!(!toggled.get());
}

#[test]
fn radio_buttons_update_shared_enum_signal() {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Plan {
        Free,
        Pro,
    }
    let plan = RwSignal::new(Plan::Free);
    let mut free_id = NodeId::default();
    let mut pro_id = NodeId::default();

    let mut app = TestHarness::new(
        vstack((
            radio_button("Free", Plan::Free, plan).capture_id(&mut free_id),
            radio_button("Pro", Plan::Pro, plan).capture_id(&mut pro_id),
        ))
        .spacing(8.0),
    );

    assert_eq!(plan.get(), Plan::Free);
    app.click(pro_id);
    assert_eq!(plan.get(), Plan::Pro);
    app.click(free_id);
    assert_eq!(plan.get(), Plan::Free);
}

#[test]
fn slider_drag_keyboard_and_progress_bar_sync() {
    let val = RwSignal::new(25.0);
    let mut sl_id = NodeId::default();
    let mut pb_id = NodeId::default();

    let mut app = TestHarness::new(
        vstack((
            slider(val, 0.0, 100.0)
                .step(5.0)
                .width(200.0)
                .capture_id(&mut sl_id),
            progress_bar(val).max(100.0).width(200.0).capture_id(&mut pb_id),
        ))
        .spacing(8.0),
    );

    let b = app.bounds_of(sl_id);
    // Drag from center to right edge (even slightly past bounds to verify pointer capture).
    app.drag(b.center(), Point::new(b.x1 + 20.0, b.center().y));
    assert_eq!(val.get(), 100.0);

    // Left arrow steps down by 5.
    app.press_key(Key::Left, Modifiers::empty());
    assert_eq!(val.get(), 95.0);

    // Home jumps to min.
    app.press_key(Key::Home, Modifiers::empty());
    assert_eq!(val.get(), 0.0);
}

#[test]
fn textbox_typing_caret_selection_and_clipboard_roundtrip() {
    let text = RwSignal::new("Hello".to_owned());
    let mut tb_id = NodeId::default();

    let mut app = TestHarness::new(
        vstack((text_box(text).placeholder("Type here...").capture_id(&mut tb_id),))
            .padding(10.0),
    );

    // Focus via Tab (caret starts at end of "Hello").
    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(tb_id));

    app.type_text(" sagui");
    assert_eq!(text.get(), "Hello sagui");

    // Backspace deletes last char.
    app.press_key(Key::Backspace, Modifiers::empty());
    assert_eq!(text.get(), "Hello sagu");

    // Select all + Copy + Replace + Paste.
    app.press_key(Key::Char('a'), Modifiers::CTRL);
    app.press_key(Key::Char('c'), Modifiers::CTRL);
    assert_eq!(app.clipboard_text().as_deref(), Some("Hello sagu"));

    app.type_text("Hi ");
    assert_eq!(text.get(), "Hi ");

    app.press_key(Key::Char('v'), Modifiers::CTRL);
    assert_eq!(text.get(), "Hi Hello sagu");
}

#[test]
fn hstack_center_alignment_vertically_centers_shorter_children() {
    let mut tall = NodeId::default();
    let mut short = NodeId::default();

    let app = TestHarness::new(
        hstack((
            button("Tall").capture_id(&mut tall),
            progress_bar(RwSignal::new(50.0))
                .height(10.0)
                .capture_id(&mut short),
        ))
        .align(Alignment::Center)
        .spacing(8.0),
    )
    .with_size(300.0, 60.0);

    let tb = app.bounds_of(tall);
    let sb = app.bounds_of(short);
    assert!((tb.center().y - sb.center().y).abs() < 0.5);
}

#[test]
fn tab_control_switches_active_panel_and_renders_only_selected() {
    let active = RwSignal::new(0usize);
    let mut tc_id = NodeId::default();

    let mut app = TestHarness::new(
        tab_control(
            active,
            vec![
                tab_item("First", label("Page One")),
                tab_item("Second", label("Page Two")),
            ],
        )
        .capture_id(&mut tc_id),
    )
    .with_size(400.0, 200.0);

    assert!(app.drawn_texts().contains(&"Page One"));
    assert!(!app.drawn_texts().contains(&"Page Two"));

    // Focus TabControl and press Right arrow to switch to Second tab.
    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(tc_id));
    app.press_key(Key::Right, Modifiers::empty());

    assert_eq!(active.get(), 1);
    assert!(!app.drawn_texts().contains(&"Page One"));
    assert!(app.drawn_texts().contains(&"Page Two"));
}

#[test]
fn combo_box_opens_popup_selects_item_and_dismisses_on_escape() {
    let selected = RwSignal::new(0usize);
    let mut cb_id = NodeId::default();

    let mut app = TestHarness::new(
        vstack((combo_box(
            selected,
            vec!["Light".into(), "Dark".into(), "System".into()],
        )
        .capture_id(&mut cb_id),))
        .padding(16.0),
    )
    .with_size(300.0, 240.0);

    assert!(!app.has_open_popups());
    app.click(cb_id);
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"Dark"));

    // Escape dismisses without changing selection.
    app.press_key(Key::Escape, Modifiers::empty());
    assert!(!app.has_open_popups());
    assert_eq!(selected.get(), 0);

    // Open again and click the second item ("Dark").
    app.click(cb_id);
    let cb_bounds = app.bounds_of(cb_id);
    // Popup opens at y1 + 2.0, top padding 4.0, item 0 is 28px, item 1 center is +4 + 28 + 14.
    app.click_at(Point::new(cb_bounds.x0 + 40.0, cb_bounds.y1 + 2.0 + 4.0 + 28.0 + 14.0));
    assert_eq!(selected.get(), 1);
    assert!(!app.has_open_popups());
}

#[test]
fn context_menu_opens_on_right_click_and_executes_action() {
    let ran = RwSignal::new(0);
    let mut target_id = NodeId::default();

    let mut app = TestHarness::new(context_menu(
        border(label("Right click me"))
            .padding(Insets::uniform(20.0))
            .capture_id(&mut target_id),
        vec![
            MenuItem::action("Ping", move |_| ran.update(|c| *c += 1)),
            MenuItem::separator(),
            MenuItem::disabled("Disabled"),
        ],
    ))
    .with_size(300.0, 200.0);

    app.right_click_at(Point::new(30.0, 30.0));
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"Ping"));

    // Click first menu item ("Ping").
    app.click_at(Point::new(50.0, 30.0 + 4.0 + 14.0));
    assert_eq!(ran.get(), 1);
    assert!(!app.has_open_popups());
}

#[test]
fn menu_bar_opens_dropdown_and_triggers_item() {
    let saved = RwSignal::new(false);
    let mut bar_id = NodeId::default();

    let mut app = TestHarness::new(dock_panel((
        menu_bar(vec![(
            "File",
            vec![MenuItem::action("Save", move |_| saved.set(true))],
        )])
        .capture_id(&mut bar_id)
        .dock_top(),
        label("Body"),
    )))
    .with_size(400.0, 200.0);

    let b = app.bounds_of(bar_id);
    app.click_at(Point::new(b.x0 + 20.0, b.center().y));
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"Save"));

    app.click_at(Point::new(b.x0 + 24.0, b.y1 + 2.0 + 4.0 + 14.0));
    assert!(saved.get());
    assert!(!app.has_open_popups());
}

#[test]
fn tray_click_disambiguator_suppresses_single_click_on_double_click() {
    let mut d = TrayClickDisambiguator::new();

    // Single click flow: release arms timer, elapsed fires single click.
    assert!(d.on_primary_release());
    assert!(d.on_double_click_time_elapsed());
    assert!(!d.on_double_click_time_elapsed());

    // Double click flow: first release arms timer, double-click cancels it and suppresses second release.
    assert!(d.on_primary_release());
    d.on_primary_double_click();
    assert!(!d.on_primary_release());
    assert!(!d.on_double_click_time_elapsed());
}

#[test]
fn reactive_theme_switching_updates_paint_colors() {
    let theme = RwSignal::new(Theme::LIGHT);
    let mut app = TestHarness::new(card(label("Themed"))).bind_theme(theme);

    let has_color = |cmds: &[RenderCommand], target: Color| {
        cmds.iter().any(|c| match c {
            RenderCommand::DrawText { color, .. } => *color == target,
            _ => false,
        })
    };

    assert!(has_color(app.commands(), Theme::LIGHT.text));
    theme.set(Theme::DARK);
    app.pump_frame();
    assert!(has_color(app.commands(), Theme::DARK.text));
}

#[test]
fn multiline_textbox_enter_arrows_backspace_and_clipboard() {
    let text = RwSignal::new("Line1".to_owned());
    let mut ml_id = NodeId::default();

    let mut app = TestHarness::new(
        vstack((multi_line_text_box(text).capture_id(&mut ml_id),)).padding(10.0),
    );

    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(ml_id));

    app.press_key(Key::Enter, Modifiers::empty());
    app.type_text("Line2");
    assert_eq!(text.get(), "Line1\nLine2");

    // Up arrow moves to Line1, End goes to end of Line1, type "!"
    app.press_key(Key::Up, Modifiers::empty());
    app.press_key(Key::End, Modifiers::empty());
    app.type_text("!");
    assert_eq!(text.get(), "Line1!\nLine2");

    // Backspace removes "!"
    app.press_key(Key::Backspace, Modifiers::empty());
    assert_eq!(text.get(), "Line1\nLine2");
}

#[test]
fn tooltip_shows_on_hover_and_hides_on_leave() {
    let mut btn_id = NodeId::default();
    let mut app = TestHarness::new(
        vstack((tooltip(button("Hover me").capture_id(&mut btn_id), "Helpful tip"),))
            .padding(20.0),
    )
    .with_size(300.0, 200.0);

    assert!(!app.has_open_popups());
    let center = app.center_of(btn_id);
    app.move_to(center);
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"Helpful tip"));

    app.move_to(Point::new(280.0, 180.0));
    assert!(!app.has_open_popups());
}

#[test]
fn popup_menu_opens_nested_submenu_and_runs_action() {
    let ran = RwSignal::new(0);
    let mut bar_id = NodeId::default();

    let mut app = TestHarness::new(dock_panel((
        menu_bar(vec![(
            "File",
            vec![MenuItem::submenu(
                "Export",
                vec![MenuItem::action("PNG", move |_| ran.update(|c| *c += 1))],
            )],
        )])
        .capture_id(&mut bar_id)
        .dock_top(),
        label("Body"),
    )))
    .with_size(500.0, 260.0);

    // Open File menu
    let b = app.bounds_of(bar_id);
    app.click_at(Point::new(b.x0 + 20.0, b.center().y));
    assert!(app.drawn_texts().contains(&"Export"));
    assert!(!app.drawn_texts().contains(&"PNG"));

    // Hover "Export" submenu item to open nested submenu
    app.move_to(Point::new(b.x0 + 30.0, b.y1 + 2.0 + 4.0 + 14.0));
    assert!(app.drawn_texts().contains(&"PNG"));

    // Click "PNG" inside the nested submenu (opens at menu_x1 - 2.0, min_width 150)
    app.click_at(Point::new(b.x0 + 150.0 + 30.0, b.y1 + 2.0 + 4.0 + 14.0));
    assert_eq!(ran.get(), 1);
    assert!(!app.has_open_popups());
}

#[test]
fn list_box_virtualizes_large_list_selects_and_navigates_with_keys() {
    let items = RwSignal::new((0..10_000).map(|i| format!("Row {i}")).collect::<Vec<_>>());
    let selected = RwSignal::new(None::<usize>);
    let mut lb_id = NodeId::default();

    let mut app = TestHarness::new(
        list_box(selected, items)
            .row_height(25.0)
            .size(200.0, 100.0)
            .capture_id(&mut lb_id),
    )
    .with_size(200.0, 100.0);

    // 100px viewport / 25px rows -> should paint only ~5 visible rows, NOT 10,000!
    assert!(
        app.drawn_texts().len() <= 6,
        "expected virtualized paint, got {} rows",
        app.drawn_texts().len()
    );
    assert!(app.drawn_texts().contains(&"Row 0"));

    // Click second row (y = 35 -> Row 1)
    app.click_at(Point::new(40.0, 35.0));
    assert_eq!(selected.get(), Some(1));

    // Down arrow -> Row 2, End -> Row 9999 (scrolled into view)
    app.press_key(Key::Down, Modifiers::empty());
    assert_eq!(selected.get(), Some(2));
    app.press_key(Key::End, Modifiers::empty());
    assert_eq!(selected.get(), Some(9999));
    assert!(app.drawn_texts().contains(&"Row 9999"));
}

#[test]
fn tree_view_expands_collapses_and_navigates_hierarchy() {
    let roots = RwSignal::new(vec![TreeNode::branch(
        "src",
        "src",
        false,
        vec![
            TreeNode::leaf("main", "main.rs"),
            TreeNode::leaf("lib", "lib.rs"),
        ],
    )]);
    let selected = RwSignal::new(None::<String>);
    let mut tv_id = NodeId::default();

    let mut app = TestHarness::new(
        tree_view(selected, roots)
            .size(240.0, 160.0)
            .capture_id(&mut tv_id),
    )
    .with_size(240.0, 160.0);

    // Initially collapsed: children are not rendered.
    assert!(app.drawn_texts().contains(&"src"));
    assert!(!app.drawn_texts().contains(&"main.rs"));

    // Focus via click on label, then Right arrow expands "src".
    app.click_at(Point::new(40.0, 12.0));
    assert_eq!(selected.get().as_deref(), Some("src"));
    app.press_key(Key::Right, Modifiers::empty());
    assert!(app.drawn_texts().contains(&"main.rs"));

    // Down arrow selects first child "main".
    app.press_key(Key::Down, Modifiers::empty());
    assert_eq!(selected.get().as_deref(), Some("main"));

    // Up back to "src" and Left arrow collapses it.
    app.press_key(Key::Up, Modifiers::empty());
    app.press_key(Key::Left, Modifiers::empty());
    assert!(!app.drawn_texts().contains(&"main.rs"));
}

#[test]
fn grid_view_sorts_columns_resizes_headers_and_virtualizes_rows() {
    let rows = RwSignal::new(vec![
        vec!["Charlie".into(), "30".into()],
        vec!["Alice".into(), "100".into()],
        vec!["Bob".into(), "20".into()],
    ]);
    let selected = RwSignal::new(None::<usize>);
    let mut gv_id = NodeId::default();

    let mut app = TestHarness::new(
        grid_view(
            vec![GridColumn::new("Name", 120.0), GridColumn::new("Score", 80.0)],
            rows,
            selected,
        )
        .size(260.0, 160.0)
        .capture_id(&mut gv_id),
    )
    .with_size(260.0, 160.0);

    // Click "Name" header (x=40, y=15) -> sorts ascending (Alice, Bob, Charlie)
    app.click_at(Point::new(40.0, 15.0));
    assert!(app.drawn_texts().contains(&"Name ^"));

    // Click first body row (y=40) -> selects Alice (original index 1)
    app.click_at(Point::new(40.0, 40.0));
    assert_eq!(selected.get(), Some(1));

    // Click "Score" header (x=150, y=15) -> numeric ascending: 20 (Bob, idx 2), 30, 100
    app.click_at(Point::new(150.0, 15.0));
    app.click_at(Point::new(40.0, 40.0));
    assert_eq!(selected.get(), Some(2));

    // Drag first column divider (x=120) right by +40px -> widens Name column
    app.drag(Point::new(120.0, 15.0), Point::new(160.0, 15.0));
    // Clicking at x=145 now hits Name header instead of Score header!
    app.click_at(Point::new(145.0, 15.0));
    assert!(app.drawn_texts().contains(&"Name ^"));
}

#[test]
fn expander_collapses_and_expands_child_visibility_and_height() {
    let open = RwSignal::new(false);
    let mut exp_id = NodeId::default();

    let mut app = TestHarness::new(
        vstack((expander("Details", open, label("Hidden content")).capture_id(&mut exp_id),))
            .padding(10.0),
    )
    .with_size(300.0, 200.0);

    let collapsed_h = app.bounds_of(exp_id).height();
    assert!(!app.drawn_texts().contains(&"Hidden content"));

    // Click header to expand.
    let b = app.bounds_of(exp_id);
    app.click_at(Point::new(b.x0 + 30.0, b.y0 + 15.0));
    assert!(open.get());
    assert!(app.drawn_texts().contains(&"Hidden content"));
    assert!(app.bounds_of(exp_id).height() > collapsed_h);
}

#[test]
fn splitter_drag_resizes_panes_and_clamps_ratio() {
    let ratio = RwSignal::new(0.5);
    let mut left_id = NodeId::default();
    let mut right_id = NodeId::default();

    let mut app = TestHarness::new(
        hsplitter(
            ratio,
            border(label("Left")).capture_id(&mut left_id),
            border(label("Right")).capture_id(&mut right_id),
        )
        .clamp(0.2, 0.8),
    )
    .with_size(406.0, 200.0);

    assert!((app.bounds_of(left_id).width() - 200.0).abs() < 1.0);
    assert!((app.bounds_of(right_id).width() - 200.0).abs() < 1.0);

    // Drag divider (x=203) to far right -> clamps at 0.8 (320px left, 80px right)
    app.drag(Point::new(203.0, 100.0), Point::new(400.0, 100.0));
    assert!((ratio.get() - 0.8).abs() < 0.01);
    assert!((app.bounds_of(left_id).width() - 320.0).abs() < 1.5);
}

#[test]
fn window_drag_area_drags_double_click_maximizes_and_allows_child_buttons() {
    let mut min_btn = NodeId::default();
    let mut close_btn = NodeId::default();

    let mut app = TestHarness::new(dock_panel((
        window_drag_area(
            border(
                dock_panel((
                    hstack((
                        button("-").capture_id(&mut min_btn).on_click(|cx| cx.minimize_window()),
                        button("X").capture_id(&mut close_btn).on_click(|cx| cx.close_window()),
                    ))
                    .spacing(4.0)
                    .dock_right(),
                    label("My Custom Title Bar"),
                )),
            )
            .padding(Insets::uniform(6.0)),
        )
        .dock_top(),
        label("Body"),
    )))
    .with_size(400.0, 200.0);

    // Single-click on empty title bar text -> DragMove
    app.click_at(Point::new(40.0, 18.0));
    assert_eq!(app.take_window_commands(), vec![WindowCommand::DragMove]);

    // Double-click on empty title bar -> ToggleMaximize
    app.double_click_at(Point::new(40.0, 18.0));
    assert_eq!(
        app.take_window_commands(),
        vec![WindowCommand::ToggleMaximize]
    );

    // Clicking child Minimize button -> Minimize (NOT DragMove!)
    app.click(min_btn);
    assert_eq!(app.take_window_commands(), vec![WindowCommand::Minimize]);

    // Clicking child Close button -> Close (NOT DragMove!)
    app.click(close_btn);
    assert_eq!(app.take_window_commands(), vec![WindowCommand::Close]);
}

#[test]
fn popup_menu_safe_triangle_keeps_submenu_open_on_diagonal_move() {
    let mut bar_id = NodeId::default();

    let mut app = TestHarness::new(dock_panel((
        menu_bar(vec![(
            "File",
            vec![
                MenuItem::submenu(
                    "Export",
                    vec![
                        MenuItem::action("PNG", |_| {}),
                        MenuItem::action("SVG", |_| {}),
                        MenuItem::action("PDF", |_| {}),
                    ],
                ),
                MenuItem::action("Quit", |_| {}),
            ],
        )])
        .capture_id(&mut bar_id)
        .dock_top(),
        label("Body"),
    )))
    .with_size(500.0, 260.0);

    let b = app.bounds_of(bar_id);
    let menu_y0 = b.y1 + 2.0;

    // Open File menu and hover "Export" on the left side -> submenu opens
    app.click_at(Point::new(b.x0 + 20.0, b.center().y));
    app.move_to(Point::new(b.x0 + 30.0, menu_y0 + 18.0));
    assert!(app.drawn_texts().contains(&"PDF"));

    // Move diagonally down-right onto "Quit" (inside the safe triangle toward "PDF") -> stays open!
    app.move_to(Point::new(b.x0 + 110.0, menu_y0 + 42.0));
    assert!(
        app.drawn_texts().contains(&"PDF"),
        "safe triangle should keep submenu open during diagonal move"
    );

    // Move straight down onto "Quit" (outside the safe triangle) -> closes submenu!
    app.move_to(Point::new(b.x0 + 30.0, menu_y0 + 42.0));
    assert!(
        !app.drawn_texts().contains(&"PDF"),
        "moving outside the safe triangle should close submenu"
    );
}

#[test]
fn retained_paint_cache_skips_unchanged_siblings() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use sagui_core::geometry::{BoxConstraints, Size};
    use sagui_core::render::PaintCx;
    use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};

    struct CountingBox {
        paints: Arc<AtomicUsize>,
        label: &'static str,
        signal: Option<RwSignal<i32>>,
        last_val: i32,
    }

    impl Widget for CountingBox {
        fn measure(
            &mut self,
            _cx: &mut TreeLayoutCx<'_>,
            _children: &[NodeId],
            bc: BoxConstraints,
        ) -> Size {
            bc.constrain(Size::new(80.0, 30.0))
        }
        fn update_reactive(
            &mut self,
        ) -> (bool, sagui_core::reactive::FxHashSet<sagui_core::id::SignalId>) {
            if let Some(sig) = self.signal {
                let (val, deps) = sagui_core::reactive::track_reads(|| sig.get());
                let changed = val != self.last_val;
                self.last_val = val;
                (changed, deps)
            } else {
                (false, Default::default())
            }
        }
        fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _flags: NodeFlags) {
            self.paints.fetch_add(1, Ordering::SeqCst);
            cx.fill_rect(bounds, Color::rgb(50, 100, 200));
            cx.draw_text(self.label, bounds.origin(), 12.0, Color::WHITE);
        }
    }

    struct CountingView {
        paints: Arc<AtomicUsize>,
        label: &'static str,
        signal: Option<RwSignal<i32>>,
    }

    impl View for CountingView {
        fn build(self, tree: &mut UiTree) -> NodeId {
            tree.insert_widget(
                CountingBox {
                    paints: self.paints,
                    label: self.label,
                    signal: self.signal,
                    last_val: 0,
                },
                Default::default(),
            )
        }
    }

    let sig = RwSignal::new(0);
    let paints_a = Arc::new(AtomicUsize::new(0));
    let paints_b = Arc::new(AtomicUsize::new(0));

    let mut app = TestHarness::new(
        hstack((
            CountingView {
                paints: paints_a.clone(),
                label: "A",
                signal: Some(sig),
            },
            CountingView {
                paints: paints_b.clone(),
                label: "B",
                signal: None,
            },
        ))
        .spacing(20.0),
    )
    .with_size(300.0, 100.0);

    // Initial paint painted both A and B.
    let initial_a = paints_a.load(Ordering::SeqCst);
    let initial_b = paints_b.load(Ordering::SeqCst);
    assert!(initial_a >= 1 && initial_b >= 1);

    // Updating `sig` invalidates only A; B's cached RenderList must be reused without calling paint().
    sig.set(1);
    app.pump_frame();

    assert_eq!(paints_a.load(Ordering::SeqCst), initial_a + 1);
    assert_eq!(
        paints_b.load(Ordering::SeqCst),
        initial_b,
        "unchanged sibling B should reuse its cached RenderList"
    );
    // Both A and B still appear in the replayed frame!
    assert!(app.drawn_texts().contains(&"A"));
    assert!(app.drawn_texts().contains(&"B"));
}

#[test]
fn dirty_region_tracks_only_invalidated_widget() {
    let mut btn_a = NodeId::default();
    let mut btn_b = NodeId::default();

    let mut app = TestHarness::new(
        hstack((
            button("Left").capture_id(&mut btn_a),
            button("Right").capture_id(&mut btn_b),
        ))
        .spacing(120.0)
        .padding(20.0),
    )
    .with_size(400.0, 120.0);

    // Drain initial full-frame dirty state.
    let _ = app.tree.take_dirty_region();

    // Hover only button A.
    let center_a = app.center_of(btn_a);
    let bounds_a = app.bounds_of(btn_a);
    let bounds_b = app.bounds_of(btn_b);
    app.move_to(center_a);

    let dirty = app
        .tree
        .take_dirty_region()
        .expect("hovering button A should produce a bounded dirty rect, not full repaint");

    assert!(
        dirty.x0 <= bounds_a.x0 && dirty.y0 <= bounds_a.y0 && dirty.x1 >= bounds_a.x1 && dirty.y1 >= bounds_a.y1,
        "dirty rect {dirty:?} should cover button A {bounds_a:?}"
    );
    assert!(
        dirty.x1 < bounds_b.x0,
        "dirty rect {dirty:?} should not include untouched button B {bounds_b:?}"
    );
}

#[test]
fn listbox_scrollbar_drags_without_selecting_underlying_row() {
    let items = RwSignal::new((0..500).map(|i| format!("Row {i}")).collect::<Vec<_>>());
    let selected = RwSignal::new(None::<usize>);
    let mut lb_id = NodeId::default();

    let mut app = TestHarness::new(
        list_box(selected, items)
            .row_height(25.0)
            .size(200.0, 100.0)
            .capture_id(&mut lb_id),
    )
    .with_size(200.0, 100.0);

    assert!(app.drawn_texts().contains(&"Row 0"));
    assert_eq!(selected.get(), None);

    // Drag the scrollbar thumb near the right edge (x=195) from top (y=10) to bottom (y=90).
    app.drag(Point::new(195.0, 10.0), Point::new(195.0, 90.0));

    // Must NOT have selected the row underneath the scrollbar!
    assert_eq!(selected.get(), None);
    // Must have scrolled near the end of the 500-item list!
    assert!(
        !app.drawn_texts().contains(&"Row 0"),
        "expected list to scroll away from Row 0, got {:?}",
        app.drawn_texts()
    );
    assert!(
        app.drawn_texts().contains(&"Row 499"),
        "expected dragging scrollbar to bottom to reach Row 499, got {:?}",
        app.drawn_texts()
    );
}

#[cfg(feature = "a11y")]
#[test]
fn accessibility_tree_exposes_roles_labels_and_executes_uia_actions() {
    use sagui_core::accesskit::{Action, ActionData, ActionRequest, Role, Toggled};
    use sagui_core::tree::node_id_to_a11y;

    let clicks = RwSignal::new(0);
    let checked = RwSignal::new(false);
    let text = RwSignal::new("initial".to_owned());
    let num = RwSignal::new(10.0);

    let mut btn_id = NodeId::default();
    let mut chk_id = NodeId::default();
    let mut tb_id = NodeId::default();
    let mut num_id = NodeId::default();

    let mut app = TestHarness::new(
        vstack((
            button("Submit")
                .on_click(move |_| clicks.update(|c| *c += 1))
                .capture_id(&mut btn_id),
            checkbox("Accept terms", checked).capture_id(&mut chk_id),
            text_box(text).capture_id(&mut tb_id),
            numeric_up_down(num).range(0.0, 50.0).step(5.0).capture_id(&mut num_id),
        ))
        .spacing(8.0),
    )
    .with_size(400.0, 260.0);

    let update = app.accessibility_tree();
    let find = |id: NodeId| {
        let a11y_id = node_id_to_a11y(id);
        update
            .nodes
            .iter()
            .find(|(nid, _)| *nid == a11y_id)
            .map(|(_, n)| n)
            .expect("node missing from accessibility tree")
    };

    assert_eq!(find(btn_id).role(), Role::Button);
    assert_eq!(find(btn_id).label(), Some("Submit"));
    assert_eq!(find(chk_id).role(), Role::CheckBox);
    assert_eq!(find(chk_id).toggled(), Some(Toggled::False));
    assert_eq!(find(tb_id).role(), Role::TextInput);
    assert_eq!(find(tb_id).value(), Some("initial"));
    assert_eq!(find(num_id).role(), Role::SpinButton);
    assert_eq!(find(num_id).numeric_value(), Some(10.0));

    // Drive every control programmatically via accesskit ActionRequests (just like Windows UIA!).
    app.perform_accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: sagui_core::accesskit::TreeId::ROOT,
        target_node: node_id_to_a11y(btn_id),
        data: None,
    });
    app.perform_accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: sagui_core::accesskit::TreeId::ROOT,
        target_node: node_id_to_a11y(chk_id),
        data: None,
    });
    app.perform_accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: sagui_core::accesskit::TreeId::ROOT,
        target_node: node_id_to_a11y(tb_id),
        data: Some(ActionData::Value("from UIA".into())),
    });
    app.perform_accessibility_action(ActionRequest {
        action: Action::Increment,
        target_tree: sagui_core::accesskit::TreeId::ROOT,
        target_node: node_id_to_a11y(num_id),
        data: None,
    });

    assert_eq!(clicks.get(), 1);
    assert!(checked.get());
    assert_eq!(text.get(), "from UIA");
    assert_eq!(num.get(), 15.0);
}

#[test]
fn toggle_switch_animates_smoothly_with_virtual_clock() {
    let on = RwSignal::new(false);
    let mut toggle_id = NodeId::default();

    let mut app = TestHarness::new(toggle_switch("Animated", on).capture_id(&mut toggle_id))
        .with_size(240.0, 60.0);

    let knob_x = |app: &TestHarness| -> f64 {
        // The white circular knob is the FillRoundedRect with Color::WHITE.
        app.commands()
            .iter()
            .find_map(|cmd| match cmd {
                RenderCommand::FillRoundedRect {
                    rect,
                    brush: sagui_core::color::Brush::Solid(c),
                } if *c == Color::WHITE => Some(rect.rect().x0),
                _ => None,
            })
            .expect("toggle knob rect")
    };

    let x_off = knob_x(&app);
    app.click_at(app.center_of(toggle_id));
    assert!(on.get());

    // Advance 0ms (starts animation), then 50ms (mid-flight), then 200ms (completed).
    app.advance_time(Duration::from_millis(0));
    app.advance_time(Duration::from_millis(50));
    let x_mid = knob_x(&app);
    app.advance_time(Duration::from_millis(200));
    let x_on = knob_x(&app);

    assert!(
        x_mid > x_off && x_mid < x_on,
        "expected mid-flight knob position ({x_mid}) strictly between off ({x_off}) and on ({x_on})"
    );
}

#[test]
fn numeric_up_down_steps_clamps_and_handles_keys() {
    let val = RwSignal::new(10.0);
    let mut id = NodeId::default();

    let mut app = TestHarness::new(
        numeric_up_down(val)
            .range(0.0, 20.0)
            .step(2.5)
            .decimals(1)
            .capture_id(&mut id),
    )
    .with_size(200.0, 60.0);

    assert!(app.drawn_texts().contains(&"10.0"));
    let b = app.bounds_of(id);

    // Click '+' stepper (top-right)
    app.click_at(Point::new(b.x1 - 10.0, b.y0 + 6.0));
    assert_eq!(val.get(), 12.5);
    assert!(app.drawn_texts().contains(&"12.5"));

    // Press Up -> 15.0, End -> 20.0, Home -> 0.0
    app.press_key(Key::Up, Modifiers::empty());
    assert_eq!(val.get(), 15.0);
    app.press_key(Key::End, Modifiers::empty());
    assert_eq!(val.get(), 20.0);
    app.press_key(Key::Home, Modifiers::empty());
    assert_eq!(val.get(), 0.0);
}

#[test]
fn date_picker_opens_calendar_and_selects_date() {
    let date = RwSignal::new(SimpleDate::new(2026, 12, 1));
    let mut id = NodeId::default();

    let mut app = TestHarness::new(vstack((date_picker(date).capture_id(&mut id),)).padding(10.0))
        .with_size(320.0, 320.0);

    assert!(app.drawn_texts().contains(&"2026-12-01"));
    app.click_at(app.center_of(id));
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"December 2026"));

    // Grid starts at x = b.x0 + 10, y = popup_y0 + 10 + 28 + 20 = popup_y0 + 58.
    let b = app.bounds_of(id);
    let popup_y0 = b.y1 + 4.0;
    app.click_at(Point::new(b.x0 + 10.0 + 3.5 * 28.0, popup_y0 + 58.0 + 2.5 * 28.0));
    assert!(!app.has_open_popups());
    assert_ne!(date.get().day, 1);
    assert_eq!(date.get().year, 2026);
    assert_eq!(date.get().month, 12);
}

#[test]
fn color_picker_opens_popup_and_selects_preset_color() {
    let color = RwSignal::new(Color::rgb(37, 99, 235));
    let mut id = NodeId::default();

    let mut app = TestHarness::new(vstack((color_picker(color).capture_id(&mut id),)).padding(10.0))
        .with_size(320.0, 320.0);

    assert!(app.drawn_texts().contains(&"#2563EB"));
    app.click_at(app.center_of(id));
    assert!(app.has_open_popups());

    // Click second preset swatch (red: rgb(220, 38, 38)) at the bottom of the popup.
    let b = app.bounds_of(id);
    let popup_y0 = b.y1 + 4.0;
    let presets_y = popup_y0 + 10.0 + 160.0 + 8.0 + 16.0 + 8.0 + 10.0;
    let sw = (160.0 - 7.0 * 4.0) / 8.0;
    app.click_at(Point::new(b.x0 + 10.0 + 1.0 * (sw + 4.0) + sw * 0.5, presets_y));
    assert_eq!(color.get(), Color::rgb(220, 38, 38));
    assert!(app.drawn_texts().contains(&"#DC2626"));
}

#[test]
fn label_bold_monospace_and_custom_font_family_emit_font_spec() {
    use sagui_core::style::{FontFamily, FontWeight};

    let app = TestHarness::new(vstack((
        label("Bold Heading").bold(),
        label("code_snippet()").monospace(),
        label("Custom").font_family("Georgia"),
    )))
    .with_size(300.0, 120.0);

    let find_font = |needle: &str| {
        app.commands()
            .iter()
            .find_map(|cmd| match cmd {
                RenderCommand::DrawText { text, font, .. } if text == needle => Some(font.clone()),
                _ => None,
            })
            .expect("drawn label missing")
    };

    assert_eq!(find_font("Bold Heading").weight, FontWeight::Bold);
    assert_eq!(find_font("code_snippet()").family, FontFamily::Monospace);
    assert_eq!(find_font("Custom").family, FontFamily::named("Georgia"));
}

#[test]
fn textbox_right_click_context_menu_copies_and_pastes() {
    let text = RwSignal::new("Hello".to_owned());
    let mut tb_id = NodeId::default();

    let mut app = TestHarness::new(vstack((text_box(text).width(220.0).capture_id(&mut tb_id),)).padding(20.0))
        .with_size(360.0, 220.0);

    // Focus, select all (Ctrl+A), then right-click to open Cut/Copy/Paste menu.
    let center = app.center_of(tb_id);
    app.click_at(center);
    app.press_key(Key::Char('a'), Modifiers::CTRL);
    app.right_click_at(center);

    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"Cut"));
    assert!(app.drawn_texts().contains(&"Copy"));
    assert!(app.drawn_texts().contains(&"Paste"));

    // Click "Copy" (second item: menu opens at `center`, padding 4px, item_h 28px -> y = center.y + 4 + 28 + 14)
    app.click_at(Point::new(center.x + 30.0, center.y + 4.0 + 28.0 + 14.0));
    assert_eq!(app.clipboard_text().as_deref(), Some("Hello"));
    assert!(!app.has_open_popups());

    // Set clipboard to "World", right-click again, and click "Paste" (third item -> y = center.y + 4 + 56 + 14)
    app.set_clipboard_text("World");
    app.right_click_at(center);
    app.click_at(Point::new(center.x + 30.0, center.y + 4.0 + 56.0 + 14.0));
    assert_eq!(text.get(), "World");
}

#[test]
fn textbox_undo_and_redo_ctrl_z_ctrl_y() {
    let text = RwSignal::new("A".to_owned());
    let mut tb_id = NodeId::default();

    let mut app = TestHarness::new(vstack((text_box(text).width(220.0).capture_id(&mut tb_id),)))
        .with_size(300.0, 100.0);

    app.click_at(app.center_of(tb_id));
    app.press_key(Key::End, Modifiers::empty());
    app.type_text("B");
    app.type_text("C");
    assert_eq!(text.get(), "ABC");

    app.press_key(Key::Char('z'), Modifiers::CTRL);
    assert_eq!(text.get(), "AB");
    app.press_key(Key::Char('z'), Modifiers::CTRL);
    assert_eq!(text.get(), "A");

    app.press_key(Key::Char('y'), Modifiers::CTRL);
    assert_eq!(text.get(), "AB");
    app.press_key(Key::Char('z'), Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(text.get(), "ABC");
}

#[test]
fn password_box_masks_and_toggles_visibility() {
    let secret = RwSignal::new("hunter2".to_owned());
    let mut pw_id = NodeId::default();

    let mut app = TestHarness::new(vstack((password_box(secret)
        .width(220.0)
        .capture_id(&mut pw_id),)))
    .with_size(300.0, 100.0);

    assert!(app.drawn_texts().contains(&"•••••••"));
    assert!(!app.drawn_texts().contains(&"hunter2"));

    // Click Show toggle near the right edge of the PasswordBox.
    let b = app.bounds_of(pw_id);
    app.click_at(Point::new(b.x1 - 20.0, b.y0 + b.height() * 0.5));
    assert!(app.drawn_texts().contains(&"hunter2"));
    assert!(app.drawn_texts().contains(&"Hide"));
}

#[test]
fn image_and_canvas_emit_2d_primitives() {
    use sagui_core::render::ImageData;

    let img = ImageData::from_rgba(2, 2, vec![255; 16]);
    let app = TestHarness::new(hstack((
        image_view(img).size(40.0, 40.0),
        canvas(120.0, 60.0, |cx, bounds| {
            cx.draw_line(
                Point::new(bounds.x0, bounds.y0),
                Point::new(bounds.x1, bounds.y1),
                Color::rgb(220, 38, 38),
                2.0,
            );
            cx.fill_circle(
                Point::new(bounds.x0 + 20.0, bounds.y0 + 20.0),
                8.0,
                Color::rgb(37, 99, 235),
            );
            cx.stroke_circle(
                Point::new(bounds.x0 + 50.0, bounds.y0 + 20.0),
                10.0,
                Color::rgb(22, 163, 74),
                1.5,
            );
        }),
    )))
    .with_size(240.0, 100.0);

    let cmds = app.commands();
    assert!(cmds.iter().any(|c| matches!(c, RenderCommand::DrawImage { .. })));
    assert!(cmds.iter().any(|c| matches!(c, RenderCommand::DrawLine { .. })));
    assert!(cmds.iter().any(|c| matches!(c, RenderCommand::FillCircle { .. })));
    assert!(cmds.iter().any(|c| matches!(c, RenderCommand::StrokeCircle { .. })));
}

#[test]
fn separator_group_box_toggle_button_and_segmented_control() {
    let latched = RwSignal::new(false);
    let seg = RwSignal::new(0usize);
    let mut tb_id = NodeId::default();
    let mut seg_id = NodeId::default();

    let mut app = TestHarness::new(group_box(
        "Formatting",
        vstack((
            toggle_button("Bold", latched).capture_id(&mut tb_id),
            hseparator(),
            segmented_control(seg, ["Day", "Week", "Month"]).capture_id(&mut seg_id),
        ))
        .spacing(8.0),
    ))
    .with_size(320.0, 180.0);

    assert!(app.drawn_texts().contains(&"Formatting"));
    app.click_at(app.center_of(tb_id));
    assert!(latched.get());

    // Click near the right side of SegmentedControl ("Month")
    let sb = app.bounds_of(seg_id);
    app.click_at(Point::new(sb.x1 - 16.0, sb.y0 + sb.height() * 0.5));
    assert_eq!(seg.get(), 2);
}

#[test]
fn progress_ring_animates_with_virtual_clock() {
    let active = RwSignal::new(true);
    let mut app = TestHarness::new(progress_ring().size(32.0).active(active)).with_size(80.0, 80.0);

    app.advance_time(Duration::from_millis(200));
    assert!(
        app.commands()
            .iter()
            .any(|c| matches!(c, RenderCommand::FillCircle { .. }))
    );

    active.set(false);
    app.advance_time(Duration::from_millis(200));
    assert!(
        !app.commands()
            .iter()
            .any(|c| matches!(c, RenderCommand::FillCircle { .. }))
    );
}

#[test]
fn toast_host_displays_and_dismisses_on_click() {
    let msg: RwSignal<Option<String>> = RwSignal::new(Some("Saved!".into()));
    let mut app = TestHarness::new(toast_host(msg, label("Main Body"))).with_size(360.0, 200.0);

    assert!(app.drawn_texts().contains(&"Saved!"));
    // Toast is anchored bottom-right (margin 16px). Click near (300, 165).
    app.click_at(Point::new(300.0, 165.0));
    assert_eq!(msg.get(), None);
    assert!(!app.drawn_texts().contains(&"Saved!"));
}

#[test]
fn drop_down_button_and_split_button_actions_and_popups() {
    let primary_clicks = RwSignal::new(0usize);
    let menu_clicks = RwSignal::new(0usize);
    let mut dd_id = NodeId::default();
    let mut sb_id = NodeId::default();

    let mut app = TestHarness::new(
        hstack((
            drop_down_button(
                "Export",
                vec![MenuItem::action("PNG", move |_| {
                    menu_clicks.update(|c| *c += 1);
                })],
            )
            .capture_id(&mut dd_id),
            split_button(
                "Run",
                move |_| primary_clicks.update(|c| *c += 1),
                vec![MenuItem::action("Debug", move |_| {
                    menu_clicks.update(|c| *c += 10);
                })],
            )
            .capture_id(&mut sb_id),
        ))
        .spacing(12.0)
        .padding(16.0),
    )
    .with_size(360.0, 200.0);

    // Clicking DropDownButton opens its menu.
    app.click_at(app.center_of(dd_id));
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"PNG"));
    let dd_b = app.bounds_of(dd_id);
    app.click_at(Point::new(dd_b.x0 + 20.0, dd_b.y1 + 2.0 + 4.0 + 14.0));
    assert_eq!(menu_clicks.get(), 1);
    assert!(!app.has_open_popups());

    // Clicking left side of SplitButton triggers primary action without opening popup.
    let sb_b = app.bounds_of(sb_id);
    app.click_at(Point::new(sb_b.x0 + 15.0, sb_b.y0 + sb_b.height() * 0.5));
    assert_eq!(primary_clicks.get(), 1);
    assert!(!app.has_open_popups());

    // Clicking right chevron segment of SplitButton opens its menu.
    app.click_at(Point::new(sb_b.x1 - 10.0, sb_b.y0 + sb_b.height() * 0.5));
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"Debug"));
}

#[test]
fn toolbar_and_navigation_view_switch_pages_and_collapse() {
    let selected = RwSignal::new(0usize);
    let mut nav_id = NodeId::default();

    let mut app = TestHarness::new(vstack((
        tool_bar((button("New"), vseparator(), button("Save"))),
        navigation_view(
            selected,
            vec![
                nav_item("Home", label("Home Content")).icon("H"),
                nav_item("Settings", label("Settings Content")).icon("S"),
            ],
        )
        .pane_width(140.0)
        .capture_id(&mut nav_id),
    )))
    .with_size(420.0, 260.0);

    assert!(app.drawn_texts().contains(&"Home Content"));
    assert!(!app.drawn_texts().contains(&"Settings Content"));

    let nb = app.bounds_of(nav_id);
    // Click second nav item ("Settings"): top = nb.y0 + 12 + 34 + 38 = nb.y0 + 84
    app.click_at(Point::new(nb.x0 + 50.0, nb.y0 + 96.0));
    assert_eq!(selected.get(), 1);
    assert!(app.drawn_texts().contains(&"Settings Content"));

    // Click hamburger toggle (top-left of nav pane) to collapse sidebar to icons.
    app.click_at(Point::new(nb.x0 + 20.0, nb.y0 + 20.0));
    assert!(app.drawn_texts().contains(&"H"));
    assert!(app.drawn_texts().contains(&"S"));
}

#[test]
fn file_dropped_event_and_open_window_request() {
    let mut btn_id = NodeId::default();
    let mut app = TestHarness::new(
        button("Spawn")
            .on_click(|cx| {
                cx.open_window("Child", Size::new(240.0, 120.0), label("Inside Child"));
            })
            .capture_id(&mut btn_id),
    )
    .with_size(200.0, 100.0);

    app.click_at(app.center_of(btn_id));
    let reqs = app.tree.take_new_window_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].title, "Child");
    assert_eq!(reqs[0].size, Size::new(240.0, 120.0));

    // Dispatching FileDropped does not panic and leaves tree intact.
    app.tree
        .dispatch_event(&sagui_core::event::Event::FileDropped(
            std::path::PathBuf::from("demo.txt"),
        ));
}

#[test]
fn progress_bar_indeterminate_animates_sweep_with_virtual_clock() {
    let val = RwSignal::new(0.0);
    let mut app = TestHarness::new(progress_bar(val).width(200.0).indeterminate(true))
        .with_size(240.0, 40.0);

    app.advance_time(Duration::from_millis(200));
    let x_t1 = app
        .commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, .. } => Some(rect.rect().x0),
            _ => None,
        })
        .last()
        .expect("marquee rect at t1");

    app.advance_time(Duration::from_millis(400));
    let x_t2 = app
        .commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, .. } => Some(rect.rect().x0),
            _ => None,
        })
        .last()
        .expect("marquee rect at t2");

    assert!(
        (x_t2 - x_t1).abs() > 5.0,
        "indeterminate bar should slide across the track (t1={x_t1}, t2={x_t2})"
    );
}
