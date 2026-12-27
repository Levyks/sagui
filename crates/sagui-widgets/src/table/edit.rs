//! Editing a cell in place: the editor an application builds, and the plugin
//! that opens it, commits, cancels and moves to the next one.
use super::grid::{Inner, Line, Plugin};
use sagui_core::{
    event::{Event, Key, Modifiers, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    id::NodeId,
    reactive::untracked,
    render::PaintCx,
    tree::{AnyView, Cx, NodeFlags, TreeLayoutCx, View, ViewExt},
};
use std::{cell::Cell, rc::Rc};

pub(crate) type EditorFactory<T> = Rc<dyn Fn(&T) -> CellEditor>;
type Validate = Box<dyn Fn() -> Result<(), String>>;
type Done = Box<dyn FnOnce()>;

/// An editor for one cell, built when the user starts editing it.
///
/// Make a signal with the current value, give any input widget that edits it,
/// and write the value back in [`on_commit`](Self::on_commit). The input must
/// be the view itself, not a layout around it, so that it can take the focus.
///
/// Enter commits. Tab and Shift+Tab commit and move to the next or previous
/// editable cell. Escape cancels. A press elsewhere in the table commits. An
/// input that uses Enter itself, such as a check box or a select, commits with
/// Tab or a press elsewhere.
///
/// A list or calendar that the input opens is part of the edit: its keys are its
/// own, and Escape closes it first. Enter in a date picker's field commits.
///
/// ```
/// use sagui_core::reactive::{signal, RwSignal};
/// use sagui_widgets::{CellEditor, Column, text_box};
/// struct Order { id: u64, customer: String }
///
/// fn customer(orders: RwSignal<Vec<Order>>) -> Column<Order> {
///     Column::text("Customer", |o: &Order| &o.customer).editor(move |order| {
///         let id = order.id;
///         let name = signal(order.customer.clone());
///         CellEditor::new(text_box(name))
///             .validate(move || match name.with(|n| n.trim().is_empty()) {
///                 true => Err("Enter a name".into()),
///                 false => Ok(()),
///             })
///             .on_commit(move || {
///                 orders.update(|all| {
///                     if let Some(order) = all.iter_mut().find(|o| o.id == id) {
///                         order.customer = name.get();
///                     }
///                 })
///             })
///     })
/// }
/// ```
pub struct CellEditor {
    view: AnyView,
    validate: Option<Validate>,
    commit: Option<Done>,
    cancel: Option<Done>,
}

impl CellEditor {
    /// Edits a cell with `input`, which takes the focus when editing starts.
    pub fn new(input: impl View + 'static) -> Self {
        Self {
            view: input.boxed(),
            validate: None,
            commit: None,
            cancel: None,
        }
    }

    /// Checked before committing. An error keeps the editor open and shows the
    /// message.
    #[inline(never)]
    pub fn validate(mut self, check: impl Fn() -> Result<(), String> + 'static) -> Self {
        self.validate = Some(Box::new(check));
        self
    }

    /// Runs when the edit is accepted.
    #[inline(never)]
    pub fn on_commit(mut self, commit: impl FnOnce() + 'static) -> Self {
        self.commit = Some(Box::new(commit));
        self
    }

    /// Runs when the edit is dropped: Escape, or the row went away.
    #[inline(never)]
    pub fn on_cancel(mut self, cancel: impl FnOnce() + 'static) -> Self {
        self.cancel = Some(Box::new(cancel));
        self
    }
}

/// What a press that ends an edit was on, to find it again after the commit
/// sorted or filtered the rows.
enum Pressed {
    Row(u64),
    Group(std::rc::Rc<str>),
}

struct Active {
    token: u64,
    column: usize,
    node: Option<NodeId>,
    validate: Option<Validate>,
    commit: Option<Done>,
    cancel: Option<Done>,
    error: Option<String>,
    focus: bool,
    rect: Rect,
}

impl Active {
    fn cancel(self) {
        if let Some(cancel) = self.cancel {
            untracked(cancel);
        }
    }
}

#[derive(Default)]
pub(crate) struct Editing {
    active: Option<Active>,
    /// Width of the error message, measured at layout.
    message: Cell<f64>,
}

impl Editing {
    pub fn plugin() -> Box<dyn Plugin> {
        Box::<Self>::default()
    }

    /// Accepts the open edit. `false` if it did not pass validation.
    fn commit(&mut self) -> bool {
        let Some(active) = &mut self.active else {
            return true;
        };
        if let Some(validate) = &active.validate
            && let Err(message) = untracked(validate)
        {
            active.error = Some(message);
            return false;
        }
        if let Some(commit) = self.active.take().and_then(|a| a.commit) {
            untracked(commit);
        }
        true
    }

    /// [`commit`](Self::commit), and reads the rows again: an index from before
    /// is not to be used after.
    fn commit_and_read(&mut self, table: &mut Inner) -> bool {
        let open = self.active.is_some();
        let done = self.commit();
        if open && done {
            untracked(|| table.sync());
        }
        done
    }

    /// The line under the pointer, and what it shows.
    fn pressed(table: &Inner, pos: Point) -> Option<(usize, Pressed)> {
        let line = table.core.line_at(pos)?;
        let pressed = match table.core.line(line) {
            Line::Row(row) => Pressed::Row(table.model.token(row)?),
            Line::Group(group) => Pressed::Group(table.core.groups[group].1.clone()),
            Line::More => return None,
        };
        Some((line, pressed))
    }

    /// Keeps the pointer on what it pressed. `false` if that is no longer shown.
    fn follow(table: &mut Inner, from: usize, top: f64, pressed: Pressed) -> bool {
        let core = &table.core;
        let line = match pressed {
            Pressed::Row(token) => table.row_token_line(token),
            Pressed::Group(name) => (0..core.line_count()).find(
                |&line| matches!(core.line(line), Line::Group(g) if core.groups[g].1 == name),
            ),
        };
        let Some(line) = line else {
            return false;
        };
        if line != from {
            let bottom = top + table.core.lines.height(line);
            table.core.pin = Some((top, bottom, table.core.lines.top(line)));
        }
        true
    }

    fn open(&mut self, table: &mut Inner, cx: &mut Cx<'_>, row: usize, column: usize) {
        let Some(token) = table.model.token(row) else {
            return;
        };
        table.set_cursor_row(row);
        table.core.column = column;
        if let Some(line) = table.core.line_of_row(row) {
            table.core.ensure_line(line);
        }
        table.core.ensure_column(column);
        self.active = Some(Active {
            token,
            column,
            node: None,
            validate: None,
            commit: None,
            cancel: None,
            error: None,
            focus: true,
            rect: Rect::ZERO,
        });
        cx.request_layout();
    }

    /// The editable cell after or before this one, going on to other rows.
    fn neighbour(table: &Inner, row: usize, column: usize, back: bool) -> Option<(usize, usize)> {
        let columns: Vec<usize> = table
            .core
            .shown
            .iter()
            .copied()
            .filter(|&c| table.model.editable(c))
            .collect();
        let at = columns.iter().position(|&c| c == column)?;
        let next = if back {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        };
        if let Some(&column) = next.and_then(|i| columns.get(i)) {
            return Some((row, column));
        }
        let enabled = |&row: &usize| table.model.token(row).is_some() && table.model.enabled(row);
        let row = if back {
            (0..row).rev().find(enabled)?
        } else {
            (row + 1..table.core.rows).find(enabled)?
        };
        let column = if back {
            columns.last()
        } else {
            columns.first()
        };
        Some((row, *column?))
    }
}

impl Plugin for Editing {
    fn begin(&mut self, table: &mut Inner, cx: &mut Cx<'_>, row: usize, column: usize) -> bool {
        if !table.model.editable(column) || !table.model.enabled(row) {
            return false;
        }
        let token = table.model.token(row);
        let same = self
            .active
            .as_ref()
            .is_some_and(|a| Some(a.token) == token && a.column == column);
        if !same
            && self.commit_and_read(table)
            && let Some(row) = token.and_then(|token| table.model.row_of(token))
        {
            self.open(table, cx, row, column);
        }
        true
    }

    fn event(
        &mut self,
        table: &mut Inner,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        let active = self.active.as_ref()?;
        let (token, column, node, rect) = (active.token, active.column, active.node, active.rect);
        let id = table.core.id.get();
        match *event {
            Event::KeyDown { key, modifiers } => match key {
                Key::Enter if !modifiers.intersects(Modifiers::ALT) => {
                    if self.commit() {
                        cx.focus(id);
                    }
                }
                Key::Escape => {
                    if let Some(active) = self.active.take() {
                        active.cancel();
                    }
                    cx.focus(id);
                }
                Key::Tab => {
                    let back = modifiers.contains(Modifiers::SHIFT);
                    let row = table.model.row_of(token)?;
                    let next = Self::neighbour(table, row, column, back)
                        .and_then(|(row, column)| Some((table.model.token(row)?, column)));
                    if self.commit_and_read(table) {
                        let next = next
                            .and_then(|(token, column)| Some((table.model.row_of(token)?, column)));
                        match next {
                            Some((row, column)) => {
                                // Focus passes through the table to the next editor.
                                cx.focus(id);
                                self.open(table, cx, row, column);
                            }
                            None => cx.focus(id),
                        }
                    }
                }
                // The editor's keys are not for moving around the table.
                _ if !state.contains(NodeFlags::FOCUSED) => return Some(Propagation::Continue),
                _ => return None,
            },
            Event::PointerDown { pos, .. } => {
                if rect.contains(pos) {
                    return Some(Propagation::Stop);
                }
                let pressed = Self::pressed(table, pos)
                    .map(|(line, what)| (line, table.core.line_top(line), what));
                if self.commit_and_read(table) {
                    cx.request_layout();
                    let found =
                        pressed.map(|(line, top, what)| Self::follow(table, line, top, what));
                    return (found == Some(false)).then_some(Propagation::Stop);
                }
                if let Some(node) = node {
                    cx.focus(node);
                }
            }
            _ => return None,
        }
        cx.request_layout();
        Some(Propagation::Stop)
    }

    fn arrange(&mut self, table: &mut Inner, cx: &mut TreeLayoutCx<'_>) {
        let Some(active) = &mut self.active else {
            return;
        };
        let row = table.model.row_of(active.token);
        let line = row.and_then(|row| table.core.line_of_row(row));
        let span = table.core.span(active.column);
        let (Some(row), Some(line), Some((x0, x1))) = (row, line, span) else {
            // The row or the column went away.
            if let Some(active) = self.active.take() {
                active.cancel();
            }
            return;
        };
        let node = match active.node {
            Some(node) => node,
            None => {
                let mut parts = None;
                let column = active.column;
                let mut built = false;
                let node = cx.mount_child(|| match table.model.editor(row, column) {
                    Some(editor) => {
                        built = true;
                        parts = Some((editor.validate, editor.commit, editor.cancel));
                        editor.view
                    }
                    None => ().boxed(),
                });
                if let Some((validate, commit, cancel)) = parts {
                    active.validate = validate;
                    active.commit = commit;
                    active.cancel = cancel;
                }
                if !built {
                    self.active = None;
                    return;
                }
                active.node = Some(node);
                node
            }
        };
        let y0 = table.core.line_top(line);
        let y1 = y0 + table.core.look.row;
        let width = (x1 - x0 - 2.).max(0.);
        let size = cx.measure_child(
            node,
            BoxConstraints::new(Size::new(width, 0.), Size::new(width, f64::INFINITY)),
        );
        let top = (y0 + y1 - size.height) * 0.5;
        let rect = Rect::new(x0 + 1., top, x0 + 1. + width, top + size.height);
        cx.arrange_child(node, rect);
        active.rect = rect;
        let zone = table.core.zone(active.column);
        let clip = Rect::new(zone.0, table.core.body.y0, zone.1, table.core.body.y1);
        // A view cell under the editor does not show through.
        if let Some(cell) = table.mounted.get(&(active.token, active.column))
            && let Some(child) = table.children.iter_mut().find(|c| c.0 == cell.node)
        {
            child.1 = Rect::new(child.1.x0, child.1.y0, child.1.x0, child.1.y0);
        }
        table.children.push((node, clip));
        if let Some(message) = &active.error {
            let size = f64::from(cx.theme().typography.label.size);
            self.message.set(cx.measure_text(message, size).width);
        }
        if active.focus {
            // Wakes the table so that the next event can move the focus.
            table.wake();
            cx.request_second_pass();
        }
    }

    #[cfg(feature = "a11y")]
    fn cell_of(&self, node: NodeId) -> Option<(u64, usize)> {
        self.active
            .as_ref()
            .filter(|a| a.node == Some(node))
            .map(|a| (a.token, a.column))
    }

    fn has_pending(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.focus && a.node.is_some())
    }

    fn pending(&mut self, _: &mut Inner, cx: &mut Cx<'_>) {
        if let Some(active) = &mut self.active
            && let Some(node) = active.node
        {
            active.focus = false;
            cx.focus(node);
        }
    }

    fn paint(&self, table: &Inner, cx: &mut PaintCx<'_>) {
        let Some(active) = &self.active else {
            return;
        };
        let Some(message) = &active.error else {
            return;
        };
        let theme = cx.theme();
        let (c, label) = (theme.colors, theme.typography.label);
        let pad = f64::from(theme.row.padding_x);
        let rect = active.rect;
        cx.stroke_rounded_rect(
            crate::chrome::rounded(rect, theme.input.radius),
            c.danger,
            1.5,
        );
        let height = f64::from(label.line_height) + pad;
        let width = self.message.get() + 2. * pad;
        let body = table.core.body;
        let y = if rect.y1 + height + 2. <= body.y1 {
            rect.y1 + 2.
        } else {
            rect.y0 - height - 2.
        };
        let x = rect.x0.min(body.x1 - width).max(body.x0);
        let area = Rect::new(x, y, x + width, y + height);
        crate::chrome::floating(cx, area);
        cx.draw_text(
            message.clone(),
            Point::new(x + pad, y + pad * 0.5),
            f64::from(label.size),
            c.danger,
        );
    }

    #[cfg(feature = "a11y")]
    fn semantics(&self, _: &Inner, nodes: &mut Vec<sagui_core::tree::SemanticChild>) {
        use sagui_core::accesskit::{Node, Role};
        if let Some(active) = &self.active
            && let Some(message) = &active.error
        {
            let mut node = Node::new(Role::Status);
            node.set_label(message.clone());
            nodes.push(sagui_core::tree::SemanticChild::new(
                "invalid",
                active.rect,
                node,
            ));
        }
    }
}
