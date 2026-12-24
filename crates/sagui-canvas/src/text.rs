//! Text measured by the browser, cached because each measurement leaves WebAssembly.

use crate::css;
use sagui_core::geometry::Size;
use sagui_core::render::TextMeasurer;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

/// Widths kept for one font before they are forgotten.
const CACHED_WIDTHS: usize = 4096;

pub(crate) struct Face {
    family: FontFamily,
    weight: FontWeight,
    italic: bool,
    size: f64,
    /// The CSS `font` shorthand that draws this face.
    pub css: Rc<str>,
    /// From the top of a line to the baseline.
    pub ascent: f64,
    height: f64,
    widths: HashMap<Box<str>, f64>,
}

struct Text {
    context: CanvasRenderingContext2d,
    system: String,
    faces: Vec<Face>,
    generation: u64,
}

thread_local! {
    static TEXT: RefCell<Option<Text>> = const { RefCell::new(None) };
    /// Counts what makes earlier measurements and pixels stale.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn generation() -> u64 {
    GENERATION.get()
}

pub(crate) fn invalidate() {
    GENERATION.set(GENERATION.get() + 1);
}

pub(crate) fn new_canvas() -> Option<HtmlCanvasElement> {
    web_sys::window()?
        .document()?
        .create_element("canvas")
        .ok()?
        .dyn_into()
        .ok()
}

pub(crate) fn context_of(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    canvas.get_context("2d").ok()??.dyn_into().ok()
}

fn with_text<R>(f: impl FnOnce(&mut Text) -> Option<R>) -> Option<R> {
    TEXT.with_borrow_mut(|text| {
        if text.is_none() {
            *text = Some(Text {
                context: context_of(&new_canvas()?)?,
                system: css::system_families(None, None),
                faces: Vec::new(),
                generation: generation(),
            });
        }
        f(text.as_mut()?)
    })
}

/// Runs `f` with the face for a font, asking the browser about it if it is new.
/// `None` without a document.
pub(crate) fn with_face<R>(
    family: &FontFamily,
    weight: FontWeight,
    italic: bool,
    size: f64,
    f: impl FnOnce(&CanvasRenderingContext2d, &mut Face) -> R,
) -> Option<R> {
    with_text(|text| {
        if text.generation != generation() {
            text.generation = generation();
            text.faces.clear();
        }
        let found = text.faces.iter().position(|face| {
            face.size == size
                && face.weight == weight
                && face.italic == italic
                && &face.family == family
        });
        let index = match found {
            Some(index) => index,
            None => {
                let css = css::font(&text.system, family, weight, italic, size);
                text.context.set_font(&css);
                let metrics = text.context.measure_text("Mg").ok()?;
                let ascent = metrics.font_bounding_box_ascent();
                let height = (ascent + metrics.font_bounding_box_descent()).max(size * 1.2);
                text.faces.push(Face {
                    family: family.clone(),
                    weight,
                    italic,
                    size,
                    css: css.into(),
                    ascent,
                    height,
                    widths: HashMap::new(),
                });
                text.faces.len() - 1
            }
        };
        Some(f(&text.context, &mut text.faces[index]))
    })
}

fn measure(text: &str, size: f64, font: &FontSpec) -> Size {
    let FontSpec {
        family,
        weight,
        italic,
    } = font;
    with_face(family, *weight, *italic, size, |context, face| {
        let width = match face.widths.get(text) {
            Some(&width) => width,
            None => {
                context.set_font(&face.css);
                let width = context.measure_text(text).map_or(0.0, |m| m.width());
                if face.widths.len() >= CACHED_WIDTHS {
                    face.widths.clear();
                }
                face.widths.insert(text.into(), width);
                width
            }
        };
        Size::new(width, face.height)
    })
    .unwrap_or_else(|| Size::new(0.0, size * 1.2))
}

/// Measures with the browser fonts that [`CanvasRenderer`](crate::CanvasRenderer) draws with.
pub struct CanvasTextMeasurer(());

impl CanvasTextMeasurer {
    /// `family` replaces the system UI font, and `font_bytes` (TTF, OTF or WOFF)
    /// replaces both. The bytes serve every weight: a variable font varies, and a
    /// single static face is drawn as it is, so semibold and bold look like it. The bytes may load in the background: the renderer shows only
    /// the window colour until they are ready. The choice is shared by the whole page.
    pub fn new(family: Option<&str>, font_bytes: Option<&[u8]>) -> Self {
        let app_font = font_bytes.map(crate::renderer::load_font);
        let system = css::system_families(family, app_font.as_deref());
        with_text(|text| {
            if text.system != system {
                text.system = system;
                invalidate();
            }
            Some(())
        });
        Self(())
    }
}

impl TextMeasurer for CanvasTextMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        measure(text, font_size, &FontSpec::default())
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        measure(text, font_size, font)
    }

    fn baseline(&self, font_size: f64, font: &FontSpec) -> Option<f64> {
        let FontSpec {
            family,
            weight,
            italic,
        } = font;
        with_face(family, *weight, *italic, font_size, |_, face| face.ascent)
    }
}
