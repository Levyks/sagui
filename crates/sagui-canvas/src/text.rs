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
    /// Letter spacing in thousandths of the size, and tabular digits.
    spacing: (i16, bool),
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
    font: &FontSpec,
    size: f64,
    f: impl FnOnce(&CanvasRenderingContext2d, &mut Face) -> R,
) -> Option<R> {
    let (family, weight, italic) = (&font.family, font.weight, font.italic);
    let spacing = (font.spacing, font.tabular);
    with_text(|text| {
        if text.generation != generation() {
            text.generation = generation();
            text.faces.clear();
        }
        let found = text.faces.iter().position(|face| {
            face.size == size
                && face.weight == weight
                && face.italic == italic
                && face.spacing == spacing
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
                    spacing,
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

/// Sets the context's letter spacing. A browser without the property gets a
/// plain one, which neither measures nor draws with it.
pub(crate) fn set_letter_spacing(context: &CanvasRenderingContext2d, pixels: f64) {
    let _ = js_sys::Reflect::set(
        context,
        &"letterSpacing".into(),
        &format!("{pixels}px").into(),
    );
}

/// Hands `piece` the parts of `text` with where each starts, and returns the
/// width of all. With tabular digits each digit is a part of its own, centred
/// in the width of the widest one; the canvas cannot ask a font for them.
pub(crate) fn pieces(
    context: &CanvasRenderingContext2d,
    text: &str,
    tabular: bool,
    mut piece: impl FnMut(&str, f64),
) -> f64 {
    let width = |part: &str| context.measure_text(part).map_or(0.0, |m| m.width());
    if !tabular || !text.bytes().any(|b| b.is_ascii_digit()) {
        piece(text, 0.0);
        return width(text);
    }
    let digits = std::array::from_fn::<f64, 10, _>(|i| width(&i.to_string()));
    let cell = digits.into_iter().fold(0.0, f64::max);
    // Digits which already share a width leave the text whole.
    if digits.iter().all(|own| cell - own < 0.01) {
        piece(text, 0.0);
        return width(text);
    }
    let mut x = 0.0;
    let mut rest = text;
    while !rest.is_empty() {
        let digit = rest.as_bytes()[0].is_ascii_digit();
        let end = if digit {
            1
        } else {
            rest.find(|c: char| c.is_ascii_digit())
                .unwrap_or(rest.len())
        };
        let (part, after) = rest.split_at(end);
        let own = width(part);
        piece(part, x + if digit { (cell - own) / 2.0 } else { 0.0 });
        x += if digit { cell } else { own };
        rest = after;
    }
    x
}

fn measure(text: &str, size: f64, font: &FontSpec) -> Size {
    with_face(font, size, |context, face| {
        let width = match face.widths.get(text) {
            Some(&width) => width,
            None => {
                context.set_font(&face.css);
                set_letter_spacing(context, font.spacing_at(size));
                let width = match font.tabular {
                    true => pieces(context, text, true, |_, _| {}),
                    false => context.measure_text(text).map_or(0.0, |m| m.width()),
                };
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
        // A family the application brought by name wins over its `font_bytes`.
        let named = family.is_some_and(crate::renderer::is_registered);
        let app_font = font_bytes
            .filter(|_| !named)
            .map(crate::renderer::load_font);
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
        with_face(font, font_size, |_, face| face.ascent)
    }
}
