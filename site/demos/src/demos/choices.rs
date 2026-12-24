use sagui::prelude::*;

pub fn view() -> impl View {
    let mail = signal(true);
    let calls = signal(false);
    let when = signal("Every day");
    let quiet = signal(true);
    wrap_panel((
        col![
            text("Tell me by").muted(),
            checkbox("Email", mail),
            checkbox("Phone", calls),
            checkbox("Post, which has ended", signal(false)).enabled(false),
        ]
        .gap(10)
        .width(210.0),
        col![
            text("How often").muted(),
            radio_group(["As it happens", "Every day", "Every week"], when).label(|w| w),
        ]
        .gap(10)
        .width(210.0),
        col![
            text("At night").muted(),
            toggle_switch("Stay quiet", quiet),
        ]
        .gap(10)
        .width(210.0),
    ))
    .gap(20)
    .padding(24)
}
