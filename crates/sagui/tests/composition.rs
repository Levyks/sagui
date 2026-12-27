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
    let footer_ref = sagui::core::tree::NodeRef::new();
    let input_ref = sagui::core::tree::NodeRef::new();
    let save_ref = sagui::core::tree::NodeRef::new();
    let body_ref = sagui::core::tree::NodeRef::new();
    let ui = TestHarness::new(
        col![
            text_input(signal(String::new()))
                .height(36)
                .bind_ref(input_ref.clone()),
            scroll(text("Help text that needs to wrap inside this narrow scrolling form.").wrap())
                .flex(1)
                .bind_ref(body_ref.clone()),
            row![spacer(), button("Save").bind_ref(save_ref.clone())]
                .height(40)
                .bind_ref(footer_ref.clone())
        ]
        .gap(8)
        .stretch(),
    )
    .with_size(170., 220.);
    let input = input_ref.id().unwrap();
    let body = body_ref.id().unwrap();
    let save = save_ref.id().unwrap();
    let footer = footer_ref.id().unwrap();
    assert_eq!(ui.bounds_of(footer).y1, 220.);
    assert_eq!(ui.bounds_of(body).height(), 128.);
    assert_eq!(ui.bounds_of(input).width(), 170.);
    assert_eq!(ui.bounds_of(save).x1, 170.);
    assert!(ui.drawn_texts().len() > 2);
    assert_eq!(ui.performance_stats().overflow_count, 0);
}

#[test]
fn fill_hug_fixed_and_weighted_limits() {
    let (a_ref, b_ref, c_ref, d_ref, e_ref) = (
        sagui::core::tree::NodeRef::new(),
        sagui::core::tree::NodeRef::new(),
        sagui::core::tree::NodeRef::new(),
        sagui::core::tree::NodeRef::new(),
        sagui::core::tree::NodeRef::new(),
    );
    let ui = TestHarness::new(col![
        text_input(signal(String::new())).bind_ref(a_ref.clone()),
        button("save").bind_ref(b_ref.clone()),
        card(text("x")).width(65).bind_ref(c_ref.clone()),
        row![
            spacer().flex(1).min_size(140, 0).bind_ref(d_ref.clone()),
            spacer().flex(3).bind_ref(e_ref.clone())
        ]
        .fill_width(),
    ]);
    let a = a_ref.id().unwrap();
    let b = b_ref.id().unwrap();
    let c = c_ref.id().unwrap();
    let d = d_ref.id().unwrap();
    let e = e_ref.id().unwrap();
    assert_eq!(ui.bounds_of(a).width(), 400.);
    assert!(ui.bounds_of(b).width() < 100.);
    assert_eq!(ui.bounds_of(c).width(), 65.);
    assert_eq!(ui.bounds_of(d).width(), 140.);
    assert_eq!(ui.bounds_of(e).width(), 260.);
}

#[test]
fn scroll_axes_and_unbounded_flex() {
    for (horizontal, both) in [(false, false), (true, false), (true, true)] {
        let child_ref = sagui::core::tree::NodeRef::new();
        let viewer = scroll(
            col![
                text("A long sentence with words that wrap inside a narrow scroll viewer.")
                    .wrap()
                    .flex(1)
            ]
            .bind_ref(child_ref.clone()),
        );
        let viewer = if both {
            viewer.both_axes()
        } else if horizontal {
            viewer.horizontal()
        } else {
            viewer
        };
        let ui = TestHarness::new(viewer).with_size(100., 120.);
        let child = child_ref.id().unwrap();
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

/// A container's type does not grow with its children, so a deep page needs no
/// `.boxed()` to fit on the stack of a debug build: this is about 100 containers.
#[test]
fn containers_nest_deeply() {
    let mut page = card(text("the bottom"));
    let size = size_of_val(&page);
    for _ in 0..33 {
        page = card(col![row![text("a"), page].gap(4), text("b")]);
    }
    assert_eq!(size_of_val(&page), size);
    let ui = TestHarness::new(page).with_size(4000., 9000.);
    assert_eq!(ui.drawn_texts().len(), 67);
}

/// Where each text is drawn.
fn places(size: (u32, u32), view: impl View + 'static) -> Vec<(String, f64, f64)> {
    let ui = TestApp::builder().size(size.0, size.1).mount(move || view);
    let runs = ui.text_runs().into_iter();
    runs.map(|run| (run.text, run.bounds.x0, run.bounds.y0))
        .collect()
}

#[test]
fn a_hidden_child_takes_no_gap_and_no_cell() {
    let hidden = || show(false, badge("no"));
    macro_rules! same {
        ($make:expr) => {{
            let make = $make;
            let with = make(vec![
                hidden().boxed(),
                badge("A").boxed(),
                hidden().boxed(),
                badge("B").visible(false).boxed(),
                badge("C").boxed(),
                hidden().boxed(),
            ]);
            let without = make(vec![badge("A").boxed(), badge("C").boxed()]);
            assert_eq!(places((300, 200), with), places((300, 200), without));
        }};
    }
    type Views = Vec<AnyView>;
    same!(|views: Views| wrap_panel(views).gap(8).boxed());
    same!(|views: Views| wrap_panel(views).gap(8).align_controls().boxed());
    same!(|views: Views| uniform_grid(views).columns(2).spacing(8.0).boxed());
    same!(|views: Views| uniform_grid(views).spacing(8.0).boxed());
    same!(|views: Views| uniform_grid(views)
        .min_column_width(100.0)
        .spacing(8.0)
        .boxed());
    same!(|views: Views| tool_bar(views).gap(8.0).boxed());
    same!(|views: Views| button_group(views).boxed());

    // The items of a `for_each`, by whether they show.
    let items = |all: bool| {
        let items = if all { vec![0, 1, 0, 2, 0] } else { vec![1, 2] };
        for_each(items, |_, n: &i32| show(*n > 0, badge(format!("{n}"))))
    };
    let at = |view: AnyView| places((300, 200), view);
    assert_eq!(at(items(true).boxed()), at(items(false).boxed()));
    let row = |all| items(all).horizontal(8.0).boxed();
    assert_eq!(at(row(true)), at(row(false)));
    let wrapped = |all| items(all).wrap(8.0, 8.0).boxed();
    assert_eq!(at(wrapped(true)), at(wrapped(false)));

    let with = dock_panel((
        text("side").dock_left(),
        hidden().dock_left(),
        text("top").dock_top(),
        show(false, text("no")).dock_bottom(),
        text("rest"),
    ));
    let without = dock_panel((
        text("side").dock_left(),
        text("top").dock_top(),
        text("rest"),
    ));
    assert_eq!(
        places((300, 200), with.spacing(8.0)),
        places((300, 200), without.spacing(8.0))
    );
}

#[test]
fn a_hidden_button_of_a_group_leaves_no_line_and_no_room() {
    let shown = signal(true);
    let mut ui = TestApp::builder().size(300, 100).mount(move || {
        col![button_group((
            button("Day").on_click(|| {}),
            button("Week").on_click(|| {}).visible(shown),
            button("Month").on_click(|| {}),
        ))]
    });
    let lines = |ui: &TestApp| {
        let commands = ui.commands().iter();
        commands
            .filter(|c| matches!(c, sagui::core::render::RenderCommand::DrawLine { .. }))
            .count()
    };
    let before = (lines(&ui), ui.button("Month").bounds().x0);
    shown.set(false);
    ui.pump_frame();
    assert_eq!(lines(&ui) + 1, before.0);
    assert!(ui.button("Month").bounds().x0 < before.1 - 20.0);
}

#[test]
fn an_alignment_and_a_margin_count_in_every_slot() {
    use sagui::core::{geometry::Rect, style::Alignment::*};
    // The box of the view, and its size on its own.
    let place = |make: &dyn Fn(AnyView) -> AnyView, view: AnyView| {
        let view = make(view.test_id("it").boxed());
        let mut ui = TestApp::builder().size(400, 300).mount(move || view);
        ui.expect_no_overflow();
        ui.by_test_id("it").bounds()
    };
    let own = {
        let mut ui = TestApp::builder()
            .size(400, 300)
            .mount(|| col![row![text("middle").test_id("it")]]);
        ui.by_test_id("it").bounds().size()
    };
    // Each gives its child all of the area on the right.
    type Slot = (&'static str, Box<dyn Fn(AnyView) -> AnyView>, Rect);
    let whole = Rect::new(0.0, 0.0, 400.0, 300.0);
    let slots: Vec<Slot> = vec![
        ("root", Box::new(|v| v), whole),
        (
            "rest of a dock",
            Box::new(|v| dock![spacer().height(40).dock_top(), v].boxed()),
            Rect::new(0.0, 40.0, 400.0, 300.0),
        ),
        ("stack", Box::new(|v| stack![v].boxed()), whole),
        (
            "show in a flexible border",
            Box::new(|v| {
                col![border(show(true, v)).padding(10).flex(1)]
                    .stretch()
                    .boxed()
            }),
            Rect::new(10.0, 10.0, 390.0, 290.0),
        ),
        (
            "splitter",
            Box::new(|v| vsplitter(signal(0.5), v, text("below")).boxed()),
            Rect::new(0.0, 0.0, 400.0, 149.5),
        ),
    ];
    for (name, make, slot) in &slots {
        for (at, along) in [(Start, 0.0), (Center, 0.5), (End, 1.0)] {
            let view = text("middle").align_self(at, at).margin(5).boxed();
            let found = place(make, view);
            let x = slot.x0 + 5.0 + (slot.width() - 10.0 - own.width) * along;
            let y = slot.y0 + 5.0 + (slot.height() - 10.0 - own.height) * along;
            let near = (found.x0 - x).abs() < 1.5 && (found.y0 - y).abs() < 1.5;
            assert!(near, "{name} {at:?}: {found:?}, wanted {x} {y}");
            let same = (found.width() - own.width).abs() + (found.height() - own.height).abs();
            assert!(same < 0.01, "{name} {at:?}: {found:?}");
        }
        // One without a side fills the slot, and so does a field.
        let filled = place(make, text("middle").boxed());
        assert!((filled.width() - slot.width()).abs() < 1.0, "{name}");
        assert!((filled.height() - slot.height()).abs() < 4.0, "{name}");
        let field = text_box(signal(String::new())).align_self(Center, Center);
        let field = place(make, field.boxed());
        if *name != "stack" {
            assert!((field.width() - slot.width()).abs() < 1.0, "{name}");
        }
        assert!(field.height() < 60.0, "{name}");
    }

    // A docked child across its edge, and a flexible one along its row or column.
    let docked = |v: AnyView| dock![v.dock_top(), spacer()].boxed();
    let found = place(&docked, text("middle").h_align(End).boxed());
    assert_eq!((found.x1, found.y0), (400.0, 0.0));
    let docked = |v: AnyView| dock![v.dock_left(), spacer()].boxed();
    let found = place(&docked, text("middle").v_align(End).boxed());
    assert_eq!((found.x0, found.y1), (0.0, 300.0));
    let row = |v: AnyView| row![spacer().width(100), v].boxed();
    let found = place(&row, text("middle").h_align(End).flex(1).boxed());
    assert_eq!(
        (found.x1, found.width().round()),
        (400.0, own.width.round())
    );
    let column = |v: AnyView| col![spacer().height(100), v].boxed();
    let found = place(&column, text("middle").v_align(End).flex(1).boxed());
    assert_eq!((found.y1, found.height()), (300.0, own.height));
}
