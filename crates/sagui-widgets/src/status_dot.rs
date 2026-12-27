//! A small dot that says how something is doing: [`status_dot`].

use crate::badge::BadgeTone;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::time::Duration;

/// One ring of a pulsing dot, from the dot outwards.
const PULSE: f64 = 1.6;
/// The ring grows and fades slowly enough for this many frames.
const PULSE_FRAME: Duration = Duration::from_millis(50);

/// The view made by [`status_dot`].
pub struct StatusDot {
    modifiers: sagui_core::tree::Modifiers,
    name: TextSource,
    tone: ReactiveProp<BadgeTone>,
    pulse: ReactiveProp<bool>,
}

/// A dot in the colour of a tone. `name` is what a screen reader says in its
/// place, such as "Online": colour alone tells them nothing. Beside the dot,
/// show the same in text for people who cannot tell the colours apart, or give
/// it a tooltip.
///
/// ```ignore
/// status_dot("Online").success()
/// status_dot(move || state.get().name()).tone(move || state.get().tone()).pulse(busy)
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn status_dot(name: impl IntoTextSource) -> StatusDot {
    StatusDot {
        modifiers: Default::default(),
        name: name.into_text_source(),
        tone: ReactiveProp::Static(BadgeTone::Neutral),
        pulse: ReactiveProp::Static(false),
    }
}

impl StatusDot {
    /// The colour, as a value or a signal. Default: `BadgeTone::Neutral`, grey.
    #[inline(never)]
    pub fn tone(mut self, tone: impl IntoReactive<BadgeTone>) -> Self {
        self.tone = tone.into_reactive();
        self
    }
    /// The accent of the theme.
    #[inline(never)]
    pub fn accent(self) -> Self {
        self.tone(BadgeTone::Accent)
    }
    /// The colour for success.
    #[inline(never)]
    pub fn success(self) -> Self {
        self.tone(BadgeTone::Success)
    }
    /// The colour for warnings.
    #[inline(never)]
    pub fn warning(self) -> Self {
        self.tone(BadgeTone::Warning)
    }
    /// The colour for errors.
    #[inline(never)]
    pub fn danger(self) -> Self {
        self.tone(BadgeTone::Danger)
    }

    /// Sends rings out of the dot while true, for something that is going on.
    /// With reduced motion the dot holds still.
    #[inline(never)]
    pub fn pulse(mut self, pulse: impl IntoReactive<bool>) -> Self {
        self.pulse = pulse.into_reactive();
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

#[cfg_attr(not(feature = "a11y"), allow(dead_code))]
struct Dot {
    source: StatusDot,
    name: String,
    tone: BadgeTone,
    pulse: bool,
}

impl View for StatusDot {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            Dot {
                source: self,
                name: String::new(),
                tone: BadgeTone::Neutral,
                pulse: false,
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

impl Widget for Dot {
    fn debug_name(&self) -> &'static str {
        "status_dot"
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::PaintOnly
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = (
                self.source.name.eval(),
                self.source.tone.eval(),
                self.source.pulse.eval(),
            );
            let changed = next.0 != self.name || next.1 != self.tone || next.2 != self.pulse;
            (self.name, self.tone, self.pulse) = next;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let side = f64::from(cx.theme().metrics.icon_size);
        constraints.constrain(Size::new(side, side))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let c = cx.theme().colors;
        let color = if state.contains(NodeFlags::DISABLED) {
            c.disabled_text
        } else {
            match self.tone {
                BadgeTone::Neutral => c.muted,
                BadgeTone::Accent => c.accent,
                BadgeTone::Success => c.success,
                BadgeTone::Warning => c.warning,
                BadgeTone::Danger => c.danger,
            }
        };
        let side = bounds.width().min(bounds.height());
        let radius = side * 0.25;
        if self.pulse && cx.repaint_after(PULSE_FRAME) {
            let phase = (cx.now().as_secs_f64() / PULSE).fract();
            let ring = radius + (side * 0.5 - radius) * phase;
            let alpha = ((1.0 - phase) * 150.0) as u8;
            cx.fill_circle(bounds.center(), ring, color.with_alpha(alpha));
        }
        cx.fill_circle(bounds.center(), radius, color);
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Node, Role};
        let mut node = Node::new(Role::Image);
        node.set_label(self.name.clone());
        Some(node)
    }
}
