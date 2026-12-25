//! Check damage using the actual tree and a fresh full software replay as the oracle.
#![cfg(feature = "sw")]

use sagui::{
    core::{
        event::Event,
        render::{Frame, FrameError, FrameRenderer, RenderList},
        tree::UiTree,
    },
    prelude::*,
    sw::SoftwareRenderer,
};

struct Surface {
    tree: UiTree,
    pixels: SoftwareRenderer,
    list: RenderList,
    viewport: Size,
    renderer: fn() -> SoftwareRenderer,
}

impl Surface {
    fn new(content: impl View) -> Self {
        Self::with_renderer(content, || SoftwareRenderer::new(None))
    }
    fn with_renderer(content: impl View, renderer: fn() -> SoftwareRenderer) -> Self {
        let mut tree = UiTree::new();
        let pixels = renderer();
        tree.set_text_measurer(pixels.text_measurer());
        let root = content.build(&mut tree);
        tree.set_root(root);
        Self {
            tree,
            pixels,
            list: RenderList::new(),
            viewport: Size::new(360., 200.),
            renderer,
        }
    }
    fn record(&mut self) {
        self.tree.layout(self.viewport);
        self.tree.paint(&mut self.list);
    }
    fn present(&mut self) {
        self.submit(|| Ok(())).unwrap();
    }

    fn submit(
        &mut self,
        present: impl FnOnce() -> Result<(), FrameError>,
    ) -> Result<(), FrameError> {
        let scale = self.tree.dpi_scale();
        let frame = Frame {
            width: (self.viewport.width * scale).round() as u32,
            height: (self.viewport.height * scale).round() as u32,
            scale,
            clear: self.tree.theme().colors.window,
            damage: self.tree.pending_damage(),
            list: &self.list,
        };
        self.pixels.render(frame)?;
        present()?;
        let mut reference = (self.renderer)();
        reference
            .render(Frame {
                damage: None,
                ..frame
            })
            .unwrap();
        let left = self.pixels.pixmap().pixels();
        let right = reference.pixmap().pixels();
        if let Some(i) = left.iter().zip(right).position(|(a, b)| a != b) {
            panic!(
                "ink mismatch at ({},{}), damage {:?}: {:?} vs {:?}",
                i % frame.width as usize,
                i / frame.width as usize,
                frame.damage,
                left[i],
                right[i]
            );
        }
        assert_eq!(self.tree.take_dirty_region(), frame.damage);
        self.tree.finish_frame(Default::default());
        Ok(())
    }
    fn refresh(&mut self) {
        self.record();
        self.present();
    }
}

fn shadow() -> impl View {
    shadow_decorator(button("OK"))
        .blur(34.)
        .offset(38., 20.)
        .frame_size(80., 40.)
}

#[test]
fn old_and_new_shadow_ink_remains_dirty_through_failed_submission() {
    let x = signal(12.);
    let mut surface = Surface::new(col![shadow().margin(move || Insets::new(
        x.get(),
        20.,
        0.,
        0.
    ))]);
    surface.refresh();
    x.set(165.);
    surface.record();
    let damage = surface
        .tree
        .pending_damage()
        .expect("moving a small control should stay incremental");
    assert!(damage.contains(Point::new(12., 20.)));
    assert!(damage.contains(Point::new(165. + 80. + 38. + 16., 20. + 40. + 20.)));
    let failed = surface.submit(|| Err(FrameError::Retry("surface unavailable")));
    assert!(failed.unwrap_err().is_retryable());
    assert_eq!(surface.tree.performance_stats().frame_count, 1);
    assert_eq!(surface.tree.pending_damage(), Some(damage));
    surface.present();
    assert_eq!(surface.tree.performance_stats().frame_count, 2);
    assert_eq!(surface.tree.pending_damage(), None);
}

#[test]
fn removing_or_hiding_a_branch_erases_ink_outside_its_layout_bounds() {
    let visible = signal(true);
    let mounted = signal(true);
    let mut surface = Surface::new(col![show(visible, when(mounted, shadow))].padding(20));
    surface.refresh();
    visible.set(false);
    surface.refresh();
    visible.set(true);
    surface.refresh();
    mounted.set(false);
    surface.refresh();
}

#[test]
fn focus_rings_and_scroll_match_full_replay_across_theme_size_and_scale() {
    let mut surface = Surface::new(
        col![
            button("First"),
            button("Next"),
            scroll(col![shadow(), label("body").frame_height(400)]).height(70.),
        ]
        .gap(10)
        .padding(10),
    );
    surface.refresh();
    for _ in 0..2 {
        surface.tree.dispatch_event(&Event::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers::empty(),
        });
        surface.record();
        let focused = surface
            .tree
            .bounds(surface.tree.focused().unwrap())
            .unwrap();
        let dirty = surface
            .tree
            .pending_damage()
            .expect("focus should be incremental");
        assert!(dirty.contains(Point::new(focused.x0 - 2., focused.y0 - 2.)));
        surface.present();
    }
    surface.tree.dispatch_event(&Event::PointerWheel {
        pos: Point::new(35., 127.),
        delta_x: 0.,
        delta_y: -1.,
        modifiers: Modifiers::empty(),
    });
    surface.refresh();
    surface.tree.set_theme(Theme::sagui().dark());
    surface.record();
    assert_eq!(surface.tree.pending_damage(), None);
    surface.present();
    surface.tree.set_dpi_scale(1.25);
    surface.refresh();
    surface.viewport = Size::new(324., 218.);
    surface.refresh();
}

#[test]
fn changing_clip_or_visibility_retains_the_whole_shadow() {
    let clip = signal(false);
    let visible = signal(true);
    let mut surface =
        Surface::new(col![col![shadow()].clip_to_bounds(clip).visible(visible)].padding(20));
    surface.refresh();
    clip.set(true);
    surface.refresh();
    clip.set(false);
    surface.refresh();
    visible.set(false);
    surface.refresh();
    visible.set(true);
    surface.refresh();
}

/// A slanted letter reaches past its advance; a repaint must still erase it.
#[test]
fn italic_text_leaves_nothing_behind() {
    let text = signal(String::from("Wolf"));
    let mut surface = Surface::with_renderer(
        col![
            row![label(move || text.get()).font_size(72).italic()],
            row![text_block(move || text.get()).font_size(56).italic()],
        ]
        .padding(10),
        SoftwareRenderer::default,
    );
    surface.refresh();
    for next in ["Waff", "l", "Half", "", "jj", "ff"] {
        text.set(next.into());
        surface.refresh();
    }
}

#[test]
fn text_in_borrowed_faces_leaves_nothing_behind() {
    for scale in [1.0, 1.25, 1.5] {
        let text = signal("设置取消确定".to_owned());
        let mut surface = Surface::with_renderer(
            col![
                label(move || text.get()).bold(),
                text_input(text).label("姓名"),
                button(move || text.get())
            ],
            SoftwareRenderer::default,
        );
        surface.tree.set_dpi_scale(scale);
        surface.record();
        surface.present();
        for next in ["ぽ鬱설뷁", "ที่ผู้ฐู 😀🚀", "a", "直角骨"] {
            text.set(next.to_owned());
            surface.record();
            surface.present();
        }
    }
}

/// Moves the pointer over rows, headers, boxes and out, comparing every
/// partial frame with a full one.
fn wander(mut surface: Surface, seed: u64) {
    surface.viewport = Size::new(360., 200.);
    surface.refresh();
    surface.refresh();
    let mut state = seed;
    let mut below = |n: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) % n
    };
    for _ in 0..200 {
        let pos = Point::new(below(380) as f64 - 10.3, below(220) as f64 - 10.3);
        surface.tree.dispatch_event(&Event::PointerMove {
            pos,
            modifiers: Modifiers::empty(),
        });
        surface.refresh();
    }
}

/// The height of what moving the pointer from one row to the next damages.
fn row_to_row(surface: &mut Surface, x: f64, from: f64, to: f64) -> f64 {
    surface.refresh();
    surface.refresh();
    for y in [from, to] {
        surface.tree.dispatch_event(&Event::PointerMove {
            pos: Point::new(x, y),
            modifiers: Modifiers::empty(),
        });
        surface.record();
        if y == from {
            surface.present();
        }
    }
    let damage = surface.tree.pending_damage().expect("a partial redraw");
    surface.present();
    damage.bounds().height()
}

#[derive(Clone)]
struct Folder {
    name: String,
    children: Vec<Folder>,
}

fn folders(depth: u32, at: u32) -> Vec<Folder> {
    (0..if depth == 0 { 0 } else { 3 })
        .map(|i| Folder {
            name: format!("Folder {at}{i}"),
            children: folders(depth - 1, at * 10 + i),
        })
        .collect()
}

fn folder_tree() -> impl View {
    let items = signal(folders(3, 1));
    let open: std::collections::HashSet<String> = ["Folder 10", "Folder 100", "Folder 11"]
        .map(String::from)
        .into();
    tree(items, |f: &Folder| f.name.clone())
        .children(|f| &f.children)
        .label(|f| &f.name)
        .expanded(signal(open))
        .checkboxes()
        .lines(true)
}

fn people() -> impl View {
    let rows = signal((0..20u32).collect::<Vec<_>>());
    table(rows, |&n| n)
        .columns([
            Column::check(),
            Column::text("Name", |_: &u32| "Someone")
                .width(150.)
                .pin(Side::Left)
                .sort_key(|&n| n),
            Column::text("City", |_: &u32| "Somewhere")
                .width(150.)
                .resizable(true),
            Column::text("Note", |_: &u32| "Something").width(150.),
        ])
        .selected_many(signal(std::collections::HashSet::<u32>::new()))
        .group_by(|&n| format!("Group {}", n / 3))
        .row_lines()
}

fn names() -> impl View {
    let rows = signal((0..20u32).collect::<Vec<_>>());
    list(rows, |&n| n)
        .format_label(|n| format!("Row {n}"))
        .checkboxes()
}

#[test]
fn hovering_a_tree_a_table_and_a_list_matches_full_replay() {
    for scale in [1., 1.25, 1.5] {
        for (seed, surface) in [
            Surface::new(folder_tree()),
            Surface::new(people()),
            Surface::new(names()),
        ]
        .into_iter()
        .enumerate()
        {
            let mut surface = surface;
            surface.tree.set_dpi_scale(scale);
            wander(surface, seed as u64 + 1);
        }
    }
}

#[test]
fn moving_between_rows_damages_only_the_rows() {
    for mut surface in [
        Surface::new(folder_tree()),
        Surface::new(people()),
        Surface::new(names()),
    ] {
        let height = row_to_row(&mut surface, 200., 75., 110.);
        assert!(height < 100., "{height}");
    }
}
