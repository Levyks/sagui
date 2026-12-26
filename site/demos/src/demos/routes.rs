use sagui::{icons, prelude::*};

#[derive(Clone, PartialEq)]
enum Route {
    Home,
    Books,
    Book(&'static str),
    Settings,
}

pub fn view() -> impl View {
    let router = router(Route::Home);
    let items = vec![
        nav_route(Route::Home, "Home").icon(icons::HOUSE),
        // Stays marked on the page of one book.
        nav_route(Route::Books, "Books")
            .icon(icons::BOOK)
            .covers(|route| matches!(route, Route::Book(_))),
    ];
    let page = move |title: &'static str, body: AnyView| {
        col![
            row![
                icon_button(icons::ARROW_LEFT, "Back")
                    .enabled(move || router.can_go_back())
                    .on_click(move || {
                        router.back();
                    }),
                icon_button(icons::ARROW_RIGHT, "Forward")
                    .enabled(move || router.can_go_forward())
                    .on_click(move || {
                        router.forward();
                    }),
            ]
            .gap(8),
            text(title).heading(),
            body,
        ]
        .gap(14)
        .padding(24)
    };
    nav_routes(router, items, move |route| match route {
        Route::Home => page("Home", text("Two books are due this week.").wrap().boxed()),
        Route::Books => page(
            "Books",
            col![
                link("Moby Dick", router, Route::Book("Moby Dick")),
                link("Middlemarch", router, Route::Book("Middlemarch")),
            ]
            .gap(8)
            .boxed(),
        ),
        Route::Book(name) => page(name, text("On loan until Friday.").wrap().boxed()),
        Route::Settings => page("Settings", text("Nothing to set.").wrap().boxed()),
    })
    .footer_items(vec![nav_route(Route::Settings, "Settings").icon(icons::SETTINGS)])
}
