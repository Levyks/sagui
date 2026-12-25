use sagui::prelude::*;

pub fn view() -> impl View {
    let read = signal(false);
    col![
        markup_text_block(vec![
            Run::new("The boat leaves "),
            Run::new("at six").bold(),
            Run::new(", wind or no wind. Read "),
            Run::new("the captain's rules").link(move |_| read.set(true)),
            Run::new(" first, and bring "),
            Run::new("something warm").italic(),
            Run::new(". 🌊🧣"),
        ]),
        show(read, text("Rule one: the captain is right.").muted()),
    ]
    .gap(12)
    .padding(24)
}
