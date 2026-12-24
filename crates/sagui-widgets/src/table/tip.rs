//! The whole text of a cell, header or option that was cut short, shown after
//! the pointer rests on it.
use super::column::Kind;
use super::grid::{Inner, Line, Plugin};
use super::header;
use sagui_core::{
    event::{Event, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    id::NodeId,
    render::PaintCx,
    timer::{Debounced, debounce},
    tree::{
        Anchor, Cx, NodeFlags, PopupFocus, PopupHandle, Side, TreeLayoutCx, UiTree, View, Widget,
    },
};
use std::{cell::Cell, rc::Rc, time::Duration};

pub(crate) struct Tip {
    /// The line (none for the header) and column under the pointer.
    at: Option<(Option<usize>, usize)>,
    wait: Debounced,
    due: Rc<Cell<bool>>,
    open: Option<PopupHandle>,
    text: String,
    anchor: Rect,
}

impl Tip {
    /// Create inside the table's scope. `wake` makes the table check the tip.
    pub fn new(wake: impl Fn() + 'static) -> Self {
        let due = Rc::new(Cell::new(false));
        let ready = due.clone();
        Self {
            at: None,
            wait: debounce(Duration::from_millis(500), move || {
                ready.set(true);
                wake();
            }),
            due,
            open: None,
            text: String::new(),
            anchor: Rect::ZERO,
        }
    }

    /// The cut text at `pos` and where it is.
    fn find(table: &Inner, pos: Point) -> Option<((Option<usize>, usize), String, Rect)> {
        let core = &table.core;
        if let Some(column) = header::column_at(core, pos) {
            let cut = table.headings.get(column)?;
            return (cut.cut && core.specs[column].kind == Kind::Data).then(|| {
                let rect = header::cell(core, column).unwrap_or(Rect::ZERO);
                ((None, column), cut.full.clone(), rect)
            });
        }
        let line = core.line_at(pos)?;
        let column = core.column_at(pos)?;
        if !matches!(core.line(line), Line::Row(_)) {
            return None;
        }
        let shown = table.frame.iter().find(|s| s.line == line)?;
        let (_, fitted) = shown.cells.iter().find(|(c, _)| *c == column)?;
        fitted.cut.then(|| {
            let (x0, x1) = core.span(column).unwrap_or_default();
            let rect = Rect::new(x0, shown.y0, x1, shown.y1).intersect(core.body);
            ((Some(line), column), fitted.full.clone(), rect)
        })
    }

    /// The pointer is on `found`, a cut text and where it is, or on none.
    pub fn over(&mut self, cx: &mut Cx<'_>, found: Option<((Option<usize>, usize), String, Rect)>) {
        match found {
            Some((at, text, anchor)) => {
                if self.at != Some(at) {
                    self.hide(cx);
                    self.at = Some(at);
                    self.text = text;
                    self.anchor = anchor;
                    self.wait.call();
                }
            }
            None => self.hide(cx),
        }
    }

    /// The wait is over and [`open`](Self::open) has not been called.
    pub fn is_due(&self) -> bool {
        self.due.get()
    }

    pub fn open(&mut self, cx: &mut Cx<'_>) {
        if self.due.take() && self.at.is_some() {
            let popup = cx
                .popup(TipText(self.text.clone()))
                .anchor(Anchor::Rect(self.anchor))
                .side(Side::Bottom)
                .focus(PopupFocus::None)
                .open();
            self.open = Some(popup);
        }
    }

    pub fn hide(&mut self, cx: &mut Cx<'_>) {
        self.at = None;
        self.due.set(false);
        self.wait.cancel();
        if let Some(popup) = self.open.take() {
            cx.close_popup_of(popup);
        }
    }
}

impl Plugin for Tip {
    fn event(
        &mut self,
        table: &mut Inner,
        cx: &mut Cx<'_>,
        event: &Event,
        _: NodeFlags,
    ) -> Option<Propagation> {
        match *event {
            Event::PointerMove { pos, .. } => self.over(cx, Self::find(table, pos)),
            Event::PointerLeave
            | Event::PointerDown { .. }
            | Event::PointerWheel { .. }
            | Event::KeyDown { .. } => self.hide(cx),
            _ => {}
        }
        None
    }

    fn has_pending(&self) -> bool {
        self.is_due()
    }

    fn pending(&mut self, _: &mut Inner, cx: &mut Cx<'_>) {
        self.open(cx);
    }
}

struct TipText(String);

impl View for TipText {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            TipWidget {
                text: self.0,
                lines: Vec::new(),
            },
            Default::default(),
        )
    }
}

struct TipWidget {
    text: String,
    lines: Vec<String>,
}

impl Widget for TipWidget {
    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        let theme = cx.theme();
        let (size, line) = (
            f64::from(theme.typography.label.size),
            f64::from(theme.typography.label.line_height),
        );
        let pad = f64::from(theme.row.padding_x);
        let limit = (f64::from(theme.row.height) * 12.).min(c.max.width) - 2. * pad;
        self.lines.clear();
        for part in self.text.lines() {
            let mut current = String::new();
            for word in part.split_inclusive(' ') {
                if !current.is_empty()
                    && cx.measure_text(&format!("{current}{word}"), size).width > limit
                {
                    self.lines.push(std::mem::take(&mut current));
                }
                current.push_str(word);
            }
            self.lines.push(current);
        }
        let width = self
            .lines
            .iter()
            .map(|l| cx.measure_text(l, size).width)
            .fold(0., f64::max);
        c.constrain(Size::new(
            width.min(limit) + 2. * pad,
            self.lines.len() as f64 * line + pad,
        ))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = cx.theme();
        let (c, label) = (theme.colors, theme.typography.label);
        let pad = f64::from(theme.row.padding_x);
        cx.fill_rounded_rect(
            crate::chrome::rounded(bounds, theme.floating.row_radius),
            c.text,
        );
        cx.with_clip(bounds, |cx| {
            for (i, line) in self.lines.iter().enumerate() {
                cx.draw_text(
                    line.clone(),
                    Point::new(
                        bounds.x0 + pad,
                        bounds.y0 + pad * 0.5 + i as f64 * f64::from(label.line_height),
                    ),
                    f64::from(label.size),
                    c.window,
                );
            }
        });
    }
}
