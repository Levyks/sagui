//! What a data widget shows when it has no rows, or is still getting more: the
//! loading, failed and empty states of `list`, the virtual views and `select`.

use crate::{engine::Status, virtual_rows::VirtualRows};
use sagui_core::held::RcFn;
use sagui_core::{
    geometry::{BoxConstraints, Point, Rect, Size},
    id::NodeId,
    localization::{Localization, Message},
    render::PaintCx,
    tree::{AnyView, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget},
};
use std::cell::Cell;

pub(crate) type Retry = std::rc::Rc<dyn Fn()>;

type FailedView = fn(String, Retry, f64) -> AnyView;

thread_local! {
    /// The localized failure view with its retry button. Only a remote source
    /// fails, so creating one installs it, and an application without any links
    /// neither the view nor what is in it.
    static DEFAULT_FAILED: Cell<Option<FailedView>> = const { Cell::new(None) };
}

pub(crate) fn install_default_failed() {
    DEFAULT_FAILED.set(Some(default_failed));
}

/// The default view of a failure, for the widgets that have none of their own.
pub(crate) fn mount_default_failed(
    cx: &mut TreeLayoutCx<'_>,
    message: String,
    retry: Retry,
) -> NodeId {
    let view = DEFAULT_FAILED.get().expect("only a remote source fails");
    let gap = f64::from(cx.theme().metrics.gap_label);
    cx.mount_child(|| view(message, retry, gap))
}

/// The application's own looks. `None` uses the localized default.
#[derive(Default)]
pub(crate) struct StatusViews {
    pub empty: Option<RcFn<dyn Fn() -> AnyView>>,
    pub loading: Option<RcFn<dyn Fn() -> AnyView>>,
    pub failed: Option<RcFn<dyn Fn(String, Retry) -> AnyView>>,
}

#[derive(Clone, PartialEq)]
enum Shown {
    Empty,
    /// Too little text to search for.
    Idle,
    Loading,
    Failed(String),
}

const TEXTS: [Message; 4] = [
    Message::NoItems,
    Message::TypeToSearch,
    Message::Loading,
    Message::LoadFailed,
];

pub(crate) struct StatusArea {
    pub views: StatusViews,
    /// Show the localized defaults for states without a view. Without it only
    /// loading and failure are shown.
    pub show_empty: bool,
    current: Option<(Shown, Option<NodeId>)>,
    texts: [String; 4],
    /// Measured size of the painted text.
    text: Size,
    /// Measured size of the view.
    view: Size,
    /// Rows are shown, so the state goes after them.
    footer: bool,
    /// Position of the view among the widget's children.
    pub child: usize,
}

impl StatusArea {
    pub fn new(views: StatusViews, tree: &UiTree) -> Self {
        Self {
            views,
            show_empty: true,
            current: None,
            texts: TEXTS.map(|m| match tree.language_tag() {
                Some(_) => tree.localization().message(m).to_owned(),
                None => String::new(),
            }),
            text: Size::ZERO,
            view: Size::ZERO,
            footer: false,
            child: usize::MAX,
        }
    }

    pub fn localize(&mut self, localization: &Localization) {
        for (text, message) in self.texts.iter_mut().zip(TEXTS) {
            *text = localization.message(message).to_owned();
        }
        // A failed view holds a localized text.
        self.current = None;
    }

    fn wanted(&self, status: Status, len: usize) -> Option<Shown> {
        if len > 0 {
            return match status {
                Status::LoadingMore => Some(Shown::Loading),
                Status::Failed(message) => Some(Shown::Failed(message)),
                _ => None,
            };
        }
        match status {
            Status::Loading | Status::LoadingMore => Some(Shown::Loading),
            Status::Failed(message) => Some(Shown::Failed(message)),
            Status::Idle if self.show_empty => Some(Shown::Idle),
            Status::Ready if self.show_empty || self.views.empty.is_some() => Some(Shown::Empty),
            _ => None,
        }
    }

    /// Mounts and measures the view of the state. Call before the rows are laid
    /// out: with rows to follow, it takes its room after them.
    pub fn prepare(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        rows: &mut VirtualRows,
        viewport: Rect,
        status: Status,
        len: usize,
        retry: impl FnOnce() -> Retry,
    ) {
        let wanted = self.wanted(status, len);
        if self.current.as_ref().map(|(shown, _)| shown) != wanted.as_ref() {
            self.current = wanted.map(|shown| {
                let view = self.mount(cx, &shown, retry);
                (shown, view)
            });
        }
        self.footer = len > 0;
        rows.footer = 0.;
        self.view = Size::ZERO;
        match self.current {
            Some((_, Some(id))) => {
                let width = if self.footer { viewport.width() } else { 0. };
                self.view = cx.measure_child(
                    id,
                    BoxConstraints::new(
                        Size::new(width, 0.),
                        // Its natural height, so that a dropdown can grow to it.
                        Size::new(viewport.width(), f64::INFINITY),
                    ),
                );
                if self.footer && !rows.horizontal {
                    rows.footer = self.view.height;
                }
            }
            Some(_) if self.footer && !rows.horizontal => {
                rows.footer = f64::from(cx.theme().row.height);
            }
            _ => {}
        }
    }

    fn mount(
        &self,
        cx: &mut TreeLayoutCx<'_>,
        shown: &Shown,
        retry: impl FnOnce() -> Retry,
    ) -> Option<NodeId> {
        match shown {
            Shown::Empty => self
                .views
                .empty
                .as_ref()
                .map(|make| cx.mount_child(&**make)),
            Shown::Loading => self
                .views
                .loading
                .as_ref()
                .map(|make| cx.mount_child(&**make)),
            Shown::Idle => None,
            Shown::Failed(message) => {
                let message = if message.is_empty() {
                    self.texts[3].clone()
                } else {
                    message.clone()
                };
                let retry = retry();
                Some(match &self.views.failed {
                    Some(make) => cx.mount_child(|| make(message, retry)),
                    None => mount_default_failed(cx, message, retry),
                })
            }
        }
    }

    /// Places the view, adds it to the widget's children and measures the text.
    pub fn place(&mut self, cx: &mut TreeLayoutCx<'_>, rows: &VirtualRows, ids: &mut Vec<NodeId>) {
        self.child = usize::MAX;
        if let Some((_, Some(id))) = self.current {
            let rect = if self.footer {
                rows.footer_rect()
            } else {
                Rect::from_origin_size(
                    Point::new(
                        rows.viewport.center().x - self.view.width * 0.5,
                        rows.viewport.center().y - self.view.height * 0.5,
                    ),
                    self.view,
                )
            };
            cx.arrange_child(id, rect);
            self.child = ids.len();
            ids.push(id);
        }
        let size = f64::from(cx.theme().typography.body.size);
        self.text = self
            .painted()
            .map_or(Size::ZERO, |text| cx.measure_text(text, size));
    }

    /// Room the state needs without rows.
    pub fn height(&self) -> f64 {
        self.view.height
    }

    /// The text painted for a state without a view of its own.
    fn painted(&self) -> Option<&str> {
        match &self.current {
            Some((Shown::Empty, None)) => Some(&self.texts[0]),
            Some((Shown::Idle, None)) => Some(&self.texts[1]),
            Some((Shown::Loading, None)) => Some(&self.texts[2]),
            _ => None,
        }
    }

    pub fn paint(&self, cx: &mut PaintCx<'_>, rows: &VirtualRows) {
        let Some(text) = self.painted() else {
            return;
        };
        let theme = *cx.theme();
        let rect = if self.footer {
            rows.footer_rect()
        } else {
            rows.viewport
        };
        cx.with_clip(rows.viewport, |cx| {
            cx.draw_text(
                text.to_owned(),
                Point::new(
                    rect.center().x - self.text.width * 0.5,
                    rect.center().y - self.text.height * 0.5,
                ),
                f64::from(theme.typography.body.size),
                theme.colors.muted,
            );
        });
    }

    /// The painted text, for assistive technology and tests.
    #[cfg(feature = "a11y")]
    pub fn semantics(&self, rows: &VirtualRows) -> Option<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Node, Role};
        let mut node = Node::new(Role::Status);
        node.set_label(self.painted()?.to_owned());
        node.set_disabled();
        Some(sagui_core::tree::SemanticChild::new(
            "status",
            rows.viewport,
            node,
        ))
    }
}

pub(crate) fn default_failed(message: String, retry: Retry, gap: f64) -> AnyView {
    // Without words of its own, such as after a panic.
    let text = if message.is_empty() {
        crate::label::localized_label(Message::LoadFailed)
    } else {
        crate::label(message.clone())
    };
    crate::vstack((
        Failure {
            text: text.boxed(),
            message,
        },
        crate::localized_button(Message::Retry).on_click(move || retry()),
    ))
    .gap(gap)
    .align(sagui_core::style::Alignment::Center)
    .boxed()
}

/// The words of a failure, read out when they appear: nothing else on screen
/// says that a request is over.
struct Failure {
    text: AnyView,
    /// Empty for the words of the locale.
    message: String,
}

impl View for Failure {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let text = self.text.build(tree);
        let said = Said {
            message: self.message,
            fallback: String::new(),
            size: Size::ZERO,
        };
        tree.insert_widget(said, smallvec::smallvec![text])
    }
}

#[cfg_attr(not(feature = "a11y"), allow(dead_code))]
struct Said {
    message: String,
    fallback: String,
    size: Size,
}

impl Widget for Said {
    fn debug_name(&self) -> &'static str {
        "load_failure"
    }

    fn semantic_leaf(&self) -> bool {
        true
    }

    fn localization_changed(&mut self, localization: &Localization) {
        localization
            .message(Message::LoadFailed)
            .clone_into(&mut self.fallback);
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.size = cx.measure_child(children[0], constraints);
        self.size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        cx.arrange_child(children[0], bounds);
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Live, Node, Role};
        let mut node = Node::new(Role::Status);
        node.set_live(Live::Polite);
        node.set_label(if self.message.is_empty() {
            self.fallback.clone()
        } else {
            self.message.clone()
        });
        Some(node)
    }
}
