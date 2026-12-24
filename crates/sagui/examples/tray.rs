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

    let dispatcher = signal(None::<UiDispatcher>);
    let tray_clicks = signal(0);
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
            TrayMenuItem::action("Quit", move || {
                dispatcher.with(|d| {
                    if let Some(d) = d {
                        d.request_shutdown();
                    }
                })
            }),
        ]);

    let app = App::new()
        .title("sagui — TrayIcon Demo")
        .size(460.0, 220.0)
        .on_dispatcher_ready(move |d| dispatcher.set(Some(d)))
        .tray_icon(tray);

    if windowless {
        app.run_windowless();
    } else {
        app.run(move || tray_panel(last_action, tray_clicks));
    }
}

fn tray_panel(last_action: Signal<String>, tray_clicks: Signal<i32>) -> impl View {
    col![
        label("System Tray Icon Demo").font_size(20.0),
        label(move || last_action.get()).font_size(14.0).muted(),
        label(move || format!("Tray interactions: {}", tray_clicks.get())).font_size(15.0),
        text("Right-click the sagui icon in the notification area.")
            .wrap()
            .font_size(13.0)
            .muted(),
        button("Open activity").on_click_with(move |cx| cx.open_window(
            "Activity",
            Size::new(320., 140.),
            col![
                text("Activity").heading(),
                text(move || last_action.get()).wrap(),
                button("Close").on_click_with(|cx| cx.close_window())
            ]
            .padding(12)
            .gap(8)
        )),
    ]
    .gap(10)
    .padding(16)
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn tray_opens_activity_and_shares_state() {
    let status = signal("Ready".to_string());
    let mut ui = sagui::headless::TestApp::builder()
        .size(460, 220)
        .mount(|| tray_panel(status, signal(0)));
    ui.button("Open activity").click();
    let mut activity = ui.take_windows().pop().unwrap();
    status.set("Tray clicked".to_string());
    activity.expect_text("Tray clicked");
    activity.button("Close").click();
    assert_eq!(activity.take_window_commands(), [WindowCommand::Close]);
}
