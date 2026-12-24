//! An order management app: a remote table with server side sort, search and
//! filters, details, forms and dialogs, and a layout that is remembered.
//!
//! `cargo run -p sagui --features icons --example orders`. Ctrl+K lists the commands.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod commands;
mod data;
mod details;
mod editor;
mod layout;
mod orders;
mod pages;
mod state;
#[cfg(all(test, feature = "headless"))]
mod tests;

use data::{Db, Server};
use layout::Store;
use sagui::icons;
use sagui::prelude::*;
use sagui::widgets::{NavigationView, toast_host};
use state::State;
use std::time::Duration;

fn main() {
    let store = Store::open(std::env::temp_dir().join("sagui-orders.txt"));
    let server = Server::new(Db::seeded(SimpleDate::today()), Duration::from_millis(600));
    // The theme follows the Settings page, so it is a memo made with the
    // other signals, outside the view.
    let mut scope = ReactiveScope::new();
    let prefs = scope.run(|| store.prefs());
    let theme = scope.run(|| Memo::new(move || prefs.theme()));
    App::new()
        .title("Orders")
        .size(1180, 760)
        .min_size(400.0, 480.0)
        .theme(theme)
        .run(move || app(server, &store, prefs));
}

/// The whole window. Tests mount this too.
fn app(server: Server, store: &Store, prefs: layout::Prefs) -> impl View + use<> {
    let state = State::new(server, prefs);
    store.restore(state.table);
    store.keep(prefs, state.table);
    // The pane does not collapse by itself yet (`PaneDisplayMode::Auto` does
    // nothing), so a narrow window gets a collapsed one.
    let pages = breakpoints(move || shell(state).collapsed(true)).at(700.0, move || shell(state));
    toast_host(
        state.notes,
        stack![pages, editor::dialogs(state), commands::palette(state)],
    )
}

fn shell(state: State) -> NavigationView {
    navigation_view(
        state.page,
        vec![
            nav_item("Orders", orders::page(state)).icon(icons::INBOX),
            nav_item("Customers", pages::customers(state)).icon(icons::USERS),
            nav_item("Settings", pages::settings(state)).icon(icons::SETTINGS),
        ],
    )
    .pane_width(200.0)
}
