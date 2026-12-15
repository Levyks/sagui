//! Live reactive theme switching: one `Theme` signal drives every widget.
//!
//! Run with: cargo run --example theming

use sagui::prelude::*;

fn main() {
    let theme = RwSignal::new(Theme::LIGHT);

    App::new()
        .title("sagui — Theming")
        .size(440.0, 380.0)
        // Binding a signal makes the theme reactive: `set` re-renders
        // the whole tree against the new palette without a rebuild.
        .theme(theme)
        .run(move || {
            let dark = RwSignal::new(false);
            let checked = RwSignal::new(true);
            let volume = RwSignal::new(40.0f64);
            let tab = RwSignal::new(0usize);

            scroll_viewer(
                vstack((
                    label("Theming").font_size(22.0).bold(),
                    label("Every control below restyles live when the theme changes.").muted(),
                    toggle_switch("Dark mode", dark),
                    button("Or toggle with a button").on_click(move |_| {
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
                            label(
                                "Backgrounds, borders, text and accents all come \
                                   from the same Theme palette.",
                            )
                            .font_size(12.5)
                            .muted(),
                        ))
                        .spacing(6.0)
                        .padding(12.0),
                    ),
                    // Keep the theme signal in sync with the toggle.
                    // Effects are the escape hatch for signal-to-signal logic.
                    {
                        Effect::new(move || {
                            theme.set(if dark.get() {
                                Theme::DARK
                            } else {
                                Theme::LIGHT
                            });
                        });
                        label("")
                    },
                ))
                .spacing(14.0)
                .padding(20.0),
            )
        });
}
