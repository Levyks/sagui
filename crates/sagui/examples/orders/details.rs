//! Everything about one order, shown beside the table or in a dialog.

use crate::data::Order;
use crate::orders::{money, status_badge};
use crate::state::{Detail, State};
use sagui::icons;
use sagui::prelude::*;

/// `in_dialog` leaves out the heading and the padding, which a dialog has of
/// its own.
pub fn panel(state: State, in_dialog: bool) -> impl View {
    let padding = Insets::uniform(if in_dialog { 0.0 } else { 16.0 });
    switch(state.detail, move |detail| match detail {
        Detail::Closed => col![].boxed(),
        Detail::Loading(_) => col![skeleton_text(6)].padding(padding).boxed(),
        Detail::Failed(id, error) => {
            let (id, error) = (*id, error.clone());
            empty_state("Could not load the order")
                .icon(icons::WIFI_OFF)
                .description(error)
                .action(button("Try again").on_click(move || state.open(id)))
                .boxed()
        }
        Detail::Open(order) => col![open_order(state, order, in_dialog)]
            .padding(padding)
            .stretch()
            .boxed(),
    })
}

fn open_order(state: State, order: &Order, in_dialog: bool) -> impl View + use<> {
    let edit = order.clone();
    let id = order.id;
    let date = order
        .date
        .format_localized(sagui::localization::packs::english().formats());
    let close = move || state.detail.set(Detail::Closed);
    col![
        show(
            !in_dialog,
            row![
                text(format!("Order #{id}")).heading(),
                spacer(),
                icon_button(icons::X, "Close details")
                    .quiet()
                    .on_click(close),
            ]
            .align(Alignment::Center),
        ),
        row![status_badge(order.status)],
        fact("Customer", order.customer_name.clone()),
        fact("Date", date),
        fact("Product", order.product.clone()),
        fact(
            "Quantity",
            format!("{} × {}", order.quantity, money(order.price))
        ),
        fact("Total", money(order.total())),
        fact(
            "Notes",
            if order.notes.is_empty() {
                "None".into()
            } else {
                order.notes.clone()
            },
        ),
        row![
            button("Edit")
                .icon(icons::PENCIL)
                .on_click(move || state.edit(edit.clone())),
            button("Delete")
                .danger()
                .icon(icons::TRASH_2)
                .on_click(move || {
                    state.deleting.set(Some(TableSelection::Keys([id].into())));
                }),
            spacer(),
            show(in_dialog, button("Close").quiet().on_click(close)),
        ]
        .gap(8),
    ]
    .gap(12)
    .stretch()
}

fn fact(name: &'static str, value: String) -> impl View {
    col![text(name).caption().muted(), text(value).wrap()]
        .gap(2)
        .stretch()
}
