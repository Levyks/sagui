use super::*;
use std::time::{Duration, Instant};
use swash::zeno::{Command, Mask, Point};

/// Builds a `COLR` table: glyph 1 upwards takes the paint of each entry of
/// `bases`, and `layers` is the layer list.
fn colr(bases: &[Vec<u8>], layers: &[Vec<u8>], clips: &[[i16; 4]]) -> Vec<u8> {
    let list = |count: usize, record: usize, paints: &[Vec<u8>], glyphs: bool| {
        let mut table = (count as u32).to_be_bytes().to_vec();
        let mut at = 4 + count * record;
        for (i, paint) in paints.iter().enumerate() {
            if glyphs {
                table.extend((i as u16 + 1).to_be_bytes());
            }
            table.extend((at as u32).to_be_bytes());
            at += paint.len();
        }
        paints.iter().for_each(|paint| table.extend(paint));
        table
    };
    let base = list(bases.len(), 6, bases, true);
    let layer = list(layers.len(), 4, layers, false);
    let mut clip = vec![1];
    clip.extend((clips.len() as u32).to_be_bytes());
    let boxes = 5 + 7 * clips.len();
    for i in 0..clips.len() {
        let glyph = (i as u16 + 1).to_be_bytes();
        clip.extend([glyph, glyph].concat());
        clip.extend(&((boxes + 9 * i) as u32).to_be_bytes()[1..]);
    }
    for sides in clips {
        clip.push(1);
        sides.iter().for_each(|v| clip.extend(v.to_be_bytes()));
    }
    let mut table = vec![0; 34];
    table[1] = 1;
    let mut at = table.len();
    for (field, part) in [(14, &base), (18, &layer), (22, &clip)] {
        table[field..field + 4].copy_from_slice(&(at as u32).to_be_bytes());
        at += part.len();
    }
    [table, base, layer, clip].concat()
}

/// One palette: red, green, blue, half black.
fn cpal() -> Vec<u8> {
    let mut table = [0u16, 4, 1, 4].map(u16::to_be_bytes).concat();
    table.extend(14u32.to_be_bytes());
    table.extend([0, 0]);
    table.extend([0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 0, 0, 0, 128]);
    table
}

fn words(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// A paint of `format` whose first field is the offset of `child`, which follows
/// `fields`.
fn holding(format: u8, fields: &[u8], child: &[u8]) -> Vec<u8> {
    let offset = (4 + fields.len() as u32).to_be_bytes();
    [&[format][..], &offset[1..], fields, child].concat()
}

fn solid(index: u16) -> Vec<u8> {
    [&[2][..], &index.to_be_bytes(), &words(&[16384])].concat()
}

/// Glyph `id` filled with `child`.
fn glyph(id: u16, child: &[u8]) -> Vec<u8> {
    holding(10, &id.to_be_bytes(), child)
}

fn layers(count: u8, first: u32) -> Vec<u8> {
    [&[1, count][..], &first.to_be_bytes()].concat()
}

/// Red at one end, blue at the other.
fn line() -> Vec<u8> {
    [&[0][..], &words(&[2, 0, 0, 16384, 16384, 2, 16384])].concat()
}

fn gradient(format: u8, fields: &[i16]) -> Vec<u8> {
    holding(format, &words(fields), &line())
}

fn composite_of(mode: u8, source: &[u8], backdrop: &[u8]) -> Vec<u8> {
    let first = 8u32.to_be_bytes();
    let second = (8 + source.len() as u32).to_be_bytes();
    [
        &[32][..],
        &first[1..],
        &[mode],
        &second[1..],
        source,
        backdrop,
    ]
    .concat()
}

fn rectangle([x_min, y_min, x_max, y_max]: [f32; 4]) -> [Command; 5] {
    [
        Command::MoveTo(Point::new(x_min, y_min)),
        Command::LineTo(Point::new(x_max, y_min)),
        Command::LineTo(Point::new(x_max, y_max)),
        Command::LineTo(Point::new(x_min, y_max)),
        Command::Close,
    ]
}

/// The coverage of [`outlines`], as a face would give it.
fn masks(id: u16, matrix: Matrix) -> Option<Image> {
    let path = outlines(id);
    let mut image = Image::new();
    if path.is_empty() {
        return Some(image);
    }
    let side = 800.;
    let corners = [(0., 0.), (side, side), (0., side), (side, 0.)];
    let far = |(x, y): (f32, f32)| {
        let (x, y) = apply(matrix, x, y);
        !(x.abs() < 2000. && y.abs() < 2000.)
    };
    if corners.into_iter().any(far) {
        return None;
    }
    let [xx, yx, xy, yy, x, y] = matrix;
    let transform = Transform {
        xx,
        yx: xy,
        x,
        xy: yx,
        yy,
        y,
    };
    let (data, mut place) = Mask::new(&path[..]).transform(Some(transform)).render();
    place.top = -place.top;
    (image.data, image.placement) = (data, place);
    Some(image)
}

/// Glyph 1 to 9 are a square of 800 units, smaller for each.
fn outlines(id: u16) -> Vec<Command> {
    match id {
        1..10 => {
            let side = 800. - 50. * f32::from(id - 1);
            rectangle([0., 0., side, side]).to_vec()
        }
        _ => Vec::new(),
    }
}

/// Glyph `id` at 16 pixels to 800 units.
fn drawn(colr: &[u8], id: u16) -> Option<Picture> {
    let cpal = cpal();
    let tables = Tables { colr, cpal: &cpal };
    let mut masks = masks;
    paint(tables, id, 0.02, 800., &mut masks)
}

/// The pixel `x` to the right of the pen and `y` above the baseline.
fn pixel(picture: &Picture, x: i32, y: i32) -> [u8; 4] {
    let (column, row) = (x - picture.left, picture.top - 1 - y);
    let at = (row as u32 * picture.width + column as u32) as usize * 4;
    picture.data[at..at + 4].try_into().unwrap()
}

const BOX: [i16; 4] = [0, 0, 800, 800];

fn one(paint: Vec<u8>) -> Option<Picture> {
    drawn(&colr(&[paint], &[], &[BOX]), 1)
}

#[test]
fn a_glyph_is_filled_with_its_paint() {
    let picture = one(glyph(1, &solid(0))).unwrap();
    assert_eq!((picture.left, picture.top), (0, 16));
    assert_eq!(pixel(&picture, 8, 8), [255, 0, 0, 255]);
}

#[test]
fn layers_paint_over_each_other() {
    let stack = [glyph(1, &solid(0)), glyph(9, &solid(1))];
    let picture = drawn(&colr(&[layers(2, 0)], &stack, &[BOX]), 1).unwrap();
    assert_eq!(pixel(&picture, 2, 2), [0, 255, 0, 255]);
    assert_eq!(pixel(&picture, 14, 14), [255, 0, 0, 255]);
}

#[test]
fn gradients_run_where_the_font_says() {
    let left_to_right = gradient(4, &[0, 0, 800, 0, 0, 800]);
    let picture = one(glyph(1, &left_to_right)).unwrap();
    assert!(pixel(&picture, 0, 8)[0] > 240 && pixel(&picture, 15, 8)[2] > 240);

    let from_the_middle = gradient(6, &[400, 400, 0, 400, 400, 400]);
    let picture = one(glyph(1, &from_the_middle)).unwrap();
    assert!(pixel(&picture, 8, 8)[0] > 220 && pixel(&picture, 15, 15)[2] > 240);

    // From 0 to 360 degrees about the middle, counter-clockwise.
    let around = gradient(8, &[400, 400, -16384, 16384]);
    let picture = one(glyph(1, &around)).unwrap();
    assert!(pixel(&picture, 14, 8)[0] > 220 && pixel(&picture, 14, 7)[2] > 220);
}

#[test]
fn a_transform_moves_what_it_holds() {
    let moved = holding(14, &words(&[400, 400]), &glyph(9, &solid(0)));
    let picture = one(moved).unwrap();
    assert_eq!(pixel(&picture, 2, 2)[3], 0);
    assert_eq!(pixel(&picture, 12, 12), [255, 0, 0, 255]);
    // Every format of transform is read, and its variable form too.
    for (format, fields) in [
        (16, &[16384, 16384][..]),
        (18, &[16384, 16384, 400, 400]),
        (20, &[16384]),
        (22, &[16384, 400, 400]),
        (24, &[0]),
        (26, &[0, 400, 400]),
        (28, &[0, 0]),
        (30, &[0, 0, 400, 400]),
    ] {
        for format in [format, format + 1] {
            let picture = one(holding(format, &words(fields), &glyph(1, &solid(0))));
            assert_eq!(pixel(&picture.unwrap(), 8, 8), [255, 0, 0, 255], "{format}");
        }
    }
}

#[test]
fn a_composite_mode_joins_two_paints() {
    let both = |mode| {
        let paint = composite_of(mode, &glyph(9, &solid(1)), &glyph(1, &solid(0)));
        let picture = one(paint).unwrap();
        (pixel(&picture, 2, 2), pixel(&picture, 14, 14))
    };
    // Source over, source in, destination out, plus.
    assert_eq!(both(3), ([0, 255, 0, 255], [255, 0, 0, 255]));
    assert_eq!(both(5), ([0, 255, 0, 255], [0, 0, 0, 0]));
    assert_eq!(both(8), ([0, 0, 0, 0], [255, 0, 0, 255]));
    assert_eq!(both(12).0, [255, 255, 0, 255]);
}

#[test]
fn what_is_not_understood_draws_nothing() {
    let red = glyph(1, &solid(0));
    for paint in [
        vec![99],
        // A mode of hue, then one past the last.
        composite_of(24, &red, &red),
        composite_of(99, &red, &red),
        // A color outside the palette.
        glyph(1, &solid(7)),
    ] {
        let stack = [red.clone(), paint.clone()];
        let table = colr(&[layers(2, 0)], &stack, &[BOX]);
        assert!(drawn(&table, 1).is_none(), "{paint:?}");
    }
    let table = colr(&[red], &[], &[BOX]);
    assert!(drawn(&table, 2).is_none(), "no paint for the glyph");
    assert!(drawn(&table[..table.len() - 30], 1).is_none(), "cut off");
}

#[test]
fn circles_and_floods_in_the_graph_end() {
    let start = Instant::now();
    // A glyph which paints itself, and layers which hold themselves.
    let itself = [&[11][..], &1u16.to_be_bytes()].concat();
    assert!(drawn(&colr(&[itself], &[], &[BOX]), 1).is_none());
    assert!(drawn(&colr(&[layers(1, 0)], &[layers(1, 0)], &[BOX]), 1).is_none());
    // Each layer paints the next two times over: 2 to the power of 40 paints.
    let mut stack: Vec<_> = (0..40u32)
        .flat_map(|i| [layers(2, 2 * i + 2), layers(2, 2 * i + 2)])
        .collect();
    stack.extend([solid(0), solid(0)]);
    assert!(drawn(&colr(&[layers(2, 0)], &stack, &[BOX]), 1).is_none());
    // Composites nested far deeper than layers may go.
    let mut paint = solid(0);
    for _ in 0..30 {
        paint = composite_of(3, &paint, &solid(1));
    }
    assert!(one(paint).is_none());
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn huge_transforms_and_gradients_without_length_are_harmless() {
    // A glyph scaled far past the canvas is refused before it is covered.
    let face = FontData::from_bytes(test_font::colr_font()).expect("the test font");
    let mut scale = ScaleContext::new();
    let mut scaler = scale.builder(face.as_ref()).build();
    assert!(mask(&mut scaler, 1, [1., 0., 0., -1., 0., 0.]).is_none());
    assert!(mask(&mut scaler, 1, [50., 0., 0., -50., 0., 0.]).is_none());
    assert!(mask(&mut scaler, 1, [f32::NAN, 0., 0., 1., 0., 0.]).is_none());
    let small = mask(&mut scaler, 1, [0.01, 0., 0., -0.01, 0., 19.]).expect("a mask");
    assert_eq!((small.placement.left, small.placement.top), (0, 0));
    let huge: Vec<u8> = [i32::MAX; 6].iter().flat_map(|v| v.to_be_bytes()).collect();
    let mut deep = glyph(1, &solid(0));
    for _ in 0..30 {
        deep = [&[12][..], &[0, 0, 31], &[0, 0, 7], &huge, &deep].concat();
    }
    let _ = one(deep);
    let _ = one(holding(
        14,
        &words(&[i16::MAX, i16::MIN]),
        &glyph(1, &solid(0)),
    ));
    for paint in [
        gradient(4, &[0, 0, 0, 0, 0, 0]),
        gradient(6, &[400, 400, 0, 400, 400, 0]),
        gradient(8, &[400, 400, 0, 0]),
    ] {
        let picture = one(glyph(1, &paint)).unwrap();
        assert_eq!(pixel(&picture, 8, 8), [0, 0, 0, 0]);
    }
}

#[test]
fn random_damage_to_the_table_is_harmless() {
    let red = glyph(1, &solid(0));
    let stack = [
        red.clone(),
        glyph(2, &gradient(4, &[0, 0, 800, 0, 0, 800])),
        glyph(3, &gradient(6, &[400, 400, 0, 400, 400, 400])),
        glyph(4, &gradient(8, &[400, 400, 0, 16384])),
        holding(26, &words(&[4000, 400, 400]), &red),
        composite_of(14, &red, &red),
        [&[11][..], &2u16.to_be_bytes()].concat(),
    ];
    let table = colr(&[layers(7, 0), red.clone()], &stack, &[BOX, BOX]);
    let palette = cpal();
    assert!(drawn(&table, 1).is_some());

    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let start = Instant::now();
    let mut slowest = Duration::ZERO;
    for round in 0..100_000 {
        let mut wrong = table.clone();
        for _ in 0..1 + random(4) {
            let at = random(wrong.len());
            wrong[at] = match random(4) {
                0 => 0,
                1 => 0xFF,
                2 => wrong[at].wrapping_add(1),
                _ => random(256) as u8,
            };
        }
        if round % 10 == 0 {
            wrong.truncate(random(table.len()));
        }
        let tables = Tables {
            colr: &wrong,
            cpal: &palette,
        };
        let began = Instant::now();
        let mut masks = masks;
        // Small, as the pictures themselves do not matter here.
        let _ = paint(tables, 1, 0.01, 800., &mut masks);
        slowest = slowest.max(began.elapsed());
    }
    assert!(slowest < Duration::from_secs(2), "one took {slowest:?}");
    let all = start.elapsed();
    assert!(all < Duration::from_secs(300), "{all:?}");
    println!("100000 rounds in {all:?}, the slowest {slowest:?}");
}

mod oracle;
mod test_font {
    #![allow(dead_code)]
    include!("../test_font.rs");
}
