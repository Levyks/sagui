//! Packs a display list into the words that `Painter.java` replays on a Canvas, so
//! that a frame crosses into Java once. Everything is in physical pixels.
//!
//! Every item is four bytes, in the processor's order. The numbers of the commands
//! are repeated in `Painter.java`; [`FORMAT`] changes whenever their meaning does.

use crate::text::SharedText;
use sagui_core::color::{Brush, Color, GradientStop, StrokeLineCap, StrokeLineJoin, StrokeStyle};
use sagui_core::geometry::{Point, Rect, RoundedRect};
use sagui_core::render::{FillRule, ImageData, PathGeometry, PathOp, RenderCommand, RenderList};
use sagui_core::tree::Overscroll;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

/// Checked by the Java side when it starts.
pub const FORMAT: i32 = 2;

/// How much longer the content gets at most.
const STRETCH: f64 = 0.14;

mod op {
    pub const END: i32 = 0;
    pub const CLIP: i32 = 1;
    pub const POP: i32 = 2;
    pub const FILL_BOX: i32 = 3;
    pub const STROKE_BOX: i32 = 4;
    pub const LINE: i32 = 5;
    pub const FILL_CIRCLE: i32 = 6;
    pub const STROKE_CIRCLE: i32 = 7;
    pub const FILL_PATH: i32 = 8;
    pub const STROKE_PATH: i32 = 9;
    pub const IMAGE: i32 = 10;
    pub const TEXT: i32 = 11;
    pub const DEFINE_IMAGE: i32 = 12;
    pub const DROP_IMAGE: i32 = 13;
    pub const STRETCH: i32 = 14;
}

struct Picture {
    id: i32,
    /// Keeps the address, and so the key, from being used again.
    pixels: Arc<[u8]>,
}

pub struct Encoder {
    words: Vec<u32>,
    scale: f64,
    text: SharedText,
    pictures: HashMap<(usize, u32, u32), Picture>,
    next_picture: i32,
    /// Until the clip of what scrolls is found.
    pull: Option<Overscroll>,
}

impl Encoder {
    pub fn new(text: SharedText) -> Self {
        Self {
            words: Vec::new(),
            scale: 1.0,
            text,
            pictures: HashMap::new(),
            next_picture: 0,
            pull: None,
        }
    }

    /// Forgets which images the Java side holds, for a new one that holds none.
    pub fn reset(&mut self) {
        self.pictures.clear();
    }

    /// The frame, valid until the next call. What scrolls in `pull` is drawn stretched.
    pub fn encode(&mut self, list: &RenderList, scale: f64, pull: Option<Overscroll>) -> &[u32] {
        self.words.clear();
        self.pull = pull;
        self.scale = scale;
        for command in list.commands() {
            self.command(command);
        }
        // Images nothing else holds will not be drawn again.
        let words = &mut self.words;
        self.pictures.retain(|_, picture| {
            let kept = Arc::strong_count(&picture.pixels) > 1;
            if !kept {
                words.extend([op::DROP_IMAGE as u32, picture.id as u32]);
            }
            kept
        });
        self.int(op::END);
        &self.words
    }

    fn int(&mut self, value: i32) {
        self.words.push(value as u32);
    }

    /// A length or position in DIPs.
    fn dip(&mut self, value: f64) {
        self.raw(value * self.scale);
    }

    fn raw(&mut self, value: f64) {
        self.words.push((value as f32).to_bits());
    }

    fn point(&mut self, point: Point) {
        self.dip(point.x);
        self.dip(point.y);
    }

    fn rect(&mut self, rect: Rect) {
        for edge in [rect.x0, rect.y0, rect.x1, rect.y1] {
            self.dip(edge);
        }
    }

    fn color(&mut self, c: Color) {
        self.words.push(u32::from_be_bytes([c.a, c.r, c.g, c.b]));
    }

    fn stops(&mut self, stops: &[GradientStop]) {
        self.int(stops.len() as i32);
        for stop in stops {
            self.raw(stop.offset.clamp(0.0, 1.0).into());
        }
        for stop in stops {
            self.color(stop.color);
        }
    }

    fn brush(&mut self, brush: &Brush) {
        // handles every Brush
        match brush {
            // Android's gradients need two colours.
            Brush::LinearGradient(g) if g.stops.len() > 1 => {
                self.int(1);
                self.point(g.start);
                self.point(g.end);
                self.stops(&g.stops);
            }
            Brush::RadialGradient(g) if g.stops.len() > 1 => {
                self.int(2);
                self.point(g.center);
                self.raw((g.radius * self.scale).max(1.0));
                self.stops(&g.stops);
            }
            Brush::Solid(_) | Brush::LinearGradient(_) | Brush::RadialGradient(_) | _ => {
                self.int(0);
                self.color(brush.primary_color());
            }
        }
    }

    /// At least one pixel wide.
    fn width(&self, dips: f64) -> f64 {
        (dips * self.scale).max(1.0)
    }

    fn fill_box(&mut self, rect: RoundedRect, brush: &Brush) {
        let bounds = rect.rect();
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return;
        }
        self.int(op::FILL_BOX);
        self.rect(bounds);
        self.dip(rect.radii().top_left);
        self.brush(brush);
    }

    /// Rectangle strokes occupy the inside of their bounds.
    fn stroke_box(&mut self, rect: RoundedRect, brush: &Brush, width: f64) {
        let bounds = rect.rect();
        if width <= 0.0 || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return;
        }
        let px = self.width(width);
        let width = px / self.scale;
        if bounds.width().min(bounds.height()) <= width * 2.0 {
            return self.fill_box(rect, brush);
        }
        self.int(op::STROKE_BOX);
        self.rect(bounds.inset(-width * 0.5));
        self.dip((rect.radii().top_left - width * 0.5).max(0.0));
        self.raw(px);
        self.brush(brush);
    }

    fn path(&mut self, path: &PathGeometry) {
        self.int(i32::from(path.fill_rule == FillRule::EvenOdd));
        self.int(path.ops.len() as i32);
        for op in &path.ops {
            // handles every PathOp
            match *op {
                PathOp::MoveTo(p) => {
                    self.int(0);
                    self.point(p);
                }
                PathOp::LineTo(p) => {
                    self.int(1);
                    self.point(p);
                }
                PathOp::QuadTo(a, p) => {
                    self.int(2);
                    self.point(a);
                    self.point(p);
                }
                PathOp::CubicTo(a, b, p) => {
                    self.int(3);
                    self.point(a);
                    self.point(b);
                    self.point(p);
                }
                PathOp::Close => self.int(4),
                _ => {
                    debug_assert!(false, "a new PathOp is not handled here");
                    // Drawn as a close: the count is already written.
                    self.int(4);
                }
            }
        }
    }

    fn style(&mut self, style: &StrokeStyle) {
        self.raw(self.width(style.width));
        self.int(match style.cap {
            StrokeLineCap::Flat => 0,
            StrokeLineCap::Round => 1,
            StrokeLineCap::Square => 2,
        });
        self.int(match style.join {
            StrokeLineJoin::Miter => 0,
            StrokeLineJoin::Round => 1,
            StrokeLineJoin::Bevel => 2,
        });
        // An odd pattern is repeated once to make it even, which Android needs.
        let dashes = &style.dash_pattern;
        let repeat = 1 + dashes.len() % 2;
        self.int((dashes.len() * repeat) as i32);
        for dash in std::iter::repeat_n(dashes, repeat).flatten() {
            self.raw((dash * self.scale).max(0.5));
        }
    }

    fn image(&mut self, rect: Rect, image: &ImageData) {
        let Some(pixels) = image.pixels().filter(|pixels| !pixels.is_empty()) else {
            return;
        };
        let key = (pixels.as_ptr() as usize, image.width, image.height);
        let id = match self.pictures.entry(key) {
            Entry::Occupied(found) => found.get().id,
            Entry::Vacant(slot) => {
                let id = self.next_picture;
                self.next_picture += 1;
                slot.insert(Picture {
                    id,
                    pixels: image.rgba.clone(),
                });
                self.words.extend([
                    op::DEFINE_IMAGE as u32,
                    id as u32,
                    image.width,
                    image.height,
                ]);
                self.words.extend(pixels.as_chunks::<4>().0.iter().map(|p| {
                    let a = u32::from(p[3]);
                    let mul = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
                    u32::from_ne_bytes([mul(p[0]), mul(p[1]), mul(p[2]), p[3]])
                }));
                id
            }
        };
        self.int(op::IMAGE);
        self.int(id);
        self.rect(rect);
    }

    /// After a clip, which its end undoes.
    fn stretch(&mut self, pull: Overscroll) {
        let view = pull.viewport;
        // Approaches a limit, as pulling gets harder.
        let grown = |pull: f64, room: f64| {
            1.0 + STRETCH * (1.0 - (-pull.abs() / room.max(1.0) * 2.5).exp())
        };
        let at = |pull: f64, start: f64, end: f64| if pull > 0.0 { start } else { end };
        self.int(op::STRETCH);
        self.raw(grown(pull.x, view.width()));
        self.raw(grown(pull.y, view.height()));
        self.dip(at(pull.x, view.x0, view.x1));
        self.dip(at(pull.y, view.y0, view.y1));
    }

    fn command(&mut self, command: &RenderCommand) {
        // handles every RenderCommand
        match command {
            RenderCommand::PushClip(rect) => {
                self.int(op::CLIP);
                // Grown to whole pixels.
                let s = self.scale;
                self.raw((rect.x0 * s).floor());
                self.raw((rect.y0 * s).floor());
                self.raw((rect.x1 * s).ceil());
                self.raw((rect.y1 * s).ceil());
                let same = |view: Rect| {
                    let off = |a: f64, b: f64| (a - b).abs() > 1.0;
                    !(off(view.x0, rect.x0)
                        || off(view.y0, rect.y0)
                        || off(view.x1, rect.x1)
                        || off(view.y1, rect.y1))
                };
                if let Some(pull) = self.pull.take_if(|pull| same(pull.viewport)) {
                    self.stretch(pull);
                }
            }
            RenderCommand::PopClip => self.int(op::POP),
            RenderCommand::FillRect { rect, brush } => {
                self.fill_box(RoundedRect::from_rect(*rect, 0.0), brush)
            }
            RenderCommand::FillRoundedRect { rect, brush } => self.fill_box(*rect, brush),
            RenderCommand::StrokeRect { rect, brush, width } => {
                self.stroke_box(RoundedRect::from_rect(*rect, 0.0), brush, *width)
            }
            RenderCommand::StrokeRoundedRect { rect, brush, width } => {
                self.stroke_box(*rect, brush, *width)
            }
            RenderCommand::DrawLine {
                p0,
                p1,
                color,
                width,
            } => {
                self.int(op::LINE);
                self.point(*p0);
                self.point(*p1);
                self.raw(self.width(*width));
                self.color(*color);
            }
            RenderCommand::FillCircle {
                center,
                radius,
                color,
            } => {
                self.int(op::FILL_CIRCLE);
                self.point(*center);
                self.dip(radius.max(0.0));
                self.color(*color);
            }
            RenderCommand::StrokeCircle {
                center,
                radius,
                color,
                width,
            } => {
                self.int(op::STROKE_CIRCLE);
                self.point(*center);
                self.dip(radius.max(0.0));
                self.raw(self.width(*width));
                self.color(*color);
            }
            RenderCommand::FillPath { path, brush } => {
                self.int(op::FILL_PATH);
                self.brush(brush);
                self.path(path);
            }
            RenderCommand::StrokePath { path, brush, style } => {
                self.int(op::STROKE_PATH);
                self.brush(brush);
                self.style(style);
                self.path(path);
            }
            RenderCommand::DrawImage { rect, image } => self.image(*rect, image),
            RenderCommand::DrawText {
                text,
                origin,
                font_size,
                font,
                color,
            } => {
                if text.is_empty() {
                    return;
                }
                let (id, px, ascent) = self.text.resolve(font, *font_size, self.scale);
                self.int(op::TEXT);
                self.dip(origin.x);
                // A baseline between two pixels blurs the whole line.
                self.raw((origin.y * self.scale + ascent).round());
                self.words.extend([id, px.to_bits()]);
                self.color(*color);
                let at = self.words.len();
                self.int(0);
                // Two characters to a word, the first in the lower half.
                let mut units = text.encode_utf16();
                let mut count = 0;
                while let Some(first) = units.next() {
                    let second = units.next();
                    count += 1 + u32::from(second.is_some());
                    self.words
                        .push(u32::from(first) | u32::from(second.unwrap_or(0)) << 16);
                }
                self.words[at] = count;
            }
            // Commands are added in sagui-core before a renderer knows them.
            _ => crate::warn("this drawing command is not supported on Android"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeFonts;
    use sagui_core::style::FontSpec;

    fn encode(commands: Vec<RenderCommand>, scale: f64) -> Vec<u32> {
        let mut list = RenderList::new();
        commands.into_iter().for_each(|command| list.push(command));
        Encoder::new(SharedText::new(FakeFonts))
            .encode(&list, scale, None)
            .to_vec()
    }

    fn f(value: f32) -> u32 {
        value.to_bits()
    }

    #[test]
    fn a_stroke_stays_inside_its_box_in_pixels() {
        let words = encode(
            vec![RenderCommand::StrokeRect {
                rect: Rect::new(10.0, 10.0, 30.0, 20.0),
                brush: Color::rgba(1, 2, 3, 4).into(),
                width: 1.0,
            }],
            2.0,
        );
        // Two pixels wide, with its middle one pixel in.
        let expected = [4, f(21.0), f(21.0), f(59.0), f(39.0), f(0.0), f(2.0), 0];
        assert_eq!(words[..8], expected);
        assert_eq!(words[8..], [0x0401_0203, 0]);
    }

    #[test]
    fn text_is_utf16_on_a_whole_pixel() {
        let words = encode(
            vec![RenderCommand::DrawText {
                text: "a😀".into(),
                origin: Point::new(1.0, 1.2),
                font_size: 10.0,
                font: FontSpec::default(),
                color: Color::rgba(0, 0, 0, 255),
            }],
            2.0,
        );
        // The ascent of the fake font is 0.8 of its size: 2.4 + 16 is 18.4.
        let expected = [11, f(2.0), f(18.0), 0, f(20.0), 0xff00_0000, 3];
        assert_eq!(words[..7], expected);
        let units: Vec<u16> = "a😀".encode_utf16().collect();
        assert_eq!(words[7], u32::from(units[0]) | u32::from(units[1]) << 16);
        assert_eq!(words[8..], [u32::from(units[2]), 0]);
    }

    #[test]
    fn an_image_is_sent_once_and_dropped_with_its_last_owner() {
        let image = ImageData::from_rgba(1, 1, vec![255, 0, 100, 128]);
        let rect = Rect::new(0.0, 0.0, 1.0, 1.0);
        let mut list = RenderList::new();
        list.push(RenderCommand::DrawImage { rect, image });
        let mut encoder = Encoder::new(SharedText::new(FakeFonts));
        let first = encoder.encode(&list, 1.0, None).to_vec();
        // Premultiplied.
        let pixel = u32::from_ne_bytes([128, 0, 50, 128]);
        assert_eq!(first[..5], [12, 0, 1, 1, pixel]);
        assert_eq!(encoder.encode(&list, 1.0, None)[0], 10);
        list.clear();
        assert_eq!(encoder.encode(&list, 1.0, None), [13, 0, 0]);
        assert_eq!(encoder.encode(&list, 1.0, None), [0]);
    }

    #[test]
    fn an_odd_dash_pattern_is_made_even() {
        let words = encode(
            vec![RenderCommand::StrokePath {
                path: PathGeometry::new().move_to(Point::ORIGIN),
                brush: Color::WHITE.into(),
                style: StrokeStyle::dashed(1.0, vec![2.0, 3.0, 4.0]),
            }],
            1.0,
        );
        assert_eq!(words[6], 6);
        assert_eq!(words[7..10], words[10..13]);
    }
}
