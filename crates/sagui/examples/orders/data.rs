//! The model and a fake server: an in-memory database behind a slow, sometimes
//! failing link. A real app replaces this module with its HTTP or database client.

use sagui::prelude::*;
use sagui::widgets::Sort;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub enum Status {
    #[default]
    Pending,
    Paid,
    Shipped,
    Cancelled,
}

impl Status {
    pub const ALL: [Status; 4] = [Self::Pending, Self::Paid, Self::Shipped, Self::Cancelled];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Paid => "Paid",
            Self::Shipped => "Shipped",
            Self::Cancelled => "Cancelled",
        }
    }
}

/// Lets `select_of` list the statuses.
impl Choice for Status {
    type Key = Status;

    fn key(&self) -> Status {
        *self
    }

    fn label(&self) -> std::borrow::Cow<'_, str> {
        self.name().into()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Customer {
    pub id: u32,
    pub name: String,
    pub city: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub id: u32,
    pub customer: u32,
    pub customer_name: String,
    pub date: SimpleDate,
    pub product: String,
    pub quantity: u32,
    pub price: f64,
    pub status: Status,
    pub notes: String,
}

impl Order {
    pub fn total(&self) -> f64 {
        f64::from(self.quantity) * self.price
    }
}

/// What the order list is narrowed by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub search: String,
    pub statuses: Vec<Status>,
    pub customer: Option<u32>,
    pub dates: Option<(SimpleDate, SimpleDate)>,
}

impl Filter {
    pub fn matches(&self, order: &Order) -> bool {
        let text = self.search.trim().to_lowercase();
        (text.is_empty()
            || order.customer_name.to_lowercase().contains(&text)
            || order.product.to_lowercase().contains(&text)
            || order.id.to_string().contains(&text))
            && (self.statuses.is_empty() || self.statuses.contains(&order.status))
            && self.customer.is_none_or(|c| c == order.customer)
            && self
                .dates
                .is_none_or(|(from, to)| order.date >= from && order.date <= to)
    }
}

pub const PRODUCTS: [&str; 8] = [
    "Standing desk",
    "Office chair",
    "Monitor arm",
    "Desk lamp",
    "Mechanical keyboard",
    "Laptop stand",
    "Acoustic panel",
    "Cable tray",
];

pub struct Db {
    pub orders: Vec<Order>,
    pub customers: Vec<Customer>,
    next_id: u32,
}

impl Db {
    pub fn seeded(today: SimpleDate) -> Self {
        let customers: Vec<Customer> = [
            ("Acme Studio", "Recife"),
            ("Blue Harbour", "Porto"),
            ("Cedar & Co", "Curitiba"),
            ("Delta Labs", "Lisbon"),
            ("Evergreen Clinic", "Olinda"),
            ("Fable Books", "Natal"),
            ("Granite Legal", "Coimbra"),
            ("Harbor Foods", "Santos"),
        ]
        .iter()
        .zip(1..)
        .map(|(&(name, city), id)| Customer {
            id,
            name: name.into(),
            city: city.into(),
        })
        .collect();
        let orders = (0..137u32)
            .map(|i| {
                let customer = &customers[(i as usize * 5 + i as usize / 7) % customers.len()];
                Order {
                    id: 1000 + i,
                    customer: customer.id,
                    customer_name: customer.name.clone(),
                    date: today.add_days(-i64::from((136 - i) * 2 / 3)),
                    product: PRODUCTS[(i as usize * 3 + 1) % PRODUCTS.len()].into(),
                    quantity: 1 + (i * 7) % 9,
                    price: f64::from(19 + (i * 53) % 480) + 0.9,
                    status: Status::ALL[(i as usize * 7 + i as usize / 5) % Status::ALL.len()],
                    notes: if i % 6 == 0 {
                        "Deliver to the reception desk.".into()
                    } else {
                        String::new()
                    },
                }
            })
            .collect();
        Self {
            orders,
            customers,
            next_id: 1137,
        }
    }

    /// One page of the orders that match, and how many match in all.
    pub fn find(
        &self,
        filter: &Filter,
        sort: &[Sort],
        offset: usize,
        limit: usize,
    ) -> (Vec<Order>, usize) {
        let mut found: Vec<&Order> = self.orders.iter().filter(|o| filter.matches(o)).collect();
        found.sort_by(|a, b| {
            sort.iter()
                .map(|s| {
                    let order = match s.column.as_str() {
                        "number" => a.id.cmp(&b.id),
                        "date" => a.date.cmp(&b.date),
                        "customer" => a.customer_name.cmp(&b.customer_name),
                        "product" => a.product.cmp(&b.product),
                        "status" => a.status.name().cmp(b.status.name()),
                        "total" => a.total().total_cmp(&b.total()),
                        _ => std::cmp::Ordering::Equal,
                    };
                    if s.descending { order.reverse() } else { order }
                })
                .find(|o| o.is_ne())
                // Newest first when nothing else decides.
                .unwrap_or_else(|| b.id.cmp(&a.id))
        });
        let total = found.len();
        let page = found
            .into_iter()
            .skip(offset)
            .take(limit)
            .cloned()
            .collect();
        (page, total)
    }

    /// Creates (`id == 0`) or replaces an order and returns its number.
    pub fn save(&mut self, mut order: Order) -> Result<u32, String> {
        order.customer_name = self
            .customers
            .iter()
            .find(|c| c.id == order.customer)
            .map(|c| c.name.clone())
            .ok_or("That customer no longer exists")?;
        if order.id == 0 {
            order.id = self.next_id;
            self.next_id += 1;
            self.orders.push(order.clone());
        } else {
            let old = self
                .orders
                .iter_mut()
                .find(|o| o.id == order.id)
                .ok_or("That order no longer exists")?;
            *old = order.clone();
        }
        Ok(order.id)
    }

    pub fn delete(&mut self, gone: impl Fn(&Order) -> bool) -> usize {
        let before = self.orders.len();
        self.orders.retain(|o| !gone(o));
        before - self.orders.len()
    }
}

/// One request on its way to the database.
type Job = Box<dyn FnOnce(Result<&mut Db, String>) + Send>;

#[derive(Clone)]
pub struct Server {
    db: Arc<Mutex<Db>>,
    /// `Some` in tests: requests wait until the test answers them.
    held: Option<Arc<Mutex<Vec<Job>>>>,
    latency: Duration,
    /// Makes every fourth request fail, to show the error states.
    pub unreliable: Arc<AtomicBool>,
    requests: Arc<AtomicUsize>,
}

const DOWN: &str = "The server did not answer. Check your connection.";

impl Server {
    /// The name of a customer chosen before its row was loaded.
    pub fn customer_name(&self, id: u32) -> String {
        let db = self.db.lock().unwrap();
        db.customers
            .iter()
            .find(|c| c.id == id)
            .map_or_else(String::new, |c| c.name.clone())
    }

    pub fn customers(&self) -> Vec<Customer> {
        self.db.lock().unwrap().customers.clone()
    }

    pub fn new(db: Db, latency: Duration) -> Self {
        Self {
            db: Arc::new(Mutex::new(db)),
            held: None,
            latency,
            unreliable: Arc::default(),
            requests: Arc::default(),
        }
    }

    /// Runs `job` later against the database. It must send its result back to
    /// the UI thread itself, as a `Reply` or a `UiSender` does.
    pub fn send(&self, job: impl FnOnce(Result<&mut Db, String>) + Send + 'static) {
        let count = self.requests.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(held) = &self.held {
            held.lock().unwrap().push(Box::new(job));
            return;
        }
        let server = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(server.latency);
            if server.unreliable.load(Ordering::Relaxed) && count.is_multiple_of(4) {
                job(Err(DOWN.into()));
            } else {
                job(Ok(&mut server.db.lock().unwrap()));
            }
        });
    }
}

/// Test controls: answer by hand, in any order.
#[cfg(all(test, feature = "headless", feature = "pixels"))]
impl Server {
    pub fn held(db: Db) -> Self {
        Self {
            held: Some(Arc::default()),
            ..Self::new(db, Duration::ZERO)
        }
    }

    pub fn waiting(&self) -> usize {
        self.held.as_ref().unwrap().lock().unwrap().len()
    }

    pub fn answer(&self, index: usize) {
        let job = self.held.as_ref().unwrap().lock().unwrap().remove(index);
        job(Ok(&mut self.db.lock().unwrap()));
    }

    pub fn fail(&self, index: usize) {
        let job = self.held.as_ref().unwrap().lock().unwrap().remove(index);
        job(Err(DOWN.into()));
    }

    pub fn db(&self) -> std::sync::MutexGuard<'_, Db> {
        self.db.lock().unwrap()
    }
}
