#![cfg(feature = "headless")]
use sagui::{
    headless::{TestApp, TestHarness},
    prelude::*,
};

#[test]
fn order_and_composition() {
    let fired = signal(false);
    let a: sagui::widgets::Button = button("A")
        .margin(4)
        .width(100)
        .on_click(move || fired.set(true));
    let b: sagui::widgets::Button = button("B").on_click(|| {}).width(100).margin(4);
    let ui = TestHarness::new(
        col![
            a,
            b,
            None::<sagui::widgets::Button>,
            (),
            row![],
            stack![text("XY")],
            grid![text("G").grid_cell(0, 0)],
            dock![text("D")],
        ]
        .gap(2),
    );
    assert_eq!(ui.drawn_texts(), ["A", "B", "XY", "G", "D"]);
    assert_eq!(ui.performance_stats().overflow_count, 0);
}

#[test]
fn branch_lifetimes() {
    let open = signal(true);
    let n = signal(0);
    let mut ui = TestHarness::new(col![
        show(open, text("persistent")),
        when(open, move || {
            n.update(|x| *x += 1);
            text("conditional")
        }),
        switch(open, |on| if *on {
            button("on").boxed()
        } else {
            text("off").boxed()
        }),
    ]);
    assert_eq!(ui.drawn_texts(), ["persistent", "conditional", "on"]);
    open.set(false);
    ui.pump_frame();
    assert_eq!(ui.drawn_texts(), ["off"]);
    open.set(true);
    ui.pump_frame();
    assert_eq!(n.get(), 2);
}

#[test]
fn long_heterogeneous_child_lists() {
    macro_rules! long {
        ($name:ident) => {
            $name![
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("33"),
            ]
        };
    }
    for view in [long!(col).boxed(), long!(dock).boxed(), long!(grid).boxed()] {
        assert_eq!(TestHarness::new(view).drawn_texts().len(), 33);
    }
}

#[test]
fn remaining_space_and_scroll_width() {
    let mut footer = NodeId::default();
    let mut input = NodeId::default();
    let mut save = NodeId::default();
    let mut body = NodeId::default();
    let ui = TestHarness::new(
        col![
            text_input(signal(String::new()))
                .height(36)
                .capture_id(&mut input),
            scroll(text("Help text that needs to wrap inside this narrow scrolling form.").wrap())
                .flex(1)
                .capture_id(&mut body),
            row![spacer(), button("Save").capture_id(&mut save)]
                .height(40)
                .capture_id(&mut footer)
        ]
        .gap(8)
        .stretch(),
    )
    .with_size(170., 220.);
    assert_eq!(ui.bounds_of(footer).y1, 220.);
    assert_eq!(ui.bounds_of(body).height(), 128.);
    assert_eq!(ui.bounds_of(input).width(), 170.);
    assert_eq!(ui.bounds_of(save).x1, 170.);
    assert!(ui.drawn_texts().len() > 2);
    assert_eq!(ui.performance_stats().overflow_count, 0);
}

#[test]
fn fill_hug_fixed_and_weighted_limits() {
    let (mut a, mut b, mut c, mut d, mut e) = (
        NodeId::default(),
        NodeId::default(),
        NodeId::default(),
        NodeId::default(),
        NodeId::default(),
    );
    let ui = TestHarness::new(col![
        text_input(signal(String::new())).capture_id(&mut a),
        button("save").capture_id(&mut b),
        card(text("x")).width(65).capture_id(&mut c),
        row![
            spacer().flex(1).min_size(140, 0).capture_id(&mut d),
            spacer().flex(3).capture_id(&mut e)
        ]
        .fill_width(),
    ]);
    assert_eq!(ui.bounds_of(a).width(), 400.);
    assert!(ui.bounds_of(b).width() < 100.);
    assert_eq!(ui.bounds_of(c).width(), 65.);
    assert_eq!(ui.bounds_of(d).width(), 140.);
    assert_eq!(ui.bounds_of(e).width(), 260.);
}

#[test]
fn scroll_axes_and_unbounded_flex() {
    for (horizontal, both) in [(false, false), (true, false), (true, true)] {
        let mut child = NodeId::default();
        let viewer = scroll(
            col![
                text("A long sentence with words that wrap inside a narrow scroll viewer.")
                    .wrap()
                    .flex(1)
            ]
            .capture_id(&mut child),
        );
        let viewer = if both {
            viewer.both_axes()
        } else if horizontal {
            viewer.horizontal()
        } else {
            viewer
        };
        let ui = TestHarness::new(viewer).with_size(100., 120.);
        assert_eq!(ui.bounds_of(child).width() > 100., horizontal);
        assert_eq!(ui.drawn_texts().len() > 1, !horizontal);
    }
}

#[test]
fn actions_share_enablement_across_input_routes() {
    let hits = signal(0);
    let enabled = signal(true);
    let save = action("Save")
        .enabled(enabled)
        .shortcut(KeyChord::ctrl(Key::Char('s')))
        .run(move || hits.update(|n| *n += 1));
    let mut ui = TestHarness::new(col![
        menu_bar(vec![("File", vec![menu_item(save)])]),
        button(save).primary(),
        button(save).quiet().test_id("toolbar")
    ]);
    ui.press_key(Key::Char('s'), Modifiers::CTRL);
    assert_eq!(hits.get(), 1);
    ui.by_test_id("toolbar").click();
    assert_eq!(hits.get(), 2);
    ui.menu_item("File").click();
    ui.menu_item("Save").click();
    assert_eq!(hits.get(), 3);
    let TrayMenuItem::Action { on_click, .. } = save.tray_item() else {
        panic!()
    };
    on_click();
    assert_eq!(hits.get(), 4);
    enabled.set(false);
    ui.press_key(Key::Char('s'), Modifiers::CTRL);
    ui.by_test_id("toolbar").expect_disabled();
    on_click();
    assert_eq!(hits.get(), 4);
}
#[test]
fn scoped_theme_updates_do_not_change_siblings() {
    let theme = signal(Theme::sagui().dark());
    let mut ui = TestHarness::new(col![
        button("One").primary(),
        theme_scope(theme, button("Two").primary()),
    ]);
    let colors = |ui: &TestHarness| {
        ui.commands()
            .iter()
            .filter_map(|cmd| match cmd {
                sagui::core::render::RenderCommand::FillRoundedRect {
                    brush: Brush::Solid(c),
                    ..
                } => Some(*c),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        colors(&ui),
        [
            Theme::sagui().colors.primary,
            Theme::sagui().dark().colors.primary
        ]
    );
    theme.set(Theme::sagui().density(sagui::core::style::Density::Touch));
    ui.pump_frame();
    assert_eq!(colors(&ui), [Theme::sagui().colors.primary; 2]);
    assert_eq!(ui.button("Two").bounds().height(), 44.);
}

#[test]
fn dynamic_keyed_tabs_keep_visible_selection_and_live_pages() {
    let rows = signal(vec![1, 2, 3]);
    let selected = signal(Some(2));
    let builds = signal(0);
    let mut ui = TestHarness::builder().size(165, 180).mount(|| {
        keyed_tabs(
            rows,
            selected,
            |id| *id,
            |id| format!("Document number {id}"),
            move |id| {
                builds.update(|n| *n += 1);
                text(format!("Contents {id}"))
            },
        )
        .closable(true)
    });
    ui.tab("Document number 2").expect_visible();
    ui.tab("Document number 2").expect_selected();
    rows.set(vec![3, 1, 2]);
    ui.pump_frame();
    assert_eq!(builds.get(), 3);
    ui.expect_text("Contents 2");
    assert_eq!(selected.get(), Some(2));
    // The selected tab was last: the one before it takes over.
    rows.set(vec![3, 1]);
    ui.pump_frame();
    assert_eq!(selected.get(), Some(1));
    rows.set(Vec::new());
    ui.pump_frame();
    assert_eq!(selected.get(), None);
    rows.set(vec![2]);
    ui.pump_frame();
    assert_eq!(selected.get(), Some(2));
    assert_eq!(builds.get(), 4);
}
#[test]
fn custom_content_and_styled_buttons_route_as_one_action() {
    let n = signal(0);
    let mut ui = TestHarness::new(
        button("Save")
            .content(row![text("+"), text("Save")].gap(4))
            .margin(4)
            .primary()
            .danger()
            .on_click(move || n.update(|n| *n += 1))
            .style(|style, t, _| ButtonStyle {
                background: t.colors.success,
                foreground: t.colors.surface,
                ..style
            }),
    );
    ui.button("Save").click();
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(n.get(), 2);
}

#[test]
fn reactive_integer_modifiers_and_tooltip() {
    let padding = signal(4);
    let mut ui = TestHarness::new(
        col![
            button("Send")
                .margin(padding)
                .tooltip("Send the message")
                .width(100)
                .on_click(|| {})
        ]
        .gap(5),
    );
    assert_eq!(ui.button("Send").bounds().x0, 4.);
    padding.set(12);
    let b = ui.button("Send").bounds();
    assert_eq!(b.x0, 12.);
    ui.move_to(b.center());
    ui.advance_time(std::time::Duration::from_millis(500));
    assert!(ui.drawn_texts().contains(&"Send the message"));
    ui.move_to(Point::new(290., 100.));
    assert!(!ui.drawn_texts().contains(&"Send the message"));
}

#[test]
fn all_tab_variants_share_keyboard_and_close_behavior() {
    for style in [TabStyle::Underline, TabStyle::Card, TabStyle::Pill] {
        let closed = signal(None);
        let mut ui = TestHarness::builder().size(290, 120).mount(|| {
            tabs(
                signal(0),
                vec![
                    tab("First", text("A")),
                    tab("Disabled", text("B")).enabled(false),
                    tab("A very long final header label", text("C")),
                ],
            )
            .style(style)
            .on_close(move |i| closed.set(Some(i)))
        });
        ui.press_key(Key::Tab, Modifiers::empty());
        ui.press_key(Key::Right, Modifiers::empty());
        ui.tab("A very long final header label").expect_selected();
        ui.tab("A very long final header label").expect_visible();
        let b = ui.tab("A very long final header label").bounds();
        ui.click_at(Point::new(b.x1 - 9., b.center().y));
        assert_eq!(closed.get(), Some(2));
    }
}

#[cfg(all(feature = "locale-en", feature = "locale-pt-br"))]
#[test]
fn responsive_locale_matrix() {
    use sagui::localization::packs;
    for width in [320, 480, 800, 1280] {
        for scale in [1., 1.25, 1.5, 2.] {
            for theme in [Theme::sagui(), Theme::sagui().dark()] {
                for (locale, title, save) in [
                    (packs::english(), "Settings", "Save"),
                    (packs::brazilian_portuguese(), "Configurações", "Salvar"),
                ] {
                    let mut ui=TestHarness::builder().size(width,480).scale(scale).locale(locale).theme(theme).mount(||{
                        let name=signal(String::new());
                        let saved=signal(false);
                        col![
                            text(title).heading(),
                            scroll(col![
                                card(col![text("The long description wraps inside this card even in the narrowest supported viewport.").wrap(), text_input(name).label("Name")].gap(8)),
                                show(false,button(save)),
                                grid![text("One").grid_cell(0,0),text("Two").grid_cell(0,1),text("Details").grid_cell(1,0).col_span(2)].columns([GridLength::Auto,GridLength::STAR]).rows([GridLength::Auto, GridLength::Auto]).gap(4),
                                wrap_panel((button("First action"),button("Second action"),button("More actions"))).gap(6),
                            ].gap(10)).flex(1),
                            row![spacer(),button(save).primary().on_click(move ||saved.set(true))].fill_width(),
                            show(saved,text("OK")),
                        ].gap(10).padding(16)
                    });
                    ui.input("Name").fill("Ada");
                    ui.button(save).click();
                    ui.expect_text("OK");
                    ui.expect_no_overflow();
                    ui.assert_accessible();
                }
            }
        }
    }
}

#[test]
fn common_state_modifiers_follow_call_order() {
    let mut ui = TestHarness::new(col![
        checkbox("One", signal(false)).disabled(true).enabled(true),
        checkbox("Two", signal(false)).enabled(true).disabled(true),
        text_input(signal(String::new()))
            .disabled(true)
            .label("Note"),
    ]);
    ui.checkbox("One").expect_enabled();
    ui.checkbox("Two").expect_disabled();
    ui.input("Note").expect_disabled();
}

#[test]
fn gap_spaces_the_items_of_a_dynamic_list_whatever_way_they_run() {
    let item = |label: &'static str| text(label).frame_size(20, 20);
    let mut ui = TestApp::builder().size(200, 200).mount(move || {
        col![
            for_each_keyed(vec!["a", "b"], |s| *s, move |_, s| item(s.get_untracked())).gap(30),
            for_each(vec!["c", "d"], move |_, s| item(s))
                .horizontal(4)
                .gap(10),
        ]
        .gap(0)
    });
    ui.run_until_idle();
    assert_eq!(ui.by_text("b").bounds().y0, 50.);
    let (c, d) = (ui.by_text("c").bounds(), ui.by_text("d").bounds());
    assert_eq!((d.x0 - c.x1, d.y0), (10., c.y0));
}
