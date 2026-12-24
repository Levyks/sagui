//! The command palette, Ctrl+K: every command of the window in one search box.

use crate::state::State;
use sagui::icons;
use sagui::prelude::*;

pub fn palette(state: State) -> impl View {
    let go = move |label: &'static str, page| action(label).run(move || state.page.set(page));
    let appearance = move |label: &'static str, value| {
        action(label).run(move || state.prefs.appearance.set(value))
    };
    command_palette()
        .group(
            "Orders",
            [
                action("New order")
                    .icon(icons::PLUS)
                    .run(move || state.new_order()),
                action("Reload orders")
                    .icon(icons::REFRESH_CW)
                    .run(move || state.revision.update(|n| *n += 1)),
                action("Clear filters")
                    .enabled(move || state.filtered())
                    .run(move || state.clear_filters()),
            ],
        )
        .group(
            "Go to",
            [
                go("Orders", 0).icon(icons::INBOX),
                go("Customers", 1).icon(icons::USERS),
                go("Settings", 2).icon(icons::SETTINGS),
            ],
        )
        .group(
            "Appearance",
            [
                appearance("System theme", ThemeMode::System).icon(icons::MONITOR),
                appearance("Light theme", ThemeMode::Light).icon(icons::SUN),
                appearance("Dark theme", ThemeMode::Dark).icon(icons::MOON),
            ],
        )
        .shortcut(KeyChord::ctrl(Key::Char('k')))
}
