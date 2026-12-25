use sagui::prelude::*;

const NEWS: [&str; 6] = [
    "The ferry runs again from Monday",
    "Two whales seen off the north beach",
    "The bakery on the square has reopened",
    "Rain expected until Thursday",
    "The library opens on Sundays",
    "A new path to the lighthouse",
];

pub fn view() -> impl View {
    let shown = signal(3usize);
    let news =
        move || NEWS.iter().rev().take(shown.get()).rev().copied().collect::<Vec<_>>();
    let more = move || shown.update(|n| *n = (*n + 1).min(NEWS.len()));
    pull_to_refresh(
        false,
        more,
        scroll(
            col![
                text("Pull down, or press F5 in the list.").muted(),
                button("Start again").quiet().on_click(move || shown.set(3)),
                for_each(news, |_, title| card(text(*title).wrap())).spacing(8.0),
            ]
            .gap(12)
            .padding(16)
            .stretch(),
        ),
    )
}
