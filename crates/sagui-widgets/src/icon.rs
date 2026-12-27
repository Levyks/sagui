//! The [`IconView`] control, which shows a vector [`Icon`].

use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::Theme;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// Which theme colour an icon without an explicit colour uses.
#[derive(Clone, Copy)]
enum Tone {
    Text,
    Muted,
    Accent,
    Danger,
    Success,
    Warning,
}

impl Tone {
    fn pick(self, theme: &Theme) -> Color {
        match self {
            Self::Text => theme.colors.text,
            Self::Muted => theme.colors.muted,
            Self::Accent => theme.colors.accent_ink,
            Self::Danger => theme.colors.danger,
            Self::Success => theme.colors.success,
            Self::Warning => theme.colors.warning,
        }
    }
}

/// A view of an [`Icon`], made by [`icon`].
pub struct IconView {
    modifiers: sagui_core::tree::Modifiers,
    icon: Icon,
    size: ReactiveProp<Option<f64>>,
    color: ReactiveProp<Option<Color>>,
    tone: Tone,
}

/// Shows `icon` in the theme's icon size (16 DIP) and text colour. A disabled icon
/// uses the disabled text colour.
///
/// Icons are decorative: assistive technology skips them. Give one that carries
/// meaning a name with `accessible_label`, which makes it an image.
///
/// ```ignore
/// icon(icons::SAVE).size(20.0).accessible_label("Saved")
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn icon(icon: Icon) -> IconView {
    IconView {
        modifiers: Default::default(),
        icon,
        size: ReactiveProp::Static(None),
        color: ReactiveProp::Static(None),
        tone: Tone::Text,
    }
}

impl IconView {
    /// Width and height in DIP. The stroke scales with it.
    #[inline(never)]
    pub fn size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.size = size.into_reactive().map(|size| Some(size.max(0.0)));
        self
    }

    /// A fixed or reactive colour, in place of the theme's.
    #[inline(never)]
    pub fn color(mut self, color: impl IntoReactive<Color>) -> Self {
        self.color = color.into_reactive().map(Some);
        self
    }

    /// The theme's muted text colour.
    #[inline(never)]
    pub fn muted(mut self) -> Self {
        self.tone = Tone::Muted;
        self
    }

    /// The theme's accent colour, as used for text.
    #[inline(never)]
    pub fn accent(mut self) -> Self {
        self.tone = Tone::Accent;
        self
    }

    /// The theme's danger colour.
    #[inline(never)]
    pub fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }

    /// The theme's success colour.
    #[inline(never)]
    pub fn success(mut self) -> Self {
        self.tone = Tone::Success;
        self
    }

    /// The theme's warning colour.
    #[inline(never)]
    pub fn warning(mut self) -> Self {
        self.tone = Tone::Warning;
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
}

struct IconWidget {
    view: IconView,
    size: Option<f64>,
    color: Option<Color>,
    resized: bool,
    /// The size of the last layout, explicit or from the theme.
    side: f64,
}

impl View for IconView {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            IconWidget {
                view: self,
                size: None,
                color: None,
                resized: false,
                side: 0.0,
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

impl Widget for IconWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.resized {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.resized = self.view.size.update(&mut self.size);
            self.resized | self.view.color.update(&mut self.color)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.side = self
            .size
            .unwrap_or_else(|| cx.theme().metrics.icon_size.into());
        constraints.constrain(Size::new(self.side, self.side))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let disabled = state.contains(NodeFlags::DISABLED);
        let theme = cx.theme();
        let color = if disabled {
            theme.colors.disabled_text
        } else {
            self.color.unwrap_or_else(|| self.view.tone.pick(theme))
        };
        let side = self.side.min(bounds.width()).min(bounds.height());
        let square = Rect::from_center_size(bounds.center(), Size::new(side, side));
        cx.draw_icon(self.view.icon, square, color);
    }

    #[cfg(feature = "a11y")]
    fn named_role(&self) -> Option<sagui_core::accesskit::Role> {
        Some(sagui_core::accesskit::Role::Image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sagui_core::reactive::signal;
    use sagui_core::render::{RenderCommand, RenderList};

    const DASH: Icon = Icon::from_data(&[0, 40, 120, 1, 200, 120]);

    /// The colour and stroke width of the one path painted.
    fn painted(tree: &mut UiTree) -> (Color, f64) {
        let mut list = RenderList::new();
        tree.paint(&mut list);
        let strokes: Vec<_> = list
            .commands()
            .iter()
            .filter_map(|c| match c {
                RenderCommand::StrokePath {
                    brush: sagui_core::color::Brush::Solid(color),
                    style,
                    ..
                } => Some((*color, style.width)),
                _ => None,
            })
            .collect();
        assert_eq!(strokes.len(), 1);
        strokes[0]
    }

    fn mount(view: impl View) -> (UiTree, NodeId) {
        let mut tree = UiTree::new();
        let root = crate::hstack((view,)).build(&mut tree);
        tree.set_root(root);
        tree.layout(Size::new(200.0, 100.0));
        let child = tree.children_of(root)[0];
        (tree, child)
    }

    #[test]
    fn takes_16_dip_and_the_text_colour() {
        let (mut tree, id) = mount(icon(DASH));
        let bounds = tree.bounds(id).unwrap();
        assert_eq!((bounds.width(), bounds.height()), (16.0, 16.0));
        assert_eq!(painted(&mut tree), (Theme::sagui().colors.text, 1.5));
    }

    #[test]
    fn follows_the_theme_it_is_in() {
        let (mut tree, _) = mount(sagui_core::tree::props::theme_scope(
            Theme::sagui().dark(),
            icon(DASH).muted(),
        ));
        assert_eq!(painted(&mut tree).0, Theme::sagui().dark().colors.muted);
    }

    #[test]
    fn size_and_colour_are_reactive() {
        let size = signal(16.0);
        let color = signal(Color::WHITE);
        let (mut tree, id) = mount(icon(DASH).size(size).color(color));
        assert_eq!(painted(&mut tree), (Color::WHITE, 1.5));
        size.set(32.0);
        color.set(Color::BLACK);
        tree.layout(Size::new(200.0, 100.0));
        assert_eq!(tree.bounds(id).unwrap().width(), 32.0);
        assert_eq!(painted(&mut tree), (Color::BLACK, 3.0));
    }

    #[test]
    fn a_disabled_icon_drops_its_own_colour() {
        let (mut tree, _) = mount(crate::vstack((icon(DASH).color(Color::WHITE),)).enabled(false));
        assert_eq!(painted(&mut tree).0, Theme::sagui().colors.disabled_text);
    }

    #[cfg(feature = "a11y")]
    #[test]
    fn is_an_image_only_when_named() {
        use sagui_core::accesskit::Role;
        let (tree, _) = mount(icon(DASH));
        assert!(
            tree.semantics()
                .iter()
                .all(|n| n.node.role() != Role::Image)
        );
        let (tree, _) = mount(crate::border(
            icon(DASH).test_id("s").accessible_label("Saved"),
        ));
        let images: Vec<_> = tree
            .semantics()
            .into_iter()
            .filter(|n| n.node.role() == Role::Image)
            .map(|n| n.node.label().map(str::to_owned))
            .collect();
        assert_eq!(images, [Some("Saved".to_owned())]);
    }
}
