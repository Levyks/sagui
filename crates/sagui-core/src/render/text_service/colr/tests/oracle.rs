//! `skrifa` walks the same glyphs of a real Noto Color Emoji and drives the
//! same canvas; the pictures of the two have to agree. No font is committed:
//! name one in `SAGUI_COLR_FONT`, or the test is skipped where none is
//! installed.
use super::super::*;
use skrifa::color::{Brush, ColorGlyphFormat, ColorPainter, ColorStop, CompositeMode};
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId, MetadataProvider};

struct Oracle<'c, 'a, 'f> {
    canvas: &'c mut Canvas<'a>,
    tables: Tables<'f>,
    modes: Vec<u8>,
}

impl Oracle<'_, '_, '_> {
    fn colour(&self, index: u16, alpha: f32) -> [f32; 4] {
        self.tables.colour(index, alpha).expect("a palette entry")
    }

    fn stops(&self, stops: &[ColorStop]) -> Vec<Stop> {
        let stop = |s: &ColorStop| (s.offset, self.colour(s.palette_index, s.alpha));
        stops.iter().map(stop).collect()
    }
}

fn extend(extend: skrifa::color::Extend) -> Extend {
    match extend {
        skrifa::color::Extend::Repeat => Extend::Repeat,
        skrifa::color::Extend::Reflect => Extend::Reflect,
        _ => Extend::Pad,
    }
}

impl ColorPainter for Oracle<'_, '_, '_> {
    fn push_transform(&mut self, t: skrifa::color::Transform) {
        self.canvas
            .push_transform([t.xx, t.yx, t.xy, t.yy, t.dx, t.dy]);
    }

    fn pop_transform(&mut self) {
        self.canvas.pop_transform();
    }

    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        self.canvas.push_clip_glyph(glyph.to_u32() as u16);
    }

    // A clip box only sizes the canvas, as in the walk under test.
    fn push_clip_box(&mut self, _: BoundingBox<f32>) {
        let size = (self.canvas.width, self.canvas.height);
        let all = || Clip {
            mask: vec![255; size.0 * size.1],
            columns: 0..size.0,
            rows: 0..size.1,
        };
        let same = self.canvas.clips.last().map(|clip| Clip {
            mask: clip.mask.clone(),
            columns: clip.columns.clone(),
            rows: clip.rows.clone(),
        });
        self.canvas.clips.push(same.unwrap_or_else(all));
    }

    fn pop_clip(&mut self) {
        self.canvas.pop_clip();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        match brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => {
                let colour = self.colour(palette_index, alpha);
                self.canvas.fill(&Fill::Solid(colour));
            }
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend: e,
            } => {
                let line = [p0.x, p0.y, p1.x, p1.y];
                let stops = self.stops(color_stops);
                self.canvas.fill(&Fill::Linear(line, &stops, extend(e)));
            }
            Brush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend: e,
            } => {
                let circles = [c0.x, c0.y, r0, c1.x, c1.y, r1];
                let stops = self.stops(color_stops);
                self.canvas.fill(&Fill::Radial(circles, &stops, extend(e)));
            }
            Brush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend: e,
            } => {
                // `skrifa` turns the angles clockwise.
                let sweep = [c0.x, c0.y, 360. - start_angle, 360. - end_angle];
                let stops = self.stops(color_stops);
                self.canvas.fill(&Fill::Sweep(sweep, &stops, extend(e)));
            }
        }
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        self.modes.push(mode as u8);
        self.canvas.push_layer();
    }

    fn pop_layer(&mut self) {
        let mode = self.modes.pop().unwrap_or(3);
        self.canvas.pop_layer(mode);
    }
}

fn font() -> Option<FontData> {
    let named = std::env::var("SAGUI_COLR_FONT").ok();
    let installed = [
        "/usr/share/fonts/google-noto-color-emoji-fonts/Noto-COLRv1.ttf",
        "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
        "/usr/share/fonts/noto/NotoColorEmoji.ttf",
    ];
    named
        .iter()
        .map(String::as_str)
        .chain(installed)
        .filter_map(|path| FontData::from_bytes(std::fs::read(path).ok()?))
        .find(|face| {
            let font = face.as_ref();
            let colr = font.table(tag_from_bytes(b"COLR"));
            colr.is_some_and(|table| table.starts_with(&[0, 1]))
        })
}

fn table<'a>(face: &'a FontData, tag: &[u8; 4]) -> &'a [u8] {
    face.as_ref().table(tag_from_bytes(tag)).expect("the table")
}

#[test]
fn noto_looks_as_skrifa_walks_it() {
    let Some(face) = font() else {
        eprintln!("skipped: no COLR version 1 font on this machine");
        return;
    };
    let data = face.as_ref().data;
    let theirs = FontRef::from_index(data, 0).unwrap();
    let glyphs = theirs.color_glyphs();
    let tables = Tables {
        colr: table(&face, b"COLR"),
        cpal: table(&face, b"CPAL"),
    };
    let em = f32::from(face.as_ref().metrics(&[]).units_per_em);
    let size = 48.0;
    let mut scale = ScaleContext::new();
    let (mut compared, mut pixels, mut differing) = (0, 0u64, 0u64);
    let mut worst = (0.0, 0);
    let maxp = table(&face, b"maxp");
    let count = u16::from_be_bytes([maxp[4], maxp[5]]);
    for id in (0..count).step_by(3) {
        let found = glyphs.get_with_format(GlyphId::from(id), ColorGlyphFormat::ColrV1);
        let Some(glyph) = found else {
            continue;
        };
        let ours = image(&mut scale, &face, id, size).unwrap_or_else(|| panic!("glyph {id}"));
        let bounds = glyph
            .bounding_box(LocationRef::default(), Size::new(size))
            .expect("Noto clips every glyph");
        let mut scaler = scale.builder(face.as_ref()).build();
        let mut masks = |id, matrix| mask(&mut scaler, id, matrix);
        let sides = [bounds.x_min, bounds.y_min, bounds.x_max, bounds.y_max];
        let (mut canvas, ..) = Canvas::new(sides, size / em, &mut masks).unwrap();
        let mut oracle = Oracle {
            canvas: &mut canvas,
            tables,
            modes: Vec::new(),
        };
        glyph.paint(LocationRef::default(), &mut oracle).unwrap();
        let (data, width, height) = canvas.finish().unwrap();
        assert_eq!(
            (width, height),
            (ours.placement.width, ours.placement.height),
            "glyph {id}"
        );
        let mine = ours.data.as_chunks::<4>().0;
        let wrong = data
            .as_chunks::<4>()
            .0
            .iter()
            .zip(mine)
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8))
            .count() as u64;
        let share = wrong as f64 / f64::from(width * height);
        if share > worst.0 {
            worst = (share, id);
        }
        pixels += u64::from(width * height);
        differing += wrong;
        compared += 1;
    }
    println!("{compared} glyphs, {differing} of {pixels} pixels differ, worst {worst:?}");
    assert!(compared > 300, "{compared}");
    assert!(differing * 1000 < pixels, "{differing} of {pixels}");
    assert!(worst.0 < 0.02, "{worst:?}");
}
