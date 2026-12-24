use sagui::prelude::*;

pub fn view() -> impl View {
    let ready = signal(false);
    col![
        toggle_switch("Loaded", ready),
        card(either(
            ready,
            col![
                text("Tide table, Recife").heading(),
                text("High at 04:12 and 16:35. Low at 10:20 and 22:41. The next spring tide is on Tuesday.").wrap(),
            ]
            .gap(10),
            col![skeleton().size(170.0, 18.0), skeleton_text(2)].gap(12),
        ))
        .max_size(412.0, 400.0),
    ]
    .gap(16)
    .padding(24)
}
