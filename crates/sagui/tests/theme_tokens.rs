//! Every public widget takes its colours, corners, text sizes and control
//! heights from the theme. The theme here gives each token a value no default
//! has, so that whatever a widget paints on its own account stands out.
#![cfg(feature = "headless")]

use sagui::core::command::KeyChord;
use sagui::core::render::{Icon, PathGeometry, RenderCommand};
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::collections::BTreeSet;

/// Text sizes of the test theme; nothing else may be painted.
const SIZES: [f64; 6] = [41.0, 43.0, 47.0, 53.0, 59.0, 61.0];

/// Below this a corner is not one of the theme's, which are all 25 or more.
const SMALL_CORNER: f64 = 20.0;

/// Every colour of the test theme has this green channel.
const GREEN: u8 = 7;

/// The icon size of the test theme. Corners of anything this small belong to
/// the drawing of an icon.
const ICON: f64 = 40.0;

fn theme() -> Theme {
    Theme::indigo().configure(|t| {
        let mut n = 0u8;
        let mut next = || {
            n += 1;
            Color::rgb(30 + n * 5, GREEN, 250 - n * 5)
        };
        let c = &mut t.colors;
        for color in [
            &mut c.window,
            &mut c.surface,
            &mut c.surface_raised,
            &mut c.hover,
            &mut c.pressed,
            &mut c.text,
            &mut c.muted,
            &mut c.disabled_text,
            &mut c.disabled_fill,
            &mut c.hairline,
            &mut c.control,
            &mut c.field,
            &mut c.field_bottom,
            &mut c.accent,
            &mut c.on_accent,
            &mut c.accent_ink,
            &mut c.selection,
            &mut c.selection_inactive,
            &mut c.pill,
            &mut c.on_pill,
            &mut c.primary,
            &mut c.primary_hover,
            &mut c.primary_pressed,
            &mut c.on_primary,
            &mut c.danger,
            &mut c.success,
            &mut c.warning,
            &mut c.danger_soft,
            &mut c.success_soft,
            &mut c.warning_soft,
            &mut c.focus_ring,
            &mut c.focus_soft,
            &mut c.tree_line,
            &mut c.track,
            &mut c.scrollbar,
            &mut c.shadow,
            &mut c.scrim,
        ] {
            *color = next();
        }
        let m = &mut t.metrics;
        m.control_height = 90.0;
        m.row_height = 80.0;
        m.check_size = 44.0;
        m.icon_size = ICON as f32;
        m.radius = 31.0;
        m.container_radius = 37.0;
        m.check_radius = 29.0;
        m.gap_label = 13.0;
        m.gap_field = 17.0;
        m.gap_section = 23.0;
        m.window_padding = 27.0;
        let text = |style: &mut sagui::core::style::TextStyle, size: f32| {
            style.size = size;
            style.line_height = size + 8.0;
        };
        text(&mut t.typography.title, 61.0);
        text(&mut t.typography.heading, 59.0);
        text(&mut t.typography.body, 47.0);
        text(&mut t.typography.label, 43.0);
        text(&mut t.typography.caption, 41.0);
        text(&mut t.typography.code, 53.0);
        t.button.height = 92.0;
        t.button.radius = 33.0;
        t.button.padding_x = 19.0;
        t.input.height = 94.0;
        t.input.radius = 35.0;
        t.input.padding_x = 21.0;
        t.check.size = 46.0;
        t.check.radius = 29.0;
        t.check.gap = 15.0;
        t.container.radius = 39.0;
        t.container.padding = 25.0;
        t.row.height = 82.0;
        t.row.radius = 27.0;
        t.row.padding_x = 18.0;
        t.floating.radius = 36.0;
        t.floating.padding = 11.0;
        t.floating.row_height = 84.0;
        t.floating.row_radius = 25.0;
    })
}

fn mount<V: View + 'static>(view: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(1400, 1400)
        .theme(theme())
        .mount(move || vstack((view(),)))
}

/// What a frame paints that the theme did not say.
fn leaks(ui: &TestApp) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for command in ui.commands() {
        let mut colors: Vec<Color> = Vec::new();
        let mut brush = |b: &sagui::core::color::Brush| match b {
            sagui::core::color::Brush::Solid(c) => colors.push(*c),
            sagui::core::color::Brush::LinearGradient(g) => {
                colors.extend(g.stops.iter().map(|s| s.color))
            }
            sagui::core::color::Brush::RadialGradient(g) => {
                colors.extend(g.stops.iter().map(|s| s.color))
            }
        };
        match command {
            RenderCommand::FillRect { brush: b, .. }
            | RenderCommand::StrokeRect { brush: b, .. }
            | RenderCommand::FillPath { brush: b, .. }
            | RenderCommand::StrokePath { brush: b, .. } => brush(b),
            RenderCommand::FillRoundedRect { rect, brush: b }
            | RenderCommand::StrokeRoundedRect { rect, brush: b, .. } => {
                brush(b);
                let size = rect.rect();
                let round = size.width().min(size.height()) / 2.0;
                let radius = rect.radii().top_left.max(rect.radii().bottom_right);
                let drawing = size.width() <= ICON && size.height() <= ICON;
                if !drawing && radius > 0.0 && radius < SMALL_CORNER && (radius - round).abs() > 1.5
                {
                    found.insert(format!(
                        "corner {radius} on {:.0}x{:.0}",
                        size.width(),
                        size.height()
                    ));
                }
            }
            RenderCommand::DrawLine { color, .. }
            | RenderCommand::FillCircle { color, .. }
            | RenderCommand::StrokeCircle { color, .. } => colors.push(*color),
            RenderCommand::DrawText {
                text,
                font_size,
                color,
                ..
            } => {
                colors.push(*color);
                if !SIZES.iter().any(|s| (s - font_size).abs() < 0.01) {
                    found.insert(format!("text size {font_size} ({text:?})"));
                }
            }
            _ => {}
        }
        for c in colors {
            if c.a != 0 && c.g != GREEN {
                found.insert(format!("colour {},{},{},{}", c.r, c.g, c.b, c.a));
            }
        }
    }
    found
}

/// Looks at a widget at rest, then under the pointer and with keyboard focus.
fn look(ui: &mut TestApp) -> BTreeSet<String> {
    let mut found = leaks(ui);
    for y in [10.0, 40.0, 60.0, 130.0, 250.0] {
        for x in [20.0, 60.0, 200.0] {
            ui.move_to(Point::new(x, y));
            found.extend(leaks(ui));
        }
    }
    ui.press_key(Key::Tab, Modifiers::empty());
    found.extend(leaks(ui));
    found
}

type Case = (&'static str, Box<dyn Fn() -> BTreeSet<String>>);

fn plain<V: View + 'static>(name: &'static str, view: impl Fn() -> V + 'static) -> Case {
    (name, Box::new(move || look(&mut mount(&view))))
}

/// A widget that shows more once it is used: a popup, a tooltip.
fn used<V: View + 'static>(
    name: &'static str,
    view: impl Fn() -> V + 'static,
    action: impl Fn(&mut TestApp) + 'static,
) -> Case {
    (
        name,
        Box::new(move || {
            let mut ui = mount(&view);
            let mut found = leaks(&ui);
            let closed = ui.commands().len();
            action(&mut ui);
            assert!(ui.commands().len() > closed, "{name} did not open");
            found.extend(leaks(&ui));
            found.extend(look(&mut ui));
            found
        }),
    )
}

/// Presses near the top left corner, where the only widget starts.
fn press(ui: &mut TestApp) {
    ui.click_at(Point::new(30.0, 40.0));
}

fn right_press(ui: &mut TestApp) {
    ui.right_click_at(Point::new(30.0, 40.0));
}

fn items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Open", |_| {}).shortcut("Ctrl+O"),
        MenuItem::checkable("Wrap", signal(true)),
        MenuItem::separator(),
        MenuItem::submenu("More", vec![MenuItem::action("Other", |_| {})]),
    ]
}

fn texts() -> Vec<String> {
    vec!["One".into(), "Two".into(), "Three".into()]
}

const DASH: Icon = Icon::from_data(&[0, 40, 120, 1, 200, 120]);

fn cases() -> Vec<Case> {
    vec![
        plain("badge, count_pill", || {
            vstack((badge("New"), count_pill(3usize)))
        }),
        plain("border", || {
            border(label("in")).background(theme().colors.surface)
        }),
        plain("card", || card(label("in"))),
        plain("breadcrumbs", || {
            breadcrumbs(vec![crumb("Home"), crumb("Page")])
        }),
        plain("button", || {
            vstack((
                button("Go"),
                button("Primary").primary(),
                button("Off").enabled(false),
                localized_button(sagui::localization::Message::Paste),
                icon_button(DASH, "Dash"),
            ))
        }),
        plain("repeat_button, button_group", || {
            vstack((
                repeat_button("Again"),
                button_group((button("A"), button("B"))),
            ))
        }),
        plain("toggle_button", || {
            vstack((
                toggle_button("Bold", signal(true)),
                toggle_button("Italic", signal(false)),
            ))
        }),
        used(
            "split_button",
            || split_button("Save", |_| {}, items()),
            |ui| {
                let b = ui.button("Save").bounds();
                ui.click_at(Point::new(b.x1 - 8.0, b.center().y));
            },
        ),
        used(
            "drop_down_button",
            || drop_down_button("Menu", items()),
            press,
        ),
        plain("checkbox", || {
            vstack((
                checkbox("On", signal(true)),
                checkbox("Off", signal(false)),
                checkbox("Disabled", signal(true)).enabled(false),
            ))
        }),
        plain("radio_button, radio_group", || {
            vstack((
                radio_button("One", 1, signal(1)),
                radio_group([1, 2], signal(2)),
            ))
        }),
        plain("toggle_switch", || {
            vstack((
                toggle_switch("On", signal(true)),
                toggle_switch("Off", signal(false)).enabled(false),
            ))
        }),
        plain("slider, range_slider", || {
            vstack((
                slider(signal(0.5), 0.0, 1.0),
                range_slider(signal((0.2, 0.8)), 0.0, 1.0),
            ))
        }),
        plain("segmented", || segmented([0usize, 1], signal(0))),
        plain("progress_bar, progress_ring", || {
            vstack((progress_bar(0.4), progress_ring()))
        }),
        plain("skeleton, skeleton_text", || {
            vstack((skeleton().size(200.0, 100.0), skeleton_text(3)))
        }),
        plain("empty_state", || {
            empty_state("Nothing")
                .description("Yet")
                .action(button("Add"))
        }),
        plain("label, text_block", || {
            vstack((
                label("Plain"),
                label("Muted").muted(),
                text_block("Block of text"),
                access_text("_File"),
                markup_text_block(vec![Run::new("some "), Run::new("bold").bold()]),
            ))
        }),
        plain("syntax_viewer (highlighting is its own palette)", || {
            syntax_viewer("plain")
        }),
        plain("glyph, prompt_icon, icon", || {
            vstack((
                glyph(GlyphKind::ChevronDown),
                prompt_icon(PromptIconKind::Info),
                prompt_icon(PromptIconKind::Error),
                icon(DASH),
            ))
        }),
        plain(
            "shape_rect, path_shape, canvas, custom_paint, image_view",
            || {
                // These paint what they are given, and nothing when given nothing.
                vstack((
                    shape_rect(40.0, 20.0).fill(theme().colors.accent),
                    path_shape(PathGeometry::new()),
                    canvas(Vec::new()),
                    custom_paint(40.0, 20.0, |_, _| {}),
                ))
            },
        ),
        plain("image_view with a border", || {
            image_view(ImageData::from_rgba(2, 2, vec![0u8; 16]))
                .bordered()
                .size(200.0, 100.0)
        }),
        plain("separators", || vstack((hseparator(), vseparator()))),
        plain("group_box", || group_box("Group", label("in"))),
        plain("expander", || {
            vstack((
                expander("Open", signal(true), label("in")),
                expander("Shut", signal(false), label("in")),
            ))
        }),
        plain("splitters", || {
            vstack((
                hsplitter(signal(0.5), label("a"), label("b")).frame_height(200.0),
                vsplitter(signal(0.5), label("a"), label("b")).frame_height(200.0),
            ))
        }),
        plain("layouts", || {
            vstack((
                hstack((label("h"), spacer())),
                sagui::widgets::layers((label("layer"),)),
                wrap_panel((label("wrap"),)),
                uniform_grid((label("u"),)),
                dock_panel((label("top").dock_top(), label("fill"))),
                viewbox(label("box")).frame_height(100.0),
                window_drag_area(label("drag")),
            ))
        }),
        plain("scroll_viewer", || {
            scroll_viewer(vstack((
                label("one").frame_height(600.0),
                label("two").frame_height(600.0),
            )))
            .frame_height(300.0)
        }),
        plain(
            "shadow_decorator, drop_zone, busy_indicator, adorner_layer",
            || {
                vstack((
                    shadow_decorator(label("shadow")),
                    drop_zone(label("drop here")),
                    busy_indicator(true, label("busy")),
                    adorner_layer(label("adorned"), |_, _| {}),
                ))
            },
        ),
        plain(
            "show, either, for_each, responsive, transition_content",
            || {
                vstack((
                    show(true, label("shown")),
                    either(false, label("a"), label("b")),
                    for_each(vec![1, 2], |_, n| label(n.to_string())),
                    responsive(|_| label("wide")),
                    transition_content(|| 0, ContentTransitionKind::Fade, |_| label("t")),
                ))
            },
        ),
        plain("form, field, submit and reset", || {
            form((
                field("Name", text_box(signal(String::new()))),
                submit_button("Send"),
                reset_button("Clear"),
            ))
        }),
        plain("tool_bar", || tool_bar((button("A"), button("B")))),
        used("menu_bar", || menu_bar(vec![("File", items())]), press),
        used(
            "context_menu, popup_menu",
            || context_menu(button("Area"), items()),
            right_press,
        ),
        plain("popup", || {
            popup(signal(true), button("Anchor"), || label("in the popup"))
        }),
        plain("dialog, dialog_buttons", || {
            dialog(signal(true), || {
                vstack((
                    label("Sure?"),
                    dialog_buttons((button("No"), button("Yes"))),
                ))
            })
            .title("Title")
        }),
        plain("message_box_view", || {
            message_box_view(
                "Title",
                "Message",
                PromptIconKind::Warning,
                Some(("Again", signal(false))),
                vec![MessageButton::new(
                    "Fine",
                    MessageButtonRole::Accept,
                    |_| {},
                )],
            )
        }),
        plain("file_dialog_view", || {
            file_dialog_view(
                "Open",
                signal(String::from("/tmp")),
                signal(texts()),
                signal(Some(0)),
                |_, _| {},
                |_| {},
            )
        }),
        used(
            "tooltip",
            || tooltip(button("Hint"), "What it does"),
            |ui| {
                ui.move_to(Point::new(30.0, 40.0));
                ui.advance_time(std::time::Duration::from_secs(2));
            },
        ),
        used(
            "tooltip_view",
            || tooltip_view(button("Hint"), || label("rich")),
            |ui| {
                ui.move_to(Point::new(30.0, 40.0));
                ui.advance_time(std::time::Duration::from_secs(2));
            },
        ),
        (
            "toast_host",
            Box::new(|| {
                let notes = std::rc::Rc::new(std::cell::Cell::new(None));
                let out = notes.clone();
                let mut ui = TestApp::builder()
                    .size(1400, 1400)
                    .theme(theme())
                    .mount(move || {
                        let handle = toasts();
                        out.set(Some(handle));
                        toast_host(handle, label("page"))
                    });
                let notes: Toasts = notes.get().unwrap();
                notes.show("Saved").persistent();
                notes.success("Done").persistent();
                notes.danger("Failed").persistent();
                ui.pump_frame();
                look(&mut ui)
            }),
        ),
        plain("navigation_view", || {
            navigation_view(signal(0), vec![nav_item("Home", label("page")).badge("7")])
                .frame_height(500.0)
        }),
        plain("tab_control", || {
            vstack((
                tab_control(
                    signal(0),
                    vec![tab_item("One", label("1")), tab_item("Two", label("2"))],
                )
                .frame_height(200.0),
                tab_control(signal(0), vec![tab_item("One", label("1"))])
                    .style(TabStyle::Card)
                    .frame_height(200.0),
            ))
        }),
        plain("numeric_up_down", || numeric_up_down(signal(3i32))),
        plain("text_box", || {
            vstack((
                text_box(signal(String::from("typed"))),
                text_box(signal(String::new())).placeholder("hint"),
            ))
        }),
        plain("password_box", || {
            password_box(signal(String::from("secret")))
        }),
        plain("multi_line_text_box", || {
            multi_line_text_box(signal(String::from("one\ntwo"))).frame_height(300.0)
        }),
        used("combo_box", || combo_box(signal(0), texts()), press),
        used("select", || select(signal(texts()), |s| s.clone()), press),
        used(
            "color_picker",
            || color_picker(signal(Color::rgb(30, GREEN, 30))),
            press,
        ),
        plain("calendar", || {
            calendar(signal(SimpleDate::new(2026, 12, 24)))
        }),
        used(
            "date_picker",
            || date_picker(signal(SimpleDate::new(2026, 12, 24))),
            press,
        ),
        used(
            "date_range_picker",
            || date_range_picker(signal(None)),
            press,
        ),
        plain("time_input", || time_input(signal(None))),
        plain("list", || {
            list(signal(texts()), |s| s.clone()).frame_height(400.0)
        }),
        plain("virtual_list, virtual_grid", || {
            vstack((
                virtual_list(20usize, |i| label(format!("Line {i}"))).frame_height(300.0),
                virtual_grid(20usize, 200.0, 100.0, |i| label(format!("Cell {i}")))
                    .frame_height(300.0),
            ))
        }),
        plain("list_box", || {
            list_box(signal(Some(0)), signal(texts())).frame_height(400.0)
        }),
        plain("items_control", || {
            items_control(texts(), |_, s| label(s.clone()))
        }),
        plain("grid", || grid((label("cell"),))),
        plain("grid_view", || {
            grid_view(
                vec![GridColumn::new("Name", 200.0)],
                signal(vec![vec!["a".to_owned()], vec!["b".to_owned()]]),
                signal(Some(0)),
            )
            .frame_height(400.0)
        }),
        plain("table", || {
            table(signal(texts()), |s| s.clone())
                .columns([Column::text("Name", |s: &String| s)])
                .frame_height(500.0)
        }),
        plain("tree", || {
            tree(signal(texts()), |s| s.clone())
                .format_label(String::clone)
                .frame_height(500.0)
        }),
        plain("tree_view", || {
            tree_view(
                signal(None),
                signal(vec![TreeNode::branch(
                    "a",
                    "A",
                    true,
                    vec![TreeNode::leaf("b", "B")],
                )]),
            )
            .frame_height(400.0)
        }),
        plain("command_palette", || {
            command_palette()
                .group(
                    "File",
                    [action("Save").shortcut(KeyChord::ctrl(Key::Char('s')))],
                )
                .actions([action("Off").enabled(false), action("Settings")])
                .open(signal(true))
        }),
        plain("dev_tools_overlay", || {
            dev_tools_overlay(true, label("app")).frame_height(800.0)
        }),
    ]
}

/// Colours a widget works out or is given rather than reads from the theme.
/// Every entry says why.
fn expected(case: &str, leak: &str) -> bool {
    let colors: &[[u8; 3]] = match case {
        // `Theme::foreground_on`: black or white, whichever reads on the fill.
        "glyph, prompt_icon, icon" | "message_box_view" => &[[255, 255, 255], [0, 0, 0]],
        // The colours on offer are what the widget is for.
        "color_picker" => &[
            [37, 99, 235],
            [220, 38, 38],
            [22, 163, 74],
            [234, 179, 8],
            [147, 51, 234],
            [236, 72, 153],
            [15, 23, 42],
            [248, 250, 252],
            [0, 0, 0],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [0, 255, 255],
            [255, 255, 0],
            [255, 0, 255],
            [255, 255, 255],
        ],
        _ => &[],
    };
    colors
        .iter()
        .any(|[r, g, b]| leak == format!("colour {r},{g},{b},255"))
}

/// Widgets that still paint on their own account, in files that belong to work
/// under way. Take a name out once its widget is clean; the test says when.
const PENDING: &[&str] = &[
    "combo_box",
    "list_box",
    // Its two lists are `list_box`.
    "file_dialog_view",
    "grid_view",
    "tree_view",
];

#[test]
fn every_public_widget_paints_from_the_theme() {
    let mut failed = String::new();
    for (name, run) in cases() {
        let mut found = run();
        found.retain(|leak| !expected(name, leak));
        if PENDING.contains(&name) {
            if found.is_empty() {
                failed.push_str(&format!("\n{name}: is clean, take it out of PENDING"));
            }
        } else if !found.is_empty() {
            failed.push_str(&format!("\n{name}:"));
            for leak in found.iter().take(12) {
                failed.push_str(&format!("\n    {leak}"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed}");
}

/// How far down `view` pushes what comes after it.
fn height_of<V: View + 'static>(view: V) -> f64 {
    let mut ui = mount(move || vstack((view, button("Below"))).spacing(0.0));
    ui.button("Below").bounds().y0
}

#[test]
fn control_heights_come_from_the_theme() {
    let text = || signal(String::new());
    let found = [
        ("button", height_of(button("Go")), 92.0),
        ("repeat_button", height_of(repeat_button("Go")), 92.0),
        (
            "toggle_button",
            height_of(toggle_button("Go", signal(true))),
            92.0,
        ),
        (
            "split_button",
            height_of(split_button("Go", |_| {}, items())),
            92.0,
        ),
        (
            "drop_down_button",
            height_of(drop_down_button("Go", items())),
            92.0,
        ),
        ("text_box", height_of(text_box(text())), 94.0),
        ("password_box", height_of(password_box(text())), 94.0),
        (
            "numeric_up_down",
            height_of(numeric_up_down(signal(1i32))),
            94.0,
        ),
        (
            "select",
            height_of(select(signal(texts()), |s| s.clone())),
            94.0,
        ),
        (
            "date_picker",
            height_of(date_picker(signal(SimpleDate::new(2026, 12, 24)))),
            94.0,
        ),
        (
            "date_range_picker",
            height_of(date_range_picker(signal(None))),
            94.0,
        ),
        ("time_input", height_of(time_input(signal(None))), 94.0),
    ];
    let wrong: Vec<_> = found
        .iter()
        .filter(|(_, got, want)| (got - want).abs() > 0.5)
        .collect();
    assert!(wrong.is_empty(), "(widget, height, expected): {wrong:?}");
}

/// Where `text` starts, from the left of the widget.
fn text_x<V: View + 'static>(text: &str, view: V) -> f64 {
    let ui = mount(move || view);
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::DrawText {
                text: drawn,
                origin,
                ..
            } if drawn == text => Some(origin.x),
            _ => None,
        })
        .unwrap_or(f64::NAN)
}

#[test]
fn paddings_and_gaps_come_from_the_theme() {
    let found = [
        // input.padding_x
        (
            "text_box",
            text_x("in", text_box(signal(String::from("in")))),
            21.0,
        ),
        // check.size + check.gap
        ("checkbox", text_x("in", checkbox("in", signal(true))), 61.0),
        (
            "radio_button",
            text_x("in", radio_button("in", 1, signal(1))),
            61.0,
        ),
        // container.padding
        ("card", text_x("in", card(label("in"))), 25.0),
        (
            "group_box",
            text_x("in", group_box("Group", label("in"))),
            25.0,
        ),
        (
            "expander",
            text_x("in", expander("Open", signal(true), label("in"))),
            25.0,
        ),
        // floating.padding around the rows, then row.padding_x
        (
            "list",
            text_x(
                "in",
                list(signal(vec!["in".to_owned()]), |s| s.clone())
                    .format_label(String::clone)
                    .frame_height(300.0),
            ),
            29.0,
        ),
    ];
    let wrong: Vec<_> = found
        .iter()
        .filter(|(_, got, want)| got.is_nan() || (got - want).abs() > 1.5)
        .collect();
    assert!(wrong.is_empty(), "(widget, x, expected): {wrong:?}");
}
