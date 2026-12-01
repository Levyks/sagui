use sagui::prelude::*;

fn main() {
    App::new()
        .title("sagui — Counter")
        .size(420.0, 260.0)
        .run(|| {
            let count = RwSignal::new(0);

            vstack((
                label("Hello, sagui!").font_size(24.0),
                label(move || format!("Count: {}", count.get())).font_size(20.0),
                hstack((
                    button("Increment").on_click(move |_| count.update(|c| *c += 1)),
                    button("Decrement").on_click(move |_| count.update(|c| *c -= 1)),
                    button("Reset").on_click(move |_| count.set(0)),
                ))
                .spacing(10.0),
                button("Exit").on_click(|cx| cx.close_window()),
            ))
            .spacing(16.0)
            .padding(24.0)
        });
}
