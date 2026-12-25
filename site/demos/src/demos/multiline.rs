use sagui::prelude::*;

pub fn view() -> impl View {
    let note =
        signal("Pick up the parts on Friday.\nAsk about the second order.".to_owned());
    col![
        text("Note for the workshop"),
        multi_line_text_box(note)
            .accessible_label("Note for the workshop")
            .placeholder("What should they know?")
            .rows(3, 7)
            .max_length(240)
            .show_count()
            .word_wrap(true),
    ]
    .gap(8)
    .padding(24)
    .stretch()
    .width(460.0)
}
