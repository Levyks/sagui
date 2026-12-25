//! A damaged area drawn again must be, pixel for pixel, what a full redraw
//! draws, whatever is in it, however it is clipped and at any scale.
use sagui_core::{
    color::{Brush, Color, GradientStop, StrokeStyle},
    geometry::{Point, Rect, RoundedRect},
    render::{Damage, ImageData, PathGeometry, RenderCommand as Cmd, RenderList, Renderer},
    style::FontSpec,
};
use sagui_sw::SoftwareRenderer;

const SIDE: f64 = 120.;

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }
    /// Mostly on a tenth of a unit, so that edges fall between pixels.
    fn at(&mut self) -> f64 {
        self.below(1500) as f64 / 10. - 15.
    }
    fn point(&mut self) -> Point {
        Point::new(self.at(), self.at())
    }
    fn rect(&mut self) -> Rect {
        let rect = Rect::from_points(self.point(), self.point());
        // A third of them are as large as windows and panels are.
        if self.below(3) == 0 {
            Rect::new(-4.5, -3., SIDE + 2.5, SIDE + 6.).union(rect)
        } else {
            rect
        }
    }
    fn rounded(&mut self) -> RoundedRect {
        let radius = self.below(300) as f64 / 10.;
        RoundedRect::from_rect(self.rect(), radius)
    }
    fn color(&mut self) -> Color {
        let v = self.below(1 << 24);
        let alpha = if self.below(2) == 0 {
            255
        } else {
            self.below(256) as u8
        };
        Color::rgba((v >> 16) as u8, (v >> 8) as u8, v as u8, alpha)
    }
    fn brush(&mut self) -> Brush {
        let stops = vec![
            GradientStop::new(0.1, self.color()),
            GradientStop::new(0.9, self.color()),
        ];
        match self.below(6) {
            0 => Brush::linear(self.point(), self.point(), stops),
            1 => Brush::radial(self.point(), 5. + self.at().abs(), stops),
            _ => self.color().into(),
        }
    }
    fn path(&mut self) -> PathGeometry {
        let mut path = PathGeometry::new().move_to(self.point());
        for _ in 0..1 + self.below(4) {
            path = match self.below(3) {
                0 => path.line_to(self.point()),
                1 => path.quad_to(self.point(), self.point()),
                _ => path.cubic_to(self.point(), self.point(), self.point()),
            };
        }
        path
    }
    fn command(&mut self) -> Cmd {
        let width = self.below(80) as f64 / 10.;
        match self.below(11) {
            0 => Cmd::FillRect {
                rect: self.rect(),
                brush: self.brush(),
            },
            1 => Cmd::FillRoundedRect {
                rect: self.rounded(),
                brush: self.brush(),
            },
            2 => Cmd::StrokeRect {
                rect: self.rect(),
                brush: self.brush(),
                width,
            },
            3 => Cmd::StrokeRoundedRect {
                rect: self.rounded(),
                brush: self.brush(),
                width,
            },
            4 => Cmd::DrawLine {
                p0: self.point(),
                p1: self.point(),
                color: self.color(),
                width,
            },
            5 => Cmd::FillCircle {
                center: self.point(),
                radius: width * 4.,
                color: self.color(),
            },
            6 => Cmd::StrokeCircle {
                center: self.point(),
                radius: width * 4.,
                color: self.color(),
                width: width / 2.,
            },
            7 => Cmd::FillPath {
                path: self.path(),
                brush: self.brush(),
            },
            8 => Cmd::StrokePath {
                path: self.path(),
                brush: self.brush(),
                style: if self.below(3) == 0 {
                    StrokeStyle::dashed(width, vec![4., 3.])
                } else {
                    StrokeStyle::solid(width)
                },
            },
            9 => {
                let (w, h) = (1 + self.below(9) as u32, 1 + self.below(9) as u32);
                let pixels = (0..w * h * 4)
                    .map(|_| self.below(256) as u8)
                    .collect::<Vec<_>>();
                Cmd::DrawImage {
                    rect: self.rect(),
                    image: ImageData::from_rgba(w, h, pixels),
                }
            }
            _ => Cmd::DrawText {
                text: "Sagui ff 123 gy 日本".into(),
                origin: self.point(),
                font_size: 6. + self.below(30) as f64,
                font: match self.below(2) == 0 {
                    true => FontSpec::default().italic(),
                    false => FontSpec::default(),
                },
                color: self.color(),
            },
        }
    }
    fn scene(&mut self) -> RenderList {
        let mut list = RenderList::new();
        let mut open = 0;
        for _ in 0..1 + self.below(8) {
            match self.below(6) {
                0 => {
                    list.push(Cmd::PushClip(self.rect()));
                    open += 1;
                }
                1 if open > 0 => {
                    list.push(Cmd::PopClip);
                    open -= 1;
                }
                _ => {}
            }
            list.push(self.command());
        }
        for _ in 0..open {
            list.push(Cmd::PopClip);
        }
        list
    }
}

#[test]
fn a_partial_redraw_matches_a_full_one() {
    let mut full = SoftwareRenderer::default();
    let mut partial = SoftwareRenderer::default();
    let clear = Color::rgb(250, 250, 250);
    // The last one is a translucent frame which once could not be cut.
    for seed in (0..1000).chain([1657]) {
        let mut random = Random(seed * 7919 + 1);
        let scale = [1., 1.25, 1.5, 1.75, 2.][random.below(5) as usize];
        let side = (SIDE * scale) as u32;
        let list = random.scene();
        full.begin_frame(side, side, scale, clear);
        full.replay(&list);
        partial.begin_frame(side, side, scale, clear);
        partial.replay(&list);
        // Several in a row, as a pointer moving does.
        for _ in 0..3 {
            let at = random.point();
            let size = (
                1. + random.below(300) as f64 / 10.,
                1. + random.below(200) as f64 / 10.,
            );
            let mut damage = Rect::from_origin_size(at, size);
            // A row, as a hover damages.
            if random.below(3) == 0 {
                (damage.x0, damage.x1) = (-20., SIDE + 20.);
            }
            // Half the time in several places at once.
            let mut parts = Damage::from(damage);
            if random.below(2) == 0 {
                for _ in 0..1 + random.below(4) {
                    let at = random.point();
                    let size = (
                        1. + random.below(300) as f64 / 10.,
                        1. + random.below(200) as f64 / 10.,
                    );
                    parts.add(Rect::from_origin_size(at, size));
                }
            }
            partial.begin_frame_dirty(side, side, scale, clear, Some(parts));
            partial.replay(&list);
            let differs = full
                .pixmap()
                .pixels()
                .iter()
                .zip(partial.pixmap().pixels())
                .position(|(a, b)| a != b);
            if let Some(i) = differs {
                let (x, y) = (i as u32 % side, i as u32 / side);
                panic!(
                    "seed {seed} at {scale}: pixel {x},{y} is {:?}, not {:?}, after {parts:?}\n{:#?}",
                    partial.pixmap().pixels()[i],
                    full.pixmap().pixels()[i],
                    list.commands()
                );
            }
        }
    }
}
