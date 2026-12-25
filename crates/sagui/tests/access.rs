//! Every control, driven by the keyboard alone and by accessibility actions
//! alone. No test here moves or presses a pointer.
//!
//! `controls()` is the table. A constructor the widgets crate exports has to be
//! in it, or in `NOT_DRIVEN` with the reason, or the first test fails.
#![cfg(all(feature = "headless", feature = "a11y"))]

use sagui::core::accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as A11yId, Role, Toggled, TreeId,
};
use sagui::core::render::RenderCommand;
use sagui::headless::{Replies, TestApp};
use sagui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The focus ring of the test theme, a colour nothing else has.
const RING: Color = Color::rgb(1, 250, 3);
/// The accent, which the splitter and text carets use to show focus.
const ACCENT: Color = Color::rgb(2, 3, 251);

fn theme() -> Theme {
    Theme::sagui().configure(|t| {
        t.colors.focus_ring = RING;
        t.colors.accent = ACCENT;
    })
}

fn mount<V: View + 'static>(view: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(700, 900)
        .theme(theme())
        .mount(move || vstack((button("Before"), view(), button("After"))))
}

// ----- keyboard ---------------------------------------------------------------

fn key(ui: &mut TestApp, key: Key) {
    ui.press_key(key, Modifiers::empty());
}

fn keys(ui: &mut TestApp, all: &[Key]) {
    for &k in all {
        key(ui, k);
    }
}

fn shift(ui: &mut TestApp, k: Key) {
    ui.press_key(k, Modifiers::SHIFT);
}

/// Role and name of what assistive technology is told has the focus.
fn focused(ui: &TestApp) -> (Role, String) {
    let update = ui.accessibility_tree();
    update
        .nodes
        .iter()
        .find(|(id, _)| *id == update.focus)
        .map_or((Role::Window, String::new()), |(_, n)| {
            (n.role(), n.label().unwrap_or("").to_owned())
        })
}

#[track_caller]
fn expect_focus(ui: &TestApp, role: Role, name: &str) {
    assert_eq!(focused(ui), (role, name.to_owned()), "focus");
}

/// Something in the ring's colour, or the accent, is painted.
fn ring_shown(ui: &TestApp) -> bool {
    let is = |c: Color| {
        [RING, ACCENT]
            .iter()
            .any(|r| (c.r, c.g, c.b) == (r.r, r.g, r.b))
    };
    ui.commands().iter().any(|c| match c {
        RenderCommand::StrokeRoundedRect { brush, .. }
        | RenderCommand::StrokeRect { brush, .. }
        | RenderCommand::FillRect { brush, .. }
        | RenderCommand::FillRoundedRect { brush, .. } => is(brush.primary_color()),
        RenderCommand::StrokeCircle { color, .. } => is(*color),
        _ => false,
    })
}

/// Tabs until `role` named `name` has the focus. Every stop on the way shows it.
#[track_caller]
fn tab_to(ui: &mut TestApp, role: Role, name: &str) {
    let want = (role, name.to_owned());
    let mut seen = Vec::new();
    for _ in 0..30 {
        key(ui, Key::Tab);
        let now = focused(ui);
        assert!(ring_shown(ui), "no focus ring on {now:?}");
        if now == want {
            return;
        }
        seen.push(now);
    }
    panic!("Tab never reaches {want:?}; it stops at {seen:?}");
}

/// Tab goes round: it leaves every control, comes back to where it began, and
/// visits from top to bottom. Shift+Tab goes the same way backwards.
fn walk(name: &str, ui: &mut TestApp) {
    let stop = |ui: &TestApp| {
        let id = ui.focused().expect("nothing focused");
        (id, focused(ui), ui.bounds_of(id))
    };
    key(ui, Key::Tab);
    let first = stop(ui);
    assert_eq!(first.1.1, "Before", "{name}: Tab starts at the top");
    let mut stops = vec![first.clone()];
    loop {
        key(ui, Key::Tab);
        assert!(ring_shown(ui), "{name}: no focus ring on {:?}", focused(ui));
        let next = stop(ui);
        if next.0 == first.0 && next.1 == first.1 {
            break;
        }
        assert!(
            stops.len() < 30,
            "{name}: Tab does not come round: {stops:?}"
        );
        stops.push(next);
    }
    assert_eq!(
        stops.last().unwrap().1.1,
        "After",
        "{name}: ends at the bottom"
    );
    for pair in stops.windows(2) {
        let (a, b) = (pair[0].2, pair[1].2);
        assert!(
            b.y0 >= a.y0 - 0.5,
            "{name}: Tab goes up, from {:?} to {:?}",
            pair[0].1,
            pair[1].1
        );
    }
    for expected in stops.iter().rev() {
        shift(ui, Key::Tab);
        assert_eq!(focused(ui), expected.1, "{name}: Shift+Tab");
    }
}

// ----- accessibility ----------------------------------------------------------

fn nodes(ui: &TestApp) -> Vec<(A11yId, Node)> {
    ui.accessibility_tree().nodes
}

#[track_caller]
fn find(ui: &TestApp, role: Role, name: &str) -> (A11yId, Node) {
    let all = nodes(ui);
    all.iter()
        .find(|(_, n)| n.role() == role && n.label().unwrap_or("") == name)
        .cloned()
        .unwrap_or_else(|| {
            let seen: Vec<_> = all.iter().map(|(_, n)| (n.role(), n.label())).collect();
            panic!("no {role:?} named {name:?} in {seen:?}")
        })
}

fn get(ui: &TestApp, role: Role, name: &str) -> Node {
    find(ui, role, name).1
}

#[track_caller]
fn send(ui: &mut TestApp, role: Role, name: &str, action: Action, data: Option<ActionData>) {
    let (target_node, node) = find(ui, role, name);
    assert!(
        node.supports_action(action),
        "{role:?} {name:?} does not offer {action:?}"
    );
    ui.perform_accessibility_action(ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node,
        data,
    });
}

#[track_caller]
fn act(ui: &mut TestApp, role: Role, name: &str, action: Action) {
    send(ui, role, name, action, None);
}

#[track_caller]
fn set_text(ui: &mut TestApp, role: Role, name: &str, value: &str) {
    let data = ActionData::Value(value.into());
    send(ui, role, name, Action::SetValue, Some(data));
}

#[track_caller]
fn set_number(ui: &mut TestApp, role: Role, name: &str, value: f64) {
    let data = ActionData::NumericValue(value);
    send(ui, role, name, Action::SetValue, Some(data));
}

fn on(ui: &TestApp, role: Role, name: &str) -> bool {
    get(ui, role, name).toggled() == Some(Toggled::True)
}

/// What is read out as it happens.
fn announced(ui: &TestApp) -> Vec<String> {
    nodes(ui)
        .iter()
        .filter(|(_, n)| n.live().is_some())
        .filter_map(|(_, n)| n.label().or(n.value()).map(str::to_owned))
        .collect()
}

/// Roles that hold other things or only say something, and may go unnamed.
const CONTAINERS: &[Role] = &[
    Role::Window,
    Role::Group,
    Role::GenericContainer,
    Role::Label,
    Role::ScrollView,
    Role::Navigation,
    Role::MenuBar,
    Role::Menu,
    Role::Toolbar,
    Role::Status,
];

/// Whatever can be acted on has a name, and none is said twice.
fn named(name: &str, ui: &TestApp) {
    let all = nodes(ui);
    let mut wrong = Vec::new();
    for (_, node) in &all {
        let label = node.label().unwrap_or("");
        if !CONTAINERS.contains(&node.role()) && label.is_empty() {
            wrong.push(format!("{:?} has no name", node.role()));
        }
        for child in node.children() {
            let child = all.iter().find(|(id, _)| id == child);
            if let Some((_, child)) = child
                && child.role() == Role::Label
                && !label.is_empty()
                && child.value() == Some(label)
            {
                wrong.push(format!("{label:?} is read twice"));
            }
        }
    }
    assert!(wrong.is_empty(), "{name}: {wrong:?}");
}

// info bar

fn informed(closed: RwSignal<bool>, log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        show(
            move || !closed.get(),
            info_bar("No answer since yesterday.")
                .title("Out of date")
                .warning()
                .action(button("Read now").on_click(log.click("read")))
                .on_close(move || closed.set(true)),
        )
    })
}

fn info_bar_keyboard() {
    let (closed, log) = (signal(false), Log::default());
    let mut ui = informed(closed, &log);
    tab_to(&mut ui, Role::Button, "Read now");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["read"]);
    tab_to(&mut ui, Role::Button, "Close");
    key(&mut ui, Key::Enter);
    assert!(closed.get());
    // The focus goes on to what follows the bar.
    expect_focus(&ui, Role::Button, "After");
    walk("info bar", &mut informed(signal(false), &log));
}

fn info_bar_accessibility() {
    let (closed, log) = (signal(false), Log::default());
    let mut ui = informed(closed, &log);
    named("info bar", &ui);
    let said = "Out of date. No answer since yesterday.";
    assert!(announced(&ui).iter().any(|s| s == said));
    act(&mut ui, Role::Button, "Read now", Action::Click);
    assert_eq!(log.take(), ["read"]);
    act(&mut ui, Role::Button, "Close", Action::Click);
    assert!(closed.get());
}

// metric card

fn counted(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        vstack((
            metric_card("Devices online", "12")
                .line("of 13")
                .on_click(log.click("devices")),
            metric_card("Alarms", "3"),
        ))
    })
}

fn metric_keyboard() {
    let log = Log::default();
    let mut ui = counted(&log);
    tab_to(&mut ui, Role::Button, "Devices online: 12, of 13");
    key(&mut ui, Key::Enter);
    key(&mut ui, Key::Space);
    assert_eq!(log.take(), ["devices", "devices"]);
    // A card that does nothing is passed over.
    key(&mut ui, Key::Tab);
    expect_focus(&ui, Role::Button, "After");
    walk("metric cards", &mut counted(&log));
}

fn metric_accessibility() {
    let log = Log::default();
    let mut ui = counted(&log);
    named("metric cards", &ui);
    act(
        &mut ui,
        Role::Button,
        "Devices online: 12, of 13",
        Action::Click,
    );
    assert_eq!(log.take(), ["devices"]);
    assert!(!get(&ui, Role::Group, "Alarms: 3").supports_action(Action::Click));
}

// details

fn detailed(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        details()
            .item(detail("Serial number", "HX-10421").copyable())
            .section("Network")
            .item(detail_view(
                "State",
                button("Read").on_click(log.click("read")),
            ))
    })
}

fn details_keyboard() {
    let log = Log::default();
    let mut ui = detailed(&log);
    tab_to(&mut ui, Role::MultilineTextInput, "Serial number");
    tab_to(&mut ui, Role::Button, "Copy: Serial number");
    key(&mut ui, Key::Enter);
    assert_eq!(ui.clipboard_text().as_deref(), Some("HX-10421"));
    tab_to(&mut ui, Role::Button, "Read");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["read"]);
    walk("details", &mut detailed(&log));
}

fn details_accessibility() {
    let log = Log::default();
    let mut ui = detailed(&log);
    named("details", &ui);
    let value = get(&ui, Role::MultilineTextInput, "Serial number");
    assert!(value.is_read_only());
    act(&mut ui, Role::Button, "Copy: Serial number", Action::Click);
    assert_eq!(ui.clipboard_text().as_deref(), Some("HX-10421"));
    get(&ui, Role::Group, "State");
    act(&mut ui, Role::Button, "Read", Action::Click);
    assert_eq!(log.take(), ["read"]);
}

// a list beside the details of what is chosen

fn mastered(chosen: RwSignal<bool>, narrow: bool) -> TestApp {
    mount(move || {
        let view = master_detail(
            Binding::new(move || chosen.get(), move |to| chosen.set(to)),
            button("Item").on_click(move || chosen.set(true)),
            button("Inside"),
        )
        .empty(label("Choose an item"));
        if narrow {
            view.narrow_below(2000.0).height(240.0)
        } else {
            view.height(240.0)
        }
    })
}

fn master_keyboard() {
    let chosen = signal(false);
    let mut ui = mastered(chosen, false);
    tab_to(&mut ui, Role::Button, "Item");
    key(&mut ui, Key::Enter);
    assert!(chosen.get());
    tab_to(&mut ui, Role::Splitter, "Resize");
    let width = |ui: &TestApp| get(ui, Role::Splitter, "Resize").numeric_value();
    let before = width(&ui);
    key(&mut ui, Key::Right);
    assert!(width(&ui) > before);
    walk("master detail", &mut mastered(signal(true), false));
    // With room for one side, the focus goes with what is shown.
    let chosen = signal(false);
    let mut ui = mastered(chosen, true);
    tab_to(&mut ui, Role::Button, "Item");
    key(&mut ui, Key::Enter);
    expect_focus(&ui, Role::Button, "Inside");
    ui.press_key(Key::Left, Modifiers::ALT);
    assert!(!chosen.get());
    expect_focus(&ui, Role::Button, "Item");
    key(&mut ui, Key::Enter);
    shift(&mut ui, Key::Tab);
    expect_focus(&ui, Role::Button, "Back");
    key(&mut ui, Key::Enter);
    assert!(!chosen.get());
    expect_focus(&ui, Role::Button, "Item");
    walk("narrow master detail", &mut mastered(signal(true), true));
}

fn master_accessibility() {
    let chosen = signal(false);
    let mut ui = mastered(chosen, false);
    named("master detail", &ui);
    act(&mut ui, Role::Button, "Item", Action::Click);
    find(&ui, Role::Button, "Inside");
    let width = |ui: &TestApp| get(ui, Role::Splitter, "Resize").numeric_value();
    let before = width(&ui);
    act(&mut ui, Role::Splitter, "Resize", Action::Increment);
    assert!(width(&ui) > before);
    let chosen = signal(false);
    let mut ui = mastered(chosen, true);
    act(&mut ui, Role::Button, "Item", Action::Click);
    named("narrow master detail", &ui);
    assert!(!nodes(&ui).iter().any(|(_, n)| n.label() == Some("Item")));
    act(&mut ui, Role::Button, "Back", Action::Click);
    assert!(!chosen.get());
}

// router and its links

fn routed(router: Router<u32>) -> TestApp {
    mount(move || {
        router
            .view(move |page| {
                if page == 0 {
                    vstack((link("Item 1", router, 1),))
                } else {
                    vstack((link("Home", router, 0),))
                }
            })
            .height(200.0)
    })
}

fn router_keyboard() {
    let at = router(0u32);
    let mut ui = routed(at);
    tab_to(&mut ui, Role::Link, "Item 1");
    key(&mut ui, Key::Enter);
    assert_eq!(at.current(), 1);
    // The focus moves to the new page, and comes back with the old one.
    expect_focus(&ui, Role::Link, "Home");
    ui.press_key(Key::Left, Modifiers::ALT);
    assert_eq!(at.current(), 0);
    expect_focus(&ui, Role::Link, "Item 1");
    ui.press_key(Key::Right, Modifiers::ALT);
    assert_eq!(at.current(), 1);
    walk("router", &mut routed(router(0u32)));
}

fn router_accessibility() {
    let at = router(0u32);
    let mut ui = routed(at);
    named("router", &ui);
    act(&mut ui, Role::Link, "Item 1", Action::Click);
    assert_eq!(at.current(), 1);
    // The page that is kept is out of reach.
    assert!(!nodes(&ui).iter().any(|(_, n)| n.label() == Some("Item 1")));
    act(&mut ui, Role::Link, "Home", Action::Click);
    assert_eq!(at.current(), 0);
}

// a sidebar over the pages of a router

#[derive(Clone, PartialEq)]
struct Place(&'static str);

impl RoutePath for Place {
    fn to_path(&self) -> String {
        format!("/{}", self.0)
    }

    fn from_path(_: &str) -> Option<Self> {
        None
    }
}

fn placed(router: Router<Place>) -> TestApp {
    mount(move || {
        let items = vec![
            nav_route(Place("home"), "Home"),
            nav_route(Place("alarms"), "Alarms"),
        ];
        nav_routes(router, items, |page| label(page.0)).height(240.0)
    })
}

fn nav_routes_keyboard() {
    let at = router(Place("home"));
    let mut ui = placed(at);
    tab_to(&mut ui, Role::Link, "Home");
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert_eq!(at.current().0, "alarms");
    ui.press_key(Key::Left, Modifiers::ALT);
    assert_eq!(at.current().0, "home");
    walk("routes sidebar", &mut placed(router(Place("home"))));
}

fn nav_routes_accessibility() {
    let at = router(Place("home"));
    let mut ui = placed(at);
    named("routes sidebar", &ui);
    act(&mut ui, Role::Link, "Alarms", Action::Click);
    assert_eq!(at.current().0, "alarms");
    assert_eq!(get(&ui, Role::Link, "Alarms").is_selected(), Some(true));
}

// what a future brings

fn fetched(replies: &Replies<String>) -> TestApp {
    let replies = replies.clone();
    mount(move || {
        let replies = replies.clone();
        let name = load(move || replies.request());
        name.view(button)
    })
}

fn load_keyboard() {
    let replies = Replies::new();
    let mut ui = fetched(&replies);
    replies.fail("No route");
    ui.run_tasks();
    tab_to(&mut ui, Role::Button, "Retry");
    key(&mut ui, Key::Enter);
    replies.answer("Ada".into());
    ui.run_tasks();
    // The button that was pressed is gone: the focus goes to what came instead.
    expect_focus(&ui, Role::Button, "Ada");
    let replies = Replies::new();
    replies.answer("Ada".into());
    walk("load", &mut fetched(&replies));
}

fn load_accessibility() {
    let replies = Replies::new();
    let mut ui = fetched(&replies);
    named("loading", &ui);
    replies.fail("No route");
    ui.run_tasks();
    named("failed", &ui);
    assert!(announced(&ui).iter().any(|s| s == "No route"));
    act(&mut ui, Role::Button, "Retry", Action::Click);
    replies.answer("Ada".into());
    ui.run_tasks();
    find(&ui, Role::Button, "Ada");
}

// something done when asked

fn tasked(replies: &Replies<()>) -> TestApp {
    let replies = replies.clone();
    mount(move || {
        let replies = replies.clone();
        let delete = task(move |()| replies.request());
        button("Delete").action(delete)
    })
}

fn task_keyboard() {
    let replies = Replies::new();
    let mut ui = tasked(&replies);
    tab_to(&mut ui, Role::Button, "Delete");
    key(&mut ui, Key::Enter);
    key(&mut ui, Key::Enter);
    assert_eq!(replies.waiting(), 1, "it was started twice");
    expect_focus(&ui, Role::Button, "Delete");
    replies.answer(());
    ui.run_tasks();
    key(&mut ui, Key::Space);
    assert_eq!(replies.waiting(), 1);
    walk("task", &mut tasked(&Replies::new()));
}

fn task_accessibility() {
    let replies = Replies::new();
    let mut ui = tasked(&replies);
    named("task", &ui);
    act(&mut ui, Role::Button, "Delete", Action::Click);
    assert!(get(&ui, Role::Button, "Delete").is_busy());
    replies.fail("Not allowed");
    ui.run_tasks();
    let failed = get(&ui, Role::Button, "Delete");
    assert!(!failed.is_busy());
    assert_eq!(failed.description(), Some("Not allowed"));
}

// ----- the table --------------------------------------------------------------

struct Control {
    /// The constructors this row stands for.
    covers: &'static [&'static str],
    keyboard: fn(),
    accessibility: fn(),
}

/// What a control did, for a test to read.
#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn say(&self, what: impl Into<String>) {
        self.0.borrow_mut().push(what.into());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut())
    }

    fn click(&self, what: &'static str) -> impl FnMut() + 'static {
        let log = self.clone();
        move || log.say(what)
    }
}

fn items(log: &Log, wrap: RwSignal<bool>) -> Vec<MenuItem> {
    let (open, other) = (log.clone(), log.clone());
    vec![
        MenuItem::action("Open", move |_| open.say("open")),
        MenuItem::checkable("Wrap", wrap),
        MenuItem::separator(),
        MenuItem::submenu(
            "More",
            vec![MenuItem::action("Other", move |_| other.say("other"))],
        ),
    ]
}

// buttons

fn buttons(log: &Log, bold: RwSignal<bool>) -> TestApp {
    let log = log.clone();
    mount(move || {
        vstack((
            button("Go").on_click(log.click("go")),
            icon_button(DASH, "Dash").on_click(log.click("dash")),
            repeat_button("Again").on_click(log.click("again")),
            toggle_button("Bold", bold),
            button_group((button("Left").on_click(log.click("left")),)),
            localized_button(sagui::localization::Message::Paste).on_click(log.click("paste")),
            button("Off").enabled(false).on_click(log.click("off")),
        ))
    })
}

const DASH: sagui::core::render::Icon =
    sagui::core::render::Icon::from_data(&[0, 40, 120, 1, 200, 120]);

fn buttons_keyboard() {
    let (log, bold) = (Log::default(), signal(false));
    let mut ui = buttons(&log, bold);
    for (name, done) in [("Go", "go"), ("Dash", "dash"), ("Again", "again")] {
        tab_to(&mut ui, Role::Button, name);
        key(&mut ui, Key::Enter);
        key(&mut ui, Key::Space);
        assert_eq!(log.take(), [done, done]);
    }
    tab_to(&mut ui, Role::Button, "Bold");
    key(&mut ui, Key::Space);
    assert!(bold.get());
    tab_to(&mut ui, Role::Button, "Left");
    key(&mut ui, Key::Enter);
    tab_to(&mut ui, Role::Button, "Paste");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["left", "paste"]);
    // What is off is passed over.
    key(&mut ui, Key::Tab);
    expect_focus(&ui, Role::Button, "After");
    walk("buttons", &mut buttons(&log, bold));
}

fn buttons_accessibility() {
    let (log, bold) = (Log::default(), signal(false));
    let mut ui = buttons(&log, bold);
    named("buttons", &ui);
    for name in ["Go", "Dash", "Again", "Left", "Paste"] {
        act(&mut ui, Role::Button, name, Action::Click);
    }
    assert_eq!(log.take(), ["go", "dash", "again", "left", "paste"]);
    act(&mut ui, Role::Button, "Bold", Action::Click);
    assert!(bold.get() && on(&ui, Role::Button, "Bold"));
    assert!(get(&ui, Role::Button, "Off").is_disabled());
    let (id, _) = find(&ui, Role::Button, "Off");
    ui.perform_accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: None,
    });
    assert!(log.take().is_empty(), "a disabled button was pressed");
    act(&mut ui, Role::Button, "Go", Action::Focus);
    expect_focus(&ui, Role::Button, "Go");
}

// split and drop-down buttons

fn splits(log: &Log, wrap: RwSignal<bool>) -> TestApp {
    let log = log.clone();
    mount(move || {
        let saved = log.clone();
        vstack((
            split_button("Save", move |_| saved.say("save"), items(&log, wrap)),
            drop_down_button("Menu", items(&log, wrap)),
        ))
    })
}

fn splits_keyboard() {
    let (log, wrap) = (Log::default(), signal(false));
    let mut ui = splits(&log, wrap);
    tab_to(&mut ui, Role::Button, "Save");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["save"]);
    key(&mut ui, Key::Down);
    assert!(ui.has_open_popups());
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert_eq!(log.take(), ["open"]);
    assert!(!ui.has_open_popups());
    expect_focus(&ui, Role::Button, "Save");
    tab_to(&mut ui, Role::Button, "Menu");
    key(&mut ui, Key::Enter);
    keys(&mut ui, &[Key::Down, Key::Down, Key::Enter]);
    assert!(wrap.get());
    keys(&mut ui, &[Key::Enter, Key::End, Key::Right]);
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert_eq!(log.take(), ["other"], "a submenu");
    expect_focus(&ui, Role::Button, "Menu");
    keys(&mut ui, &[Key::Enter, Key::Escape]);
    assert!(!ui.has_open_popups());
    expect_focus(&ui, Role::Button, "Menu");
    walk("split buttons", &mut splits(&log, wrap));
}

fn splits_accessibility() {
    let (log, wrap) = (Log::default(), signal(false));
    let mut ui = splits(&log, wrap);
    named("split buttons", &ui);
    act(&mut ui, Role::Button, "Save", Action::Click);
    assert_eq!(log.take(), ["save"]);
    act(&mut ui, Role::Button, "Save", Action::Expand);
    assert_eq!(get(&ui, Role::Button, "Save").is_expanded(), Some(true));
    named("split menu", &ui);
    act(&mut ui, Role::MenuItem, "Open", Action::Click);
    assert_eq!(log.take(), ["open"]);
    assert_eq!(get(&ui, Role::Button, "Save").is_expanded(), Some(false));
    act(&mut ui, Role::Button, "Menu", Action::Click);
    act(&mut ui, Role::MenuItemCheckBox, "Wrap", Action::Click);
    assert!(wrap.get());
    act(&mut ui, Role::Button, "Menu", Action::Expand);
    assert!(on(&ui, Role::MenuItemCheckBox, "Wrap"));
}

// text with links, and text which can be copied

fn texts_in(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        vstack((
            markup_text_block(vec![
                Run::new("Read the "),
                Run::new("terms").link({
                    let mut say = log.click("terms");
                    move |_| say()
                }),
                Run::new("."),
            ]),
            text_block("Order 1234").selectable(true),
        ))
    })
}

fn text_keyboard() {
    let log = Log::default();
    let mut ui = texts_in(&log);
    tab_to(&mut ui, Role::Link, "terms");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["terms"]);
    // The block that can be copied: a label, which says its text as its value.
    tab_to(&mut ui, Role::Label, "");
    ui.press_key(Key::Char('c'), Modifiers::CTRL);
    assert_eq!(ui.clipboard_text().as_deref(), Some("Order 1234"));
    walk("texts", &mut texts_in(&log));
}

fn text_accessibility() {
    let log = Log::default();
    let mut ui = texts_in(&log);
    named("texts", &ui);
    act(&mut ui, Role::Link, "terms", Action::Click);
    assert_eq!(log.take(), ["terms"]);
    let (target_node, node) = nodes(&ui)
        .into_iter()
        .find(|(_, n)| n.value() == Some("Order 1234"))
        .expect("the copyable text");
    let id = node.custom_actions()[0].id;
    ui.perform_accessibility_action(ActionRequest {
        action: Action::CustomAction,
        target_tree: TreeId::ROOT,
        target_node,
        data: Some(ActionData::CustomAction(id)),
    });
    assert_eq!(ui.clipboard_text().as_deref(), Some("Order 1234"));
}

// check boxes, radios and switches

fn choices(check: RwSignal<bool>, pick: RwSignal<i32>, switch: RwSignal<bool>) -> TestApp {
    mount(move || {
        vstack((
            checkbox("Check", check),
            radio_group([1, 2, 3], pick)
                .label(|n| ["", "Choice 1", "Choice 2", "Choice 3"][*n as usize])
                .accessible_label("Numbers"),
            radio_button("Alone", 7, pick),
            toggle_switch("Switch", switch),
        ))
    })
}

fn choices_keyboard() {
    let (check, pick, switch) = (signal(false), signal(1), signal(false));
    let mut ui = choices(check, pick, switch);
    tab_to(&mut ui, Role::CheckBox, "Check");
    key(&mut ui, Key::Space);
    assert!(check.get());
    key(&mut ui, Key::Space);
    assert!(!check.get());
    tab_to(&mut ui, Role::RadioButton, "Choice 1");
    key(&mut ui, Key::Down);
    assert_eq!(pick.get(), 2);
    key(&mut ui, Key::End);
    assert_eq!(pick.get(), 3);
    expect_focus(&ui, Role::RadioButton, "Choice 3");
    tab_to(&mut ui, Role::RadioButton, "Alone");
    key(&mut ui, Key::Space);
    assert_eq!(pick.get(), 7);
    tab_to(&mut ui, Role::Switch, "Switch");
    key(&mut ui, Key::Space);
    assert!(switch.get());
    walk("choices", &mut choices(check, pick, switch));
}

fn choices_accessibility() {
    let (check, pick, switch) = (signal(false), signal(1), signal(false));
    let mut ui = choices(check, pick, switch);
    named("choices", &ui);
    act(&mut ui, Role::CheckBox, "Check", Action::Click);
    assert!(check.get() && on(&ui, Role::CheckBox, "Check"));
    get(&ui, Role::RadioGroup, "Numbers");
    act(&mut ui, Role::RadioButton, "Choice 2", Action::Click);
    assert!(pick.get() == 2 && on(&ui, Role::RadioButton, "Choice 2"));
    assert!(!on(&ui, Role::RadioButton, "Choice 1"));
    act(&mut ui, Role::RadioButton, "Alone", Action::Click);
    assert!(pick.get() == 7 && on(&ui, Role::RadioButton, "Alone"));
    act(&mut ui, Role::Switch, "Switch", Action::Click);
    assert!(switch.get() && on(&ui, Role::Switch, "Switch"));
}

// sliders

fn sliders(one: RwSignal<f64>, two: RwSignal<(f64, f64)>) -> TestApp {
    mount(move || {
        vstack((
            slider(one, 0.0, 10.0).step(1.0).accessible_label("Volume"),
            range_slider(two, 0.0, 10.0)
                .step(1.0)
                .accessible_label("Span"),
        ))
    })
}

fn sliders_keyboard() {
    let (one, two) = (signal(5.0), signal((2.0, 8.0)));
    let mut ui = sliders(one, two);
    tab_to(&mut ui, Role::Slider, "Volume");
    key(&mut ui, Key::Right);
    assert_eq!(one.get(), 6.0);
    key(&mut ui, Key::Left);
    key(&mut ui, Key::End);
    assert_eq!(one.get(), 10.0);
    key(&mut ui, Key::Home);
    assert_eq!(one.get(), 0.0);
    tab_to(&mut ui, Role::Slider, "Minimum");
    key(&mut ui, Key::Right);
    tab_to(&mut ui, Role::Slider, "Maximum");
    key(&mut ui, Key::Left);
    assert_eq!(two.get(), (3.0, 7.0));
    walk("sliders", &mut sliders(one, two));
}

fn sliders_accessibility() {
    let (one, two) = (signal(5.0), signal((2.0, 8.0)));
    let mut ui = sliders(one, two);
    named("sliders", &ui);
    act(&mut ui, Role::Slider, "Volume", Action::Increment);
    assert_eq!(get(&ui, Role::Slider, "Volume").numeric_value(), Some(6.0));
    act(&mut ui, Role::Slider, "Volume", Action::Decrement);
    set_number(&mut ui, Role::Slider, "Volume", 9.0);
    assert_eq!(one.get(), 9.0);
    act(&mut ui, Role::Slider, "Minimum", Action::Increment);
    set_number(&mut ui, Role::Slider, "Maximum", 6.0);
    assert_eq!(two.get(), (3.0, 6.0));
}

// segmented

fn segments(pick: RwSignal<usize>) -> TestApp {
    mount(move || {
        segmented([0usize, 1, 2], pick)
            .label(|n| ["Day", "Week", "Month"][*n])
            .accessible_label("Period")
    })
}

fn segments_keyboard() {
    let pick = signal(0);
    let mut ui = segments(pick);
    tab_to(&mut ui, Role::RadioButton, "Day");
    key(&mut ui, Key::Right);
    assert_eq!(pick.get(), 1);
    key(&mut ui, Key::End);
    assert_eq!(pick.get(), 2);
    walk("segmented", &mut segments(pick));
}

fn segments_accessibility() {
    let pick = signal(0);
    let mut ui = segments(pick);
    named("segmented", &ui);
    act(&mut ui, Role::RadioButton, "Week", Action::Click);
    assert!(pick.get() == 1 && on(&ui, Role::RadioButton, "Week"));
}

// breadcrumbs

fn trail(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        breadcrumbs(vec![
            crumb("Home").on_click(log.click("home")),
            crumb("Gone"),
            crumb("Sites").on_click(log.click("sites")),
            crumb("Here"),
        ])
    })
}

fn breadcrumbs_keyboard() {
    let log = Log::default();
    let mut ui = trail(&log);
    tab_to(&mut ui, Role::Link, "Sites");
    key(&mut ui, Key::Enter);
    key(&mut ui, Key::Left);
    expect_focus(&ui, Role::Link, "Home");
    key(&mut ui, Key::Space);
    assert_eq!(log.take(), ["sites", "home"]);
    walk("breadcrumbs", &mut trail(&log));
}

fn breadcrumbs_accessibility() {
    let log = Log::default();
    let mut ui = trail(&log);
    named("breadcrumbs", &ui);
    act(&mut ui, Role::Link, "Home", Action::Click);
    assert_eq!(log.take(), ["home"]);

    assert!(!get(&ui, Role::Link, "Here").supports_action(Action::Click));
}

// expander

fn folded(open: RwSignal<bool>) -> TestApp {
    mount(move || expander("Details", open, button("Inside")))
}

fn expander_keyboard() {
    let open = signal(false);
    let mut ui = folded(open);
    tab_to(&mut ui, Role::Button, "Details");
    key(&mut ui, Key::Enter);
    assert!(open.get());
    tab_to(&mut ui, Role::Button, "Inside");
    // Closed from outside while the focus is inside: it does not stay there.
    open.set(false);
    ui.pump_frame();
    assert_ne!(focused(&ui).1, "Inside");
    let mut ui = folded(open);
    tab_to(&mut ui, Role::Button, "Details");
    key(&mut ui, Key::Space);
    assert!(open.get());
    walk("expander", &mut folded(open));
}

fn expander_accessibility() {
    let open = signal(false);
    let mut ui = folded(open);
    named("expander", &ui);
    act(&mut ui, Role::Button, "Details", Action::Expand);
    assert_eq!(get(&ui, Role::Button, "Details").is_expanded(), Some(true));
    find(&ui, Role::Button, "Inside");
    act(&mut ui, Role::Button, "Details", Action::Collapse);
    assert!(!open.get());
    act(&mut ui, Role::Button, "Details", Action::Click);
    assert!(open.get());
}

// splitters

fn panes(across: RwSignal<f64>, down: RwSignal<f64>) -> TestApp {
    mount(move || {
        vstack((
            hsplitter(across, label("a"), label("b")).frame_height(100.0),
            vsplitter(down, label("c"), label("d")).frame_height(100.0),
        ))
    })
}

fn splitters_keyboard() {
    let (across, down) = (signal(0.5), signal(0.5));
    let mut ui = panes(across, down);
    tab_to(&mut ui, Role::Splitter, "Resize");
    key(&mut ui, Key::Right);
    assert!(across.get() > 0.5);
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Down);
    assert!(down.get() > 0.5);
    walk("splitters", &mut panes(across, down));
}

fn splitters_accessibility() {
    let (across, down) = (signal(0.5), signal(0.5));
    let mut ui = panes(across, down);
    named("splitters", &ui);
    act(&mut ui, Role::Splitter, "Resize", Action::Increment);
    assert!(across.get() > 0.5);
    act(&mut ui, Role::Splitter, "Resize", Action::Decrement);
    act(&mut ui, Role::Splitter, "Resize", Action::Focus);
    assert_eq!(focused(&ui).0, Role::Splitter);
}

// menus

fn bar(log: &Log, wrap: RwSignal<bool>) -> TestApp {
    let log = log.clone();
    mount(move || {
        menu_bar(vec![
            ("File", items(&log, wrap)),
            ("Edit", vec![MenuItem::action("Undo", |_| {})]),
        ])
    })
}

fn menu_bar_keyboard() {
    let (log, wrap) = (Log::default(), signal(false));
    let mut ui = bar(&log, wrap);
    tab_to(&mut ui, Role::MenuItem, "File");
    key(&mut ui, Key::Right);
    expect_focus(&ui, Role::MenuItem, "Edit");
    key(&mut ui, Key::Left);
    key(&mut ui, Key::Down);
    assert!(ui.has_open_popups());
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert_eq!(log.take(), ["open"]);
    expect_focus(&ui, Role::MenuItem, "File");
    keys(&mut ui, &[Key::Enter, Key::Escape]);
    assert!(!ui.has_open_popups());
    expect_focus(&ui, Role::MenuItem, "File");
    walk("menu bar", &mut bar(&log, wrap));
}

fn menu_bar_accessibility() {
    let (log, wrap) = (Log::default(), signal(false));
    let mut ui = bar(&log, wrap);
    named("menu bar", &ui);
    act(&mut ui, Role::MenuItem, "File", Action::Click);
    named("menu", &ui);
    act(&mut ui, Role::MenuItemCheckBox, "Wrap", Action::Click);
    assert!(wrap.get());
    act(&mut ui, Role::MenuItem, "File", Action::Click);
    act(&mut ui, Role::MenuItem, "Open", Action::Click);
    assert_eq!(log.take(), ["open"]);
    assert!(!ui.has_open_popups());
    act(&mut ui, Role::MenuItem, "File", Action::Click);
    act(&mut ui, Role::MenuItem, "More", Action::Click);
    act(&mut ui, Role::MenuItem, "Other", Action::Click);
    assert_eq!(log.take(), ["other"], "a submenu");
}

fn area(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || context_menu(button("Area"), items(&log, signal(false))))
}

fn context_menu_keyboard() {
    let log = Log::default();
    let mut ui = area(&log);
    tab_to(&mut ui, Role::Button, "Area");
    key(&mut ui, Key::ContextMenu);
    assert!(ui.has_open_popups());
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert_eq!(log.take(), ["open"]);
    expect_focus(&ui, Role::Button, "Area");
    shift(&mut ui, Key::F(10));
    assert!(ui.has_open_popups());
    key(&mut ui, Key::Escape);
    expect_focus(&ui, Role::Button, "Area");
    walk("context menu", &mut area(&log));
}

fn context_menu_accessibility() {
    let log = Log::default();
    let mut ui = area(&log);
    named("context menu", &ui);
    act(&mut ui, Role::Button, "Area", Action::ShowContextMenu);
    act(&mut ui, Role::MenuItem, "Open", Action::Click);
    assert_eq!(log.take(), ["open"]);
}

// popups and dialogs

fn popped(open: RwSignal<bool>) -> TestApp {
    mount(move || {
        popup(
            open,
            button("Anchor").on_click(move || open.set(true)),
            || button("Within"),
        )
        // The default keeps the focus on the anchor, where Tab closes the card.
        .focus(PopupFocus::MoveInside)
    })
}

fn popup_keyboard() {
    let open = signal(false);
    let mut ui = popped(open);
    tab_to(&mut ui, Role::Button, "Anchor");
    key(&mut ui, Key::Enter);
    assert!(ui.has_open_popups());
    expect_focus(&ui, Role::Button, "Within");
    key(&mut ui, Key::Escape);
    assert!(!open.get() && !ui.has_open_popups());
    expect_focus(&ui, Role::Button, "Anchor");
}

fn popup_accessibility() {
    let open = signal(false);
    let mut ui = popped(open);
    act(&mut ui, Role::Button, "Anchor", Action::Click);
    named("popup", &ui);
    find(&ui, Role::Button, "Within");
}

fn asked(open: RwSignal<bool>, log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        vstack((
            button("Ask").on_click(move || open.set(true)),
            dialog(open, move || {
                let log = log.clone();
                vstack((
                    label("Sure?"),
                    dialog_buttons((
                        button("No").on_click(move || open.set(false)),
                        button("Yes").on_click(log.click("yes")),
                    )),
                ))
            })
            .title("Question"),
        ))
    })
}

fn dialog_keyboard() {
    let (open, log) = (signal(false), Log::default());
    let mut ui = asked(open, &log);
    tab_to(&mut ui, Role::Button, "Ask");
    key(&mut ui, Key::Enter);
    // Tab stays inside, and nothing behind can be reached.
    let mut stops = Vec::new();
    for _ in 0..8 {
        key(&mut ui, Key::Tab);
        assert!(ring_shown(&ui));
        stops.push(focused(&ui).1);
    }
    assert!(stops.contains(&"Yes".to_owned()) && stops.contains(&"No".to_owned()));
    assert!(
        !stops.iter().any(|s| s == "Ask" || s == "Before"),
        "{stops:?}"
    );
    tab_to(&mut ui, Role::Button, "Yes");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["yes"]);
    key(&mut ui, Key::Escape);
    assert!(!open.get());
    expect_focus(&ui, Role::Button, "Ask");
}

fn dialog_accessibility() {
    let (open, log) = (signal(false), Log::default());
    let mut ui = asked(open, &log);
    act(&mut ui, Role::Button, "Ask", Action::Click);
    named("dialog", &ui);
    let (_, dialog) = find(&ui, Role::Dialog, "Question");
    assert!(dialog.is_modal());
    assert!(
        !nodes(&ui).iter().any(|(_, n)| n.label() == Some("Before")),
        "what is behind a dialog is not there"
    );
    act(&mut ui, Role::Button, "No", Action::Click);
    assert!(!open.get());
}

fn message(log: &Log, again: RwSignal<bool>) -> TestApp {
    let log = log.clone();
    mount(move || {
        let log = log.clone();
        message_box_view(
            "Title",
            "Message",
            PromptIconKind::Warning,
            Some(("Do not ask", again)),
            vec![MessageButton::new(
                "Fine",
                MessageButtonRole::Accept,
                move |_| log.say("fine"),
            )],
        )
    })
}

fn message_box_keyboard() {
    let (log, again) = (Log::default(), signal(false));
    let mut ui = message(&log, again);
    tab_to(&mut ui, Role::CheckBox, "Do not ask");
    key(&mut ui, Key::Space);
    tab_to(&mut ui, Role::Button, "Fine");
    key(&mut ui, Key::Enter);
    assert!(again.get());
    assert_eq!(log.take(), ["fine"]);
}

fn message_box_accessibility() {
    let (log, again) = (Log::default(), signal(false));
    let mut ui = message(&log, again);
    named("message box", &ui);
    act(&mut ui, Role::CheckBox, "Do not ask", Action::Click);
    act(&mut ui, Role::Button, "Fine", Action::Click);
    assert!(again.get());
    assert_eq!(log.take(), ["fine"]);
}

// tooltip

fn hinted() -> TestApp {
    mount(|| {
        vstack((
            tooltip(button("Hint"), "What it does"),
            tooltip_view(button("Rich"), || label("more")),
        ))
    })
}

fn tooltip_keyboard() {
    let mut ui = hinted();
    tab_to(&mut ui, Role::Button, "Hint");
    ui.advance_time(std::time::Duration::from_secs(2));
    assert!(ui.drawn_texts().contains(&"What it does"));
    key(&mut ui, Key::Escape);
    assert!(!ui.drawn_texts().contains(&"What it does"));
}

fn tooltip_accessibility() {
    let ui = hinted();
    named("tooltip", &ui);
    let hint = get(&ui, Role::Button, "Hint");
    assert_eq!(hint.description(), Some("What it does"));
}

// toasts

fn noted(log: &Log) -> (TestApp, Toasts) {
    let notes = Rc::new(Cell::new(None));
    let (out, log) = (notes.clone(), log.clone());
    let ui = mount(move || {
        let handle = toasts();
        out.set(Some(handle));
        toast_host(handle, button("Page"))
    });
    let notes: Toasts = notes.get().unwrap();
    notes
        .show("Saved")
        .action("Undo", move || log.say("undo"))
        .persistent();
    (ui, notes)
}

fn toast_keyboard() {
    let log = Log::default();
    let (mut ui, _) = noted(&log);
    ui.pump_frame();
    tab_to(&mut ui, Role::Button, "Undo");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["undo"]);
    let (mut ui, notes) = noted(&log);
    notes.show("Other").persistent();
    ui.pump_frame();
    tab_to(&mut ui, Role::Button, "Close");
    key(&mut ui, Key::Enter);
    assert_eq!(announced(&ui).len(), 1, "{:?}", announced(&ui));
    // The focus is empty, and the next Tab goes on from where it was.
    assert_eq!(focused(&ui).0, Role::Window);
    key(&mut ui, Key::Tab);
    assert_ne!(focused(&ui).1, "Before", "started again from the top");
}

fn toast_accessibility() {
    let log = Log::default();
    let (mut ui, _) = noted(&log);
    ui.pump_frame();
    named("toasts", &ui);
    assert!(announced(&ui).iter().any(|a| a.contains("Saved")));
    act(&mut ui, Role::Button, "Undo", Action::Click);
    assert_eq!(log.take(), ["undo"]);
    let (mut ui, _) = noted(&log);
    ui.pump_frame();
    act(&mut ui, Role::Button, "Close", Action::Click);
    assert!(announced(&ui).is_empty());
}

// command palette

fn palette(log: &Log, open: RwSignal<bool>) -> TestApp {
    let log = log.clone();
    mount(move || {
        let save = log.clone();
        vstack((
            button("Commands").on_click(move || open.set(true)),
            command_palette()
                .actions([palette_item(action("Save").run(move || save.say("save")))
                    .description("Write the file")])
                .open(open),
        ))
    })
}

fn palette_keyboard() {
    let (log, open) = (Log::default(), signal(false));
    let mut ui = palette(&log, open);
    tab_to(&mut ui, Role::Button, "Commands");
    key(&mut ui, Key::Enter);
    ui.type_text("sa");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["save"]);
    assert!(!open.get());
    expect_focus(&ui, Role::Button, "Commands");
    keys(&mut ui, &[Key::Enter, Key::Escape]);
    assert!(!open.get() && !ui.has_open_popups());
    expect_focus(&ui, Role::Button, "Commands");
}

fn palette_accessibility() {
    let (log, open) = (Log::default(), signal(false));
    let mut ui = palette(&log, open);
    act(&mut ui, Role::Button, "Commands", Action::Click);
    act(&mut ui, Role::ListBoxOption, "Save", Action::Click);
    assert_eq!(log.take(), ["save"]);
    assert!(!open.get());
}

// toolbar, empty state, decorations around a control

fn around(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        vstack((
            tool_bar((button("Cut").on_click(log.click("cut")),)),
            empty_state("Nothing").action(button("Add").on_click(log.click("add"))),
            busy_indicator(false, button("Idle").on_click(log.click("idle"))),
            drop_zone(button("Drop").on_click(log.click("drop"))),
            card(button("Card").on_click(log.click("card"))),
            group_box("Group", button("Boxed").on_click(log.click("boxed"))),
        ))
    })
}

const AROUND: [(&str, &str); 6] = [
    ("Cut", "cut"),
    ("Add", "add"),
    ("Idle", "idle"),
    ("Drop", "drop"),
    ("Card", "card"),
    ("Boxed", "boxed"),
];

fn around_keyboard() {
    let log = Log::default();
    let mut ui = around(&log);
    for (name, done) in AROUND {
        tab_to(&mut ui, Role::Button, name);
        key(&mut ui, Key::Enter);
        assert_eq!(log.take(), [done]);
    }
    walk("containers", &mut around(&log));
}

fn around_accessibility() {
    // Work in progress says so, with what it is doing.
    let ui = mount(|| busy_indicator(true, label("Page")).message("Loading"));
    let busy = get(&ui, Role::Group, "Loading");
    assert!(busy.is_busy() && busy.live().is_some());
    let log = Log::default();
    let mut ui = around(&log);
    named("containers", &ui);
    for (name, done) in AROUND {
        act(&mut ui, Role::Button, name, Action::Click);
        assert_eq!(log.take(), [done]);
    }
}

// navigation pane

fn navigation(page: RwSignal<usize>) -> TestApp {
    mount(move || {
        let mut items = vec![
            nav_item("Home", button("Inside")),
            nav_item("Alarms", label("alarms")).badge("7"),
        ];
        items.extend(nav_section("Data", [nav_item("Meters", label("meters"))]));
        navigation_view(page, items).frame_height(240.0)
    })
}

fn navigation_keyboard() {
    let page = signal(0);
    let mut ui = navigation(page);
    tab_to(&mut ui, Role::Link, "Home");
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert_eq!(page.get(), 1);
    // The arrows pass over the title of a section.
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert_eq!(page.get(), 2);
    expect_focus(&ui, Role::Link, "Meters");
    // Above the first destination is the button that folds the pane.
    keys(&mut ui, &[Key::Home, Key::Up]);
    walk("navigation", &mut navigation(signal(0)));
}

fn navigation_accessibility() {
    let page = signal(0);
    let mut ui = navigation(page);
    named("navigation", &ui);
    act(&mut ui, Role::Link, "Alarms", Action::Click);
    assert_eq!(page.get(), 1);
    assert_eq!(get(&ui, Role::Link, "Alarms").is_selected(), Some(true));
    act(&mut ui, Role::Link, "Meters", Action::Click);
    assert_eq!(page.get(), 2);
    let toggle = "Toggle navigation";
    assert_eq!(get(&ui, Role::Button, toggle).is_expanded(), Some(true));
    act(&mut ui, Role::Button, toggle, Action::Click);
    assert_eq!(get(&ui, Role::Button, toggle).is_expanded(), Some(false));
}

// what a finger does, for everyone else

fn paged(pages: Pages) -> TestApp {
    mount(move || {
        page_stack(
            pages,
            button("Open").on_click(move || pages.push("Details", || button("Inside"))),
        )
        .frame_height(200.0)
    })
}

fn pages_keyboard() {
    let pages = Pages::new();
    let mut ui = paged(pages);
    tab_to(&mut ui, Role::Button, "Open");
    key(&mut ui, Key::Enter);
    ui.run_until_idle();
    assert_eq!(pages.depth(), 1);
    tab_to(&mut ui, Role::Button, "Back");
    key(&mut ui, Key::Enter);
    ui.run_until_idle();
    assert_eq!(pages.depth(), 0);
    tab_to(&mut ui, Role::Button, "Open");
}

fn pages_accessibility() {
    let pages = Pages::new();
    let mut ui = paged(pages);
    act(&mut ui, Role::Button, "Open", Action::Click);
    ui.run_until_idle();
    named("page_stack", &ui);
    get(&ui, Role::Heading, "Details");
    assert!(
        !nodes(&ui).iter().any(|(_, n)| n.label() == Some("Open")),
        "the page below is not there"
    );
    act(&mut ui, Role::Button, "Back", Action::Click);
    assert_eq!(pages.depth(), 0);
}

fn swiped(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        let (star, remove) = (log.clone(), log.clone());
        swipe_actions(button("Row")).trailing([
            swipe_action("Star", move || star.say("star")),
            swipe_action("Remove", move || remove.say("remove")).danger(),
        ])
    })
}

fn swipe_keyboard() {
    let log = Log::default();
    let mut ui = swiped(&log);
    tab_to(&mut ui, Role::Button, "Row");
    keys(&mut ui, &[Key::ContextMenu, Key::Down, Key::Enter]);
    assert_eq!(log.take().len(), 1, "an action of the menu ran");
}

fn swipe_accessibility() {
    let log = Log::default();
    let mut ui = swiped(&log);
    named("swipe_actions", &ui);
    act(&mut ui, Role::Button, "Remove", Action::Click);
    assert_eq!(log.take(), ["remove"]);
}

fn pulled(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || pull_to_refresh(false, move || log.say("load"), button("Row")))
}

fn refresh_keyboard() {
    let log = Log::default();
    let mut ui = pulled(&log);
    tab_to(&mut ui, Role::Button, "Row");
    key(&mut ui, Key::F(5));
    assert_eq!(log.take(), ["load"]);
}

fn refresh_accessibility() {
    let log = Log::default();
    let mut ui = pulled(&log);
    named("pull_to_refresh", &ui);
    act(&mut ui, Role::Button, "Refresh", Action::Click);
    assert_eq!(log.take(), ["load"]);
}

// tabs

fn tabbed(page: RwSignal<usize>) -> TestApp {
    mount(move || {
        tab_control(
            page,
            vec![
                tab_item("One", button("First page")),
                tab_item("Two", label("2")),
            ],
        )
        .frame_height(120.0)
    })
}

/// Two connected strips, with a tab in the first.
fn connected(moves: Log) -> TestApp {
    mount(move || {
        let link = tab_link(move |m: TabMove<String>| moves.say(format!("{} {}", m.key, m.to)));
        let strip = move |index: usize, name: &'static str, link: &TabLink<String>| {
            tab_control(
                signal(0),
                vec![tab_factory_item(name, name, move |tree| {
                    label(name).build(tree)
                })],
            )
            .linked(link, index)
            .frame_height(90.0)
        };
        col![strip(0, "Here", &link), strip(1, "There", &link)]
    })
}

fn tabs_keyboard() {
    let moved = Log::default();
    let mut ui = connected(moved.clone());
    tab_to(&mut ui, Role::Tab, "Here");
    ui.press_key(Key::PageDown, Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(moved.take(), ["Here 1"]);
    let page = signal(0);
    let mut ui = tabbed(page);
    tab_to(&mut ui, Role::Tab, "One");
    key(&mut ui, Key::Right);
    assert_eq!(page.get(), 1);
    expect_focus(&ui, Role::Tab, "Two");
    key(&mut ui, Key::Left);
    walk("tabs", &mut tabbed(signal(0)));
    let moves = Log::default();
    let log = moves.clone();
    let mut ui = mount(move || {
        keyed_tabs(
            signal(rows()),
            signal(Some("One".to_owned())),
            |s| s.clone(),
            |s| s.clone(),
            |s| label(s.clone()),
        )
        .on_reorder(move |m: Reorder<String>| log.say(m.target))
        .frame_height(120.0)
    });
    tab_to(&mut ui, Role::Tab, "One");
    ui.press_key(Key::PageDown, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(moves.take(), ["Two"]);
}

fn tabs_accessibility() {
    let moved = Log::default();
    let mut ui = connected(moved.clone());
    let previous = "Move to the previous tab group";
    let offered = get(&ui, Role::Tab, "There");
    let id = offered
        .custom_actions()
        .iter()
        .find(|a| &*a.description == previous)
        .expect("offered")
        .id;
    let data = ActionData::CustomAction(id);
    send(
        &mut ui,
        Role::Tab,
        "There",
        Action::CustomAction,
        Some(data),
    );
    assert_eq!(moved.take(), ["There 0"]);
    let page = signal(0);
    let mut ui = tabbed(page);
    act(&mut ui, Role::Tab, "Two", Action::Click);
    assert_eq!(page.get(), 1);
    assert_eq!(get(&ui, Role::Tab, "Two").is_selected(), Some(true));
}

// numbers and text

fn fields(number: RwSignal<i32>, text: RwSignal<String>, secret: RwSignal<String>) -> TestApp {
    mount(move || {
        vstack((
            numeric_up_down(number).accessible_label("Count"),
            text_box(text).accessible_label("Title"),
            password_box(secret).accessible_label("Secret"),
            multi_line_text_box(text)
                .frame_height(80.0)
                .accessible_label("Notes"),
        ))
    })
}

fn fields_keyboard() {
    let (number, text, secret) = (signal(3), signal(String::new()), signal(String::new()));
    let mut ui = fields(number, text, secret);
    tab_to(&mut ui, Role::SpinButton, "Count");
    key(&mut ui, Key::Up);
    assert_eq!(number.get(), 4);
    key(&mut ui, Key::Down);
    assert_eq!(number.get(), 3);
    tab_to(&mut ui, Role::TextInput, "Title");
    ui.type_text("abc");
    assert_eq!(text.get(), "abc");
    tab_to(&mut ui, Role::PasswordInput, "Secret");
    ui.type_text("pw");
    assert_eq!(secret.get(), "pw");
    tab_to(&mut ui, Role::Button, "Show");
    key(&mut ui, Key::Enter);
    // What it shows is not told to a test; the button says which state it is in.
    expect_focus(&ui, Role::Button, "Hide");
    tab_to(&mut ui, Role::MultilineTextInput, "Notes");
    keys(&mut ui, &[Key::End, Key::Enter]);
    ui.type_text("d");
    assert_eq!(text.get(), "abc\nd");
    // A text area keeps Enter, not Tab.
    key(&mut ui, Key::Tab);
    expect_focus(&ui, Role::Button, "After");
    walk("fields", &mut fields(number, text, secret));
}

fn fields_accessibility() {
    let (number, text, secret) = (signal(3), signal(String::new()), signal(String::new()));
    let mut ui = fields(number, text, secret);
    named("fields", &ui);
    act(&mut ui, Role::SpinButton, "Count", Action::Increment);
    assert_eq!(number.get(), 4);
    act(&mut ui, Role::SpinButton, "Count", Action::Decrement);
    set_number(&mut ui, Role::SpinButton, "Count", 9.0);
    assert_eq!(number.get(), 9);
    set_text(&mut ui, Role::TextInput, "Title", "abc");
    assert_eq!(get(&ui, Role::TextInput, "Title").value(), Some("abc"));
    set_text(&mut ui, Role::PasswordInput, "Secret", "pw");
    assert_eq!(secret.get(), "pw");
    let shown = get(&ui, Role::PasswordInput, "Secret");
    assert!(shown.value().is_none_or(|v| !v.contains("pw")), "redacted");
    act(&mut ui, Role::Button, "Show", Action::Click);
    set_text(&mut ui, Role::MultilineTextInput, "Notes", "two\nlines");
    assert_eq!(text.get(), "two\nlines");
}

// code

fn code(source: RwSignal<String>) -> TestApp {
    mount(move || {
        vstack((
            code_box(source)
                .frame_height(80.0)
                .accessible_label("Source"),
            code_box("fn main() {}")
                .frame_height(80.0)
                .accessible_label("Shown"),
        ))
    })
}

fn code_keyboard() {
    let source = signal(String::from("a"));
    let mut ui = code(source);
    tab_to(&mut ui, Role::MultilineTextInput, "Source");
    keys(&mut ui, &[Key::End, Key::Enter]);
    ui.type_text("b");
    assert_eq!(source.get(), "a\nb");
    // Enter stays in it and Tab indents; Escape, then Tab, goes on.
    key(&mut ui, Key::Tab);
    assert_eq!(source.get(), "a\nb   ");
    keys(&mut ui, &[Key::Escape, Key::Tab]);
    expect_focus(&ui, Role::MultilineTextInput, "Shown");
    // A box that only shows never takes Tab.
    key(&mut ui, Key::Tab);
    expect_focus(&ui, Role::Button, "After");
    walk("code", &mut code(source));
}

fn code_accessibility() {
    let source = signal(String::new());
    let mut ui = code(source);
    named("code", &ui);
    let leave = Some("Press Escape, then Tab to leave");
    let edited = get(&ui, Role::MultilineTextInput, "Source");
    assert_eq!(edited.description(), leave);
    assert_eq!(
        get(&ui, Role::MultilineTextInput, "Shown").description(),
        None
    );
    set_text(&mut ui, Role::MultilineTextInput, "Source", "two\nlines");
    assert_eq!(source.get(), "two\nlines");
    let shown = get(&ui, Role::MultilineTextInput, "Shown");
    assert_eq!(shown.value(), Some("fn main() {}"));

    // Only while Tab indents, after a field's own words, and in the app's language.
    let indents = signal(true);
    let ui = mount(move || {
        code_box(signal(String::new()))
            .tab_indents(indents)
            .hint("SQL only")
            .accessible_label("Query")
    });
    let described = |ui: &TestApp| {
        get(ui, Role::MultilineTextInput, "Query")
            .description()
            .map(str::to_owned)
    };
    let both = "Press Escape, then Tab to leave. SQL only";
    assert_eq!(described(&ui).as_deref(), Some(both));
    let mut ui = ui;
    indents.set(false);
    ui.pump_frame();
    assert_eq!(described(&ui).as_deref(), Some("SQL only"));
    indents.set(true);

    #[cfg(feature = "locale-pt-br")]
    {
        let ui = TestApp::builder()
            .size(700, 400)
            .theme(theme())
            .locale(sagui::core::localization::packs::brazilian_portuguese())
            .mount(|| code_box(signal(String::new())).accessible_label("Query"));
        assert_eq!(
            described(&ui).as_deref(),
            Some("Pressione Escape e depois Tab para sair")
        );
    }
}

// forms

fn asked_for(name: RwSignal<String>, log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        let sent = log.clone();
        form((
            text_box(name).label("Name").required(),
            form_field(signal(false), checkbox("Agree", signal(false))),
            submit_button("Send"),
            reset_button("Clear"),
        ))
        .on_submit(move || sent.say("sent"))
    })
}

fn form_keyboard() {
    let (name, log) = (signal(String::new()), Log::default());
    let mut ui = asked_for(name, &log);
    tab_to(&mut ui, Role::Button, "Send");
    key(&mut ui, Key::Enter);
    assert!(log.take().is_empty(), "sent without the required name");
    // Refused: the focus goes to what is wrong.
    expect_focus(&ui, Role::TextInput, "Name");
    ui.type_text("Ana");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["sent"]);
    tab_to(&mut ui, Role::Button, "Clear");
    key(&mut ui, Key::Enter);
    assert_eq!(name.get(), "");
}

fn form_accessibility() {
    let (name, log) = (signal(String::new()), Log::default());
    let mut ui = asked_for(name, &log);
    assert!(get(&ui, Role::TextInput, "Name").is_required());
    act(&mut ui, Role::Button, "Send", Action::Click);
    assert!(get(&ui, Role::TextInput, "Name").invalid().is_some());
    // The focus goes to what is wrong, which reads it out with the reason.
    assert_eq!(focused(&ui), (Role::TextInput, "Name".to_owned()));
    assert!(get(&ui, Role::TextInput, "Name").description().is_some());
    set_text(&mut ui, Role::TextInput, "Name", "Ana");
    act(&mut ui, Role::Button, "Send", Action::Click);
    assert_eq!(log.take(), ["sent"]);
    act(&mut ui, Role::Button, "Clear", Action::Click);
    assert_eq!(name.get(), "");
}

// select

fn selecting(pick: RwSignal<Option<String>>) -> TestApp {
    mount(move || {
        let texts = vec!["One".to_owned(), "Two".to_owned()];
        select(signal(texts), |s| s.clone())
            .format_label(String::clone)
            .selected(pick)
            .clearable()
            .accessible_label("Number")
    })
}

fn select_keyboard() {
    let pick = signal(None);
    let mut ui = selecting(pick);
    tab_to(&mut ui, Role::ComboBox, "Number");
    key(&mut ui, Key::Enter);
    assert!(ui.has_open_popups());
    keys(&mut ui, &[Key::Down, Key::Enter]);
    assert!(pick.get().is_some() && !ui.has_open_popups());
    expect_focus(&ui, Role::ComboBox, "Number");
    keys(&mut ui, &[Key::Enter, Key::Escape]);
    assert!(!ui.has_open_popups());
    expect_focus(&ui, Role::ComboBox, "Number");
    key(&mut ui, Key::Delete);
    assert_eq!(pick.get(), None, "cleared");
    walk("select", &mut selecting(pick));
}

fn select_accessibility() {
    let pick = signal(None);
    let mut ui = selecting(pick);
    named("select", &ui);
    act(&mut ui, Role::ComboBox, "Number", Action::Expand);
    assert_eq!(get(&ui, Role::ComboBox, "Number").is_expanded(), Some(true));
    act(&mut ui, Role::ListBoxOption, "Two", Action::Click);
    assert_eq!(pick.get().as_deref(), Some("Two"));
    assert_eq!(get(&ui, Role::ComboBox, "Number").value(), Some("Two"));
    act(&mut ui, Role::ComboBox, "Number", Action::Expand);
    act(&mut ui, Role::ComboBox, "Number", Action::Collapse);
    assert!(!ui.has_open_popups());
}

// colour

fn coloured(color: RwSignal<Color>) -> TestApp {
    mount(move || color_picker(color).accessible_label("Tint"))
}

fn color_keyboard() {
    let start = Color::rgb(30, 7, 30);
    let color = signal(start);
    let mut ui = coloured(color);
    tab_to(&mut ui, Role::ColorWell, "Tint");
    key(&mut ui, Key::Enter);
    assert!(ui.has_open_popups());
    for _ in 0..12 {
        key(&mut ui, Key::Tab);
        keys(&mut ui, &[Key::Right, Key::Enter]);
        if color.get() != start {
            break;
        }
    }
    assert_ne!(color.get(), start, "no key changes the colour");
    key(&mut ui, Key::Escape);
    assert!(!ui.has_open_popups());
    expect_focus(&ui, Role::ColorWell, "Tint");
}

fn color_accessibility() {
    let color = signal(Color::rgb(30, 7, 30));
    let mut ui = coloured(color);
    named("colour", &ui);
    act(&mut ui, Role::ColorWell, "Tint", Action::Click);
    assert_eq!(get(&ui, Role::ColorWell, "Tint").is_expanded(), Some(true));
}

// calendar and dates

fn day(d: u8) -> SimpleDate {
    SimpleDate::new(2026, 12, d)
}

fn month(date: RwSignal<SimpleDate>) -> TestApp {
    mount(move || calendar(date))
}

fn calendar_keyboard() {
    let date = signal(day(24));
    let mut ui = month(date);
    tab_to(&mut ui, Role::GridCell, "Thursday, 24 December 2026");
    keys(&mut ui, &[Key::Right, Key::Enter]);
    assert_eq!(date.get(), day(25));
    tab_to(&mut ui, Role::Button, "Next month");
    key(&mut ui, Key::Enter);
    find(&ui, Role::Grid, "January 2027");
    walk("calendar", &mut month(signal(day(24))));
}

fn calendar_accessibility() {
    let date = signal(day(24));
    let mut ui = month(date);
    named("calendar", &ui);
    act(
        &mut ui,
        Role::GridCell,
        "Friday, 25 December 2026",
        Action::Click,
    );
    assert_eq!(date.get(), day(25));
    let cell = get(&ui, Role::GridCell, "Friday, 25 December 2026");
    assert_eq!(cell.is_selected(), Some(true));
    act(&mut ui, Role::Button, "Next month", Action::Click);
    find(&ui, Role::Grid, "January 2027");
}

type Span = Option<(SimpleDate, SimpleDate)>;

fn dated(
    date: RwSignal<SimpleDate>,
    span: RwSignal<Span>,
    time: RwSignal<Option<SimpleTime>>,
) -> TestApp {
    mount(move || {
        vstack((
            date_picker(date).accessible_label("Due"),
            date_range_picker(span).accessible_label("Stay"),
            time_input(time).accessible_label("At"),
        ))
    })
}

fn dates_keyboard() {
    let (date, span, time) = (signal(day(24)), signal(None), signal(None));
    let mut ui = dated(date, span, time);
    tab_to(&mut ui, Role::DateInput, "Due");
    ui.press_key(Key::Down, Modifiers::ALT);
    assert!(ui.has_open_popups());
    keys(&mut ui, &[Key::Right, Key::Enter]);
    assert_eq!(date.get(), day(25));
    expect_focus(&ui, Role::DateInput, "Due");
    tab_to(&mut ui, Role::ComboBox, "Stay");
    key(&mut ui, Key::Enter);
    keys(&mut ui, &[Key::Enter, Key::Right, Key::Enter]);
    assert!(span.get().is_some());
    expect_focus(&ui, Role::ComboBox, "Stay");
    tab_to(&mut ui, Role::SpinButton, "Hour");
    keys(&mut ui, &[Key::Up, Key::Right, Key::Up]);
    assert!(time.get().is_some());
    walk("dates", &mut dated(date, span, time));
}

fn dates_accessibility() {
    let (date, span, time) = (signal(day(24)), signal(None), signal(None));
    let mut ui = dated(date, span, time);
    set_text(&mut ui, Role::DateInput, "Due", "12/26/2026");
    assert_eq!(date.get(), day(26));
    act(&mut ui, Role::ComboBox, "Stay", Action::Click);
    assert!(ui.has_open_popups());
    act(
        &mut ui,
        Role::GridCell,
        "Tuesday, 1 December 2026",
        Action::Click,
    );
    act(
        &mut ui,
        Role::GridCell,
        "Friday, 4 December 2026",
        Action::Click,
    );
    assert!(span.get().is_some());
    act(&mut ui, Role::SpinButton, "Hour", Action::Increment);
    act(&mut ui, Role::SpinButton, "Minute", Action::Increment);
    assert!(time.get().is_some());
}

// lists, tables, trees

fn rows() -> Vec<String> {
    vec!["One".into(), "Two".into(), "Three".into()]
}

fn listed(pick: RwSignal<Option<String>>) -> TestApp {
    mount(move || {
        list(signal(rows()), |s| s.clone())
            .format_label(String::clone)
            .selected(pick)
            .frame_height(120.0)
            .accessible_label("Rows")
    })
}

fn list_keyboard() {
    let pick = signal(None);
    let mut ui = listed(pick);
    tab_to(&mut ui, Role::ListBox, "Rows");
    keys(&mut ui, &[Key::Down, Key::Down]);
    assert!(pick.get().is_some());
    walk("list", &mut listed(signal(None)));
    // Reordering: Alt and the arrows.
    let moves = Log::default();
    let log = moves.clone();
    let mut ui = mount(move || {
        list(signal(rows()), |s| s.clone())
            .format_label(String::clone)
            .on_reorder(move |m: Reorder<String>| log.say(m.target))
            .frame_height(120.0)
            .accessible_label("Rows")
    });
    tab_to(&mut ui, Role::ListBox, "Rows");
    key(&mut ui, Key::Home);
    ui.press_key(Key::Down, Modifiers::ALT);
    assert_eq!(moves.take(), ["Two"]);
}

fn list_accessibility() {
    let pick = signal(None);
    let mut ui = listed(pick);
    named("list", &ui);
    act(&mut ui, Role::ListBoxOption, "Two", Action::Click);
    assert_eq!(pick.get().as_deref(), Some("Two"));
    let row = get(&ui, Role::ListBoxOption, "Two");
    assert_eq!(row.is_selected(), Some(true));
}

fn endless() -> TestApp {
    mount(|| {
        vstack((
            virtual_list(100usize, |i| label(format!("Line {i}")))
                .frame_height(100.0)
                .accessible_label("Lines"),
            virtual_grid(100usize, 200.0, 40.0, |i| label(format!("Cell {i}")))
                .frame_height(100.0)
                .accessible_label("Cells"),
        ))
    })
}

fn virtual_keyboard() {
    let mut ui = endless();
    for (name, last) in [("Lines", "Line 99"), ("Cells", "Cell 99")] {
        tab_to(&mut ui, Role::List, name);
        key(&mut ui, Key::End);
        assert!(ui.drawn_texts().contains(&last), "{name}: no End");
    }
    walk("virtual lists", &mut endless());
}

fn virtual_accessibility() {
    named("virtual lists", &endless());
}

fn tabled(pick: RwSignal<Option<String>>) -> TestApp {
    mount(move || {
        table(signal(rows()), |s| s.clone())
            .columns([Column::text("Name", |s: &String| s)])
            .selected(pick)
            .frame_height(160.0)
            .accessible_label("Table")
    })
}

fn table_keyboard() {
    let pick = signal(None);
    let mut ui = tabled(pick);
    tab_to(&mut ui, Role::Grid, "Table");
    keys(&mut ui, &[Key::Down, Key::Down]);
    assert!(pick.get().is_some());
    walk("table", &mut tabled(signal(None)));
    let moves = Log::default();
    let log = moves.clone();
    let mut ui = mount(move || {
        table(signal(rows()), |s| s.clone())
            .columns([
                Column::text("Name", |s: &String| s).sortable(true),
                Column::text("Again", |s: &String| s),
            ])
            .on_reorder(move |m: Reorder<String>| log.say(m.target))
            // Moving a column is part of this.
            .configurable_columns()
            .frame_height(160.0)
            .accessible_label("Table")
    });
    tab_to(&mut ui, Role::Grid, "Table");
    key(&mut ui, Key::Home);
    ui.press_key(Key::Down, Modifiers::ALT);
    assert_eq!(moves.take(), ["Two"], "a row moves");
    // Up from the first row is the header: sort, resize, move a column.
    keys(&mut ui, &[Key::Home, Key::Up]);
    key(&mut ui, Key::Enter);
    assert!(
        get(&ui, Role::ColumnHeader, "Name")
            .sort_direction()
            .is_some(),
        "sorted"
    );
    let width = |ui: &TestApp| {
        get(ui, Role::ColumnHeader, "Name")
            .bounds()
            .unwrap()
            .width()
    };
    let before = width(&ui);
    shift(&mut ui, Key::Right);
    assert!(width(&ui) > before, "resized");
    let left = |ui: &TestApp| get(ui, Role::ColumnHeader, "Name").bounds().unwrap().x0;
    let first = left(&ui);
    ui.press_key(Key::Right, Modifiers::CTRL);
    assert!(left(&ui) > first, "the column did not move");
}

fn table_accessibility() {
    let pick = signal(None);
    let mut ui = tabled(pick);
    named("table", &ui);
    act(&mut ui, Role::Row, "Two", Action::Click);
    assert_eq!(pick.get().as_deref(), Some("Two"));
    assert_eq!(get(&ui, Role::Row, "Two").is_selected(), Some(true));
}

fn treed(pick: RwSignal<Option<String>>) -> TestApp {
    mount(move || {
        tree(signal(rows()), |s| s.clone())
            .format_label(String::clone)
            .selected(pick)
            .frame_height(120.0)
            .accessible_label("Folders")
    })
}

fn tree_keyboard() {
    let pick = signal(None);
    let mut ui = treed(pick);
    tab_to(&mut ui, Role::TreeItem, "One");
    key(&mut ui, Key::Down);
    expect_focus(&ui, Role::TreeItem, "Two");
    key(&mut ui, Key::Enter);
    assert_eq!(pick.get().as_deref(), Some("Two"));
    walk("tree", &mut treed(signal(None)));
    let moves = Log::default();
    let log = moves.clone();
    let mut ui = mount(move || {
        tree(signal(rows()), |s| s.clone())
            .format_label(String::clone)
            .on_reorder(move |m: Reorder<String>| log.say(m.target))
            .frame_height(120.0)
            .accessible_label("Folders")
    });
    tab_to(&mut ui, Role::TreeItem, "One");
    ui.press_key(Key::Down, Modifiers::ALT);
    assert_eq!(moves.take(), ["Two"]);
}

fn tree_accessibility() {
    let pick = signal(None);
    let mut ui = treed(pick);
    named("tree", &ui);
    act(&mut ui, Role::TreeItem, "Two", Action::Click);
    assert_eq!(pick.get().as_deref(), Some("Two"));
    assert_eq!(get(&ui, Role::TreeItem, "Two").is_selected(), Some(true));
}

// scrolling

fn long() -> TestApp {
    mount(|| {
        let rows = (0..30)
            .map(|n| label(format!("Line {n}")))
            .collect::<Vec<_>>();
        scroll_viewer(vstack(rows)).height(120.0)
    })
}

fn scroll_keyboard() {
    let mut ui = long();
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Tab);
    assert_eq!(focused(&ui).0, Role::ScrollView);
    assert!(ring_shown(&ui));
    key(&mut ui, Key::End);
    assert!(ui.drawn_texts().contains(&"Line 29"));
    key(&mut ui, Key::Tab);
    expect_focus(&ui, Role::Button, "After");
}

fn scroll_accessibility() {
    let mut ui = long();
    act(&mut ui, Role::ScrollView, "", Action::ScrollDown);
    assert!(get(&ui, Role::ScrollView, "").scroll_y().unwrap() > 0.0);
}

// file dialog

fn files(log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        let (opened, cancelled) = (log.clone(), log.clone());
        file_dialog_view(
            "Open a file",
            signal(String::from("C:/")),
            signal(vec!["a.txt".to_owned(), "b.txt".to_owned()]),
            signal(None),
            move |_, chosen| opened.say(chosen.unwrap_or_default()),
            move |_| cancelled.say("cancel"),
        )
    })
}

fn file_keyboard() {
    let log = Log::default();
    let mut ui = files(&log);
    // The places come first, then the files.
    let mut stops = Vec::new();
    loop {
        key(&mut ui, Key::Tab);
        assert!(ring_shown(&ui), "no ring on {:?}", focused(&ui));
        stops.push(focused(&ui).0);
        if focused(&ui).1 == "Cancel" {
            break;
        }
        assert!(stops.len() < 12, "{stops:?}");
    }
    shift(&mut ui, Key::Tab);
    keys(&mut ui, &[Key::Down, Key::Down]);
    tab_to(&mut ui, Role::Button, "Open");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["b.txt"]);
    tab_to(&mut ui, Role::Button, "Cancel");
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["cancel"]);
    walk("file dialog", &mut files(&log));
}

fn file_accessibility() {
    let log = Log::default();
    let mut ui = files(&log);
    act(&mut ui, Role::ListBoxOption, "b.txt", Action::Click);
    act(&mut ui, Role::Button, "Open", Action::Click);
    act(&mut ui, Role::Button, "Cancel", Action::Click);
    assert_eq!(log.take(), ["b.txt", "cancel"]);
}

#[test]
fn list_check_boxes_are_ticked_by_space_and_accessibility() {
    let chosen = signal(std::collections::HashSet::<String>::new());
    let view = move || {
        mount(move || {
            list(signal(rows()), |s| s.clone())
                .format_label(String::clone)
                .selected_many(chosen)
                .checkboxes()
                .frame_height(120.0)
                .accessible_label("Rows")
        })
    };
    let mut ui = view();
    tab_to(&mut ui, Role::ListBox, "Rows");
    keys(&mut ui, &[Key::Home, Key::Space, Key::Down, Key::Space]);
    assert_eq!(chosen.get().len(), 2);
    keys(&mut ui, &[Key::Down]);
    assert_eq!(chosen.get().len(), 2, "moving alone ticks nothing");
    keys(&mut ui, &[Key::Up, Key::Space]);
    assert_eq!(chosen.get().len(), 1);

    chosen.set(Default::default());
    let mut ui = view();
    act(&mut ui, Role::ListBoxOption, "One", Action::Click);
    act(&mut ui, Role::ListBoxOption, "Three", Action::Click);
    assert_eq!(chosen.get().len(), 2);
    let ticked = get(&ui, Role::ListBoxOption, "One");
    assert_eq!(ticked.is_selected(), Some(true));
    act(&mut ui, Role::ListBoxOption, "One", Action::Click);
    assert_eq!(chosen.get().len(), 1);
}

// ----- what is left of each control -------------------------------------------

#[test]
fn calendar_titles_lead_to_months_and_years_and_back() {
    let date = signal(day(24));
    let mut ui = month(date);
    tab_to(&mut ui, Role::Button, "December 2026");
    key(&mut ui, Key::Enter);
    let march = get(&ui, Role::GridCell, "March");
    assert!(march.supports_action(Action::Click));
    tab_to(&mut ui, Role::Button, "2026");
    key(&mut ui, Key::Enter);
    act(&mut ui, Role::GridCell, "2027", Action::Click);
    tab_to(&mut ui, Role::GridCell, "December");
    keys(&mut ui, &[Key::Left, Key::Enter]);
    find(&ui, Role::Grid, "November 2027");
}

#[derive(Clone, PartialEq)]
struct Folder(String, Vec<Folder>);

#[test]
fn tree_branches_open_and_close_by_keys_and_accessibility() {
    let open = signal(std::collections::HashSet::<String>::new());
    let mut ui = mount(move || {
        let leaf = Folder("Child".into(), vec![]);
        tree(signal(vec![Folder("Parent".into(), vec![leaf])]), |f| {
            f.0.clone()
        })
        .children(|f| &f.1)
        .format_label(|f| f.0.clone())
        .expanded(open)
        .frame_height(120.0)
    });
    tab_to(&mut ui, Role::TreeItem, "Parent");
    key(&mut ui, Key::Right);
    assert!(open.get().contains("Parent"));
    key(&mut ui, Key::Left);
    assert!(open.get().is_empty());
    act(&mut ui, Role::TreeItem, "Parent", Action::Expand);
    find(&ui, Role::TreeItem, "Child");
    act(&mut ui, Role::TreeItem, "Parent", Action::Collapse);
    assert!(open.get().is_empty());
}

#[test]
fn several_rows_are_chosen_by_keys_and_accessibility() {
    let chosen = signal(std::collections::HashSet::<String>::new());
    let mut ui = mount(move || {
        list(signal(rows()), |s| s.clone())
            .format_label(String::clone)
            .selected_many(chosen)
            .frame_height(120.0)
            .accessible_label("Rows")
    });
    tab_to(&mut ui, Role::ListBox, "Rows");
    key(&mut ui, Key::Home);
    shift(&mut ui, Key::Down);
    assert_eq!(chosen.get().len(), 2);
    act(&mut ui, Role::ListBoxOption, "Three", Action::Click);
    assert_eq!(chosen.get().len(), 3);

    let chosen = signal(std::collections::HashSet::<String>::new());
    let mut ui = mount(move || {
        table(signal(rows()), |s| s.clone())
            .columns([Column::text("Name", |s: &String| s)])
            .selected_many(chosen)
            .frame_height(160.0)
            .accessible_label("Table")
    });
    tab_to(&mut ui, Role::Grid, "Table");
    key(&mut ui, Key::Home);
    shift(&mut ui, Key::Down);
    assert_eq!(chosen.get().len(), 2);
}

#[test]
fn tabs_that_do_not_fit_are_reached() {
    let page = signal(0);
    let many = move || {
        TestApp::builder()
            .size(260, 300)
            .theme(theme())
            .mount(move || {
                let tabs = (0..12)
                    .map(|n| tab_item(format!("Page {n}"), label("x")))
                    .collect::<Vec<_>>();
                tab_control(page, tabs).frame_height(120.0)
            })
    };
    let mut ui = many();
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Left);
    assert_eq!(page.get(), 11, "arrows reach every tab");
    let mut ui = many();
    act(&mut ui, Role::Button, "More", Action::Click);
    act(&mut ui, Role::MenuItem, "Page 3", Action::Click);
    assert_eq!(page.get(), 3);
}

#[test]
fn a_time_and_a_text_box_are_cleared_without_a_pointer() {
    let time = signal(Some(SimpleTime::new(9, 30)));
    let text = signal(String::from("abc"));
    let mut ui = mount(move || {
        vstack((
            time_input(time).accessible_label("At"),
            text_box(text).clearable(true).accessible_label("Title"),
        ))
    });
    tab_to(&mut ui, Role::SpinButton, "Hour");
    key(&mut ui, Key::Delete);
    assert_eq!(time.get(), None);
    act(&mut ui, Role::Button, "Clear", Action::Click);
    assert_eq!(text.get(), "");
}

#[test]
fn the_navigation_pane_folds_by_keys() {
    let mut ui = navigation(signal(0));
    tab_to(&mut ui, Role::Link, "Home");
    keys(&mut ui, &[Key::Home, Key::Up, Key::Enter]);
    let node = get(&ui, Role::Button, "Toggle navigation");
    assert_eq!(node.is_expanded(), Some(false));
}

#[test]
fn a_colour_is_chosen_by_accessibility() {
    let start = Color::rgb(30, 7, 30);
    let color = signal(start);
    let mut ui = coloured(color);
    act(&mut ui, Role::ColorWell, "Tint", Action::Click);
    act(&mut ui, Role::Slider, "Brightness", Action::Increment);
    assert_ne!(color.get(), start);
    let swatch = nodes(&ui)
        .into_iter()
        .find(|(_, n)| n.role() == Role::ListBoxOption)
        .expect("no swatch");
    let after_slider = color.get();
    ui.perform_accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: swatch.0,
        data: None,
    });
    assert_ne!(color.get(), after_slider);
}

// ----- inside what floats -----------------------------------------------------

/// Goes round inside an open popup or dialog: a ring at every stop, from top to
/// bottom, and the same way back. Returns the names passed.
#[track_caller]
fn walk_inside(name: &str, ui: &mut TestApp) -> Vec<String> {
    let stop = |ui: &TestApp| {
        let id = ui.focused().expect("nothing focused");
        (id, focused(ui), ui.bounds_of(id))
    };
    key(ui, Key::Tab);
    assert!(ring_shown(ui), "{name}: no ring on {:?}", focused(ui));
    let first = stop(ui);
    let mut stops = vec![first.clone()];
    loop {
        key(ui, Key::Tab);
        assert!(ring_shown(ui), "{name}: no ring on {:?}", focused(ui));
        let next = stop(ui);
        if next.0 == first.0 && next.1 == first.1 {
            break;
        }
        assert!(
            stops.len() < 60,
            "{name}: Tab does not come round: {stops:?}"
        );
        stops.push(next);
    }
    // Once round at most one step up, from the last to the first.
    let ups = (0..stops.len())
        .filter(|&i| stops[(i + 1) % stops.len()].2.y0 < stops[i].2.y0 - 0.5)
        .count();
    assert!(ups <= 1, "{name}: Tab does not go down the page: {stops:?}");
    for before in stops.iter().rev() {
        shift(ui, Key::Tab);
        assert_eq!(focused(ui), before.1, "{name}: Shift+Tab");
    }
    stops.into_iter().map(|s| s.1.1).collect()
}

#[test]
fn tab_order_and_ring_inside_a_dialog() {
    let (open, log) = (signal(false), Log::default());
    let mut ui = asked(open, &log);
    tab_to(&mut ui, Role::Button, "Ask");
    key(&mut ui, Key::Enter);
    let names = walk_inside("dialog", &mut ui);
    assert!(names.contains(&"Yes".into()) && !names.contains(&"Before".into()));
}

#[test]
fn tab_order_and_ring_inside_a_popup() {
    let open = signal(false);
    let mut ui = mount(move || {
        popup(
            open,
            button("Anchor").on_click(move || open.set(true)),
            || vstack((button("First"), button("Second"))),
        )
    });
    tab_to(&mut ui, Role::Button, "Anchor");
    key(&mut ui, Key::Enter);
    for name in ["First", "Second"] {
        key(&mut ui, Key::Tab);
        assert!(ring_shown(&ui));
        expect_focus(&ui, Role::Button, name);
    }
    shift(&mut ui, Key::Tab);
    expect_focus(&ui, Role::Button, "First");
}

#[test]
fn the_palette_keeps_one_field_and_moves_by_arrows() {
    let (log, open) = (Log::default(), signal(false));
    let mut ui = palette(&log, open);
    tab_to(&mut ui, Role::Button, "Commands");
    key(&mut ui, Key::Enter);
    let field = ui.focused();
    assert!(ring_shown(&ui));
    // One field: the arrows move through the commands, Tab stays on it.
    key(&mut ui, Key::Down);
    key(&mut ui, Key::Tab);
    assert_eq!(ui.focused(), field);
    shift(&mut ui, Key::Tab);
    assert_eq!(ui.focused(), field);
}

#[test]
fn tab_order_and_ring_inside_the_colour_popup() {
    let mut ui = coloured(signal(Color::rgb(30, 7, 30)));
    tab_to(&mut ui, Role::ColorWell, "Tint");
    key(&mut ui, Key::Enter);
    // The square has the focus on opening, then down the popup.
    let mut inside = vec![focused(&ui)];
    for _ in 0..3 {
        key(&mut ui, Key::Tab);
        assert!(ring_shown(&ui), "no ring on {:?}", focused(&ui));
        inside.push(focused(&ui));
    }
    assert_eq!(
        inside.iter().map(|s| s.0).collect::<Vec<_>>(),
        [
            Role::Group,
            Role::Slider,
            Role::TextInput,
            Role::ListBoxOption
        ],
        "{inside:?}"
    );
    for before in inside[..3].iter().rev() {
        shift(&mut ui, Key::Tab);
        assert_eq!(focused(&ui), *before);
    }
    key(&mut ui, Key::Escape);
    expect_focus(&ui, Role::ColorWell, "Tint");
    // Past the end it closes and goes on after the well.
    key(&mut ui, Key::Enter);
    keys(&mut ui, &[Key::Tab; 4]);
    expect_focus(&ui, Role::Button, "After");
    assert!(!ui.has_open_popups());
}

// ----- off --------------------------------------------------------------------

/// Every control that can be turned off, off.
fn disabled_controls() -> Vec<(&'static str, TestApp)> {
    let text = signal(String::from("abc"));
    let texts = || vec!["One".to_owned(), "Two".to_owned()];
    macro_rules! off {
        ($($name:literal: $view:expr,)+) => {
            vec![$(($name, mount(move || $view))),+]
        };
    }
    off![
        "button": button("Go").enabled(false),
        "icon_button": icon_button(DASH, "Dash").enabled(false),
        "repeat_button": repeat_button("Again").enabled(false),
        "toggle_button": toggle_button("Bold", signal(false)).enabled(false),
        "button_group": button_group((button("Left"),)).enabled(false),
        "split_button": split_button("Save", |_| {}, vec![]).enabled(false),
        "drop_down_button": drop_down_button("Menu", vec![]).enabled(false),
        "checkbox": checkbox("Check", signal(false)).enabled(false),
        "radio_group": radio_group([1, 2], signal(1)).enabled(false),
        "radio_button": radio_button("Alone", 7, signal(1)).enabled(false),
        "toggle_switch": toggle_switch("Switch", signal(false)).enabled(false),
        "slider": slider(signal(1.0), 0.0, 9.0).enabled(false),
        "range_slider": range_slider(signal((1.0, 2.0)), 0.0, 9.0).enabled(false),
        "segmented": segmented([1, 2], signal(1)).enabled(false),
        "breadcrumbs": breadcrumbs(vec![crumb("Home").on_click(|| {}), crumb("Here")])
            .enabled(false),
        "expander": expander("Details", signal(false), button("Inside")).enabled(false),
        "hsplitter": hsplitter(signal(0.5), label("a"), label("b"))
            .frame_height(60.0)
            .enabled(false),
        "menu_bar": menu_bar(vec![("File", vec![])]).enabled(false),
        "context_menu": context_menu(button("Area"), vec![]).enabled(false),
        "navigation_view": navigation_view(signal(0), vec![nav_item("Home", button("Page"))])
            .frame_height(200.0)
            .enabled(false),
        "tab_control": tab_control(signal(0), vec![tab_item("One", button("Page"))])
            .frame_height(90.0)
            .enabled(false),
        "numeric_up_down": numeric_up_down(signal(1)).enabled(false),
        "text_box": text_box(text).clearable(true).enabled(false),
        "password_box": password_box(text).enabled(false),
        "multi_line_text_box": multi_line_text_box(text).frame_height(60.0).enabled(false),
        "code_box": code_box(text).frame_height(60.0).enabled(false),
        "form": form((text_box(text), submit_button("Send"))).enabled(false),
        "select": select(signal(texts()), |s| s.clone()).enabled(false),
        "color_picker": color_picker(signal(Color::rgb(1, 2, 3))).enabled(false),
        "calendar": calendar(signal(day(24))).enabled(false),
        "date_picker": date_picker(signal(day(24))).enabled(false),
        "date_range_picker": date_range_picker(signal(None)).enabled(false),
        "time_input": time_input(signal(None::<SimpleTime>)).enabled(false),
        "list": list(signal(texts()), |s| s.clone())
            .format_label(String::clone)
            .frame_height(90.0)
            .enabled(false),
        "list with check boxes": list(signal(texts()), |s| s.clone())
            .format_label(String::clone)
            .selected_many(signal(std::collections::HashSet::<String>::new()))
            .checkboxes()
            .frame_height(90.0)
            .enabled(false),
        "virtual_grid": virtual_grid(100usize, 200.0, 40.0, |i| label(format!("Cell {i}")))
            .frame_height(90.0)
            .enabled(false),
        "drop_zone": drop_zone(button("Drop")).enabled(false),
        "vsplitter": vsplitter(signal(0.5), label("a"), label("b"))
            .frame_height(60.0)
            .enabled(false),
        "popup": popup(signal(false), button("Anchor"), || button("First")).enabled(false),
        "tooltip": tooltip(button("Hint"), "What it does").enabled(false),
        "keyed_tabs": keyed_tabs(
            signal(texts()),
            signal(None),
            |s| s.clone(),
            |s| s.clone(),
            |s| label(s.clone()),
        )
        .on_close(|_| {})
        .frame_height(90.0)
        .enabled(false),
        "localized_button": localized_button(sagui::core::localization::Message::Close)
            .enabled(false),
        "virtual_list": virtual_list(100usize, |i| label(format!("Line {i}")))
            .frame_height(90.0)
            .enabled(false),
        "table": table(signal(texts()), |s| s.clone())
            .columns([Column::text("Name", |s: &String| s)])
            .frame_height(120.0)
            .enabled(false),
        "tree": tree(signal(texts()), |s| s.clone())
            .format_label(String::clone)
            .frame_height(90.0)
            .enabled(false),
        "empty_state": empty_state("Nothing").action(button("Add")).enabled(false),
        "tool_bar": tool_bar((button("Cut"),)).enabled(false),
        "card": card(button("Card")).enabled(false),
        "group_box": group_box("Group", button("Boxed")).enabled(false),
        "scroll_viewer": scroll_viewer(vstack((label("a"), label("b"))))
            .enabled(false)
            .frame_height(20.0),
    ]
}

#[test]
fn a_control_that_is_off_takes_nothing_and_says_so() {
    let mut wrong = Vec::new();
    for (name, mut ui) in disabled_controls() {
        key(&mut ui, Key::Tab);
        key(&mut ui, Key::Tab);
        if focused(&ui).1 != "After" {
            wrong.push(format!("{name}: Tab stops at {:?}", focused(&ui)));
        }
        for (_, node) in nodes(&ui) {
            let mine = !matches!(node.label(), Some("Before" | "After"));
            let acts = [
                Action::Click,
                Action::Focus,
                Action::Increment,
                Action::Decrement,
                Action::SetValue,
                Action::Expand,
                Action::CustomAction,
            ]
            .into_iter()
            .any(|a| node.supports_action(a));
            if mine && acts && !node.is_disabled() {
                wrong.push(format!(
                    "{name}: {:?} {:?} looks usable",
                    node.role(),
                    node.label()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

macro_rules! table_of_controls {
    ($($keyboard:ident, $accessibility:ident: $($covers:literal)+;)+) => {
        fn controls() -> Vec<Control> {
            vec![$(Control {
                covers: &[$($covers),+],
                keyboard: $keyboard,
                accessibility: $accessibility,
            }),+]
        }
        $(
            mod $keyboard {
                #[test]
                fn keyboard_only() {
                    super::$keyboard();
                }

                #[test]
                fn accessibility_only() {
                    super::$accessibility();
                }
            }
        )+
    };
}

table_of_controls! {
    buttons_keyboard, buttons_accessibility:
        "button" "icon_button" "repeat_button" "toggle_button" "button_group" "localized_button";
    splits_keyboard, splits_accessibility: "split_button" "drop_down_button" "popup_menu";
    text_keyboard, text_accessibility: "text_block" "markup_text_block";
    choices_keyboard, choices_accessibility:
        "checkbox" "radio_group" "radio_button" "toggle_switch";
    sliders_keyboard, sliders_accessibility: "slider" "range_slider";
    segments_keyboard, segments_accessibility: "segmented";
    breadcrumbs_keyboard, breadcrumbs_accessibility: "breadcrumbs" "crumb";
    expander_keyboard, expander_accessibility: "expander";
    splitters_keyboard, splitters_accessibility: "hsplitter" "vsplitter";
    menu_bar_keyboard, menu_bar_accessibility: "menu_bar" "menu_item";
    context_menu_keyboard, context_menu_accessibility: "context_menu";
    popup_keyboard, popup_accessibility: "popup";
    dialog_keyboard, dialog_accessibility: "dialog" "bottom_sheet" "dialog_buttons";
    pages_keyboard, pages_accessibility: "page_stack";
    swipe_keyboard, swipe_accessibility: "swipe_actions" "swipe_action";
    refresh_keyboard, refresh_accessibility: "pull_to_refresh";
    message_box_keyboard, message_box_accessibility: "message_box_view";
    tooltip_keyboard, tooltip_accessibility: "tooltip" "tooltip_view";
    toast_keyboard, toast_accessibility: "toast_host" "toasts";
    palette_keyboard, palette_accessibility: "command_palette" "palette_item";
    around_keyboard, around_accessibility:
        "tool_bar" "empty_state" "busy_indicator" "drop_zone" "card" "group_box";
    navigation_keyboard, navigation_accessibility: "navigation_view" "nav_item" "nav_section";
    tabs_keyboard, tabs_accessibility: "tab_control" "tab_item" "keyed_tabs"
        "tab_link";
    fields_keyboard, fields_accessibility:
        "numeric_up_down" "text_box" "password_box" "multi_line_text_box";
    code_keyboard, code_accessibility: "code_box";
    form_keyboard, form_accessibility:
        "form" "field" "form_field" "submit_button" "reset_button";
    select_keyboard, select_accessibility: "select";
    color_keyboard, color_accessibility: "color_picker";
    calendar_keyboard, calendar_accessibility: "calendar";
    dates_keyboard, dates_accessibility: "date_picker" "date_range_picker" "time_input";
    list_keyboard, list_accessibility: "list";
    virtual_keyboard, virtual_accessibility: "virtual_list" "virtual_grid";
    table_keyboard, table_accessibility: "table";
    tree_keyboard, tree_accessibility: "tree";
    scroll_keyboard, scroll_accessibility: "scroll_viewer";
    file_keyboard, file_accessibility: "file_dialog_view";
    info_bar_keyboard, info_bar_accessibility: "info_bar";
    metric_keyboard, metric_accessibility: "metric_card";
    details_keyboard, details_accessibility: "details" "detail" "detail_view";
    master_keyboard, master_accessibility: "master_detail";
    router_keyboard, router_accessibility: "router" "link";
    nav_routes_keyboard, nav_routes_accessibility: "nav_routes" "nav_route";
    load_keyboard, load_accessibility: "load";
    task_keyboard, task_accessibility: "task";
}

/// Exported functions that have no row, and why.
const NOT_DRIVEN: &[(&str, &str)] = &[
    ("select_of", "select with its parts filled in"),
    ("table_state", "state, not a view"),
    ("scroll_handle", "state, not a view"),
    ("search", "text matching functions, not a view"),
    ("remote", "a data source"),
    ("link_routes", "what App::routes calls, not a view"),
    ("status_dot", "shows only"),
    ("nav_factory_item", "nav_item built late"),
    ("tab_factory_item", "tab_item built late"),
    ("tool_bar_host", "tool_bar placed above a page"),
    ("hsplitter_lengths", "hsplitter measured in DIPs"),
    ("vsplitter_lengths", "vsplitter measured in DIPs"),
    ("canvas", "places views"),
    ("custom_paint", "the application's own drawing"),
    ("window_drag_area", "moving the window is the system's job"),
    (
        "dev_tools_overlay",
        "a developer's tool, not part of an application",
    ),
    ("badge", "shows only"),
    ("count_pill", "shows only"),
    ("label", "shows only"),
    ("access_text", "shows only"),
    ("glyph", "shows only"),
    ("prompt_icon", "shows only"),
    ("icon", "shows only"),
    ("image_view", "shows only"),
    ("shape_rect", "shows only"),
    ("shape_line", "shows only"),
    ("shape_ellipse", "shows only"),
    ("path_shape", "shows only"),
    ("progress_bar", "shows only"),
    ("progress_ring", "shows only"),
    ("skeleton", "shows only"),
    ("skeleton_text", "shows only"),
    ("hseparator", "shows only"),
    ("vseparator", "shows only"),
    ("border", "layout"),
    ("hstack", "layout"),
    ("vstack", "layout"),
    ("layers", "layout"),
    ("spacer", "layout"),
    ("wrap_panel", "layout"),
    ("uniform_grid", "layout"),
    ("grid", "layout"),
    ("dock_panel", "layout"),
    ("viewbox", "layout"),
    (
        "zoomable",
        "a closer look at a picture; nothing in it is out of reach",
    ),
    ("shadow_decorator", "layout"),
    ("adorner_layer", "layout"),
    ("responsive", "layout"),
    ("breakpoints", "layout"),
    ("show", "composition"),
    ("either", "composition"),
    ("switch", "composition"),
    ("when", "composition"),
    ("dyn_view", "composition"),
    ("for_each", "composition"),
    ("for_each_keyed", "composition"),
    ("items_control", "composition"),
    ("transition_content", "composition"),
    ("drop_edge", "a helper for drag and drop"),
    ("paint_drop_mark", "a helper for drag and drop"),
    ("decode_bmp", "a helper"),
    ("orient_image", "a helper"),
    ("token_color", "a helper"),
    ("syntax", "the module of the languages"),
    ("text_handle", "drives a text box, which has its own row"),
    ("use_text_tools", "a switch for hosts"),
];

/// Every lower case name that the widgets crate exports from its root, and that
/// the facade takes from a module of it.
fn exported() -> Vec<String> {
    let read = |path: &str| {
        let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path).unwrap()
    };
    let widgets = read("../sagui-widgets/src/lib.rs");
    let facade = read("src/lib.rs");
    let ours = widgets
        .split(';')
        .filter_map(|s| s.split_once("\npub use ").map(|(_, body)| body));
    let theirs = facade.split(';').filter_map(|s| {
        s.split_once("pub use sagui_widgets::")
            .map(|(_, body)| body)
    });
    let mut found = Vec::new();
    for body in ours.chain(theirs) {
        let inner = match (body.find('{'), body.rfind('}')) {
            (Some(a), Some(b)) => &body[a + 1..b],
            _ => body,
        };
        for name in inner.split(',') {
            let name = name.trim();
            // `layers as stack` is still layers.
            let name = name.split(" as ").next().unwrap_or("");
            // A group inside a group leaves a brace on its first and last name.
            let name = name.rsplit("::").next().unwrap_or("");
            let name = name.trim_matches(['{', '}']).trim();
            if name.starts_with(|c: char| c.is_ascii_lowercase()) {
                found.push(name.to_owned());
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// What `NOT_DRIVEN` excuses as "shows only", each with the text it must say.
fn shown() -> Vec<(&'static str, Option<&'static str>, TestApp)> {
    macro_rules! shown {
        ($($name:literal $said:expr => $view:expr,)+) => {
            vec![$(($name, $said, mount(move || $view))),+]
        };
    }
    let pixel = || ImageData::from_rgba(1, 1, vec![0; 4]);
    let path = || {
        PathGeometry::new()
            .move_to(Point::ZERO)
            .line_to(Point::new(20., 20.))
    };
    shown![
        "badge" Some("Draft") => badge("Draft"),
        "status_dot" Some("Online") => status_dot("Online"),
        "count_pill" Some("7") => count_pill(7usize),
        "label" Some("Name") => label("Name"),
        "access_text" Some("File") => access_text("_File"),
        "glyph" None => glyph(GlyphKind::ChevronDown),
        "prompt_icon" None => prompt_icon(PromptIconKind::Warning),
        "icon" None => icon(DASH),
        "image_view" None => image_view(pixel()),
        "shape_rect" None => shape_rect(20., 20.),
        "shape_line" None => shape_line(Point::ZERO, Point::new(20., 20.)),
        "shape_ellipse" None => shape_ellipse(20., 20.),
        "path_shape" None => path_shape(path()),
        "progress_bar" None => progress_bar(0.5),
        "progress_ring" None => progress_ring(),
        "skeleton" None => skeleton(),
        "skeleton_text" None => skeleton_text(2),
        "hseparator" None => hseparator(),
        "vseparator" None => vseparator().height(20.),
    ]
}

/// The excuse, proven: no Tab stop, nothing that assistive technology could do
/// with it, nothing that a click changes, and what it says is said.
#[test]
fn what_only_shows_takes_nothing_and_says_what_it_shows() {
    let shown = shown();
    let mut excused: Vec<_> = NOT_DRIVEN
        .iter()
        .filter(|(_, why)| *why == "shows only")
        .map(|(name, _)| *name)
        .collect();
    let mut proven: Vec<_> = shown.iter().map(|(name, ..)| *name).collect();
    excused.sort_unstable();
    proven.sort_unstable();
    assert_eq!(excused, proven);
    for (name, said, mut ui) in shown {
        let all = nodes(&ui);
        for (_, node) in &all {
            if matches!(node.label(), Some("Before" | "After")) {
                continue;
            }
            for action in [
                Action::Click,
                Action::Expand,
                Action::SetValue,
                Action::Increment,
                Action::CustomAction,
            ] {
                assert!(!node.supports_action(action), "{name} offers {action:?}");
            }
        }
        if let Some(said) = said {
            assert!(
                all.iter()
                    .any(|(_, n)| n.label().or(n.value()) == Some(said)),
                "{name} does not say {said:?}"
            );
        }
        key(&mut ui, Key::Tab);
        expect_focus(&ui, Role::Button, "Before");
        let before = ui.bounds_of(ui.focused().unwrap());
        key(&mut ui, Key::Tab);
        expect_focus(&ui, Role::Button, "After");
        let after = ui.bounds_of(ui.focused().unwrap());
        let between = Point::new(10., (before.y1 + after.y0) / 2.);
        ui.click_at(between);
        ui.pump_frame();
        assert!(!ui.has_open_popups(), "{name} opened something");
    }
}

#[test]
fn every_exported_control_has_a_row() {
    let rows = controls();
    let covered: Vec<&str> = rows.iter().flat_map(|c| c.covers.iter().copied()).collect();
    let listed = |name: &str| NOT_DRIVEN.iter().any(|(n, _)| *n == name);
    let exported = exported();
    assert!(exported.len() > 100, "{exported:?}");
    let missing: Vec<_> = exported
        .iter()
        .filter(|n| !covered.contains(&n.as_str()) && !listed(n))
        .collect();
    assert!(
        missing.is_empty(),
        "no keyboard and accessibility row: {missing:?}"
    );
    let stale: Vec<_> = NOT_DRIVEN
        .iter()
        .map(|(n, _)| *n)
        .chain(covered)
        .filter(|n| !exported.iter().any(|e| e == n))
        .collect();
    assert!(stale.is_empty(), "not exported any more: {stale:?}");
    // The functions are run by the tests in each row's module.
    assert!(
        rows.iter()
            .all(|c| c.keyboard as usize != c.accessibility as usize)
    );
}
