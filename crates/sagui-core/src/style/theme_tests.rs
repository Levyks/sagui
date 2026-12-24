use super::*;

const NAMED: [Accent; 10] = [
    Accent::Indigo,
    Accent::Blue,
    Accent::Purple,
    Accent::Pink,
    Accent::Red,
    Accent::Orange,
    Accent::Amber,
    Accent::Green,
    Accent::Teal,
    Accent::Cyan,
];

/// A 6x6x6 colour cube, greys, and the awkward extremes.
fn custom_accents() -> Vec<Accent> {
    let steps = [0u8, 51, 102, 153, 204, 255];
    let mut out = Vec::new();
    for r in steps {
        for g in steps {
            for b in steps {
                out.push(Color::rgb(r, g, b));
            }
        }
    }
    out.extend((0..=255).step_by(17).map(|v: u16| {
        let v = v as u8;
        Color::rgb(v, v, v)
    }));
    out.extend([0xCCFF00, 0xFFFF00, 0x39FF14, 0x000080].map(Color::from_hex));
    out.into_iter().map(Accent::Custom).collect()
}

/// How far apart two colours look: their distance in Oklab, which counts a tint
/// as well as a difference in lightness.
fn distance(a: Color, b: Color) -> f64 {
    let lab = |c: Color| {
        let linear = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        let [r, g, b] = [c.r, c.g, c.b].map(linear);
        let l = (0.412_221 * r + 0.536_333 * g + 0.051_446 * b).cbrt();
        let m = (0.211_903 * r + 0.680_700 * g + 0.107_397 * b).cbrt();
        let s = (0.088_302 * r + 0.281_719 * g + 0.629_979 * b).cbrt();
        [
            0.210_454 * l + 0.793_618 * m - 0.004_072 * s,
            1.977_998 * l - 2.428_592 * m + 0.450_594 * s,
            0.025_904 * l + 0.782_772 * m - 0.808_676 * s,
        ]
    };
    let (a, b) = (lab(a), lab(b));
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn check(name: &str, theme: Theme, failures: &mut Vec<String>) {
    let c = theme.colors;
    let mut need = |what: &str, fg: Color, bg: Color, min: f64| {
        let ratio = Theme::contrast(fg, bg);
        if ratio < min {
            failures.push(format!("{name}: {what} is {ratio:.2}, needs {min}"));
        }
    };
    let backgrounds = [
        ("window", c.window),
        ("surface", c.surface),
        ("surface_raised", c.surface_raised),
        ("selection", c.selection),
        ("selection_inactive", c.selection_inactive),
    ];
    for (bg_name, bg) in backgrounds {
        need(&format!("text on {bg_name}"), c.text, bg, 4.5);
        need(&format!("muted on {bg_name}"), c.muted, bg, 4.5);
        need(&format!("control on {bg_name}"), c.control, bg, 3.0);
    }
    for (bg_name, bg) in [("hover", c.hover), ("pressed", c.pressed)] {
        need(&format!("text on {bg_name}"), c.text, bg, 4.5);
    }
    for (bg_name, bg) in &backgrounds[..3] {
        need(&format!("accent_ink on {bg_name}"), c.accent_ink, *bg, 4.5);
        need(&format!("focus_ring on {bg_name}"), c.focus_ring, *bg, 3.0);
    }
    need("on_accent", c.on_accent, c.accent, 4.5);
    need("on_pill", c.on_pill, c.pill, 4.5);
    need("on_primary", c.on_primary, c.primary, 4.5);
    need("on_primary hover", c.on_primary, c.primary_hover, 4.5);
    need("on_primary pressed", c.on_primary, c.primary_pressed, 4.5);
    for (ink_name, ink, soft) in [
        ("danger", c.danger, c.danger_soft),
        ("success", c.success, c.success_soft),
        ("warning", c.warning, c.warning_soft),
    ] {
        need(&format!("{ink_name} on window"), ink, c.window, 4.5);
        need(&format!("{ink_name} on surface"), ink, c.surface, 4.5);
        need(&format!("{ink_name} on its soft"), ink, soft, 4.5);
    }
    // What is selected reads stronger than what is only hovered, and more so in
    // the widget with the focus.
    for (on, bg) in &backgrounds[..3] {
        let [hover, idle, focused] =
            [c.hover, c.selection_inactive, c.selection].map(|fill| distance(fill, *bg));
        // The margin is what keeps the first step visible.
        if !(hover + 0.012 <= idle && idle < focused) {
            failures.push(format!(
                "{name}: on {on}, hover {hover:.4}, unfocused {idle:.4}, focused {focused:.4}"
            ));
        }
    }
}

#[test]
fn every_preset_mode_and_accent_is_readable() {
    let custom = custom_accents();
    assert!(custom.len() >= 200);
    let mut failures = Vec::new();
    for base in [Theme::indigo(), Theme::windows()] {
        let accents = NAMED.iter().chain(&custom).map(|a| Some(*a));
        for accent in std::iter::once(None).chain(accents) {
            let theme = accent.map_or(base, |a| base.accent(a));
            for theme in [theme.light(), theme.dark()] {
                let name = format!("{:?} {accent:?} dark={}", base.preset, theme.dark);
                check(&name, theme, &mut failures);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures, first ones:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
}

#[test]
fn a_hovered_row_shows_on_every_surface() {
    for base in [Theme::indigo(), Theme::windows()] {
        for theme in [base.light(), base.dark()] {
            let c = theme.colors;
            let name = format!("{:?} dark={}", base.preset, theme.dark);
            // Against the popup surface, the hardest one to see on in dark.
            let mut surfaces = vec![("surface_raised", c.surface_raised)];
            surfaces.push(("surface", c.surface));
            if theme.dark {
                surfaces.push(("window", c.window));
            }
            for (on, bg) in surfaces {
                let ratio = Theme::contrast(c.hover, bg);
                // Windows light has a grey surface a shade under white.
                let needs = if theme.dark { 1.2 } else { 1.13 };
                assert!(ratio >= needs, "{name}: hover on {on} is only {ratio:.3}");
            }
            let step = Theme::contrast(c.pressed, c.hover);
            let needs = if theme.dark { 1.12 } else { 1.06 };
            assert!(
                step >= needs,
                "{name}: pressed over hover is only {step:.3}"
            );
            for (on, bg) in [("hover", c.hover), ("pressed", c.pressed)] {
                for (ink, color) in [("text", c.text), ("muted", c.muted)] {
                    let ratio = Theme::contrast(color, bg);
                    assert!(ratio >= 4.5, "{name}: {ink} on {on} is {ratio:.2}");
                }
            }
        }
    }
}

#[test]
fn modifiers_give_the_same_theme_in_any_order() {
    for base in [Theme::indigo(), Theme::windows()] {
        let a = base
            .dark()
            .accent(Accent::Green)
            .radius(12.0)
            .density(Density::Touch);
        let b = base
            .density(Density::Touch)
            .radius(12.0)
            .accent(Accent::Green)
            .dark();
        assert_eq!(a, b);
        assert_eq!(a.light().dark(), a);
    }
}

#[test]
fn presets_match_the_specification() {
    let hex = Color::from_hex;
    let t = Theme::default();
    assert_eq!(t, Theme::indigo());
    assert_eq!(
        (t.colors.primary, t.colors.accent),
        (hex(0x202024), hex(0x674ACD))
    );
    assert_eq!((t.metrics.radius, t.metrics.container_radius), (7.0, 9.0));
    assert_eq!(t.colors.window, hex(0xFCFCFD));
    assert_eq!(t.dark().colors.window, hex(0x18181D));
    let w = Theme::windows();
    assert_eq!(w.colors.field_bottom, hex(0x858585));
    assert_eq!((w.metrics.radius, w.metrics.check_radius), (4.0, 3.0));
    assert_eq!(w.row.accent_bar, 3.0);
    assert_eq!(t.row.accent_bar, 0.0);
}

#[test]
fn accent_replaces_only_accent_colours() {
    let base = Theme::indigo();
    let blue = base.accent(Accent::Blue).colors;
    assert_eq!(blue.accent, Color::from_hex(0x2C5CC5));
    assert_eq!(blue.selection, Color::from_hex(0xDDE7FC));
    assert_eq!(blue.primary, base.colors.primary);
    assert_eq!(blue.window, base.colors.window);
    assert_eq!(
        base.dark().accent(Accent::Blue).colors.pill,
        Color::from_hex(0x384669)
    );
    // The Windows main button is the accent.
    let w = Theme::windows().accent(Accent::Red).colors;
    assert_eq!(w.primary, w.accent);
    assert_eq!(w.on_primary, w.on_accent);
}

#[test]
fn radius_and_density_update_every_widget_token() {
    let t = Theme::indigo().radius(14.0);
    assert_eq!(
        (t.button.radius, t.input.radius, t.metrics.radius),
        (14.0, 14.0, 14.0)
    );
    assert_eq!((t.container.radius, t.floating.radius), (18.0, 18.0));
    assert_eq!(t.check.radius, 8.0);
    assert_eq!(Theme::windows().radius(0.0).container.radius, 0.0);
    for (density, height) in [
        (Density::Compact, 26.0),
        (Density::Comfortable, 32.0),
        (Density::Touch, 44.0),
    ] {
        let t = Theme::indigo().density(density);
        assert_eq!(
            [
                t.metrics.control_height,
                t.metrics.row_height,
                t.button.height,
                t.input.height,
                t.row.height
            ],
            [height; 5]
        );
    }
}

#[test]
fn configure_keeps_edits_until_the_mode_changes() {
    let edited = Theme::indigo().configure(|t| {
        t.button.radius = 0.0;
        t.colors.window = Color::BLACK;
    });
    assert_eq!(edited.light().colors.window, Color::BLACK);
    let dark = edited.dark();
    assert_eq!(dark.colors, Theme::indigo().dark().colors);
    assert_eq!(dark.button.radius, 0.0);
}
