//! `router`: the history, the pages it keeps, Back and Forward, the focus, guards,
//! links, and what a host does with the routes of `App::routes`.
#![cfg(all(feature = "headless", feature = "a11y"))]

use sagui::core::accesskit::Role;
use sagui::core::command::{KeyChord, action};
use sagui::core::event::{Event, MouseButton};
use sagui::core::host::{RouteStep, routes};
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const NONE: Modifiers = Modifiers::empty();

#[derive(Clone, Debug, PartialEq)]
enum Route {
    Home,
    Server(String),
    Editor,
    Missing(String),
}

impl RoutePath for Route {
    fn to_path(&self) -> String {
        match self {
            Route::Home => "/".into(),
            Route::Server(name) => PathParts::new(["servers", name]).to_string(),
            Route::Editor => "/editor".into(),
            Route::Missing(path) => path.clone(),
        }
    }

    fn from_path(path: &str) -> Option<Self> {
        match PathParts::parse(path).segments()[..] {
            [] => Some(Route::Home),
            ["servers", name] => Some(Route::Server(name.into())),
            ["editor"] => Some(Route::Editor),
            _ => None,
        }
    }
}

fn server(name: &str) -> Route {
    Route::Server(name.into())
}

type Log = Rc<RefCell<Vec<String>>>;

/// A page with a title, a field whose draft is its own and two buttons.
fn page(router: Router<Route>, route: Route, built: &Log) -> impl View + use<> {
    let name = format!("{route:?}");
    built.borrow_mut().push(name.clone());
    let draft = signal(String::new());
    col![
        label(name.clone()),
        text_box(draft).accessible_label(format!("Draft {name}")),
        button(format!("Next of {name}")).on_click(move || router.go(server("next"))),
        link("To the editor", router, Route::Editor),
    ]
}

fn app(router: Router<Route>, built: &Log, keep: usize) -> TestApp {
    let built = built.clone();
    TestApp::builder().size(600, 600).mount(move || {
        col![
            button("Sidebar"),
            router
                .view(move |route| page(router, route, &built))
                .keep(keep),
        ]
    })
}

fn shows(ui: &TestApp, text: &str) -> bool {
    ui.semantics().iter().any(|n| n.name() == text)
}

fn focused(ui: &TestApp) -> String {
    let id = ui.focused();
    ui.semantics()
        .iter()
        .find(|n| Some(n.owner) == id && n.key.is_none())
        .map_or_else(String::new, |n| n.name().to_owned())
}

fn mouse(ui: &mut TestApp, button: MouseButton) {
    let pos = Point::new(500.0, 500.0);
    ui.dispatch(Event::PointerDown {
        pos,
        button,
        click_count: 1,
        modifiers: NONE,
    });
    ui.dispatch(Event::PointerUp {
        pos,
        button,
        modifiers: NONE,
    });
    ui.pump_frame();
}

#[test]
fn the_history_goes_back_and_forward() {
    let router = router(Route::Home);
    assert!(!router.can_go_back() && !router.can_go_forward());
    router.go(Route::Home);
    assert!(!router.can_go_back(), "the current route adds no entry");
    router.go(server("a"));
    router.go(server("b"));
    router.back();
    assert_eq!(router.current(), server("a"));
    assert!(router.can_go_back() && router.can_go_forward());
    router.forward();
    assert_eq!(router.current(), server("b"));
    router.back();
    router.go(Route::Editor);
    assert!(!router.can_go_forward(), "going drops what was ahead");
    router.replace(server("c"));
    router.back();
    assert_eq!(router.current(), server("a"));
    router.back();
    router.back();
    assert_eq!(router.current(), Route::Home);
}

#[test]
fn pages_keep_their_state_and_hidden_ones_are_out_of_reach() {
    let router = router(Route::Home);
    let built = Log::default();
    let mut ui = app(router, &built, 10);
    ui.input("Draft Home").fill("half written");
    router.go(server("a"));
    ui.pump_frame();
    assert!(!shows(&ui, "Home") && !shows(&ui, "Draft Home"));
    // Tab walks what is on screen only.
    let mut seen = Vec::new();
    for _ in 0..10 {
        ui.press_key(Key::Tab, NONE);
        seen.push(focused(&ui));
    }
    assert!(seen.iter().all(|name| !name.ends_with("Home")), "{seen:?}");
    router.back();
    ui.pump_frame();
    assert_eq!(
        ui.input("Draft Home").resolve().node.value(),
        Some("half written")
    );
    router.forward();
    ui.pump_frame();
    assert_eq!(
        *built.borrow(),
        ["Home", "Server(\"a\")"],
        "each was built once"
    );
    ui.assert_accessible();
}

#[test]
fn old_and_replaced_pages_are_built_again() {
    let router = router(Route::Home);
    let built = Log::default();
    let mut ui = app(router, &built, 2);
    for name in ["a", "b"] {
        router.go(server(name));
        ui.pump_frame();
    }
    router.back();
    ui.pump_frame();
    router.back();
    ui.pump_frame();
    assert_eq!(built.borrow().iter().filter(|p| *p == "Home").count(), 2);
    built.borrow_mut().clear();
    router.replace(server("r"));
    ui.pump_frame();
    router.replace(Route::Home);
    ui.pump_frame();
    assert_eq!(*built.borrow(), ["Server(\"r\")", "Home"]);
}

#[test]
fn a_hidden_page_takes_no_shortcut() {
    let router = router(Route::Home);
    let ran = Log::default();
    let log = ran.clone();
    let mut ui = TestApp::new(router.view(move |route| {
        let log = log.clone();
        let save = action("Save")
            .shortcut(KeyChord::new(Key::Char('s'), Modifiers::CTRL))
            .run(move || log.borrow_mut().push(format!("{route:?}")));
        button(save)
    }));
    router.go(server("a"));
    ui.pump_frame();
    ui.press_key(Key::Char('s'), Modifiers::CTRL);
    assert_eq!(*ran.borrow(), ["Server(\"a\")"]);
}

#[test]
fn alt_arrows_and_the_mouse_buttons_move_from_anywhere() {
    let router = router(Route::Home);
    let mut ui = app(router, &Log::default(), 10);
    router.go(server("a"));
    ui.pump_frame();
    // With the focus outside the router.
    ui.button("Sidebar").click();
    ui.press_key(Key::Left, Modifiers::ALT);
    assert_eq!(router.current(), Route::Home);
    ui.press_key(Key::Left, Modifiers::ALT);
    assert_eq!(router.current(), Route::Home);
    ui.press_key(Key::Right, Modifiers::ALT);
    assert_eq!(router.current(), server("a"));
    mouse(&mut ui, MouseButton::Back);
    assert_eq!(router.current(), Route::Home);
    mouse(&mut ui, MouseButton::Forward);
    assert_eq!(router.current(), server("a"));
    assert!(ui.go_back());
    assert_eq!(router.current(), Route::Home);
    assert!(
        !ui.go_back(),
        "on the first page Back leaves the application"
    );
}

#[test]
fn back_takes_the_innermost_first() {
    let router = router(Route::Home);
    let (open, pages) = (signal(false), Pages::new());
    let mut ui = TestApp::builder().size(600, 600).mount(move || {
        stack![
            router.view(move |_| page_stack(pages, label("Home"))),
            dialog(open, || label("Sure?")),
        ]
    });
    router.go(server("a"));
    ui.pump_frame();
    pages.push_bare(|| button("Inner"));
    open.set(true);
    ui.pump_frame();
    assert!(ui.go_back());
    assert!(!open.get() && pages.depth() == 1);
    assert!(ui.go_back());
    assert!(pages.depth() == 0 && router.current() == server("a"));
    assert!(ui.go_back());
    assert_eq!(router.current(), Route::Home);

    // The same by the keys, with the focus beside the page stack.
    router.go(server("a"));
    ui.pump_frame();
    pages.push_bare(|| label("Inner"));
    ui.pump_frame();
    ui.press_key(Key::Left, Modifiers::ALT);
    assert!(pages.depth() == 0 && router.current() == server("a"));
}

#[test]
fn the_focus_goes_to_the_page_and_back_to_what_was_used() {
    let router = router(Route::Home);
    let mut ui = app(router, &Log::default(), 10);
    ui.button("Next of Home").click();
    assert_eq!(focused(&ui), "Draft Server(\"next\")");
    // Not with Alt+Left, which moves by a word in a field on a Mac.
    assert!(ui.go_back());
    ui.pump_frame();
    assert_eq!(focused(&ui), "Next of Home");
    // Another part of the window keeps it.
    ui.button("Sidebar").click();
    router.forward();
    ui.pump_frame();
    assert_eq!(focused(&ui), "Sidebar");
}

#[test]
fn a_guard_holds_a_change_until_it_is_let_through() {
    let router = router(Route::Home);
    let dirty = signal(true);
    let held = signal(None::<Leaving<Route>>);
    let mut ui = TestApp::new(router.view(move |route| {
        if route == Route::Editor {
            router.guard(move |leaving| {
                if dirty.get() {
                    assert_eq!(leaving.from(), &Route::Editor);
                    held.set(Some(leaving));
                }
                !dirty.get()
            });
        }
        label(format!("{route:?}"))
    }));
    router.go(Route::Editor);
    ui.pump_frame();
    router.go(server("a"));
    assert_eq!(router.current(), Route::Editor);
    let first = held.get().unwrap();
    assert_eq!(first.to(), &server("a"));
    // Back is held too, and only the last question can be answered.
    assert!(ui.go_back());
    assert_eq!(router.current(), Route::Editor);
    first.proceed();
    assert_eq!(router.current(), Route::Editor);
    held.get().unwrap().proceed();
    assert_eq!(router.current(), Route::Home);
    // The guard is for its page: elsewhere nothing is asked.
    router.go(server("b"));
    assert_eq!(router.current(), server("b"));
    router.back();
    router.forward();
    assert_eq!(router.current(), server("b"));
}

#[test]
fn a_link_works_by_pointer_keyboard_and_screen_reader() {
    let router = router(Route::Home);
    let mut ui = app(router, &Log::default(), 10);
    ui.by_role(Role::Link).name("To the editor").click();
    assert_eq!(router.current(), Route::Editor);
    router.back();
    ui.pump_frame();
    // The focus is back on the link.
    ui.press_key(Key::Enter, NONE);
    assert_eq!(router.current(), Route::Editor);
    router.back();
    ui.pump_frame();
    // Ctrl has no new tab to open here.
    ui.press_key(Key::Enter, Modifiers::CTRL);
    assert_eq!(router.current(), Route::Editor);
}

#[test]
fn the_address_changes_while_the_page_stays() {
    let router = router(Route::Home);
    router.go(server("a"));
    let built = Log::default();
    let mut ui = app(router, &built, 10);
    ui.input("Draft Server(\"a\")").fill("half written");
    let asked = signal(0);
    router.guard(move |_| {
        asked.update(|n| *n += 1);
        false
    });
    router.set_current(server("b"));
    ui.pump_frame();
    assert_eq!(router.current(), server("b"));
    assert_eq!(built.borrow().len(), 1);
    assert_eq!(asked.get(), 0, "nothing is left");
    assert_eq!(
        ui.input("Draft Server(\"a\")").resolve().node.value(),
        Some("half written")
    );
    assert!(!router.can_go_forward());
}

#[test]
fn a_host_hears_of_an_address_that_changed() {
    let (router, told) = linked();
    router.go(server("a"));
    told.borrow_mut().clear();
    let key = |step: &RouteStep| match step {
        RouteStep::Replace(trail) => trail.last().unwrap().0,
        other => panic!("{other:?}"),
    };
    router.set_current(server("b"));
    router.set_current(server("b"));
    router.set_current(server("c"));
    let told = told.borrow();
    assert_eq!(told.len(), 2, "the same route tells nothing");
    assert_eq!(paths(&told[1]), ["/", "/servers/c"]);
    assert_eq!(key(&told[0]), key(&told[1]), "the page is the same");
}

/// A router linked as `App::routes` does, with what it tells a host.
fn linked() -> (Router<Route>, Rc<RefCell<Vec<RouteStep>>>) {
    let router = router(Route::Home);
    let _app = App::new().routes(router, |path| Route::Missing(path.into()));
    let told = Rc::new(RefCell::new(Vec::new()));
    let log = told.clone();
    routes()
        .unwrap()
        .listen(Box::new(move |step| log.borrow_mut().push(step)));
    (router, told)
}

fn paths(step: &RouteStep) -> Vec<&str> {
    match step {
        RouteStep::Push(trail) | RouteStep::Replace(trail) => {
            trail.iter().map(|(_, path)| path.as_str()).collect()
        }
        _ => panic!("{step:?}"),
    }
}

#[test]
fn a_host_hears_of_each_change_and_moves_the_router() {
    let (router, told) = linked();
    let host = routes().unwrap();
    host.start("/");
    router.go(server("a b"));
    router.go(Route::Editor);
    let steps = told.take();
    assert_eq!(paths(&steps[0]), ["/"]);
    assert_eq!(paths(&steps[2]), ["/", "/servers/a%20b", "/editor"]);
    let RouteStep::Push(trail) = steps[2].clone() else {
        panic!("{steps:?}");
    };
    // The browser's Back, twice at once, and Forward.
    host.moved(trail[..1].to_vec());
    assert_eq!(router.current(), Route::Home);
    host.moved(trail.clone());
    assert_eq!(router.current(), Route::Editor);
    assert!(told.take().is_empty(), "the host is there already");
    router.back();
    assert_eq!(told.take(), [RouteStep::Go { key: trail[1].0 }]);
}

#[test]
fn a_held_browser_back_is_undone_and_redone() {
    let (router, told) = linked();
    let host = routes().unwrap();
    router.go(Route::Editor);
    let RouteStep::Push(trail) = told.take().remove(0) else {
        panic!();
    };
    let held = Rc::new(RefCell::new(None));
    let slot = held.clone();
    router.guard(move |leaving| {
        slot.borrow_mut().replace(leaving);
        false
    });
    host.moved(trail[..1].to_vec());
    assert_eq!(router.current(), Route::Editor);
    assert_eq!(told.take(), [RouteStep::Go { key: trail[1].0 }]);
    held.take().unwrap().proceed();
    assert_eq!(router.current(), Route::Home);
    assert_eq!(told.take(), [RouteStep::Go { key: trail[0].0 }]);
}

#[test]
fn a_reload_and_paths_from_outside() {
    let (router, _told) = linked();
    let host = routes().unwrap();
    host.restore(vec![(1, "/".into()), (7, "/servers/x".into())]);
    assert_eq!(router.current(), server("x"));
    router.back();
    assert_eq!(router.current(), Route::Home);
    router.go(server("y"));
    // Forward to an entry the router no longer knows.
    host.moved(vec![(1, "/".into()), (7, "/servers/x".into())]);
    assert_eq!(router.current(), server("x"));

    host.open_url("meters://servers/nats%2001");
    assert_eq!(router.current(), server("nats 01"));
    host.open_url("https://example.com/nowhere");
    assert_eq!(router.current(), Route::Missing("/nowhere".into()));

    let args = |list: &[&str]| list.iter().map(Into::into).collect::<Vec<_>>();
    host.arguments(&args(&["--verbose", "/editor"]), false);
    assert_eq!(router.current(), Route::Editor);
    // What no route knows is a flag or a file, not a page.
    host.arguments(&args(&["/silent", "/tmp/a.txt", "//editor"]), false);
    host.arguments(&args(&["/S"]), true);
    assert_eq!(router.current(), Route::Editor);
    host.arguments(&args(&["/silent", "/servers/w"]), false);
    assert_eq!(router.current(), server("w"));
    router.back();
    router.back();
    host.arguments(&args(&["/servers/z"]), true);
    assert_eq!(router.current(), server("z"));
}

fn selected(ui: &TestApp) -> Vec<String> {
    ui.semantics()
        .iter()
        .filter(|n| n.node.is_selected() == Some(true))
        .map(|n| n.name().to_owned())
        .collect()
}

fn pane(router: Router<Route>) -> TestApp {
    TestApp::builder().size(1200, 600).mount(move || {
        let mut items = vec![nav_route(Route::Home, "Home")];
        items.extend(nav_section(
            "Data",
            [
                nav_route(server("all"), "Servers")
                    .badge("3")
                    .covers(|route| matches!(route, Route::Server(_))),
                // Covered by the one before, which wins.
                nav_route(server("b"), "Second"),
            ],
        ));
        nav_routes(router, items, |route| label(format!("Page {route:?}")))
            .footer_items(vec![nav_route(Route::Editor, "Editor")])
            .compact_width(60.0)
    })
}

#[test]
fn the_pane_follows_the_router_and_goes_to_routes() {
    let router = router(Route::Home);
    let mut ui = pane(router);
    assert_eq!(selected(&ui), ["Home"]);
    router.go(server("b"));
    ui.pump_frame();
    assert_eq!(selected(&ui), ["Servers"], "the first that covers it");
    assert!(shows(&ui, "Page Server(\"b\")"));
    // From a detail page the item goes to its own route.
    ui.by_role(Role::Link).name("Servers").click();
    assert_eq!(router.current(), server("all"));
    ui.by_role(Role::Link).name("Editor").click();
    assert_eq!(router.current(), Route::Editor);
    ui.pump_frame();
    assert_eq!(selected(&ui), ["Editor"]);
    router.go(Route::Missing("/x".into()));
    ui.pump_frame();
    assert!(selected(&ui).is_empty(), "no item covers it");
    assert!(ui.go_back());
    ui.pump_frame();
    assert_eq!(selected(&ui), ["Editor"]);
    // The pane stays, the pages are kept.
    ui.press_key(Key::Left, Modifiers::ALT);
    assert_eq!(router.current(), server("all"));
    ui.assert_accessible();
}

#[test]
fn back_closes_an_open_pane_before_the_router_goes_back() {
    let router = router(Route::Home);
    let mut ui = TestApp::builder().size(400, 600).mount(move || {
        nav_routes(router, vec![nav_route(Route::Home, "Home")], |route| {
            label(format!("Page {route:?}"))
        })
        .display_mode(PaneDisplayMode::LeftMinimal)
    });
    router.go(Route::Editor);
    ui.pump_frame();
    ui.by_role(Role::Button).click();
    assert!(shows(&ui, "Home"), "the pane is open");
    assert!(ui.go_back());
    assert_eq!(router.current(), Route::Editor);
    assert!(!shows(&ui, "Home"));
    assert!(ui.go_back());
    assert_eq!(router.current(), Route::Home);
}

#[test]
fn the_history_holds_the_last_hundred_pages() {
    let (router, told) = linked();
    for page in 0..150 {
        router.go(server(&page.to_string()));
    }
    let RouteStep::Push(trail) = told.take().pop().unwrap() else {
        panic!();
    };
    assert_eq!(trail.len(), 100);
    assert_eq!(trail[0].1, "/servers/50");
    let mut back = 0;
    while router.can_go_back() {
        router.back();
        back += 1;
    }
    assert_eq!(back, 99);
    assert_eq!(router.current(), server("50"));
    // A browser goes further back than the router: it reads the pages again.
    routes()
        .unwrap()
        .moved(vec![(1, "/".into()), (2, "/servers/first".into())]);
    assert_eq!(router.current(), server("first"));
    router.back();
    assert_eq!(router.current(), Route::Home);
}

#[test]
fn a_side_button_closes_a_page_over_the_router_alone() {
    let router = router(Route::Home);
    let pages = Pages::new();
    let mut ui = TestApp::new(page_stack(pages, router.view(|_| label("Routed"))));
    router.go(Route::Editor);
    pages.push_bare(|| label("Over"));
    ui.pump_frame();
    mouse(&mut ui, MouseButton::Back);
    assert_eq!(pages.depth(), 0);
    assert_eq!(router.current(), Route::Editor, "only the page");
    mouse(&mut ui, MouseButton::Back);
    assert_eq!(router.current(), Route::Home);
}

#[test]
fn back_reaches_a_page_stack_without_focus_or_pointer() {
    let pages = Pages::new();
    let mut ui = TestApp::new(vstack((label("Above"), page_stack(pages, label("Home")))));
    pages.push_bare(|| label("Over"));
    pages.push_bare(|| label("Further"));
    ui.pump_frame();
    ui.press_key(Key::Left, Modifiers::ALT);
    ui.pump_frame();
    assert_eq!(pages.depth(), 1);
    let pos = ui.by_text("Above").bounds().center();
    for button in [MouseButton::Back, MouseButton::Forward] {
        ui.dispatch(Event::PointerDown {
            pos,
            button,
            click_count: 1,
            modifiers: NONE,
        });
        ui.pump_frame();
    }
    assert_eq!(pages.depth(), 0);
}
