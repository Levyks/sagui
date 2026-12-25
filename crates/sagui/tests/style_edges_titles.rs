//! `.style` on the pickers and the code box, borders on single edges and
//! corners of their own radius, and fixed text that follows signals.
#![cfg(feature = "headless")]

use sagui::core::app::App;
use sagui::core::render::{PathOp, RenderCommand};
use sagui::core::tree::NodeFlags;
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;

const FILL: Color = Color::rgb(1, 2, 3);
const LINE: Color = Color::rgb(4, 5, 6);

fn flat(mut style: InputStyle, _: &Theme, _: NodeFlags) -> InputStyle {
    style.background = FILL;
    style.border = LINE;
    style.radius = 13.0;
    style
}

/// How many boxes are filled and outlined with the style of [`flat`].
fn restyled(ui: &TestApp) -> (usize, usize) {
    let mut found = (0, 0);
    for command in ui.commands() {
        match command {
            RenderCommand::FillRoundedRect { rect, brush }
                if *brush == FILL.into() && rect.radii().top_left == 13.0 =>
            {
                found.0 += 1;
            }
            RenderCommand::StrokeRoundedRect { brush, .. } if *brush == LINE.into() => {
                found.1 += 1;
            }
            _ => {}
        }
    }
    found
}

#[test]
fn every_field_takes_a_style() {
    let text = signal(None::<u32>);
    let ui = TestApp::new(
        col![
            select(signal(vec![1u32]), |n| *n)
                .selected(text)
                .style(flat),
            date_picker(signal(None::<SimpleDate>)).style(flat),
            date_range_picker(signal(None::<(SimpleDate, SimpleDate)>)).style(flat),
            time_input(signal(None::<SimpleTime>)).style(flat),
            color_picker(signal(Color::rgb(200, 0, 0))).style(flat),
            code_box("let x = 1;").height(60.0).style(flat),
        ]
        .gap(4.0),
    );
    assert_eq!(restyled(&ui), (6, 6));
}

#[test]
fn a_disabled_field_keeps_the_disabled_colours() {
    let ui = TestApp::new(col![
        time_input(signal(None::<SimpleTime>))
            .style(flat)
            .enabled(false)
    ]);
    assert_eq!(restyled(&ui), (0, 0));
}

fn fills(ui: &TestApp, color: Color) -> Vec<Rect> {
    ui.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::FillRect { rect, brush } if *brush == color.into() => Some(*rect),
            _ => None,
        })
        .collect()
}

fn paths(ui: &TestApp, color: Color) -> Vec<Vec<PathOp>> {
    ui.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::FillPath { path, brush } if *brush == color.into() => {
                Some(path.ops.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_line_on_one_edge_takes_room_there_only() {
    let ui = TestApp::new(col![
        border(button("In").width(80.0))
            .border_color(LINE)
            .border_widths((0.0, 0.0, 0.0, 3.0))
    ]);
    let mut ui = ui;
    let child = ui.by_role(Role::Button).bounds();
    let lines = fills(&ui, LINE);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].height(), 3.0);
    assert_eq!(child.x0, lines[0].x0, "no line on the left");
    assert_eq!(child.y0, 0.0, "no line at the top");
    assert_eq!(child.y1, lines[0].y0, "the content stops above the line");
    assert!(paths(&ui, LINE).is_empty());
}

#[test]
fn corners_of_their_own_radius_are_paths() {
    let ui = TestApp::new(col![
        card(label("Top"))
            .background(FILL)
            .border_color(LINE)
            .corner_radii((9.0, 9.0, 0.0, 0.0))
    ]);
    let fill = paths(&ui, FILL);
    let line = paths(&ui, LINE);
    assert_eq!((fill.len(), line.len()), (1, 1));
    // The top left corner starts 9 along the top, the bottom left is square.
    let PathOp::MoveTo(start) = fill[0][0] else {
        panic!("{:?}", fill[0][0]);
    };
    assert_eq!(start.x, 9.0);
    // The line is the ring between two outlines.
    assert_eq!(line[0].iter().filter(|op| **op == PathOp::Close).count(), 2);
}

#[test]
fn equal_edges_and_corners_are_painted_as_before() {
    let ui = TestApp::new(col![
        card(label("Same"))
            .background(FILL)
            .border_color(LINE)
            .border_widths(2.0)
            .corner_radii(6.0),
        // The later call wins over the edges and corners given before.
        card(label("Same"))
            .background(FILL)
            .border_color(LINE)
            .border_widths((1.0, 0.0, 0.0, 0.0))
            .corner_radii((4.0, 0.0, 0.0, 0.0))
            .border_width(2.0)
            .corner_radius(6.0),
    ]);
    assert!(paths(&ui, FILL).is_empty() && paths(&ui, LINE).is_empty());
    let strokes = ui
        .commands()
        .iter()
        .filter(|command| {
            matches!(command, RenderCommand::StrokeRoundedRect { rect, brush, width }
                if *brush == LINE.into() && *width == 2.0 && rect.radii().top_left == 6.0)
        })
        .count();
    assert_eq!(strokes, 2);
}

#[test]
fn radii_that_do_not_fit_shrink_together() {
    let ui = TestApp::new(col![
        border(label("x").size(40, 20))
            .background(FILL)
            .corner_radii((100.0, 100.0, 0.0, 0.0))
    ]);
    let fill = paths(&ui, FILL);
    let PathOp::MoveTo(start) = fill[0][0] else {
        panic!("{:?}", fill[0][0]);
    };
    // The top edge is shared by both corners, the sides hold 20 each.
    assert_eq!(start.x, 20.0);
}

#[test]
fn the_placeholder_of_a_select_follows_signals() {
    let hint = signal("Pick one".to_owned());
    let chosen = signal(None::<u32>);
    let mut ui = TestApp::new(col![
        select(signal(vec![1u32]), |n| *n)
            .format_label(u32::to_string)
            .selected(chosen)
            .placeholder(hint)
    ]);
    assert!(ui.drawn_texts().contains(&"Pick one"));
    hint.set("Escolha".to_owned());
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"Escolha"));
}

#[test]
fn the_busy_message_follows_signals() {
    let busy = signal(true);
    let message = signal("Saving".to_owned());
    let mut ui = TestApp::new(busy_indicator(busy, label("Form")).message(message));
    assert!(ui.drawn_texts().contains(&"Saving"));
    let narrow = card_width(&ui);
    message.set("Saving everything that was changed".to_owned());
    ui.pump_frame();
    assert!(
        ui.drawn_texts()
            .contains(&"Saving everything that was changed")
    );
    assert!(card_width(&ui) > narrow, "the card is measured again");
    ui.by_role(Role::Group)
        .name("Saving everything that was changed")
        .bounds();
}

/// The width of the busy card, the last outlined box of the frame.
fn card_width(ui: &TestApp) -> f64 {
    ui.commands()
        .iter()
        .rev()
        .find_map(|command| match command {
            RenderCommand::StrokeRoundedRect { rect, .. } => Some(rect.width()),
            _ => None,
        })
        .expect("a card")
}

#[test]
fn the_title_of_an_extra_window_follows_signals() {
    let lines = signal(1);
    let mut ui = TestApp::new(button("Open").on_click_with(move |cx| {
        let title = move || format!("Log ({})", lines.get());
        cx.open_window(title, Size::new(200.0, 100.0), label("Lines"));
        cx.open_window("Help", Size::new(200.0, 100.0), label("Help"));
    }));
    ui.by_role(Role::Button).name("Open").click();
    let mut windows = ui.take_windows();
    assert_eq!(windows[0].window_title().as_deref(), Some("Log (1)"));
    assert_eq!(windows[1].window_title().as_deref(), Some("Help"));
    lines.set(2);
    windows[0].pump_frame();
    assert_eq!(windows[0].window_title().as_deref(), Some("Log (2)"));
    // Reading it asks for no frame.
    let frames = windows[0].frames_rendered();
    windows[0].window_title();
    windows[0].pump_frame();
    assert_eq!(windows[0].frames_rendered(), frames);
}

#[test]
fn main_window_and_tray_take_text_that_can_change() {
    let name = signal("Notes".to_owned());
    let app = App::new().title(name);
    assert_eq!(app.config().title, "Notes");
    assert_eq!(App::new().title("Plain").config().title, "Plain");

    let tray = TrayIconConfig::new(name);
    assert_eq!(tray.tooltip, "Notes");
    assert!(tray.tooltip_source.is_some());
    assert!(TrayIconConfig::new("Plain").tooltip_source.is_none());
}
