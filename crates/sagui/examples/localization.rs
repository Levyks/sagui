//! Live localization switching: one locale signal re-renders every
//! built-in widget string, date format, and decimal format in place.
//!
//! Run with: cargo run --features locale-pt-br --example localization

use sagui::localization::packs;
use sagui::prelude::*;

fn main() {
    // The locale is itself a signal — setting it updates widgets, menus,
    // and dialogs in place without rebuilding the tree.
    let locale = RwSignal::new(packs::english());

    App::new()
        .title("sagui — Localization")
        .size(460.0, 420.0)
        .localization_signal(locale)
        .run(move || {
            let date = RwSignal::new(SimpleDate::new(2026, 12, 31));
            let amount = RwSignal::new(1.25f64);
            let progress = RwSignal::new(65.0f64);

            scroll_viewer(
                vstack((
                    label("Localization").font_size(22.0).bold(),
                    label(
                        "Switch languages below — built-in widget text, dates, \
                         and decimals reformat live.",
                    )
                    .muted(),
                    wrap_panel((
                        button("English").on_click(move |_| locale.set(packs::english())),
                        button("Português")
                            .on_click(move |_| locale.set(packs::brazilian_portuguese())),
                    ))
                    .spacing(8.0),
                    card(
                        vstack((
                            label("Date & number formatting").font_size(14.5).bold(),
                            label(
                                "US English shows 12/31/2026 and 1.25 — \
                                 Brazilian Portuguese shows 31/12/2026 and 1,25.",
                            )
                            .font_size(12.0)
                            .muted(),
                            date_picker(date),
                            numeric_up_down(amount).range(0.0, 100.0).width(140.0),
                        ))
                        .spacing(8.0)
                        .padding(12.0),
                    ),
                    card(
                        vstack((
                            label("Built-in widget strings").font_size(14.5).bold(),
                            label(
                                "Buttons, menus, password reveal affordances, and \
                                 dialogs all read the active locale catalog.",
                            )
                            .font_size(12.0)
                            .muted(),
                            slider(progress, 0.0, 100.0).width(260.0),
                            progress_bar(progress).max(100.0).width(260.0),
                        ))
                        .spacing(8.0)
                        .padding(12.0),
                    ),
                    label(
                        "App-authored text reads the same signal — see \
                         docs for custom catalogs and per-message overrides.",
                    )
                    .font_size(12.0)
                    .muted(),
                ))
                .spacing(14.0)
                .padding(20.0),
            )
        });
}
