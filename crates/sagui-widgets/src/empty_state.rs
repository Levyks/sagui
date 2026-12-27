//! What a list, page or search shows when there is nothing in it: [`empty_state`].

use crate::label::{IntoTextSource, TextSource};
use crate::rich_text::{TextAlignment, TextWrapping, text_block};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::{Icon, PaintCx};
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

type Build = Box<dyn FnOnce(&mut UiTree) -> NodeId>;

/// The view made by [`empty_state`].
pub struct EmptyState {
    modifiers: sagui_core::tree::Modifiers,
    title: TextSource,
    icon: Option<Icon>,
    description: Option<TextSource>,
    action: Option<Build>,
}

/// A centred message for a place with nothing to show: an optional icon, a title, a
/// description and something to do about it.
///
/// ```ignore
/// empty_state("No devices yet")
///     .description("Devices appear here once they report in.")
///     .action(button("Add device").primary())
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn empty_state(title: impl IntoTextSource) -> EmptyState {
    EmptyState {
        modifiers: Default::default(),
        title: title.into_text_source(),
        icon: None,
        description: None,
        action: None,
    }
}

impl EmptyState {
    /// A large muted picture above the title. It says nothing to assistive technology.
    #[inline(never)]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A sentence or two under the title.
    #[inline(never)]
    pub fn description(mut self, text: impl IntoTextSource) -> Self {
        self.description = Some(text.into_text_source());
        self
    }

    /// Usually a button.
    #[inline(never)]
    pub fn action(mut self, view: impl View + 'static) -> Self {
        self.action = Some(Box::new(move |tree| view.build(tree)));
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for EmptyState {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let mut children: SmallVec<[NodeId; 8]> = SmallVec::new();
        children.push(
            text_block(self.title)
                .wrapping(TextWrapping::Wrap)
                .alignment(TextAlignment::Center)
                .heading()
                .build(tree),
        );
        if let Some(description) = self.description {
            children.push(
                text_block(description)
                    .wrapping(TextWrapping::Wrap)
                    .alignment(TextAlignment::Center)
                    .muted()
                    .build(tree),
            );
        }
        let text_count = children.len();
        if let Some(action) = self.action {
            children.push(action(tree));
        }
        let id = tree.insert_widget(
            Column {
                icon: self.icon,
                text_count,
                sizes: SmallVec::new(),
            },
            children,
        );
        modifiers.apply(tree, id)
    }
}

struct Column {
    icon: Option<Icon>,
    /// The children before the action.
    text_count: usize,
    sizes: SmallVec<[Size; 3]>,
}

impl Column {
    /// Icon size, padding, gap between texts and gap around the text.
    fn spacing(theme: &sagui_core::style::Theme) -> (f64, f64, f64, f64) {
        let m = theme.metrics;
        (
            f64::from(m.icon_size) * 2.5,
            f64::from(theme.container.padding),
            f64::from(m.gap_label),
            f64::from(m.gap_field),
        )
    }

    fn height(&self, theme: &sagui_core::style::Theme) -> f64 {
        let (icon, _, near, far) = Self::spacing(theme);
        let mut height = self.icon.map_or(0.0, |_| icon + far);
        for (i, size) in self.sizes.iter().enumerate() {
            if i > 0 {
                height += if i < self.text_count { near } else { far };
            }
            height += size.height;
        }
        height
    }
}

impl Widget for Column {
    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let (icon, pad, ..) = Self::spacing(cx.theme());
        let readable = f64::from(cx.theme().typography.body.size) * 26.0;
        let room = (constraints.max.width - pad * 2.0).max(0.0);
        let text = room.min(readable);
        self.sizes.clear();
        for (i, &child) in children.iter().enumerate() {
            let width = if i < self.text_count { text } else { room };
            self.sizes.push(cx.measure_child(
                child,
                BoxConstraints::loose(Size::new(width, constraints.max.height)),
            ));
        }
        let widest = self.sizes.iter().map(|s| s.width).fold(icon, f64::max);
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            widest + pad * 2.0
        };
        let height = self.height(cx.theme()) + pad * 2.0;
        constraints.constrain(Size::new(width, height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let (icon, pad, near, far) = Self::spacing(cx.theme());
        let mut y = bounds.y0 + ((bounds.height() - self.height(cx.theme())) * 0.5).max(pad);
        if self.icon.is_some() {
            y += icon + far;
        }
        for (i, (&child, &size)) in children.iter().zip(&self.sizes).enumerate() {
            if i > 0 {
                y += if i < self.text_count { near } else { far };
            }
            let x = bounds.center().x - size.width * 0.5;
            cx.arrange_child(child, Rect::from_origin_size(Point::new(x, y), size));
            y += size.height;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let Some(picture) = self.icon else { return };
        let (icon, pad, ..) = Self::spacing(cx.theme());
        let top = bounds.y0 + ((bounds.height() - self.height(cx.theme())) * 0.5).max(pad);
        let x = bounds.center().x - icon * 0.5;
        let color = cx.theme().colors.muted;
        cx.draw_icon(picture, Rect::new(x, top, x + icon, top + icon), color);
    }
}
