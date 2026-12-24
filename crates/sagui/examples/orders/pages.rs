//! Customers and Settings.

use crate::data::Customer;
use crate::layout::{Appearance, Spacing};
use crate::state::State;
use sagui::icons;
use sagui::prelude::*;
use std::sync::atomic::Ordering;

pub fn customers(state: State) -> impl View {
    let customers = signal(state.server.get_untracked().customers());
    let show_orders = move |id| {
        state.clear_filters();
        state.customer.set(Some(id));
        state.page.set(0);
    };
    col![
        text("Customers").title(),
        text("Double click or press Enter to see the orders of one.")
            .description()
            .wrap(),
        table(customers, |c| c.id)
            .columns([
                Column::text("Name", |c: &Customer| &c.name).flex(2),
                Column::text("City", |c: &Customer| &c.city),
            ])
            .on_activate(show_orders)
            .row_menu(move |c: &Customer| {
                let id = c.id;
                vec![
                    MenuItem::action("Show orders", move |_| show_orders(id))
                        .icon(icons::LIST_FILTER),
                ]
            })
            .flex(1),
    ]
    .gap(12)
    .padding(Insets::uniform(4.0))
    .stretch()
}

pub fn settings(state: State) -> impl View {
    let unreliable = signal(false);
    Effect::new(move || {
        let on = unreliable.get();
        state
            .server
            .get_untracked()
            .unreliable
            .store(on, Ordering::Relaxed);
    });
    scroll(
        col![
            text("Settings").title(),
            text("Appearance").field_label(),
            segmented(Appearance::ALL.map(|a| a.0), state.prefs.appearance)
                .label(|a| Appearance::ALL
                    .iter()
                    .find(|x| x.0 == *a)
                    .map_or("", |x| x.1))
                .accessible_label("Appearance"),
            text("System shows the light theme: the system setting cannot be read yet.")
                .caption()
                .muted()
                .wrap(),
            text("Density").field_label(),
            segmented(Spacing::ALL.map(|s| s.0), state.prefs.spacing)
                .label(|s| Spacing::ALL.iter().find(|x| x.0 == *s).map_or("", |x| x.1))
                .accessible_label("Density"),
            text("Demo").field_label(),
            toggle_switch("Simulate an unreliable server", unreliable),
        ]
        .gap(8)
        .padding(Insets::uniform(4.0)),
    )
}
