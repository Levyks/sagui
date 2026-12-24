use sagui::core::style::Density;
use sagui::prelude::*;

sagui::android_main!(run);

pub fn run() {
    // Room for fingers on a phone, the usual sizes on a desktop.
    let density = if cfg!(target_os = "android") {
        Density::Touch
    } else {
        Density::Comfortable
    };
    App::new()
        .title("My app")
        .size(420.0, 760.0)
        .theme(Theme::sagui().density(density))
        .run(view);
}

fn view() -> impl View {
    let name = signal(String::new());
    let notes = signal(String::new());
    let count = signal(0);
    let news = signal(true);
    let asking = signal(false);
    scroll(
        col![
            text("My app").title(),
            text(move || match name.get().trim() {
                "" => "Hello! 👋 What is your name?".to_owned(),
                name => format!("Hello, {name}! 👋"),
            }),
            text_input(name).label("Name").placeholder("Ada"),
            multi_line_text_box(notes)
                .label("Notes")
                .height(120.0)
                .fill_width(),
            checkbox("Send me news", news),
            row![
                button("Count")
                    .primary()
                    .on_click(move || count.update(|n| *n += 1)),
                button("Start over").on_click(move || asking.set(true)),
                text(move || format!("{} times", count.get())).v_align(Alignment::Center),
            ]
            .gap(12),
            dialog(asking, move || {
                col![
                    text("Start over?").heading(),
                    text("The count goes back to zero."),
                    dialog_buttons((
                        button("Cancel").on_click(move || asking.set(false)),
                        button("Start over").primary().on_click(move || {
                            count.set(0);
                            asking.set(false);
                        }),
                    )),
                ]
                .gap(16)
            }),
            expander(
                "More",
                signal(false),
                text("Swipe, type and rotate the phone.")
            ),
        ]
        .gap(16)
        .padding(20),
    )
}
