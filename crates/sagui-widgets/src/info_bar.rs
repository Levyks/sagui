//! A message that stays on the page: [`info_bar`].

use crate::badge::BadgeTone;
use crate::icon_press::IconPress;
use crate::label::{IntoTextSource, TextSource};
use crate::rich_text::{TextWrapping, text_block};
use crate::toast::{Level, level_mark};
use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::Message;
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};

type Build = Box<dyn FnOnce(&mut UiTree) -> NodeId>;
type Close = BoxFn<dyn FnMut()>;

/// Puts the close button in the tree.
type MountClose = fn(&mut UiTree, RwSignal<u32>) -> NodeId;

/// The view made by [`info_bar`].
pub struct InfoBar {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    title: Option<TextSource>,
    tone: ReactiveProp<BadgeTone>,
    actions: Vec<Build>,
    close: Option<(Close, MountClose)>,
}

/// A message that stays where it is put until the application takes it away,
/// unlike a [toast](crate::toasts). Screen readers announce it when it appears;
/// only an error interrupts them.
///
/// ```ignore
/// info_bar("The device has not reported since yesterday.")
///     .title("Out of date")
///     .warning()
///     .action(button("Read now").on_click(read))
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn info_bar(text: impl IntoTextSource) -> InfoBar {
    InfoBar {
        modifiers: Default::default(),
        text: text.into_text_source(),
        title: None,
        tone: ReactiveProp::Static(BadgeTone::Neutral),
        actions: Vec::new(),
        close: None,
    }
}

impl InfoBar {
    /// A short line in bold before the text.
    #[inline(never)]
    pub fn title(mut self, title: impl IntoTextSource) -> Self {
        self.title = Some(title.into_text_source());
        self
    }

    /// The colours and the mark, as a value or a signal. `Neutral`, the
    /// default, and `Accent` both look like information.
    #[inline(never)]
    pub fn tone(mut self, tone: impl IntoReactive<BadgeTone>) -> Self {
        self.tone = tone.into_reactive();
        self
    }

    /// Something worked.
    #[inline(never)]
    pub fn success(self) -> Self {
        self.tone(BadgeTone::Success)
    }

    /// Something needs attention.
    #[inline(never)]
    pub fn warning(self) -> Self {
        self.tone(BadgeTone::Warning)
    }

    /// Something failed. Screen readers announce it at once.
    #[inline(never)]
    pub fn danger(self) -> Self {
        self.tone(BadgeTone::Danger)
    }

    /// Adds something to do about it, usually a button. Call it once for each.
    #[inline(never)]
    pub fn action(mut self, view: impl View + 'static) -> Self {
        self.actions.push(Box::new(move |tree| view.build(tree)));
        self
    }

    /// Shows a close button. `on_close` is to take the bar away, for example
    /// by writing the signal that [`show`](crate::show) reads. A focus that the
    /// keyboard put on the button moves on to what follows the bar.
    ///
    /// ```ignore
    /// show(move || !closed.get(), info_bar("Saved").on_close(move || closed.set(true)))
    /// ```
    #[inline(never)]
    pub fn on_close(mut self, on_close: impl FnMut() + 'static) -> Self {
        self.close = Some((BoxFn::new(Box::new(on_close)), |tree, asked| {
            let button = IconPress::new(Message::Close, close_mark, move |_| {
                asked.update(|n| *n += 1);
            });
            tree.insert_widget(button, SmallVec::new())
        }));
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

fn close_mark(cx: &mut PaintCx<'_>, center: Point, size: f64, color: sagui_core::color::Color) {
    crate::icons::draw_close_x(cx, center, size * 0.25, color);
}

impl View for InfoBar {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let mut texts: SmallVec<[NodeId; 8]> = SmallVec::new();
        if let Some(title) = &self.title {
            texts.push(
                text_block(title.clone())
                    .wrapping(TextWrapping::Wrap)
                    .bold()
                    .build(tree),
            );
        }
        texts.push(
            text_block(self.text.clone())
                .wrapping(TextWrapping::Wrap)
                .build(tree),
        );
        let message = tree.insert_widget(
            MessageView {
                title: self.title,
                text: self.text,
                tone: self.tone.clone(),
                label: String::new(),
                urgent: false,
                sizes: SmallVec::new(),
            },
            texts,
        );
        let mut children: SmallVec<[NodeId; 8]> = smallvec![message];
        for action in self.actions {
            children.push(action(tree));
        }
        let actions = children.len() - 1;
        let asked = signal(0);
        let mut close = None;
        if let Some((on_close, mount)) = self.close {
            children.push(mount(tree, asked));
            close = Some(on_close);
        }
        let id = tree.insert_widget(
            Bar {
                tone: self.tone,
                shown: BadgeTone::Neutral,
                actions,
                close,
                asked,
                done: 0,
                sizes: SmallVec::new(),
                below: false,
            },
            children,
        );
        modifiers.apply(tree, id)
    }
}

struct Bar {
    tone: ReactiveProp<BadgeTone>,
    shown: BadgeTone,
    actions: usize,
    close: Option<Close>,
    /// Presses of the close button, and how many were answered.
    asked: RwSignal<u32>,
    done: u32,
    sizes: SmallVec<[Size; 4]>,
    /// The actions are under the message, for lack of room beside it.
    below: bool,
}

/// Padding at the sides, padding above and below, the mark and the gap after it.
fn pads(theme: &sagui_core::style::Theme) -> (f64, f64, f64, f64) {
    (
        f64::from(theme.container.padding),
        f64::from(theme.floating.padding) * 2.0,
        f64::from(theme.metrics.icon_size),
        f64::from(theme.check.gap),
    )
}

/// Places `sizes` from left to right, on a new line where the next does not fit.
fn flow(sizes: &[Size], width: f64, gap: f64, mut place: impl FnMut(usize, Point, Size)) -> f64 {
    let (mut x, mut y, mut line) = (0.0, 0.0, 0.0_f64);
    for (i, &size) in sizes.iter().enumerate() {
        if x > 0.0 && x + size.width > width + 0.5 {
            y += line + gap;
            (x, line) = (0.0, 0.0);
        }
        place(i, Point::new(x, y), size);
        x += size.width + gap;
        line = line.max(size.height);
    }
    y + line
}

impl Widget for Bar {
    fn debug_name(&self) -> &'static str {
        "info_bar"
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let tone = self.tone.eval();
            let asked = self.asked.get();
            let changed = tone != self.shown || asked != self.done;
            self.shown = tone;
            changed
        })
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let asked = self.asked.get_untracked();
        if asked == self.done {
            return false;
        }
        self.done = asked;
        // Only the keyboard is told where it went: after a click, what follows
        // would light up for no reason.
        if let Some((_, true)) = tree.focus_now()
            && tree.may_move_focus_in(self_id)
        {
            tree.focus_next();
        }
        if let Some(close) = &mut self.close {
            reactive::untracked(|| close());
        }
        false
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let (pad, pad_y, mark, gap) = pads(cx.theme());
        let row = f64::from(cx.theme().metrics.control_height);
        let between = f64::from(cx.theme().metrics.gap_label);
        let readable = f64::from(cx.theme().typography.body.size) * 16.0;
        let width = constraints.max.width;
        self.sizes.clear();
        self.sizes.push(Size::ZERO);
        for &child in &children[1..] {
            self.sizes.push(cx.measure_child(
                child,
                BoxConstraints::loose(Size::new(width, f64::INFINITY)),
            ));
        }
        let close = if self.close.is_some() { row + gap } else { 0.0 };
        let acts = &self.sizes[1..=self.actions];
        let acts_width = acts.iter().map(|s| s.width).sum::<f64>()
            + between * self.actions.saturating_sub(1) as f64;
        let room = (width - pad * 2.0 - mark - gap - close).max(0.0);
        let natural = cx.measure_child(
            children[0],
            BoxConstraints::loose(Size::new(f64::INFINITY, f64::INFINITY)),
        );
        self.below = self.actions > 0 && acts_width + gap + natural.width.min(readable) > room;
        let beside = if self.actions > 0 && !self.below {
            acts_width + gap
        } else {
            0.0
        };
        let text = cx.measure_child(
            children[0],
            BoxConstraints::loose(Size::new((room - beside).max(0.0), f64::INFINITY)),
        );
        self.sizes[0] = text;
        let mut height = text.height.max(row);
        if self.below {
            let acts = &self.sizes[1..=self.actions];
            height += between + flow(acts, room, between, |_, _, _| {});
        }
        let width = if width.is_finite() {
            width
        } else {
            pad * 2.0 + mark + gap + text.width + beside + close
        };
        constraints.constrain(Size::new(width, height + pad_y * 2.0))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let (pad, pad_y, mark, gap) = pads(cx.theme());
        let row = f64::from(cx.theme().metrics.control_height);
        let between = f64::from(cx.theme().metrics.gap_label);
        let x = bounds.x0 + pad + mark + gap;
        let top = bounds.y0 + pad_y;
        let text = self.sizes[0];
        let y = top + ((row - text.height) * 0.5).max(0.0);
        cx.arrange_child(children[0], Rect::from_origin_size(Point::new(x, y), text));
        let mut right = bounds.x1 - pad;
        // Actions beside the text are in the middle of the bar, and the close
        // button stays level with them, after them also for the eye.
        let beside = if self.actions > 0 && !self.below {
            (text.height.max(row) - row) * 0.5
        } else {
            0.0
        };
        if self.close.is_some()
            && let Some(&close) = children.last()
        {
            let at = top + beside;
            cx.arrange_child(close, Rect::new(right - row, at, right, at + row));
            right -= row + gap;
        }
        let acts = &self.sizes[1..=self.actions];
        if self.below {
            let under = y + text.height.max(row - (y - top) * 2.0) + between;
            flow(acts, (right - x).max(0.0), between, |i, at, size| {
                let origin = Point::new(x + at.x, under + at.y);
                cx.arrange_child(children[1 + i], Rect::from_origin_size(origin, size));
            });
        } else {
            // In the middle of the bar, also beside a title and a text.
            let height = text.height.max(row);
            for (&child, size) in children[1..=self.actions].iter().zip(acts).rev() {
                let at = Point::new(right - size.width, top + (height - size.height) * 0.5);
                cx.arrange_child(child, Rect::from_origin_size(at, *size));
                right -= size.width + between;
            }
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let (fill, ink, level) = match self.shown {
            BadgeTone::Success => (c.success_soft, c.success, Level::Success),
            BadgeTone::Warning => (c.warning_soft, c.warning, Level::Warning),
            BadgeTone::Danger => (c.danger_soft, c.danger, Level::Danger),
            // No theme colour is as soft as the other three, so the accent is
            // thinned, more over a dark window to weigh as much.
            BadgeTone::Neutral | BadgeTone::Accent => {
                let alpha = if c.window.r < 128 { 42 } else { 22 };
                (c.accent.with_alpha(alpha), c.accent_ink, Level::Info)
            }
        };
        let shape = crate::chrome::rounded(bounds, theme.container.radius);
        cx.fill_rounded_rect(shape, fill);
        cx.stroke_rounded_rect(shape, c.hairline, 1.0);
        let (pad, pad_y, mark, _) = pads(&theme);
        let row = f64::from(theme.metrics.control_height);
        let center = Point::new(bounds.x0 + pad + mark * 0.5, bounds.y0 + pad_y + row * 0.5);
        level_mark(cx, center, mark / 16.0, level, ink);
    }
}

/// The title over the text, read by screen readers as one live region.
#[cfg_attr(not(feature = "a11y"), allow(dead_code))]
struct MessageView {
    title: Option<TextSource>,
    text: TextSource,
    tone: ReactiveProp<BadgeTone>,
    label: String,
    urgent: bool,
    sizes: SmallVec<[Size; 2]>,
}

impl Widget for MessageView {
    fn debug_name(&self) -> &'static str {
        "info_bar_message"
    }

    fn semantic_leaf(&self) -> bool {
        true
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let mut label = self
                .title
                .as_ref()
                .map(TextSource::eval)
                .unwrap_or_default();
            if !label.is_empty() {
                if !label.ends_with(['.', '!', '?', ':']) {
                    label.push('.');
                }
                label.push(' ');
            }
            label.push_str(&self.text.eval());
            let urgent = self.tone.eval() == BadgeTone::Danger;
            let changed = label != self.label || urgent != self.urgent;
            (self.label, self.urgent) = (label, urgent);
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.sizes.clear();
        let mut size = Size::ZERO;
        for &child in children {
            let own = cx.measure_child(child, BoxConstraints::loose(constraints.max));
            size = Size::new(size.width.max(own.width), size.height + own.height);
            self.sizes.push(own);
        }
        constraints.constrain(size)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let mut y = bounds.y0;
        for (&child, size) in children.iter().zip(&self.sizes) {
            cx.arrange_child(child, Rect::new(bounds.x0, y, bounds.x1, y + size.height));
            y += size.height;
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Live, Node, Role};
        let mut node = Node::new(if self.urgent {
            Role::Alert
        } else {
            Role::Status
        });
        node.set_live(if self.urgent {
            Live::Assertive
        } else {
            Live::Polite
        });
        node.set_label(self.label.clone());
        Some(node)
    }
}
