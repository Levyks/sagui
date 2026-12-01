#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sagui::prelude::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let native = args.iter().any(|a| a == "--native");
    let windowless = args.iter().any(|a| a == "--windowless");
    let mode = if native {
        TrayMenuMode::Native
    } else {
        TrayMenuMode::Rendered
    };

    let tray_clicks = RwSignal::new(0);
    let last_action = RwSignal::new(format!(
        "Tray ready in {:?} mode (pass --native or --windowless)",
        mode
    ));

    let tray = TrayIconConfig::new("sagui Tray Demo")
        .menu_mode(mode)
        .on_click(move || {
            tray_clicks.update(|c| *c += 1);
            last_action.set("Tray icon left-clicked!".to_owned());
        })
        .menu(vec![
            TrayMenuItem::action("Ping from Tray", move || {
                tray_clicks.update(|c| *c += 1);
                last_action.set("Clicked 'Ping from Tray'".to_owned());
            }),
            TrayMenuItem::submenu(
                "Quick Actions",
                vec![
                    TrayMenuItem::action("Add +5", move || {
                        tray_clicks.update(|c| *c += 5);
                        last_action.set("Added +5 from submenu".to_owned());
                    }),
                    TrayMenuItem::action("Reset", move || {
                        tray_clicks.set(0);
                        last_action.set("Reset from submenu".to_owned());
                    }),
                ],
            ),
            TrayMenuItem::separator(),
            TrayMenuItem::action("Quit", || std::process::exit(0)),
        ]);

    let app = App::new()
        .title("sagui — TrayIcon Demo")
        .size(460.0, 220.0)
        .tray_icon(tray);

    if windowless {
        app.run_windowless();
    } else {
        app.run(move || {
            vstack((
                label("System Tray Icon Demo").font_size(20.0),
                label(move || last_action.get()).font_size(14.0).muted(),
                label(move || format!("Tray interactions: {}", tray_clicks.get())).font_size(15.0),
                label("Right-click the blue sagui icon in your taskbar notification area.")
                    .font_size(13.0)
                    .muted(),
            ))
            .spacing(12.0)
            .padding(20.0)
        });
    }
}
