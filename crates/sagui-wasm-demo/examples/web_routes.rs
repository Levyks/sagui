//! A few routes beside a sidebar, to try the browser's address, Back, Forward and
//! reload, and the side buttons of a mouse. `scripts/routes-smoke.mjs` drives it,
//! and `web_routes.html` next to this file shows it to a person.

#![allow(linker_messages)]

use sagui::prelude::*;
use sagui::system::PickedFile;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    /// The page's own function, told every time the page shown changes.
    #[wasm_bindgen(js_name = saguiRoute)]
    fn report(state: &str);
}

// Outside the browser nothing starts the application.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Clone, PartialEq)]
enum Route {
    Home,
    Servers,
    Server(String),
    Editor,
    Missing(String),
}

impl RoutePath for Route {
    fn to_path(&self) -> String {
        match self {
            Route::Home => "/".into(),
            Route::Servers => "/servers".into(),
            Route::Server(name) => PathParts::new(["servers", name]).to_string(),
            Route::Editor => "/editor".into(),
            Route::Missing(path) => path.clone(),
        }
    }

    fn from_path(path: &str) -> Option<Self> {
        match PathParts::parse(path).segments()[..] {
            [] => Some(Route::Home),
            ["servers"] => Some(Route::Servers),
            ["servers", name] => Some(Route::Server(name.into())),
            ["editor"] => Some(Route::Editor),
            _ => None,
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn demo(router: Router<Route>) -> impl View {
    let pages = Pages::new();
    let unsaved = signal(false);
    router.guard(move |leaving| *leaving.from() != Route::Editor || !unsaved.get());

    // Keys for what a check cannot find on a canvas.
    let key = |name: &str, key: char, run: Box<dyn Fn()>| {
        button(
            action(name)
                .shortcut(KeyChord::new(Key::Char(key), Modifiers::empty()))
                .run(run),
        )
    };
    let keys = row![
        key("1 Home", '1', Box::new(move || router.go(Route::Home))),
        key(
            "2 Servers",
            '2',
            Box::new(move || router.go(Route::Servers))
        ),
        key("3 Editor", '3', Box::new(move || router.go(Route::Editor))),
        key(
            "u Unsaved",
            'u',
            Box::new(move || unsaved.update(|u| *u = !*u))
        ),
        key(
            "o Page over",
            'o',
            Box::new(move || pages.push("Over", || text("A page over the routes"))),
        ),
        key("p Panic", 'p', Box::new(|| panic!("asked to panic"))),
    ]
    .gap(8);

    let routes = nav_routes(
        router,
        vec![
            nav_route(Route::Home, "Home"),
            nav_route(Route::Servers, "Servers").covers(|route| matches!(route, Route::Server(_))),
            nav_route(Route::Editor, "Editor"),
        ],
        move |route| match route {
            Route::Home => text("Home").boxed(),
            Route::Servers => link("db-2", router, Route::Server("db-2".into())).boxed(),
            Route::Server(name) => text(format!("Server {name}")).boxed(),
            Route::Editor => text(move || {
                if unsaved.get() {
                    "Unsaved changes: Back is refused".to_owned()
                } else {
                    "Nothing to save".to_owned()
                }
            })
            .boxed(),
            Route::Missing(path) => text(format!("Nothing at {path}")).boxed(),
        },
    );

    col![
        // At the top left, where a check can click it.
        link("Open nats-01", router, Route::Server("nats-01".into()))
            .height(40.0)
            .width(200.0),
        page_stack(pages, routes).flex(1),
        keys,
        drop_zone(card(text("Drop text files here")).height(60.0))
            .accept_extensions(["txt"])
            .on_files(|files, _| {
                let read = |file: &PickedFile| {
                    let text = String::from_utf8(file.read().unwrap()).unwrap();
                    format!("{}={text}", file.name())
                };
                let state = files.iter().map(read).collect::<Vec<_>>().join(" ");
                #[cfg(target_arch = "wasm32")]
                report(&state);
                #[cfg(not(target_arch = "wasm32"))]
                drop(state);
            }),
        // An empty label whose text is rebuilt on every change, to tell the page.
        text(move || {
            let state = format!("{} over={}", router.current().to_path(), pages.depth());
            #[cfg(target_arch = "wasm32")]
            report(&state);
            #[cfg(not(target_arch = "wasm32"))]
            drop(state);
            String::new()
        }),
    ]
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start(width: f64, height: f64) {
    let router = router(Route::Home);
    App::new()
        .title("Routes")
        .size(width, height)
        .routes(router, |path| Route::Missing(path.into()))
        .run(move || demo(router));
}

/// A panic hook of the application, which sagui leaves in place.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn own_hook() {
    std::panic::set_hook(Box::new(|_| report("the hook of the application")));
}
