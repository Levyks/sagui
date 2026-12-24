//! What the whole window shares. Every field is a `Copy` signal handle, so
//! closures take the struct by value.

use crate::data::{Filter, Order, Server, Status};
use crate::layout::Prefs;
use sagui::prelude::*;
use sagui::widgets::{Toasts, toasts};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// Answers to requests that are not table pages, delivered on the UI thread.
pub enum Outcome {
    /// How many orders match the request with this number.
    Counted(u64, Option<usize>),
    Saved(Result<(u32, bool), String>),
    Deleted(Result<usize, String>),
    Loaded(u32, Result<Box<Order>, String>),
}

/// The details of the order the user opened.
#[derive(Clone, PartialEq)]
pub enum Detail {
    Closed,
    Loading(u32),
    Failed(u32, String),
    Open(Box<Order>),
}

#[derive(Clone, Copy)]
pub struct State {
    pub server: RwSignal<Server>,
    pub prefs: Prefs,
    pub page: RwSignal<usize>,

    pub search: RwSignal<String>,
    /// `search` once typing has paused.
    pub applied_search: RwSignal<String>,
    pub statuses: RwSignal<Vec<Status>>,
    pub customer: RwSignal<Option<u32>>,
    pub dates: RwSignal<Option<(SimpleDate, SimpleDate)>>,
    /// Bumped to make the table ask the server again.
    pub revision: RwSignal<u32>,
    /// How many orders match the filters.
    pub total: RwSignal<Option<usize>>,
    pub selection: RwSignal<TableSelection<u32>>,
    pub table: TableState,

    pub detail: RwSignal<Detail>,
    /// The order in the form, with id 0 for a new one.
    pub editing: RwSignal<Option<Order>>,
    pub saving: RwSignal<bool>,
    /// Why the last save failed. Shown in the form, which stays open: a toast
    /// would be out of reach of a screen reader behind a dialog.
    pub save_error: RwSignal<Option<String>>,
    /// What the confirm dialog is about to delete.
    pub deleting: RwSignal<Option<TableSelection<u32>>>,
    pub notes: Toasts,
    outcomes: RwSignal<Option<UiSender<Outcome>>>,
}

impl State {
    /// Call while the root view is built: the signals and the channel belong
    /// to that mount.
    pub fn new(server: Server, prefs: Prefs) -> Self {
        let state = Self {
            server: signal(server),
            prefs,
            page: signal(0),
            search: signal(String::new()),
            applied_search: signal(String::new()),
            statuses: signal(Vec::new()),
            customer: signal(None),
            dates: signal(None),
            revision: signal(0),
            total: signal(None),
            selection: signal(TableSelection::default()),
            table: table_state(),
            detail: signal(Detail::Closed),
            editing: signal(None),
            saving: signal(false),
            save_error: signal(None),
            deleting: signal(None),
            notes: toasts(),
            outcomes: signal(None),
        };
        let dispatcher = ui_dispatcher().expect("every host has a dispatcher");
        let newest = Rc::new(Cell::new(0));
        let sender = dispatcher.channel(64, move |outcome| state.receive(outcome, &newest));
        state.outcomes.set(Some(sender));
        // A new filter means the old selection no longer says what it did.
        Effect::new(move || {
            state.filter();
            state.selection.set(TableSelection::default());
        });
        state
    }

    fn receive(self, outcome: Outcome, newest: &Cell<u64>) {
        match outcome {
            Outcome::Counted(request, total) => {
                // Late answers to older requests are ignored.
                if request >= newest.get() {
                    newest.set(request);
                    self.total.set(total);
                }
            }
            Outcome::Saved(Ok((id, created))) => {
                self.saving.set(false);
                self.editing.set(None);
                self.revision.update(|n| *n += 1);
                let verb = if created { "created" } else { "saved" };
                self.notes.success(format!("Order #{id} {verb}"));
                if self
                    .detail
                    .with(|d| matches!(d, Detail::Open(o) if o.id == id))
                {
                    self.open(id);
                }
            }
            // The form stays open, with what was typed, so it can be sent again.
            Outcome::Saved(Err(error)) => {
                self.saving.set(false);
                self.save_error.set(Some(error));
            }
            Outcome::Deleted(Ok(count)) => {
                self.selection.set(TableSelection::default());
                self.detail.set(Detail::Closed);
                self.revision.update(|n| *n += 1);
                let noun = if count == 1 { "order" } else { "orders" };
                self.notes.success(format!("{count} {noun} deleted"));
            }
            Outcome::Deleted(Err(error)) => {
                self.notes.danger(error);
            }
            Outcome::Loaded(id, result) => {
                // Only if the user is still waiting for this one.
                if self.detail.get_untracked() == Detail::Loading(id) {
                    self.detail.set(match result {
                        Ok(order) => Detail::Open(order),
                        Err(error) => Detail::Failed(id, error),
                    });
                }
            }
        }
    }

    pub fn filter(self) -> Filter {
        Filter {
            search: self.applied_search.get(),
            statuses: self.statuses.get(),
            customer: self.customer.get(),
            dates: self.dates.get(),
        }
    }

    pub fn filtered(self) -> bool {
        self.filter() != Filter::default() || !self.search.with(String::is_empty)
    }

    pub fn clear_filters(self) {
        batch(|| {
            self.search.set(String::new());
            self.applied_search.set_if_changed(String::new());
            self.statuses.set_if_changed(Vec::new());
            self.customer.set_if_changed(None);
            self.dates.set_if_changed(None);
        });
    }

    pub fn sender(self) -> UiSender<Outcome> {
        self.outcomes.get_untracked().expect("set in new")
    }

    pub fn open(self, id: u32) {
        self.detail.set(Detail::Loading(id));
        let sender = self.sender();
        self.server.get_untracked().send(move |db| {
            let order = db.and_then(|db| {
                db.orders
                    .iter()
                    .find(|o| o.id == id)
                    .map(|o| Box::new(o.clone()))
                    .ok_or_else(|| "That order no longer exists".into())
            });
            let _ = sender.send(Outcome::Loaded(id, order));
        });
    }

    pub fn edit(self, order: Order) {
        self.save_error.set(None);
        self.editing.set(Some(order));
    }

    pub fn new_order(self) {
        self.edit(Order {
            id: 0,
            customer: 0,
            customer_name: String::new(),
            date: SimpleDate::new(1, 1, 1),
            product: String::new(),
            quantity: 1,
            price: 0.0,
            status: Status::Pending,
            notes: String::new(),
        });
    }

    pub fn save(self, order: Order) {
        self.saving.set(true);
        self.save_error.set(None);
        let created = order.id == 0;
        let sender = self.sender();
        self.server.get_untracked().send(move |db| {
            let saved = db.and_then(|db| db.save(order).map(|id| (id, created)));
            let _ = sender.send(Outcome::Saved(saved));
        });
    }

    pub fn delete(self, what: TableSelection<u32>) {
        let filter = self.filter();
        let sender = self.sender();
        self.server.get_untracked().send(move |db| {
            let deleted = db.map(|db| {
                db.delete(|o| match &what {
                    TableSelection::Keys(keys) => keys.contains(&o.id),
                    TableSelection::AllMatching { except } => {
                        filter.matches(o) && !except.contains(&o.id)
                    }
                })
            });
            let _ = sender.send(Outcome::Deleted(deleted));
        });
    }

    /// How many orders the selection stands for.
    pub fn selected_count(self, what: &TableSelection<u32>) -> usize {
        match what {
            TableSelection::Keys(keys) => keys.len(),
            TableSelection::AllMatching { except } => {
                self.total.get().unwrap_or(0).saturating_sub(except.len())
            }
        }
    }
}

pub const SEARCH_PAUSE: Duration = Duration::from_millis(300);
