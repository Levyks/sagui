//! Rich text controls: [`TextBlock`] (wrapping, ellipsis trimming, alignment, mnemonic
//! `AccessText`, selectable text) and [`MarkupTextBlock`] (inline styled/clickable [`Run`] spans).

use crate::cut_tip::{CutTip, MakeCutTip};
use crate::label::{IntoTextSource, TextSource};
use crate::text_role::{TextRole, Tone, text_color};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::line_break::{self, LineBreaks, is_break_space, largest_fit};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextWrapping {
    #[default]
    NoWrap,
    Wrap,
    WrapWithOverflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TextTrimming {
    /// Text that does not fit is clipped.
    #[default]
    None,
    /// The end is cut after any character: `devices.produc...`
    CharacterEllipsis,
    /// The end is cut after a word: `The quick...`
    WordEllipsis,
    /// The middle is cut, so the start and the end stay: `devices.pr...request`.
    ///
    /// ```
    /// use sagui_widgets::{TextTrimming, label};
    ///
    /// let topic = label("devices.production.very.long.rpc.request")
    ///     .trimming(TextTrimming::MiddleEllipsis);
    /// ```
    MiddleEllipsis,
}

/// Cuts a line to a width. Widgets keep it as a function pointer, set by their
/// `trimming`, so that an application which cuts no text links none of this.
pub(crate) type Cutter = fn(&str, f64, TextTrimming, &dyn Fn(&str) -> f64) -> String;

/// `line` cut as `trimming` says, to be no wider than `max_width`.
pub(crate) fn shorten(
    line: &str,
    max_width: f64,
    trimming: TextTrimming,
    measure: &dyn Fn(&str) -> f64,
) -> String {
    match trimming {
        TextTrimming::MiddleEllipsis => trim_middle(line, max_width, measure),
        _ => trim_line(line, max_width, trimming, measure),
    }
}

/// `line` with its middle replaced by an ellipsis so that it is no wider than
/// `max_width`. Both sides keep the same number of graphemes, one more at the start.
pub(crate) fn trim_middle(line: &str, max_width: f64, measure: &dyn Fn(&str) -> f64) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let fits = |s: &str| measure(s) <= max_width + FIT_TOLERANCE;
    if !max_width.is_finite() || fits(line) {
        return line.to_string();
    }
    if !fits("...") {
        return dots(&fits);
    }
    // Where each grapheme starts, and the end.
    let at: Vec<usize> = line
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain([line.len()])
        .collect();
    let count = at.len() - 1;
    let cut = |kept: usize| {
        let head = &line[..at[kept.div_ceil(2)]];
        let tail = &line[at[count - kept / 2]..];
        format!("{head}...{tail}")
    };
    cut(largest_fit(count.saturating_sub(1), 16, |n| fits(&cut(n))))
}

/// What stands for a text where not even an ellipsis fits.
fn dots(fits: &dyn Fn(&str) -> bool) -> String {
    if fits("..") { ".." } else { "." }.to_string()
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
pub struct TextBlock(Box<TextBlockParts>);
boxed_builder!(TextBlock, TextBlockParts);

#[doc(hidden)]
pub struct TextBlockParts {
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
    tabular: bool,
    letter_spacing: ReactiveProp<i16>,
    color: ReactiveProp<Option<Color>>,
    wrapping: ReactiveProp<TextWrapping>,
    /// Set by [`wrapping`](TextBlock::wrapping), so that an application whose text blocks
    /// never wrap links no line breaking.
    breaker: Option<Breaker>,
    trimming: ReactiveProp<TextTrimming>,
    /// Set by [`trimming`](TextBlock::trimming).
    cutter: Option<Cutter>,
    /// Set by [`tooltip_when_cut`](TextBlock::tooltip_when_cut).
    tip: Option<MakeCutTip>,
    line_height: Option<ReactiveProp<f64>>,
    alignment: ReactiveProp<TextAlignment>,
    mnemonic: ReactiveProp<bool>,
    underline: ReactiveProp<bool>,
    strikethrough: ReactiveProp<bool>,
    /// Set by [`selectable`](TextBlock::selectable), so that an application which
    /// copies no text block links none of that.
    selectable: Option<(ReactiveProp<bool>, MountSelectable)>,
    /// Set with a family of its own.
    level: Option<crate::label::Level>,
}

type MountSelectable = fn(&mut UiTree, TextBlockWidget, ReactiveProp<bool>) -> NodeId;

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn text_block(text: impl IntoTextSource) -> TextBlock {
    make(text.into_text_source())
}
#[inline(never)]
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
fn make(source: TextSource) -> TextBlock {
    TextBlock(Box::new(TextBlockParts {
        muted: false.into_reactive(),
        role: TextRole::Body,
        tone: Tone::Plain,
        padding: ReactiveProp::Static(Insets::ZERO),
        modifiers: Default::default(),
        text: source,
        font_size: None,
        font_family: ReactiveProp::Static(FontFamily::System),
        font_weight: None,
        italic: false,
        tabular: false,
        letter_spacing: ReactiveProp::Static(0),
        color: ReactiveProp::Static(None),
        wrapping: ReactiveProp::Static(TextWrapping::NoWrap),
        breaker: None,
        trimming: ReactiveProp::Static(TextTrimming::None),
        cutter: None,
        level: None,
        tip: None,
        line_height: None,
        alignment: ReactiveProp::Static(TextAlignment::Left),
        mnemonic: ReactiveProp::Static(false),
        underline: ReactiveProp::Static(false),
        strikethrough: ReactiveProp::Static(false),
        selectable: None,
    }))
}

/// Shorthand for a mnemonic-enabled `AccessText` (`"_File"` underlines `'F'`).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn access_text(text: impl IntoTextSource) -> TextBlock {
    text_block(text).mnemonic(true)
}

impl TextBlock {
    #[inline(never)]
    pub fn muted(self) -> Self {
        self.muted_when(true)
    }
    #[inline(never)]
    pub fn muted_when(mut self, muted: impl IntoReactive<bool>) -> Self {
        self.muted = muted.into_reactive();
        self
    }
    #[inline(never)]
    pub fn font_family(self, family: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.family(FontFamily::named(family))
    }
    #[inline(never)]
    pub fn wrap(self) -> Self {
        self.wrapping(TextWrapping::Wrap)
    }
    text_presets!();

    /// Space between the block's edge and its text. Zero by default.
    #[inline(never)]
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }
    #[inline(never)]
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive().map(|size| size.max(1.0)));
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

    #[inline(never)]
    pub fn monospace(self) -> Self {
        self.family(FontFamily::Monospace)
    }

    #[inline(never)]
    pub fn family(mut self, family: impl IntoReactive<FontFamily>) -> Self {
        self.font_family = family.into_reactive();
        self.level = Some(crate::label::level);
        self
    }

    #[inline(never)]
    pub fn color(mut self, color: impl IntoReactive<Color>) -> Self {
        self.color = color.into_reactive().map(Some);
        self
    }

    #[inline(never)]
    pub fn wrapping(mut self, wrapping: impl IntoReactive<TextWrapping>) -> Self {
        self.wrapping = wrapping.into_reactive();
        self.breaker = Some(broken);
        self
    }

    /// How a line that does not fit is cut. Each line is cut on its own.
    #[inline(never)]
    pub fn trimming(mut self, trimming: impl IntoReactive<TextTrimming>) -> Self {
        self.trimming = trimming.into_reactive();
        self.cutter = Some(shorten);
        self
    }

    /// Shows the whole text in a tooltip while it is cut, shortened or clipped, and
    /// not otherwise. A `.tooltip(..)` of your own wins over it.
    ///
    /// ```
    /// use sagui_widgets::{TextTrimming, text_block};
    ///
    /// let path = text_block("C:/Users/maria/documents/report.pdf")
    ///     .trimming(TextTrimming::MiddleEllipsis)
    ///     .tooltip_when_cut();
    /// ```
    #[inline(never)]
    pub fn tooltip_when_cut(mut self) -> Self {
        self.tip = Some(crate::cut_tip::cut_tip);
        self
    }

    /// The height of each line, in place of the one of the theme.
    ///
    /// ```
    /// use sagui_widgets::text_block;
    ///
    /// let notes = text_block("Two lines\nwith room to breathe").line_height(24.0);
    /// ```
    #[inline(never)]
    pub fn line_height(mut self, height: impl IntoReactive<f64>) -> Self {
        self.line_height = Some(height.into_reactive().map(|height| height.max(1.0)));
        self
    }

    #[inline(never)]
    pub fn alignment(mut self, alignment: impl IntoReactive<TextAlignment>) -> Self {
        self.alignment = alignment.into_reactive();
        self
    }

    #[inline(never)]
    pub fn mnemonic(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.mnemonic = enabled.into_reactive();
        self
    }

    /// Digits of equal width, so that a changing number does not move.
    ///
    /// ```
    /// use sagui_widgets::text_block;
    ///
    /// let total = text_block("1,204.50").tabular_digits();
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
    /// use sagui_widgets::text_block;
    ///
    /// let kicker = text_block("OVERVIEW").letter_spacing(80);
    /// ```
    #[inline(never)]
    pub fn letter_spacing(mut self, spacing: impl IntoReactive<i16>) -> Self {
        self.letter_spacing = spacing.into_reactive();
        self
    }

    #[inline(never)]
    pub fn underline(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.underline = enabled.into_reactive();
        self
    }

    #[inline(never)]
    pub fn strikethrough(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.strikethrough = enabled.into_reactive();
        self
    }

    /// Lets the user copy the whole text while `enabled`: a click copies it and
    /// marks it, a second click removes the mark, and from the keyboard the block
    /// is a Tab stop where Ctrl+C (Cmd+C) copies. Screen readers are offered a
    /// Copy action. Parts of the text cannot be selected. Off by default.
    #[inline(never)]
    pub fn selectable(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.selectable = Some((enabled.into_reactive(), |tree, text, on| {
            tree.insert_widget(
                Selectable {
                    text,
                    source: on,
                    on: false,
                    marked: false,
                    copy_name: String::new(),
                },
                SmallVec::new(),
            )
        }));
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

/// What breaks the paragraphs of a text block: [`broken`].
type Breaker = fn(&str, bool, &dyn Fn(&str) -> bool) -> Vec<String>;

/// Splits `text` into lines no wider than `max_width` according to `measure`, which returns
/// the width of a string in the font it is painted with.
pub(crate) fn wrap_lines(
    text: &str,
    max_width: f64,
    wrapping: TextWrapping,
    measure: &dyn Fn(&str) -> f64,
    breaker: Option<Breaker>,
) -> Vec<String> {
    let breaker = breaker.filter(|_| wrapping != TextWrapping::NoWrap && max_width.is_finite());
    let Some(breaker) = breaker else {
        return text.lines().map(untabbed).collect();
    };
    let fits = |s: &str| measure(s) <= max_width + FIT_TOLERANCE;
    breaker(text, wrapping == TextWrapping::Wrap, &fits)
}

/// The lines of `text` where each is narrow enough for `fits`; `split` is as in
/// [`line_break::wrap`].
pub(crate) fn broken(text: &str, split: bool, fits: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let para = untabbed(para);
        let ranges = line_break::wrap(&para, split, fits);
        lines.extend(ranges.into_iter().map(|r| para[r].to_string()));
    }
    lines
}

/// A tab as spaces, since a font has nothing to draw for it.
fn untabbed(line: &str) -> String {
    line.replace('\t', "    ")
}

/// Byte offset of the end of every char of `text`.
fn char_ends(text: &str) -> Vec<usize> {
    text.char_indices().map(|(i, c)| i + c.len_utf8()).collect()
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
        return dots(&fits);
    }
    let ends = char_ends(line);
    let keep = largest_fit(ends.len(), 16, |n| {
        fits(&format!("{}...", &line[..ends[n - 1]]))
    });
    let mut end = keep.checked_sub(1).map_or(0, |last| ends[last]);
    while line_break::inside_character(line, end) {
        end -= 1;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
    }
    let mut prefix = &line[..end];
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
    /// Zero, except for a block of another face.
    drop: f64,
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
    layout_changed: bool,
    cached_lines: Vec<TextLine>,
    /// Offset and width of the mnemonic underline within the first line.
    mnemonic_span: Option<(f64, f64)>,
    /// The line height set on the block.
    own_line_height: Option<f64>,
    /// Whether any line was shortened at the last measure.
    shortened: bool,
    report: Option<CutTip>,
    /// How far a line reaches past the bounds, without a tooltip to say so.
    unfit: f64,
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
        let mut font = FontSpec::default();
        font.italic = self.italic;
        font.tabular = self.tabular;
        let selectable = self.selectable.take();
        let tip = self.tip;
        let (report, attach) = tip.map(|make| make()).unzip();
        let id = {
            let widget = TextBlockWidget {
                muted: false,
                padding: Insets::ZERO,
                line_height: 0.0,
                glyph_height: 0.0,
                drop: 0.0,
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
                layout_changed: false,
                cached_lines: Vec::new(),
                mnemonic_span: None,
                own_line_height: None,
                shortened: false,
                report,
                unfit: 0.0,
            };
            match selectable {
                Some((on, mount)) => mount(tree, widget, on),
                None => tree.insert_widget(widget, SmallVec::new()),
            }
        };
        if let Some(attach) = attach {
            attach(tree, id);
        }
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
                | self.source.letter_spacing.update(&mut self.font.spacing)
                | self
                    .source
                    .font_weight
                    .as_ref()
                    .is_some_and(|weight| weight.update(&mut self.font.weight))
                | self.source.padding.update(&mut self.padding)
                | self.source.wrapping.update(&mut self.wrapping)
                | self.source.trimming.update(&mut self.trimming)
                | self.source.alignment.update(&mut self.alignment)
                | self.source.line_height.as_ref().is_some_and(|height| {
                    let mut next = self.own_line_height.unwrap_or_default();
                    height.update(&mut next);
                    let changed = self.own_line_height != Some(next);
                    self.own_line_height = Some(next);
                    changed
                });
            self.layout_changed
                | self.source.muted.update(&mut self.muted)
                | self.source.color.update(&mut self.color)
                | self.source.underline.update(&mut self.underline)
                | self.source.strikethrough.update(&mut self.strikethrough)
        })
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
        self.line_height = self.own_line_height.unwrap_or_else(|| {
            if self.source.font_size.is_none() {
                f64::from(style.line_height)
            } else {
                self.font_size * 1.38
            }
        });
        self.glyph_height = cx
            .measure_text_styled("Ag", self.font_size, &self.font)
            .height;
        if let Some(level) = self.source.level {
            self.drop = level(cx, self.font_size, &self.font, self.glyph_height);
        }
        let max_width = (constraints.max.width - self.padding.x_value()).max(0.0);
        let advance = |s: &str| cx.measure_text_styled(s, self.font_size, &self.font).width;
        let measure = |s: &str| inked_width(advance(s), &self.font, self.font_size);
        let mut shortened = false;
        self.cached_lines = wrap_lines(
            &self.display_text,
            max_width,
            self.wrapping,
            &measure,
            self.source.breaker,
        )
        .into_iter()
        .map(|line| {
            let text = match self.source.cutter {
                Some(cut) => cut(&line, max_width, self.trimming, &measure),
                None => line.clone(),
            };
            shortened |= text != line;
            let width = measure(&text);
            TextLine { text, width }
        })
        .collect();
        self.shortened = shortened;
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
        self.unfit = if self.report.is_some() {
            0.0
        } else {
            cx.cut_off(max_w + self.padding.x_value(), constraints)
        };
        constraints.constrain(Size::new(
            max_w + self.padding.x_value(),
            total_h + self.padding.y_value(),
        ))
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        let Some(report) = &self.report else {
            return;
        };
        let width = bounds.width() - self.padding.x_value() + 0.5;
        let height = bounds.height() - self.padding.y_value() + 0.5;
        let cut = self.shortened
            || self.cached_lines.iter().any(|line| line.width > width)
            || self.cached_lines.len() as f64 * self.line_height > height;
        report(cut.then_some(self.display_text.as_str()));
    }

    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn control_box(&self, size: Size) -> (f64, f64) {
        (self.drop, size.height)
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        // Lines set closer than their glyphs reach above and below the box.
        let spill = ((self.glyph_height - self.line_height) * 0.5).max(0.0);
        bounds.inflate(4.0 + overhang(&self.font, self.font_size), 4.0 + spill)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = cx.theme();
        let col = text_color(theme, self.color, self.source.tone, self.muted);
        let line_h = self.line_height;
        // Centred as `label` and the table centre theirs, so that they line up.
        let leading = (line_h - self.glyph_height) * 0.5;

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

/// A [`TextBlock`] whose text can be copied.
struct Selectable {
    text: TextBlockWidget,
    source: ReactiveProp<bool>,
    on: bool,
    marked: bool,
    /// The name of the action for screen readers.
    copy_name: String,
}

impl Selectable {
    fn copy(&self, cx: &mut Cx<'_>) {
        cx.clipboard_set(&self.text.display_text);
    }
}

impl Widget for Selectable {
    fn control_box(&self, size: Size) -> (f64, f64) {
        self.text.control_box(size)
    }

    fn unfit_width(&self) -> f64 {
        self.text.unfit_width()
    }

    fn localization_changed(&mut self, localization: &Localization) {
        localization
            .message(Message::Copy)
            .clone_into(&mut self.copy_name);
    }

    // A Tab stop only while it can be copied, which may change.
    fn focus_to_scroll(&self) -> bool {
        self.on
    }

    fn cursor(&self) -> Option<CursorType> {
        self.on.then_some(CursorType::Text)
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        self.text.reactive_invalidation()
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (text_changed, mut read) = self.text.update_reactive();
        let (on_changed, more) = reactive::track_reads(|| self.source.update(&mut self.on));
        read.extend(more);
        (text_changed | on_changed, read)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.text.measure(cx, children, constraints)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.text.arrange(cx, children, bounds);
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        let ring = bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM);
        self.text.paint_bounds(bounds).union(ring)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if self.marked {
            let mark = cx.theme().colors.accent.with_alpha(60);
            cx.fill_rect(bounds, mark);
        }
        self.text.paint(cx, bounds, state);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let radius = cx.theme().row.radius;
            crate::chrome::focus_ring(cx, bounds, radius);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if !self.on {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                self.marked = !self.marked;
                if self.marked {
                    self.copy(cx);
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Char('c' | 'C'),
                modifiers,
            } if state.contains(NodeFlags::FOCUSED)
                && modifiers.intersects(Modifiers::CTRL | Modifiers::META) =>
            {
                self.copy(cx);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, bounds: Rect, state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, CustomAction};
        let mut node = self.text.accessibility(bounds, state)?;
        if self.on {
            node.set_custom_actions(vec![CustomAction {
                id: 0,
                description: self.copy_name.as_str().into(),
            }]);
            node.add_action(Action::CustomAction);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        _state: NodeFlags,
    ) {
        if self.on && req.action == sagui_core::accesskit::Action::CustomAction {
            self.copy(cx);
        }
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
    link: Option<crate::markup_link::Link>,
}

impl Run {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font: FontSpec::default(),
            color: None,
            underline: false,
            strikethrough: false,
            link: None,
        }
    }

    #[inline(never)]
    pub fn bold(mut self) -> Self {
        self.font.weight = FontWeight::Bold;
        self
    }

    #[inline(never)]
    pub fn monospace(mut self) -> Self {
        self.font.family = FontFamily::Monospace;
        self
    }

    /// Slants the run, in the family's italic face if it has one.
    #[inline(never)]
    pub fn italic(mut self) -> Self {
        self.font.italic = true;
        self
    }

    #[inline(never)]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    #[inline(never)]
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    #[inline(never)]
    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }

    /// Makes the run a link: underlined and in the accent colour, a Tab stop, and
    /// a link to screen readers, named by its text. `on_click` runs on Enter, on
    /// the screen reader's click, and when the mouse is released over the link it
    /// was pressed on.
    #[inline(never)]
    pub fn link(mut self, on_click: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.underline = true;
        self.link = Some(crate::markup_link::Link::new(BoxFn::new(Box::new(
            on_click,
        ))));
        self
    }
}

pub enum MarkupSource {
    Static(Vec<Run>),
    Dynamic(RcFn<dyn Fn() -> Vec<Run> + 'static>),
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
        MarkupSource::Dynamic(RcFn::new(std::rc::Rc::new(self)))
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
    #[inline(never)]
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive().map(|size| size.max(1.0)));
        self
    }
    /// Space between the block's edge and its text. Zero by default.
    #[inline(never)]
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }
}

struct MarkupTextBlockWidget {
    source_runs: Option<RcFn<dyn Fn() -> Vec<Run> + 'static>>,
    source_font_size: Option<ReactiveProp<f64>>,
    source_padding: ReactiveProp<Insets>,
    padding: Insets,
    runs: Vec<Run>,
    font_size: f64,
    layout_changed: bool,
    /// The pieces drawn: the run, the bytes of its text, and where.
    run_rects: Vec<(usize, Range<usize>, Rect)>,
    /// How far down each run is drawn to reach the shared baseline.
    drops: Vec<f64>,
    /// The nodes of the links, in the order of their runs.
    links: Vec<MountedLink>,
    /// The runs were read again since the nodes of the links were last matched.
    runs_changed: bool,
}

struct MountedLink {
    run: usize,
    node: NodeId,
    place: std::rc::Rc<crate::markup_link::LinkPlace>,
    /// Where the node is, from the block's corner.
    area: Rect,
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
                    links: Vec::new(),
                    runs_changed: true,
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
                self.runs_changed = true;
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

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if !std::mem::take(&mut self.runs_changed) {
            return false;
        }
        let before = self.links.len();
        let mut count = 0;
        for (run, link) in self
            .runs
            .iter()
            .enumerate()
            .filter_map(|(run, r)| r.link.as_ref().map(|link| (run, link)))
        {
            // A node stays for as long as there is a link in its place, so that
            // the focus stays on it.
            if count == self.links.len() {
                let place = std::rc::Rc::default();
                let node = (link.mount)(tree, std::rc::Rc::clone(&place));
                self.links.push(MountedLink {
                    run,
                    node,
                    place,
                    area: Rect::ZERO,
                });
            }
            let mounted = &mut self.links[count];
            mounted.run = run;
            *mounted.place.name.borrow_mut() = self.runs[run].text.clone();
            *mounted.place.on_click.borrow_mut() = Some(link.on_click.clone());
            count += 1;
        }
        self.links.truncate(count);
        if count == before {
            return false;
        }
        tree.replace_children(self_id, self.links.iter().map(|l| l.node).collect());
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if self.source_font_size.is_none() {
            self.font_size = f64::from(cx.theme().typography.body.size);
        }
        let line_h = self.font_size * 1.4;
        let max_w = (constraints.max.width - self.padding.x_value()).max(0.0);
        let mut x;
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

        // The runs are one text to wrap: a line may end inside a run, and not just
        // anywhere between two.
        let text: String = self.runs.iter().map(|run| run.text.as_str()).collect();
        let bytes: Vec<usize> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        let chars = bytes.len() - 1;
        let breaks = LineBreaks::new(&text);
        // What each run has of the bytes `from..to` of the whole text.
        let pieces = |from: usize, to: usize| {
            let mut at = 0;
            self.runs.iter().enumerate().filter_map(move |(idx, run)| {
                let start = at;
                at += run.text.len();
                let (a, b) = (from.max(start), to.min(at));
                (a < b).then(|| (idx, a - start..b - start))
            })
        };
        let (mut start, mut guess) = (0, 16);
        while start < chars {
            let width = |end: usize| {
                let line = text[bytes[start]..bytes[end]].trim_end_matches(is_break_space);
                let mut width = 0.0;
                let mut lean = 0.0;
                for (idx, range) in pieces(bytes[start], bytes[start] + line.len()) {
                    let run = &self.runs[idx];
                    width += cx
                        .measure_text_styled(&run.text[range], self.font_size, &run.font)
                        .width;
                    lean = overhang(&run.font, self.font_size);
                }
                width + lean
            };
            // Measuring needs `cx`, which `largest_fit` cannot borrow mutably.
            let width = RefCell::new(width);
            let fit = start
                + largest_fit(chars - start, guess, |n| {
                    (width.borrow_mut())(start + n) <= max_w
                });
            let end = breaks.end(start, fit, true);
            let last = end == chars;
            x = 0.0;
            for (idx, range) in pieces(bytes[start], bytes[end]) {
                let run = &self.runs[idx];
                let sz =
                    cx.measure_text_styled(&run.text[range.clone()], self.font_size, &run.font);
                let origin = Point::new(self.padding.x0 + x, self.padding.y0 + y);
                self.run_rects.push((
                    idx,
                    range,
                    Rect::from_origin_size(origin, Size::new(sz.width, line_h)),
                ));
                x += sz.width;
                used_w = used_w.max(x + overhang(&run.font, self.font_size));
            }
            if !last {
                y += line_h;
            }
            guess = end - start;
            start = end;
        }
        for (link, &child) in self.links.iter_mut().zip(children) {
            let pieces = || {
                self.run_rects
                    .iter()
                    .filter(|(run, ..)| *run == link.run)
                    .map(|&(.., rect)| rect)
            };
            // The node is on the first piece, so that a click at its middle, such
            // as some screen readers send, lands on the words.
            link.area = pieces().next().unwrap_or(Rect::ZERO);
            let origin = link.area.origin().to_vec2();
            *link.place.pieces.borrow_mut() = pieces().map(|piece| piece - origin).collect();
            cx.measure_child(child, BoxConstraints::tight(link.area.size()));
        }
        constraints.constrain(Size::new(
            used_w + self.padding.x_value(),
            y + line_h + self.padding.y_value(),
        ))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        for (link, &child) in self.links.iter().zip(children) {
            cx.arrange_child(child, link.area + bounds.origin().to_vec2());
        }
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
        for &(idx, ref range, rel) in &self.run_rects {
            let run = &self.runs[idx];
            let pos = Point::new(bounds.x0 + rel.x0, bounds.y0 + rel.y0);
            let col = run.color.unwrap_or_else(|| {
                if run.link.is_some() {
                    theme.colors.accent
                } else {
                    theme.colors.text
                }
            });
            let drop = self.drops.get(idx).copied().unwrap_or(0.0);
            cx.draw_text_styled(
                run.text[range.clone()].to_string(),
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

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Label);
        node.set_value(
            self.runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<String>(),
        );
        Some(node)
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::{TextWrapping, broken, wrap_lines};
    use unicode_segmentation::UnicodeSegmentation;

    /// Every char is one wide.
    fn wrap(text: &str, width: usize, how: TextWrapping) -> Vec<String> {
        let chars = |s: &str| s.chars().count() as f64;
        wrap_lines(text, width as f64, how, &chars, Some(broken))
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
    fn a_line_keeps_the_spaces_it_starts_with_and_those_inside() {
        let wrap = |text, width| wrap(text, width, TextWrapping::Wrap);
        assert_eq!(
            wrap("{\n  \"order\": 1\n}", 20),
            ["{", "  \"order\": 1", "}"]
        );
        assert_eq!(wrap("\ta:   1\r\n b", 20), ["    a:   1", " b"]);
        // Where a line was wrapped, the spaces go.
        assert_eq!(wrap("  one   two  ", 6), ["  one", "two"]);
        // A word too long is split beside them.
        assert_eq!(wrap("  abcdefgh", 6), ["  abcd", "efgh"]);
        // Without room for a letter beside them they go too.
        assert_eq!(wrap("        ab", 6), ["ab"]);
        assert_eq!(wrap("   ", 2), [""]);
    }

    #[test]
    fn random_text_keeps_every_letter_and_stays_within_the_width() {
        const PIECES: [&str; 20] = [
            "a",
            "é",
            "word",
            " ",
            "  ",
            "-",
            "/",
            "\\",
            ".",
            ":",
            "5",
            "漢",
            "。",
            "「",
            "っ",
            "한",
            "e\u{301}",
            "👩\u{200d}👧",
            "\u{a0}",
            "\u{2011}",
        ];
        let mut state = 7u64;
        let mut below = |n: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) % n
        };
        for round in 0..20_000 {
            let text: String = (0..below(30))
                .map(|_| PIECES[below(PIECES.len() as u64) as usize])
                .collect();
            let width = 1 + below(12) as usize;
            let how = if round % 4 == 0 {
                TextWrapping::WrapWithOverflow
            } else {
                TextWrapping::Wrap
            };
            let lines = wrap(&text, width, how);
            let context = format!("{text:?} {width} {how:?}: {lines:?}");
            // Only what cannot be broken may run over.
            let unbreakable = text.contains(['\u{a0}', '\u{2011}', '\u{200d}', '\u{301}'])
                || how == TextWrapping::WrapWithOverflow;
            assert!(
                unbreakable || lines.iter().all(|l| l.chars().count() <= width),
                "{context}"
            );
            // Every letter is kept, in order, and no line ends inside a grapheme or
            // next to a no-break character.
            let starts: sagui_core::map::Set<usize> =
                text.grapheme_indices(true).map(|(i, _)| i).collect();
            let mut at = 0;
            for line in lines.iter().filter(|l| !l.is_empty()) {
                let from = at + text[at..].find(line.as_str()).expect(&context);
                assert!(text[at..from].trim().is_empty(), "{context}");
                at = from + line.len();
                assert!(starts.contains(&from), "{context}");
                assert!(at == text.len() || starts.contains(&at), "{context}");
                let glue = |c| matches!(c, '\u{a0}' | '\u{2011}');
                if from > 0 && !text[..from].ends_with(' ') {
                    assert!(!line.starts_with(glue), "{context}");
                    assert!(!text[..from].ends_with(glue), "{context}");
                }
            }
            assert!(text[at..].trim().is_empty(), "{context}");
        }
    }

    #[test]
    fn paths_and_addresses_break_after_their_punctuation() {
        let wrap = |text, width| wrap(text, width, TextWrapping::Wrap);
        assert_eq!(
            wrap("C:/Users/maria/report.pdf", 10),
            ["C:/Users/", "maria/", "report.pdf"]
        );
        assert_eq!(
            wrap(r"C:\Users\maria\notes", 10),
            [r"C:\Users\", r"maria\", "notes"]
        );
        assert_eq!(
            wrap("https://example.com/a?page=2&sort=name", 12),
            ["https://", "example.com/", "a?page=2&", "sort=name"]
        );
        assert_eq!(
            wrap("alpha_beta_gamma,delta", 11),
            ["alpha_beta_", "gamma,delta"]
        );
        // Not a piece of one or two letters on its own, and not inside a number.
        assert_eq!(wrap("x.abcdefgh", 6), ["x.abcd", "efgh"]);
        assert_eq!(wrap("abcdefgh.py", 9), ["abcdefgh.", "py"]);
        assert_eq!(wrap("total:3.14159265", 8), ["total:", "3.141592", "65"]);
    }

    #[test]
    fn a_hyphen_between_letters_ends_a_line() {
        let wrap = |text, width| wrap(text, width, TextWrapping::Wrap);
        assert_eq!(wrap("a well-known fact", 8), ["a well-", "known", "fact"]);
        assert_eq!(
            wrap("it is -5 or 2024-01-05", 7),
            ["it is", "-5 or", "2024-01", "-05"]
        );
        assert_eq!(wrap("on the e-mail", 9), ["on the", "e-mail"]);
        assert_eq!(wrap("run --verbose now", 8), ["run", "--verbos", "e now"]);
    }

    #[test]
    fn chinese_and_japanese_break_between_characters_but_not_around_punctuation() {
        let wrap = |text, width| wrap(text, width, TextWrapping::Wrap);
        assert_eq!(wrap("Name 漢字漢字漢字", 8), ["Name 漢字漢", "字漢字"]);
        assert_eq!(wrap("漢字漢字。漢字", 4), ["漢字漢", "字。漢字"]);
        assert_eq!(wrap("漢字漢「字」漢", 4), ["漢字漢", "「字」漢"]);
        assert_eq!(wrap("ひらがなっぽい", 4), ["ひらが", "なっぽい"]);
        assert_eq!(wrap("コンピューター", 5), ["コンピュー", "ター"]);
        // Korean breaks at its spaces.
        assert_eq!(wrap("안녕 하세요", 4), ["안녕", "하세요"]);
    }

    #[test]
    fn no_break_characters_and_graphemes_stay_whole() {
        let wrap = |text, width| wrap(text, width, TextWrapping::Wrap);
        assert_eq!(wrap("is 10\u{a0}km far", 6), ["is", "10\u{a0}km", "far"]);
        assert_eq!(
            wrap("an x\u{2011}ray scan", 6),
            ["an", "x\u{2011}ray", "scan"]
        );
        assert_eq!(wrap("abce\u{301}fg", 4), ["abc", "e\u{301}fg"]);
        assert_eq!(wrap("ab👩\u{200d}👧cd", 3), ["ab", "👩\u{200d}👧", "cd"]);
    }

    #[test]
    fn overflow_wrapping_still_uses_the_places_inside_a_word() {
        let wrap = |text, width| wrap(text, width, TextWrapping::WrapWithOverflow);
        assert_eq!(
            wrap("see docs/abcdefghij", 6),
            ["see", "docs/", "abcdefghij"]
        );
    }
}
