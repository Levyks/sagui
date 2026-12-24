//! Showcase example demonstrating `sagui`'s full MewUI-parity feature set:
//! structural reactivity (`show`, `either`, `dyn_view`, `for_each`), `Memo`, a derived `Theme`,
//! `UniformGrid`, `Canvas`, `Calendar`, `SyntaxViewer`, `MarkupTextBlock`, `Shape` + gradients,
//! `BusyIndicator`, and `DevToolsOverlay`.

use sagui::prelude::*;
use std::time::Duration;

fn main() {
    let accent = RwSignal::new(Accent::Orange);
    let dark = RwSignal::new(true);

    let show_banner = RwSignal::new(true);
    let busy = RwSignal::new(false);
    let show_devtools = RwSignal::new(true);
    let tab = RwSignal::new(0usize);
    let items = RwSignal::new(vec![
        "Core Reactivity".to_string(),
        "Dynamic Views".to_string(),
    ]);
    let date = RwSignal::new(SimpleDate::new(2026, 12, 2));

    App::new()
        .title("sagui — MewUI 100% Parity Showcase")
        .size(900.0, 620.0)
        .min_size(640.0, 420.0)
        .startup_location(WindowStartupLocation::CenterScreen)
        .theme(move || {
            let theme = Theme::indigo().accent(accent.get());
            if dark.get() { theme.dark() } else { theme }
        })
        .run(move || {
            let grad = Brush::linear(
                Point::new(0.0, 0.0),
                Point::new(260.0, 0.0),
                vec![
                    GradientStop::new(0.0, Color::from_hex(0xE05A2B)),
                    GradientStop::new(1.0, Color::from_hex(0x3B82F6)),
                ],
            );

            dev_tools_overlay(
                show_devtools,
                busy_indicator(
                    busy,
                    vstack((
                        wrap_panel((
                            label("sagui Parity Showcase").bold().font_size(18.0),
                            button("Toggle Theme").on_click(move || dark.update(|d| *d = !*d)),
                            button("Cycle Accent").on_click(move || {
                                accent.update(|a| {
                                    *a = match *a {
                                        Accent::Orange => Accent::Blue,
                                        Accent::Blue => Accent::Green,
                                        Accent::Green => Accent::Purple,
                                        _ => Accent::Orange,
                                    };
                                });
                            }),
                            checkbox("Banner", show_banner),
                            checkbox("Busy", busy),
                            checkbox("DevTools", show_devtools),
                        ))
                        .spacing(10.0),
                        show(
                            show_banner,
                            card(
                                hstack((
                                    prompt_icon(PromptIconKind::Success).size(24.0),
                                    markup_text_block(vec![
                                        Run::new("100% MewUI parity reached! "),
                                        Run::new("Solid-style fine-grained signals").bold(),
                                        Run::new(" + "),
                                        Run::new("dynamic structural views").underline(),
                                    ]),
                                ))
                                .spacing(10.0),
                            ),
                        ),
                        tab_control(
                            tab,
                            vec![
                                tab_item(
                                    "Dynamic UI",
                                    vstack((
                                        hstack((
                                            button("Add Chip").on_click(move || {
                                                items.update(|v| {
                                                    v.push(format!("Item #{}", v.len() + 1))
                                                });
                                            }),
                                            repeat_button("Hold to Add")
                                                .delay(Duration::from_millis(250))
                                                .interval(Duration::from_millis(90))
                                                .on_click(move || {
                                                    items.update(|v| {
                                                        v.push(format!("Burst #{}", v.len() + 1))
                                                    });
                                                }),
                                        ))
                                        .spacing(8.0),
                                        for_each(items, |_, s| card(label(s.clone())))
                                            .wrap(6.0, 6.0),
                                    ))
                                    .spacing(10.0)
                                    .padding(Insets::uniform(12.0)),
                                ),
                                tab_item(
                                    "Code & Calendar",
                                    hstack((
                                        syntax_viewer(
                                            "// Fine-grained reactive UI in Rust\n\
                                             fn main() {\n\
                                                 let count = RwSignal::new(0);\n\
                                                 let doubled = Memo::new(move || count.get() * 2);\n\
                                             }\n",
                                        )
                                        .language(SyntaxLanguage::Rust)
                                        .size(460.0, 240.0),
                                        calendar(date),
                                    ))
                                    .spacing(16.0)
                                    .padding(Insets::uniform(12.0)),
                                ),
                                tab_item(
                                    "Shapes & Layout",
                                    vstack((
                                        shape_rect(260.0, 32.0).radius(8.0).fill(grad),
                                        uniform_grid((
                                            card(label("Cell 1")),
                                            card(label("Cell 2")),
                                            card(label("Cell 3")),
                                            card(label("Cell 4")),
                                        ))
                                        .columns(2)
                                        .spacing(8.0),
                                    ))
                                    .spacing(12.0)
                                    .padding(Insets::uniform(12.0)),
                                ),
                            ],
                        ),
                    ))
                    .spacing(12.0)
                    .padding(Insets::uniform(16.0)),
                )
                .message("Processing..."),
            )
        });
}
