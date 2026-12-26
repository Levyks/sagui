use crate::chrome;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRectRadii, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::{FillRule, PaintCx, PathGeometry};
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct Border<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    padding: Option<ReactiveProp<Insets>>,
    background: Option<Color>,
    border_color: Option<Color>,
    border_width: f64,
    corner_radius: Option<f64>,
    themed_surface: bool,
    uneven: Option<Uneven>,
}

/// Wraps a single child view with optional background, border stroke, corner radius, and padding.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn border<C: View>(child: C) -> Border<C> {
    Border {
        modifiers: Default::default(),
        child,
        padding: None,
        background: None,
        border_color: None,
        border_width: 1.0,
        corner_radius: None,
        themed_surface: false,
        uneven: None,
    }
}

/// A card: the theme's surface colour, a hairline, and the container radius and
/// padding of `theme.container`. It casts no shadow.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn card<C: View>(child: C) -> Border<C> {
    Border {
        modifiers: Default::default(),
        child,
        padding: None,
        background: None,
        border_color: None,
        border_width: 1.0,
        corner_radius: None,
        themed_surface: true,
        uneven: None,
    }
}

impl<C> Border<C> {
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = Some(color);
        self
    }

    /// The width of the line on every edge.
    pub fn border_width(mut self, width: f64) -> Self {
        self.border_width = width.max(0.0);
        self.uneven(|uneven| uneven.widths = None)
    }

    /// The same radius at every corner. The content is not clipped to it.
    pub fn corner_radius(mut self, radius: f64) -> Self {
        self.corner_radius = Some(radius);
        self.uneven(|uneven| uneven.radii = None)
    }

    /// A line of its own width on each edge, given as
    /// `(left, top, right, bottom)`; an edge of width 0 has no line. As with
    /// [`border_width`](Self::border_width), a [`border`] shows a line only
    /// with a [`border_color`](Self::border_color).
    ///
    /// ```
    /// use sagui_core::color::Color;
    /// use sagui_widgets::{border, label};
    /// // A line under a heading.
    /// let heading = border(label("Title"))
    ///     .border_color(Color::from_hex(0x808080))
    ///     .border_widths((0.0, 0.0, 0.0, 1.0));
    /// ```
    pub fn border_widths(mut self, widths: impl Into<Insets>) -> Self {
        let w = widths.into();
        let w = Insets::new(w.x0.max(0.0), w.y0.max(0.0), w.x1.max(0.0), w.y1.max(0.0));
        if w.x0 == w.y0 && w.x0 == w.x1 && w.x0 == w.y1 {
            return self.border_width(w.x0);
        }
        let uneven = self.uneven.get_or_insert_with(Uneven::new);
        uneven.widths = Some(w);
        self
    }

    /// A radius of its own at each corner, given as
    /// `(top left, top right, bottom right, bottom left)`. The content is not
    /// clipped to the corners.
    ///
    /// ```
    /// use sagui_widgets::{card, label};
    /// // Round at the top, square where it meets what is below.
    /// let top = card(label("Header")).corner_radii((9.0, 9.0, 0.0, 0.0));
    /// ```
    pub fn corner_radii(mut self, radii: impl Into<RoundedRectRadii>) -> Self {
        let r = radii.into();
        if let Some(radius) = r.as_single_radius() {
            return self.corner_radius(radius);
        }
        let uneven = self.uneven.get_or_insert_with(Uneven::new);
        uneven.radii = Some(r);
        self
    }

    fn uneven(mut self, change: impl FnOnce(&mut Uneven)) -> Self {
        if let Some(uneven) = &mut self.uneven {
            change(uneven);
            if uneven.widths.is_none() && uneven.radii.is_none() {
                self.uneven = None;
            }
        }
        self
    }
}

/// Edges or corners that differ. Only the methods that ask for them link the
/// painting of them, through `paint`.
#[derive(Clone, Copy)]
struct Uneven {
    widths: Option<Insets>,
    radii: Option<RoundedRectRadii>,
    paint: fn(&mut PaintCx<'_>, Rect, Look),
}

impl Uneven {
    fn new() -> Self {
        Self {
            widths: None,
            radii: None,
            paint: paint_uneven,
        }
    }
}

struct Look {
    background: Option<Color>,
    line: Option<Color>,
    widths: Insets,
    radii: RoundedRectRadii,
}

fn paint_uneven(cx: &mut PaintCx<'_>, bounds: Rect, look: Look) {
    let (w, h) = (bounds.width().max(0.0), bounds.height().max(0.0));
    let r = look.radii;
    let r = [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(|r| r.max(0.0));
    let [tl, tr, br, bl] = r;
    // Radii that do not fit along an edge shrink together, as on the web.
    let fit = [(w, tl + tr), (w, bl + br), (h, tl + bl), (h, tr + br)]
        .into_iter()
        .filter(|&(_, sum)| sum > 0.0)
        .fold(1.0_f64, |fit, (side, sum)| fit.min(side / sum));
    let r = r.map(|r| r * fit);
    let outer = r.map(|r| (r, r));
    let square = r == [0.0; 4];
    if let Some(background) = look.background {
        if square {
            cx.fill_rect(bounds, background);
        } else {
            let mut path = PathGeometry::new();
            path = contour(path, bounds, outer);
            cx.fill_path(path, background);
        }
    }
    let Some(line) = look.line else { return };
    let e = look.widths;
    let (left, right) = (e.x0.min(w), e.x1.min(w - e.x0.min(w)));
    let (top, bottom) = (e.y0.min(h), e.y1.min(h - e.y0.min(h)));
    if left + right + top + bottom <= 0.0 {
        return;
    }
    let inner = Rect::new(
        bounds.x0 + left,
        bounds.y0 + top,
        bounds.x1 - right,
        bounds.y1 - bottom,
    );
    if square {
        // Rectangles land on whole pixels where paths would blur.
        let edges = [
            Rect::new(bounds.x0, bounds.y0, bounds.x1, inner.y0),
            Rect::new(bounds.x0, inner.y1, bounds.x1, bounds.y1),
            Rect::new(bounds.x0, inner.y0, inner.x0, inner.y1),
            Rect::new(inner.x1, inner.y0, bounds.x1, inner.y1),
        ];
        for edge in edges {
            if edge.width() > 0.0 && edge.height() > 0.0 {
                cx.fill_rect(edge, line);
            }
        }
        return;
    }
    // The ring between the outline and the inside of the lines.
    let [tl, tr, br, bl] = r;
    let less = |r: f64, x: f64, y: f64| ((r - x).max(0.0), (r - y).max(0.0));
    let inside = [
        less(tl, left, top),
        less(tr, right, top),
        less(br, right, bottom),
        less(bl, left, bottom),
    ];
    let ring = PathGeometry::new().fill_rule(FillRule::EvenOdd);
    let ring = contour(contour(ring, bounds, outer), inner, inside);
    cx.fill_path(ring, line);
}

/// Adds the outline of `rect` to `path`, with corners of the horizontal and
/// vertical radius given for the top left, top right, bottom right and bottom
/// left.
fn contour(path: PathGeometry, rect: Rect, corners: [(f64, f64); 4]) -> PathGeometry {
    /// How far the control points of a quarter ellipse reach along its radius.
    const K: f64 = 0.552_284_749_8;
    let Rect { x0, y0, x1, y1 } = rect;
    let [tl, tr, br, bl] = corners;
    let at = Point::new;
    let rest = 1.0 - K;
    path.move_to(at(x0 + tl.0, y0))
        .line_to(at(x1 - tr.0, y0))
        .cubic_to(
            at(x1 - tr.0 * rest, y0),
            at(x1, y0 + tr.1 * rest),
            at(x1, y0 + tr.1),
        )
        .line_to(at(x1, y1 - br.1))
        .cubic_to(
            at(x1, y1 - br.1 * rest),
            at(x1 - br.0 * rest, y1),
            at(x1 - br.0, y1),
        )
        .line_to(at(x0 + bl.0, y1))
        .cubic_to(
            at(x0 + bl.0 * rest, y1),
            at(x0, y1 - bl.1 * rest),
            at(x0, y1 - bl.1),
        )
        .line_to(at(x0, y0 + tl.1))
        .cubic_to(
            at(x0, y0 + tl.1 * rest),
            at(x0 + tl.0 * rest, y0),
            at(x0 + tl.0, y0),
        )
        .close()
}

struct BorderWidget {
    padding_prop: Option<ReactiveProp<Insets>>,
    padding: Insets,
    background: Option<Color>,
    border_color: Option<Color>,
    border_width: f64,
    corner_radius: Option<f64>,
    themed_surface: bool,
    uneven: Option<Uneven>,
}

impl BorderWidget {
    /// The room the line takes on each edge.
    fn edges(&self) -> Insets {
        if !(self.themed_surface || self.border_color.is_some()) {
            return Insets::ZERO;
        }
        self.uneven
            .and_then(|uneven| uneven.widths)
            .unwrap_or(Insets::uniform(self.border_width))
    }

    fn has_line(&self) -> bool {
        match self.uneven.and_then(|uneven| uneven.widths) {
            Some(w) => w.x0 + w.y0 + w.x1 + w.y1 > 0.0,
            None => self.border_width > 0.0,
        }
    }
}

impl<C: View> Border<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for Border<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let child_id = self.child.build(tree);
        place(
            tree,
            BorderWidget {
                padding_prop: self.padding,
                padding: Insets::ZERO,
                background: self.background,
                border_color: self.border_color,
                border_width: self.border_width,
                corner_radius: self.corner_radius,
                themed_surface: self.themed_surface,
                uneven: self.uneven,
            },
            child_id,
            modifiers,
        )
    }
}

/// Once, not for every type of child.
#[inline(never)]
fn place(
    tree: &mut UiTree,
    widget: BorderWidget,
    child: NodeId,
    modifiers: sagui_core::tree::Modifiers,
) -> NodeId {
    let id = tree.insert_widget(widget, smallvec![child]);
    modifiers.apply(tree, id)
}

impl Widget for BorderWidget {
    fn hit_test_visible(&self) -> bool {
        // Mirrors `paint`: a card's unset colors come from the theme.
        let paints = |color: Option<Color>| color.map_or(self.themed_surface, |c| c.a > 0);
        paints(self.background) || (self.has_line() && paints(self.border_color))
    }
    fn update_reactive(&mut self) -> (bool, rustc_hash::FxHashSet<sagui_core::id::SignalId>) {
        reactive::track_reads(|| {
            let padding = &mut self.padding;
            self.padding_prop
                .as_ref()
                .is_some_and(|prop| prop.update(padding))
        })
    }
    fn prefers_fill_width(&self) -> bool {
        self.themed_surface
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if self.padding_prop.is_none() && self.themed_surface {
            self.padding = Insets::uniform(cx.theme().container.padding.into());
        }
        let edges = self.edges();
        let extra_w = self.padding.x_value() + edges.x_value();
        let extra_h = self.padding.y_value() + edges.y_value();

        let inner = BoxConstraints::new(
            Size::new(
                (constraints.min.width - extra_w).max(0.0),
                (constraints.min.height - extra_h).max(0.0),
            ),
            Size::new(
                (constraints.max.width - extra_w).max(0.0),
                (constraints.max.height - extra_h).max(0.0),
            ),
        );

        let child_size = children
            .first()
            .map(|&c| cx.measure_child(c, inner))
            .unwrap_or(Size::ZERO);

        Size::new(child_size.width + extra_w, child_size.height + extra_h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let Some(&child) = children.first() else {
            return;
        };
        let edges = self.edges();
        let inner = Rect::from_origin_size(
            Point::new(
                bounds.x0 + self.padding.x0 + edges.x0,
                bounds.y0 + self.padding.y0 + edges.y0,
            ),
            Size::new(
                (bounds.width() - self.padding.x_value() - edges.x_value()).max(0.0),
                (bounds.height() - self.padding.y_value() - edges.y_value()).max(0.0),
            ),
        );
        cx.arrange_child(child, inner);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let bg = self
            .background
            .or_else(|| self.themed_surface.then_some(theme.colors.surface));
        let bc = self
            .border_color
            .or_else(|| self.themed_surface.then_some(theme.colors.hairline));
        let radius = self.corner_radius.unwrap_or(if self.themed_surface {
            theme.container.radius.into()
        } else {
            0.0
        });
        if let Some(uneven) = self.uneven {
            let look = Look {
                background: bg,
                line: bc,
                widths: uneven.widths.unwrap_or(Insets::uniform(self.border_width)),
                radii: uneven.radii.unwrap_or(radius.into()),
            };
            return (uneven.paint)(cx, bounds, look);
        }
        let rr = chrome::rounded(bounds, radius as f32);
        if let Some(bg) = bg {
            if radius > 0.0 {
                cx.fill_rounded_rect(rr, bg);
            } else {
                cx.fill_rect(bounds, bg);
            }
        }
        if let Some(bc) = bc
            && self.border_width > 0.0
        {
            if radius > 0.0 {
                cx.stroke_rounded_rect(rr, bc, self.border_width);
            } else {
                cx.stroke_rect(bounds, bc, self.border_width);
            }
        }
    }
}
