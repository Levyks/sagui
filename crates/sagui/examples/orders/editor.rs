//! The form that creates or edits an order, and the delete confirmation.

use crate::data::{Order, PRODUCTS, Status};
use crate::state::State;
use sagui::prelude::*;
use sagui::widgets::{Query, remote};

pub fn dialogs(state: State) -> impl View {
    let editing = Binding::new(
        move || state.editing.with(Option::is_some),
        move |open| {
            if !open {
                state.editing.set(None);
            }
        },
    );
    let deleting = Binding::new(
        move || state.deleting.with(Option::is_some),
        move |open| {
            if !open {
                state.deleting.set(None);
            }
        },
    );
    col![
        dialog(editing, move || order_form(state))
            .title(
                move || match state.editing.with(|o| o.as_ref().map(|o| o.id)) {
                    Some(0) | None => "New order".to_owned(),
                    Some(id) => format!("Edit order #{id}"),
                }
            )
            .width(440.0),
        dialog(deleting, move || confirm_delete(state)).title(move || {
            match deleted_count(state) {
                1 => "Delete order?".to_owned(),
                _ => "Delete orders?".to_owned(),
            }
        }),
    ]
}

fn order_form(state: State) -> impl View {
    let old = state
        .editing
        .get_untracked()
        .expect("the dialog is open for an order");
    let new = old.id == 0;
    let customer = signal((!new).then_some(old.customer));
    let date = signal(Some(if new { SimpleDate::today() } else { old.date }));
    let product = signal(old.product.clone());
    let quantity = signal(old.quantity);
    let price = signal((!new).then_some(old.price));
    let status = signal(Some(old.status));
    let notes = signal(old.notes.clone());
    let form_state = FormState::new();
    let submit = form_state.clone();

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
    })
    // Shows the customer of the order being edited as its value.
    .preload();
    let current_name = old.customer_name.clone();

    form![
        select(customers, |c| c.id)
            .label(|c| &c.name)
            .field_label("Customer")
            .placeholder("Search customers")
            .search()
            .missing_label(move |_| current_name.clone())
            .required()
            .selected(customer),
        text_input(product)
            .label("Product")
            .placeholder("What was ordered")
            .required()
            .suggestions(signal(PRODUCTS.to_vec())),
        row![
            // Closures, because `.range(1, 999)` does not compile for a u32 yet.
            number_input(quantity)
                .label("Quantity")
                .range(|| 1, || 999)
                .flex(1),
            number_input(price)
                .label("Unit price")
                .prefix("$")
                .decimals(2)
                .range(0.01, 100_000.0)
                .required()
                .flex(1),
        ]
        .gap(12),
        row![
            date_picker(date).label("Date").required().flex(1),
            select_of(signal(Status::ALL.to_vec()))
                .field_label("Status")
                .selected(status)
                .flex(1),
        ]
        .gap(12),
        field(
            "Notes",
            multi_line_text_box(notes).max_length(200).rows(2, 4),
        ),
        show(
            move || state.save_error.with(Option::is_some),
            text(move || state.save_error.get().unwrap_or_default())
                .danger()
                .wrap(),
        ),
        dialog_buttons((
            button("Cancel").on_click(move || state.editing.set(None)),
            button(if new { "Create order" } else { "Save changes" })
                .primary()
                .busy(state.saving)
                .on_click_with(move |cx| {
                    submit.submit(cx);
                }),
        )),
    ]
    .gap(12)
    .state(form_state)
    .on_submit(move || {
        // The form only submits when every rule passes.
        let (Some(customer), Some(date), Some(price)) = (customer.get(), date.get(), price.get())
        else {
            return;
        };
        if state.saving.get() {
            return;
        }
        state.save(Order {
            id: old.id,
            customer,
            customer_name: String::new(),
            date,
            product: product.get().trim().to_owned(),
            quantity: quantity.get(),
            price,
            status: status.get().unwrap_or_default(),
            notes: notes.get(),
        });
    })
}

fn confirm_delete(state: State) -> impl View {
    let message = match deleted_count(state) {
        1 => "1 order will be deleted. This cannot be undone.".to_owned(),
        n => format!("{n} orders will be deleted. This cannot be undone."),
    };
    col![
        text(message).wrap(),
        dialog_buttons((
            button("Cancel").on_click(move || state.deleting.set(None)),
            button("Delete").danger().on_click(move || {
                let mut what = None;
                state.deleting.update(|d| what = d.take());
                if let Some(what) = what {
                    state.delete(what);
                }
            }),
        )),
    ]
    .gap(16)
}

fn deleted_count(state: State) -> usize {
    state
        .deleting
        .with(|s| s.as_ref().map_or(0, |s| state.selected_count(s)))
}
