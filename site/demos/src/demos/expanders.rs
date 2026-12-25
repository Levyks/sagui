use sagui::prelude::*;

pub fn view() -> impl View {
    let part = |title: &'static str, open: bool, body: &'static str| {
        expander(title, signal(open), text(body).wrap().muted())
    };
    col![
        part(
            "When will it arrive?",
            true,
            "Between two and five days after it leaves the workshop."
        ),
        part("Can I return it?", false, "Within thirty days, in the box it came in."),
        part(
            "Who repairs it?",
            false,
            "We do. Write to the workshop with the number on the base."
        ),
    ]
    .gap(8)
    .stretch()
    .padding(24)
}
