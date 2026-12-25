//! The size tokens of the slider, switch, progress bar, badge, toast and
//! tooltip, and the `.style` closures.
#![cfg(feature = "headless")]

use sagui::core::color::Brush;
use sagui::core::render::RenderCommand;
use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui::widgets::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const PINK: Color = Color::rgb(255, 0, 200);

fn mount<V: View + 'static>(theme: Theme, view: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(900, 600)
        .reduced_motion(false)
        .theme(theme)
        .mount(move || vstack((view(),)))
}

fn frame(ui: &TestApp) -> Vec<String> {
    ui.commands().iter().map(|c| format!("{c:?}")).collect()
}

/// Width, height and corner of every filled rounded rectangle.
fn boxes(ui: &TestApp) -> Vec<(f64, f64, f64)> {
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, .. } => {
                Some((rect.width(), rect.height(), rect.radii().top_left))
            }
            _ => None,
        })
        .collect()
}

fn fills(ui: &TestApp) -> Vec<Color> {
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect {
                brush: Brush::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

fn has_box(ui: &TestApp, width: f64, height: f64) -> bool {
    boxes(ui)
        .iter()
        .any(|&(w, h, _)| (w - width).abs() < 0.01 && (h - height).abs() < 0.01)
}

fn thumb_radius(ui: &TestApp) -> f64 {
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::FillCircle { radius, .. } => Some(*radius),
            _ => None,
        })
        .unwrap()
}

#[test]
fn default_sizes_are_those_of_the_release_before_the_tokens() {
    let theme = Theme::sagui();
    let ui = mount(theme, || slider(signal(50.0), 0.0, 100.0));
    assert_eq!(thumb_radius(&ui), 8.0);
    assert!(boxes(&ui).iter().all(|&(_, h, _)| h == 4.0));
    let ui = mount(theme, || toggle_switch("", signal(true)));
    assert!(has_box(&ui, 32.0, 18.0));
    let ui = mount(theme, || progress_bar(50.0));
    assert!(boxes(&ui).iter().all(|&(_, h, _)| h == 6.0));
    let ui = mount(theme, || badge("New"));
    let &(_, height, radius) = boxes(&ui).first().unwrap();
    assert_eq!((height, radius), (20.0, 10.0));
    assert_eq!(theme.toast.width, 364.0);
    assert_eq!(theme.motion.tooltip_delay, Duration::from_millis(500));
}

#[test]
fn every_new_size_token_has_an_effect() {
    let theme = Theme::sagui().configure(|t| {
        t.slider.thumb = 24.0;
        t.slider.track = 10.0;
        t.toggle.width = 60.0;
        t.toggle.height = 30.0;
        t.progress.height = 14.0;
        t.badge.radius = Some(3.0);
        t.badge.padding_x = 20.0;
        t.badge.padding_y = 7.0;
    });
    let ui = mount(theme, || slider(signal(50.0), 0.0, 100.0));
    assert_eq!(thumb_radius(&ui), 12.0);
    assert!(boxes(&ui).iter().all(|&(_, h, _)| h == 10.0));
    let ui = mount(theme, || toggle_switch("", signal(true)));
    assert!(has_box(&ui, 60.0, 30.0));
    let ui = mount(theme, || progress_bar(50.0));
    assert!(boxes(&ui).iter().all(|&(_, h, _)| h == 14.0));

    let plain = mount(Theme::sagui(), || badge("New"));
    let ui = mount(theme, || badge("New"));
    let (before, after) = (boxes(&plain)[0], boxes(&ui)[0]);
    assert_eq!(after.0 - before.0, 24.0, "padding_x, on both sides");
    assert_eq!(after.1, 30.0, "a line of 16 and padding_y");
    assert_eq!(after.2, 3.0);
}

#[test]
fn a_track_is_never_thicker_than_its_thumb() {
    let theme = Theme::sagui().configure(|t| t.slider.track = 40.0);
    let ui = mount(theme, || slider(signal(50.0), 0.0, 100.0));
    assert!(boxes(&ui).iter().all(|&(_, h, _)| h == 16.0));
}

#[test]
fn toast_width_and_tooltip_delay_come_from_the_theme() {
    let theme = Theme::sagui().configure(|t| {
        t.toast.width = 280.0;
        t.motion.tooltip_delay = Duration::from_millis(50);
    });
    let handle = Rc::new(Cell::new(None));
    let out = handle.clone();
    let mut ui = TestApp::builder()
        .size(900, 600)
        .reduced_motion(false)
        .theme(theme)
        .mount(move || {
            let notes = toasts();
            out.set(Some(notes));
            toast_host(notes, label("page"))
        });
    let notes: Toasts = handle.get().unwrap();
    notes.show("Saved").persistent();
    ui.advance_time(Duration::from_secs(2));
    ui.pump_frame();
    assert!(boxes(&ui).iter().any(|&(w, ..)| (w - 280.0).abs() < 0.01));

    for (theme, shown) in [(theme, true), (Theme::sagui(), false)] {
        let mut ui = mount(theme, || tooltip(button("Hint"), "What it does"));
        ui.move_to(Point::new(20.0, 10.0));
        ui.advance_time(Duration::from_millis(200));
        ui.pump_frame();
        assert_eq!(ui.drawn_texts().contains(&"What it does"), shown);
    }
}

/// Mounts two of a control, the first one styled or not, and returns the
/// commands that the style changed.
fn changed<V: View + 'static>(make: impl Fn(bool) -> V) -> Vec<String> {
    let theme = Theme::sagui();
    let plain = mount(theme, || vstack((make(false), make(false))));
    let styled = mount(theme, || vstack((make(true), make(false))));
    let (plain, styled) = (frame(&plain), frame(&styled));
    assert_eq!(plain.len(), styled.len());
    plain
        .into_iter()
        .zip(styled)
        .filter(|(a, b)| a != b)
        .map(|(_, b)| b)
        .collect()
}

fn pink(commands: &[String]) -> bool {
    commands.iter().all(|c| c.contains("r: 255, g: 0, b: 200"))
}

#[test]
fn a_style_changes_only_its_own_control() {
    let check = changed(|styled| {
        let c = checkbox("", signal(true));
        if styled {
            c.style(|s, _, _, _| CheckStyle {
                background: PINK,
                ..s
            })
        } else {
            c
        }
    });
    let switch = changed(|styled| {
        let c = toggle_switch("", signal(true));
        if styled {
            c.style(|_, _, _, _| ToggleStyle {
                track: PINK,
                knob: PINK,
            })
        } else {
            c
        }
    });
    let one = changed(|styled| {
        let c = slider(signal(50.0), 0.0, 100.0);
        if styled {
            c.style(|s, _, _| SliderStyle {
                track: PINK,
                fill: PINK,
                thumb: PINK,
                border: PINK,
                ..s
            })
        } else {
            c
        }
    });
    let range = changed(|styled| {
        let c = range_slider(signal((20.0, 80.0)), 0.0, 100.0);
        if styled {
            c.style(|s, _, _| SliderStyle {
                track: PINK,
                fill: PINK,
                thumb: PINK,
                border: PINK,
                ..s
            })
        } else {
            c
        }
    });
    let progress = changed(|styled| {
        let c = progress_bar(50.0);
        if styled {
            c.style(|s, _, _| ProgressStyle {
                track: PINK,
                fill: PINK,
                ..s
            })
        } else {
            c
        }
    });
    let pill = changed(|styled| {
        let c = badge("New");
        if styled {
            c.style(|s, _, _| BadgeStyle {
                background: PINK,
                foreground: PINK,
                ..s
            })
        } else {
            c
        }
    });
    for (name, found, count) in [
        ("check box", check, 1),
        ("switch", switch, 2),
        ("slider", one, 4),
        ("range slider", range, 6),
        ("progress", progress, 2),
        ("badge", pill, 2),
    ] {
        assert_eq!(found.len(), count, "{name}: {found:#?}");
        assert!(pink(&found), "{name}: {found:#?}");
    }
}

#[test]
fn a_disabled_control_keeps_the_disabled_colours() {
    let theme = Theme::sagui();
    let same = |plain: TestApp, styled: TestApp| assert_eq!(frame(&plain), frame(&styled));
    same(
        mount(theme, || checkbox("a", signal(true)).enabled(false)),
        mount(theme, || {
            checkbox("a", signal(true))
                .style(|_, _, _, _| CheckStyle {
                    background: PINK,
                    border: None,
                    mark: PINK,
                    radius: 4.0,
                })
                .enabled(false)
        }),
    );
    same(
        mount(theme, || toggle_switch("a", signal(true)).enabled(false)),
        mount(theme, || {
            toggle_switch("a", signal(true))
                .style(|_, _, _, _| ToggleStyle {
                    track: PINK,
                    knob: PINK,
                })
                .enabled(false)
        }),
    );
    same(
        mount(theme, || slider(signal(50.0), 0.0, 100.0).enabled(false)),
        mount(theme, || {
            slider(signal(50.0), 0.0, 100.0)
                .style(|s, _, _| SliderStyle {
                    track: PINK,
                    fill: PINK,
                    thumb: PINK,
                    border: PINK,
                    ..s
                })
                .enabled(false)
        }),
    );
    same(
        mount(theme, || badge("a").enabled(false)),
        mount(theme, || {
            badge("a")
                .style(|s, _, _| BadgeStyle {
                    background: PINK,
                    foreground: PINK,
                    ..s
                })
                .enabled(false)
        }),
    );
}

#[test]
fn hover_and_focus_work_on_a_styled_control() {
    let theme = Theme::sagui();
    let mut ui = mount(theme, || {
        checkbox("a", signal(false)).style(|s, _, state, _| CheckStyle {
            background: if state.contains(sagui::core::tree::NodeFlags::HOVERED) {
                PINK
            } else {
                s.background
            },
            ..s
        })
    });
    assert!(!fills(&ui).contains(&PINK));
    ui.move_to(Point::new(8.0, 16.0));
    ui.advance_time(Duration::from_secs(1));
    ui.pump_frame();
    assert!(fills(&ui).contains(&PINK));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.pump_frame();
    assert!(
        frame(&ui)
            .iter()
            .any(|c| c.starts_with("StrokeRoundedRect"))
    );
}

#[test]
fn a_check_box_tells_its_style_that_it_is_mixed() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    mount(Theme::sagui(), move || {
        checkbox("a", signal(false))
            .indeterminate(signal(true))
            .style(move |s, _, _, check| {
                log.borrow_mut().push(check);
                s
            })
    });
    assert!(seen.borrow().iter().all(|&c| c == CheckState::Mixed));
    assert!(!seen.borrow().is_empty());
}

#[test]
fn a_moving_switch_blends_the_two_styles_of_the_application() {
    const RED: Color = Color::rgb(200, 0, 0);
    const BLUE: Color = Color::rgb(0, 0, 200);
    let mut ui = mount(Theme::sagui(), || {
        toggle_switch("", signal(false)).style(|s, _, _, on| ToggleStyle {
            track: if on { RED } else { BLUE },
            ..s
        })
    });
    assert_eq!(fills(&ui)[0], BLUE);
    ui.click_at(Point::new(16.0, 16.0));
    ui.advance_time(Duration::from_millis(60));
    let track = fills(&ui)[0];
    assert!(track.r > 0 && track.b > 0, "{track:?}");
    ui.advance_time(Duration::from_secs(1));
    assert_eq!(fills(&ui)[0], RED);
}

#[test]
fn a_radius_larger_than_the_control_is_clamped() {
    let ui = mount(Theme::sagui(), || {
        vstack((
            progress_bar(50.0).style(|s, _, _| ProgressStyle { radius: 1e9, ..s }),
            badge("New").style(|s, _, _| BadgeStyle { radius: 1e9, ..s }),
            checkbox("", signal(true)).style(|s, _, _, _| CheckStyle { radius: 1e9, ..s }),
        ))
    });
    for (w, h, radius) in boxes(&ui) {
        assert!(radius <= w.min(h) * 0.5, "{w} x {h}, radius {radius}");
    }
}
