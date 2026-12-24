//! The orders page: filters, the remote table, the selection bar, and the
//! details beside the table or, in a narrow window, in a dialog.

use crate::data::{Order, Status};
use crate::details;
use crate::state::{Detail, Outcome, SEARCH_PAUSE, State};
use sagui::icons;
use sagui::prelude::*;
use sagui::widgets::{Query, Reply, remote, wrap_panel};
use std::cell::Cell;
use std::rc::Rc;

/// From this width the details sit beside the table.
const WIDE: f64 = 900.0;

pub fn money(value: f64) -> String {
    let cents = (value * 100.0).round() as u64;
    let mut whole = (cents / 100).to_string();
    let mut at = whole.len().saturating_sub(3);
    while at > 0 {
        whole.insert(at, ',');
        at = at.saturating_sub(3);
    }
    format!("$ {whole}.{:02}", cents % 100)
}

pub fn status_badge(status: Status) -> impl View {
    let pill = badge(status.name());
    match status {
        Status::Pending => pill.warning(),
        Status::Paid => pill.accent(),
        Status::Shipped => pill.success(),
        Status::Cancelled => pill,
    }
}

pub fn page(state: State) -> impl View {
    responsive(move |size| {
        let wide = move || size.get().width >= WIDE;
        let open = move || state.detail.with(|d| *d != Detail::Closed);
        let in_dialog = Binding::new(
            move || open() && !wide(),
            move |shown| {
                if !shown {
                    state.detail.set(Detail::Closed);
                }
            },
        );
        row![
            col![
                header(state),
                filters(state),
                selection_bar(state),
                orders_table(state).flex(1),
                footer(state),
            ]
            .gap(12)
            .padding(Insets::uniform(4.0))
            .stretch()
            .flex(1),
            show(
                move || open() && wide(),
                row![
                    vseparator(),
                    col![details::panel(state, false)].stretch().width(300)
                ]
                .stretch(),
            ),
            dialog(in_dialog, move || details::panel(state, true))
                .title(move || match state.detail.with(Clone::clone) {
                    Detail::Open(order) => format!("Order #{}", order.id),
                    _ => "Order details".to_owned(),
                })
                .width(380.0),
        ]
        .stretch()
    })
}

fn header(state: State) -> impl View {
    row![
        text("Orders").title(),
        spacer(),
        button("New order")
            .primary()
            .icon(icons::PLUS)
            .on_click(move || state.new_order()),
    ]
    .align(Alignment::Center)
    .gap(8)
}

fn filters(state: State) -> impl View {
    let apply = debounce(SEARCH_PAUSE, move || {
        state
            .applied_search
            .set_if_changed(state.search.get_untracked());
    });
    let apply_now = apply.clone();
    let customers = remote(move |query: Query, reply| {
        let text = query.text.to_lowercase();
        state.server.get_untracked().send(move |db| match db {
            Ok(db) => {
                let found = db
                    .customers
                    .iter()
                    .filter(|c| c.name.to_lowercase().contains(&text))
                    .cloned()
                    .collect();
                reply.page(found, false);
            }
            Err(error) => reply.fail(error),
        });
    });
    wrap_panel((
        text_input(state.search)
            .placeholder("Search orders")
            .icon(icons::SEARCH)
            .clearable(true)
            .on_change(move |_| apply.call())
            .on_submit(move || apply_now.flush())
            .width(220)
            .accessible_label("Search"),
        select_of(signal(Status::ALL.to_vec()))
            .selected_many(state.statuses)
            .placeholder("Any status")
            .clearable()
            .width(220)
            .accessible_label("Status"),
        select(customers, |c| c.id)
            .label(|c| &c.name)
            .selected(state.customer)
            .placeholder("Any customer")
            .search()
            .clearable()
            .missing_label(move |id| state.server.get_untracked().customer_name(*id))
            .width(220)
            .accessible_label("Customer"),
        date_range_picker(state.dates)
            .placeholder("Any date")
            .clearable()
            .accessible_label("Order date"),
        show(
            move || state.filtered(),
            button("Clear filters")
                .quiet()
                .on_click(move || state.clear_filters()),
        ),
    ))
    .gap(8)
}

fn selection_bar(state: State) -> impl View {
    let count = move || state.selection.with(|s| state.selected_count(s));
    show(
        move || count() > 0,
        card(
            row![
                text(move || {
                    let all = state
                        .selection
                        .with(|s| matches!(s, TableSelection::AllMatching { .. }));
                    match (count(), all) {
                        (n, true) if n > 1 && Some(n) == state.total.get() => {
                            format!("All {n} matching orders selected")
                        }
                        (n, _) => format!("{n} selected"),
                    }
                })
                .flex(1),
                button("Clear selection")
                    .quiet()
                    .on_click(move || state.selection.set(TableSelection::default())),
                button("Delete selected")
                    .danger()
                    .icon(icons::TRASH_2)
                    .on_click(move || state.deleting.set(Some(state.selection.with(copy)))),
            ]
            .gap(8)
            .align(Alignment::Center),
        )
        .padding(Insets::uniform_xy(12.0, 6.0)),
    )
}

/// `TableSelection` is not `Clone`.
fn copy(selection: &TableSelection<u32>) -> TableSelection<u32> {
    match selection {
        TableSelection::Keys(keys) => TableSelection::Keys(keys.clone()),
        TableSelection::AllMatching { except } => TableSelection::AllMatching {
            except: except.clone(),
        },
    }
}

fn orders_table(state: State) -> Table<Order, u32> {
    let request = Rc::new(Cell::new(0u64));
    let source = remote(move |query: Query, reply: Reply<Order>| {
        // Reading these here makes a change load the first page again.
        let filter = state.filter();
        state.revision.get();
        request.set(request.get() + 1);
        let request = request.get();
        let sender = state.sender();
        state.server.get_untracked().send(move |db| match db {
            Ok(db) => {
                let (rows, total) = db.find(&filter, &query.sort, query.offset, query.limit);
                let _ = sender.send(Outcome::Counted(request, Some(total)));
                reply.page_of(rows, total);
            }
            Err(error) => {
                let _ = sender.send(Outcome::Counted(request, None));
                reply.fail(error);
            }
        });
    });

    table(source, |o| o.id)
        .columns(columns(state))
        .state(state.table)
        .selection(state.selection)
        .format_label(|o| format!("Order {}", o.id))
        .on_activate(move |id| state.open(id))
        .row_menu(move |o: &Order| {
            let (id, order) = (o.id, o.clone());
            let only = move || TableSelection::Keys([id].into());
            vec![
                MenuItem::action("Open", move |_| state.open(id)).icon(icons::EXTERNAL_LINK),
                MenuItem::action("Edit", move |_| state.edit(order.clone())).icon(icons::PENCIL),
                MenuItem::separator(),
                MenuItem::action("Delete", move |_| state.deleting.set(Some(only())))
                    .icon(icons::TRASH_2)
                    .danger(),
            ]
        })
        .configurable_columns()
        .empty(move || {
            empty_state("No orders match")
                .icon(icons::INBOX)
                .description("Try other words or remove a filter.")
                .action(button("Show all orders").on_click(move || state.clear_filters()))
        })
        .failed(|message, retry| {
            empty_state("Could not load orders")
                .icon(icons::WIFI_OFF)
                .description(message)
                .action(button("Try again").on_click(move || retry()))
        })
}

fn columns(state: State) -> Vec<Column<Order>> {
    vec![
        Column::check(),
        Column::view("Order", move |row: Row<Order>| {
            let id = move || row.with(|o| o.id);
            // In a row the link keeps its own width, at the start of the cell.
            row![
                button(move || format!("#{}", id()))
                    .link()
                    .padding(Insets::ZERO)
                    .on_click(move || state.open(id()))
            ]
        })
        .id("number")
        .sortable(true)
        .width(84),
        Column::date("Date", |o: &Order| o.date)
            .id("date")
            .width(104),
        Column::text("Customer", |o: &Order| &o.customer_name)
            .id("customer")
            .flex(3)
            .min_width(104),
        Column::text("Product", |o: &Order| &o.product)
            .id("product")
            .flex(3)
            .min_width(104),
        Column::view("Status", |row: Row<Order>| {
            // The colour of a badge is fixed, so a new status builds a new one.
            switch(Memo::new(move || row.with(|o| o.status)), |status| {
                status_badge(*status)
            })
        })
        .id("status")
        .sortable(true)
        .as_text(|o| o.status.name().into())
        .width(104),
        Column::number("Total", Order::total)
            .id("total")
            .format(money)
            .width(116),
    ]
}

fn footer(state: State) -> impl View {
    text(move || match state.total.get() {
        // The table says itself when it is loading or has failed.
        None => String::new(),
        Some(1) => "1 order".into(),
        Some(n) => format!("{n} orders"),
    })
    .caption()
    .muted()
}
