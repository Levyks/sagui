//! SVG files turned into the byte format of `sagui_core::render::Icon` while
//! compiling. Whatever cannot be drawn exactly is an error.
//!
//! The geometry and the encoding follow `scripts/generate-icons.py`, so that a
//! Lucide file gives the same bytes as the constant in `sagui-icons`.
use std::f64::consts::{FRAC_PI_2, TAU};

/// Side of the grid of an icon.
const GRID: f64 = 24.0;
/// The stroke width of the format when nothing else is said, in tenths.
const NORMAL_WIDTH: u8 = 20;

const MOVE: u8 = 0;
const LINE: u8 = 1;
const QUAD: u8 = 2;
const CUBIC: u8 = 3;
const CLOSE: u8 = 4;
const WIDTH: u8 = 5;
const FILL: u8 = 6;
const SNAP_X: u8 = 0x10;
const SNAP_Y: u8 = 0x20;

type Pt = (f64, f64);

#[derive(Debug)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Element>,
}

/// A small reader of the XML that icon files use.
struct Xml<'a> {
    rest: &'a str,
}

impl<'a> Xml<'a> {
    fn skip_past(&mut self, end: &str) -> Result<(), String> {
        let at = self
            .rest
            .find(end)
            .ok_or_else(|| format!("the file ends before `{end}`"))?;
        self.rest = &self.rest[at + end.len()..];
        Ok(())
    }

    /// Past text, comments, the XML declaration and the document type.
    fn skip_to_tag(&mut self) -> Result<(), String> {
        loop {
            let at = self
                .rest
                .find('<')
                .ok_or("the file ends inside an element")?;
            self.rest = &self.rest[at..];
            if self.rest.starts_with("<!--") {
                self.skip_past("-->")?;
            } else if self.rest.starts_with("<![CDATA[") {
                self.skip_past("]]>")?;
            } else if self.rest.starts_with("<?") {
                self.skip_past("?>")?;
            } else if self.rest.starts_with("<!") {
                self.skip_past(">")?;
            } else {
                return Ok(());
            }
        }
    }

    fn name(&mut self) -> &'a str {
        let at = self
            .rest
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '>' | '='))
            .unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(at);
        self.rest = rest;
        name
    }

    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    /// The element that starts here, at a `<`.
    fn element(&mut self, depth: u32) -> Result<Element, String> {
        if depth > 64 {
            return Err("the elements are nested too deeply".into());
        }
        self.rest = &self.rest[1..];
        let name = self.name().to_owned();
        if name.is_empty() || name.starts_with('/') {
            return Err("this is not well formed XML".into());
        }
        let mut element = Element {
            name,
            attributes: Vec::new(),
            children: Vec::new(),
        };
        loop {
            self.space();
            if let Some(rest) = self.rest.strip_prefix("/>") {
                self.rest = rest;
                return Ok(element);
            }
            if let Some(rest) = self.rest.strip_prefix('>') {
                self.rest = rest;
                break;
            }
            let name = self.name().to_owned();
            self.space();
            let bad = || format!("bad attribute `{name}` of <{}>", element.name);
            self.rest = self.rest.strip_prefix('=').ok_or_else(bad)?;
            self.space();
            let quote = self.rest.chars().next().filter(|c| matches!(c, '"' | '\''));
            let quote = quote.ok_or_else(bad)?;
            let (value, rest) = self.rest[1..].split_once(quote).ok_or_else(bad)?;
            self.rest = rest;
            element.attributes.push((name, value.to_owned()));
        }
        loop {
            self.skip_to_tag()?;
            if let Some(rest) = self.rest.strip_prefix("</") {
                self.rest = rest;
                if self.name() != element.name {
                    return Err(format!("<{}> is not closed", element.name));
                }
                self.skip_past(">")?;
                return Ok(element);
            }
            let child = self.element(depth + 1)?;
            element.children.push(child);
        }
    }
}

/// Cursor over SVG path data, point lists and transforms.
struct Data<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Data<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    fn separators(&mut self) {
        let rest = &self.text[self.at..];
        let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        self.at += rest.len() - trimmed.len();
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn more(&mut self) -> bool {
        self.separators();
        self.at < self.text.len()
    }

    fn command(&mut self) -> Option<u8> {
        self.separators();
        let c = self.peek().filter(u8::is_ascii_alphabetic)?;
        self.at += 1;
        Some(c)
    }

    fn bad(&self) -> String {
        format!("bad data at {}: `{}`", self.at, self.text)
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<f64, String> {
        self.separators();
        let start = self.at;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let mut digits = self.digits();
        if self.peek() == Some(b'.') {
            self.at += 1;
            digits += self.digits();
        }
        if digits == 0 {
            return Err(self.bad());
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let before = self.at;
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                self.at = before;
            }
        }
        let value: f64 = self.text[start..self.at].parse().map_err(|_| self.bad())?;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(self.bad())
        }
    }

    fn flag(&mut self) -> Result<bool, String> {
        self.separators();
        let flag = match self.peek() {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err(self.bad()),
        };
        self.at += 1;
        Ok(flag)
    }
}

#[derive(Debug, Clone, Copy)]
enum Segment {
    Line(Pt),
    Quad(Pt, Pt),
    Cubic(Pt, Pt, Pt),
}

#[derive(Debug, Clone)]
struct Subpath {
    start: Pt,
    segments: Vec<Segment>,
    closed: bool,
}

/// An SVG endpoint arc as cubics of at most a quarter turn each.
fn arc(start: Pt, radii: Pt, rotation: f64, large: bool, sweep: bool, end: Pt) -> Vec<Segment> {
    let (mut rx, mut ry) = (radii.0.abs(), radii.1.abs());
    if start == end {
        return Vec::new();
    }
    if rx == 0.0 || ry == 0.0 {
        return vec![Segment::Line(end)];
    }
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (hx, hy) = ((start.0 - end.0) / 2.0, (start.1 - end.1) / 2.0);
    let (x, y) = (cos * hx + sin * hy, -sin * hx + cos * hy);
    let scale = (x / rx).powi(2) + (y / ry).powi(2);
    if scale > 1.0 {
        rx *= scale.sqrt();
        ry *= scale.sqrt();
    }
    let num = (rx * ry).powi(2) - (rx * y).powi(2) - (ry * x).powi(2);
    let den = (rx * y).powi(2) + (ry * x).powi(2);
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let center = (
        cos * cx - sin * cy + (start.0 + end.0) / 2.0,
        sin * cx + cos * cy + (start.1 + end.1) / 2.0,
    );
    let theta = ((y - cy) / ry).atan2((x - cx) / rx);
    let mut delta = ((-y - cy) / ry).atan2((-x - cx) / rx) - theta;
    if sweep && delta < 0.0 {
        delta += TAU;
    }
    if !sweep && delta > 0.0 {
        delta -= TAU;
    }
    arc_segments(center, rx, ry, (sin, cos), theta, delta, end)
}

fn arc_segments(
    center: Pt,
    rx: f64,
    ry: f64,
    (sin, cos): (f64, f64),
    theta: f64,
    delta: f64,
    end: Pt,
) -> Vec<Segment> {
    // Point and derivative of the ellipse at angle `t`.
    let on = |t: f64| {
        let (u, v) = (rx * t.cos(), ry * t.sin());
        let (du, dv) = (-rx * t.sin(), ry * t.cos());
        (
            (center.0 + cos * u - sin * v, center.1 + sin * u + cos * v),
            (cos * du - sin * dv, sin * du + cos * dv),
        )
    };
    let n = (delta.abs() / FRAC_PI_2 - 1e-6).ceil().max(1.0);
    let step = delta / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let n = n as u32;
    (0..n)
        .map(|i| {
            let (p, dp) = on(theta + f64::from(i) * step);
            let (mut q, dq) = on(theta + f64::from(i + 1) * step);
            if i == n - 1 {
                q = end;
            }
            Segment::Cubic(
                (p.0 + k * dp.0, p.1 + k * dp.1),
                (q.0 - k * dq.0, q.1 - k * dq.1),
                q,
            )
        })
        .collect()
}

fn path(d: &str) -> Result<Vec<Subpath>, String> {
    let mut data = Data::new(d);
    let mut subpaths = Vec::new();
    let (mut pos, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let mut open: Option<Subpath> = None;
    let (mut last_cubic, mut last_quad): (Option<Pt>, Option<Pt>) = (None, None);
    let mut command = None;
    while data.more() {
        if let Some(next) = data.command() {
            command = Some(next);
        } else {
            command = match command {
                Some(b'M') => Some(b'L'),
                Some(b'm') => Some(b'l'),
                Some(b'Z' | b'z') => return Err(data.bad()),
                other => other,
            };
        }
        let command = command.ok_or_else(|| data.bad())?;
        let upper = command.to_ascii_uppercase();
        if subpaths.is_empty() && open.is_none() && upper != b'M' {
            return Err(format!("path data must start with a move: `{d}`"));
        }
        let base = if command.is_ascii_lowercase() {
            pos
        } else {
            (0.0, 0.0)
        };
        let point = |data: &mut Data| -> Result<Pt, String> {
            let x = data.number()?;
            let y = data.number()?;
            Ok((base.0 + x, base.1 + y))
        };
        if upper == b'Z' {
            if let Some(mut subpath) = open.take() {
                subpath.closed = true;
                subpaths.push(subpath);
            }
            pos = start;
            (last_cubic, last_quad) = (None, None);
            continue;
        }
        if upper == b'M' {
            subpaths.extend(open.take());
            pos = point(&mut data)?;
            start = pos;
            open = Some(Subpath {
                start,
                segments: Vec::new(),
                closed: false,
            });
            (last_cubic, last_quad) = (None, None);
            continue;
        }
        let subpath = open.get_or_insert_with(|| {
            start = pos;
            Subpath {
                start,
                segments: Vec::new(),
                closed: false,
            }
        });
        let (mut cubic, mut quad) = (None, None);
        let reflect = |last: Option<Pt>| {
            last.map_or(pos, |last| (2.0 * pos.0 - last.0, 2.0 * pos.1 - last.1))
        };
        let end = match upper {
            b'L' | b'H' | b'V' => {
                let end = match upper {
                    b'L' => point(&mut data)?,
                    b'H' => (base.0 + data.number()?, pos.1),
                    _ => (pos.0, base.1 + data.number()?),
                };
                subpath.segments.push(Segment::Line(end));
                end
            }
            b'C' | b'S' => {
                let first = if upper == b'C' {
                    point(&mut data)?
                } else {
                    reflect(last_cubic)
                };
                let second = point(&mut data)?;
                let end = point(&mut data)?;
                subpath.segments.push(Segment::Cubic(first, second, end));
                cubic = Some(second);
                end
            }
            b'Q' | b'T' => {
                let control = if upper == b'Q' {
                    point(&mut data)?
                } else {
                    reflect(last_quad)
                };
                let end = point(&mut data)?;
                subpath.segments.push(Segment::Quad(control, end));
                quad = Some(control);
                end
            }
            b'A' => {
                let radii = (data.number()?, data.number()?);
                let rotation = data.number()?;
                let (large, sweep) = (data.flag()?, data.flag()?);
                let end = point(&mut data)?;
                subpath
                    .segments
                    .extend(arc(pos, radii, rotation, large, sweep, end));
                end
            }
            other => return Err(format!("unknown path command `{}`", char::from(other))),
        };
        (pos, last_cubic, last_quad) = (end, cubic, quad);
    }
    subpaths.extend(open);
    Ok(subpaths)
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<Subpath> {
    if rx <= 0.0 || ry <= 0.0 {
        return Vec::new();
    }
    let start = (cx + rx, cy);
    vec![Subpath {
        start,
        segments: arc_segments((cx, cy), rx, ry, (0.0, 1.0), 0.0, TAU, start),
        closed: true,
    }]
}

fn rect(x: f64, y: f64, w: f64, h: f64, rx: f64, ry: f64) -> Vec<Subpath> {
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
    let (right, bottom) = (x + w, y + h);
    if rx <= 0.0 || ry <= 0.0 {
        return vec![Subpath {
            start: (x, y),
            segments: [(right, y), (right, bottom), (x, bottom)]
                .map(Segment::Line)
                .to_vec(),
            closed: true,
        }];
    }
    let mut segments = Vec::new();
    for (line, corner) in [
        ((right - rx, y), (right, y + ry)),
        ((right, bottom - ry), (right - rx, bottom)),
        ((x + rx, bottom), (x, bottom - ry)),
        ((x, y + ry), (x + rx, y)),
    ] {
        segments.push(Segment::Line(line));
        segments.extend(arc(line, (rx, ry), 0.0, false, true, corner));
    }
    vec![Subpath {
        start: (x + rx, y),
        segments,
        closed: true,
    }]
}

/// The affine map `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn point(self, (x, y): Pt) -> Pt {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// `inner` first, then `self`.
    fn then_inside(self, inner: Self) -> Self {
        let [a, b, c, d, ..] = self.0;
        let [ia, ib, ic, id, ie, iv] = inner.0;
        let (e, f) = self.point((ie, iv));
        Self([
            a * ia + c * ib,
            b * ia + d * ib,
            a * ic + c * id,
            b * ic + d * id,
            e,
            f,
        ])
    }

    /// The one factor by which every length grows, if there is one.
    fn uniform_scale(self) -> Option<f64> {
        let [a, b, c, d, ..] = self.0;
        let (x, y) = (a * a + b * b, c * c + d * d);
        let same = (x - y).abs() <= 1e-4 * x.max(y) && (a * c + b * d).abs() <= 1e-4 * x.max(y);
        same.then(|| x.sqrt())
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut matrix = Self::IDENTITY;
        let mut rest = text.trim();
        while !rest.is_empty() {
            let bad = || format!("bad transform `{text}`");
            let (name, after) = rest.split_once('(').ok_or_else(bad)?;
            let (arguments, after) = after.split_once(')').ok_or_else(bad)?;
            rest = after.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
            let mut data = Data::new(arguments);
            let mut n = Vec::new();
            while data.more() {
                n.push(data.number()?);
            }
            let step = match (name.trim(), n.as_slice()) {
                ("matrix", &[a, b, c, d, e, f]) => Self([a, b, c, d, e, f]),
                ("translate", &[x]) => Self([1.0, 0.0, 0.0, 1.0, x, 0.0]),
                ("translate", &[x, y]) => Self([1.0, 0.0, 0.0, 1.0, x, y]),
                ("scale", &[s]) => Self([s, 0.0, 0.0, s, 0.0, 0.0]),
                ("scale", &[x, y]) => Self([x, 0.0, 0.0, y, 0.0, 0.0]),
                ("rotate", &[degrees]) => {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    Self([cos, sin, -sin, cos, 0.0, 0.0])
                }
                ("rotate", &[degrees, x, y]) => {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let turn = Self([cos, sin, -sin, cos, x, y]);
                    turn.then_inside(Self([1.0, 0.0, 0.0, 1.0, -x, -y]))
                }
                ("skewX", &[degrees]) => {
                    Self([1.0, 0.0, degrees.to_radians().tan(), 1.0, 0.0, 0.0])
                }
                ("skewY", &[degrees]) => {
                    Self([1.0, degrees.to_radians().tan(), 0.0, 1.0, 0.0, 0.0])
                }
                _ => return Err(bad()),
            };
            matrix = matrix.then_inside(step);
        }
        Ok(matrix)
    }
}

/// What an element inherits.
#[derive(Debug, Clone, Copy)]
struct Style {
    fill: bool,
    stroke: bool,
    width: f64,
    even_odd: bool,
    matrix: Matrix,
}

/// Geometry that is painted one way.
struct Shape {
    subpaths: Vec<Subpath>,
    /// The fill rule of a filled shape, or the width of a stroked one.
    paint: Paint,
    /// Whether pixel snapping may move it.
    snap: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Paint {
    Stroke(u8),
    Fill(bool),
}

fn length(name: &str, value: &str) -> Result<f64, String> {
    let number = value.trim().strip_suffix("px").unwrap_or(value.trim());
    number
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("`{name}=\"{value}\"` is not a plain number"))
}

fn color(name: &str, value: &str, was: bool) -> Result<bool, String> {
    match value {
        "none" | "transparent" => Ok(false),
        "inherit" => Ok(was),
        _ if value.eq_ignore_ascii_case("currentColor") => Ok(true),
        _ => Err(format!(
            "`{name}=\"{value}\"`: an icon has one colour, the one it is drawn with. \
             Use `currentColor` or `none`"
        )),
    }
}

/// Attributes of an element, with the `style` attribute taken apart.
fn properties(element: &Element) -> Vec<(&str, &str)> {
    let mut all = Vec::new();
    let mut styled = Vec::new();
    for (name, value) in &element.attributes {
        if name == "style" {
            styled.extend(value.split(';').filter(|p| !p.trim().is_empty()).map(|p| {
                let (name, value) = p.split_once(':').unwrap_or((p, ""));
                (name.trim(), value.trim())
            }));
        } else {
            all.push((name.as_str(), value.trim()));
        }
    }
    // Declarations of `style` win over attributes.
    all.extend(styled);
    all
}

fn walk(element: &Element, mut style: Style, shapes: &mut Vec<Shape>) -> Result<(), String> {
    let tag = element.name.as_str();
    // What editors add under their own namespaces, and text about the icon.
    if tag.contains(':') || matches!(tag, "title" | "desc" | "metadata") {
        return Ok(());
    }
    if tag == "defs" && element.children.is_empty() {
        return Ok(());
    }
    if !matches!(
        tag,
        "svg" | "g" | "path" | "line" | "polyline" | "polygon" | "circle" | "ellipse" | "rect"
    ) {
        return Err(format!("<{tag}> cannot be drawn in an icon"));
    }
    let properties = properties(element);
    for &(name, value) in &properties {
        match name {
            "fill" => style.fill = color(name, value, style.fill)?,
            "stroke" => style.stroke = color(name, value, style.stroke)?,
            "color" => {
                color(name, value, true)?;
            }
            "stroke-width" => style.width = length(name, value)?,
            "fill-rule" => {
                style.even_odd = match value {
                    "evenodd" => true,
                    "nonzero" => false,
                    "inherit" => style.even_odd,
                    _ => return Err(format!("unknown fill rule `{value}`")),
                }
            }
            "stroke-linecap" | "stroke-linejoin" if matches!(value, "round" | "inherit") => {}
            "stroke-linecap" | "stroke-linejoin" => {
                return Err(format!(
                    "`{name}=\"{value}\"`: icons are stroked with round caps and joins"
                ));
            }
            "opacity" | "fill-opacity" | "stroke-opacity" if length(name, value)? == 1.0 => {}
            "stroke-dasharray" if value == "none" => {}
            "display" if value == "none" => return Ok(()),
            "display" => {}
            "visibility" if value == "visible" => {}
            "transform" => {
                style.matrix = style.matrix.then_inside(Matrix::parse(value)?);
            }
            // The geometry, read below.
            "d"
            | "points"
            | "x"
            | "y"
            | "width"
            | "height"
            | "rx"
            | "ry"
            | "cx"
            | "cy"
            | "r"
            | "x1"
            | "y1"
            | "x2"
            | "y2"
            | "viewBox"
            | "preserveAspectRatio" => {}
            // Nothing that changes the picture.
            "id" | "class" | "version" | "role" | "focusable" | "tabindex" | "baseProfile"
            | "pathLength" | "clip-rule" | "stroke-miterlimit" | "stroke-dashoffset"
            | "shape-rendering" | "overflow" | "enable-background" => {}
            _ if name == "xmlns"
                || name.contains(':')
                || name.starts_with("data-")
                || name.starts_with("aria-") => {}
            _ => return Err(format!("`{name}` of <{tag}> is not supported")),
        }
    }
    let attribute = |name: &str| {
        properties
            .iter()
            .find(|(n, _)| *n == name)
            .map(|&(_, value)| value)
    };
    let get = |name: &str| attribute(name).map_or(Ok(0.0), |v| length(name, v));

    let subpaths = match tag {
        "svg" | "g" => {
            for child in &element.children {
                if child.name == "svg" {
                    return Err("an <svg> inside an <svg> is not supported".into());
                }
                walk(child, style, shapes)?;
            }
            return Ok(());
        }
        "path" => path(attribute("d").unwrap_or_default())?,
        "line" => vec![Subpath {
            start: (get("x1")?, get("y1")?),
            segments: vec![Segment::Line((get("x2")?, get("y2")?))],
            closed: false,
        }],
        "circle" => {
            let r = get("r")?;
            ellipse(get("cx")?, get("cy")?, r, r)
        }
        "ellipse" => ellipse(get("cx")?, get("cy")?, get("rx")?, get("ry")?),
        "rect" => {
            let rx = attribute("rx").or_else(|| attribute("ry"));
            let rx = rx.map_or(Ok(0.0), |v| length("rx", v))?;
            let ry = attribute("ry").map_or(Ok(rx), |v| length("ry", v))?;
            rect(get("x")?, get("y")?, get("width")?, get("height")?, rx, ry)
        }
        _ => {
            let mut data = Data::new(attribute("points").unwrap_or_default());
            let mut points = Vec::new();
            while data.more() {
                points.push((data.number()?, data.number()?));
            }
            match points.split_first() {
                Some((&start, rest)) => vec![Subpath {
                    start,
                    segments: rest.iter().copied().map(Segment::Line).collect(),
                    closed: tag == "polygon",
                }],
                None => Vec::new(),
            }
        }
    };
    if !element
        .children
        .iter()
        .all(|c| matches!(c.name.as_str(), "title" | "desc" | "metadata") || c.name.contains(':'))
    {
        return Err(format!("elements inside <{tag}> are not supported"));
    }
    let stroked = style.stroke && style.width > 0.0;
    if subpaths.is_empty() || !(style.fill || stroked) {
        return Ok(());
    }
    let matrix = style.matrix;
    let subpaths: Vec<Subpath> = subpaths
        .into_iter()
        .map(|mut subpath| {
            subpath.start = matrix.point(subpath.start);
            for segment in &mut subpath.segments {
                *segment = match *segment {
                    Segment::Line(a) => Segment::Line(matrix.point(a)),
                    Segment::Quad(a, b) => Segment::Quad(matrix.point(a), matrix.point(b)),
                    Segment::Cubic(a, b, c) => {
                        Segment::Cubic(matrix.point(a), matrix.point(b), matrix.point(c))
                    }
                };
            }
            subpath
        })
        .collect();
    if style.fill {
        shapes.push(Shape {
            subpaths: subpaths.clone(),
            paint: Paint::Fill(style.even_odd),
            // A fill under a stroke stays where it is: the two would be moved
            // by different amounts.
            snap: !stroked,
        });
    }
    if stroked {
        let scale = matrix.uniform_scale().ok_or(
            "a stroke that a transform stretches or skews would not be equally wide everywhere",
        )?;
        let tenths = (style.width * scale * 10.0).round();
        if !(1.0..=255.0).contains(&tenths) {
            return Err(format!(
                "a stroke {} units wide of a 24 unit icon cannot be stored",
                style.width * scale
            ));
        }
        shapes.push(Shape {
            subpaths,
            paint: Paint::Stroke(tenths as u8),
            snap: true,
        });
    }
    Ok(())
}

/// The map from the `viewBox` of the file to the grid, centred.
fn view_box(svg: &Element) -> Result<Matrix, String> {
    let attribute = |name: &str| {
        svg.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    };
    if attribute("preserveAspectRatio").is_some_and(|v| v.trim() != "xMidYMid meet") {
        return Err("`preserveAspectRatio` is not supported".into());
    }
    let [x, y, w, h] = match attribute("viewBox") {
        Some(text) => {
            let mut data = Data::new(text);
            let mut next = || data.number();
            [next()?, next()?, next()?, next()?]
        }
        None => match (attribute("width"), attribute("height")) {
            (Some(w), Some(h)) => [0.0, 0.0, length("width", w)?, length("height", h)?],
            _ => return Err("the <svg> needs a `viewBox`".into()),
        },
    };
    if !(w > 0.0 && h > 0.0) {
        return Err("the `viewBox` is empty".into());
    }
    let scale = GRID / w.max(h);
    Ok(Matrix([
        scale,
        0.0,
        0.0,
        scale,
        (GRID - w * scale) / 2.0 - x * scale,
        (GRID - h * scale) / 2.0 - y * scale,
    ]))
}

type Q = (u8, u8);

fn quantize((x, y): Pt) -> Result<Q, String> {
    let one = |v: f64| {
        let q = (v * 10.0 + 0.5).floor();
        (0.0..=GRID * 10.0).contains(&q).then_some(q as u8)
    };
    one(x).zip(one(y)).ok_or_else(|| {
        format!("the point {x:.2} {y:.2} of the 24 unit grid is outside the `viewBox`")
    })
}

struct Op {
    kind: u8,
    points: Vec<Q>,
    snap: bool,
}

/// Quantise, then mark which points pixel snapping may move.
fn encode_shapes(shapes: &[Shape]) -> Result<Vec<u8>, String> {
    // Strokes of the normal width first, then other widths, then each fill.
    let mut order: Vec<&Shape> = shapes.iter().collect();
    order.sort_by_key(|shape| match shape.paint {
        Paint::Stroke(NORMAL_WIDTH) => (0, 0),
        Paint::Stroke(width) => (1, width),
        Paint::Fill(_) => (2, 0),
    });
    let mut ops: Vec<Op> = Vec::new();
    let mut dots = Vec::new();
    let mut paint = Paint::Stroke(NORMAL_WIDTH);
    for shape in order {
        // Each filled element is filled on its own, as in the file.
        if shape.paint != paint || matches!(shape.paint, Paint::Fill(_)) {
            paint = shape.paint;
            let (kind, value) = match paint {
                Paint::Stroke(width) => (WIDTH, width),
                Paint::Fill(even_odd) => (FILL, u8::from(even_odd)),
            };
            // The value travels as half a point; see the output below.
            ops.push(Op {
                kind,
                points: vec![(value, 0)],
                snap: false,
            });
        }
        let snap = shape.snap;
        for subpath in &shape.subpaths {
            let first = quantize(subpath.start)?;
            ops.push(Op {
                kind: MOVE,
                points: vec![first],
                snap,
            });
            let mut pos = first;
            let mut kept = 0;
            for segment in &subpath.segments {
                let (kind, points) = match *segment {
                    Segment::Line(a) => (LINE, vec![quantize(a)?]),
                    Segment::Quad(a, b) => (QUAD, vec![quantize(a)?, quantize(b)?]),
                    Segment::Cubic(a, b, c) => {
                        (CUBIC, vec![quantize(a)?, quantize(b)?, quantize(c)?])
                    }
                };
                if points.iter().all(|&p| p == pos) {
                    continue;
                }
                pos = points[points.len() - 1];
                ops.push(Op { kind, points, snap });
                kept += 1;
            }
            if subpath.closed {
                ops.push(Op {
                    kind: CLOSE,
                    points: Vec::new(),
                    snap,
                });
            } else if kept == 0 && matches!(paint, Paint::Stroke(_)) {
                // A dot: give it a direction so every backend draws its round caps.
                let x = if first.0 < 240 {
                    first.0 + 1
                } else {
                    first.0 - 1
                };
                let end = (x, first.1);
                ops.push(Op {
                    kind: LINE,
                    points: vec![end],
                    snap,
                });
                dots.push(end);
            }
        }
    }
    // A coordinate is snappable when a horizontal or vertical stroke (or the
    // extreme of a curve) uses it. Every point sharing it moves together, so
    // joints stay closed.
    let (mut xs, mut ys) = ([false; 256], [false; 256]);
    let (mut pos, mut start) = ((0, 0), (0, 0));
    for op in &ops {
        if op.kind == MOVE {
            pos = op.points[0];
            start = pos;
            continue;
        }
        if op.kind > CLOSE {
            continue;
        }
        let end = if op.kind == CLOSE {
            start
        } else {
            op.points[op.points.len() - 1]
        };
        let leaving = op.points.first().copied().unwrap_or(end);
        let arriving = if op.points.len() > 1 {
            op.points[op.points.len() - 2]
        } else {
            pos
        };
        if op.snap {
            for (at, toward) in [(pos, leaving), (end, arriving)] {
                if at != toward {
                    xs[usize::from(at.0)] |= at.0 == toward.0;
                    ys[usize::from(at.1)] |= at.1 == toward.1;
                }
            }
        }
        pos = end;
    }
    for (x, y) in dots {
        xs[usize::from(x)] = true;
        ys[usize::from(y)] = true;
    }
    let mut out = Vec::new();
    for op in ops {
        if op.kind > CLOSE {
            out.extend([op.kind, op.points[0].0]);
            continue;
        }
        let mut head = op.kind;
        if let Some(&(x, y)) = op.points.last().filter(|_| op.snap) {
            if xs[usize::from(x)] {
                head |= SNAP_X;
            }
            if ys[usize::from(y)] {
                head |= SNAP_Y;
            }
        }
        out.push(head);
        for (x, y) in op.points {
            out.extend([x, y]);
        }
    }
    Ok(out)
}

/// The data of `Icon::from_data` for the text of an SVG file.
pub(crate) fn encode(svg: &str) -> Result<Vec<u8>, String> {
    let mut xml = Xml {
        rest: svg.trim_start_matches('\u{feff}'),
    };
    xml.skip_to_tag()?;
    let root = xml.element(0)?;
    if root.name != "svg" {
        return Err(format!("this is a <{}>, not an <svg>", root.name));
    }
    let style = Style {
        // SVG paints black when nothing is said, which in an icon set means the
        // colour of the icon.
        fill: true,
        stroke: false,
        width: 1.0,
        even_odd: false,
        matrix: view_box(&root)?,
    };
    let mut shapes = Vec::new();
    walk(&root, style, &mut shapes)?;
    if shapes.is_empty() {
        return Err("nothing in this file would be drawn".into());
    }
    encode_shapes(&shapes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroked(body: &str) -> Result<Vec<u8>, String> {
        encode(&format!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor"
                stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
        ))
    }

    #[test]
    fn a_line_snaps_across_its_direction() {
        assert_eq!(
            stroked(r#"<line x1="2" y1="5" x2="22" y2="5"/>"#).unwrap(),
            [0x20, 20, 50, 0x21, 220, 50]
        );
    }

    #[test]
    fn a_group_transform_moves_its_children() {
        let moved = stroked(r#"<g transform="translate(2 3)"><path d="M0 2H10"/></g>"#);
        assert_eq!(moved, stroked(r#"<path d="M2 5H12"/>"#));
        let turned = stroked(r#"<path transform="rotate(90 12 12)" d="M2 12H22"/>"#);
        assert_eq!(turned, stroked(r#"<path d="M12 2V22"/>"#));
    }

    #[test]
    fn a_view_box_is_scaled_to_the_grid() {
        let small = encode(r#"<svg viewBox="0 0 12 12"><path d="M1 1H11V11Z"/></svg>"#);
        let large = encode(r#"<svg viewBox="0 0 24 24"><path d="M2 2H22V22Z"/></svg>"#);
        assert_eq!(small, large);
    }

    #[test]
    fn a_fill_and_another_width_are_marked() {
        let filled =
            encode(r#"<svg viewBox="0 0 24 24"><path fill-rule="evenodd" d="M2 2H22V22Z"/></svg>"#)
                .unwrap();
        assert_eq!(filled[..2], [FILL, 1]);
        let thin = stroked(r#"<path stroke-width="1" d="M2 5H12"/>"#).unwrap();
        assert_eq!(thin[..2], [WIDTH, 10]);
        let nothing = r#"<path stroke="none" d="M0 0h24v24H0z"/><path d="M2 5H12"/>"#;
        assert_eq!(stroked(nothing), stroked(r#"<path d="M2 5H12"/>"#));
    }

    #[test]
    fn what_cannot_be_drawn_is_an_error() {
        for (body, part) in [
            (r#"<text>a</text>"#, "<text>"),
            (r#"<path fill="red" d="M2 2H4"/>"#, "currentColor"),
            (r#"<path opacity=".5" d="M2 2H4"/>"#, "opacity"),
            (
                r#"<path stroke-dasharray="2" d="M2 2H4"/>"#,
                "stroke-dasharray",
            ),
            (r#"<path stroke-linecap="butt" d="M2 2H4"/>"#, "round"),
            (r#"<path transform="scale(2 1)" d="M2 2H4"/>"#, "stretches"),
            (r#"<path d="M2 2H40"/>"#, "outside"),
            (r#"<path d="M2 2 L"/>"#, "bad data"),
            (r#"<path clip-path="url(#a)" d="M2 2H4"/>"#, "clip-path"),
            (r#"<g></g>"#, "nothing"),
        ] {
            let error = stroked(body).unwrap_err();
            assert!(error.contains(part), "{body}: {error}");
        }
        assert!(
            encode("<svg><path d='M0 0'/></svg>")
                .unwrap_err()
                .contains("viewBox")
        );
        assert!(encode("<svg viewBox='0 0 24 24'><g></svg>").is_err());
    }
}
