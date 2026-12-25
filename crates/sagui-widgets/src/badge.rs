//! [`Badge`] status pills and the [`count_pill`].

use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::Theme;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// The colours of a [`Badge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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

impl IntoReactive<BadgeTone> for BadgeTone {
    fn into_reactive(self) -> ReactiveProp<BadgeTone> {
        ReactiveProp::Static(self)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    /// A count of zero: muted text without a pill.
    Empty,
}

/// How much of its ink tints the neutral pill.
const NEUTRAL_ALPHA: u8 = 36;

/// Fill and ink.
fn colors(theme: &Theme, tone: Tone, disabled: bool) -> (Option<Color>, Color) {
    let c = theme.colors;
    if disabled {
        let fill = (tone != Tone::Empty).then_some(c.disabled_fill);
        return (fill, c.disabled_text);
    }
    match tone {
        // A tint of its own ink, not a grey of its own: it stays a pill on a
        // selected or hovered row, which is filled with those greys.
        Tone::Neutral => (Some(c.muted.with_alpha(NEUTRAL_ALPHA)), c.muted),
        Tone::Accent => (Some(c.pill), c.on_pill),
        Tone::Success => (Some(c.success_soft), c.success),
        Tone::Warning => (Some(c.warning_soft), c.warning),
        Tone::Danger => (Some(c.danger_soft), c.danger),
        Tone::Empty => (None, c.muted),
    }
}

/// A short status in a pill, made by [`badge`] or [`count_pill`].
pub struct Badge {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    icon: Option<Icon>,
    tone: ReactiveProp<BadgeTone>,
    /// Whether the text is a count, whose zero is shown muted.
    count: bool,
}

/// A short status such as "Draft", neutral until a tone is chosen. It takes no
/// focus and no clicks.
///
/// ```ignore
/// badge("Active").success()
/// ```
pub fn badge(text: impl IntoTextSource) -> Badge {
    Badge {
        modifiers: Default::default(),
        text: text.into_text_source(),
        icon: None,
        tone: ReactiveProp::Static(BadgeTone::Neutral),
        count: false,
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
    pub fn tone(mut self, tone: impl IntoReactive<BadgeTone>) -> Self {
        self.tone = tone.into_reactive();
        self
    }
    /// Uses the accent colour.
    pub fn accent(self) -> Self {
        self.tone(BadgeTone::Accent)
    }
    /// Uses the colour for success.
    pub fn success(self) -> Self {
        self.tone(BadgeTone::Success)
    }
    /// Uses the colour for warnings.
    pub fn warning(self) -> Self {
        self.tone(BadgeTone::Warning)
    }
    /// Uses the colour for errors and destructive actions.
    pub fn danger(self) -> Self {
        self.tone(BadgeTone::Danger)
    }
    /// An icon before the text. It is decorative: the text is what is read.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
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
                shown_tone: BadgeTone::Neutral,
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

impl BadgeWidget {
    fn tone(&self) -> Tone {
        if self.source.count && self.text == "0" {
            Tone::Empty
        } else {
            match self.shown_tone {
                BadgeTone::Neutral => Tone::Neutral,
                BadgeTone::Accent => Tone::Accent,
                BadgeTone::Success => Tone::Success,
                BadgeTone::Warning => Tone::Warning,
                BadgeTone::Danger => Tone::Danger,
            }
        }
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
        let height = f64::from(caption.line_height + theme.metrics.gap_label);
        let width = lead + self.text_size.width + f64::from(theme.metrics.gap_label) * 4.0;
        constraints.constrain(Size::new(width.max(height), height))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let (fill, ink) = colors(&theme, self.tone(), state.contains(NodeFlags::DISABLED));
        if let Some(fill) = fill {
            let radius = bounds.height() as f32 * 0.5;
            cx.fill_rounded_rect(crate::chrome::rounded(bounds, radius), fill);
        }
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
