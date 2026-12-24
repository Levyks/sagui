use sagui::prelude::*;
mod data;
use data::{Contact, contacts};

pub fn view() -> impl View {
    let rows = signal(contacts());
    let query = signal(String::new());
    let selected = signal(None::<u32>);
    let hit = move |c: &Contact| { let q = query.get().trim().to_lowercase(); c.name.to_lowercase().contains(&q) || c.city.to_lowercase().contains(&q) };
    let count = move || { let n = rows.with(|r| r.iter().filter(|c| hit(c)).count()); format!("{n} contact{}", if n == 1 { "" } else { "s" }) };
    col![
        text("Contacts").title(),
        row![text_input(query).label("Search").flex(1), text(count).muted()].gap(12).fill_width(),
        table(rows, |c| c.id).columns([
            Column::text("Name", |c: &Contact| c.name).flex(2),
            Column::text("City", |c: &Contact| c.city).flex(1),
            Column::number("Age", |c: &Contact| c.age).width(90),
        ]).filter(hit).selected(selected).empty(|| text("No contacts match")).flex(1),
        text(move || selected.get().and_then(|id| rows.with(|r| r.iter().find(|c| c.id == id).map(|c| format!("Selected: {}, {}", c.name, c.city)))).unwrap_or("Nobody selected".into())),
    ].gap(12).padding(20)
}
