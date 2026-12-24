//! A double click needs both presses on the same thing: rows that move between the
//! two are not activated.
#![cfg(feature = "headless")]

use sagui::core::event::{Event, MouseButton};
use sagui::headless::TestApp;
use sagui::prelude::*;

const NAMES: [&str; 4] = ["Ada", "Bob", "Cyd", "Dee"];

/// Rows above the widget under test, and what was activated.
#[derive(Clone, Copy)]
struct State {
    above: Signal<u32>,
    chosen: Signal<Vec<&'static str>>,
    selected: Signal<Option<&'static str>>,
}

impl State {
    fn new() -> Self {
        State {
            above: signal(0),
            chosen: signal(Vec::new()),
            selected: signal(None),
        }
    }

    fn app<V: View>(self, view: impl FnOnce(State) -> V + 'static) -> TestApp {
        TestApp::builder().size(600, 600).mount(move || {
            col![
                text(move || "pushed\n".repeat(self.above.get() as usize)),
                view(self)
            ]
        })
    }

    fn activate(self) -> impl Fn(&'static str) + 'static {
        move |name| self.chosen.update(|c| c.push(name))
    }
}

fn press(ui: &mut TestApp, at: Point, clicks: u8) {
    ui.move_to(at);
    ui.dispatch(Event::PointerDown {
        pos: at,
        button: MouseButton::Left,
        click_count: clicks,
        modifiers: Modifiers::empty(),
    });
    ui.release_at(at);
}

fn names_list(state: State) -> impl View {
    let activate = state.activate();
    list(signal(NAMES.to_vec()), |s: &&'static str| *s)
        .label(|s: &&'static str| *s)
        .selected(state.selected)
        .on_activate(move |name| activate(name))
        .height(200.0)
}

fn names_table(state: State) -> impl View {
    let activate = state.activate();
    table(signal(NAMES.to_vec()), |s: &&'static str| *s)
        .columns([Column::computed("Name", |s: &&'static str| s.to_string())])
        .selected(state.selected)
        .on_activate(activate)
        .height(200.0)
}

fn names_tree(state: State) -> impl View {
    let activate = state.activate();
    tree(signal(NAMES.to_vec()), |s: &&'static str| *s)
        .label(|s: &&'static str| *s)
        .selected(state.selected)
        .on_activate(move |name| activate(name))
        .height(200.0)
}

/// Clicks "Bob", moves the rows down by one, and clicks the same point again.
fn rows_that_move<V: View>(view: impl FnOnce(State) -> V + 'static) {
    let state = State::new();
    let mut ui = state.app(view);
    let at = ui.by_text("Bob").bounds().center();
    press(&mut ui, at, 1);
    state.above.set(2);
    ui.pump_frame();
    assert!(!ui.by_text("Bob").bounds().contains(at), "Bob did not move");
    press(&mut ui, at, 2);
    assert!(state.chosen.get().is_empty(), "{:?}", state.chosen.get());
    assert_eq!(state.selected.get(), Some("Bob"), "another row was taken");
    // And a double click on rows that stay still works.
    ui.advance_time(std::time::Duration::from_secs(1));
    let at = ui.by_text("Cyd").bounds().center();
    press(&mut ui, at, 1);
    press(&mut ui, at, 2);
    assert_eq!(state.chosen.get(), ["Cyd"]);
}

#[test]
fn a_list_whose_rows_move() {
    rows_that_move(names_list);
}

#[test]
fn a_table_whose_rows_move() {
    rows_that_move(names_table);
}

#[test]
fn a_tree_whose_rows_move() {
    rows_that_move(names_tree);
}

#[test]
fn a_second_press_that_lands_on_another_widget() {
    let state = State::new();
    let mut ui = state.app(|state| col![names_list(state), names_list(state)].gap(0));
    let at = Point::new(100.0, 250.0);
    press(&mut ui, at, 1);
    let first = state.selected.get();
    state.above.set(8);
    ui.pump_frame();
    press(&mut ui, at, 2);
    assert!(
        state.chosen.get().is_empty(),
        "{first:?} {:?}",
        state.chosen.get()
    );
}

#[test]
fn two_taps() {
    for view in [0, 1, 2] {
        let state = State::new();
        let mut ui = state.app(move |state| match view {
            0 => names_list(state).boxed(),
            1 => names_table(state).boxed(),
            _ => names_tree(state).boxed(),
        });
        let at = ui.by_text("Bob").bounds().center();
        ui.tap_at(at);
        state.above.set(2);
        ui.pump_frame();
        ui.tap_at(at);
        assert!(
            state.chosen.get().is_empty(),
            "{view}: {:?}",
            state.chosen.get()
        );

        ui.advance_time(std::time::Duration::from_secs(1));
        // Two neighbours, closer than a double tap may be apart.
        let cyd = ui.by_text("Cyd").bounds();
        ui.tap_at(Point::new(cyd.center().x, cyd.center().y));
        let dee = ui.by_text("Dee").bounds();
        ui.tap_at(Point::new(
            cyd.center().x,
            dee.y0.max(cyd.center().y + 17.0),
        ));
        assert!(
            state.chosen.get().is_empty(),
            "{view}: {:?}",
            state.chosen.get()
        );
        assert_eq!(state.selected.get(), Some("Dee"), "{view}");

        ui.advance_time(std::time::Duration::from_secs(1));
        let at = ui.by_text("Ada").bounds().center();
        ui.tap_at(at);
        ui.tap_at(at);
        assert_eq!(state.chosen.get(), ["Ada"], "{view}");
    }
}
