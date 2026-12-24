//! Rich text controls: [`TextBlock`] (wrapping, ellipsis trimming, alignment, mnemonic
//! `AccessText`, selectable text) and [`MarkupTextBlock`] (inline styled/clickable [`Run`] spans).

use crate::label::{IntoTextSource, TextSource};
use crate::text_role::{TextRole, Tone, text_color};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextWrapping {
    #[default]
    NoWrap,
    Wrap,
    WrapWithOverflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextTrimming {
    #[default]
    None,
    CharacterEllipsis,
    WordEllipsis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlignment {
    #[default]
    Left,
    Center,
    Right,
}

macro_rules! static_text_reactive {
    ($($ty:ty),+ $(,)?) => {$(
        impl IntoReactive<$ty> for $ty {
            fn into_reactive(self) -> ReactiveProp<Self> {
                ReactiveProp::Static(self)
            }
        }
    )+};
}

static_text_reactive!(TextWrapping, TextTrimming, TextAlignment);

/// Multi-line capable text display with wrapping, ellipsis trimming, alignment, optional
/// `_` mnemonic underlining (`AccessText`), and click-to-copy selection.
pub struct TextBlock {
    muted: ReactiveProp<bool>,
    role: TextRole,
    tone: Tone,
    padding: ReactiveProp<Insets>,
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    font_size: Option<ReactiveProp<f64>>,
    font_family: ReactiveProp<FontFamily>,
    font_weight: Option<ReactiveProp<FontWeight>>,
    italic: bool,
    color: ReactiveProp<Option<Color>>,
    wrapping: ReactiveProp<TextWrapping>,
    trimming: ReactiveProp<TextTrimming>,
    alignment: ReactiveProp<TextAlignment>,
    mnemonic: ReactiveProp<bool>,
    underline: ReactiveProp<bool>,
    strikethrough: ReactiveProp<bool>,
    selectable: ReactiveProp<bool>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn text_block(text: impl IntoTextSource) -> TextBlock {
    TextBlock {
        muted: false.into_reactive(),
        role: TextRole::Body,
        tone: Tone::Plain,
        padding: ReactiveProp::Static(Insets::ZERO),
        modifiers: Default::default(),
        text: text.into_text_source(),
        font_size: None,
        font_family: ReactiveProp::Static(FontFamily::System),
        font_weight: None,
        italic: false,
        color: ReactiveProp::Static(None),
        wrapping: ReactiveProp::Static(TextWrapping::NoWrap),
        trimming: ReactiveProp::Static(TextTrimming::None),
        alignment: ReactiveProp::Static(TextAlignment::Left),
        mnemonic: ReactiveProp::Static(false),
        underline: ReactiveProp::Static(false),
        strikethrough: ReactiveProp::Static(false),
        selectable: ReactiveProp::Static(false),
    }
}

/// Shorthand for a mnemonic-enabled `AccessText` (`"_File"` underlines `'F'`).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn access_text(text: impl IntoTextSource) -> TextBlock {
    text_block(text).mnemonic(true)
}

impl TextBlock {
    pub fn muted(self) -> Self {
        self.muted_when(true)
    }
    pub fn muted_when(mut self, muted: impl IntoReactive<bool>) -> Self {
        self.muted = muted.into_reactive();
        self
    }
    pub fn font_family(self, family: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.family(FontFamily::named(family))
    }
    pub fn wrap(self) -> Self {
        self.wrapping(TextWrapping::Wrap)
    }
    text_presets!();

    /// Space between the block's edge and its text. Zero by default.
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive().map(|size| size.max(1.0)));
        self
    }

    pub fn bold(self) -> Self {
        self.font_weight(FontWeight::Bold)
    }

    pub fn font_weight(mut self, weight: impl IntoReactive<FontWeight>) -> Self {
        self.font_weight = Some(weight.into_reactive());
        self
    }

    /// Slanted text, in the family's italic face if it has one.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    pub fn monospace(self) -> Self {
        self.family(FontFamily::Monospace)
    }

    pub fn family(mut self, family: impl IntoReactive<FontFamily>) -> Self {
        self.font_family = family.into_reactive();
        self
    }

    pub fn color(mut self, color: impl IntoReactive<Color>) -> Self {
        self.color = color.into_reactive().map(Some);
        self
    }

    pub fn wrapping(mut self, wrapping: impl IntoReactive<TextWrapping>) -> Self {
        self.wrapping = wrapping.into_reactive();
        self
    }

    pub fn trimming(mut self, trimming: impl IntoReactive<TextTrimming>) -> Self {
        self.trimming = trimming.into_reactive();
        self
    }

    pub fn alignment(mut self, alignment: impl IntoReactive<TextAlignment>) -> Self {
        self.alignment = alignment.into_reactive();
        self
    }

    pub fn mnemonic(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.mnemonic = enabled.into_reactive();
        self
    }

    pub fn underline(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.underline = enabled.into_reactive();
        self
    }

    pub fn strikethrough(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.strikethrough = enabled.into_reactive();
        self
    }

    pub fn selectable(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.selectable = enabled.into_reactive();
        self
    }
}

fn parse_mnemonic(input: &str) -> (String, Option<usize>) {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut underline_char_idx = None;
    let mut idx = 0;
    while let Some(ch) = chars.next() {
        if ch == '_' {
            if let Some(&next) = chars.peek() {
                chars.next();
                if next == '_' {
                    out.push('_');
                    idx += 1;
                } else {
                    if underline_char_idx.is_none() {
                        underline_char_idx = Some(idx);
                    }
                    out.push(next);
                    idx += 1;
                }
            }
        } else {
            out.push(ch);
            idx += 1;
        }
    }
    (out, underline_char_idx)
}

/// Slack (DIPs) when comparing a measured width with the available one, so text arranged
/// at exactly its own desired width is not wrapped or trimmed by rounding errors.
const FIT_TOLERANCE: f64 = 0.01;

/// Largest `n` in `0..=count` for which `fits(n)` holds (`fits` must be monotone).
///
/// Gallops outwards from `guess` instead of bisecting the whole range, so a probe is never
/// much longer than the answer and breaking a long text stays linear overall.
fn largest_fit(count: usize, guess: usize, fits: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, count + 1);
    let mut probe = guess.max(1);
    while lo + 1 < hi {
        // Until something overflows, `hi` is only the end of the text: keep doubling.
        let n = probe.clamp(lo + 1, hi - 1);
        if fits(n) {
            lo = n;
        } else {
            hi = n;
        }
        probe = if hi > count { lo * 2 } else { (lo + hi) / 2 };
    }
    lo
}

/// Byte offset of the end of every char of `text`.
fn char_ends(text: &str) -> Vec<usize> {
    text.char_indices().map(|(i, c)| i + c.len_utf8()).collect()
}

/// Splits `text` into lines no wider than `max_width` according to `measure`, which returns
/// the width of a string in the font it is painted with.
fn wrap_lines(
    text: &str,
    max_width: f64,
    wrapping: TextWrapping,
    measure: &dyn Fn(&str) -> f64,
) -> Vec<String> {
    if wrapping == TextWrapping::NoWrap || !max_width.is_finite() {
        return text.lines().map(ToString::to_string).collect();
    }
    let fits = |s: &str| measure(s) <= max_width + FIT_TOLERANCE;
    let mut lines = Vec::new();
    // The previous line's length is a good first guess for the next one.
    let (mut words_guess, mut chars_guess) = (8, 16);
    for para in text.split('\n') {
        // Runs of whitespace collapse to one space; `words` are byte ranges of `joined`.
        let mut joined = String::with_capacity(para.len());
        let mut words = Vec::new();
        for word in para.split_whitespace() {
            if !joined.is_empty() {
                joined.push(' ');
            }
            let start = joined.len();
            joined.push_str(word);
            words.push(start..joined.len());
        }

        if words.is_empty() {
            lines.push(String::new());
        }
        let mut next = 0;
        while next < words.len() {
            let start = words[next].start;
            let count = largest_fit(words.len() - next, words_guess, |n| {
                fits(&joined[start..words[next + n - 1].end])
            });
            let word = &joined[words[next].clone()];
            if count == 0 && wrapping == TextWrapping::Wrap && word.chars().nth(1).is_some() {
                // Too long for a line: it fills lines of its own, and what is left of it
                // is laid out like a word that starts the next.
                let ends = char_ends(word);
                let (mut done, mut from) = (0, 0);
                loop {
                    let n = largest_fit(ends.len() - done, chars_guess, |n| {
                        fits(&word[from..ends[done + n - 1]])
                    })
                    .max(1);
                    chars_guess = n;
                    done += n;
                    if done == ends.len() {
                        break;
                    }
                    lines.push(word[from..ends[done - 1]].to_string());
                    from = ends[done - 1];
                }
                words[next].start += from;
                continue;
            }
            let count = count.max(1);
            words_guess = count;
            lines.push(joined[start..words[next + count - 1].end].to_string());
            next += count;
        }
    }
    lines
}

/// Ellipsizes `line` so that it is no wider than `max_width` according to `measure`.
pub(crate) fn trim_line(
    line: &str,
    max_width: f64,
    trimming: TextTrimming,
    measure: &dyn Fn(&str) -> f64,
) -> String {
    let fits = |s: &str| measure(s) <= max_width + FIT_TOLERANCE;
    if trimming == TextTrimming::None || !max_width.is_finite() || fits(line) {
        return line.to_string();
    }
    if !fits("...") {
        return if fits("..") { ".." } else { "." }.to_string();
    }
    let ends = char_ends(line);
    let keep = largest_fit(ends.len(), 16, |n| {
        fits(&format!("{}...", &line[..ends[n - 1]]))
    });
    let mut prefix = &line[..keep.checked_sub(1).map_or(0, |last| ends[last])];
    if trimming == TextTrimming::WordEllipsis
        && let Some(pos) = prefix.rfind(' ')
    {
        prefix = &prefix[..pos];
    }
    format!("{prefix}...")
}

/// How far italic text reaches past its advance, at the end of a line and, with
/// a descender, before its start. Zero for upright text.
pub(crate) fn overhang(font: &FontSpec, size: f64) -> f64 {
    if font.italic {
        (size * 0.2).ceil()
    } else {
        0.0
    }
}

/// The width that text takes, with room for the slant of its last letter.
pub(crate) fn inked_width(advance: f64, font: &FontSpec, size: f64) -> f64 {
    if advance > 0.0 {
        advance + overhang(font, size)
    } else {
        advance
    }
}

/// A laid out line and its measured width.
struct TextLine {
    text: String,
    width: f64,
}

struct TextBlockWidget {
    muted: bool,
    padding: Insets,
    line_height: f64,
    /// The height the text engine gives one line of glyphs.
    glyph_height: f64,
    source: TextBlock,
    raw_text: String,
    display_text: String,
    mnemonic_idx: Option<usize>,
    font_size: f64,
    font: FontSpec,
    color: Option<Color>,
    wrapping: TextWrapping,
    trimming: TextTrimming,
    alignment: TextAlignment,
    mnemonic: bool,
    underline: bool,
    strikethrough: bool,
    selectable: bool,
    selected_all: bool,
    layout_changed: bool,
    cached_lines: Vec<TextLine>,
    /// Offset and width of the mnemonic underline within the first line.
    mnemonic_span: Option<(f64, f64)>,
}

impl TextBlock {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for TextBlock {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let font = FontSpec {
            italic: self.italic,
            ..Default::default()
        };
        let id = {
            tree.insert_widget(
                TextBlockWidget {
                    muted: false,
                    padding: Insets::ZERO,
                    line_height: 0.0,
                    glyph_height: 0.0,
                    source: self,
                    raw_text: String::new(),
                    display_text: String::new(),
                    mnemonic_idx: None,
                    font_size: 0.0,
                    font,
                    color: None,
                    wrapping: TextWrapping::NoWrap,
                    trimming: TextTrimming::None,
                    alignment: TextAlignment::Left,
                    mnemonic: false,
                    underline: false,
                    strikethrough: false,
                    selectable: false,
                    selected_all: false,
                    layout_changed: false,
                    cached_lines: Vec::new(),
                    mnemonic_span: None,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for TextBlockWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let text = self.source.text.eval();
            let mnemonic = self.source.mnemonic.eval();
            let text_or_mnemonic_changed = text != self.raw_text || mnemonic != self.mnemonic;
            if text_or_mnemonic_changed {
                self.raw_text = text;
                let (display, mnemonic_idx) = if mnemonic {
                    parse_mnemonic(&self.raw_text)
                } else {
                    (self.raw_text.clone(), None)
                };
                self.display_text = display;
                self.mnemonic_idx = mnemonic_idx;
                self.mnemonic = mnemonic;
            }
            self.layout_changed = text_or_mnemonic_changed
                | self
                    .source
                    .font_size
                    .as_ref()
                    .is_some_and(|size| size.update(&mut self.font_size))
                | self.source.font_family.update(&mut self.font.family)
                | self
                    .source
                    .font_weight
                    .as_ref()
                    .is_some_and(|weight| weight.update(&mut self.font.weight))
                | self.source.padding.update(&mut self.padding)
                | self.source.wrapping.update(&mut self.wrapping)
                | self.source.trimming.update(&mut self.trimming)
                | self.source.alignment.update(&mut self.alignment);
            self.layout_changed
                | self.source.muted.update(&mut self.muted)
                | self.source.color.update(&mut self.color)
                | self.source.underline.update(&mut self.underline)
                | self.source.strikethrough.update(&mut self.strikethrough)
                | self.source.selectable.update(&mut self.selectable)
        })
    }

    fn cursor(&self) -> Option<CursorType> {
        self.selectable.then_some(CursorType::Text)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let style = self.source.role.style(cx.theme());
        if self.source.font_size.is_none() {
            self.font_size = f64::from(style.size);
        }
        if self.source.font_weight.is_none() {
            self.font.weight = style.weight;
        }
        self.line_height = if self.source.font_size.is_none() {
            f64::from(style.line_height)
        } else {
            self.font_size * 1.38
        };
        self.glyph_height = cx
            .measure_text_styled("Ag", self.font_size, &self.font)
            .height;
        let max_width = (constraints.max.width - self.padding.x_value()).max(0.0);
        let advance = |s: &str| cx.measure_text_styled(s, self.font_size, &self.font).width;
        let measure = |s: &str| inked_width(advance(s), &self.font, self.font_size);
        self.cached_lines = wrap_lines(&self.display_text, max_width, self.wrapping, &measure)
            .into_iter()
            .map(|line| {
                let text = trim_line(&line, max_width, self.trimming, &measure);
                let width = measure(&text);
                TextLine { text, width }
            })
            .collect();
        self.mnemonic_span = self.mnemonic_idx.and_then(|idx| {
            let text = &self.cached_lines.first()?.text;
            let (start, ch) = text.char_indices().nth(idx)?;
            let x0 = advance(&text[..start]);
            Some((x0, advance(&text[..start + ch.len_utf8()]) - x0))
        });
        let max_w = self
            .cached_lines
            .iter()
            .map(|line| line.width)
            .fold(0.0_f64, f64::max);
        let total_h = (self.cached_lines.len().max(1) as f64) * self.line_height;
        constraints.constrain(Size::new(
            max_w + self.padding.x_value(),
            total_h + self.padding.y_value(),
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(4.0 + overhang(&self.font, self.font_size), 4.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = cx.theme();
        let col = text_color(theme, self.color, self.source.tone, self.muted);
        let line_h = self.line_height;
        // Centred as `label` and the table centre theirs, so that they line up.
        let leading = (line_h - self.glyph_height) * 0.5;

        if self.selected_all {
            let sel_bg = theme.colors.accent.with_alpha(60);
            cx.fill_rect(bounds, sel_bg);
        }

        let bounds = Rect::new(
            bounds.x0 + self.padding.x0,
            bounds.y0 + self.padding.y0,
            bounds.x1 - self.padding.x1,
            bounds.y1 - self.padding.y1,
        );
        for (i, line) in self.cached_lines.iter().enumerate() {
            let free_w = (bounds.width() - line.width).max(0.0);
            let x = match self.alignment {
                TextAlignment::Left => bounds.x0,
                TextAlignment::Center => bounds.x0 + free_w * 0.5,
                TextAlignment::Right => bounds.x0 + free_w,
            };
            let y = bounds.y0 + i as f64 * line_h + leading;
            cx.draw_text_styled(
                line.text.clone(),
                Point::new(x, y),
                self.font_size,
                self.font.clone(),
                col,
            );

            // Rules stop with the advance, not with the room for the slant.
            let ruled = (line.width - overhang(&self.font, self.font_size)).max(0.0);
            if self.underline {
                let uy = y + self.font_size + 1.5;
                cx.draw_line(
                    Point::new(x, uy),
                    Point::new(x + ruled.min(bounds.width()), uy),
                    col,
                    1.0,
                );
            }
            if self.strikethrough {
                let sy = y + self.font_size * 0.55;
                cx.draw_line(
                    Point::new(x, sy),
                    Point::new(x + ruled.min(bounds.width()), sy),
                    col,
                    1.0,
                );
            }
            if i == 0
                && let Some((offset, width)) = self.mnemonic_span
            {
                let mx0 = x + offset;
                let uy = y + self.font_size + 1.5;
                cx.draw_line(Point::new(mx0, uy), Point::new(mx0 + width, uy), col, 1.2);
            }
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if !self.selectable {
            return Propagation::Continue;
        }
        if let Event::PointerDown {
            button: MouseButton::Left,
            ..
        } = *event
        {
            self.selected_all = !self.selected_all;
            if self.selected_all {
                cx.clipboard_set(&self.display_text);
            }
            cx.request_paint();
            return Propagation::Stop;
        }
        Propagation::Continue
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Label);
        node.set_value(self.display_text.clone());
        Some(node)
    }
}

// ---------------------------------------------------------------------------
// MarkupTextBlock / Run — inline styled & clickable rich text spans
// ---------------------------------------------------------------------------

/// A single styled span inside a [`MarkupTextBlock`].
pub struct Run {
    pub text: String,
    pub font: FontSpec,
    pub color: Option<Color>,
    pub underline: bool,
    pub strikethrough: bool,
    pub on_click: Option<crate::button::ClickHandler>,
}

impl Run {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font: FontSpec::default(),
            color: None,
            underline: false,
            strikethrough: false,
            on_click: None,
        }
    }

    pub fn bold(mut self) -> Self {
        self.font.weight = FontWeight::Bold;
        self
    }

    pub fn monospace(mut self) -> Self {
        self.font.family = FontFamily::Monospace;
        self
    }

    pub fn italic(mut self) -> Self {
        self.font.italic = true;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }

    pub fn link(mut self, on_click: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.underline = true;
        self.on_click = Some(Box::new(on_click));
        self
    }
}

pub enum MarkupSource {
    Static(Vec<Run>),
    Dynamic(std::rc::Rc<dyn Fn() -> Vec<Run> + 'static>),
}

pub trait IntoMarkupSource {
    fn into_markup_source(self) -> MarkupSource;
}

impl IntoMarkupSource for Vec<Run> {
    fn into_markup_source(self) -> MarkupSource {
        MarkupSource::Static(self)
    }
}

impl<F: Fn() -> Vec<Run> + 'static> IntoMarkupSource for F {
    fn into_markup_source(self) -> MarkupSource {
        MarkupSource::Dynamic(std::rc::Rc::new(self))
    }
}

pub struct MarkupTextBlock {
    modifiers: sagui_core::tree::Modifiers,
    runs: MarkupSource,
    font_size: Option<ReactiveProp<f64>>,
    padding: ReactiveProp<Insets>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn markup_text_block(runs: impl IntoMarkupSource) -> MarkupTextBlock {
    MarkupTextBlock {
        modifiers: Default::default(),
        runs: runs.into_markup_source(),
        font_size: None,
        padding: ReactiveProp::Static(Insets::ZERO),
    }
}

impl MarkupTextBlock {
    /// Font size of every run. Defaults to the theme's body size.
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive().map(|size| size.max(1.0)));
        self
    }
    /// Space between the block's edge and its text. Zero by default.
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }
}

struct MarkupTextBlockWidget {
    source_runs: Option<std::rc::Rc<dyn Fn() -> Vec<Run> + 'static>>,
    source_font_size: Option<ReactiveProp<f64>>,
    source_padding: ReactiveProp<Insets>,
    padding: Insets,
    runs: Vec<Run>,
    font_size: f64,
    layout_changed: bool,
    run_rects: Vec<(usize, Rect)>,
    /// How far down each run is drawn to reach the shared baseline.
    drops: Vec<f64>,
}

impl MarkupTextBlock {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for MarkupTextBlock {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let (source_runs, runs) = match self.runs {
                MarkupSource::Static(runs) => (None, runs),
                MarkupSource::Dynamic(read) => (Some(read), Vec::new()),
            };
            tree.insert_widget(
                MarkupTextBlockWidget {
                    source_runs,
                    source_font_size: self.font_size,
                    source_padding: self.padding,
                    padding: Insets::ZERO,
                    runs,
                    font_size: 0.0,
                    layout_changed: false,
                    run_rects: Vec::new(),
                    drops: Vec::new(),
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for MarkupTextBlockWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let runs_changed = if let Some(read) = &self.source_runs {
                self.runs = read();
                true
            } else {
                false
            };
            self.layout_changed = runs_changed
                | self
                    .source_font_size
                    .as_ref()
                    .is_some_and(|size| size.update(&mut self.font_size))
                | self.source_padding.update(&mut self.padding);
            self.layout_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if self.source_font_size.is_none() {
            self.font_size = f64::from(cx.theme().typography.body.size);
        }
        let line_h = self.font_size * 1.4;
        let max_w = (constraints.max.width - self.padding.x_value()).max(0.0);
        let mut x = 0.0_f64;
        let mut y = 0.0_f64;
        let mut used_w = 0.0_f64;
        self.run_rects.clear();

        // Runs share the lowest baseline among their fonts.
        let baselines: Vec<Option<f64>> = self
            .runs
            .iter()
            .map(|run| cx.text_baseline(self.font_size, &run.font))
            .collect();
        let shared = baselines.iter().flatten().copied().fold(0.0, f64::max);
        self.drops = baselines
            .iter()
            .map(|own| own.map_or(0.0, |own| shared - own))
            .collect();

        for (idx, run) in self.runs.iter().enumerate() {
            let sz = cx.measure_text_styled(&run.text, self.font_size, &run.font);
            let lean = overhang(&run.font, self.font_size);
            if x > 0.0 && x + sz.width + lean > max_w {
                x = 0.0;
                y += line_h;
            }
            let origin = Point::new(self.padding.x0 + x, self.padding.y0 + y);
            self.run_rects.push((
                idx,
                Rect::from_origin_size(origin, Size::new(sz.width, line_h)),
            ));
            x += sz.width;
            used_w = used_w.max(x + lean);
        }
        constraints.constrain(Size::new(
            used_w + self.padding.x_value(),
            y + line_h + self.padding.y_value(),
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        let lean = self
            .runs
            .iter()
            .map(|run| overhang(&run.font, self.font_size))
            .fold(0.0, f64::max);
        bounds.inflate(4.0 + lean, 4.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        for &(idx, rel) in &self.run_rects {
            let run = &self.runs[idx];
            let pos = Point::new(bounds.x0 + rel.x0, bounds.y0 + rel.y0);
            let col = run.color.unwrap_or_else(|| {
                if run.on_click.is_some() {
                    theme.colors.accent
                } else {
                    theme.colors.text
                }
            });
            let drop = self.drops.get(idx).copied().unwrap_or(0.0);
            cx.draw_text_styled(
                run.text.clone(),
                Point::new(pos.x, pos.y + drop),
                self.font_size,
                run.font.clone(),
                col,
            );
            if run.underline {
                let uy = pos.y + self.font_size + 1.5;
                cx.draw_line(
                    Point::new(pos.x, uy),
                    Point::new(pos.x + rel.width(), uy),
                    col,
                    1.0,
                );
            }
            if run.strikethrough {
                let sy = pos.y + self.font_size * 0.55;
                cx.draw_line(
                    Point::new(pos.x, sy),
                    Point::new(pos.x + rel.width(), sy),
                    col,
                    1.0,
                );
            }
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = *event
        {
            let local = Point::new(pos.x - bounds.x0, pos.y - bounds.y0);
            for &(idx, rel) in &self.run_rects {
                if rel.contains(local)
                    && let Some(cb) = self.runs[idx].on_click.as_mut()
                {
                    cb(cx);
                    cx.request_paint();
                    return Propagation::Stop;
                }
            }
        }
        Propagation::Continue
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::{TextWrapping, wrap_lines};

    /// Every char is one wide.
    fn wrap(text: &str, width: usize, how: TextWrapping) -> Vec<String> {
        wrap_lines(text, width as f64, how, &|s| s.chars().count() as f64)
    }

    #[test]
    fn a_word_too_long_for_a_line_is_split_wherever_it_stands() {
        let wrap = |text| wrap(text, 5, TextWrapping::Wrap);
        assert_eq!(wrap("abcdefgh"), ["abcde", "fgh"]);
        assert_eq!(wrap("abcdefghij"), ["abcde", "fghij"]);
        assert_eq!(wrap("ab cdefghij k"), ["ab", "cdefg", "hij k"]);
        assert_eq!(wrap("abcdef g\nh"), ["abcde", "f g", "h"]);
    }

    #[test]
    fn only_an_empty_paragraph_is_an_empty_line() {
        let wrap = |text| wrap(text, 5, TextWrapping::Wrap);
        assert_eq!(wrap(""), [""]);
        assert_eq!(wrap("ab\n\ncd"), ["ab", "", "cd"]);
        assert_eq!(wrap("abcdefgh\n\nij"), ["abcde", "fgh", "", "ij"]);
    }

    #[test]
    fn random_text_keeps_every_letter_and_stays_within_the_width() {
        let mut state = 7u64;
        let mut below = |n: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) % n
        };
        for _ in 0..5_000 {
            let text: String = (0..below(40))
                .map(|_| ['a', 'é', '漢', 'b', ' '][below(5) as usize])
                .collect();
            let width = 1 + below(12) as usize;
            let lines = wrap(&text, width, TextWrapping::Wrap);
            assert!(
                lines.iter().all(|l| l.chars().count() <= width),
                "{text:?} {width}: {lines:?}"
            );
            let bare = |s: &str| s.split_whitespace().collect::<String>();
            assert_eq!(bare(&lines.concat()), bare(&text));
            assert!(bare(&text).is_empty() || lines.iter().all(|l| !l.is_empty()));
        }
    }
}
