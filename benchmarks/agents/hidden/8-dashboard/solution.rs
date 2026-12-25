use sagui::prelude::*;

const CARDS: [(&str, [(&str, &str); 2]); 4] = [
    ("Revenue", [("$4,200", "+12%"), ("$17,900", "+8%")]),
    ("Orders", [("86", "+5%"), ("341", "+2%")]),
    ("Returns", [("4", "-20%"), ("19", "-6%")]),
    ("Visitors", [("1,930", "-3%"), ("8,210", "+11%")]),
];

pub fn view() -> impl View {
    let period = signal("Week");
    let at = move || usize::from(period.get() == "Month");
    let one = move |i: usize| {
        let (title, values) = CARDS[i];
        card(col![
            text(title).muted(),
            text(move || values[at()].0.to_owned()).title(),
            badge(move || values[at()].1.to_owned()).tone(move || if values[at()].1.starts_with('+') { BadgeTone::Success } else { BadgeTone::Danger }),
        ].gap(6)).padding(16).flex(1)
    };
    let cards = move || breakpoints(move || col![row![one(0), one(1)].gap(12).fill_width(), row![one(2), one(3)].gap(12).fill_width()].gap(12))
        .at(700.0, move || row![one(0), one(1), one(2), one(3)].gap(12).fill_width());
    col![
        row![text("Overview").title(), spacer(), segmented(["Week", "Month"], period).label(|p| *p).accessible_label("Period")].fill_width(),
        cards(),
        text("Recent activity").heading(),
        scroll(for_each_keyed(signal((1..=20u32).collect::<Vec<_>>()), |n| *n, |_, n| {
            let n = n.get_untracked();
            row![text(format!("Order #{}", 1000 + n)), spacer(), text(format!("${:.2}", n as f64 * 12.5))].padding(Insets::new(12.0, 6.0, 12.0, 6.0)).fill_width()
        })).flex(1),
    ].gap(12).padding(20)
}
