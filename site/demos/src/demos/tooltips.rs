use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    row![
        tooltip(icon_button(icons::COPY, "Copy the link"), "Copy the link"),
        tooltip(button("Publish"), "Everyone with the link will see it")
            .placement(ToolTipPlacement::Bottom),
        tooltip_view(button("Storage"), || {
            col![text("18.2 of 50 GB used"), progress_bar(0.36).max(1.0).width(180.0)]
                .gap(8)
        }),
    ]
    .gap(10)
    .padding(Insets::uniform_xy(24.0, 60.0))
}
