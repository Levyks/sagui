use sagui::prelude::*;

fn main() {
    App::new()
        .title("sagui — Reactivity")
        .size(620.0, 520.0)
        .run(|| {
            let count = RwSignal::new(0);
            let language = RwSignal::new("en");
            let name = ValidatedSignal::new(String::new(), |value: &String| {
                if value.len() >= 3 {
                    Ok(())
                } else {
                    Err("Use at least three characters".to_owned())
                }
            });
            let rows = RwSignal::new(vec![
                (1_u32, "Alpha".to_owned()),
                (2_u32, "Beta".to_owned()),
            ]);
            let accent = RwSignal::new(Color::rgb(37, 99, 235));

            // Document-style content is explicitly scrollable — the MewUI Gallery
            // pattern: a growing column must not silently fall out of the window,
            // and scrolling stays an explicit opt-in rather than framework magic.
            scroll_viewer(
                vstack((
                    label(move || format!("Derived count: {}", count.get() * 2)).font_size(20.0),
                    label(move || match language.get() {
                        "pt" => "Olá, mundo!".to_owned(),
                        _ => "Hello, world!".to_owned(),
                    }),
                    hstack((
                        button("+").on_click(move |_| count.update(|value| *value += 1)),
                        button("português").on_click(move |_| language.set("pt")),
                        button("english").on_click(move |_| language.set("en")),
                    ))
                    .spacing(8.0),
                    text_box(name.signal())
                        .placeholder("Type a validated name")
                        .validation_error(name.error_signal())
                        .width(320.0),
                    label(move || {
                        name.error_signal()
                            .get()
                            .map_or("The current value is valid".to_owned(), |error| {
                                error.message
                            })
                    }),
                    button("Append keyed row").on_click(move |_| {
                        rows.update(|rows| {
                            let next = rows.len() as u32 + 1;
                            rows.push((next, format!("Row {next}")));
                        });
                    }),
                    for_each_keyed(
                        rows,
                        |row: &(u32, String)| row.0,
                        |_index, row| label(move || row.get().1.clone()),
                    ),
                    custom_paint(240.0, 60.0, move |cx, bounds| {
                        cx.fill_rect(bounds, accent.get());
                        cx.draw_text(
                            "Reactive custom paint".to_owned(),
                            bounds.origin(),
                            13.0,
                            Color::WHITE,
                        );
                    }),
                    button("Change paint color").on_click(move |_| {
                        accent.update(|color| {
                            *color = if color.r == 37 {
                                Color::rgb(190, 24, 93)
                            } else {
                                Color::rgb(37, 99, 235)
                            };
                        });
                    }),
                ))
                .spacing(12.0)
                .padding(20.0),
            )
        });
}
