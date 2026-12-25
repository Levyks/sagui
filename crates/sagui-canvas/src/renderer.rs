//! Replays a display list on a 2D context, telling it nothing it already knows.

use crate::{css, text};
use sagui_core::color::{Brush, Color, GradientStop, StrokeLineCap, StrokeLineJoin};
use sagui_core::geometry::{Rect, RoundedRect};
use sagui_core::render::{
    FillRule, ImageData, PathGeometry, PathOp, Damage, RenderCommand, RenderList, Renderer,
};
use sagui_core::style::FontSpec;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::f64::consts::TAU;
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::{Clamped, JsCast, JsValue, closure::Closure};
use web_sys::{
    CanvasGradient, CanvasRenderingContext2d, CanvasWindingRule, ContextAttributes2d, FontFace,
    FontFaceDescriptors, FontFaceLoadStatus, HtmlCanvasElement,
};

thread_local! {
    /// The family of the font given as bytes. Every copy of this module on a
    /// page has its own, or two applications would take each other's.
    static APP_FONT: String = format!("sagui-app-{}", (js_sys::Math::random() * 1e9) as u32);
    /// The names given to [`register_font`].
    static NAMES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Whether that family has its face.
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    /// Fonts given as bytes that the browser has not parsed yet.
    static LOADING: Cell<usize> = const { Cell::new(0) };
    /// Asks the host for a frame.
    static WAKE: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Everything already measured or drawn may be wrong now.
fn stale() {
    text::invalidate();
    // Outside the borrow: the host may call back into the renderer.
    if let Some(wake) = WAKE.with_borrow(Clone::clone) {
        wake();
    }
}

/// Registers the application's font bytes, once, and returns their family.
pub(crate) fn load_font(bytes: &[u8]) -> String {
    let family = APP_FONT.with(String::clone);
    if !REGISTERED.replace(true) {
        // Claiming every weight stops the browser from smearing a bold out of
        // a single face, and lets a variable font give its real ones.
        register(&family, bytes, "100 900", "normal");
    }
    family
}

/// Makes the TTF, OTF or WOFF file in `bytes` a face of the family `name` for
/// every canvas of the page. Text is measured and drawn again once the browser
/// has read it. A WOFF file counts as the family's only face.
pub fn register_font(name: &str, bytes: &[u8]) {
    let (weight, style) = match sagui_core::fonts::FaceInfo::read(bytes) {
        Some(info) => (
            match info.weight_range {
                Some((low, high)) => format!("{low} {high}"),
                None => info.weight.to_string(),
            },
            if info.italic { "italic" } else { "normal" },
        ),
        None => ("100 900".to_owned(), "normal"),
    };
    NAMES.with_borrow_mut(|names| names.push(name.to_owned()));
    register(name, bytes, &weight, style);
}

pub(crate) fn is_registered(name: &str) -> bool {
    NAMES.with_borrow(|names| names.iter().any(|known| known == name))
}

fn register(family: &str, bytes: &[u8], weight: &str, style: &str) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let descriptors = FontFaceDescriptors::new();
    descriptors.set_weight(weight);
    descriptors.set_style(style);
    // The browser copies the bytes out of WebAssembly memory here.
    let Ok(face) = FontFace::new_with_u8_array_and_descriptors(family, bytes, &descriptors) else {
        return;
    };
    let _ = document.fonts().add(&face);
    if face.status() == FontFaceLoadStatus::Loaded {
        return;
    }
    let Ok(promise) = face.load() else { return };
    LOADING.set(LOADING.get() + 1);
    // A font that cannot be parsed leaves the system font in its place.
    let done = Closure::<dyn FnMut(JsValue)>::new(|_| {
        LOADING.set(LOADING.get().saturating_sub(1));
        stale();
    });
    let _ = promise.then2(&done, &done);
    done.forget();
}

/// What the context was last told. Setting a value again still costs a call, and
/// for fonts and colours a parse.
#[derive(Clone, Default)]
struct State {
    fill: Option<Color>,
    stroke: Option<Color>,
    width: Option<f64>,
    cap: Option<StrokeLineCap>,
    join: Option<StrokeLineJoin>,
    dashed: bool,
    font: Option<(FontSpec, f64)>,
}

struct Picture {
    pixels: Arc<[u8]>,
    canvas: HtmlCanvasElement,
}

/// Draws frames on a canvas element with its 2D context.
pub struct CanvasRenderer {
    canvas: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
    size: (u32, u32),
    scale: f64,
    generation: u64,
    state: State,
    /// The states to return to, and the clip in force at each depth.
    saved: Vec<(State, Rect)>,
    clip: Rect,
    pictures: HashMap<(usize, u32, u32), Picture>,
    /// None for a canvas that is not on the page.
    _listening: Option<Listening>,
}

/// Has everything drawn again when the browser hands the canvas back or a font
/// arrives, for as long as the renderer lives.
struct Listening {
    canvas: HtmlCanvasElement,
    again: Closure<dyn FnMut()>,
}

impl Listening {
    fn to(canvas: &HtmlCanvasElement) -> Self {
        let again = Closure::<dyn FnMut()>::new(stale);
        let function = again.as_ref().unchecked_ref();
        let _ = canvas.add_event_listener_with_callback("contextrestored", function);
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            let _ = document
                .fonts()
                .add_event_listener_with_callback("loadingdone", function);
        }
        Self {
            canvas: canvas.clone(),
            again,
        }
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        let function = self.again.as_ref().unchecked_ref();
        let _ = self
            .canvas
            .remove_event_listener_with_callback("contextrestored", function);
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            let _ = document
                .fonts()
                .remove_event_listener_with_callback("loadingdone", function);
        }
    }
}

impl CanvasRenderer {
    /// Takes over `canvas`, which is made opaque. `wake` must ask for a new frame:
    /// it is called when a font arrives or the browser hands back a lost context.
    /// `None` if the canvas already has a context of another kind.
    pub fn new(canvas: HtmlCanvasElement, wake: impl Fn() + 'static) -> Option<Self> {
        let mut renderer = Self::plain(canvas)?;
        WAKE.set(Some(Rc::new(wake)));
        // Web fonts named by the page load when first used, and lost canvases
        // come back blank. Both need everything again.
        renderer._listening = Some(Listening::to(&renderer.canvas));
        Some(renderer)
    }

    /// Draws on a canvas that is not on the page, to be read with [`pixels`](Self::pixels).
    pub fn offscreen() -> Option<Self> {
        let document = web_sys::window()?.document()?;
        Self::plain(document.create_element("canvas").ok()?.dyn_into().ok()?)
    }

    /// The last frame as red, green, blue and opacity.
    pub fn pixels(&self) -> Option<Vec<u8>> {
        let (width, height) = (self.canvas.width(), self.canvas.height());
        let data = self
            .context
            .get_image_data(0.0, 0.0, f64::from(width), f64::from(height))
            .ok()?;
        Some(data.data().0)
    }

    fn plain(canvas: HtmlCanvasElement) -> Option<Self> {
        let options = ContextAttributes2d::new();
        options.set_alpha(false);
        let context = canvas
            .get_context_with_context_options("2d", &options)
            .ok()??
            .dyn_into()
            .ok()?;
        Some(Self {
            canvas,
            context,
            size: (0, 0),
            scale: 0.0,
            generation: text::generation(),
            state: State::default(),
            saved: Vec::new(),
            clip: Rect::ZERO,
            pictures: HashMap::new(),
            _listening: None,
        })
    }

    /// Whether fonts or the canvas changed since the last call. The host must then
    /// lay out and paint everything again.
    pub fn take_stale(&mut self) -> bool {
        let generation = text::generation();
        std::mem::replace(&mut self.generation, generation) != generation
    }

    fn save(&mut self) {
        self.context.save();
        self.saved.push((self.state.clone(), self.clip));
    }

    fn restore(&mut self) {
        if let Some((state, clip)) = self.saved.pop() {
            self.context.restore();
            self.state = state;
            self.clip = clip;
        }
    }

    /// Clips to all the parts at once, so that everything is drawn once.
    fn push_damage(&mut self, damage: Damage) {
        self.save();
        self.context.begin_path();
        let mut bounds = Rect::ZERO;
        for (i, &part) in damage.rects().iter().enumerate() {
            let rect = css::pixel_aligned(part, self.scale);
            bounds = if i == 0 { rect } else { bounds.union(rect) };
            self.context
                .rect(rect.x0, rect.y0, rect.width(), rect.height());
        }
        self.clip = self.clip.intersect(bounds);
        self.context.clip();
    }

    fn push_clip(&mut self, rect: Rect) {
        self.save();
        let rect = css::pixel_aligned(rect, self.scale);
        self.clip = self.clip.intersect(rect);
        self.context.begin_path();
        self.context.rect(
            rect.x0,
            rect.y0,
            rect.width().max(0.0),
            rect.height().max(0.0),
        );
        self.context.clip();
    }

    fn set_fill(&mut self, color: Color) {
        if self.state.fill != Some(color) {
            self.state.fill = Some(color);
            self.context.set_fill_style_str(&css_color(color));
        }
    }

    fn set_stroke(&mut self, color: Color) {
        if self.state.stroke != Some(color) {
            self.state.stroke = Some(color);
            self.context.set_stroke_style_str(&css_color(color));
        }
    }

    fn fill_brush(&mut self, brush: &Brush) {
        match self.gradient(brush) {
            Some(gradient) => {
                self.state.fill = None;
                self.context.set_fill_style_canvas_gradient(&gradient);
            }
            None => self.set_fill(brush.primary_color()),
        }
    }

    fn stroke_brush(&mut self, brush: &Brush) {
        match self.gradient(brush) {
            Some(gradient) => {
                self.state.stroke = None;
                self.context.set_stroke_style_canvas_gradient(&gradient);
            }
            None => self.set_stroke(brush.primary_color()),
        }
    }

    fn gradient(&self, brush: &Brush) -> Option<CanvasGradient> {
        // handles every Brush
        let (gradient, stops): (CanvasGradient, &[GradientStop]) = match brush {
            Brush::Solid(_) => return None,
            Brush::LinearGradient(g) => (
                self.context
                    .create_linear_gradient(g.start.x, g.start.y, g.end.x, g.end.y),
                &g.stops,
            ),
            Brush::RadialGradient(g) => {
                let (x, y) = (g.center.x, g.center.y);
                let radius = g.radius.max(1.0 / self.scale);
                (
                    self.context
                        .create_radial_gradient(x, y, 0.0, x, y, radius)
                        .ok()?,
                    &g.stops,
                )
            }
            _ => {
                debug_assert!(false, "a new Brush is not handled here");
                return None;
            }
        };
        if stops.is_empty() {
            return None;
        }
        for stop in stops {
            // Offsets outside the range throw.
            let offset = stop.offset.clamp(0.0, 1.0);
            let _ = gradient.add_color_stop(offset, &css_color(stop.color));
        }
        Some(gradient)
    }

    /// Sets how the next stroke looks. It is at least one device pixel wide.
    fn pen(&mut self, width: f64, cap: StrokeLineCap, join: StrokeLineJoin, dashes: &[f64]) {
        let width = width.max(1.0 / self.scale);
        if self.state.width != Some(width) {
            self.state.width = Some(width);
            self.context.set_line_width(width);
        }
        if self.state.cap != Some(cap) {
            self.state.cap = Some(cap);
            self.context.set_line_cap(match cap {
                StrokeLineCap::Flat => "butt",
                StrokeLineCap::Round => "round",
                StrokeLineCap::Square => "square",
            });
        }
        if self.state.join != Some(join) {
            self.state.join = Some(join);
            self.context.set_line_join(match join {
                StrokeLineJoin::Miter => "miter",
                StrokeLineJoin::Round => "round",
                StrokeLineJoin::Bevel => "bevel",
            });
        }
        if self.state.dashed || !dashes.is_empty() {
            self.state.dashed = !dashes.is_empty();
            let list = js_sys::Array::new();
            for &dash in dashes {
                list.push(&dash.max(0.5 / self.scale).into());
            }
            // The canvas repeats an odd count by itself.
            let _ = self.context.set_line_dash(&list);
        }
    }

    /// Starts a path holding a rectangle with corners of `radius`.
    fn box_path(&self, rect: Rect, radius: f64) {
        self.context.begin_path();
        let (w, h) = (rect.width(), rect.height());
        if radius > 0.0 {
            let _ = self
                .context
                .round_rect_with_f64(rect.x0, rect.y0, w, h, radius);
        } else {
            self.context.rect(rect.x0, rect.y0, w, h);
        }
    }

    fn fill_box(&mut self, rect: RoundedRect, brush: &Brush) {
        let bounds = rect.rect();
        let radius = rect.radii().top_left;
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return;
        }
        self.fill_brush(brush);
        if radius > 0.0 {
            self.box_path(bounds, radius);
            self.context.fill();
        } else {
            self.context
                .fill_rect(bounds.x0, bounds.y0, bounds.width(), bounds.height());
        }
    }

    /// Rectangle strokes occupy the inside of their bounds.
    fn stroke_box(&mut self, rect: RoundedRect, brush: &Brush, width: f64) {
        let bounds = rect.rect();
        if width <= 0.0 || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return;
        }
        let width = width.max(1.0 / self.scale);
        if bounds.width().min(bounds.height()) <= width * 2.0 {
            self.fill_box(rect, brush);
            return;
        }
        let half = width * 0.5;
        self.stroke_brush(brush);
        self.pen(width, StrokeLineCap::Flat, StrokeLineJoin::Miter, &[]);
        self.box_path(bounds.inset(-half), (rect.radii().top_left - half).max(0.0));
        self.context.stroke();
    }

    fn circle_path(&self, x: f64, y: f64, radius: f64) {
        self.context.begin_path();
        let _ = self.context.arc(x, y, radius.max(0.0), 0.0, TAU);
    }

    fn path(&self, path: &PathGeometry) {
        let c = &self.context;
        c.begin_path();
        // A path may start with a segment, which then starts at the origin.
        if !matches!(path.ops.first(), Some(PathOp::MoveTo(_))) {
            c.move_to(0.0, 0.0);
        }
        for &op in &path.ops {
            // handles every PathOp
            match op {
                PathOp::MoveTo(p) => c.move_to(p.x, p.y),
                PathOp::LineTo(p) => c.line_to(p.x, p.y),
                PathOp::QuadTo(a, p) => c.quadratic_curve_to(a.x, a.y, p.x, p.y),
                PathOp::CubicTo(a, b, p) => c.bezier_curve_to(a.x, a.y, b.x, b.y, p.x, p.y),
                PathOp::Close => c.close_path(),
                _ => debug_assert!(false, "a new PathOp is not handled here"),
            }
        }
    }

    fn image(&mut self, rect: Rect, image: &ImageData) {
        if image.width == 0 || image.height == 0 {
            return;
        }
        let key = (image.rgba.as_ptr() as usize, image.width, image.height);
        let picture = match self.pictures.entry(key) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(slot) => {
                let Some(picture) = upload(image) else { return };
                slot.insert(picture)
            }
        };
        let _ = self
            .context
            .draw_image_with_html_canvas_element_and_dw_and_dh(
                &picture.canvas,
                rect.x0,
                rect.y0,
                rect.width(),
                rect.height(),
            );
    }

    fn draw_text(&mut self, text: &str, x: f64, y: f64, size: f64, font: &FontSpec, color: Color) {
        let Some((css, ascent)) =
            text::with_face(font, size, |_, face| (face.css.clone(), face.ascent))
        else {
            return;
        };
        if !matches!(&self.state.font, Some((f, s)) if *s == size && f == font) {
            self.state.font = Some((font.clone(), size));
            self.context.set_font(&css);
            text::set_letter_spacing(&self.context, font.spacing_at(size));
        }
        self.set_fill(color);
        // A baseline between two pixels blurs the whole line.
        let baseline = ((y + ascent) * self.scale).round() / self.scale;
        let context = &self.context;
        if font.tabular {
            text::pieces(context, text, true, |part, at| {
                let _ = context.fill_text(part, x + at, baseline);
            });
        } else {
            let _ = context.fill_text(text, x, baseline);
        }
    }

    fn draw(&mut self, command: &RenderCommand) {
        // handles every RenderCommand
        match command {
            RenderCommand::PushClip(rect) => self.push_clip(*rect),
            RenderCommand::PopClip => self.restore(),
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
                self.set_stroke(*color);
                self.pen(*width, StrokeLineCap::Round, StrokeLineJoin::Miter, &[]);
                self.context.begin_path();
                self.context.move_to(p0.x, p0.y);
                self.context.line_to(p1.x, p1.y);
                self.context.stroke();
            }
            RenderCommand::FillCircle {
                center,
                radius,
                color,
            } => {
                self.set_fill(*color);
                self.circle_path(center.x, center.y, *radius);
                self.context.fill();
            }
            RenderCommand::StrokeCircle {
                center,
                radius,
                color,
                width,
            } => {
                self.set_stroke(*color);
                self.pen(*width, StrokeLineCap::Flat, StrokeLineJoin::Miter, &[]);
                self.circle_path(center.x, center.y, *radius);
                self.context.stroke();
            }
            RenderCommand::FillPath { path, brush } => {
                self.fill_brush(brush);
                self.path(path);
                match path.fill_rule {
                    FillRule::NonZero => self.context.fill(),
                    FillRule::EvenOdd => self
                        .context
                        .fill_with_canvas_winding_rule(CanvasWindingRule::Evenodd),
                }
            }
            RenderCommand::StrokePath { path, brush, style } => {
                self.stroke_brush(brush);
                self.pen(style.width, style.cap, style.join, &style.dash_pattern);
                self.path(path);
                self.context.stroke();
            }
            RenderCommand::DrawImage { rect, image } => self.image(*rect, image),
            RenderCommand::DrawText {
                text,
                origin,
                font_size,
                font,
                color,
            } => self.draw_text(text, origin.x, origin.y, *font_size, font, *color),
            _ => debug_assert!(false, "a new RenderCommand is not handled here"),
        }
    }
}

fn css_color(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
}

/// Keeps an image in a canvas of its own, which the browser can draw again cheaply.
fn upload(image: &ImageData) -> Option<Picture> {
    let data = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
        Clamped(image.pixels()?),
        image.width,
        image.height,
    )
    .ok()?;
    let canvas = text::new_canvas()?;
    canvas.set_width(image.width);
    canvas.set_height(image.height);
    text::context_of(&canvas)?
        .put_image_data(&data, 0.0, 0.0)
        .ok()?;
    Some(Picture {
        pixels: image.rgba.clone(),
        canvas,
    })
}

impl Renderer for CanvasRenderer {
    fn begin_frame(&mut self, width: u32, height: u32, dpi_scale: f64, clear: Color) {
        self.begin_frame_dirty(width, height, dpi_scale, clear, None);
    }

    fn begin_frame_dirty(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f64,
        clear: Color,
        dirty: Option<Damage>,
    ) {
        let resized = self.size != (width, height);
        let rescaled = self.scale != dpi_scale;
        if resized {
            // Changing the size empties the canvas and forgets all its settings.
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            self.size = (width, height);
            self.state = State::default();
        }
        if resized || rescaled {
            self.scale = dpi_scale;
            let _ = self
                .context
                .set_transform(dpi_scale, 0.0, 0.0, dpi_scale, 0.0, 0.0);
            // A right-to-left page must not move where text starts.
            self.context.set_text_align("left");
            // A right-to-left page must not move where text starts.
            self.context.set_text_align("left");
            // As sharp a corner as the software renderer draws.
            self.context.set_miter_limit(4.0);
        }
        self.clip = Rect::new(
            0.0,
            0.0,
            f64::from(width) / dpi_scale,
            f64::from(height) / dpi_scale,
        );
        if let Some(dirty) = dirty.filter(|_| !resized && !rescaled) {
            self.push_damage(dirty);
        }
        let area = self.clip;
        if clear.a < 255 {
            // Or the previous frame would show through.
            self.context
                .clear_rect(area.x0, area.y0, area.width(), area.height());
        }
        self.set_fill(clear);
        self.context
            .fill_rect(area.x0, area.y0, area.width(), area.height());
    }

    fn replay(&mut self, list: &RenderList) {
        // Wrong widths would flash by if text were drawn before its font.
        if LOADING.get() > 0 {
            return;
        }
        for command in list.commands() {
            if let Some(bounds) = css::bounds(command) {
                let seen = bounds.intersect(self.clip);
                if seen.width() <= 0.0 || seen.height() <= 0.0 {
                    continue;
                }
            }
            self.draw(command);
        }
    }

    fn end_frame(&mut self) {
        while !self.saved.is_empty() {
            self.restore();
        }
        // Images nothing else holds will not be drawn again.
        self.pictures
            .retain(|_, picture| Arc::strong_count(&picture.pixels) > 1);
    }
}
