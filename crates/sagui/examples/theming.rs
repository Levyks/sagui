//! Live theme switching: a closure builds the `Theme` from signals.
//!
//! Run with: cargo run --example theming

use sagui::prelude::*;

fn main() {
    let dark = RwSignal::new(false);
    let blue = RwSignal::new(false);
    let windows = RwSignal::new(false);

    App::new()
        .title("sagui — Theming")
        .size(440.0, 480.0)
        // The closure re-runs when a signal it reads changes, and every window
        // restyles without rebuilding. To follow the OS light/dark setting
        // instead, pass a plain `Theme`.
        .theme(move || {
            let mut theme = if windows.get() {
                Theme::windows()
            } else {
                Theme::indigo()
            };
            if blue.get() {
                theme = theme.accent(Accent::Blue);
            }
            if dark.get() { theme.dark() } else { theme }
        })
        .run(move || {
            let checked = RwSignal::new(true);
            let volume = RwSignal::new(40.0f64);
            let tab = RwSignal::new(0usize);

            scroll_viewer(
                vstack((
                    label("Theming").font_size(22.0).bold(),
                    label("Every control below restyles when the theme changes.").muted(),
                    toggle_switch("Dark mode", dark),
                    toggle_switch("Windows look", windows),
                    toggle_switch("Blue accent", blue),
                    button("Toggle dark with the main button")
                        .primary()
                        .on_click(move || {
                            dark.update(|d| *d = !*d);
                        }),
                    hstack((
                        checkbox("CheckBox", checked),
                        radio_button("Radio A", 0usize, tab),
                        radio_button("Radio B", 1usize, tab),
                    ))
                    .spacing(14.0),
                    slider(volume, 0.0, 100.0).width(280.0),
                    progress_bar(volume).max(100.0).width(280.0),
                    card(
                        vstack((
                            label("Card surfaces follow the theme").font_size(14.5),
                            label("Backgrounds, borders, text and accents all come from it.")
                                .font_size(12.5)
                                .muted(),
                        ))
                        .spacing(6.0)
                        .padding(12.0),
                    ),
                ))
                .spacing(14.0)
                .padding(20.0),
            )
        });
}
