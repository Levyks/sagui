//! Every control, on a few pages, with the theme, accent, mode and density
//! switched live. Run with `cargo run -p sagui --features icons --example gallery`.
//!
//! `--backend sw|gdi|d2d|wgpu` picks the renderer when it was built in.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sagui::prelude::*;

#[path = "gallery/pages.rs"]
mod pages;
#[cfg(feature = "sw")]
mod support;

pub const PAGES: [&str; 10] = [
    "Actions", "Inputs", "Choices", "Dates", "Data", "Feedback", "Layout", "Drawing", "Overlays",
    "Async",
];
const SIZE: (f64, f64) = (1080., 800.);
const ACCENTS: [(&str, Option<Accent>); 4] = [
    ("Default accent", None),
    ("Blue", Some(Accent::Blue)),
    ("Green", Some(Accent::Green)),
    ("Orange", Some(Accent::Orange)),
];

/// What the header switches. The theme is built from it, so every window
/// restyles without rebuilding.
#[derive(Clone, Copy)]
pub struct Look {
    windows: RwSignal<bool>,
    /// An index into [`ACCENTS`].
    accent: RwSignal<usize>,
    mode: RwSignal<ThemeMode>,
    density: RwSignal<Density>,
}

impl Look {
    fn new(mode: ThemeMode) -> Self {
        Self {
            windows: signal(false),
            accent: signal(0),
            mode: signal(mode),
            density: signal(Density::Comfortable),
        }
    }

    /// Light or dark is `App::theme_mode`'s business.
    fn theme(self) -> Theme {
        let theme = if self.windows.get() {
            Theme::windows()
        } else {
            Theme::sagui()
        };
        let theme = match ACCENTS[self.accent.get()].1 {
            Some(accent) => theme.accent(accent),
            None => theme,
        };
        theme.density(self.density.get())
    }
}

fn heading() -> impl View {
    text("sagui gallery").heading()
}

/// Theme, accent, mode and density.
fn switches(look: Look) -> (impl View, impl View, impl View, impl View) {
    let theme = segmented([false, true], look.windows)
        .label(|w| if *w { "Windows" } else { "Sagui" })
        .accessible_label("Theme");
    let accent = select(signal((0..ACCENTS.len()).collect()), |i| *i)
        .format_label(|i| ACCENTS[*i].0.to_owned())
        .selected(Binding::new(
            move || Some(look.accent.get()),
            move |i: Option<usize>| look.accent.set(i.unwrap_or(0)),
        ))
        .accessible_label("Accent")
        .width(150.0);
    let mode = segmented(
        [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark],
        look.mode,
    )
    .label(|m| match m {
        ThemeMode::System => "System",
        ThemeMode::Light => "Light",
        ThemeMode::Dark => "Dark",
    })
    .accessible_label("Mode");
    let density = segmented(
        [Density::Compact, Density::Comfortable, Density::Touch],
        look.density,
    )
    .label(|d| match d {
        Density::Compact => "Compact",
        Density::Comfortable => "Comfortable",
        Density::Touch => "Touch",
        _ => "?",
    })
    .accessible_label("Density");
    (theme, accent, mode, density)
}

fn header(look: Look, search: RwSignal<bool>) -> impl View {
    let exit = MenuItem::action("Exit", |cx| cx.close_window());
    let menu = menu_bar(vec![
        (
            "File",
            vec![
                MenuItem::action("Search commands", move |_| search.set(true)),
                MenuItem::separator(),
                exit,
            ],
        ),
        (
            "View",
            vec![
                MenuItem::action("Light", move |_| look.mode.set(ThemeMode::Light)),
                MenuItem::action("Dark", move |_| look.mode.set(ThemeMode::Dark)),
                MenuItem::action("Follow the system", move |_| {
                    look.mode.set(ThemeMode::System)
                }),
            ],
        ),
    ]);
    // In a narrow window the switches wrap under one another.
    let narrow = move || {
        let (theme, accent, mode, density) = switches(look);
        wrap_panel((heading(), theme, accent, mode, density))
            .spacing(8.0)
            .padding(Insets::new(12.0, 8.0, 12.0, 8.0))
    };
    let wide = move || {
        let (theme, accent, mode, density) = switches(look);
        row![heading(), spacer(), theme, accent, mode, density]
            .gap(8)
            .align(Alignment::Center)
            .padding(Insets::new(12.0, 8.0, 12.0, 8.0))
    };
    let switches = breakpoints(narrow).at(960.0, wide);
    col![menu, switches].stretch()
}

fn gallery(look: Look, page: RwSignal<usize>) -> impl View {
    let toasts = toasts();
    let search = signal(false);
    let go =
        move |index: usize| action(format!("Go to {}", PAGES[index])).run(move || page.set(index));
    toast_host(
        toasts,
        col![
            header(look, search),
            hseparator().line_margin(0.0),
            pages::navigation(page, toasts, search).flex(1),
            command_palette()
                .group("Pages", (0..PAGES.len()).map(go))
                .group(
                    "Appearance",
                    [
                        action("Light mode").run(move || look.mode.set(ThemeMode::Light)),
                        action("Dark mode").run(move || look.mode.set(ThemeMode::Dark)),
                    ]
                )
                .results("Meters", |typed| {
                    ["HX-10421", "HX-10422", "HX-10423", "HX-10424", "HX-10425"]
                        .into_iter()
                        .filter(|serial| !typed.is_empty() && search::matches_words(serial, typed))
                        .map(|serial| {
                            palette_item(action(serial))
                                .description("Meter in the south cabinet")
                                .trailing("Online")
                        })
                        .collect::<Vec<_>>()
                })
                .group_limit(4)
                .shortcut(KeyChord::ctrl(Key::Char('k')))
                .open(search),
        ]
        .stretch(),
    )
}

/// The value after `name` on the command line.
fn argument(name: &str) -> Option<String> {
    let mut args = std::env::args();
    args.find(|a| a == name)?;
    args.next()
}

fn backend() -> RenderBackend {
    let default = || RenderBackend::default_backend().expect("no render backend enabled");
    match argument("--backend").as_deref() {
        #[cfg(feature = "sw")]
        Some("sw" | "software") => RenderBackend::Software,
        #[cfg(all(feature = "gdi", windows))]
        Some("gdi") => RenderBackend::Gdi,
        #[cfg(all(feature = "d2d", windows))]
        Some("d2d" | "direct2d") => RenderBackend::Direct2D,
        #[cfg(feature = "wgpu")]
        Some("wgpu" | "gpu") => RenderBackend::Wgpu,
        Some(other) => {
            eprintln!("Backend '{other}' is not in this build; using the default.");
            default()
        }
        None => default(),
    }
}

fn main() {
    // `--snapshot out.png --page 4 [--dark]` draws one page without a window.
    let first = argument("--page").and_then(|p| p.parse().ok()).unwrap_or(0);
    #[cfg(feature = "sw")]
    if support::capture_if_requested(SIZE.0, SIZE.1, || {
        let dark = std::env::args().any(|a| a == "--dark");
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        gallery(Look::new(mode), signal(first))
    }) {
        return;
    }

    let look = Look::new(ThemeMode::System);
    let backend = backend();
    App::new()
        .title(format!("sagui gallery ({})", backend.name()))
        .size(SIZE.0, SIZE.1)
        .theme(move || look.theme())
        .theme_mode(look.mode)
        .run_with_backend(backend, move || gallery(look, signal(first)));
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn every_page_fits_and_is_named() {
    let page = signal(0);
    let mut ui = sagui::headless::TestApp::builder()
        .size(SIZE.0, SIZE.1)
        .mount(|| gallery(Look::new(ThemeMode::Light), page));
    for index in 0..PAGES.len() {
        page.set(index);
        ui.run_tasks();
        ui.expect_no_overflow();
        ui.assert_accessible();
    }
}
