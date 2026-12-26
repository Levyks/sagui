#![cfg(feature = "headless")]
use sagui::core::render::RenderCommand;
use sagui::headless::TestHarness;
use sagui::prelude::*;

/// Size, weight and colour of every drawn text.
fn texts(ui: &TestHarness) -> Vec<(String, f64, FontWeight, Color)> {
    ui.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::DrawText {
                text,
                font_size,
                font,
                color,
                ..
            } => Some((text.clone(), *font_size, font.weight, *color)),
            _ => None,
        })
        .collect()
}

fn find(ui: &TestHarness, wanted: &str) -> (f64, FontWeight, Color) {
    texts(ui)
        .into_iter()
        .find_map(|(text, size, weight, color)| (text == wanted).then_some((size, weight, color)))
        .unwrap_or_else(|| panic!("{wanted} was not drawn"))
}

#[test]
fn text_presets_and_tones_follow_the_theme() {
    let theme = signal(Theme::sagui());
    let mut ui = TestHarness::new(col![
        label("title").title(),
        text("heading").heading(),
        label("field").field_label(),
        text("description").description(),
        label("caption").caption(),
        label("bad").danger(),
        text("careful").warning(),
        label("good").success(),
        label("explicit").font_size(30).title(),
    ])
    .bind_theme(theme);
    let check = |ui: &TestHarness, t: Theme| {
        let c = t.colors;
        let semibold = FontWeight::Semibold;
        let normal = FontWeight::Normal;
        assert_eq!(find(ui, "title"), (20.0, semibold, c.text));
        assert_eq!(find(ui, "heading"), (16.0, semibold, c.text));
        assert_eq!(find(ui, "field"), (13.0, semibold, c.text));
        assert_eq!(find(ui, "description"), (13.0, normal, c.muted));
        assert_eq!(find(ui, "caption"), (12.0, normal, c.text));
        assert_eq!(find(ui, "bad").2, c.danger);
        assert_eq!(find(ui, "careful").2, c.warning);
        assert_eq!(find(ui, "good").2, c.success);
        assert_eq!(find(ui, "explicit").0, 30.0);
    };
    check(&ui, Theme::sagui());
    theme.set(Theme::sagui().dark());
    ui.pump_frame();
    check(&ui, Theme::sagui().dark());

    theme.update(|t| t.typography.title.size = 40.0);
    ui.pump_frame();
    assert_eq!(find(&ui, "title").0, 40.0);
    assert_eq!(find(&ui, "explicit").0, 30.0);
}

#[test]
fn text_blocks_take_padding() {
    let plain_ref = sagui::core::tree::NodeRef::new();
    let padded_ref = sagui::core::tree::NodeRef::new();
    let markup_ref = sagui::core::tree::NodeRef::new();
    let ui = TestHarness::new(col![
        row![text("abc").bind_ref(plain_ref.clone())],
        row![
            text("abc")
                .padding(Insets::uniform(8.0))
                .bind_ref(padded_ref.clone())
        ],
        row![
            markup_text_block(vec![Run::new("abc")])
                .padding(Insets::uniform(8.0))
                .bind_ref(markup_ref.clone())
        ],
    ]);
    let plain = plain_ref.id().unwrap();
    let padded = padded_ref.id().unwrap();
    let markup = markup_ref.id().unwrap();
    let (plain, padded, markup) = (
        ui.bounds_of(plain),
        ui.bounds_of(padded),
        ui.bounds_of(markup),
    );
    assert_eq!(plain.height(), 20.0, "body line height");
    assert_eq!(padded.height(), 36.0);
    assert_eq!(padded.width(), plain.width() + 16.0);
    assert_eq!(markup.width(), plain.width() + 16.0);
}

#[test]
fn a_theme_closure_restyles_when_its_signals_change() {
    let dark = signal(false);
    let mut ui = TestHarness::new(label("Live")).bind_theme(move || {
        if dark.get() {
            Theme::sagui().dark()
        } else {
            Theme::sagui()
        }
    });
    assert_eq!(find(&ui, "Live").2, Theme::sagui().colors.text);
    dark.set(true);
    ui.pump_frame();
    assert_eq!(find(&ui, "Live").2, Theme::sagui().dark().colors.text);
}

#[test]
fn app_theme_takes_a_theme_a_pair_or_a_live_source() {
    let app = App::new()
        .theme(Theme::windows())
        .theme_mode(ThemeMode::Dark);
    assert!(matches!(app.config().theme, ThemeSource::Fixed(t) if t == Theme::windows()));
    let mode = app.config().theme_mode.as_ref().map(|mode| mode.eval());
    assert_eq!(mode, Some(ThemeMode::Dark));
    assert!(App::new().config().theme_mode.is_none());
    assert!(matches!(App::new().config().theme, ThemeSource::Fixed(t) if t == Theme::sagui()));
    let pair = App::new().theme((Theme::sagui(), Theme::windows().dark()));
    assert!(matches!(pair.config().theme, ThemeSource::Pair(..)));
    let closure = App::new().theme(Theme::windows);
    assert!(matches!(closure.config().theme, ThemeSource::Live(_)));
    let live = App::new().theme(signal(Theme::sagui()));
    assert!(matches!(live.config().theme, ThemeSource::Live(_)));
}
