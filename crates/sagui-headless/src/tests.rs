use super::*;
use sagui_core::geometry::Insets;
use sagui_core::localization::{Localization, Message};
use sagui_core::platform::TrayClickDisambiguator;
use sagui_core::reactive::RwSignal;
use sagui_core::style::{Alignment, Theme};
use sagui_core::tree::{ViewExt, WindowCommand};
use sagui_widgets::{
    DockExt, GridCellExt, GridColumn, GridLength, MenuItem, SimpleDate, TreeNode, border, button,
    card, checkbox, color_picker, combo_box, context_menu, custom_paint, date_picker, dock_panel,
    drop_down_button, expander, grid, grid_view, group_box, hseparator, hsplitter, hstack,
    image_view, label, list_box, menu_bar, multi_line_text_box, nav_factory_item, nav_item,
    navigation_view, numeric_up_down, password_box, progress_bar, progress_ring, radio_button,
    scroll_viewer, segmented_control, slider, split_button, tab_control, tab_factory_item,
    tab_item, text_box, toast_host, toasts, toggle_button, toggle_switch, tool_bar, tooltip,
    tree_view, uniform_grid, vseparator, vstack, window_drag_area, wrap_panel,
};

#[test]
fn chained_memo_and_custom_paint_refresh_from_the_same_write() {
    use sagui_core::reactive::Memo;

    let input = RwSignal::new(0);
    let once = Memo::new(move || input.get() + 1);
    let twice = Memo::new(move || once.get() + 1);
    let mut app = TestHarness::new(vstack((
        label(move || format!("memo={}", twice.get())),
        custom_paint(80.0, 20.0, move |cx, bounds| {
            cx.draw_text(
                format!("paint={}", input.get()),
                bounds.origin(),
                12.0,
                Color::BLACK,
            );
        }),
    )));
    input.set(1);
    app.pump_frame();
    assert_eq!(app.drawn_texts(), ["memo=3", "paint=1"]);
}

#[test]
fn node_dependencies_follow_branches_and_keep_paint_reads_separate() {
    use std::{cell::Cell, rc::Rc};

    let use_old = RwSignal::new(true);
    let old = RwSignal::new(1);
    let new = RwSignal::new(2);
    let paint = RwSignal::new(3);
    let evaluations = Rc::new(Cell::new(0));
    let counter = evaluations.clone();
    let mut app = TestHarness::new(
        custom_paint(80.0, 20.0, move |cx, bounds| {
            cx.draw_text(paint.get().to_string(), bounds.origin(), 12.0, Color::BLACK);
        })
        .visible(move || {
            counter.set(counter.get() + 1);
            (if use_old.get() { old.get() } else { new.get() }) > 0
        }),
    );
    use_old.set(false);
    app.pump_frame();
    let before = evaluations.get();
    old.set(0);
    app.pump_frame();
    paint.set(4);
    app.pump_frame();
    assert_eq!(evaluations.get(), before);
    assert_eq!(app.drawn_texts(), ["4"]);
    new.set(0);
    app.pump_frame();
    assert!(app.drawn_texts().is_empty());
}

#[test]
fn disabled_parent_blocks_input_and_releases_focus() {
    let enabled = RwSignal::new(true);
    let clicks = RwSignal::new(0usize);
    let mut button_id = NodeId::default();
    let mut app = TestHarness::new(
        vstack((button("Hit")
            .on_click(move || clicks.update(|n| *n += 1))
            .capture_id(&mut button_id),))
        .enabled(enabled),
    );
    app.click(button_id);
    assert_eq!(clicks.get(), 1);
    assert_eq!(app.focused(), Some(button_id));

    enabled.set(false);
    app.pump_frame();
    assert_ne!(app.focused(), Some(button_id));
    app.click(button_id);
    assert_eq!(clicks.get(), 1);

    enabled.set(true);
    app.pump_frame();
    app.click(button_id);
    assert_eq!(clicks.get(), 2);
}

#[test]
fn hidden_owner_closes_popup_and_releases_focus() {
    let visible = RwSignal::new(true);
    let selected = RwSignal::new(0usize);
    let mut combo_id = NodeId::default();
    let mut app = TestHarness::new(
        vstack((
            combo_box(selected, vec!["One".to_string(), "Two".to_string()])
                .capture_id(&mut combo_id),
        ))
        .visible(visible),
    );
    app.click(combo_id);
    assert!(app.has_open_popups());
    visible.set(false);
    app.pump_frame();
    assert_ne!(app.focused(), Some(combo_id));
    assert!(!app.has_open_popups());
}

#[test]
fn syntax_viewer_and_image_update_live_sources() {
    use sagui_core::render::{ImageData, RenderCommand};
    use sagui_widgets::{image_view, syntax_viewer};

    let code = RwSignal::new("fn before() {}".to_string());
    let pixels = RwSignal::new(ImageData::from_rgba(1, 1, vec![255, 0, 0, 255]));
    let mut app = TestHarness::new(vstack((
        syntax_viewer(code.read_only()).size(160.0, 80.0),
        image_view(pixels.read_only()).size(8.0, 8.0),
    )));
    assert!(app.drawn_texts().contains(&"fn"));
    code.set("fn after() {}".into());
    pixels.set(ImageData::from_rgba(2, 2, vec![255; 16]));
    app.pump_frame();
    assert!(app.drawn_texts().iter().any(|text| text.contains("after")));
    assert!(app.commands().iter().any(|cmd| matches!(
        cmd,
        RenderCommand::DrawImage { image, .. } if image.width == 2
    )));
}

#[test]
fn mounted_dimensions_and_typography_accept_signals() {
    use sagui_core::render::RenderCommand;

    let size = RwSignal::new(14.0);
    let width = RwSignal::new(Some(80.0));
    let text = RwSignal::new(String::from("initial"));
    let mut id = NodeId::default();
    let mut app = TestHarness::new(vstack((label(text.read_only())
        .font_size(size)
        .frame_width_auto(width)
        .capture_id(&mut id),)));
    assert_eq!(app.bounds_of(id).width(), 80.0);
    let initial_height = app.bounds_of(id).height();
    width.set(Some(120.0));
    size.set(28.0);
    text.set("next".into());
    app.pump_frame();
    assert_eq!(app.bounds_of(id).width(), 120.0);
    assert!(app.bounds_of(id).height() > initial_height);
    assert!(app.commands().iter().any(|cmd| matches!(
        cmd, RenderCommand::DrawText { text, font_size, .. }
        if text == "next" && *font_size == 28.0
    )));
    width.set(None);
    app.pump_frame();
    assert!(app.bounds_of(id).width() < 120.0);
}

#[test]
fn mounted_button_accepts_signal_text_and_appearance() {
    use sagui_core::render::RenderCommand;

    let text = RwSignal::new(String::from("Open"));
    let size = RwSignal::new(14.0);
    let padding = RwSignal::new(Insets::uniform(4.0));
    let disabled = RwSignal::new(false);
    let mut id = NodeId::default();
    let mut app = TestHarness::new(vstack((
        button(text.read_only())
            .font_size(size)
            .padding(padding)
            .disabled(disabled)
            .capture_id(&mut id),
        button("Fixed").padding((8.0, 4.0)),
    )));
    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(id));
    let original_height = app.bounds_of(id).height();
    text.set(String::from("Open documents"));
    size.set(26.0);
    padding.set(Insets::uniform(12.0));
    app.pump_frame();
    assert_eq!(app.focused(), Some(id));
    assert!(app.bounds_of(id).height() > original_height);
    assert!(app.commands().iter().any(|cmd| matches!(
        cmd, RenderCommand::DrawText { text, font_size, .. }
        if text == "Open documents" && *font_size == 26.0
    )));
    disabled.set(true);
    app.pump_frame();
    assert_ne!(app.focused(), Some(id));
}

#[test]
fn mounted_slider_and_stepper_use_new_steps_for_the_next_input() {
    let step = RwSignal::new(1.0);
    let max = RwSignal::new(100.0);
    let slider_value = RwSignal::new(10.0);
    let numeric_value = RwSignal::new(10.0);
    let mut slider_id = NodeId::default();
    let mut numeric_id = NodeId::default();
    let mut app = TestHarness::new(vstack((
        slider(slider_value, 0.0, max)
            .step(step)
            .capture_id(&mut slider_id),
        numeric_up_down(numeric_value)
            .range(0.0, max)
            .step(step)
            .capture_id(&mut numeric_id),
    )));
    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(slider_id));
    step.set(3.0);
    app.press_key(Key::Right, Modifiers::empty());
    assert_eq!(slider_value.get(), 13.0);

    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(numeric_id));
    step.set(2.0);
    max.set(11.0);
    app.press_key(Key::Up, Modifiers::empty());
    assert_eq!(numeric_value.get(), 11.0);
}

#[cfg(feature = "a11y")]
#[test]
fn progress_reads_derived_values_and_live_limits() {
    use sagui_core::{reactive::Memo, tree::node_id_to_a11y};

    let completed = RwSignal::new(3.0);
    let unit = Memo::new(move || completed.get() * 10.0);
    let max = RwSignal::new(100.0);
    let indefinite = RwSignal::new(false);
    let mut progress_id = NodeId::default();
    let mut app = TestHarness::new(
        progress_bar(unit)
            .max(max)
            .indeterminate(indefinite)
            .capture_id(&mut progress_id),
    );
    let values = |app: &TestHarness| {
        let update = app.accessibility_tree();
        let node = &update
            .nodes
            .into_iter()
            .find(|(id, _)| *id == node_id_to_a11y(progress_id))
            .unwrap()
            .1;
        (node.numeric_value(), node.max_numeric_value())
    };
    assert_eq!(values(&app), (Some(30.0), Some(100.0)));
    completed.set(6.0);
    max.set(50.0);
    app.pump_frame();
    assert_eq!(values(&app), (Some(50.0), Some(50.0)));
    indefinite.set(true);
    app.pump_frame();
    assert_eq!(values(&app), (None, None));
}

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
                .on_click(move || count.update(|c| *c += 1))
                .capture_id(&mut inc_btn),
            button("Reset")
                .on_click(move || count.set(0))
                .capture_id(&mut reset_btn),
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
            .border_color(Theme::indigo().colors.hairline)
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
            border(label("Bottom"))
                .capture_id(&mut bottom_id)
                .dock_bottom(),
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
                    .on_click(move || last_clicks.update(|c| *c += 1))
                    .capture_id(&mut last_btn),
            ))
            .spacing(12.0),
        )
        .scroll_step(40.0)
        .capture_id(&mut sv_id),
    )
    .with_size(200.0, 100.0);

    let initial_first_y = app.bounds_of(first_btn).y0;
    let initial_last_y = app.bounds_of(last_btn).y0;
    assert!(
        initial_last_y > 100.0,
        "last button should start below viewport"
    );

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
            .on_click(move || b1_clicks.update(|c| *c += 1))
            .capture_id(&mut b1),
        button("Disabled")
            .disabled(true)
            .capture_id(&mut b2_disabled),
        button("Third")
            .on_click(move || b3_clicks.update(|c| *c += 1))
            .capture_id(&mut b3),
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
            progress_bar(val)
                .max(100.0)
                .width(200.0)
                .capture_id(&mut pb_id),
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
        vstack((text_box(text)
            .placeholder("Type here...")
            .capture_id(&mut tb_id),))
        .padding(10.0),
    );

    // Focus via Tab selects everything; End moves behind "Hello".
    app.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(app.focused(), Some(tb_id));
    app.press_key(Key::End, Modifiers::empty());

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
    app.click_at(Point::new(
        cb_bounds.x0 + 40.0,
        cb_bounds.y1 + 2.0 + 4.0 + 28.0 + 14.0,
    ));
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
    let theme = RwSignal::new(Theme::indigo());
    let mut app = TestHarness::new(card(label("Themed"))).bind_theme(theme);

    let has_color = |cmds: &[RenderCommand], target: Color| {
        cmds.iter().any(|c| match c {
            RenderCommand::DrawText { color, .. } => *color == target,
            _ => false,
        })
    };

    assert!(has_color(app.commands(), Theme::indigo().colors.text));
    theme.set(Theme::indigo().dark());
    app.pump_frame();
    assert!(has_color(
        app.commands(),
        Theme::indigo().dark().colors.text
    ));
}

#[test]
fn multiline_textbox_enter_arrows_backspace_and_clipboard() {
    let text = RwSignal::new("Line1".to_owned());
    let mut ml_id = NodeId::default();

    let mut app =
        TestHarness::new(vstack((multi_line_text_box(text).capture_id(&mut ml_id),)).padding(10.0));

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
        vstack((
            tooltip(button("Hover me").capture_id(&mut btn_id), "Helpful tip")
                .delay(std::time::Duration::ZERO),
        ))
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
            vec![
                GridColumn::new("Name", 120.0),
                GridColumn::new("Score", 80.0),
            ],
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
        .bar_thickness(6.0)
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
            border(dock_panel((
                hstack((
                    button("-")
                        .on_click_with(|cx| cx.minimize_window())
                        .capture_id(&mut min_btn),
                    button("X")
                        .on_click_with(|cx| cx.close_window())
                        .capture_id(&mut close_btn),
                ))
                .spacing(4.0)
                .dock_right(),
                label("My Custom Title Bar"),
            )))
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
        vec![WindowCommand::DragMove, WindowCommand::ToggleMaximize]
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
    use sagui_core::geometry::{BoxConstraints, Size};
    use sagui_core::render::PaintCx;
    use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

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
        ) -> (
            bool,
            sagui_core::reactive::FxHashSet<sagui_core::id::SignalId>,
        ) {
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
        dirty.x0 <= bounds_a.x0
            && dirty.y0 <= bounds_a.y0
            && dirty.x1 >= bounds_a.x1
            && dirty.y1 >= bounds_a.y1,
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
                .on_click(move || clicks.update(|c| *c += 1))
                .capture_id(&mut btn_id),
            checkbox("Accept terms", checked).capture_id(&mut chk_id),
            text_box(text).capture_id(&mut tb_id),
            numeric_up_down(num)
                .range(0.0, 50.0)
                .step(5.0)
                .capture_id(&mut num_id),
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

    let locale = Localization::bundled().unwrap();
    let formats = locale.formats();
    assert!(
        app.drawn_texts()
            .contains(&formats.format_decimal(10.0, 1).as_str())
    );
    let b = app.bounds_of(id);

    // Click '+' stepper (top-right)
    app.click_at(Point::new(b.x1 - 10.0, b.y0 + 6.0));
    assert_eq!(val.get(), 12.5);
    assert!(
        app.drawn_texts()
            .contains(&formats.format_decimal(12.5, 1).as_str())
    );

    // Press Up -> 15.0, PageUp -> 20.0, PageDown -> 0.0; Home and End move the caret.
    app.press_key(Key::Up, Modifiers::empty());
    assert_eq!(val.get(), 15.0);
    app.press_key(Key::PageUp, Modifiers::empty());
    assert_eq!(val.get(), 20.0);
    app.press_key(Key::Home, Modifiers::empty());
    assert_eq!(val.get(), 20.0);
    app.press_key(Key::PageDown, Modifiers::empty());
    assert_eq!(val.get(), 0.0);
}

#[test]
fn date_picker_opens_calendar_and_selects_date() {
    let date = RwSignal::new(SimpleDate::new(2026, 12, 1));
    let mut id = NodeId::default();

    let mut app = TestHarness::new(vstack((date_picker(date).capture_id(&mut id),)).padding(10.0))
        .with_size(320.0, 320.0);

    let locale = Localization::bundled().unwrap();
    let formats = locale.formats();
    assert!(
        app.drawn_texts()
            .contains(&date.get().format_localized(formats).as_str())
    );
    app.click_at(app.center_of(id));
    assert!(app.has_open_popups());
    assert!(
        app.drawn_texts()
            .contains(&formats.format_month_year(2026, 12, false).as_str())
    );

    // Grid starts at x = b.x0 + 10, y = popup_y0 + 10 + 28 + 20 = popup_y0 + 58.
    let b = app.bounds_of(id);
    let popup_y0 = b.y1 + 4.0;
    app.click_at(Point::new(
        b.x0 + 10.0 + 3.5 * 28.0,
        popup_y0 + 58.0 + 2.5 * 28.0,
    ));
    assert!(!app.has_open_popups());
    assert_ne!(date.get().day, 1);
    assert_eq!(date.get().year, 2026);
    assert_eq!(date.get().month, 12);
}

#[cfg(feature = "locale-pt-br")]
#[test]
fn brazilian_portuguese_localizes_controls_and_accessibility_values() {
    use sagui_core::localization::packs::brazilian_portuguese;
    use sagui_widgets::{calendar, file_dialog_view};

    let date = RwSignal::new(SimpleDate::new(2026, 12, 31));
    let mut calendar_id = NodeId::default();
    let mut picker_id = NodeId::default();
    let mut number_id = NodeId::default();
    let mut password_id = NodeId::default();
    let locale = brazilian_portuguese().with_override(Message::PasswordShow, "Mostrar senha");
    let mut app = TestHarness::with_localization(
        vstack((
            date_picker(date).capture_id(&mut picker_id),
            numeric_up_down(RwSignal::new(1.25))
                .decimals(2)
                .capture_id(&mut number_id),
            password_box(RwSignal::new("secret".to_owned())).capture_id(&mut password_id),
            calendar(date).capture_id(&mut calendar_id),
        ))
        .spacing(6.0),
        locale.clone(),
    )
    .with_size(450.0, 450.0);
    for text in [
        "31/12/2026",
        "1,25",
        "Mostrar senha",
        "dez. de 2026",
        "sáb.",
    ] {
        assert!(app.drawn_texts().contains(&text), "missing {text}");
    }

    #[cfg(feature = "a11y")]
    {
        use sagui_core::tree::{WINDOW_ROOT_ID, node_id_to_a11y};
        let update = app.accessibility_tree();
        let window = update
            .nodes
            .iter()
            .find(|(id, _)| *id == WINDOW_ROOT_ID)
            .unwrap();
        assert_eq!(window.1.language(), Some("pt-BR"));
        for (id, expected) in [
            (calendar_id, "31/12/2026"),
            (picker_id, "31/12/2026"),
            (number_id, "1,25"),
        ] {
            let node = update
                .nodes
                .iter()
                .find(|(id_a11y, _)| *id_a11y == node_id_to_a11y(id))
                .unwrap();
            assert_eq!(node.1.value(), Some(expected));
        }
    }

    let bounds = app.bounds_of(password_id);
    app.click_at(Point::new(bounds.x1 - 14.0, bounds.center().y));
    assert!(app.drawn_texts().contains(&"Ocultar"));
    app.right_click_at(Point::new(bounds.x0 + 20.0, bounds.center().y));
    for text in ["Recortar", "Copiar", "Colar"] {
        assert!(app.drawn_texts().contains(&text), "missing {text}");
    }
    app.press_key(Key::Escape, Modifiers::empty());
    app.click(picker_id);
    assert!(app.drawn_texts().contains(&"dezembro de 2026"));
    assert_eq!(date.get().format_iso(), "2026-12-31");

    let dialog = TestHarness::with_localization(
        file_dialog_view(
            "Selecionar arquivo",
            RwSignal::new(String::new()),
            RwSignal::new(vec!["relatório.txt".to_owned()]),
            RwSignal::new(None),
            |_, _| {},
            |_| {},
        ),
        locale,
    )
    .with_size(540.0, 360.0);
    for text in [
        "Início",
        "Área de Trabalho",
        "Documentos",
        "Downloads",
        "Caminho...",
        "Cancelar",
        "Abrir",
    ] {
        assert!(dialog.drawn_texts().contains(&text), "missing {text}");
    }
}

#[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
#[test]
fn live_locale_updates_open_menus_and_preserves_focus_and_edits() {
    use sagui_core::localization::packs::{brazilian_portuguese, english};
    use sagui_widgets::{calendar, localized_button};

    let locale = RwSignal::new(english());
    let text = RwSignal::new(String::new());
    let date = RwSignal::new(SimpleDate::new(2026, 12, 31));
    let mut text_id = NodeId::default();
    let mut password_id = NodeId::default();
    let mut button_id = NodeId::default();
    let mut calendar_id = NodeId::default();
    let mut picker_id = NodeId::default();
    let mut number_id = NodeId::default();
    let mut app = TestHarness::with_localization_signal(
        vstack((
            text_box(text).capture_id(&mut text_id),
            password_box(RwSignal::new("secret".to_owned())).capture_id(&mut password_id),
            localized_button(Message::FileOpen).capture_id(&mut button_id),
            numeric_up_down(RwSignal::new(1.25))
                .decimals(2)
                .capture_id(&mut number_id),
            date_picker(date).capture_id(&mut picker_id),
            calendar(date).capture_id(&mut calendar_id),
        )),
        locale,
    )
    .with_size(500.0, 550.0);
    let short_button = app.bounds_of(button_id).width();
    assert!(app.drawn_texts().contains(&"12/31/2026"));
    let password_bounds = app.bounds_of(password_id);
    app.click_at(Point::new(
        password_bounds.x1 - 14.0,
        password_bounds.center().y,
    ));
    assert!(app.drawn_texts().contains(&"Hide"));
    app.click(text_id);
    app.type_text("draft");
    app.press_key(Key::Char('a'), Modifiers::CTRL);
    let menu_origin = app.center_of(text_id);
    app.right_click_at(menu_origin);
    assert!(app.drawn_texts().contains(&"Copy"));

    locale.set(
        brazilian_portuguese()
            .with_override(Message::FileOpen, "Abrir documento selecionado")
            .with_override(Message::Copy, "Copiar o texto selecionado"),
    );
    app.pump_frame();
    assert!(app.has_open_popups());
    assert_eq!(app.focused(), Some(text_id));
    assert_eq!(text.get(), "draft");
    assert!(app.bounds_of(button_id).width() > short_button);
    for label in [
        "Copiar o texto selecionado",
        "Abrir documento selecionado",
        "1,25",
        "31/12/2026",
        "dez. de 2026",
        "Ocultar",
        "••••••",
    ] {
        assert!(app.drawn_texts().contains(&label), "missing {label}");
    }

    #[cfg(feature = "a11y")]
    {
        use sagui_core::tree::{WINDOW_ROOT_ID, node_id_to_a11y};
        let update = app.accessibility_tree();
        assert_eq!(update.focus, node_id_to_a11y(text_id));
        for (id, node) in &update.nodes {
            if *id == WINDOW_ROOT_ID {
                assert_eq!(node.language(), Some("pt-BR"));
            }
        }
        for (id, expected) in [
            (calendar_id, "31/12/2026"),
            (picker_id, "31/12/2026"),
            (number_id, "1,25"),
        ] {
            let (_, node) = update
                .nodes
                .iter()
                .find(|(node, _)| *node == node_id_to_a11y(id))
                .unwrap();
            assert_eq!(node.value(), Some(expected));
        }
    }

    app.click_at(Point::new(menu_origin.x + 12.0, menu_origin.y + 46.0));
    assert_eq!(app.clipboard_text().as_deref(), Some("draft"));
    assert!(!app.has_open_popups());

    app.click(picker_id);
    assert!(app.drawn_texts().contains(&"dezembro de 2026"));
    let bounds = app.bounds_of(picker_id);
    let next_month = Point::new(bounds.x0 + 194.0, bounds.y1 + 21.0);
    app.click_at(next_month);
    assert!(app.drawn_texts().contains(&"janeiro de 2027"));
    locale.set(english());
    app.pump_frame();
    assert!(app.has_open_popups());
    assert!(app.drawn_texts().contains(&"January 2027"));
    assert_eq!(date.get(), SimpleDate::new(2026, 12, 31));
}

#[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
#[test]
fn live_locale_updates_managed_dialog_while_devtools_stays_english() {
    use sagui_core::localization::packs::{brazilian_portuguese, english};
    use sagui_widgets::{dev_tools_overlay, file_dialog_view};

    let locale = RwSignal::new(english());
    let path = RwSignal::new(String::new());
    let selected = RwSignal::new(Some(1));
    let mut app = TestHarness::with_localization_signal(
        dev_tools_overlay(
            RwSignal::new(true),
            file_dialog_view(
                "Files",
                path,
                RwSignal::new(vec!["first.txt".into(), "second.txt".into()]),
                selected,
                |_, _| {},
                |_| {},
            ),
        ),
        locale,
    )
    .with_size(540.0, 380.0);
    app.press_key(Key::Tab, Modifiers::empty());
    let focused = app.focused();
    assert!(focused.is_some());
    assert!(app.drawn_texts().contains(&"Path..."));
    app.type_text("draft");

    locale.set(brazilian_portuguese());
    app.pump_frame();
    assert_eq!(app.focused(), focused);
    assert_eq!(path.get(), "draft");
    assert_eq!(selected.get(), Some(1));
    for label in ["Início", "Área de Trabalho", "Cancelar", "Abrir"] {
        assert!(app.drawn_texts().contains(&label), "missing {label}");
    }
    assert!(app.drawn_texts().contains(&"sagui DevTools"));
    assert!(!app.drawn_texts().contains(&"Ferramentas do sagui"));
    assert!(app.drawn_texts().iter().any(|text| text.contains("cost ")));
    app.press_key(Key::Char('a'), Modifiers::CTRL);
    app.press_key(Key::Backspace, Modifiers::empty());
    assert!(app.drawn_texts().contains(&"Caminho..."));
}

#[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
#[test]
fn live_locale_binding_is_inherited_by_existing_and_new_child_trees() {
    use sagui_core::localization::packs::{brazilian_portuguese, english};
    use sagui_widgets::localized_button;

    let locale = RwSignal::new(english());
    let parent = UiTree::with_localization_signal(locale.read_only());
    let mut existing_child = parent.new_child_tree();
    let mut id = NodeId::default();
    let mut child = TestHarness::with_tree(
        vstack((localized_button(Message::FileOpen).capture_id(&mut id),)),
        existing_child.new_child_tree(),
    );
    child.click(id);
    assert_eq!(child.focused(), Some(id));
    assert!(child.drawn_texts().contains(&"Open"));

    locale.set(brazilian_portuguese());
    child.pump_frame();
    assert_eq!(child.focused(), Some(id));
    assert!(child.drawn_texts().contains(&"Abrir"));
    assert_eq!(parent.new_child_tree().language_tag(), Some("pt-BR"));
    existing_child.process_reactive_updates();
    assert_eq!(existing_child.language_tag(), Some("pt-BR"));

    existing_child.set_localization(english());
    locale.set(brazilian_portuguese());
    existing_child.process_reactive_updates();
    assert_eq!(existing_child.language_tag(), Some("en-US"));
}

#[test]
fn custom_localization_validates_and_aligns_calendar_days() {
    use sagui_core::localization::{DateOrder, LocaleFormats, MissingMessage, Weekday};
    use sagui_widgets::calendar;

    let formats = LocaleFormats {
        language_tag: "en-GB".into(),
        months: std::array::from_fn(|index| format!("Month {}", index + 1)),
        abbreviated_months: std::array::from_fn(|index| format!("M{}", index + 1)),
        weekdays: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].map(str::to_owned),
        first_weekday: Weekday::Monday,
        date_order: DateOrder::DayMonthYear,
        date_separator: '/',
        month_year: "{year} {month}".into(),
        decimal_separator: '.',
        weekday_names: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].map(str::to_owned),
        long_date: "{weekday} {day} {month} {year}".into(),
        hour12: false,
        day_periods: ["am", "pm"].map(str::to_owned),
    };
    assert_eq!(
        Localization::new(formats.clone(), [(Message::Cut, "Cut")], None).unwrap_err(),
        MissingMessage(Message::Copy),
    );
    let catalog = Localization::new(
        formats.clone(),
        Message::ALL.map(|key| (key, format!("{key:?}"))),
        None,
    )
    .unwrap();
    let locale =
        Localization::new(formats, [(Message::PasswordShow, "Reveal")], Some(&catalog)).unwrap();
    assert_eq!(locale.message(Message::PasswordShow), "Reveal");
    assert_eq!(locale.message(Message::Copy), "Copy");

    let date = RwSignal::new(SimpleDate::new(2026, 2, 15));
    let mut id = NodeId::default();
    let mut picker_id = NodeId::default();
    let mut app = TestHarness::with_localization(
        vstack((
            date_picker(date).capture_id(&mut picker_id),
            calendar(date).capture_id(&mut id),
        )),
        locale,
    );
    let weekdays: Vec<_> = app
        .drawn_texts()
        .into_iter()
        .filter(|text| ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].contains(text))
        .collect();
    assert_eq!(weekdays, ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]);
    let bounds = app.bounds_of(id);
    let cell_width = (bounds.width() - 16.0) / 7.0;
    let first_row = bounds.y0 + 68.0;
    app.click_at(Point::new(bounds.x0 + 8.0 + 0.5 * cell_width, first_row));
    assert_eq!(date.get().day, 15);
    app.click_at(Point::new(bounds.x0 + 8.0 + 6.5 * cell_width, first_row));
    assert_eq!(date.get().day, 1);

    app.click(picker_id);
    let picker_bounds = app.bounds_of(picker_id);
    let popup_first_row = picker_bounds.y1 + 4.0 + 58.0 + 14.0;
    app.click_at(Point::new(
        picker_bounds.x0 + 10.0 + 0.5 * 28.0,
        popup_first_row,
    ));
    assert!(app.has_open_popups());
    app.click_at(Point::new(
        picker_bounds.x0 + 10.0 + 6.5 * 28.0,
        popup_first_row + 28.0,
    ));
    assert_eq!(date.get().day, 8);
    assert!(!app.has_open_popups());
}

#[test]
fn color_picker_opens_popup_and_selects_preset_color() {
    let color = RwSignal::new(Color::rgb(37, 99, 235));
    let mut id = NodeId::default();

    let mut app =
        TestHarness::new(vstack((color_picker(color).capture_id(&mut id),)).padding(10.0))
            .with_size(320.0, 320.0);

    assert!(app.drawn_texts().contains(&"#2563EB"));
    app.click_at(app.center_of(id));
    assert!(app.has_open_popups());

    // Click second preset swatch (red: rgb(220, 38, 38)) at the bottom of the popup.
    let b = app.bounds_of(id);
    let popup_y0 = b.y1 + 4.0;
    let presets_y = popup_y0 + 10.0 + 160.0 + 8.0 + 16.0 + 8.0 + 10.0;
    let sw = (160.0 - 7.0 * 4.0) / 8.0;
    app.click_at(Point::new(
        b.x0 + 10.0 + 1.0 * (sw + 4.0) + sw * 0.5,
        presets_y,
    ));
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

    let mut app = TestHarness::new(
        vstack((text_box(text).width(220.0).capture_id(&mut tb_id),)).padding(20.0),
    )
    .with_size(360.0, 220.0);

    // Focus, select all (Ctrl+A), then right-click to open Cut/Copy/Paste menu.
    let center = app.center_of(tb_id);
    app.click_at(center);
    app.press_key(Key::Char('a'), Modifiers::CTRL);
    app.right_click_at(center);

    assert!(app.has_open_popups());
    let locale = Localization::bundled().unwrap();
    for key in [Message::Cut, Message::Copy, Message::Paste] {
        assert!(app.drawn_texts().contains(&locale.message(key)));
    }

    // A menu near the window edge can flip or shift to stay in bounds.
    let choose = |app: &mut TestHarness, key| {
        let title = locale.message(key);
        #[cfg(feature = "a11y")]
        app.menu_item(title).click();
        #[cfg(not(feature = "a11y"))]
        {
            let point = app
                .commands()
                .iter()
                .find_map(|cmd| match cmd {
                    RenderCommand::DrawText { text, origin, .. } if text == title => {
                        Some(Point::new(origin.x + 3., origin.y + 3.))
                    }
                    _ => None,
                })
                .unwrap();
            app.click_at(point);
        }
    };
    choose(&mut app, Message::Copy);
    assert_eq!(app.clipboard_text().as_deref(), Some("Hello"));
    assert!(!app.has_open_popups());

    // Set clipboard to "World", right-click again, and click "Paste"
    app.set_clipboard_text("World");
    app.right_click_at(center);
    choose(&mut app, Message::Paste);
    assert_eq!(text.get(), "World");
}

#[test]
fn textbox_undo_and_redo_ctrl_z_ctrl_y() {
    let text = RwSignal::new("A".to_owned());
    let mut tb_id = NodeId::default();

    let mut app = TestHarness::new(vstack(
        (text_box(text).width(220.0).capture_id(&mut tb_id),),
    ))
    .with_size(300.0, 100.0);

    app.click_at(app.center_of(tb_id));
    app.press_key(Key::End, Modifiers::empty());
    // Each word is one undo step.
    app.type_text("B");
    app.type_text(" ");
    app.type_text("C");
    assert_eq!(text.get(), "AB C");

    app.press_key(Key::Char('z'), Modifiers::CTRL);
    assert_eq!(text.get(), "AB ");
    app.press_key(Key::Char('z'), Modifiers::CTRL);
    assert_eq!(text.get(), "A");

    app.press_key(Key::Char('y'), Modifiers::CTRL);
    assert_eq!(text.get(), "AB ");
    app.press_key(Key::Char('z'), Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(text.get(), "AB C");
}

#[test]
fn password_box_masks_and_toggles_visibility() {
    let secret = RwSignal::new("hunter2".to_owned());
    let mut pw_id = NodeId::default();

    let mut app = TestHarness::builder()
        .redact_secrets(false)
        .size(300, 100)
        .mount(|| vstack((password_box(secret).width(220.0).capture_id(&mut pw_id),)));

    assert!(app.drawn_texts().contains(&"•••••••"));
    assert!(!app.drawn_texts().contains(&"hunter2"));

    // Click Show toggle near the right edge of the PasswordBox.
    let b = app.bounds_of(pw_id);
    app.click_at(Point::new(b.x1 - 20.0, b.y0 + b.height() * 0.5));
    assert!(app.drawn_texts().contains(&"hunter2"));
    let locale = Localization::bundled().unwrap();
    assert!(
        app.drawn_texts()
            .contains(&locale.message(Message::PasswordHide))
    );
}

#[test]
fn image_and_canvas_emit_2d_primitives() {
    use sagui_core::render::ImageData;

    let img = ImageData::from_rgba(2, 2, vec![255; 16]);
    let app = TestHarness::new(hstack((
        image_view(img).size(40.0, 40.0),
        custom_paint(120.0, 60.0, |cx, bounds| {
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
    assert!(
        cmds.iter()
            .any(|c| matches!(c, RenderCommand::DrawImage { .. }))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, RenderCommand::DrawLine { .. }))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, RenderCommand::FillCircle { .. }))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, RenderCommand::StrokeCircle { .. }))
    );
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
    let notes = toasts();
    let mut app = TestHarness::new(toast_host(notes, label("Main Body"))).with_size(360.0, 200.0);
    notes.show("Saved!");
    app.pump_frame();

    assert!(app.drawn_texts().contains(&"Saved!"));
    // The card sits 16 DIP from the bottom right; its close button is at its end.
    app.click_at(Point::new(320.0, 160.0));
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
            .on_click_with(|cx| {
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
    let mut app =
        TestHarness::new(progress_bar(val).width(200.0).indeterminate(true)).with_size(240.0, 40.0);

    app.advance_time(Duration::from_millis(200));
    let x_t1 = app
        .commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, .. } => Some(rect.rect().x0),
            _ => None,
        })
        .next_back()
        .expect("marquee rect at t1");

    app.advance_time(Duration::from_millis(400));
    let x_t2 = app
        .commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, .. } => Some(rect.rect().x0),
            _ => None,
        })
        .next_back()
        .expect("marquee rect at t2");

    assert!(
        (x_t2 - x_t1).abs() > 5.0,
        "indeterminate bar should slide across the track (t1={x_t1}, t2={x_t2})"
    );
}

#[test]
fn keyed_rows_keep_focus_drafts_and_live_inputs_across_collection_changes() {
    use sagui_core::tree::scoped_view;
    use sagui_widgets::{ItemsPresenterMode, for_each_keyed};
    use std::{cell::Cell, rc::Rc};

    let rows = RwSignal::new(vec![(10, "first"), (20, "second")]);
    let presenter = RwSignal::new(ItemsPresenterMode::default());
    let pulse = RwSignal::new(0);
    let mounts = Rc::new(Cell::new(0));
    let effects = Rc::new(Cell::new(0));
    let mut list = NodeId::default();
    let mut app = TestHarness::new(
        for_each_keyed(rows.read_only(), |item| item.0, {
            let mounts = mounts.clone();
            let effects = effects.clone();
            move |index, item| {
                let effects = effects.clone();
                mounts.set(mounts.get() + 1);
                scoped_view(move |scope| {
                    let draft = scope.signal(String::new());
                    scope.effect(move || {
                        pulse.get();
                        effects.set(effects.get() + 1);
                    });
                    vstack((
                        label(move || format!("{} {}", index.get(), item.get().1)),
                        text_box(draft),
                    ))
                })
            }
        })
        .presenter(presenter)
        .capture_id(&mut list),
    );
    let initial = app.tree.children_of(list);
    app.press_key(Key::Tab, Modifiers::empty());
    let editor = app.focused().unwrap();
    app.type_text("draft");
    assert!(app.drawn_texts().contains(&"draft"));

    rows.update(|items| items.push((30, "appended")));
    app.pump_frame();
    let appended = app.tree.children_of(list);
    assert_eq!(appended[..2], initial[..]);
    assert_eq!(app.focused(), Some(editor));

    rows.update(|items| items.insert(0, (40, "inserted")));
    app.pump_frame();
    let inserted = app.tree.children_of(list);
    assert_eq!(inserted[1..], appended[..]);
    assert!(app.drawn_texts().contains(&"1 first"));

    rows.set(vec![(30, "moved"), (10, "edited"), (40, "inserted")]);
    app.pump_frame();
    assert_eq!(
        app.tree.children_of(list).as_slice(),
        &[appended[2], initial[0], inserted[0]]
    );
    assert!(app.tree.bounds(initial[1]).is_none());
    assert_eq!(app.focused(), Some(editor));
    assert!(app.drawn_texts().contains(&"0 moved"));
    assert!(app.drawn_texts().contains(&"1 edited"));
    assert!(app.drawn_texts().contains(&"draft"));
    assert_eq!(mounts.get(), 4);

    presenter.set(ItemsPresenterMode::Wrap {
        h_spacing: 12.0,
        v_spacing: 16.0,
    });
    app.pump_frame();
    assert_eq!(app.focused(), Some(editor));
    assert_eq!(mounts.get(), 4);
    let before = effects.get();
    pulse.set(1);
    app.pump_frame();
    assert_eq!(effects.get() - before, 3);

    rows.set(Vec::new());
    app.pump_frame();
    assert!(app.tree.children_of(list).is_empty());
    assert_eq!(app.focused(), None);
    let before = effects.get();
    pulse.set(2);
    app.pump_frame();
    assert_eq!(effects.get(), before);
}

#[test]
#[should_panic(expected = "Sagui collection keys must be unique")]
fn keyed_rows_reject_duplicate_keys_before_mounting() {
    let _ = TestHarness::new(sagui_widgets::for_each_keyed(
        vec![("same", "first"), ("same", "second")],
        |row| row.0,
        |_, _| -> sagui_widgets::Label { panic!("duplicate rows must never mount") },
    ));
}

#[test]
fn keyed_rows_recover_after_a_duplicate_update_is_rejected() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let items = RwSignal::new(vec![(1, "first")]);
    let mut list = NodeId::default();
    let mut app = TestHarness::new(
        sagui_widgets::for_each_keyed(
            items,
            |row| row.0,
            |_, row| label(move || row.get().1.to_owned()),
        )
        .capture_id(&mut list),
    );
    let initial = app.tree.children_of(list);
    items.set(vec![(1, "changed"), (1, "duplicate")]);
    assert!(catch_unwind(AssertUnwindSafe(|| app.pump_frame())).is_err());
    assert_eq!(app.tree.children_of(list), initial);
    assert_eq!(app.drawn_texts(), ["first"]);

    items.set(vec![(1, "valid")]);
    app.pump_frame();
    assert_eq!(app.tree.children_of(list), initial);
    assert_eq!(app.drawn_texts(), ["valid"]);
}

#[test]
fn dynamic_show_either_dyn_view_and_for_each() {
    use sagui_core::reactive::Memo;
    use sagui_widgets::{dyn_view, either, for_each, show};

    let visible = RwSignal::new(true);
    let mode = RwSignal::new(0usize);
    let items = RwSignal::new(vec!["One".to_string(), "Two".to_string()]);
    let is_even = Memo::new(move || mode.get().is_multiple_of(2));

    let mut app = TestHarness::new(vstack((
        show(visible, label("SecretBanner")),
        either(is_even, label("EvenBranch"), label("OddBranch")),
        dyn_view(move || mode.get(), |&m| label(format!("DynPage-{m}"))),
        for_each(items, |_, s| label(s.clone())),
    )))
    .with_size(400.0, 300.0);

    let texts = app.drawn_texts();
    assert!(texts.contains(&"SecretBanner"));
    assert!(texts.contains(&"EvenBranch"));
    assert!(!texts.contains(&"OddBranch"));
    assert!(texts.contains(&"DynPage-0"));
    assert!(texts.contains(&"One"));
    assert!(texts.contains(&"Two"));

    visible.set(false);
    mode.set(1);
    items.update(|v| v.push("Three".into()));
    app.pump_frame();

    let texts = app.drawn_texts();
    assert!(!texts.contains(&"SecretBanner"));
    assert!(!texts.contains(&"EvenBranch"));
    assert!(texts.contains(&"OddBranch"));
    assert!(texts.contains(&"DynPage-1"));
    assert!(texts.contains(&"Three"));
}

#[test]
fn universal_view_ext_visible_margin_and_node_ref() {
    use sagui_core::tree::NodeRef;

    let vis = RwSignal::new(true);
    let btn_ref = NodeRef::new();
    let mut app = TestHarness::new(vstack((button("Hello")
        .margin(Insets::uniform(12.0))
        .visible(vis)
        .bind_ref(btn_ref.clone()),)))
    .with_size(300.0, 200.0);

    let id = btn_ref.id().expect("NodeRef populated");
    let b = app.bounds_of(id);
    assert!(b.x0 >= 12.0 && b.y0 >= 12.0);
    assert!(app.drawn_texts().contains(&"Hello"));

    vis.set(false);
    app.pump_frame();
    assert!(!app.drawn_texts().contains(&"Hello"));
    assert_eq!(app.bounds_of(id), Rect::ZERO);
}

#[test]
fn canvas_uniform_grid_and_viewbox_layouts() {
    use sagui_core::tree::NodeRef;
    use sagui_widgets::{CanvasExt, canvas, uniform_grid, viewbox};

    let placed = NodeRef::new();
    let app = TestHarness::new(vstack((
        canvas(vec![
            label("Pinned")
                .bind_ref(placed.clone())
                .canvas_pos(42.0, 24.0),
        ])
        .size(200.0, 80.0),
        uniform_grid((label("A"), label("B"), label("C"), label("D")))
            .columns(2)
            .spacing(4.0),
        viewbox(label("Scaled")),
    )))
    .with_size(320.0, 240.0);

    let b = app.bounds_of(placed.id().unwrap());
    assert!((b.x0 - 42.0).abs() < 1.0);
    assert!((b.y0 - 24.0).abs() < 1.0);
    let texts = app.drawn_texts();
    assert!(texts.contains(&"Pinned"));
    assert!(texts.contains(&"A"));
    assert!(texts.contains(&"D"));
    assert!(texts.contains(&"Scaled"));
}

#[test]
fn rich_text_syntax_viewer_calendar_and_shapes() {
    use sagui_core::color::{Brush, Color, GradientStop, StrokeStyle};
    use sagui_core::render::{ImageData, ImageFilter, PathGeometry, apply_image_filter};
    use sagui_widgets::{
        CalendarMode, Run, SyntaxLanguage, TextTrimming, access_text, calendar, markup_text_block,
        path_shape, shape_rect, syntax_viewer, text_block,
    };

    let clicked_link = RwSignal::new(false);
    let date = RwSignal::new(SimpleDate::new(2026, 6, 15));
    let grad = Brush::linear(
        Point::new(0.0, 0.0),
        Point::new(100.0, 0.0),
        vec![
            GradientStop::new(0.0, Color::from_hex(0x3B82F6)),
            GradientStop::new(1.0, Color::from_hex(0x8B5CF6)),
        ],
    );
    let tri = PathGeometry::new()
        .move_to(Point::new(10.0, 0.0))
        .line_to(Point::new(20.0, 20.0))
        .line_to(Point::new(0.0, 20.0))
        .close();
    assert!(tri.contains(Point::new(10.0, 12.0)));
    assert!(!tri.contains(Point::new(0.0, 0.0)));

    let app = TestHarness::new(vstack((
        access_text("_File"),
        text_block("Very long line that should trim nicely")
            .trimming(TextTrimming::CharacterEllipsis),
        markup_text_block(vec![
            Run::new("Read "),
            Run::new("Docs").link(move |_| clicked_link.set(true)),
        ]),
        syntax_viewer("fn main() { let x = 42; }").language(SyntaxLanguage::Rust),
        calendar(date).mode(CalendarMode::Month),
        shape_rect(100.0, 24.0).radius(6.0).fill(grad),
        path_shape(tri)
            .fill(Color::from_hex(0x22C55E))
            .stroke(Color::BLACK, StrokeStyle::dashed(1.5, [4.0, 2.0])),
    )))
    .with_size(520.0, 560.0);

    let snap = app.smoke_capture();
    assert!(snap.stats.total_commands > 10);
    assert!(snap.stats.paths >= 2);

    // Verify CPU image filter pipeline (Blur + ColorMatrix + DropShadow)
    let img = ImageData::from_rgba(4, 4, vec![255u8; 4 * 4 * 4]);
    let blurred = apply_image_filter(&img, &ImageFilter::Blur { radius: 1 });
    assert_eq!(blurred.width, 4);
    assert_eq!(SmokeSnapshot::diff_rgba(&img.rgba, &blurred.rgba, 0), 0);
}

#[test]
fn keyframe_and_devtools() {
    use sagui_core::animation::{DiscreteKeyframeTrack, Easing, Keyframe, KeyframeTrack};
    use sagui_core::diagnostics::FramePerformanceStats;
    use sagui_widgets::dev_tools_overlay;

    let track = KeyframeTrack::new(vec![
        Keyframe::new(0.0, 0.0_f64, Easing::Linear),
        Keyframe::new(1.0, 100.0_f64, Easing::Linear),
    ]);
    assert!((track.sample(0.5).unwrap() - 50.0).abs() < 1e-6);

    let disc = DiscreteKeyframeTrack::new(vec![(0.0, "idle"), (0.5, "running"), (0.9, "done")]);
    assert_eq!(disc.sample(0.6), Some("running"));

    let _ = FramePerformanceStats::new();
    let show_hud = RwSignal::new(true);
    let app = TestHarness::new(dev_tools_overlay(show_hud, label("App"))).with_size(400.0, 260.0);
    assert!(app.drawn_texts().contains(&"sagui DevTools"));
}

#[test]
fn panel_text_combo_grid_and_menu_bindings_update_live() {
    let spacing = RwSignal::new(4.0);
    let rows = RwSignal::new(1usize);
    let block_text = RwSignal::new("short".to_string());
    let combo_items = RwSignal::new(vec!["One".to_string(), "Two".to_string()]);
    let selected = RwSignal::new(0usize);
    let menu_title = RwSignal::new("File".to_string());
    let menu_action = RwSignal::new("Open".to_string());
    let first = RwSignal::new(NodeId::default());
    let second = RwSignal::new(NodeId::default());

    let mut first_id = NodeId::default();
    let mut second_id = NodeId::default();
    let mut app = TestHarness::new(vstack((
        hstack((
            label("A").capture_id(&mut first_id),
            label("B").capture_id(&mut second_id),
        ))
        .spacing(spacing),
        uniform_grid((label("U1"), label("U2"))).columns(rows),
        sagui_widgets::text_block(block_text.read_only()),
        combo_box(selected, combo_items).width(150.0),
        sagui_widgets::popup_menu(vec![MenuItem::action(move || menu_action.get(), |_| {})]),
        menu_bar(vec![(
            move || menu_title.get(),
            vec![MenuItem::separator()],
        )]),
    )));
    first.set(first_id);
    second.set(second_id);

    let initial_gap = app.bounds_of(second_id).x0 - app.bounds_of(first_id).x1;
    spacing.set(20.0);
    rows.set(2usize);
    block_text.set("a much longer live text block".into());
    combo_items.set(vec!["Replacement".into(), "Two".into()]);
    menu_title.set("LiveFile".into());
    menu_action.set("LiveOpen".into());
    app.pump_frame();

    let updated_gap = app.bounds_of(second_id).x0 - app.bounds_of(first_id).x1;
    assert!(updated_gap > initial_gap);
    let texts = app.drawn_texts();
    assert!(texts.iter().any(|text| text.contains("much longer")));
    assert!(texts.contains(&"Replacement"));
    assert!(texts.contains(&"LiveOpen"));
    assert!(texts.contains(&"LiveFile"));
}

#[test]
fn incremental_layout_remeasures_only_dirty_widget_and_paint_only_skips_layout() {
    use sagui_core::geometry::{BoxConstraints, Size};
    use sagui_core::render::PaintCx;
    use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    struct Probe {
        measures: Arc<AtomicUsize>,
        signal: RwSignal<i32>,
        paint_only: bool,
        last: i32,
    }
    impl Widget for Probe {
        fn update_reactive(
            &mut self,
        ) -> (
            bool,
            sagui_core::reactive::FxHashSet<sagui_core::id::SignalId>,
        ) {
            let (value, deps) = sagui_core::reactive::track_reads(|| self.signal.get());
            let changed = value != self.last;
            self.last = value;
            (changed, deps)
        }
        fn reactive_invalidation(&self) -> ReactiveInvalidation {
            if self.paint_only {
                ReactiveInvalidation::PaintOnly
            } else {
                ReactiveInvalidation::Layout
            }
        }
        fn measure(
            &mut self,
            _cx: &mut TreeLayoutCx<'_>,
            _children: &[NodeId],
            bc: BoxConstraints,
        ) -> Size {
            self.measures.fetch_add(1, Ordering::SeqCst);
            bc.constrain(Size::new(30.0, 20.0))
        }
        fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
            cx.fill_rect(bounds, Color::BLACK);
        }
    }
    struct ProbeView {
        measures: Arc<AtomicUsize>,
        signal: RwSignal<i32>,
        paint_only: bool,
    }
    impl View for ProbeView {
        fn build(self, tree: &mut UiTree) -> NodeId {
            tree.insert_widget(
                Probe {
                    measures: self.measures,
                    signal: self.signal,
                    paint_only: self.paint_only,
                    last: 0,
                },
                Default::default(),
            )
        }
    }

    let layout_sig = RwSignal::new(0);
    let paint_sig = RwSignal::new(0);
    let layout_measures = Arc::new(AtomicUsize::new(0));
    let sibling_measures = Arc::new(AtomicUsize::new(0));
    let paint_measures = Arc::new(AtomicUsize::new(0));
    let mut app = TestHarness::new(hstack((
        ProbeView {
            measures: layout_measures.clone(),
            signal: layout_sig,
            paint_only: false,
        },
        ProbeView {
            measures: sibling_measures.clone(),
            signal: RwSignal::new(0),
            paint_only: false,
        },
        ProbeView {
            measures: paint_measures.clone(),
            signal: paint_sig,
            paint_only: true,
        },
    )));
    let layout_initial = layout_measures.load(Ordering::SeqCst);
    let sibling_initial = sibling_measures.load(Ordering::SeqCst);
    let paint_initial = paint_measures.load(Ordering::SeqCst);

    layout_sig.set(1);
    app.pump_frame();
    assert_eq!(layout_measures.load(Ordering::SeqCst), layout_initial + 1);
    assert_eq!(sibling_measures.load(Ordering::SeqCst), sibling_initial);

    paint_sig.set(1);
    app.pump_frame();
    assert_eq!(paint_measures.load(Ordering::SeqCst), paint_initial);
}

#[test]
fn multiple_trees_and_overflown_dirty_log_catch_up_to_current_values() {
    let text = RwSignal::new("start".to_string());
    let mut first = TestHarness::new(label(text.read_only()));
    let mut second = TestHarness::new(label(text.read_only()));
    for i in 0..2100 {
        text.set(format!("value {i}"));
    }
    first.pump_frame();
    assert!(first.drawn_texts().contains(&"value 2099"));
    // The second tree fell beyond the retained dirty-log window and must use fallback catch-up.
    second.pump_frame();
    assert!(second.drawn_texts().contains(&"value 2099"));
}

#[test]
fn grid_column_header_title_updates_live() {
    let title = RwSignal::new("Before".to_string());
    let rows = RwSignal::new(vec![vec!["cell".to_string()]]);
    let selected = RwSignal::new(None::<usize>);
    let mut app = TestHarness::new(grid_view(
        vec![GridColumn::new(move || title.get(), 100.0)],
        rows,
        selected,
    ));
    assert!(app.drawn_texts().iter().any(|text| text.contains("Before")));
    title.set("After".into());
    app.pump_frame();
    assert!(app.drawn_texts().iter().any(|text| text.contains("After")));
}

#[test]
fn writes_between_layout_and_paint_are_deferred_to_next_frame_snapshot() {
    let text = RwSignal::new("before".to_string());
    let mut app = TestHarness::new(label(text.read_only()));

    app.tree.layout(Size::new(400.0, 300.0));
    text.set("after".into());
    app.tree.paint(&mut app.render_list);
    app.renderer.begin_frame(400, 300, 1.0, Color::WHITE);
    app.renderer.replay(&app.render_list);
    app.renderer.end_frame();
    assert!(app.drawn_texts().contains(&"before"));
    assert!(!app.drawn_texts().contains(&"after"));

    app.pump_frame();
    assert!(app.drawn_texts().contains(&"after"));
}

#[test]
fn burst_updates_coalesce_into_one_frame_with_latest_value() {
    let value = RwSignal::new(0);
    let mut app = TestHarness::new(label(move || format!("value={}", value.get())));
    let frames = app.frames_rendered();
    for i in 1..=200 {
        value.set(i);
    }
    app.pump_frame();
    assert_eq!(app.frames_rendered(), frames + 1);
    assert!(app.drawn_texts().contains(&"value=200"));
}

#[test]
fn markup_text_block_updates_live_runs_and_font_size() {
    let text = RwSignal::new("before".to_string());
    let size = RwSignal::new(12.0);
    let mut app = TestHarness::new(
        sagui_widgets::markup_text_block(move || vec![sagui_widgets::Run::new(text.get()).bold()])
            .font_size(size),
    );
    assert!(app.drawn_texts().contains(&"before"));
    text.set("after".into());
    size.set(20.0);
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"after"));
}

#[test]
fn visible_widget_tooltip_updates_its_shared_text_source() {
    let tip = RwSignal::new("before".to_string());
    let mut target = NodeId::default();
    let mut app = TestHarness::new(
        tooltip(button("Hover").capture_id(&mut target), move || tip.get())
            .delay(std::time::Duration::ZERO),
    );
    app.move_to(app.center_of(target));
    assert!(app.drawn_texts().contains(&"before"));
    tip.set("after".into());
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"after"));
}

#[test]
fn collection_and_combo_template_callbacks_track_reads_at_paint_phase() {
    let row_prefix = RwSignal::new("old".to_string());
    let items = RwSignal::new(vec!["row".to_string()]);
    let selected_list = RwSignal::new(None::<usize>);
    let suffix = RwSignal::new("A".to_string());
    let combo_items = RwSignal::new(vec!["item".to_string()]);
    let selected_combo = RwSignal::new(0usize);
    let mut combo_id = NodeId::default();
    let mut app = TestHarness::new(vstack((
        list_box(selected_list, items)
            .row_painter(move |cx, _idx, text, rect, _selected, _hovered| {
                cx.draw_text(
                    format!("{}-{text}", row_prefix.get()),
                    rect.origin(),
                    12.0,
                    Color::BLACK,
                );
            })
            .size(160.0, 60.0),
        combo_box(selected_combo, combo_items)
            .editable(true)
            .item_formatter(move |_idx, text| format!("{text}-{}", suffix.get()))
            .capture_id(&mut combo_id),
    )));

    assert!(app.drawn_texts().contains(&"old-row"));
    row_prefix.set("new".into());
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"new-row"));

    app.click(combo_id);
    assert!(app.drawn_texts().contains(&"item-A"));
    suffix.set("B".into());
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"item-B"));
}

#[test]
fn validated_text_and_numeric_contracts_handle_external_and_user_writes() {
    use sagui_core::reactive::ValidatedSignal;

    let name = ValidatedSignal::new(String::new(), |value: &String| {
        if value.len() >= 3 {
            Ok(())
        } else {
            Err("too short".to_owned())
        }
    });
    let mut text_id = NodeId::default();
    let mut app = TestHarness::new(
        text_box(name.signal())
            .validation_error(name.error_signal())
            .capture_id(&mut text_id),
    );
    assert!(app.drawn_texts().contains(&"too short"));

    name.set("abc".into());
    app.pump_frame();
    assert!(!app.drawn_texts().contains(&"too short"));

    app.click(text_id);
    app.type_text("d");
    assert_eq!(name.get(), "abcd");
    assert!(name.is_valid());
    name.signal().set("x".into());
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"too short"));
}

#[test]
fn open_combo_popup_updates_items_filter_and_supports_keyboard_selection() {
    let items = RwSignal::new(vec!["Alpha".to_string(), "Beta".to_string()]);
    let selected = RwSignal::new(0usize);
    let mut combo_id = NodeId::default();
    let mut app = TestHarness::new(
        combo_box(selected, items)
            .editable(true)
            .capture_id(&mut combo_id),
    );
    app.click(combo_id);
    assert!(app.drawn_texts().contains(&"Alpha"));

    items.set(vec!["Gamma".into(), "Delta".into()]);
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"Gamma"));
    assert!(!app.drawn_texts().contains(&"Alpha"));

    app.type_text("del");
    assert!(app.drawn_texts().contains(&"Delta"));
    assert!(!app.drawn_texts().contains(&"Gamma"));

    app.press_key(Key::Down, Modifiers::empty());
    app.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(selected.get(), 1);
}

#[test]
fn reactive_tabs_add_remove_reorder_relabel_and_preserve_active_content() {
    let header_a = RwSignal::new("Alpha".to_string());
    let draft = RwSignal::new(String::new());
    let selected = RwSignal::new(1usize);
    let make_tabs = {
        move || {
            vec![
                tab_factory_item(
                    "a",
                    move || header_a.get(),
                    |tree| label("page a").build(tree),
                ),
                tab_factory_item("b", "Beta", {
                    let draft = draft;
                    move |tree| text_box(draft).build(tree)
                }),
            ]
        }
    };
    let tabs = RwSignal::new(make_tabs());
    let mut app = TestHarness::new(tab_control(selected, tabs));

    assert!(app.drawn_texts().contains(&"Alpha"));
    assert!(app.drawn_texts().contains(&"Beta"));

    header_a.set("Renamed".into());
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"Renamed"));

    let mut reordered = make_tabs();
    reordered.swap(0, 1);
    tabs.set(reordered);
    app.pump_frame();
    assert_eq!(selected.get(), 0);
    assert!(app.drawn_texts().contains(&"Beta"));
}

#[test]
fn reactive_navigation_reorders_relabels_and_preserves_selection_by_key() {
    let title_a = RwSignal::new("Home".to_string());
    let selected = RwSignal::new(1usize);
    let make_items = {
        move || {
            vec![
                nav_factory_item(
                    "home",
                    move || title_a.get(),
                    |tree| label("home page").build(tree),
                ),
                nav_factory_item("settings", "Settings", |tree| {
                    label("settings page").build(tree)
                }),
            ]
        }
    };
    let items = RwSignal::new(make_items());
    let mut app = TestHarness::new(navigation_view(selected, items));
    assert!(app.drawn_texts().contains(&"settings page"));

    title_a.set("Start".into());
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"Start"));

    let mut reordered = make_items();
    reordered.swap(0, 1);
    items.set(reordered);
    app.pump_frame();
    assert_eq!(selected.get(), 0);
    assert!(app.drawn_texts().contains(&"settings page"));
}

#[test]
fn reactive_grid_columns_reorder_relabel_and_keep_data_mapping_and_sort() {
    let name_title = RwSignal::new("Name".to_string());
    let make_columns = {
        move || {
            vec![
                GridColumn::new(move || name_title.get(), 100.0).key("name"),
                GridColumn::new("Age", 80.0).key("age"),
            ]
        }
    };
    let columns = RwSignal::new(make_columns());
    let rows = RwSignal::new(vec![
        vec!["Alice".to_string(), "30".to_string()],
        vec!["Bob".to_string(), "20".to_string()],
    ]);
    let selected = RwSignal::new(None::<usize>);
    let mut app = TestHarness::new(grid_view(columns, rows, selected));

    assert!(app.drawn_texts().contains(&"Name"));
    app.click_at(sagui_core::geometry::Point::new(140.0, 12.0));
    let texts = app.drawn_texts();
    let bob = texts.iter().position(|text| *text == "Bob").unwrap();
    let alice = texts.iter().position(|text| *text == "Alice").unwrap();
    assert!(
        bob < alice,
        "age sort should place Bob before Alice: {texts:?}"
    );

    name_title.set("Person".into());
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"Person"));

    let mut reordered = make_columns();
    reordered.swap(0, 1);
    columns.set(reordered);
    app.pump_frame();
    let texts = app.drawn_texts();
    let twenty = texts.iter().position(|text| *text == "20").unwrap();
    let bob = texts.iter().position(|text| *text == "Bob").unwrap();
    let thirty = texts.iter().position(|text| *text == "30").unwrap();
    let alice = texts.iter().position(|text| *text == "Alice").unwrap();
    assert!(
        twenty < bob && bob < thirty && thirty < alice,
        "columns must reorder visually without losing row-field mapping or sort: {texts:?}"
    );
}

#[test]
fn grid_column_resize_reorder_and_enabled_state_survive_descriptor_updates() {
    let age_enabled = RwSignal::new(true);
    let make_columns = {
        move || {
            vec![
                GridColumn::new("Name", 100.0).key("name"),
                GridColumn::new("Age", 80.0).key("age").enabled(age_enabled),
            ]
        }
    };
    let columns = RwSignal::new(make_columns());
    let rows = RwSignal::new(vec![
        vec!["Bob".to_string(), "20".to_string()],
        vec!["Alice".to_string(), "30".to_string()],
    ]);
    let selected = RwSignal::new(None::<usize>);
    let mut app = TestHarness::new(grid_view(columns, rows, selected).reorderable_columns(true));

    app.drag(
        sagui_core::geometry::Point::new(100.0, 12.0),
        sagui_core::geometry::Point::new(130.0, 12.0),
    );
    columns.set(make_columns());
    app.pump_frame();
    app.click_at(sagui_core::geometry::Point::new(110.0, 12.0));
    let texts = app.drawn_texts();
    let alice = texts.iter().position(|text| *text == "Alice").unwrap();
    let bob = texts.iter().position(|text| *text == "Bob").unwrap();
    assert!(
        alice < bob,
        "resized first column should keep the click inside Name: {texts:?}"
    );

    app.click_at_with_modifiers(
        sagui_core::geometry::Point::new(20.0, 12.0),
        Modifiers::SHIFT,
    );
    columns.set(make_columns());
    app.pump_frame();
    let texts = app.drawn_texts();
    let thirty = texts.iter().position(|text| *text == "30").unwrap();
    let alice = texts.iter().position(|text| *text == "Alice").unwrap();
    assert!(
        thirty < alice,
        "user column order should survive an external descriptor refresh: {texts:?}"
    );

    app.click_at(sagui_core::geometry::Point::new(40.0, 12.0));
    let texts = app.drawn_texts();
    let bob = texts.iter().position(|text| *text == "Bob").unwrap();
    let alice = texts.iter().position(|text| *text == "Alice").unwrap();
    assert!(
        bob < alice,
        "clicking the reordered Age column should sort ascending: {texts:?}"
    );

    age_enabled.set(false);
    app.pump_frame();
    app.click_at(sagui_core::geometry::Point::new(40.0, 12.0));
    let texts = app.drawn_texts();
    let bob = texts.iter().position(|text| *text == "Bob").unwrap();
    let alice = texts.iter().position(|text| *text == "Alice").unwrap();
    assert!(
        bob < alice,
        "disabled Age column must not cycle its sort direction: {texts:?}"
    );
}

#[test]
fn tree_async_loading_rejects_stale_completions_and_preserves_keyed_expansion() {
    use std::{cell::RefCell, rc::Rc};

    let roots = RwSignal::new(vec![TreeNode::lazy("root", "Root")]);
    let selected = RwSignal::new(None::<String>);
    let captured = Rc::new(RefCell::new(None));
    let capture = captured.clone();
    let mut app = TestHarness::new(tree_view(selected, roots).on_expand_async(
        move |_id, completion| {
            *capture.borrow_mut() = Some(completion);
        },
    ));

    app.click_at(sagui_core::geometry::Point::new(10.0, 10.0));
    let first_completion = captured
        .borrow_mut()
        .take()
        .expect("async load should start");
    assert!(!app.drawn_texts().contains(&"Child"));

    roots.set(vec![TreeNode::lazy("root", "Root replaced")]);
    app.pump_frame();
    assert!(
        !first_completion.complete(vec![TreeNode::leaf("child", "Child")]),
        "completion must be stale after replacing the node"
    );
    app.pump_frame();
    assert!(!app.drawn_texts().contains(&"Child"));

    let second_completion = captured
        .borrow_mut()
        .take()
        .expect("expanded replacement should restart its child load");
    assert!(second_completion.complete(vec![TreeNode::leaf("child", "Child")]));
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"Child"));

    roots.set(vec![TreeNode::branch(
        "root",
        "Root relabeled",
        false,
        vec![TreeNode::leaf("child", "Child relabeled")],
    )]);
    app.pump_frame();
    assert!(
        app.drawn_texts().contains(&"Child relabeled"),
        "expansion must survive replacement by stable node key"
    );
}

#[test]
fn listbox_preserves_unique_value_selection_across_insert_reorder_and_removal() {
    let items = RwSignal::new(vec!["a".to_string(), "b".to_string(), "c".to_string()]);
    let selected = RwSignal::new(Some(1usize));
    let mut app = TestHarness::new(list_box(selected, items));
    assert!(app.drawn_texts().contains(&"b"));

    items.set(vec!["x".into(), "a".into(), "b".into(), "c".into()]);
    app.pump_frame();
    assert_eq!(selected.get(), Some(2));

    items.set(vec!["c".into(), "x".into(), "b".into(), "a".into()]);
    app.pump_frame();
    assert_eq!(selected.get(), Some(2));

    items.set(vec!["c".into(), "x".into(), "a".into()]);
    app.pump_frame();
    assert_eq!(selected.get(), None);
}

#[test]
fn combobox_preserves_unique_value_selection_across_insert_and_reorder() {
    let items = RwSignal::new(vec!["a".to_string(), "b".to_string(), "c".to_string()]);
    let selected = RwSignal::new(1usize);
    let mut app = TestHarness::new(combo_box(selected, items));

    items.set(vec!["x".into(), "a".into(), "b".into(), "c".into()]);
    app.pump_frame();
    assert_eq!(selected.get(), 2);

    items.set(vec!["c".into(), "b".into(), "x".into(), "a".into()]);
    app.pump_frame();
    assert_eq!(selected.get(), 1);
}

#[test]
fn listbox_supports_variable_row_heights_and_hit_testing() {
    let items = RwSignal::new((0..20).map(|i| format!("row{i}")).collect::<Vec<_>>());
    let selected = RwSignal::new(None::<usize>);
    let mut app = TestHarness::new(
        list_box(selected, items).row_heights(|index, _| if index == 0 { 80.0 } else { 20.0 }),
    );
    app.click_at(sagui_core::geometry::Point::new(12.0, 30.0));
    assert_eq!(selected.get(), Some(0));
    app.click_at(sagui_core::geometry::Point::new(12.0, 90.0));
    assert_eq!(selected.get(), Some(1));
}

#[test]
fn listbox_virtualizes_large_collections_and_anchors_scroll_by_item_key() {
    use std::{cell::Cell, rc::Rc};

    let items = RwSignal::new((0..10_000).map(|i| format!("row{i}")).collect::<Vec<_>>());
    let selected = RwSignal::new(None::<usize>);
    let painted = Rc::new(Cell::new(0usize));
    let painted_rows = painted.clone();
    let mut app = TestHarness::new(
        list_box(selected, items)
            .row_height(20.0)
            .size(240.0, 100.0)
            .row_painter(move |cx, _idx, text, rect, _sel, _hover| {
                painted_rows.set(painted_rows.get() + 1);
                cx.draw_text(text.to_owned(), rect.origin(), 12.0, Color::BLACK);
            }),
    );
    assert!(
        painted.get() <= 16,
        "initial layout may repaint once, got {}",
        painted.get()
    );

    painted.set(0);
    app.wheel_at(sagui_core::geometry::Point::new(20.0, 20.0), 0.0, -5.0);
    let after_wheel = painted.get();
    assert!(
        after_wheel <= 16,
        "scrolling must not realize the backing collection, got {after_wheel}"
    );

    items.set(
        std::iter::once("inserted".to_string())
            .chain((0..10_000).map(|i| format!("row{i}")))
            .collect(),
    );
    app.pump_frame();
    app.click_at(sagui_core::geometry::Point::new(12.0, 5.0));
    assert_eq!(selected.get(), Some(11));
}

#[test]
fn devtools_profiler_publishes_committed_frames() {
    let mut app = TestHarness::new(label("App"));
    app.pump_frame();
    let stats = app.performance_stats();
    assert!(stats.frame_count >= 1, "frames must be committed");
    assert!(stats.node_count > 0, "node count must be recorded");
    assert!(
        stats.primitives.total_commands > 0,
        "primitive stats must be recorded"
    );
    assert!(stats.layout_ran, "first frame runs layout");
}

#[test]
fn devtools_overlay_reads_published_stats_without_signals() {
    use sagui_widgets::dev_tools_overlay;

    let mut app = TestHarness::new(dev_tools_overlay(true, label("App"))).with_size(400.0, 260.0);
    app.pump_frame();
    app.pump_frame();
    let texts = app.drawn_texts();
    assert!(texts.contains(&"sagui DevTools"));
    assert!(
        texts.iter().any(|t| t.starts_with("FPS: ")),
        "missing FPS line: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("nodes: ")),
        "missing nodes line: {texts:?}"
    );
}

#[test]
fn devtools_hud_ticks_continuous_repaints_only_while_visible() {
    use sagui_widgets::dev_tools_overlay;

    let show = RwSignal::new(true);
    let mut app = TestHarness::new(dev_tools_overlay(show, label("App"))).with_size(400.0, 260.0);
    app.pump_frame();
    let frames_before = app.frames_rendered();
    app.advance_time(std::time::Duration::from_millis(16));
    assert!(
        app.frames_rendered() > frames_before,
        "visible HUD must drive continuous repaints"
    );

    show.set(false);
    app.pump_frame();
    let frames_hidden = app.frames_rendered();
    app.advance_time(std::time::Duration::from_millis(16));
    assert_eq!(
        app.frames_rendered(),
        frames_hidden,
        "hidden HUD must not repaint"
    );
}

#[test]
fn devtools_hud_is_hit_test_invisible() {
    use sagui_widgets::dev_tools_overlay;

    let clicks = RwSignal::new(0);
    let mut app = TestHarness::new(dev_tools_overlay(
        true,
        button("Under")
            .on_click(move || clicks.update(|c| *c += 1))
            .frame_size(400.0, 120.0),
    ))
    .with_size(400.0, 260.0);
    // The HUD floats at the top-right (roughly x 140..390, y 10..122); clicking inside
    // it must reach the content beneath.
    app.click_at(sagui_core::geometry::Point::new(300.0, 30.0));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn splitter_panes_clip_hit_testing_across_the_divider() {
    use sagui_widgets::hsplitter;

    // Pane 1 contains an oversized button that visually overflows across the divider.
    // The clip must prevent the overflow region from hit-testing the pane-1 child.
    let left_clicks = RwSignal::new(0);
    let right_clicks = RwSignal::new(0);
    let ratio = RwSignal::new(0.5);
    let mut app = TestHarness::new(hsplitter(
        ratio,
        button("WideLeft")
            .on_click(move || left_clicks.update(|c| *c += 1))
            .frame_size(380.0, 40.0),
        button("Right")
            .on_click(move || right_clicks.update(|c| *c += 1))
            .frame_size(180.0, 40.0),
    ))
    .with_size(400.0, 100.0);

    // Divider sits near x=197..203; pane 1 clip ends there. A point at x=300,y=10 is
    // inside the wide left button's arranged bounds but across the divider.
    app.click_at(sagui_core::geometry::Point::new(300.0, 10.0));
    assert_eq!(
        left_clicks.get(),
        0,
        "clipped overflow must not hit the left pane child"
    );
    assert_eq!(
        right_clicks.get(),
        1,
        "the right pane beneath must receive the click instead"
    );

    // Inside the left pane proper the button still hits.
    app.click_at(sagui_core::geometry::Point::new(50.0, 10.0));
    assert_eq!(left_clicks.get(), 1);
}

#[test]
fn splitter_panes_emit_clip_commands_in_paint() {
    use sagui_widgets::hsplitter;

    let ratio = RwSignal::new(0.5);
    let mut app =
        TestHarness::new(hsplitter(ratio, label("L"), label("R"))).with_size(400.0, 100.0);
    app.pump_frame();
    let clips = app
        .commands()
        .iter()
        .filter(|c| matches!(c, sagui_core::render::RenderCommand::PushClip(_)))
        .count();
    assert!(clips >= 2, "both panes must be clip-painted, got {clips}");
}

#[test]
fn clip_to_bounds_clips_paint_and_hit_test() {
    // An overflowing child inside a clip_to_bounds container: painted clipped, and the
    // overflow region is not hittable.
    let clicks = RwSignal::new(0);
    let mut app = TestHarness::new(
        hstack((button("Overflow")
            .on_click(move || clicks.update(|c| *c += 1))
            .frame_size(300.0, 30.0),))
        .clip_to_bounds(true)
        .frame_size(100.0, 30.0),
    )
    .with_size(400.0, 100.0);
    app.pump_frame();
    assert!(
        app.commands()
            .iter()
            .any(|c| matches!(c, sagui_core::render::RenderCommand::PushClip(_))),
        "clip_to_bounds must emit a clip"
    );
    // x=150 is inside the button's arranged width (300) but outside the 100px clip.
    app.click_at(sagui_core::geometry::Point::new(150.0, 10.0));
    assert_eq!(clicks.get(), 0, "clipped region must not hit");
    app.click_at(sagui_core::geometry::Point::new(50.0, 10.0));
    assert_eq!(clicks.get(), 1, "visible region must hit");
}

#[test]
fn unclipped_overflow_remains_hittable_consistent_with_paint() {
    // Contract: painting does not implicitly clip, so hit-testing must not either —
    // what you see is what you can click (MewUI semantics).
    let clicks = RwSignal::new(0);
    let mut app = TestHarness::new(
        hstack((button("Overflow")
            .on_click(move || clicks.update(|c| *c += 1))
            .frame_size(300.0, 30.0),))
        .frame_size(100.0, 30.0),
    )
    .with_size(400.0, 100.0);
    app.click_at(sagui_core::geometry::Point::new(150.0, 10.0));
    assert_eq!(
        clicks.get(),
        1,
        "visible unclipped overflow must remain hittable"
    );
}

#[test]
fn button_and_label_measure_respects_constraints() {
    // A long-text button inside a width-capped parent must not measure wider than the
    // cap, and must clip its text in paint rather than inking outside its bounds.
    let mut app = TestHarness::new(
        vstack((
            button("This is an extremely long button caption that cannot fit"),
            label("This is an extremely long label caption that cannot fit"),
        ))
        .frame_size(120.0, 100.0),
    )
    .with_size(400.0, 200.0);
    app.pump_frame();
    // Both controls are arranged inside the 120px-wide stack; their text is wider.
    // Paint must contain clip commands wrapping the overflowing text.
    let clips = app
        .commands()
        .iter()
        .filter(|c| matches!(c, sagui_core::render::RenderCommand::PushClip(_)))
        .count();
    assert!(
        clips >= 2,
        "overflowing button and label text must be clip-painted, got {clips}"
    );
}

#[test]
fn splitter_min_pane_sizes_are_honored_in_dips() {
    use sagui_widgets::hsplitter;

    // 200px window, bar 6px => avail 194. Ratio 0.5 would give 97px panes, but
    // min_first 120 forces the first pane to 120 and the second to 74.
    let ratio = RwSignal::new(0.5);
    let mut app = TestHarness::new(
        hsplitter(ratio, label("L"), label("R"))
            .bar_thickness(6.0)
            .min_first(120.0)
            .min_second(60.0),
    )
    .with_size(200.0, 100.0);
    app.pump_frame();
    let texts: Vec<_> = app
        .commands()
        .iter()
        .filter_map(|c| match c {
            sagui_core::render::RenderCommand::DrawText { text, origin, .. } => {
                Some((text.clone(), origin.x))
            }
            _ => None,
        })
        .collect();
    let left_x = texts.iter().find(|(t, _)| t == "L").map(|(_, x)| *x);
    let right_x = texts.iter().find(|(t, _)| t == "R").map(|(_, x)| *x);
    assert_eq!(left_x, Some(0.0));
    // Second pane starts after first(120) + bar(6) = 126.
    assert_eq!(right_x, Some(126.0), "texts: {texts:?}");
}

#[test]
fn splitter_min_pane_sizes_clamp_dragging() {
    use sagui_widgets::hsplitter;

    let ratio = RwSignal::new(0.5);
    let mut app = TestHarness::new(
        hsplitter(ratio, label("L"), label("R"))
            .min_first(100.0)
            .min_second(80.0),
    )
    .with_size(300.0, 100.0);
    // Drag the divider far left — the ratio must not go below the DIP-feasible range.
    // avail = 294; ratio floor = 100/294 ~= 0.34.
    app.drag(
        sagui_core::geometry::Point::new(150.0, 50.0),
        sagui_core::geometry::Point::new(5.0, 50.0),
    );
    let r = ratio.get();
    assert!(
        r >= 100.0 / 294.0 - 0.01,
        "drag must respect min_first, ratio={r}"
    );
}

#[test]
fn overflow_diagnostics_count_escaping_children() {
    // A vstack taller than its window arranges children outside its own bounds in a
    // non-clipping container — the diagnostics must count them.
    let rows = RwSignal::new(
        (0..50)
            .map(|i| (i as u32, format!("Row {i}")))
            .collect::<Vec<_>>(),
    );
    let mut app = TestHarness::new(vstack((sagui_widgets::for_each_keyed(
        rows,
        |row: &(u32, String)| row.0,
        |_index, row| label(move || row.get().1.clone()),
    ),)))
    .with_size(300.0, 120.0);
    app.pump_frame();
    assert!(
        app.performance_stats().overflow_count > 0,
        "overflowing rows must be counted, got {}",
        app.performance_stats().overflow_count
    );
}

#[test]
fn overflow_diagnostics_ignore_clipped_containers() {
    // Same content inside a scroll viewer: clipped overflow is containerized by
    // contract and must not count.
    let rows = RwSignal::new(
        (0..50)
            .map(|i| (i as u32, format!("Row {i}")))
            .collect::<Vec<_>>(),
    );
    let mut app = TestHarness::new(scroll_viewer(vstack((sagui_widgets::for_each_keyed(
        rows,
        |row: &(u32, String)| row.0,
        |_index, row| label(move || row.get().1.clone()),
    ),))))
    .with_size(300.0, 120.0);
    app.pump_frame();
    assert_eq!(
        app.performance_stats().overflow_count,
        0,
        "clipped scroll content must not count as overflow"
    );
}

#[test]
fn splitter_keyboard_resize_and_capture_loss() {
    use sagui_core::event::Key;
    use sagui_core::event::Modifiers;
    use sagui_widgets::hsplitter;

    let ratio = RwSignal::new(0.5);
    let mut app =
        TestHarness::new(hsplitter(ratio, label("L"), label("R"))).with_size(300.0, 100.0);
    // Focus the splitter by clicking its divider (x ~ 144..150 at ratio 0.5, avail 294).
    app.click_at(sagui_core::geometry::Point::new(147.0, 50.0));
    let before = ratio.get();
    app.press_key(Key::Right, Modifiers::default());
    assert!(
        ratio.get() > before,
        "arrow right must grow the first pane: {before} -> {}",
        ratio.get()
    );
    app.press_key(Key::Left, Modifiers::default());
    assert!(
        (ratio.get() - before).abs() < 0.001,
        "arrow left must shrink it back: {}",
        ratio.get()
    );

    // Capture loss mid-drag ends the gesture: after PointerCancel a move must not
    // keep resizing.
    app.drag(
        sagui_core::geometry::Point::new(147.0, 50.0),
        sagui_core::geometry::Point::new(160.0, 50.0),
    );
    let after_drag = ratio.get();
    app.move_to(sagui_core::geometry::Point::new(250.0, 50.0));
    assert_eq!(
        ratio.get(),
        after_drag,
        "released splitter must not keep resizing"
    );
}

fn text_x_positions(app: &TestHarness) -> Vec<(String, f64)> {
    app.commands()
        .iter()
        .filter_map(|c| match c {
            sagui_core::render::RenderCommand::DrawText { text, origin, .. } => {
                Some((text.clone(), origin.x))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn splitter_pixel_length_sizes_first_pane_exactly() {
    use sagui_widgets::{GridLength, hsplitter_lengths};

    let first = RwSignal::new(GridLength::Px(150.0));
    let second = RwSignal::new(GridLength::Star(1.0));
    let mut app = TestHarness::new(
        hsplitter_lengths(first, second, label("L"), label("R")).bar_thickness(6.0),
    )
    .with_size(400.0, 100.0);
    app.pump_frame();
    let texts = text_x_positions(&app);
    let right_x = texts.iter().find(|(t, _)| t == "R").map(|(_, x)| *x);
    // Second pane starts after first(150) + bar(6) = 156, regardless of window width.
    assert_eq!(right_x, Some(156.0), "texts: {texts:?}");
}

#[test]
fn splitter_auto_length_sizes_to_content() {
    use sagui_widgets::{GridLength, hsplitter_lengths};

    let first = RwSignal::new(GridLength::Auto);
    let second = RwSignal::new(GridLength::Star(1.0));
    // 100px fixed-width content in the first pane -> auto resolves to 100.
    let mut app = TestHarness::new(
        hsplitter_lengths(
            first,
            second,
            label("L").frame_size(100.0, 30.0),
            label("R"),
        )
        .bar_thickness(6.0),
    )
    .with_size(400.0, 100.0);
    app.pump_frame();
    let texts = text_x_positions(&app);
    let right_x = texts.iter().find(|(t, _)| t == "R").map(|(_, x)| *x);
    assert_eq!(
        right_x,
        Some(106.0),
        "auto pane must fit content: {texts:?}"
    );
}

#[test]
fn splitter_star_lengths_share_remaining_proportionally() {
    use sagui_widgets::{GridLength, hsplitter_lengths};

    // 1:2 star split of avail 394 => first ~131.33, bar at that x.
    let first = RwSignal::new(GridLength::Star(1.0));
    let second = RwSignal::new(GridLength::Star(2.0));
    let mut app = TestHarness::new(
        hsplitter_lengths(first, second, label("L"), label("R")).bar_thickness(6.0),
    )
    .with_size(400.0, 100.0);
    app.pump_frame();
    let texts = text_x_positions(&app);
    let right_x = texts
        .iter()
        .find(|(t, _)| t == "R")
        .map(|(_, x)| *x)
        .unwrap();
    let expected = 394.0 / 3.0 + 6.0;
    assert!(
        (right_x - expected).abs() < 1.0,
        "1:2 star split must put second pane at {expected}, got {right_x}"
    );
}

#[test]
fn splitter_drag_in_lengths_mode_converts_first_to_pixels() {
    use sagui_widgets::{GridLength, hsplitter_lengths};

    let first = RwSignal::new(GridLength::Star(1.0));
    let second = RwSignal::new(GridLength::Star(1.0));
    let mut app = TestHarness::new(
        hsplitter_lengths(first, second, label("L"), label("R")).bar_thickness(6.0),
    )
    .with_size(400.0, 100.0);
    // Drag divider from its 50% position (x~197+3) leftwards to x=100.
    app.drag(
        sagui_core::geometry::Point::new(200.0, 50.0),
        sagui_core::geometry::Point::new(103.0, 50.0),
    );
    match first.get() {
        GridLength::Px(px) => assert!(
            (px - 100.0).abs() < 2.0,
            "drag must write back Px near 100, got {px}"
        ),
        other => panic!("first length must convert to Px after drag, got {other:?}"),
    }
    // Star second pane must be preserved (not clobbered).
    assert_eq!(second.get(), GridLength::Star(1.0));
}

#[test]
fn label_trimming_ellipsizes_overflow() {
    use sagui_widgets::TextTrimming;

    // Same long label in a narrow fixed-width frame: without trimming the painted
    // text is the full string (hard-clipped); with CharacterEllipsis it ends in "...".
    let mut plain =
        TestHarness::new(label("This is an extremely long label caption").frame_size(90.0, 30.0))
            .with_size(200.0, 60.0);
    plain.pump_frame();
    let plain_text = plain.drawn_texts().join("");
    assert_eq!(plain_text, "This is an extremely long label caption");

    let mut trimmed = TestHarness::new(
        label("This is an extremely long label caption")
            .trimming(TextTrimming::CharacterEllipsis)
            .frame_size(90.0, 30.0),
    )
    .with_size(200.0, 60.0);
    trimmed.pump_frame();
    let text = trimmed.drawn_texts().join("");
    assert!(text.ends_with("..."), "must ellipsize, got: {text}");
    assert!(
        text.len() < "This is an extremely long label caption".len(),
        "must be shorter than the full text"
    );
}

#[test]
fn narrow_width_smoke_wrap_toolbar_and_scroll_content_have_no_overflow() {
    // Reproduces the original user-reported scenarios at a narrow 320px width:
    // 1. toolbar actions in a wrap_panel must wrap instead of clipping/overlapping
    // 2. growing document content in a scroll_viewer must not count as overflow
    let rows = RwSignal::new(
        (0..40)
            .map(|i| (i as u32, format!("Row {i}")))
            .collect::<Vec<_>>(),
    );
    let build = |height: f64| {
        TestHarness::new(vstack((
            wrap_panel((
                label("sagui Parity Showcase").bold().font_size(18.0),
                button("Toggle Theme"),
                button("Cycle Accent"),
                checkbox("Banner", RwSignal::new(true)),
                checkbox("Busy", RwSignal::new(false)),
                checkbox("DevTools", RwSignal::new(true)),
            ))
            .spacing(10.0),
            scroll_viewer(vstack((sagui_widgets::for_each_keyed(
                rows,
                |row: &(u32, String)| row.0,
                |_index, row| label(move || row.get().1.clone()),
            ),)))
            // A scroll viewer nested in a stack must be given a bounded size — stacks
            // measure children with infinite main-axis space, so an unconstrained viewer
            // would just grow to fit its content and never scroll (the classic WPF
            // anti-pattern, now surfaced by overflow diagnostics).
            .frame_size(280.0, height),
        )))
        .with_size(320.0, 240.0)
    };
    // The wrapped toolbar uses 92 DIP. The old fixture extended 2 DIP
    // below the window but inspected the initial frame's diagnostics.
    assert_eq!(build(150.0).performance_stats().overflow_count, 1);
    let app = build(148.0);
    assert_eq!(
        app.performance_stats().overflow_count,
        0,
        "properly structured narrow UI must have zero overflow warnings"
    );
}

#[test]
fn narrow_width_smoke_rigid_toolbar_still_overflows_and_is_counted() {
    // The counterexample proving the diagnostic has teeth: the OLD rigid-hstack
    // toolbar pattern at narrow width must still be flagged.
    let mut app = TestHarness::new(vstack((hstack((
        label("sagui Parity Showcase").bold().font_size(18.0),
        button("Toggle Theme"),
        button("Cycle Accent"),
        checkbox("Banner", RwSignal::new(true)),
        checkbox("Busy", RwSignal::new(false)),
        checkbox("DevTools", RwSignal::new(true)),
    ))
    .spacing(10.0),)))
    .with_size(320.0, 240.0);
    app.pump_frame();
    assert!(
        app.performance_stats().overflow_count > 0,
        "rigid toolbar overflow must be detected, got {}",
        app.performance_stats().overflow_count
    );
}

#[test]
fn dynamic_mount_disposes_state_and_node_refs_are_tree_local() {
    use sagui_core::{reactive::signal, tree::NodeRef};
    let key = signal(0);
    let last = signal(None);
    let reference = NodeRef::new();
    let copy = reference.clone();
    let mut ui = TestHarness::new(sagui_widgets::dyn_view(
        move || key.get(),
        move |_| {
            let value = signal(42);
            last.set(Some(value));
            label("owned").bind_ref(copy.clone())
        },
    ));
    let other = TestHarness::new(label("other"));
    assert!(reference.resolve(&other.tree).is_none());
    for i in 1..20 {
        assert!(reference.resolve(&ui.tree).is_some());
        let stale = last.get().unwrap();
        key.set(i);
        ui.pump_frame();
        assert!(!stale.is_alive());
    }
    drop(ui);
    assert!(reference.id().is_none());
    assert!(!last.get().unwrap().is_alive());
}
