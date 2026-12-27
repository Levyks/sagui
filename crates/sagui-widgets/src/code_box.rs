//! [`CodeBox`]: snippets, JSON, XML and other code, with highlighting and line numbers.

use crate::code_indent::{Keys, Style};
use crate::code_marks::{CodeMark, MarkSlot};
use crate::syntax::{Language, LineState, PLAIN, Token, TokenKind, token_color};
use crate::text_area::{Area, CodeLayer, CodeSlot, FramePaint, area_methods};
use crate::text_edit::{EditPolicy, Outcome, TextBuffer};
use crate::text_lines::Span;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers};
use sagui_core::geometry::{Point, Rect, RoundedRect};
use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
#[cfg(feature = "a11y")]
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{
    Binding, IntoReactive, Memo, ReactiveProp, ReadSignal, RwSignal, SignalSlice, ValidatedSignal,
};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight, Theme};
use sagui_core::tree::{NodeFlags, UiTree, View};
use std::cell::RefCell;
use std::rc::Rc;

/// What a [`code_box`] is made from: its text, and whether it can be written.
#[doc(hidden)]
pub struct CodeText {
    text: Binding<String>,
    shown: bool,
    /// For a shown text: where `"\r\n"` was made into `"\n"`, for the marks.
    returns: Option<Rc<RefCell<Vec<usize>>>>,
}

impl CodeText {
    fn editable(text: impl sagui_core::reactive::Bind<String>) -> Self {
        Self {
            text: text.bind(),
            shown: false,
            returns: None,
        }
    }

    fn shown(get: impl Fn() -> String + 'static, returns: Rc<RefCell<Vec<usize>>>) -> Self {
        Self {
            text: Binding::new(get, |_| {}),
            shown: true,
            returns: Some(returns),
        }
    }
}

mod sealed {
    pub trait Sealed {
        fn code_text(self) -> super::CodeText;
    }
}

/// What [`code_box`] takes.
///
/// Editable, written back to where it came from: `RwSignal<String>`, `Binding<String>`, a
/// field of a store and `ValidatedSignal<String>`.
///
/// Shown and always read-only: `&str`, `String`, a closure that returns a `String`,
/// `Memo<String>` and `ReadSignal<String>`.
///
/// For another type that implements `Bind<String>`, pass `x.bind()`.
#[diagnostic::on_unimplemented(
    message = "`code_box` cannot show or edit `{Self}`",
    label = "not a text for `code_box`",
    note = "editable: `RwSignal<String>`, `Binding<String>`, a store field, `ValidatedSignal<String>`",
    note = "shown read-only: `&str`, `String`, a closure returning `String`, `Memo<String>`, `ReadSignal<String>`",
    note = "for another type that implements `Bind<String>`, pass `x.bind()`"
)]
pub trait IntoCode: sealed::Sealed {}

macro_rules! into_code {
    ($([$($generics:tt)*] $ty:ty => $how:expr;)*) => {$(
        impl<$($generics)*> sealed::Sealed for $ty {
            fn code_text(self) -> CodeText {
                let convert: fn(Self) -> CodeText = $how;
                convert(self)
            }
        }
        impl<$($generics)*> IntoCode for $ty {}
    )*};
}

/// Shown text is laid out as the viewer of a file would: no empty line after the last
/// line break, and Windows line breaks are line breaks.
fn tidy(mut text: String, returns: &RefCell<Vec<usize>>) -> String {
    returns.borrow_mut().clear();
    if text.contains('\r') {
        let found = text.match_indices("\r\n").map(|(at, _)| at);
        returns.borrow_mut().extend(found);
        text = text.replace("\r\n", "\n");
    }
    if text.ends_with('\n') {
        text.pop();
    }
    text
}

/// A text computed from signals: computed again only when one of them changes.
fn computed(get: impl Fn() -> String + 'static) -> CodeText {
    let returns = Rc::new(RefCell::new(Vec::new()));
    let found = returns.clone();
    let text = Memo::new(move || tidy(get(), &found));
    CodeText::shown(move || text.get(), returns)
}

/// A text that never changes.
fn fixed(text: String) -> CodeText {
    let returns = Rc::default();
    let text = tidy(text, &returns);
    CodeText::shown(move || text.clone(), returns)
}

into_code! {
    [] RwSignal<String> => CodeText::editable;
    [] Binding<String> => CodeText::editable;
    [S: 'static] SignalSlice<S, String> => CodeText::editable;
    [] ValidatedSignal<String> => CodeText::editable;
    [] &ValidatedSignal<String> => CodeText::editable;
    [] &str => |text| fixed(text.to_owned());
    [] String => fixed;
    [] Memo<String> => |text| computed(move || text.get());
    [] ReadSignal<String> => |text| computed(move || text.get());
    [F: Fn() -> String + 'static] F => |get| computed(get);
}

/// A box for code, with line numbers and highlighting. Made by [`code_box`].
pub struct CodeBox {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<String>,
    area: Area,
    code: Code,
}

/// Creates a box for code: monospace, with line numbers, highlighting by
/// [`language`](CodeBox::language), and lines that keep their length unless
/// [`word_wrap`](CodeBox::word_wrap) says otherwise. It edits and selects like
/// [`multi_line_text_box`](crate::multi_line_text_box).
///
/// What you pass decides whether it can be edited, see [`IntoCode`]:
///
/// - a `RwSignal<String>` (or another writable handle) is **edited**;
/// - a `&str`, a `String`, a closure or a `Memo` is **shown, read-only**. So
///   `code_box(move || text.get())` cannot be typed in; `code_box(text)` can.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{code_box, syntax, vstack};
/// let source = signal(String::from("{\"on\": true}"));
/// let view = vstack((
///     code_box(source).language(syntax::JSON),
///     code_box("fn main() {}").language(syntax::RUST),
/// ));
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn code_box(text: impl IntoCode) -> CodeBox {
    let text = sealed::Sealed::code_text(text);
    let mut area = Area::new(text.text, 480.0, 220.0);
    area.shown = text.shown;
    CodeBox {
        modifiers: Default::default(),
        options: Default::default(),
        area,
        code: Code {
            language_prop: ReactiveProp::Static(PLAIN),
            language: PLAIN,
            frame: None,
            ranges: None,
            returns: text.returns,
            numbers_prop: ReactiveProp::Static(true),
            numbers: false,
            overlay_prop: None,
            overlay: None,
            indents_prop: ReactiveProp::Static(true),
            indents: true,
            keys: Default::default(),
            #[cfg(feature = "a11y")]
            leave_hint: String::new(),
        },
    }
}

impl CodeBox {
    crate::form::field_methods!(String);
    crate::form::string_methods!();
    area_methods!();
    crate::textbox::input_style_method!(area.restyle);

    /// The language that is highlighted, such as [`syntax::JSON`](crate::syntax::JSON)
    /// or one of the application's. The default is [`PLAIN`].
    #[inline(never)]
    pub fn language(mut self, language: impl IntoReactive<Language>) -> Self {
        self.code.language_prop = language.into_reactive();
        self
    }

    /// Shown by default.
    #[inline(never)]
    pub fn line_numbers(mut self, show: impl IntoReactive<bool>) -> Self {
        self.code.numbers_prop = show.into_reactive();
        self
    }

    /// Also colours `{{name}}` template variables, in any language.
    #[inline(never)]
    pub fn highlight_placeholders(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.code.overlay_prop = Some((enabled.into_reactive(), mark_placeholders));
        self
    }

    /// Marks ranges of the text, such as the errors a check found. Each mark underlines
    /// its range or puts a background behind it, shows a sign beside the line number
    /// and may have a tooltip, which screen readers hear on the line of the caret.
    ///
    /// The ranges are bytes of the text as the application has it. While the user types,
    /// the marks move with their text, until the application gives a list that differs
    /// or writes the text itself. A range that does not fit the text is cut to it.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::{CodeMark, MarkTone, code_box};
    /// let source = signal(String::from("{\"on\": ture}"));
    /// let view = code_box(source).marks(move || {
    ///     let found = source.with(|text| text.find("ture"));
    ///     found
    ///         .map(|at| CodeMark::new(at..at + 4, MarkTone::Error).tooltip("Unknown word"))
    ///         .into_iter()
    ///         .collect::<Vec<_>>()
    /// });
    /// ```
    #[inline(never)]
    pub fn marks(mut self, marks: impl IntoReactive<Vec<CodeMark>>) -> Self {
        let source = marks.into_reactive();
        let returns = self.code.returns.clone();
        self.code.ranges = Some(crate::code_marks::layer(source, returns));
        self
    }

    /// A quiet look for a box that is only shown, such as a payload inside a card: a
    /// soft tint with no border, and no strip behind the line numbers. A box that can
    /// be typed in keeps its frame.
    ///
    /// ```
    /// use sagui_widgets::code_box;
    /// let view = code_box("{\"id\": 7}").quiet().rows(1, 8);
    /// ```
    #[inline(never)]
    pub fn quiet(mut self) -> Self {
        self.code.frame = Some(quiet_frame);
        self
    }

    /// The columns between two tab stops, counted in spaces. The default is 4.
    #[inline(never)]
    pub fn tab_width(mut self, columns: usize) -> Self {
        self.area.tab_width = columns.max(1);
        self
    }

    /// Whether Tab and Shift+Tab indent in an editable box, as they do by default. While
    /// they do, Escape followed by Tab leaves the box, and so does Tab right after the
    /// focus came in by Tab. With `false`, Tab always moves the focus.
    #[inline(never)]
    pub fn tab_indents(mut self, indents: impl IntoReactive<bool>) -> Self {
        self.code.indents_prop = indents.into_reactive();
        self
    }

    /// Called for user edits, including accessibility writes. Application writes
    /// and transient input method composition are excluded.
    #[inline(never)]
    pub fn on_change(self, mut handler: impl FnMut(String) + 'static) -> Self {
        self.on_change_with(move |value, _| handler(value))
    }

    /// Like [`on_change`](Self::on_change), with the context.
    #[inline(never)]
    pub fn on_change_with(
        mut self,
        handler: impl FnMut(String, &mut sagui_core::tree::Cx<'_>) + 'static,
    ) -> Self {
        self.options.change = Some(BoxFn::new(Box::new(handler)));
        self
    }
}

impl CodeBox {
    common_modifiers!();
    common_height!();
    common_width!();
}

impl View for CodeBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        if let Some(marks) = &mut self.code.ranges {
            marks.0.mount();
        }
        let code = Box::new(CodeSlot(Box::new(self.code)));
        let id = self.area.build(tree, self.options, Some(code));
        modifiers.apply(tree, id)
    }
}

/// Adds tokens on top of those of the language.
type Overlay = fn(&str, &mut Vec<Token>);

struct Code {
    language_prop: ReactiveProp<Language>,
    language: Language,
    numbers_prop: ReactiveProp<bool>,
    numbers: bool,
    overlay_prop: Option<(ReactiveProp<bool>, Overlay)>,
    overlay: Option<Overlay>,
    frame: Option<FramePaint>,
    ranges: Option<Box<MarkSlot>>,
    returns: Option<Rc<RefCell<Vec<usize>>>>,
    indents_prop: ReactiveProp<bool>,
    indents: bool,
    keys: Keys,
    #[cfg(feature = "a11y")]
    leave_hint: String,
}

impl CodeLayer for Code {
    fn update(&mut self) -> (bool, bool) {
        let mut relines = self.language_prop.update(&mut self.language);
        if let Some((prop, overlay)) = &self.overlay_prop {
            let next = prop.eval().then_some(*overlay);
            relines |= next.is_some() != self.overlay.is_some();
            self.overlay = next;
        }
        let numbers = self.numbers_prop.update(&mut self.numbers);
        let indents = self.indents_prop.update(&mut self.indents);
        let marks = self.ranges.as_mut().is_some_and(|m| m.0.update());
        (relines, relines || numbers || indents || marks)
    }

    fn frame(&self) -> Option<FramePaint> {
        self.frame
    }

    fn marks(&self) -> Option<&MarkSlot> {
        self.ranges.as_deref()
    }

    fn marks_mut(&mut self) -> Option<&mut MarkSlot> {
        self.ranges.as_deref_mut()
    }

    fn preview_key(&mut self, key: Key, modifiers: Modifiers, editable: bool) -> bool {
        self.keys.preview(key, modifiers, editable && self.indents)
    }

    fn focused_by_tab(&mut self) {
        self.keys.focused_by_tab();
    }

    #[cfg(feature = "a11y")]
    fn touched(&mut self) {
        self.keys.touched();
    }

    fn event(
        &mut self,
        buf: &mut TextBuffer,
        event: &Event,
        policy: EditPolicy,
        tab_width: usize,
    ) -> Option<Outcome> {
        let style = Style {
            tab: self.indents,
            tab_width,
            after: self.language.opening(),
        };
        self.keys.event(buf, event, policy, style)
    }

    #[cfg(feature = "a11y")]
    fn localize(&mut self, localization: &Localization) {
        localization
            .message(Message::CodeBoxLeave)
            .clone_into(&mut self.leave_hint);
        if let Some(marks) = &mut self.ranges {
            marks.0.localize(localization);
        }
    }

    #[cfg(feature = "a11y")]
    fn describe(&self, node: &mut sagui_core::accesskit::Node) {
        if self.indents {
            node.set_description(self.leave_hint.clone());
        }
    }

    fn highlight(&self, line: &str, state: &mut LineState) -> Vec<Span> {
        let mut tokens = Vec::new();
        *state = self.language.highlight(line, *state, &mut tokens);
        if let Some(overlay) = self.overlay {
            overlay(line, &mut tokens);
        }
        spans(line, tokens)
    }

    fn color(&self, kind: TokenKind, theme: &Theme) -> Color {
        token_color(kind, theme)
    }

    fn line_numbers(&self) -> bool {
        self.numbers
    }

    fn paint_gutter(
        &self,
        cx: &mut PaintCx<'_>,
        bounds: Rect,
        width: f64,
        style: &crate::textbox::InputStyle,
    ) {
        let theme = *cx.theme();
        // Only rounded-rect and rect fills, which every backend draws exactly: a rounded
        // rect that overshoots the gutter, then the overshoot painted back.
        let inner = bounds.inset(-1.0);
        let radius = (style.radius - 1.0).max(0.0);
        let right = (bounds.x0 + width).min(inner.x1);
        if right <= inner.x0 {
            return;
        }
        let over = (right + radius).min(inner.x1);
        let rounded = Rect::new(inner.x0, inner.y0, over, inner.y1);
        cx.fill_rounded_rect(RoundedRect::from_rect(rounded, radius), theme.colors.hover);
        if over > right {
            let back = Rect::new(right, inner.y0, over, inner.y1);
            cx.fill_rect(back, style.background);
        }
    }

    fn paint_number(&self, cx: &mut PaintCx<'_>, line: usize, at: Point, size: f64) {
        let color = cx.theme().colors.muted;
        cx.draw_text_styled(
            format!("{:>3}", line + 1),
            at,
            size,
            FontSpec::new(FontFamily::Monospace, FontWeight::Normal),
            color,
        );
    }
}

/// The frame of [`CodeBox::quiet`] while the box is read-only.
fn quiet_frame(
    cx: &mut PaintCx<'_>,
    bounds: Rect,
    state: NodeFlags,
    restyle: &crate::textbox::InputRestyle,
) {
    let theme = cx.theme();
    let colors = theme.colors;
    let mut style = crate::textbox::InputStyle {
        background: if state.contains(NodeFlags::DISABLED) {
            colors.disabled_fill
        } else {
            colors.hover
        },
        border: Color::TRANSPARENT,
        radius: theme.input.radius.into(),
    };
    if let Some(restyle) = restyle {
        style = restyle(style, theme, state, false);
    }
    let shape = RoundedRect::from_rect(bounds, style.radius);
    cx.fill_rounded_rect(shape, style.background);
    if state.contains(NodeFlags::FOCUS_VISIBLE) {
        cx.stroke_rounded_rect(shape, colors.focus_ring, 2.0);
    } else if style.border.a > 0 {
        cx.stroke_rounded_rect(shape, style.border, 1.0);
    }
}

/// `position` moved back into `line` and to a char boundary.
fn boundary(line: &str, position: usize) -> usize {
    let mut position = position.min(line.len());
    while !line.is_char_boundary(position) {
        position -= 1;
    }
    position
}

/// Turns what a language reported into runs of chars that cover the line once and in
/// order, whatever it reported.
fn spans(line: &str, mut tokens: Vec<Token>) -> Vec<Span> {
    sagui_core::sort_slice_by(&mut tokens, &mut |a, b| a.start.cmp(&b.start));
    let mut out: Vec<Span> = Vec::with_capacity(tokens.len());
    // The byte and the char up to which the line is covered.
    let (mut byte, mut chars) = (0, 0);
    let end = Token::new(line.len()..line.len(), TokenKind::Plain);
    for token in tokens.into_iter().chain([end]) {
        let from = boundary(line, token.start).max(byte);
        let to = boundary(line, token.end);
        for (to, kind) in [(from, TokenKind::Plain), (to, token.kind)] {
            if to <= byte {
                continue;
            }
            let next = chars + line[byte..to].chars().count();
            match out.last_mut() {
                Some(last) if last.kind == kind => last.end = next,
                _ => out.push(Span {
                    start: chars,
                    end: next,
                    kind,
                }),
            }
            (byte, chars) = (to, next);
        }
    }
    out
}

/// `{{...}}` closed on the same line, over whatever the language made of it.
fn mark_placeholders(line: &str, tokens: &mut Vec<Token>) {
    let mut from = 0;
    while let Some(open) = line[from..].find("{{").map(|at| from + at) {
        let Some(end) = line[open + 2..].find("}}").map(|at| open + at + 4) else {
            break;
        };
        // What is left of the tokens on both sides of it.
        let mut cut = Vec::with_capacity(tokens.len() + 2);
        for token in tokens.drain(..) {
            if token.start < open {
                cut.push(Token::new(token.start..token.end.min(open), token.kind));
            }
            if token.end > end {
                cut.push(Token::new(token.start.max(end)..token.end, token.kind));
            }
        }
        cut.push(Token::new(open..end, TokenKind::Placeholder));
        *tokens = cut;
        from = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_edit::tests::Random;

    #[test]
    fn whatever_a_language_reports_becomes_runs_that_cover_the_line_once() {
        const LINE: &str = "a é漢😀 {{x}} b";
        let mut random = Random(3);
        for _ in 0..5_000 {
            let tokens: Vec<Token> = (0..random.below(8))
                .map(|_| {
                    let pick = |random: &mut Random| {
                        if random.below(20) == 0 {
                            usize::MAX
                        } else {
                            random.below(LINE.len() + 4)
                        }
                    };
                    let kind = [TokenKind::Keyword, TokenKind::Number][random.below(2)];
                    Token::new(pick(&mut random)..pick(&mut random), kind)
                })
                .collect();
            let mut marked = tokens.clone();
            mark_placeholders(LINE, &mut marked);
            for tokens in [tokens, marked] {
                let mut at = 0;
                for span in spans(LINE, tokens) {
                    assert_eq!(span.start, at);
                    assert!(span.end > at);
                    at = span.end;
                }
                assert_eq!(at, LINE.chars().count());
            }
        }
    }

    #[test]
    fn a_token_that_starts_first_wins_and_bytes_become_chars() {
        let got = spans(
            "é漢ab",
            vec![
                Token::new(3..6, TokenKind::Number),
                Token::new(0..4, TokenKind::Keyword),
            ],
        );
        let span = |start, end, kind| Span { start, end, kind };
        assert_eq!(
            got,
            [
                span(0, 1, TokenKind::Keyword),
                span(1, 2, TokenKind::Number),
                span(2, 3, TokenKind::Number),
                span(3, 4, TokenKind::Plain),
            ]
            .into_iter()
            .fold(Vec::<Span>::new(), |mut all, s| {
                match all.last_mut() {
                    Some(last) if last.kind == s.kind => last.end = s.end,
                    _ => all.push(s),
                }
                all
            })
        );
    }
}
