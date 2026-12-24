use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, Memo, ReactiveProp, ReadSignal, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// Anything that can supply text to a `Label` â€” either static text or a reactive closure.
pub trait IntoTextSource {
    fn into_text_source(self) -> TextSource;
}

#[derive(Clone)]
pub enum TextSource {
    Static(String),
    Dynamic(std::rc::Rc<dyn Fn() -> String + 'static>),
}

impl std::fmt::Debug for TextSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Static(text) => f.debug_tuple("Static").field(text).finish(),
            Self::Dynamic(_) => f.write_str("Dynamic(..)"),
        }
    }
}

impl TextSource {
    pub fn eval(&self) -> String {
        match self {
            Self::Static(s) => s.clone(),
            Self::Dynamic(f) => f(),
        }
    }
}

impl IntoTextSource for &str {
    fn into_text_source(self) -> TextSource {
        TextSource::Static(self.to_owned())
    }
}

impl IntoTextSource for String {
    fn into_text_source(self) -> TextSource {
        TextSource::Static(self)
    }
}

impl IntoTextSource for &String {
    fn into_text_source(self) -> TextSource {
        self.as_str().into_text_source()
    }
}

impl IntoTextSource for Box<str> {
    fn into_text_source(self) -> TextSource {
        TextSource::Static(self.into())
    }
}

impl IntoTextSource for std::borrow::Cow<'_, str> {
    fn into_text_source(self) -> TextSource {
        TextSource::Static(self.into_owned())
    }
}

impl<F: Fn() -> String + 'static> IntoTextSource for F {
    fn into_text_source(self) -> TextSource {
        TextSource::Dynamic(std::rc::Rc::new(self))
    }
}

impl IntoTextSource for TextSource {
    fn into_text_source(self) -> TextSource {
        self
    }
}

impl IntoTextSource for ReactiveProp<String> {
    fn into_text_source(self) -> TextSource {
        match self {
            ReactiveProp::Static(value) => TextSource::Static(value),
            ReactiveProp::Dynamic(read) => TextSource::Dynamic(std::rc::Rc::new(move || read())),
        }
    }
}

macro_rules! signal_text_sources {
    ($($signal:ident),+ $(,)?) => {$(
        impl IntoTextSource for $signal<String> {
            fn into_text_source(self) -> TextSource {
                self.into_reactive().into_text_source()
            }
        }
    )+};
}

signal_text_sources!(RwSignal, ReadSignal, Memo);

pub struct Label {
    modifiers: sagui_core::tree::Modifiers,
    source: TextSource,
    font_size: ReactiveProp<f64>,
    font_family: ReactiveProp<FontFamily>,
    font_weight: ReactiveProp<FontWeight>,
    color: ReactiveProp<Option<Color>>,
    muted: ReactiveProp<bool>,
    trimming: ReactiveProp<crate::rich_text::TextTrimming>,
}

/// Creates a `Label` from static text or a reactive closure (`move || format!(...)`).
pub fn label(text: impl IntoTextSource) -> Label {
    Label {
        modifiers: Default::default(),
        source: text.into_text_source(),
        font_size: ReactiveProp::Static(14.0),
        font_family: ReactiveProp::Static(FontFamily::System),
        font_weight: ReactiveProp::Static(FontWeight::Normal),
        color: ReactiveProp::Static(None),
        muted: ReactiveProp::Static(false),
        trimming: ReactiveProp::Static(crate::rich_text::TextTrimming::None),
    }
}

impl Label {
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = size.into_reactive().map(|size| size.max(0.0));
        self
    }

    pub fn bold(self) -> Self {
        self.font_weight(FontWeight::Bold)
    }

    pub fn font_weight(mut self, weight: impl IntoReactive<FontWeight>) -> Self {
        self.font_weight = weight.into_reactive();
        self
    }

    pub fn monospace(self) -> Self {
        self.family(FontFamily::Monospace)
    }

    pub fn font_family(self, family: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.family(FontFamily::named(family))
    }

    pub fn family(mut self, family: impl IntoReactive<FontFamily>) -> Self {
        self.font_family = family.into_reactive();
        self
    }

    pub fn color(mut self, color: impl IntoReactive<Color>) -> Self {
        self.color = color.into_reactive().map(Some);
        self
    }

    pub fn muted(self) -> Self {
        self.muted_when(true)
    }

    pub fn muted_when(mut self, muted: impl IntoReactive<bool>) -> Self {
        self.muted = muted.into_reactive();
        self
    }

    /// Text trimming when the label is arranged narrower than its desired width
    /// (MewUI `TextBlock.TextTrimming`). `CharacterEllipsis` ends overflowed text
    /// with an ellipsis instead of a hard clip. Default `None` — clipping only.
    pub fn trimming(mut self, trimming: impl IntoReactive<crate::rich_text::TextTrimming>) -> Self {
        self.trimming = trimming.into_reactive();
        self
    }
}

struct LabelWidget {
    source: Label,
    cached_text: String,
    font_size: f64,
    font: FontSpec,
    color: Option<Color>,
    muted: bool,
    layout_changed: bool,
    text_size: Size,
    trimming: crate::rich_text::TextTrimming,
    /// Arranged width and the ellipsized text for it, when trimming applies.
    trimmed: Option<(f64, String)>,
}

impl Label {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Label {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                LabelWidget {
                    source: self,
                    cached_text: String::new(),
                    font_size: 14.0,
                    font: FontSpec::default(),
                    color: None,
                    muted: false,
                    layout_changed: false,
                    text_size: Size::ZERO,
                    trimming: crate::rich_text::TextTrimming::None,
                    trimmed: None,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for LabelWidget {
    fn reactive_invalidation(&self) -> sagui_core::tree::ReactiveInvalidation {
        if self.layout_changed {
            sagui_core::tree::ReactiveInvalidation::Layout
        } else {
            sagui_core::tree::ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let source = &self.source;
            let text_changed = match &source.source {
                TextSource::Static(text) => {
                    if *text != self.cached_text {
                        text.clone_into(&mut self.cached_text);
                        true
                    } else {
                        false
                    }
                }
                TextSource::Dynamic(read) => {
                    let text = read();
                    let changed = text != self.cached_text;
                    self.cached_text = text;
                    changed
                }
            };
            self.layout_changed = text_changed
                | source.font_size.update(&mut self.font_size)
                | source.font_family.update(&mut self.font.family)
                | source.font_weight.update(&mut self.font.weight)
                | source.trimming.update(&mut self.trimming);
            self.layout_changed
                | source.color.update(&mut self.color)
                | source.muted.update(&mut self.muted)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        // Measure with the exact font (family + weight) used to paint, so bold or
        // monospace labels don't overlap their siblings.
        self.text_size = cx.measure_text_styled(&self.cached_text, self.font_size, &self.font);
        self.trimmed = None;
        // MewUI contract: never report a desired size larger than the offered
        // constraints; painting clips overflow so the label never inks outside its
        // arranged bounds.
        constraints.constrain(self.text_size)
    }

    /// When arranged narrower than the natural width and trimming is enabled, ellipsizes
    /// the overflow. Otherwise the full text is painted and clipping handles the rest.
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        let width = bounds.width();
        if self.trimming == crate::rich_text::TextTrimming::None
            || self.text_size.width <= width + 0.5
        {
            self.trimmed = None;
        } else if self.trimmed.as_ref().is_none_or(|(w, _)| *w != width) {
            let measure = |s: &str| cx.measure_text_styled(s, self.font_size, &self.font).width;
            let text =
                crate::rich_text::trim_line(&self.cached_text, width, self.trimming, &measure);
            self.trimmed = Some((width, text));
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = self.color.unwrap_or_else(|| {
            if self.muted {
                cx.theme().colors.muted
            } else {
                cx.theme().colors.text
            }
        });
        let paint_text = |cx: &mut PaintCx<'_>| {
            cx.draw_text_styled(
                match &self.trimmed {
                    Some((_, text)) => text.clone(),
                    None => self.cached_text.clone(),
                },
                Point::new(bounds.x0, bounds.y0),
                self.font_size,
                self.font.clone(),
                color,
            );
        };
        // Clip only when actually overflowing — avoids clip-command bloat in the
        // common case where the label fits its arranged bounds.
        if self.text_size.width > bounds.width() + 0.5
            || self.text_size.height > bounds.height() + 0.5
        {
            cx.with_clip(bounds, paint_text);
        } else {
            paint_text(cx);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Label);
        node.set_value(self.cached_text.clone());
        Some(node)
    }
}
