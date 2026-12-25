//! Links in a `markup_text_block` and copying from a selectable `text_block`.
#![cfg(all(feature = "headless", feature = "a11y"))]

use sagui::core::accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeId};
use sagui::core::render::RenderCommand;
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const RING: Color = Color::rgb(1, 250, 3);

#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<&'static str>>>);

impl Log {
    fn link(&self, what: &'static str) -> Run {
        let log = self.clone();
        Run::new(what).link(move |_| log.0.borrow_mut().push(what))
    }
    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

fn mount<V: View + 'static>(width: u32, view: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(width, 500)
        .theme(Theme::sagui().configure(|t| t.colors.focus_ring = RING))
        .mount(move || vstack((button("Before"), view(), button("After"))))
}

fn two_links(log: &Log, width: u32) -> TestApp {
    let log = log.clone();
    mount(width, move || {
        markup_text_block(vec![
            Run::new("Read the "),
            log.link("terms of the service"),
            Run::new(" and the "),
            log.link("privacy notice"),
            Run::new("."),
        ])
    })
}

fn nodes(ui: &TestApp) -> Vec<(NodeId, Node)> {
    ui.accessibility_tree().nodes
}

#[track_caller]
fn find(ui: &TestApp, role: Role, name: &str) -> (NodeId, Node) {
    nodes(ui)
        .into_iter()
        .find(|(_, n)| n.role() == role && n.label().or(n.value()) == Some(name))
        .unwrap_or_else(|| panic!("no {role:?} named {name:?}"))
}

fn focused(ui: &TestApp) -> String {
    let update = ui.accessibility_tree();
    update
        .nodes
        .iter()
        .find(|(id, _)| *id == update.focus)
        .and_then(|(_, n)| n.label().or(n.value()))
        .unwrap_or("")
        .to_owned()
}

fn tab(ui: &mut TestApp) -> String {
    ui.press_key(Key::Tab, Modifiers::empty());
    focused(ui)
}

fn rings(ui: &TestApp) -> usize {
    ui.commands()
        .iter()
        .filter(|c| match c {
            RenderCommand::StrokeRoundedRect { brush, .. } => {
                let c = brush.primary_color();
                (c.r, c.g, c.b) == (RING.r, RING.g, RING.b)
            }
            _ => false,
        })
        .count()
}

/// The middle of the painted piece that starts with `text`.
fn painted(ui: &TestApp, text: &str) -> Point {
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::DrawText {
                text: drawn,
                origin,
                ..
            } if drawn.starts_with(text) => Some(Point::new(origin.x + 6., origin.y + 8.)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{text:?} is not painted"))
}

#[test]
fn a_block_says_its_text_and_each_link_is_a_link() {
    let ui = two_links(&Log::default(), 700);
    find(
        &ui,
        Role::Label,
        "Read the terms of the service and the privacy notice.",
    );
    for name in ["terms of the service", "privacy notice"] {
        let (_, node) = find(&ui, Role::Link, name);
        assert!(node.supports_action(Action::Click));
        assert!(node.bounds().is_some());
    }
}

#[test]
fn each_link_is_a_tab_stop_that_enter_follows() {
    let log = Log::default();
    let mut ui = two_links(&log, 700);
    assert_eq!(tab(&mut ui), "Before");
    assert_eq!(rings(&ui), 1);
    for name in ["terms of the service", "privacy notice"] {
        assert_eq!(tab(&mut ui), name);
        assert_eq!(rings(&ui), 1, "a ring round {name}");
        ui.press_key(Key::Enter, Modifiers::empty());
        assert_eq!(log.take(), [name]);
    }
    assert_eq!(tab(&mut ui), "After");
}

#[test]
fn a_screen_reader_follows_a_link() {
    let log = Log::default();
    let mut ui = two_links(&log, 700);
    let (target_node, _) = find(&ui, Role::Link, "privacy notice");
    ui.perform_accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node,
        data: None,
    });
    assert_eq!(log.take(), ["privacy notice"]);
}

#[test]
fn a_link_is_followed_on_release_over_the_same_link() {
    let log = Log::default();
    let mut ui = two_links(&log, 700);
    let first = painted(&ui, "terms");
    let second = painted(&ui, "privacy");
    let plain = painted(&ui, "Read");

    ui.press_at(first);
    assert_eq!(log.take(), [""; 0], "not on the press");
    ui.release_at(first);
    assert_eq!(log.take(), ["terms of the service"]);

    for elsewhere in [second, plain, Point::new(600., 400.)] {
        ui.press_at(first);
        ui.move_to(elsewhere);
        ui.release_at(elsewhere);
        assert_eq!(log.take(), [""; 0], "released at {elsewhere:?}");
    }
    ui.press_at(plain);
    ui.release_at(first);
    assert_eq!(log.take(), [""; 0], "pressed beside it");
}

#[test]
fn a_link_that_wraps_is_one_link_with_a_ring_on_each_line() {
    let log = Log::default();
    let mut ui = two_links(&log, 120);
    let links = nodes(&ui)
        .iter()
        .filter(|(_, n)| n.role() == Role::Link)
        .count();
    assert_eq!(links, 2);
    tab(&mut ui);
    assert_eq!(tab(&mut ui), "terms of the service");
    assert!(rings(&ui) >= 2, "{} rings", rings(&ui));
    // Every line of it can be clicked, and the text beside it on a line cannot.
    let lines: Vec<Point> = ui
        .commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawText { text, origin, .. }
                if "terms of the service".contains(text.trim()) && !text.trim().is_empty() =>
            {
                Some(Point::new(origin.x + 4., origin.y + 8.))
            }
            _ => None,
        })
        .collect();
    assert!(lines.len() >= 2, "{lines:?}");
    for at in &lines {
        ui.click_at(*at);
        assert_eq!(log.take(), ["terms of the service"], "at {at:?}");
    }
    let beside = painted(&ui, "Read");
    ui.click_at(beside);
    assert_eq!(log.take(), [""; 0]);
}

#[test]
fn a_block_without_links_is_no_tab_stop() {
    let mut ui = mount(700, || {
        markup_text_block(vec![Run::new("Just "), Run::new("words").bold()])
    });
    find(&ui, Role::Label, "Just words");
    assert_eq!(tab(&mut ui), "Before");
    assert_eq!(tab(&mut ui), "After");
}

#[test]
fn links_follow_runs_that_change() {
    let log = Log::default();
    let two = signal(false);
    let text = signal("one");
    let l = log.clone();
    let mut ui = mount(700, move || {
        markup_text_block(move || {
            let mut runs = vec![l.link(text.get()), Run::new(" and ")];
            if two.get() {
                runs.push(l.link("two"));
            }
            runs
        })
    });
    tab(&mut ui);
    assert_eq!(tab(&mut ui), "one");
    text.set("uno");
    ui.pump_frame();
    assert_eq!(focused(&ui), "uno", "the focus stays on the link");
    two.set(true);
    ui.pump_frame();
    assert_eq!(tab(&mut ui), "two");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(log.take(), ["two"]);
    two.set(false);
    ui.pump_frame();
    assert!(
        !nodes(&ui).iter().any(|(_, n)| n.label() == Some("two")),
        "gone"
    );
}

#[test]
fn a_selectable_text_is_copied_by_keys_and_by_a_screen_reader() {
    let on = signal(true);
    let mut ui = mount(700, move || text_block("Order 1234").selectable(on));
    assert_eq!(tab(&mut ui), "Before");
    assert_eq!(tab(&mut ui), "Order 1234");
    assert_eq!(rings(&ui), 1);
    ui.press_key(Key::Char('c'), Modifiers::CTRL);
    assert_eq!(ui.clipboard_text().as_deref(), Some("Order 1234"));

    let (_, node) = find(&ui, Role::Label, "Order 1234");
    let copy = node
        .custom_actions()
        .iter()
        .find(|a| &*a.description == "Copy")
        .expect("a Copy action")
        .id;
    // A second window, whose clipboard is empty.
    let mut ui = mount(700, move || text_block("Order 1234").selectable(on));
    assert_eq!(ui.clipboard_text(), None);
    let (target_node, _) = find(&ui, Role::Label, "Order 1234");
    ui.perform_accessibility_action(ActionRequest {
        action: Action::CustomAction,
        target_tree: TreeId::ROOT,
        target_node,
        data: Some(ActionData::CustomAction(copy)),
    });
    assert_eq!(ui.clipboard_text().as_deref(), Some("Order 1234"));

    on.set(false);
    ui.pump_frame();
    let (_, node) = find(&ui, Role::Label, "Order 1234");
    assert!(node.custom_actions().is_empty());
    let mut ui = mount(700, || text_block("Plain"));
    assert_eq!(tab(&mut ui), "Before");
    assert_eq!(tab(&mut ui), "After");
}

#[test]
fn a_disabled_block_has_links_which_cannot_be_followed() {
    let log = Log::default();
    let l = log.clone();
    let mut ui = mount(700, move || {
        markup_text_block(vec![l.link("terms")]).enabled(false)
    });
    assert_eq!(tab(&mut ui), "Before");
    assert_eq!(tab(&mut ui), "After");
    ui.click_at(painted(&ui, "terms"));
    assert_eq!(log.take(), [""; 0]);
}

#[test]
fn a_click_on_a_wrapped_link_lands_on_its_words() {
    let log = Log::default();
    let l = log.clone();
    // The link starts at the end of the first line and goes on at the start of the
    // next, so the middle of the two pieces together is on neither.
    let mut ui = mount(200, move || {
        markup_text_block(vec![
            Run::new("Please do read all of "),
            l.link("the terms and conditions"),
        ])
    });
    let lines = painted_lines(&ui, "the terms and conditions");
    assert!(lines.len() >= 2 && lines[0].x > lines[1].x, "{lines:?}");
    // The node is on its first line, and the ring still goes round every piece.
    let (_, node) = find(&ui, Role::Link, "the terms and conditions");
    let bounds = node.bounds().unwrap();
    assert!(bounds.y1 - bounds.y0 < 30., "{bounds:?}");
    tab(&mut ui);
    tab(&mut ui);
    assert_eq!(rings(&ui), lines.len());
    ui.by_role(sagui::headless::Role::Link)
        .name("the terms and conditions")
        .click();
    assert_eq!(log.take(), ["the terms and conditions"]);
    for at in lines {
        ui.click_at(at);
        assert_eq!(log.take(), ["the terms and conditions"], "at {at:?}");
    }
}

/// A point in each painted piece of `text`.
fn painted_lines(ui: &TestApp, text: &str) -> Vec<Point> {
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawText {
                text: drawn,
                origin,
                ..
            } if !drawn.trim().is_empty() && text.contains(drawn.trim()) => {
                Some(Point::new(origin.x + 4., origin.y + 8.))
            }
            _ => None,
        })
        .collect()
}
