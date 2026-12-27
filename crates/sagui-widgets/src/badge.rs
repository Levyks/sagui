//! [`Badge`] status pills and the [`count_pill`].

use crate::chrome::Restyle;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::RoundedRect;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::Theme;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::rc::Rc;

/// The colours of a [`Badge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum BadgeTone {
    /// Grey, for a state that needs no attention. The default.
    #[default]
    Neutral,
    /// The accent of the theme.
    Accent,
    Success,
    Warning,
    /// The theme's colour for errors and destructive actions.
    Danger,
}

impl BadgeTone {
    /// The fill and the ink of this tone, as a [`Badge`] has them, for a widget
    /// that marks things of its own.
    ///
    /// ```
    /// # use sagui_core::style::Theme;
    /// # use sagui_widgets::BadgeTone;
    /// let (fill, ink) = BadgeTone::Danger.colors(&Theme::sagui());
    /// assert_eq!(ink, Theme::sagui().colors.danger);
    /// ```
    pub fn colors(self, theme: &Theme) -> (Color, Color) {
        let c = theme.colors;
        match self {
            // A tint of its own ink, not a grey of its own: it stays a pill on a
            // selected or hovered row, which is filled with those greys.
            Self::Neutral => (c.muted.with_alpha(NEUTRAL_ALPHA), c.muted),
            Self::Accent => (c.pill, c.on_pill),
            Self::Success => (c.success_soft, c.success),
            Self::Warning => (c.warning_soft, c.warning),
            Self::Danger => (c.danger_soft, c.danger),
        }
    }
}

impl IntoReactive<BadgeTone> for BadgeTone {
    fn into_reactive(self) -> ReactiveProp<BadgeTone> {
        ReactiveProp::Static(self)
    }
}

/// How much of its ink tints the neutral pill.
const NEUTRAL_ALPHA: u8 = 36;

/// Fill and ink. No tone is a count of zero: muted text without a pill.
fn colors(theme: &Theme, tone: Option<BadgeTone>, disabled: bool) -> (Option<Color>, Color) {
    let c = theme.colors;
    if disabled {
        return (tone.map(|_| c.disabled_fill), c.disabled_text);
    }
    match tone {
        Some(tone) => {
            let (fill, ink) = tone.colors(theme);
            (Some(fill), ink)
        }
        None => (None, c.muted),
    }
}

/// What a badge paints, for [`Badge::style`].
///
/// Each call gets the style that the theme gives for the state and returns the
/// one to paint. Later releases may add fields, so write a style from the given
/// one, with `..s`:
/// `BadgeStyle { radius: 4.0, ..s }`.
#[derive(Clone, Copy, Debug)]
pub struct BadgeStyle {
    /// Fill of the pill; transparent for none.
    pub background: Color,
    /// Text and icon.
    pub foreground: Color,
    pub border: Option<Color>,
    pub radius: f64,
}

/// Paints the pill as the style says, from the style of the theme, and returns
/// the colour of the text.
type Custom = dyn Fn(&mut PaintCx<'_>, Rect, BadgeStyle, NodeFlags) -> Color;

/// A short status in a pill, made by [`badge`] or [`count_pill`].
pub struct Badge {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    icon: Option<Icon>,
    tone: ReactiveProp<BadgeTone>,
    /// Whether the text is a count, whose zero is shown muted.
    count: bool,
    style: Restyle<Custom>,
}

/// A short status such as "Draft", neutral until a tone is chosen. It takes no
/// focus and no clicks.
///
/// ```ignore
/// badge("Active").success()
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn badge(text: impl IntoTextSource) -> Badge {
    Badge {
        modifiers: Default::default(),
        text: text.into_text_source(),
        icon: None,
        tone: ReactiveProp::Static(BadgeTone::Neutral),
        count: false,
        style: None,
    }
}

/// A number in an accent pill, as beside a tree item. Zero is shown muted and
/// without the pill.
pub fn count_pill(count: impl IntoReactive<usize>) -> Badge {
    let count = count.into_reactive();
    Badge {
        tone: ReactiveProp::Static(BadgeTone::Accent),
        count: true,
        ..badge(move || count.eval().to_string())
    }
}

impl Badge {
    /// The colours, as a value or a signal, for a status that changes while the
    /// badge is shown. Default: `BadgeTone::Neutral`.
    #[inline(never)]
    pub fn tone(mut self, tone: impl IntoReactive<BadgeTone>) -> Self {
        self.tone = tone.into_reactive();
        self
    }
    /// Uses the accent colour.
    #[inline(never)]
    pub fn accent(self) -> Self {
        self.tone(BadgeTone::Accent)
    }
    /// Uses the colour for success.
    #[inline(never)]
    pub fn success(self) -> Self {
        self.tone(BadgeTone::Success)
    }
    /// Uses the colour for warnings.
    #[inline(never)]
    pub fn warning(self) -> Self {
        self.tone(BadgeTone::Warning)
    }
    /// Uses the colour for errors and destructive actions.
    #[inline(never)]
    pub fn danger(self) -> Self {
        self.tone(BadgeTone::Danger)
    }
    /// An icon before the text. It is decorative: the text is what is read.
    #[inline(never)]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Adjusts the look. `f` receives the style the theme and the tone give and
    /// the state of the widget, and returns the style to paint. A disabled
    /// badge keeps the disabled colours.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(BadgeStyle, &Theme, NodeFlags) -> BadgeStyle + 'static,
    ) -> Self {
        self.style = Some(Rc::new(Box::new(
            move |cx: &mut PaintCx<'_>, bounds, default: BadgeStyle, state: NodeFlags| {
                let theme = *cx.theme();
                let mut style = f(default, &theme, state);
                if state.contains(NodeFlags::DISABLED) {
                    style.background = default.background;
                    style.foreground = default.foreground;
                    style.border = style.border.map(|_| theme.colors.hairline);
                }
                let shape = RoundedRect::from_rect(bounds, style.radius.max(0.0));
                if style.background.a != 0 {
                    cx.fill_rounded_rect(shape, style.background);
                }
                if let Some(border) = style.border {
                    cx.stroke_rounded_rect(shape, border, 1.0);
                }
                style.foreground
            },
        )));
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

struct BadgeWidget {
    source: Badge,
    text: String,
    text_size: Size,
    /// How much of the text is cut.
    unfit: f64,
    shown_tone: BadgeTone,
}

impl View for Badge {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            BadgeWidget {
                source: self,
                text: String::new(),
                text_size: Size::ZERO,
                unfit: 0.0,
                shown_tone: BadgeTone::Neutral,
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

impl BadgeWidget {
    fn tone(&self) -> Option<BadgeTone> {
        let empty = self.source.count && self.text == "0";
        (!empty).then_some(self.shown_tone)
    }
}

/// Side of the icon inside a badge.
fn icon_side(theme: &Theme) -> f64 {
    theme.typography.caption.size.into()
}

impl Widget for BadgeWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.source.text.eval();
            let tone = self.source.tone.eval();
            let changed = next != self.text || tone != self.shown_tone;
            self.text = next;
            self.shown_tone = tone;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let caption = theme.typography.caption;
        self.text_size = cx.measure_text(&self.text, caption.size.into());
        let lead = match self.source.icon {
            Some(_) => icon_side(&theme) + f64::from(theme.metrics.gap_label),
            None => 0.0,
        };
        let height = f64::from(caption.line_height + theme.badge.padding_y * 2.0);
        let width = lead + self.text_size.width + f64::from(theme.badge.padding_x) * 2.0;
        self.unfit = cx.cut_off(lead + self.text_size.width, constraints);
        constraints.constrain(Size::new(width.max(height), height))
    }

    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let (fill, ink) = colors(&theme, self.tone(), state.contains(NodeFlags::DISABLED));
        let pill = bounds.height() as f32 * 0.5;
        let radius = theme.badge.radius.unwrap_or(pill);
        let ink = match &self.source.style {
            Some(custom) => {
                let style = BadgeStyle {
                    background: fill.unwrap_or(Color::TRANSPARENT),
                    foreground: ink,
                    border: None,
                    radius: radius.into(),
                };
                custom(cx, bounds, style, state)
            }
            None => {
                if let Some(fill) = fill {
                    cx.fill_rounded_rect(crate::chrome::rounded(bounds, radius), fill);
                }
                ink
            }
        };
        let icon = icon_side(&theme);
        let lead = match self.source.icon {
            Some(_) => icon + f64::from(theme.metrics.gap_label),
            None => 0.0,
        };
        let width = lead + self.text_size.width;
        let x = bounds.x0 + (bounds.width() - width).max(0.0) * 0.5;
        let paint = |cx: &mut PaintCx<'_>| {
            if let Some(glyph) = self.source.icon {
                let y = bounds.center().y - icon * 0.5;
                cx.draw_icon(glyph, Rect::new(x, y, x + icon, y + icon), ink);
            }
            let y = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
            cx.draw_text(
                self.text.clone(),
                Point::new(x + lead, y),
                theme.typography.caption.size.into(),
                ink,
            );
        };
        if width > bounds.width() + 0.5 {
            cx.with_clip(bounds, paint);
        } else {
            paint(cx);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Label);
        node.set_value(self.text.clone());
        Some(node)
    }
}
