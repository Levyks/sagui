use super::*;

const MODES: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];
const SYSTEMS: [Option<bool>; 3] = [None, Some(false), Some(true)];

#[test]
fn a_fixed_theme_follows_the_system_until_its_mode_is_chosen() {
    let cases = [
        // theme passed, its dark flag when the system reports nothing, pinned
        (Theme::indigo(), false, false),
        (Theme::indigo().dark(), true, true),
        // Choosing the mode a theme already has still pins it.
        (Theme::indigo().light(), false, true),
        (Theme::indigo().light().dark(), true, true),
        // Other modifiers keep the choice, and do not make one.
        (
            Theme::indigo().dark().accent(Accent::Green).radius(2.0),
            true,
            true,
        ),
        (
            Theme::indigo()
                .accent(Accent::Green)
                .density(Density::Touch),
            false,
            false,
        ),
        // Editing the flag by hand is not a choice of mode.
        (Theme::indigo().configure(|t| t.dark = true), true, false),
    ];
    for (theme, own, pinned) in cases {
        let source = theme.into_theme_source();
        for mode in MODES {
            assert_eq!(
                source.follows_os(mode),
                mode == ThemeMode::System && !pinned
            );
            for system in SYSTEMS {
                let expected = match mode {
                    ThemeMode::Light => false,
                    ThemeMode::Dark => true,
                    ThemeMode::System if pinned => own,
                    ThemeMode::System => system.unwrap_or(own),
                };
                assert_eq!(
                    source.resolve(mode, system).dark,
                    expected,
                    "own {own} pinned {pinned} {mode:?} system {system:?}"
                );
            }
        }
    }
}

#[test]
fn following_the_system_does_not_pin_the_theme() {
    let source = Theme::indigo().into_theme_source();
    let followed = source.resolve(ThemeMode::System, Some(true));
    assert!(followed.into_theme_source().follows_os(ThemeMode::System));
    // The pin is not part of how a theme looks.
    assert_eq!(followed, Theme::indigo().dark());
}

#[test]
fn a_pair_keeps_each_theme_as_configured() {
    let light = Theme::indigo().configure(|t| t.colors.window = Color::from_hex(0xF4F1EA));
    let dark = Theme::windows()
        .dark()
        .configure(|t| t.colors.window = Color::from_hex(0x101418));
    let source = (light, dark).into_theme_source();
    for mode in MODES {
        assert_eq!(source.follows_os(mode), mode == ThemeMode::System);
        for system in SYSTEMS {
            let expected = match mode {
                ThemeMode::Light => light,
                ThemeMode::Dark => dark,
                ThemeMode::System if system == Some(true) => dark,
                ThemeMode::System => light,
            };
            assert_eq!(source.resolve(mode, system), expected);
        }
    }
}

#[test]
fn a_live_source_owns_the_theme() {
    let source = (|| Theme::windows()).into_theme_source();
    for mode in MODES {
        assert!(!source.follows_os(mode));
        assert_eq!(source.resolve(mode, Some(true)), Theme::windows());
    }
}
