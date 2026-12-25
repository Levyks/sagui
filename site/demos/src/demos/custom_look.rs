use sagui::prelude::*;

/// Corners and sizes for every control inside, and two with colours of their own.
fn paper() -> Theme {
    let base = if crate::is_dark() { Theme::sagui().dark() } else { Theme::sagui() };
    base.radius(2.0).configure(|t| {
        t.slider.thumb = 20.0;
        t.slider.track = 6.0;
        t.toggle.width = 44.0;
        t.toggle.height = 24.0;
        t.progress.height = 10.0;
        t.badge.radius = Some(2.0);
    })
}

fn controls() -> impl View {
    let wifi = signal(true);
    let volume = signal(62.0);
    col![
        toggle_switch("Wi-Fi", wifi).style(|style, theme, _, on| ToggleStyle {
            track: if on { theme.colors.success } else { style.track },
            ..style
        }),
        slider(volume, 0.0, 100.0).accessible_label("Volume").style(|style, theme, _| {
            SliderStyle { fill: theme.colors.text, border: theme.colors.text, ..style }
        }),
        progress_bar(volume),
        row![button("Connect").primary(), badge("Connected").success()]
            .gap(10)
            .align(Alignment::Center),
    ]
    .gap(16)
}

pub fn view() -> impl View {
    col![theme_scope(paper, card(controls()).padding(20))].padding(24)
}
