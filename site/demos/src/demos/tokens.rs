use sagui::prelude::*;

/// The name of a token as it is written in code, its limits, and how to set it.
type Token = (&'static str, f64, f64, fn(&mut Theme, f32));

const TOKENS: [Token; 8] = [
    ("button.radius", 0.0, 22.0, |t, v| t.button.radius = v),
    ("button.padding_x", 6.0, 32.0, |t, v| t.button.padding_x = v),
    ("input.radius", 0.0, 16.0, |t, v| t.input.radius = v),
    ("tabs.height", 28.0, 52.0, |t, v| t.tabs.height = v),
    ("tabs.indicator", 0.0, 6.0, |t, v| t.tabs.indicator = v),
    ("toggle.width", 28.0, 60.0, |t, v| t.toggle.width = v),
    ("slider.thumb", 10.0, 28.0, |t, v| t.slider.thumb = v),
    ("progress.height", 2.0, 16.0, |t, v| t.progress.height = v),
];
const START: [f64; 8] = [16.0, 20.0, 3.0, 40.0, 3.0, 44.0, 20.0, 10.0];

pub fn view() -> impl View {
    let values = START.map(signal);
    // Starts from the theme around it, and runs again when a slider moves.
    let look = move |theme: Theme| {
        theme.configure(|t| {
            for ((_, _, _, set), value) in TOKENS.iter().zip(values) {
                set(t, value.get() as f32);
            }
        })
    };
    let code = move || {
        let lines = TOKENS
            .iter()
            .zip(values)
            .map(|((name, ..), value)| format!("    t.{name} = {:.1};\n", value.get()));
        format!("theme.configure(|t| {{\n{}}})", lines.collect::<String>())
    };
    let sliders = TOKENS.iter().zip(values).map(|((name, least, most, _), value)| {
        slider(value, *least, *most)
            .step(1.0)
            .label(*name)
            .show_value(|v| format!("{v:.0}"))
            .fill_width()
            .boxed()
    });
    let sliders = vstack(sliders.collect::<Vec<_>>()).gap(10).stretch();

    wrap_panel((
        sliders.width(230.0),
        col![
            theme_scope_with(look, card(controls())),
            code_box(code)
                .accessible_label("The code for it")
                .language(syntax::RUST)
                .line_numbers(false)
                .frame_height(222.0),
        ]
        .gap(16)
        .stretch()
        .width(302.0),
    ))
    .gap(28)
    .padding(24)
}

/// Ordinary controls, which know nothing of all this.
fn controls() -> impl View {
    let name = signal("Oficina do Porto".to_owned());
    let done = signal(60.0);
    let page = |about: &'static str| {
        col![text(about).muted()].padding(Insets::uniform_xy(0.0, 12.0))
    };
    col![
        tab_control(
            signal(0),
            vec![
                tab_item("Profile", page("Shown to your customers.")),
                tab_item("Billing", page("The next bill is in May.")),
            ],
        )
        .height(92.0),
        text_input(name).label("Name"),
        toggle_switch("Public page", signal(true)),
        slider(done, 0.0, 100.0).accessible_label("Done").fill_width(),
        progress_bar(done).fill_width(),
        row![button("Cancel"), button("Save").primary()].gap(8),
    ]
    .gap(14)
    .stretch()
}
