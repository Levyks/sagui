//! Built-in crisp vector [`Glyph`] and [`PromptIcon`] controls (equivalent to MewUI's
//! `GlyphElement` and `PromptIcon`).

use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphKind {
    ChevronDown,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    Close,
    Check,
    Plus,
    Minus,
    Search,
    Menu,
    Settings,
    Folder,
    File,
}

pub struct Glyph {
    modifiers: sagui_core::tree::Modifiers,
    kind: GlyphKind,
    /// `None` is the theme's icon size.
    size: Option<f64>,
    color: Option<Color>,
}

pub fn glyph(kind: GlyphKind) -> Glyph {
    Glyph {
        modifiers: Default::default(),
        kind,
        size: None,
        color: None,
    }
}

impl Glyph {
    pub fn size(mut self, size: impl Into<f64>) -> Self {
        let size = size.into();
        self.size = Some(size.max(8.0));
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

struct GlyphWidget {
    kind: GlyphKind,
    size: Option<f64>,
    color: Option<Color>,
}

impl Glyph {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for Glyph {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                GlyphWidget {
                    kind: self.kind,
                    size: self.size,
                    color: self.color,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for GlyphWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let side = self
            .size
            .unwrap_or_else(|| cx.theme().metrics.icon_size.into());
        constraints.constrain(Size::new(side, side))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = self.color.unwrap_or_else(|| cx.theme().colors.text);
        let c = bounds.center();
        let s = (bounds.width().min(bounds.height()) * 0.35).max(3.0);
        let stroke = (bounds.width().min(bounds.height()) * 0.11).clamp(1.25, 2.5);
        match self.kind {
            GlyphKind::ChevronDown => {
                crate::icons::draw_chevron_down(cx, c, color);
            }
            GlyphKind::ChevronUp => {
                cx.draw_line(
                    Point::new(c.x - s, c.y + s * 0.4),
                    Point::new(c.x, c.y - s * 0.5),
                    color,
                    stroke,
                );
                cx.draw_line(
                    Point::new(c.x, c.y - s * 0.5),
                    Point::new(c.x + s, c.y + s * 0.4),
                    color,
                    stroke,
                );
            }
            GlyphKind::ChevronLeft => {
                cx.draw_line(
                    Point::new(c.x + s * 0.4, c.y - s),
                    Point::new(c.x - s * 0.5, c.y),
                    color,
                    stroke,
                );
                cx.draw_line(
                    Point::new(c.x - s * 0.5, c.y),
                    Point::new(c.x + s * 0.4, c.y + s),
                    color,
                    stroke,
                );
            }
            GlyphKind::ChevronRight => {
                cx.draw_line(
                    Point::new(c.x - s * 0.4, c.y - s),
                    Point::new(c.x + s * 0.5, c.y),
                    color,
                    stroke,
                );
                cx.draw_line(
                    Point::new(c.x + s * 0.5, c.y),
                    Point::new(c.x - s * 0.4, c.y + s),
                    color,
                    stroke,
                );
            }
            GlyphKind::Close => {
                crate::icons::draw_close_x(cx, c, s, color);
            }
            GlyphKind::Check => {
                cx.draw_line(
                    Point::new(c.x - s, c.y),
                    Point::new(c.x - s * 0.2, c.y + s * 0.8),
                    color,
                    stroke,
                );
                cx.draw_line(
                    Point::new(c.x - s * 0.2, c.y + s * 0.8),
                    Point::new(c.x + s, c.y - s * 0.7),
                    color,
                    stroke,
                );
            }
            GlyphKind::Plus => {
                cx.draw_line(
                    Point::new(c.x - s, c.y),
                    Point::new(c.x + s, c.y),
                    color,
                    stroke,
                );
                cx.draw_line(
                    Point::new(c.x, c.y - s),
                    Point::new(c.x, c.y + s),
                    color,
                    stroke,
                );
            }
            GlyphKind::Minus => {
                cx.draw_line(
                    Point::new(c.x - s, c.y),
                    Point::new(c.x + s, c.y),
                    color,
                    stroke,
                );
            }
            GlyphKind::Search => {
                let rc = Point::new(c.x - s * 0.25, c.y - s * 0.25);
                cx.stroke_circle(rc, s * 0.65, color, stroke);
                cx.draw_line(
                    Point::new(rc.x + s * 0.45, rc.y + s * 0.45),
                    Point::new(c.x + s, c.y + s),
                    color,
                    stroke,
                );
            }
            GlyphKind::Menu => {
                crate::icons::draw_hamburger(cx, c.x - s, c.y, s * 2.0, color);
            }
            GlyphKind::Settings => {
                cx.stroke_circle(c, s * 0.45, color, stroke);
                cx.stroke_circle(c, s * 0.9, color, stroke);
            }
            GlyphKind::Folder => {
                let r = Rect::from_center_size(c, Size::new(s * 2.1, s * 1.5));
                cx.stroke_rect(r, color, stroke);
                cx.draw_line(
                    Point::new(r.x0, r.y0 + s * 0.4),
                    Point::new(r.x1, r.y0 + s * 0.4),
                    color,
                    stroke,
                );
            }
            GlyphKind::File => {
                let r = Rect::from_center_size(c, Size::new(s * 1.5, s * 2.0));
                cx.stroke_rect(r, color, stroke);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptIconKind {
    Info,
    Success,
    Warning,
    Error,
    Question,
}

pub struct PromptIcon {
    modifiers: sagui_core::tree::Modifiers,
    kind: PromptIconKind,
    /// `None` is one and three quarters of the theme's icon size.
    size: Option<f64>,
}

pub fn prompt_icon(kind: PromptIconKind) -> PromptIcon {
    PromptIcon {
        modifiers: Default::default(),
        kind,
        size: None,
    }
}

impl PromptIcon {
    pub fn size(mut self, size: impl Into<f64>) -> Self {
        let size = size.into();
        self.size = Some(size.max(16.0));
        self
    }
}

struct PromptIconWidget {
    kind: PromptIconKind,
    size: Option<f64>,
}

impl PromptIcon {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for PromptIcon {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                PromptIconWidget {
                    kind: self.kind,
                    size: self.size,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for PromptIconWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let side = self
            .size
            .unwrap_or_else(|| f64::from(cx.theme().metrics.icon_size) * 1.75);
        constraints.constrain(Size::new(side, side))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let c = bounds.center();
        let r = bounds.width().min(bounds.height()) * 0.46;
        let colors = cx.theme().colors;
        let (bg, symbol) = match self.kind {
            PromptIconKind::Info => (colors.accent, "i"),
            PromptIconKind::Success => (colors.success, "ok"),
            PromptIconKind::Warning => (colors.warning, "!"),
            PromptIconKind::Error => (colors.danger, "x"),
            PromptIconKind::Question => (colors.accent, "?"),
        };
        let ink = sagui_core::style::Theme::foreground_on(bg);
        let size = r / 0.46;
        cx.fill_circle(c, r, bg);
        let s = r * 0.45;
        let stroke = (size * 0.09).clamp(1.5, 3.0);
        match symbol {
            "ok" => {
                cx.draw_line(
                    Point::new(c.x - s, c.y),
                    Point::new(c.x - s * 0.15, c.y + s * 0.8),
                    ink,
                    stroke,
                );
                cx.draw_line(
                    Point::new(c.x - s * 0.15, c.y + s * 0.8),
                    Point::new(c.x + s, c.y - s * 0.7),
                    ink,
                    stroke,
                );
            }
            "x" => {
                crate::icons::draw_close_x(cx, c, s, ink);
            }
            "!" => {
                cx.draw_line(
                    Point::new(c.x, c.y - s),
                    Point::new(c.x, c.y + s * 0.2),
                    ink,
                    stroke,
                );
                cx.fill_circle(Point::new(c.x, c.y + s * 0.75), stroke * 0.7, ink);
            }
            "i" => {
                cx.fill_circle(Point::new(c.x, c.y - s * 0.75), stroke * 0.7, ink);
                cx.draw_line(
                    Point::new(c.x, c.y - s * 0.2),
                    Point::new(c.x, c.y + s),
                    ink,
                    stroke,
                );
            }
            _ => {
                let font = size * 0.55;
                cx.draw_text(
                    "?",
                    Point::new(c.x - font * 0.26, c.y - font * 0.55),
                    font,
                    ink,
                );
            }
        }
    }
}
