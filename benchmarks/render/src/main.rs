//! See `../README.md`. GDI and software: milliseconds a frame. Direct2D: milliseconds
//! of processor time a frame, without the wait for the screen.
use sagui::core::event::{Event, Modifiers};
use sagui::core::render::{
    Frame, FrameRenderer, RenderCommand, RenderList, Renderer, TextMeasurer,
};
use sagui::core::tree::UiTree;
use sagui::prelude::*;
use std::collections::HashSet;
use std::time::Instant;

const W: f64 = 1920.;
const H: f64 = 1080.;

fn rgb(v: u32) -> Color {
    Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[derive(Clone)]
struct Node {
    id: u32,
    label: String,
    children: Vec<Node>,
}

fn nodes(next: &mut u32, open: &mut HashSet<u32>, depth: usize) -> Vec<Node> {
    (0..[8, 3, 3, 3][depth])
        .map(|_| {
            *next += 1;
            let id = *next;
            let children = if depth < 3 {
                open.insert(id);
                nodes(next, open, depth + 1)
            } else {
                Vec::new()
            };
            let label = format!("Device configuration {id}");
            Node {
                id,
                label,
                children,
            }
        })
        .collect()
}

#[derive(Clone)]
struct Item {
    id: u32,
    name: String,
}

fn items() -> Vec<Item> {
    (0..200)
        .map(|id| Item {
            id,
            name: format!("Meter {id:05}"),
        })
        .collect()
}

fn tree_page(tree_: &mut UiTree) -> sagui::core::id::NodeId {
    let mut open = HashSet::new();
    let data = nodes(&mut 0, &mut open, 0);
    let view = tree(signal(data), |n: &Node| n.id)
        .children(|n: &Node| &n.children)
        .label(|n: &Node| &n.label)
        .expanded(signal(open));
    #[cfg(not(feature = "v041"))]
    let view = view
        .icon(|_| {
            Some(sagui::core::render::Icon::from_data(&[
                0, 40, 60, 1, 200, 60, 1, 200, 180, 1, 40, 180, 4,
            ]))
        })
        .lines(true);
    #[cfg(feature = "v041")]
    let view = view.row(|row| {
        let folder = glyph(sagui::widgets::glyph::GlyphKind::Folder);
        row![folder, text(row.label)]
            .gap(6)
            .align(Alignment::Center)
    });
    view.flex(1).build(tree_)
}

fn table_page(tree: &mut UiTree) -> sagui::core::id::NodeId {
    #[cfg(not(feature = "v041"))]
    let view = {
        const CHECK: sagui::core::render::Icon =
            sagui::core::render::Icon::from_data(&[0, 40, 125, 1, 95, 180, 1, 200, 65]);
        table(signal(items()), |r: &Item| r.id).columns([
            Column::view("", |_| icon(CHECK)).width(40),
            Column::text("Name", |r: &Item| &r.name).flex(1),
            Column::text("Status", |_: &Item| "Online").width(160),
        ])
    };
    #[cfg(feature = "v041")]
    let view = table(signal(items()), |r: &Item| r.id)
        .column_view("", |_: &Item| {
            glyph(sagui::widgets::glyph::GlyphKind::Check)
        })
        .column_width(40)
        .column_text("Name", |r| &r.name)
        .column_text("Status", |_| "Online")
        .column_width(160);
    view.flex(1).build(tree)
}

/// Frames of one kind, rendered in turn, each with its damage.
/// What a frame changed.
#[cfg(not(feature = "v041"))]
type Changed = sagui::core::render::Damage;
#[cfg(feature = "v041")]
type Changed = Rect;

type Frames = (&'static str, Vec<(RenderList, Option<Changed>)>);

fn page(build: fn(&mut UiTree) -> sagui::core::id::NodeId, scale: f64) -> Vec<Frames> {
    let mut tree = UiTree::new();
    #[cfg(not(feature = "v041"))]
    tree.set_reduced_motion(true);
    tree.set_dpi_scale(scale);
    let mut measurer = sagui::gdi::GdiTextMeasurer::new();
    measurer.set_dpi_scale(scale);
    tree.set_text_measurer(measurer);
    let root = tree.mount(build);
    tree.set_root(root);
    let step = |tree: &mut UiTree, event: Option<Event>| {
        if let Some(event) = event {
            tree.dispatch_event(&event);
        }
        tree.layout(Size::new(W, H));
        let mut list = RenderList::new();
        tree.paint(&mut list);
        let damage = tree.take_dirty_region();
        tree.finish_frame(Default::default());
        (list, damage)
    };
    let at = |x, y| {
        Some(Event::PointerMove {
            pos: Point::new(x, y),
            modifiers: Modifiers::empty(),
        })
    };
    let wheel = |delta_y| {
        Some(Event::PointerWheel {
            pos: Point::new(400., 400.),
            delta_x: 0.,
            delta_y,
            modifiers: Modifiers::empty(),
        })
    };
    for _ in 0..3 {
        step(&mut tree, None);
    }
    let mut full = step(&mut tree, at(W - 3., H - 3.));
    full.1 = None;
    // Between two rows, so that each frame changes both.
    step(&mut tree, at(400., 113.));
    let one = step(&mut tree, at(400., 145.));
    let other = step(&mut tree, at(400., 113.));
    step(&mut tree, at(W - 3., H - 3.));
    // Whichever sign scrolls down first, then back.
    let mut dy = -90.;
    let mut down = step(&mut tree, wheel(dy));
    if down.0.commands() == full.0.commands() {
        dy = -dy;
        down = step(&mut tree, wheel(dy));
    }
    let up = step(&mut tree, wheel(-dy));
    // A button's worth of the page drawn again, over the panel behind it.
    let small = (
        full.0.commands().to_vec(),
        Changed::from(Rect::new(400., 400., 500., 432.)),
    );
    let mut list = RenderList::new();
    small.0.into_iter().for_each(|command| list.push(command));
    vec![
        ("small", vec![(list, Some(small.1))]),
        ("full", vec![full]),
        ("scroll", vec![down, up]),
        ("hover", vec![one, other]),
    ]
}

fn chart() -> Vec<Frames> {
    let mut list = RenderList::new();
    list.push(RenderCommand::FillRect {
        rect: Rect::new(0., 0., W, H),
        brush: rgb(0xfcfcfd).into(),
    });
    for s in 0..12 {
        let base = H * (0.2 + f64::from(s) * 0.06);
        let point = |k: f64| {
            let y = base + (k * 0.7 + f64::from(s)).sin() * H * 0.12;
            Point::new(k * W / 24., y)
        };
        let mut path = PathGeometry::new()
            .move_to(Point::new(0., H))
            .line_to(point(0.));
        for k in 0..24 {
            let k = f64::from(k);
            path = path.cubic_to(point(k + 0.33), point(k + 0.66), point(k + 1.));
        }
        list.push(RenderCommand::StrokePath {
            path: path.clone(),
            brush: rgb(0x6a48c8).into(),
            style: StrokeStyle::solid(2.),
        });
        list.push(RenderCommand::FillPath {
            path: path.line_to(Point::new(W, H)).close(),
            brush: Color::rgba(106, 40 + s * 15, 200, 60).into(),
        });
    }
    // A small button changes over it.
    let button = |color| {
        let mut out = RenderList::new();
        out.extend_from(&list);
        out.push(RenderCommand::FillRect {
            rect: Rect::new(20., 20., 120., 52.),
            brush: rgb(color).into(),
        });
        (out, Some(Changed::from(Rect::new(20., 20., 120., 52.))))
    };
    let mut full = button(0xeaeaef);
    full.1 = None;
    vec![
        ("full", vec![full]),
        ("small", vec![button(0xdadae2), button(0xeaeaef)]),
    ]
}

/// Processor cycles that the program has used.
fn cycles() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryProcessCycleTime(process: isize, cycles: *mut u64) -> i32;
    }
    let mut cycles = 0;
    // SAFETY: -1 is this process, and the number outlives the call.
    unsafe { QueryProcessCycleTime(-1, &mut cycles) };
    cycles
}

/// How many of them make a millisecond of one busy thread.
fn cycles_per_ms() -> f64 {
    let (start, before) = (Instant::now(), cycles());
    while start.elapsed().as_millis() < 100 {
        std::hint::spin_loop();
    }
    (cycles() - before) as f64 / (start.elapsed().as_secs_f64() * 1e3)
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn main() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_POPUP};
    let args: Vec<String> = std::env::args().collect();
    let filter = args.get(1).map(String::as_str);
    let per_ms = cycles_per_ms();
    let count: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(24);
    for name in ["tree", "table", "chart"] {
        if filter.is_some_and(|f| f != name) {
            continue;
        }
        for (res, scale) in [("1080p", 1.), ("4K", 2.)] {
            let (width, height) = ((W * scale) as u32, (H * scale) as u32);
            let kinds = match name {
                "tree" => page(tree_page, scale),
                "table" => page(table_page, scale),
                _ => chart(),
            };
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: a system window class, never shown.
            let window = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            let mut sw = sagui::sw::SoftwareRenderer::default();
            let mut gdi = sagui::gdi::GdiRenderer::new();
            let mut d2d = sagui::d2d::D2dRenderer::new(window as isize, width, height).unwrap();
            for (kind, frames) in kinds {
                let mut times = [Vec::new(), Vec::new(), Vec::new()];
                for i in 0..count {
                    let (list, damage) = &frames[i % frames.len()];
                    let frame = Frame {
                        width,
                        height,
                        scale,
                        clear: rgb(0xffffff),
                        damage: *damage,
                        list,
                    };
                    for (which, renderer) in [
                        &mut sw as &mut dyn FrameRenderer,
                        &mut gdi as &mut dyn FrameRenderer,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let start = Instant::now();
                        renderer.render(frame).unwrap();
                        times[which].push(start.elapsed().as_secs_f64() * 1e3);
                    }
                    // The end of a frame waits for the screen, so this counts what
                    // all threads of the program do and not the time that passes.
                    let start = cycles();
                    d2d.begin_frame_dirty(width, height, scale, rgb(0xffffff), *damage);
                    d2d.replay(list);
                    d2d.end_frame();
                    times[2].push((cycles() - start) as f64 / per_ms);
                }
                let [sw, gdi, d2d] = times.map(median);
                println!("{name:6} {res:6} {kind:7} gdi {gdi:8.2}  d2d {d2d:8.2}  sw {sw:8.2}");
            }
        }
    }
}
