//! `COLR` version 1 glyphs, which `swash` does not paint, drawn into the image
//! the colour glyph caches take. A font file is input: every read is bounds
//! checked, and depth, paints, layers and pixels are limited for each glyph.
//! Anything which is not understood gives no picture at all, never a part of
//! one. Static instances only: variation deltas are ignored.
use super::FontData;
use swash::scale::image::{Content, Image};
use swash::scale::{ScaleContext, Scaler};
use swash::tag_from_bytes;
use swash::zeno::{Placement, Transform};

/// Canvases stop at this many pixels a side.
const LARGEST: f32 = 1024.0;
/// Paints may hold paints this deep, which also ends a circular graph.
const DEPTH: u8 = 64;
/// Paints visited for one glyph.
const PAINTS: u32 = 4096;
/// Layers open at once, each as large as the canvas.
const LAYERS: usize = 8;
/// Color stops of one gradient.
const STOPS: usize = 256;
/// How many times over the canvas may be gone, and the most pixels in all.
const PASSES: usize = 512;
const PIXELS: usize = 1 << 26;
/// Glyphs further out than this many pixels, or covering more, are refused
/// before their coverage is made.
const FAR: f32 = 100_000.0;
const MASK: f32 = (4 << 20) as f32;

/// `[xx, yx, xy, yy, dx, dy]`.
pub(super) type Matrix = [f32; 6];

pub(super) fn then(outer: Matrix, inner: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = outer;
    let [g, h, i, j, k, l] = inner;
    [
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ]
}

fn apply([xx, yx, xy, yy, dx, dy]: Matrix, x: f32, y: f32) -> (f32, f32) {
    (xx * x + xy * y + dx, yx * x + yy * y + dy)
}

/// Premultiplied RGBA.
type Layer = Vec<[u8; 4]>;

/// Offset along the line, and straight RGBA from 0 to 1.
pub(super) type Stop = (f32, [f32; 4]);

#[derive(Clone, Copy)]
pub(super) enum Extend {
    Pad,
    Repeat,
    Reflect,
}

/// What an area is filled with, in font units.
pub(super) enum Fill<'a> {
    Solid([f32; 4]),
    /// From the first point to the second.
    Linear([f32; 4], &'a [Stop], Extend),
    /// Two circles, each center and radius.
    Radial([f32; 6], &'a [Stop], Extend),
    /// Center, then where it starts and ends in degrees, counter-clockwise.
    Sweep([f32; 4], &'a [Stop], Extend),
}

/// A clip: coverage, and the columns and rows outside which there is none.
struct Clip {
    mask: Vec<u8>,
    columns: std::ops::Range<usize>,
    rows: std::ops::Range<usize>,
}

/// Gives the coverage of a glyph whose font units the matrix takes to pixels of
/// the canvas, placed as `swash` places text. `None` for a glyph too large.
pub(super) type Masks<'a> = dyn FnMut(u16, Matrix) -> Option<Image> + 'a;

/// The [`Masks`] of a face, from a scaler of size 0, which leaves outlines in
/// font units.
fn mask(scaler: &mut Scaler<'_>, id: u16, matrix: Matrix) -> Option<Image> {
    let Some(bounds) = scaler.scale_outline(id).map(|outline| outline.bounds()) else {
        return Some(Image::new());
    };
    let (mut low, mut high) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for (x, y) in [
        (bounds.min.x, bounds.min.y),
        (bounds.min.x, bounds.max.y),
        (bounds.max.x, bounds.min.y),
        (bounds.max.x, bounds.max.y),
    ] {
        let (x, y) = apply(matrix, x, y);
        if !(x.abs() < FAR && y.abs() < FAR) {
            return None;
        }
        low = (low.0.min(x), low.1.min(y));
        high = (high.0.max(x), high.1.max(y));
    }
    if (high.0 - low.0) * (high.1 - low.1) > MASK {
        return None;
    }
    // `swash` counts rows upwards.
    let [xx, yx, xy, yy, x, y] = matrix;
    let transform = Transform {
        xx,
        yx: xy,
        x,
        xy: -yx,
        yy: -yy,
        y: -y,
    };
    Some(super::outline_glyph(scaler, id, Some(transform), 0.).unwrap_or_default())
}

pub(super) struct Canvas<'a> {
    masks: &'a mut Masks<'a>,
    width: usize,
    height: usize,
    transforms: Vec<Matrix>,
    clips: Vec<Clip>,
    layers: Vec<Layer>,
    /// Pixels and outline commands which may still be worked on.
    budget: usize,
    /// A limit was met, so there is no picture.
    failed: bool,
}

impl<'a> Canvas<'a> {
    /// A canvas for `bounds`, in pixels up from the baseline, with `ratio`
    /// pixels to the font unit.
    pub(super) fn new(
        [x_min, y_min, x_max, y_max]: [f32; 4],
        ratio: f32,
        masks: &'a mut Masks<'a>,
    ) -> Option<(Self, i32, i32)> {
        let (left, top) = (x_min.floor(), y_max.ceil());
        let width = (x_max.ceil() - left).clamp(0.0, LARGEST) as usize;
        let height = (top - y_min.floor()).clamp(0.0, LARGEST) as usize;
        if width == 0 || height == 0 || !(left.abs() < FAR && top.abs() < FAR) {
            return None;
        }
        let canvas = Self {
            masks,
            width,
            height,
            transforms: vec![[ratio, 0., 0., -ratio, -left, top]],
            clips: Vec::new(),
            layers: vec![vec![[0; 4]; width * height]],
            budget: (width * height).saturating_mul(PASSES).min(PIXELS),
            failed: false,
        };
        Some((canvas, left as i32, top as i32))
    }

    fn matrix(&self) -> Matrix {
        self.transforms
            .last()
            .copied()
            .unwrap_or([1., 0., 0., 1., 0., 0.])
    }

    fn spend(&mut self, work: usize) -> bool {
        match self.budget.checked_sub(work) {
            Some(left) => self.budget = left,
            None => self.failed = true,
        }
        !self.failed
    }

    pub(super) fn push_transform(&mut self, inner: Matrix) {
        self.transforms.push(then(self.matrix(), inner));
    }

    pub(super) fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    pub(super) fn push_clip_glyph(&mut self, glyph: u16) {
        let matrix = self.matrix();
        let area = self.width * self.height;
        let mut clip = Clip {
            mask: Vec::new(),
            columns: 0..0,
            rows: 0..0,
        };
        let drawn = (self.masks)(glyph, matrix);
        self.failed |= drawn.is_none();
        if let Some(drawn) = drawn
            && self.spend(area / 8 + drawn.data.len())
        {
            let place = drawn.placement;
            let outer = self.clips.last();
            // The part of `length` from `start` which the outer clip leaves.
            let within = |start: i32, length: u32, side: &std::ops::Range<usize>| {
                let end = start.saturating_add_unsigned(length).max(0) as usize;
                let first = (start.max(0) as usize).max(side.start);
                first..end.min(side.end).max(first)
            };
            let all = (0..self.width, 0..self.height);
            let (columns, rows) =
                outer.map_or(all, |outer| (outer.columns.clone(), outer.rows.clone()));
            clip.columns = within(place.left, place.width, &columns);
            clip.rows = within(-place.top, place.height, &rows);
            clip.mask = vec![0; area];
            for row in clip.rows.clone() {
                let line = (row as i32 + place.top) as usize * place.width as usize;
                for column in clip.columns.clone() {
                    let i = row * self.width + column;
                    let covered = drawn.data[line + (column as i32 - place.left) as usize];
                    let both = u16::from(covered) * u16::from(outer.map_or(255, |o| o.mask[i]));
                    clip.mask[i] = ((both + 127) / 255) as u8;
                }
            }
        }
        self.clips.push(clip);
    }

    pub(super) fn pop_clip(&mut self) {
        self.clips.pop();
    }

    pub(super) fn fill(&mut self, fill: &Fill<'_>) {
        let [xx, yx, xy, yy, dx, dy] = self.matrix();
        let det = xx * yy - xy * yx;
        // A transform which flattens everything leaves nothing to see.
        if det == 0. || !det.is_finite() {
            return;
        }
        let back = [
            yy / det,
            -yx / det,
            -xy / det,
            xx / det,
            (xy * dy - yy * dx) / det,
            (yx * dx - xx * dy) / det,
        ];
        let whole = (0..self.width, 0..self.height);
        let (columns, rows) = self
            .clips
            .last()
            .map_or(whole, |clip| (clip.columns.clone(), clip.rows.clone()));
        if !self.spend(columns.len() * rows.len()) {
            return;
        }
        let Some(mut layer) = self.layers.pop() else {
            return;
        };
        let clip = self.clips.last();
        for row in rows {
            for column in columns.clone() {
                let i = row * self.width + column;
                let covered = clip.map_or(255, |clip| clip.mask[i]);
                if covered == 0 {
                    continue;
                }
                let (x, y) = apply(back, column as f32 + 0.5, row as f32 + 0.5);
                let [r, g, b, a] = sample(fill, x, y);
                let alpha = a * f32::from(covered) / 255.;
                let source = [r * alpha, g * alpha, b * alpha, alpha];
                let under = unit(layer[i]);
                layer[i] = byte(std::array::from_fn(|c| source[c] + under[c] * (1. - alpha)));
            }
        }
        self.layers.push(layer);
    }

    /// Paints go to a layer of their own until [`pop_layer`](Self::pop_layer).
    pub(super) fn push_layer(&mut self) {
        let area = self.width * self.height;
        self.failed |= self.layers.len() > LAYERS;
        let size = if self.spend(area) { area } else { 0 };
        self.layers.push(vec![[0; 4]; size]);
    }

    pub(super) fn pop_layer(&mut self, mode: u8) {
        let Some(top) = self.layers.pop() else {
            return;
        };
        if !self.spend(top.len()) {
            return;
        }
        if let Some(under) = self.layers.last_mut() {
            for (under, source) in under.iter_mut().zip(top) {
                *under = byte(composite(mode, unit(source), unit(*under)));
            }
        }
    }

    /// The picture with straight alpha, its width and its height, unless a limit
    /// was met.
    pub(super) fn finish(mut self) -> Option<(Vec<u8>, u32, u32)> {
        if self.failed || self.layers.len() != 1 {
            return None;
        }
        let mut data = Vec::with_capacity(self.width * self.height * 4);
        for [r, g, b, a] in self.layers.pop()? {
            let straight = |c: u8| match a {
                0 => 0,
                a => ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8,
            };
            data.extend([straight(r), straight(g), straight(b), a]);
        }
        Some((data, self.width as u32, self.height as u32))
    }
}

/// The colour of a gradient at `t`.
fn along(stops: &[Stop], extend: Extend, t: f32) -> [f32; 4] {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return [0.; 4];
    };
    let (from, span) = (first.0, last.0 - first.0);
    let t = match extend {
        Extend::Repeat if span > 0. => from + (t - from).rem_euclid(span),
        Extend::Reflect if span > 0. => {
            let at = (t - from).rem_euclid(2. * span);
            from + if at > span { 2. * span - at } else { at }
        }
        _ => t,
    };
    match stops.iter().position(|stop| stop.0 >= t) {
        Some(0) => first.1,
        None => last.1,
        Some(i) => {
            let (low, high) = (&stops[i - 1], &stops[i]);
            let part = ((t - low.0) / (high.0 - low.0).max(f32::EPSILON)).clamp(0., 1.);
            std::array::from_fn(|c| low.1[c] + (high.1[c] - low.1[c]) * part)
        }
    }
}

/// The colour of `fill` at a point. A gradient without length has none.
fn sample(fill: &Fill<'_>, x: f32, y: f32) -> [f32; 4] {
    match *fill {
        Fill::Solid(colour) => colour,
        Fill::Linear([x0, y0, x1, y1], stops, extend) => {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = dx * dx + dy * dy;
            if length > 0. {
                along(stops, extend, ((x - x0) * dx + (y - y0) * dy) / length)
            } else {
                [0.; 4]
            }
        }
        Fill::Radial([x0, y0, r0, x1, y1, r1], stops, extend) => {
            // The largest t whose circle passes through the point.
            let (dx, dy, dr) = (x1 - x0, y1 - y0, r1 - r0);
            let (px, py) = (x - x0, y - y0);
            let a = dx * dx + dy * dy - dr * dr;
            let b = px * dx + py * dy + r0 * dr;
            let c = px * px + py * py - r0 * r0;
            let roots = if a.abs() < 1e-6 {
                [c / (2. * b); 2]
            } else {
                let root = (b * b - a * c).sqrt();
                [(b + root) / a, (b - root) / a]
            };
            let t = roots
                .into_iter()
                .filter(|t| t.is_finite() && r0 + t * dr >= 0.)
                .reduce(f32::max);
            t.map_or([0.; 4], |t| along(stops, extend, t))
        }
        Fill::Sweep([x0, y0, start, end], stops, extend) => {
            let angle = (y - y0).atan2(x - x0).to_degrees().rem_euclid(360.);
            if end == start {
                [0.; 4]
            } else {
                along(stops, extend, (angle - start) / (end - start))
            }
        }
    }
}

/// `source` on `under`, both premultiplied, by a mode of `COLR` up to
/// `Multiply`. The four modes of hue and saturation are refused when read.
fn composite(mode: u8, source: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    let (sa, ua) = (source[3], under[3]);
    let blend: Option<fn(f32, f32) -> f32> = match mode {
        13 => Some(|s, d| s + d - s * d),
        14 => Some(|s, d| hard_light(d, s)),
        15 => Some(f32::min),
        16 => Some(f32::max),
        17 => Some(|s, d| if d == 0. { 0. } else { (d / (1. - s)).min(1.) }),
        18 => Some(|s, d| {
            if d == 1. {
                1.
            } else {
                1. - ((1. - d) / s).min(1.)
            }
        }),
        19 => Some(hard_light),
        20 => Some(|s, d| {
            let lifted = if d <= 0.25 {
                ((16. * d - 12.) * d + 4.) * d
            } else {
                d.sqrt()
            };
            if s <= 0.5 {
                d - (1. - 2. * s) * d * (1. - d)
            } else {
                d + (2. * s - 1.) * (lifted - d)
            }
        }),
        21 => Some(|s, d| (s - d).abs()),
        22 => Some(|s, d| s + d - 2. * s * d),
        23 => Some(|s, d| s * d),
        _ => None,
    };
    // How much of each a Porter-Duff mode keeps.
    let (fs, fd) = match mode {
        0 => (0., 0.),
        1 => (1., 0.),
        2 => (0., 1.),
        4 => (1. - ua, 1.),
        5 => (ua, 0.),
        6 => (0., sa),
        7 => (1. - ua, 0.),
        8 => (0., 1. - sa),
        9 => (ua, 1. - sa),
        10 => (1. - ua, sa),
        11 => (1. - ua, 1. - sa),
        12 => (1., 1.),
        _ => (1., 1. - sa),
    };
    std::array::from_fn(|i| {
        let (s, d) = (source[i], under[i]);
        let value = match blend {
            Some(mix) if i < 3 && sa > 0. && ua > 0. => {
                s * (1. - ua) + d * (1. - sa) + sa * ua * mix(s / sa, d / ua)
            }
            _ => s * fs + d * fd,
        };
        value.clamp(0., 1.)
    })
}

fn hard_light(s: f32, d: f32) -> f32 {
    if s <= 0.5 {
        2. * s * d
    } else {
        1. - 2. * (1. - s) * (1. - d)
    }
}

fn unit(pixel: [u8; 4]) -> [f32; 4] {
    pixel.map(|c| f32::from(c) / 255.)
}

fn byte(pixel: [f32; 4]) -> [u8; 4] {
    pixel.map(|c| (c * 255.).round() as u8)
}

/// The `COLR` and `CPAL` tables of a font.
#[derive(Clone, Copy)]
pub(super) struct Tables<'a> {
    pub colr: &'a [u8],
    pub cpal: &'a [u8],
}

/// The `N` bytes at `at`.
fn bytes<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn u8_at(data: &[u8], at: usize) -> Option<u8> {
    data.get(at).copied()
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    bytes(data, at).map(u16::from_be_bytes)
}

fn u24_at(data: &[u8], at: usize) -> Option<usize> {
    let [a, b, c] = bytes(data, at)?;
    Some(usize::from(a) << 16 | usize::from(b) << 8 | usize::from(c))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    bytes(data, at).map(|b| u32::from_be_bytes(b) as usize)
}

/// A signed number of font units.
fn units(data: &[u8], at: usize) -> Option<f32> {
    bytes(data, at).map(|b| f32::from(i16::from_be_bytes(b)))
}

/// A number from -2 to 2 in 2 bytes.
fn fraction(data: &[u8], at: usize) -> Option<f32> {
    units(data, at).map(|v| v / 16384.)
}

impl Tables<'_> {
    /// The paint of the base glyph `glyph`.
    fn base(&self, glyph: u16) -> Option<usize> {
        if u16_at(self.colr, 0)? != 1 {
            return None;
        }
        let list = u32_at(self.colr, 14).filter(|&list| list != 0)?;
        let (mut low, mut high) = (0, u32_at(self.colr, list)?);
        while low < high {
            let middle = low + (high - low) / 2;
            let record = list.checked_add(4)?.checked_add(middle.checked_mul(6)?)?;
            match u16_at(self.colr, record)?.cmp(&glyph) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => {
                    return list.checked_add(u32_at(self.colr, record + 2)?);
                }
            }
        }
        None
    }

    /// The box `glyph` is clipped to, in font units, if the font gives one.
    pub(super) fn clip_box(&self, glyph: u16) -> Option<[f32; 4]> {
        let list = u32_at(self.colr, 22).filter(|&list| list != 0)?;
        let (mut low, mut high) = (0, u32_at(self.colr, list.checked_add(1)?)?);
        while low < high {
            let middle = low + (high - low) / 2;
            let record = list.checked_add(5)?.checked_add(middle.checked_mul(7)?)?;
            if glyph < u16_at(self.colr, record)? {
                high = middle;
            } else if glyph > u16_at(self.colr, record + 2)? {
                low = middle + 1;
            } else {
                let at = list.checked_add(u24_at(self.colr, record + 4)?)?;
                let side = |i: usize| units(self.colr, at.checked_add(1 + 2 * i)?);
                return Some([side(0)?, side(1)?, side(2)?, side(3)?]);
            }
        }
        None
    }

    /// Straight RGBA of an entry of the first palette.
    fn colour(&self, index: u16, alpha: f32) -> Option<[f32; 4]> {
        let alpha = alpha.clamp(0., 1.);
        // The text's own colour, which no cache is keyed by: black.
        if index == 0xFFFF {
            return Some([0., 0., 0., alpha]);
        }
        if index >= u16_at(self.cpal, 2)? {
            return None;
        }
        let record = usize::from(u16_at(self.cpal, 12)?) + usize::from(index);
        let [b, g, r, a] = bytes(self.cpal, u32_at(self.cpal, 8)?.checked_add(record * 4)?)?;
        let unit = |c| f32::from(c) / 255.;
        Some([unit(r), unit(g), unit(b), unit(a) * alpha])
    }

    /// The stops of the color line at `at`, in order, and how it goes on.
    /// Variable lines have 4 more bytes a stop.
    fn line(&self, at: usize, variable: bool) -> Option<(Vec<Stop>, Extend)> {
        let extend = match u8_at(self.colr, at)? {
            1 => Extend::Repeat,
            2 => Extend::Reflect,
            _ => Extend::Pad,
        };
        let count = usize::from(u16_at(self.colr, at + 1)?);
        if count > STOPS {
            return None;
        }
        let stride = if variable { 10 } else { 6 };
        let mut stops = Vec::with_capacity(count);
        for i in 0..count {
            let stop = at.checked_add(3 + i * stride)?;
            let offset = fraction(self.colr, stop)?;
            let index = u16_at(self.colr, stop + 2)?;
            stops.push((offset, self.colour(index, fraction(self.colr, stop + 4)?)?));
        }
        stops.sort_by(|a: &Stop, b| a.0.total_cmp(&b.0));
        Some((stops, extend))
    }
}

/// The walk over one glyph's paints.
struct Walk<'t, 'c, 'a> {
    tables: Tables<'t>,
    canvas: &'c mut Canvas<'a>,
    paints: u32,
}

impl Walk<'_, '_, '_> {
    /// Draws the paint at `at`. `None` for what cannot be read or is too much.
    fn paint(&mut self, at: usize, depth: u8) -> Option<()> {
        self.paints = self.paints.checked_sub(1)?;
        if depth >= DEPTH || self.canvas.failed {
            return None;
        }
        let colr = self.tables.colr;
        let format = u8_at(colr, at)?;
        let child = |field: usize| at.checked_add(u24_at(colr, at.checked_add(field)?)?);
        let value = |i: usize| units(colr, at.checked_add(4 + 2 * i)?);
        match format {
            1 => {
                let list = u32_at(colr, 18).filter(|&list| list != 0)?;
                let first = u32_at(colr, at + 2)?;
                for i in 0..usize::from(u8_at(colr, at + 1)?) {
                    let layer = first.checked_add(i)?;
                    if layer >= u32_at(colr, list)? {
                        return None;
                    }
                    let offset = list.checked_add(4)?.checked_add(layer.checked_mul(4)?)?;
                    let paint = list.checked_add(u32_at(colr, offset)?)?;
                    self.paint(paint, depth + 1)?;
                }
            }
            2 | 3 => {
                let index = u16_at(colr, at + 1)?;
                let colour = self.tables.colour(index, fraction(colr, at + 3)?)?;
                self.canvas.fill(&Fill::Solid(colour));
            }
            4 | 5 => {
                let (stops, extend) = self.tables.line(child(1)?, format == 5)?;
                let (x0, y0) = (value(0)?, value(1)?);
                let (x1, y1) = (value(2)? - x0, value(3)? - y0);
                // The colour runs along the perpendicular of p0 to p2.
                let (nx, ny) = (value(5)? - y0, x0 - value(4)?);
                let length = nx * nx + ny * ny;
                let part = if length > 0. {
                    (x1 * nx + y1 * ny) / length
                } else {
                    0.
                };
                let line = [x0, y0, x0 + nx * part, y0 + ny * part];
                self.canvas.fill(&Fill::Linear(line, &stops, extend));
            }
            6 | 7 => {
                let (stops, extend) = self.tables.line(child(1)?, format == 7)?;
                let circles = [
                    value(0)?,
                    value(1)?,
                    value(2)?,
                    value(3)?,
                    value(4)?,
                    value(5)?,
                ];
                // The radii have no sign.
                let radius = |r: f32| if r < 0. { r + 65536. } else { r };
                let [x0, y0, r0, x1, y1, r1] = circles;
                let circles = [x0, y0, radius(r0), x1, y1, radius(r1)];
                self.canvas.fill(&Fill::Radial(circles, &stops, extend));
            }
            8 | 9 => {
                let (stops, extend) = self.tables.line(child(1)?, format == 9)?;
                let degrees = |at| fraction(colr, at).map(|v| (v + 1.) * 180.);
                let sweep = [value(0)?, value(1)?, degrees(at + 8)?, degrees(at + 10)?];
                self.canvas.fill(&Fill::Sweep(sweep, &stops, extend));
            }
            10 => {
                self.canvas.push_clip_glyph(u16_at(colr, at + 4)?);
                self.paint(child(1)?, depth + 1)?;
                self.canvas.pop_clip();
            }
            11 => {
                let glyph = u16_at(colr, at + 1)?;
                // Its clip box only bounds what it paints.
                self.paint(self.tables.base(glyph)?, depth + 1)?;
            }
            12..=31 => {
                let matrix = self.transform(at, format)?;
                self.canvas.push_transform(matrix);
                self.paint(child(1)?, depth + 1)?;
                self.canvas.pop_transform();
            }
            32 => {
                let mode = u8_at(colr, at + 4).filter(|&mode| mode <= 23)?;
                self.canvas.push_layer();
                self.paint(child(5)?, depth + 1)?;
                self.canvas.push_layer();
                self.paint(child(1)?, depth + 1)?;
                self.canvas.pop_layer(mode);
                self.canvas.pop_layer(3);
            }
            _ => return None,
        }
        Some(())
    }

    /// The matrix of the transforming paint at `at`. Each odd format is the
    /// variable form of the one before.
    fn transform(&self, at: usize, format: u8) -> Option<Matrix> {
        let colr = self.tables.colr;
        let value = |i: usize| units(colr, at.checked_add(4 + 2 * i)?);
        let part = |i: usize| fraction(colr, at.checked_add(4 + 2 * i)?);
        let angle = |i: usize| part(i).map(|v| v * std::f32::consts::PI);
        let scale = |x, y| [x, 0., 0., y, 0., 0.];
        let rotate = |a: f32| [a.cos(), a.sin(), -a.sin(), a.cos(), 0., 0.];
        let skew = |x: f32, y: f32| [1., y.tan(), -x.tan(), 1., 0., 0.];
        let around = |matrix, x, y| {
            then(
                then([1., 0., 0., 1., x, y], matrix),
                [1., 0., 0., 1., -x, -y],
            )
        };
        Some(match format & !1 {
            12 => {
                let affine = at.checked_add(u24_at(colr, at + 4)?)?;
                let mut matrix = [0.; 6];
                for (i, out) in matrix.iter_mut().enumerate() {
                    let fixed = bytes(colr, affine.checked_add(4 * i)?)?;
                    *out = i32::from_be_bytes(fixed) as f32 / 65536.;
                }
                matrix
            }
            14 => [1., 0., 0., 1., value(0)?, value(1)?],
            16 => scale(part(0)?, part(1)?),
            18 => around(scale(part(0)?, part(1)?), value(2)?, value(3)?),
            20 => scale(part(0)?, part(0)?),
            22 => around(scale(part(0)?, part(0)?), value(1)?, value(2)?),
            24 => rotate(angle(0)?),
            26 => around(rotate(angle(0)?), value(1)?, value(2)?),
            28 => skew(angle(0)?, angle(1)?),
            30 => around(skew(angle(0)?, angle(1)?), value(2)?, value(3)?),
            _ => return None,
        })
    }
}

/// A picture with straight alpha and where it lies from the pen.
pub(super) struct Picture {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Paints `glyph` at `ratio` pixels to the font unit. `None` when it has no
/// version 1 paint, or one which cannot be drawn whole.
pub(super) fn paint<'a>(
    tables: Tables<'_>,
    glyph: u16,
    ratio: f32,
    units_per_em: f32,
    masks: &'a mut Masks<'a>,
) -> Option<Picture> {
    let root = tables.base(glyph)?;
    let clip = tables.clip_box(glyph);
    let em = units_per_em;
    let bounds = clip.unwrap_or([0., -0.25 * em, 1.25 * em, em]);
    let (mut canvas, left, top) = Canvas::new(bounds.map(|v| v * ratio), ratio, masks)?;
    let mut walk = Walk {
        tables,
        canvas: &mut canvas,
        paints: PAINTS,
    };
    walk.paint(root, 0)?;
    let (data, width, height) = canvas.finish()?;
    Some(Picture {
        left,
        top,
        width,
        height,
        data,
    })
}

/// The picture of the `COLR` version 1 glyph `id` of `face` at `size` pixels to
/// the em, when it has one which can be drawn whole.
pub(super) fn image(
    scale: &mut ScaleContext,
    face: &FontData,
    id: u16,
    size: f32,
) -> Option<Image> {
    let font = face.as_ref();
    let tables = Tables {
        colr: font.table(tag_from_bytes(b"COLR"))?,
        cpal: font.table(tag_from_bytes(b"CPAL"))?,
    };
    let em = f32::from(font.metrics(&[]).units_per_em).max(1.);
    let mut scaler = scale.builder(font).build();
    let mut masks = |id, matrix| mask(&mut scaler, id, matrix);
    let picture = paint(tables, id, size / em, em, &mut masks)?;
    let mut image = Image::new();
    image.content = Content::Color;
    image.placement = Placement {
        left: picture.left,
        top: picture.top,
        width: picture.width,
        height: picture.height,
    };
    image.data = picture.data;
    Some(image)
}

#[cfg(test)]
mod tests;
