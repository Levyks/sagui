use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// Anything that can supply text to a `Label` â€” either static text or a reactive closure.
pub trait IntoTextSource {
    fn into_text_source(self) -> TextSource;
}

pub enum TextSource {
    Static(String),
    Dynamic(Box<dyn Fn() -> String + 'static>),
}

impl IntoTextSource for &str {
    fn into_text_source(self) -> TextSource {
        TextSource::Static(self.to_owned())
    }
}

impl IntoTextSource for String {
    fn into_text_source(self) -> TextSource {
        TextSource::Static(self)
    }
}

impl<F: Fn() -> String + 'static> IntoTextSource for F {
    fn into_text_source(self) -> TextSource {
        TextSource::Dynamic(Box::new(self))
    }
}

pub struct Label {
    source: TextSource,
    font_size: f64,
    font: FontSpec,
    color: Option<Color>,
    muted: bool,
    out_id: Option<*mut NodeId>,
}

/// Creates a `Label` from static text or a reactive closure (`move || format!(...)`).
pub fn label(text: impl IntoTextSource) -> Label {
    Label {
        source: text.into_text_source(),
        font_size: 16.0,
        font: FontSpec::default(),
        color: None,
        muted: false,
        out_id: None,
    }
}

impl Label {
    pub fn font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }

    pub fn bold(mut self) -> Self {
        self.font.weight = FontWeight::Bold;
        self
    }

    pub fn monospace(mut self) -> Self {
        self.font.family = FontFamily::Monospace;
        self
    }

    pub fn font_family(mut self, family: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.font.family = FontFamily::named(family);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Captures the created `NodeId` when built (handy for tests or imperative focus).
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct LabelWidget {
    source: TextSource,
    cached_text: String,
    font_size: f64,
    font: FontSpec,
    color: Option<Color>,
    muted: bool,
}

impl View for Label {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial = match &self.source {
            TextSource::Static(s) => s.clone(),
            TextSource::Dynamic(_) => String::new(),
        };
        let id = tree.insert_widget(
            LabelWidget {
                source: self.source,
                cached_text: initial,
                font_size: self.font_size,
                font: self.font,
                color: self.color,
                muted: self.muted,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            // SAFETY: `capture_id` borrows `&mut NodeId` only for the synchronous `build` call.
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for LabelWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        match &self.source {
            TextSource::Static(_) => (false, FxHashSet::default()),
            TextSource::Dynamic(f) => {
                let (next, deps) = reactive::track_reads(|| f());
                let changed = next != self.cached_text;
                if changed {
                    self.cached_text = next;
                }
                (changed, deps)
            }
        }
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        cx.measure_text(&self.cached_text, self.font_size)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = self.color.unwrap_or_else(|| {
            if self.muted {
                cx.theme().muted_text
            } else {
                cx.theme().text
            }
        });
        cx.draw_text_styled(
            self.cached_text.clone(),
            Point::new(bounds.x0, bounds.y0),
            self.font_size,
            self.font.clone(),
            color,
        );
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Label);
        node.set_value(self.cached_text.clone());
        Some(node)
    }
}
