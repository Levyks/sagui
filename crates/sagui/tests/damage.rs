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
    surface.tree.set_theme(Theme::indigo().dark());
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
