//! A random walk over a page of many widgets. After every step the frame that
//! redraws only the damage must be, pixel for pixel, the frame drawn whole.
//! A window is only drawn when the tree asks for it, so a change the tree does
//! not report shows up too.
#![cfg(any(
    feature = "sw",
    feature = "wgpu",
    all(windows, any(feature = "gdi", feature = "d2d-offscreen"))
))]

use sagui::core::event::{Event, MouseButton};
use sagui::core::render::{Frame, FrameRenderer, RenderList, TextMeasurer};
use sagui::core::tree::UiTree;
use sagui::prelude::*;
use std::time::Duration;

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }
}

/// Two renderers of a kind: one draws parts, the other the whole frame.
trait Surface: FrameRenderer {
    fn measurer(&self) -> Box<dyn TextMeasurer>;
    fn pixels(&self) -> Vec<u8>;
}

#[cfg(feature = "sw")]
impl Surface for sagui::sw::SoftwareRenderer {
    fn measurer(&self) -> Box<dyn TextMeasurer> {
        Box::new(self.text_measurer())
    }
    fn pixels(&self) -> Vec<u8> {
        let pixels = self.pixmap().pixels().iter();
        pixels
            .flat_map(|p| [p.red(), p.green(), p.blue(), p.alpha()])
            .collect()
    }
}

#[cfg(all(windows, feature = "gdi"))]
impl Surface for sagui::gdi::GdiRenderer {
    fn measurer(&self) -> Box<dyn TextMeasurer> {
        Box::new(self.text_measurer())
    }
    fn pixels(&self) -> Vec<u8> {
        self.pixels_bgra().to_vec()
    }
}

#[cfg(all(windows, feature = "d2d-offscreen"))]
impl Surface for sagui::d2d::D2dRenderer {
    fn measurer(&self) -> Box<dyn TextMeasurer> {
        Box::new(sagui::d2d::D2dTextMeasurer::new())
    }
    fn pixels(&self) -> Vec<u8> {
        self.pixels_bgra()
    }
}

// It draws every frame whole, so this finds changes the tree asks no frame for.
#[cfg(feature = "wgpu")]
impl Surface for sagui::wgpu::WgpuRenderer {
    fn measurer(&self) -> Box<dyn TextMeasurer> {
        Box::new(self.text_measurer())
    }
    fn pixels(&self) -> Vec<u8> {
        self.readback().unwrap()
    }
}

/// What the walk may change from outside the pointer and the keyboard.
#[derive(Clone, Copy)]
struct Model {
    banner: RwSignal<bool>,
    open: RwSignal<bool>,
    dialog: RwSignal<bool>,
    count: RwSignal<u32>,
    busy: RwSignal<bool>,
}

fn page(model: Model) -> impl View {
    let name = signal(String::from("Wolf jagged ff"));
    let on = signal(false);
    let level = signal(30.0);
    let pick = signal(Some(1_u32));
    let tab = signal(0_u32);
    let rows = signal((0..30_u32).collect::<Vec<_>>());
    col![
        row![
            status_dot("Live").success().pulse(true),
            text(move || format!("Count {}", model.count.get())).italic(),
            tooltip(button("Tip"), "Stays a while, ff"),
            button("Ask").on_click(move || model.dialog.set(true)),
            status_dot("Far").pulse(true),
        ]
        .gap(8),
        show(
            move || model.banner.get(),
            info_bar("A banner that moves what is under it")
                .on_close(move || { model.banner.set(false) }),
        ),
        row![
            text_input(name).label("Name").width(150.0),
            select([1_u32, 2, 3, 4], |n| *n)
                .format_label(|n| format!("Choice {n}"))
                .selected(pick)
                .width(120.0),
            checkbox("Check", on),
        ]
        .gap(8),
        row![
            toggle_switch("Switch", on),
            slider(level, 0.0, 100.0).width(140.0),
            progress_bar(move || level.get()).width(80.0),
            show(move || model.busy.get(), progress_ring()),
        ]
        .gap(8),
        segmented([0_u32, 1], tab).format_label(|n| format!("Tab {n}")),
        expander(
            "Details, italic below",
            model.open,
            col![
                label(move || name.get()).italic().font_size(28.0),
                button("Inside"),
            ]
        ),
        scroll_viewer(col![
            shadow_decorator(button("Shadow"))
                .blur(12.0)
                .offset(8.0, 6.0),
            list(rows, |&n| n)
                .format_label(|n| format!("Row {n} jf"))
                .height(120.0),
            label("The end").italic(),
        ])
        .height(110.0),
        dialog(model.dialog, move || {
            col![
                label("A dialog"),
                button("Done").on_click(move || model.dialog.set(false))
            ]
        }),
    ]
    .gap(8)
    .padding(8)
}

fn walk<S: Surface>(kind: &str, seed: u64, scale: f64, make: impl Fn(u32, u32) -> S) {
    let mut random = Random(seed * 7919 + 3);
    let mut size = Size::new(440.0, 420.0);
    let pixels = |v: f64| (v * scale).round() as u32;
    let mut parts = make(pixels(size.width), pixels(size.height));
    let mut whole = make(pixels(size.width), pixels(size.height));
    let mut tree = UiTree::new();
    tree.set_dpi_scale(scale);
    tree.set_text_measurer(parts.measurer());
    let model = Model {
        banner: signal(true),
        open: signal(false),
        dialog: signal(false),
        count: signal(0),
        busy: signal(false),
    };
    let root = tree.mount(|tree| page(model).build(tree));
    tree.set_root(root);
    let mut list = RenderList::new();
    let mut now = Duration::from_millis(100);
    let mut pointer = Point::new(10.0, 10.0);
    let mut log: Vec<String> = Vec::new();
    for step in 0..700 {
        let at = |random: &mut Random| {
            Point::new(
                random.below(size.width as u64) as f64 + 0.3,
                random.below(size.height as u64) as f64 + 0.3,
            )
        };
        let modifiers = Modifiers::empty();
        let button = MouseButton::Left;
        let mut what = format!("{step}: ");
        let mut events = Vec::new();
        let mut resized = step == 0;
        match random.below(16) {
            0..=2 => {
                pointer = at(&mut random);
                events.push(Event::PointerMove {
                    pos: pointer,
                    modifiers,
                });
            }
            3..=5 => {
                pointer = at(&mut random);
                events.push(Event::PointerMove {
                    pos: pointer,
                    modifiers,
                });
                events.push(Event::PointerDown {
                    pos: pointer,
                    button,
                    click_count: 1,
                    modifiers,
                });
                if random.below(4) == 0 {
                    pointer = at(&mut random);
                    events.push(Event::PointerMove {
                        pos: pointer,
                        modifiers,
                    });
                }
                events.push(Event::PointerUp {
                    pos: pointer,
                    button,
                    modifiers,
                });
            }
            6 => events.push(Event::PointerWheel {
                pos: pointer,
                delta_x: 0.0,
                delta_y: [-3.0, -1.0, 1.0, 3.0][random.below(4) as usize],
                modifiers,
            }),
            7 | 8 => {
                let key = [
                    Key::Tab,
                    Key::Tab,
                    Key::Enter,
                    Key::Space,
                    Key::Escape,
                    Key::Down,
                    Key::Up,
                    Key::Left,
                    Key::Right,
                    Key::Backspace,
                ][random.below(10) as usize]
                    .clone();
                events.push(Event::KeyDown {
                    key: key.clone(),
                    modifiers,
                });
                events.push(Event::KeyUp { key, modifiers });
            }
            9 => events.push(Event::TextInput(
                ["a", "jf", "W", " ", "ffff", "gy"][random.below(6) as usize].into(),
            )),
            10 => {
                what += "model ";
                match random.below(6) {
                    0 => model.banner.update(|v| *v = !*v),
                    1 => model.open.update(|v| *v = !*v),
                    2 => model.dialog.set(false),
                    3 => model.busy.update(|v| *v = !*v),
                    _ => model.count.update(|v| *v += 997),
                }
            }
            11 if random.below(4) == 0 => {
                what += "theme ";
                let dark = !tree.theme().dark;
                tree.set_theme(if dark {
                    Theme::sagui().dark()
                } else {
                    Theme::sagui()
                });
            }
            12 if random.below(5) == 0 => {
                size = Size::new(
                    360.0 + random.below(120) as f64,
                    340.0 + random.below(120) as f64,
                );
                what += &format!("resize {size:?} ");
                resized = true;
            }
            13 => {
                what += "hold ";
                events.push(Event::PointerDown {
                    pos: pointer,
                    button,
                    click_count: 1,
                    modifiers,
                });
            }
            _ => what += "wait ",
        }
        for event in events {
            what += &format!("{event:?} ");
            tree.dispatch_event(&event);
        }
        now += Duration::from_millis([4, 16, 60, 250, 700][random.below(5) as usize]);
        what += &format!("at {now:?}");
        log.push(what);
        let animating = tree.tick_animations(now);
        let wanted = resized || animating || tree.is_animating() || tree.needs_redraw();
        tree.layout(size);
        tree.paint(&mut list);
        let (width, height) = (pixels(size.width), pixels(size.height));
        let frame = Frame {
            width,
            height,
            scale,
            clear: tree.theme().colors.window,
            damage: tree.pending_damage(),
            list: &list,
        };
        let drawn = wanted || tree.needs_redraw();
        if drawn {
            parts.render(frame).unwrap();
            tree.take_dirty_region();
            tree.finish_frame(Default::default());
        }
        whole
            .render(Frame {
                damage: None,
                ..frame
            })
            .unwrap();
        let (got, expected) = (parts.pixels(), whole.pixels());
        if got != expected {
            let differing = got
                .chunks(4)
                .zip(expected.chunks(4))
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| (i as u32 % width, i as u32 / width));
            let area = differing.fold((width, height, 0, 0), |a, (x, y)| {
                (a.0.min(x), a.1.min(y), a.2.max(x), a.3.max(y))
            });
            let recent = log[log.len().saturating_sub(5)..].join("\n");
            panic!(
                "{kind} seed {seed} at {scale}: pixels {area:?} differ, damage {:?}, \
                 drawn {drawn}\n{recent}",
                frame.damage
            );
        }
    }
}

const SEEDS: [(u64, f64); 6] = [(1, 1.0), (2, 1.25), (3, 1.5), (4, 1.0), (5, 1.75), (6, 2.0)];

#[cfg(feature = "sw")]
#[test]
fn software() {
    for (seed, scale) in SEEDS {
        walk("software", seed, scale, |_, _| {
            sagui::sw::SoftwareRenderer::default()
        });
    }
}

#[cfg(all(windows, feature = "gdi"))]
#[test]
fn gdi() {
    for (seed, scale) in SEEDS {
        walk("gdi", seed, scale, |_, _| sagui::gdi::GdiRenderer::new());
    }
}

#[cfg(all(windows, feature = "d2d-offscreen"))]
#[test]
fn direct2d() {
    for (seed, scale) in SEEDS {
        walk("direct2d", seed, scale, |w, h| {
            sagui::d2d::D2dRenderer::offscreen(w, h, None).unwrap()
        });
    }
}

#[cfg(feature = "wgpu")]
#[test]
fn wgpu() {
    for (seed, scale) in SEEDS {
        walk("wgpu", seed, scale, |w, h| {
            sagui::wgpu::WgpuRenderer::new_headless(w, h).unwrap()
        });
    }
}
