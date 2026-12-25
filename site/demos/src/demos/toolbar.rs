use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let zoom = signal(100);
    let pinned = signal(false);
    col![
        tool_bar((
            icon_button(icons::PLUS, "Zoom in")
                .quiet()
                .on_click(move || zoom.update(|z| *z = (*z + 25).min(400))),
            icon_button(icons::MINUS, "Zoom out")
                .quiet()
                .on_click(move || zoom.update(|z| *z = (*z - 25).max(25))),
            button(move || format!("{}%", zoom.get()))
                .quiet()
                .on_click(move || zoom.set(100)),
            vseparator(),
            icon_button(icons::COPY, "Copy").quiet(),
            icon_button(icons::DOWNLOAD, "Download").quiet(),
            vseparator(),
            toggle_button("Pin", pinned),
        )),
        text("Tab enters the bar once. The arrow keys walk it.").muted(),
    ]
    .gap(14)
    .padding(24)
}
