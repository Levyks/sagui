#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sagui::prelude::*;

fn main() {
    let theme = RwSignal::new(Theme::DARK);
    let is_maximized = RwSignal::new(false);
    let search = RwSignal::new(String::new());

    App::new()
        .title("sagui — Custom Window Chrome")
        .size(640.0, 400.0)
        .decorations(false)
        .resizable(true)
        .theme(theme)
        .maximized_signal(is_maximized)
        .run(move || {
            // Build your own title bar out of ordinary sagui widgets, wrapped in `window_drag_area`:
            let my_title_bar = window_drag_area(
                card(
                    dock_panel((
                        // Right side: user-designed Minimize / Maximize / Close buttons
                        hstack((
                            button("_")
                                .padding(Insets::new(11.0, 5.0, 11.0, 5.0))
                                .on_click(|cx| cx.minimize_window()),
                            button("[]")
                                .padding(Insets::new(10.0, 5.0, 10.0, 5.0))
                                .on_click(|cx| cx.toggle_maximize_window()),
                            button("X")
                                .padding(Insets::new(11.0, 5.0, 11.0, 5.0))
                                .on_click(|cx| cx.close_window()),
                        ))
                        .spacing(6.0)
                        .align(Alignment::Center)
                        .dock_right(),
                        // Left/center: app title + interactive search box (still works inside drag area!)
                        hstack((
                            label("sagui").font_size(15.0),
                            label("Custom Chrome").font_size(13.0).muted(),
                            text_box(search).placeholder("Search inside title bar...").width(220.0),
                        ))
                        .spacing(12.0)
                        .align(Alignment::Center),
                    )),
                )
                .corner_radius(0.0)
                .padding(Insets::new(12.0, 8.0, 10.0, 8.0)),
            );

            let body = vstack((
                label("User-Built Custom Title Bar").font_size(20.0),
                label(move || {
                    format!(
                        "Maximized: {}  |  Search: \"{}\"",
                        is_maximized.get(),
                        search.get()
                    )
                })
                .font_size(14.0)
                .muted(),
                label("• Drag anywhere on the empty header to move (Windows Snap works!)")
                    .font_size(13.5),
                label("• Double-click the header to maximize / restore").font_size(13.5),
                label("• Drag any window edge or corner to resize").font_size(13.5),
                button("Toggle Light / Dark").on_click(move |_| {
                    theme.update(|t| {
                        *t = if *t == Theme::LIGHT {
                            Theme::DARK
                        } else {
                            Theme::LIGHT
                        };
                    });
                }),
            ))
            .spacing(12.0)
            .padding(Insets::uniform(24.0));

            dock_panel((my_title_bar.dock_top(), body))
        });
}
