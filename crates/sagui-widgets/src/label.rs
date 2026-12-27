use crate::cut_tip::{CutTip, MakeCutTip};
use crate::rich_text::{inked_width, overhang};
use crate::text_role::{TextRole, Tone, text_color};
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
#[non_exhaustive]
pub enum TextSource {
    Static(String),
    Dynamic(sagui_core::held::Shared<dyn Fn() -> String>),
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

impl IntoReactive<String> for TextSource {
    fn into_reactive(self) -> ReactiveProp<String> {
        match self {
            Self::Static(text) => ReactiveProp::Static(text),
            Self::Dynamic(read) => {
                ReactiveProp::Dynamic(sagui_core::held::Shared::new(std::rc::Rc::new(move || {
                    read()
                })))
            }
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
        TextSource::Dynamic(sagui_core::held::Shared::new(std::rc::Rc::new(self)))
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
            ReactiveProp::Dynamic(read) => {
                TextSource::Dynamic(sagui_core::held::Shared::new(std::rc::Rc::new(move || {
                    read()
                })))
            }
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

pub struct Label(Box<LabelParts>);
boxed_builder!(Label, LabelParts);

#[doc(hidden)]
pub struct LabelParts {
    modifiers: sagui_core::tree::Modifiers,
    source: TextSource,
    role: TextRole,
    tone: Tone,
    font_size: Option<ReactiveProp<f64>>,
    font_family: ReactiveProp<FontFamily>,
    font_weight: Option<ReactiveProp<FontWeight>>,
    italic: bool,
    tabular: bool,
    letter_spacing: ReactiveProp<i16>,
    color: ReactiveProp<Option<Color>>,
    muted: ReactiveProp<bool>,
    trimming: ReactiveProp<crate::rich_text::TextTrimming>,
    /// Set by [`trimming`](Label::trimming).
    cutter: Option<crate::rich_text::Cutter>,
    /// Set with a family of its own.
    level: Option<Level>,
    /// Set by [`tooltip_when_cut`](Label::tooltip_when_cut).
    tip: Option<MakeCutTip>,
    /// A built-in text that follows the language.
    message: Option<sagui_core::localization::Message>,
}

/// A label with one of the built-in texts.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub(crate) fn localized_label(message: sagui_core::localization::Message) -> Label {
    let mut view = label("");
    view.message = Some(message);
    view
}

/// Creates a `Label` from static text or a reactive closure (`move || format!(...)`).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn label(text: impl IntoTextSource) -> Label {
    make(text.into_text_source())
}
#[inline(never)]
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
fn make(source: TextSource) -> Label {
    Label(Box::new(LabelParts {
        modifiers: Default::default(),
        source,
        role: TextRole::Body,
        tone: Tone::Plain,
        font_size: None,
        font_family: ReactiveProp::Static(FontFamily::System),
        font_weight: None,
        italic: false,
        tabular: false,
        letter_spacing: ReactiveProp::Static(0),
        color: ReactiveProp::Static(None),
        muted: ReactiveProp::Static(false),
        trimming: ReactiveProp::Static(crate::rich_text::TextTrimming::None),
        cutter: None,
        level: None,
        tip: None,
        message: None,
    }))
}

impl Label {
    text_presets!();

    #[inline(never)]
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive().map(|size| size.max(0.0)));
        self
    }

    #[inline(never)]
    pub fn bold(self) -> Self {
        self.font_weight(FontWeight::Bold)
    }

    #[inline(never)]
    pub fn font_weight(mut self, weight: impl IntoReactive<FontWeight>) -> Self {
        self.font_weight = Some(weight.into_reactive());
        self
    }

    /// Slanted text, in the family's italic face if it has one.
    #[inline(never)]
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Digits of equal width, so that a changing number does not move.
    ///
    /// ```
    /// use sagui_widgets::label;
    ///
    /// let total = label("1,204.50").tabular_digits();
    /// ```
    #[inline(never)]
    pub fn tabular_digits(mut self) -> Self {
        self.tabular = true;
        self
    }

    /// Extra space after every character, in thousandths of the font size; a
    /// negative value moves them together. It counts in measuring, wrapping and
    /// trimming.
    ///
    /// ```
    /// use sagui_widgets::label;
    ///
    /// let kicker = label("OVERVIEW").letter_spacing(80);
    /// ```
    #[inline(never)]
    pub fn letter_spacing(mut self, spacing: impl IntoReactive<i16>) -> Self {
        self.letter_spacing = spacing.into_reactive();
        self
    }

    #[inline(never)]
    pub fn monospace(self) -> Self {
        self.family(FontFamily::Monospace)
    }

    #[inline(never)]
    pub fn font_family(self, family: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.family(FontFamily::named(family))
    }

    #[inline(never)]
    pub fn family(mut self, family: impl IntoReactive<FontFamily>) -> Self {
        self.font_family = family.into_reactive();
        self.level = Some(level);
        self
    }

    #[inline(never)]
    pub fn color(mut self, color: impl IntoReactive<Color>) -> Self {
        self.color = color.into_reactive().map(Some);
        self
    }

    #[inline(never)]
    pub fn muted(self) -> Self {
        self.muted_when(true)
    }

    #[inline(never)]
    pub fn muted_when(mut self, muted: impl IntoReactive<bool>) -> Self {
        self.muted = muted.into_reactive();
        self
    }

    /// Text trimming when the label is arranged narrower than its desired width
    /// (MewUI `TextBlock.TextTrimming`). `CharacterEllipsis` ends overflowed text
    /// with an ellipsis instead of a hard clip, and `MiddleEllipsis` keeps the
    /// start and the end. Default `None`, clipping only. Screen readers are always
    /// told the whole text.
    #[inline(never)]
    pub fn trimming(mut self, trimming: impl IntoReactive<crate::rich_text::TextTrimming>) -> Self {
        self.trimming = trimming.into_reactive();
        self.cutter = Some(crate::rich_text::shorten);
        self
    }

    /// Shows the whole text in a tooltip while it is cut, shortened or clipped, and
    /// not otherwise. A `.tooltip(..)` of your own wins over it.
    ///
    /// ```
    /// use sagui_widgets::{TextTrimming, label};
    ///
    /// let topic = label("devices.production.very.long.rpc.request")
    ///     .trimming(TextTrimming::MiddleEllipsis)
    ///     .tooltip_when_cut();
    /// ```
    #[inline(never)]
    pub fn tooltip_when_cut(mut self) -> Self {
        self.tip = Some(crate::cut_tip::cut_tip);
        self
    }
}

/// How far below the middle of its box a label of another face has its
/// baseline, compared with one in the interface font. Rows that line up their
/// controls move it by this, so that both stand on one line.
pub(crate) fn level(cx: &TreeLayoutCx<'_>, size: f64, font: &FontSpec, height: f64) -> f64 {
    let mut usual = font.clone();
    usual.family = FontFamily::default();
    let usual_height = cx.measure_text_styled("x", size, &usual).height;
    match (cx.text_baseline(size, font), cx.text_baseline(size, &usual)) {
        (Some(own), Some(other)) => (own - height * 0.5) - (other - usual_height * 0.5),
        _ => 0.0,
    }
}

/// [`level`], held by the views that were given a family.
pub(crate) type Level = fn(&TreeLayoutCx<'_>, f64, &FontSpec, f64) -> f64;

struct LabelWidget {
    /// Zero, except for a label of another face.
    drop: f64,
    source: Label,
    cached_text: String,
    /// Explicit values where set, otherwise what the theme gave at layout.
    font_size: f64,
    font: FontSpec,
    /// Height of the label's box; presets use the theme's line height.
    line_height: f64,
    color: Option<Color>,
    muted: bool,
    layout_changed: bool,
    text_size: Size,
    trimming: crate::rich_text::TextTrimming,
    /// Arranged width and the ellipsized text for it, when trimming applies.
    trimmed: Option<(f64, String)>,
    report: Option<CutTip>,
    /// What the bounds cut off, without an ellipsis or a tooltip to say so.
    unfit: f64,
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
        let mut font = FontSpec::default();
        font.italic = self.italic;
        font.tabular = self.tabular;
        let tip = self.tip;
        let (report, attach) = tip.map(|make| make()).unzip();
        let id = {
            tree.insert_widget(
                LabelWidget {
                    drop: 0.0,
                    source: self,
                    cached_text: String::new(),
                    font_size: 0.0,
                    font,
                    line_height: 0.0,
                    color: None,
                    muted: false,
                    layout_changed: false,
                    text_size: Size::ZERO,
                    trimming: crate::rich_text::TextTrimming::None,
                    trimmed: None,
                    report,
                    unfit: 0.0,
                },
                SmallVec::new(),
            )
        };
        if let Some(attach) = attach {
            attach(tree, id);
        }
        modifiers.apply(tree, id)
    }
}

impl Widget for LabelWidget {
    fn localization_changed(&mut self, localization: &sagui_core::localization::Localization) {
        if let Some(message) = self.source.message {
            let text = localization.message(message).to_owned();
            self.cached_text.clone_from(&text);
            self.source.source = TextSource::Static(text);
            self.trimmed = None;
        }
    }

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
                | source
                    .font_size
                    .as_ref()
                    .is_some_and(|size| size.update(&mut self.font_size))
                | source.font_family.update(&mut self.font.family)
                | source.letter_spacing.update(&mut self.font.spacing)
                | source
                    .font_weight
                    .as_ref()
                    .is_some_and(|weight| weight.update(&mut self.font.weight))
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
        let style = self.source.role.style(cx.theme());
        if self.source.font_size.is_none() {
            self.font_size = f64::from(style.size);
        }
        if self.source.font_weight.is_none() {
            self.font.weight = style.weight;
        }
        self.text_size = cx.measure_text_styled(&self.cached_text, self.font_size, &self.font);
        self.text_size.width = inked_width(self.text_size.width, &self.font, self.font_size);
        // Plain labels keep the font's own height, so they line up as before.
        self.line_height = self.text_size.height;
        if self.source.role != TextRole::Body && self.source.font_size.is_none() {
            self.line_height = self.line_height.max(f64::from(style.line_height));
        }
        if let Some(level) = self.source.level {
            self.drop = level(cx, self.font_size, &self.font, self.text_size.height);
        }
        self.trimmed = None;
        let told = self.report.is_some() || self.trimming != crate::rich_text::TextTrimming::None;
        self.unfit = if told {
            0.0
        } else {
            cx.cut_off(self.text_size.width, constraints)
        };
        // MewUI contract: never report a desired size larger than the offered
        // constraints; painting clips overflow so the label never inks outside its
        // arranged bounds.
        constraints.constrain(Size::new(self.text_size.width, self.line_height))
    }

    /// When arranged narrower than the natural width and trimming is enabled, ellipsizes
    /// the overflow. Otherwise the full text is painted and clipping handles the rest.
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        let width = bounds.width();
        let cutter = self
            .source
            .cutter
            .filter(|_| self.trimming != crate::rich_text::TextTrimming::None)
            .filter(|_| self.text_size.width > width + 0.5);
        if cutter.is_none() {
            self.trimmed = None;
        } else if let Some(cut) = cutter
            && self.trimmed.as_ref().is_none_or(|(w, _)| *w != width)
        {
            let measure = |s: &str| {
                let advance = cx.measure_text_styled(s, self.font_size, &self.font).width;
                inked_width(advance, &self.font, self.font_size)
            };
            let text = cut(&self.cached_text, width, self.trimming, &measure);
            self.trimmed = Some((width, text));
        }
        if let Some(report) = &self.report {
            let cut =
                self.text_size.width > width + 0.5 || self.text_size.height > bounds.height() + 0.5;
            report(cut.then_some(self.cached_text.as_str()));
        }
    }

    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn control_box(&self, size: Size) -> (f64, f64) {
        (self.drop, size.height)
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(4.0 + overhang(&self.font, self.font_size), 4.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = text_color(cx.theme(), self.color, self.source.tone, self.muted);
        // Centre the text in a taller line box.
        let y = bounds.y0 + (self.line_height - self.text_size.height) * 0.5;
        let paint_text = |cx: &mut PaintCx<'_>| {
            cx.draw_text_styled(
                match &self.trimmed {
                    Some((_, text)) => text.clone(),
                    None => self.cached_text.clone(),
                },
                Point::new(bounds.x0, y),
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
            let mut clip = bounds;
            clip.x0 -= overhang(&self.font, self.font_size);
            cx.with_clip(clip, paint_text);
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
