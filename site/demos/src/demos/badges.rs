use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let unread = signal(3usize);
    col![
        wrap_panel((
            badge("Draft"),
            badge("In review").accent(),
            badge("Paid").success().icon(icons::CHECK),
            badge("Due today").warning(),
            badge("Overdue").danger(),
        ))
        .gap(8),
        row![
            text("Inbox"),
            count_pill(unread),
            button("One more").on_click(move || unread.update(|n| *n += 1)),
        ]
        .gap(10)
        .align(Alignment::Center),
    ]
    .gap(18)
    .padding(24)
}
