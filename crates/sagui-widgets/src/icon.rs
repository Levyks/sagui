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
            Self::Text => theme.text,
            Self::Muted => theme.muted_text,
            Self::Accent => theme.accent_ink,
            Self::Danger => theme.danger,
            Self::Success => theme.success,
            Self::Warning => theme.warning,
        }
    }
}

/// A view of an [`Icon`], made by [`icon`].
pub struct IconView {
    modifiers: sagui_core::tree::Modifiers,
    icon: Icon,
    size: ReactiveProp<f64>,
    color: ReactiveProp<Option<Color>>,
    tone: Tone,
}

/// Shows `icon`, 16 DIP large, in the theme's text colour. A disabled icon
/// uses the muted text colour.
///
/// Icons are decorative: assistive technology skips them. Give one that carries
/// meaning a name with `accessible_label`, which makes it an image. Put that
/// call directly on this view, before `padding` or other wrapping modifiers,
/// or it is reported as a named group instead.
///
/// ```ignore
/// icon(icons::SAVE).size(20.0).accessible_label("Saved")
/// ```
pub fn icon(icon: Icon) -> IconView {
    IconView {
        modifiers: Default::default(),
        icon,
        size: ReactiveProp::Static(16.0),
        color: ReactiveProp::Static(None),
        tone: Tone::Text,
    }
}

impl IconView {
    /// Width and height in DIP. The stroke scales with it.
    pub fn size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.size = size.into_reactive().map(|size| size.max(0.0));
        self
    }

    /// A fixed or reactive colour, in place of the theme's.
    pub fn color(mut self, color: impl IntoReactive<Color>) -> Self {
        self.color = color.into_reactive().map(Some);
        self
    }

    /// The theme's muted text colour.
    pub fn muted(mut self) -> Self {
        self.tone = Tone::Muted;
        self
    }

    /// The theme's accent colour, as used for text.
    pub fn accent(mut self) -> Self {
        self.tone = Tone::Accent;
        self
    }

    /// The theme's danger colour.
    pub fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }

    /// The theme's success colour.
    pub fn success(mut self) -> Self {
        self.tone = Tone::Success;
        self
    }

    /// The theme's warning colour.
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
    size: f64,
    color: Option<Color>,
    resized: bool,
    #[cfg(feature = "a11y")]
    named: std::rc::Rc<std::cell::Cell<bool>>,
}

impl View for IconView {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        #[cfg(feature = "a11y")]
        let named = std::rc::Rc::<std::cell::Cell<bool>>::default();
        let id = tree.insert_widget(
            IconWidget {
                view: self,
                size: 16.0,
                color: None,
                resized: false,
                #[cfg(feature = "a11y")]
                named: named.clone(),
            },
            SmallVec::new(),
        );
        let id = modifiers.apply(tree, id);
        #[cfg(feature = "a11y")]
        tree.modify_node_props(id, |props| named.set(props.accessible_label.is_some()));
        id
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
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        constraints.constrain(Size::new(self.size, self.size))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let disabled = state.contains(NodeFlags::DISABLED);
        let tone = if disabled {
            Tone::Muted
        } else {
            self.view.tone
        };
        let color = self.color.filter(|_| !disabled);
        let color = color.unwrap_or_else(|| tone.pick(cx.theme()));
        let side = self.size.min(bounds.width()).min(bounds.height());
        let square = Rect::from_center_size(bounds.center(), Size::new(side, side));
        cx.draw_icon(self.view.icon, square, color);
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        // The tree adds the label and the disabled state.
        self.named
            .get()
            .then(|| sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Image))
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
        assert_eq!(painted(&mut tree), (Theme::LIGHT.text, 1.5));
    }

    #[test]
    fn follows_the_theme_it_is_in() {
        let (mut tree, _) = mount(sagui_core::tree::props::theme_scope(
            Theme::DARK,
            icon(DASH).muted(),
        ));
        assert_eq!(painted(&mut tree).0, Theme::DARK.muted_text);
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
    fn disabled_is_muted_even_with_its_own_colour() {
        let (mut tree, _) = mount(crate::vstack((icon(DASH).color(Color::WHITE),)).enabled(false));
        assert_eq!(painted(&mut tree).0, Theme::LIGHT.muted_text);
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
        let (tree, _) = mount(icon(DASH).accessible_label("Saved"));
        let images: Vec<_> = tree
            .semantics()
            .into_iter()
            .filter(|n| n.node.role() == Role::Image)
            .map(|n| n.node.label().map(str::to_owned))
            .collect();
        assert_eq!(images, [Some("Saved".to_owned())]);
    }
}
