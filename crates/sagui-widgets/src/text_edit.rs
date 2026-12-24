//! Shared text editing engine: [`TextBuffer`] (text, caret, selection, undo, IME, context
//! menu) used by every text widget, and [`SingleLineEditor`] on top of it for one-line ones.
//!
//! Widgets translate key presses with [`command_for`], resolve motions that depend on their
//! layout, and let [`TextBuffer::execute`] do the rest.

use crate::edit_command::{EditCommand, Motion, command_for};
use crate::mask::Mask;
use crate::menu::{MenuItem, localized_popup_menu};
use crate::text_boundary::{self as boundary, char_to_byte};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, ImeEvent, MouseButton, Propagation};
use sagui_core::geometry::{Insets, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::id::SignalId;
use sagui_core::localization::Message;
use sagui_core::reactive::{self, Bind, Binding, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

const MAX_UNDO: usize = 200;
/// How often a drag held outside the text scrolls it further.
const DRAG_SCROLL_INTERVAL: Duration = Duration::from_millis(50);

/// What the user may do with the text of a widget.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EditPolicy {
    pub editable: bool,
    /// Masked text is neither copied nor split into words, which would reveal its shape.
    pub concealed: bool,
    pub multiline: bool,
}

impl EditPolicy {
    fn filter(&self, text: &str) -> String {
        text.replace("\r\n", "\n")
            .chars()
            .filter(|&c| !c.is_control() || self.multiline && matches!(c, '\n' | '\t'))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Not for this widget: let the event bubble.
    Ignored,
    /// Consumed without a visible change.
    Handled,
    /// Caret or selection changed.
    Moved,
    /// The text changed.
    Edited,
}

#[derive(Debug, Clone)]
struct Snapshot {
    text: String,
    caret: usize,
    anchor: usize,
}

/// Consecutive edits of the same kind (other than `Other`) undo together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Typing,
    Backspace,
    Delete,
    Other,
}

/// Text being composed with an IME. It is part of the text until committed or cancelled.
struct Preedit {
    before: Snapshot,
    start: usize,
    end: usize,
}

#[derive(Debug, Clone, Copy)]
enum Granularity {
    Char,
    Word,
    Line,
}

/// A mouse selection in progress; `origin` is the word or line it started on.
#[derive(Debug, Clone, Copy)]
struct Drag {
    granularity: Granularity,
    origin: (usize, usize),
}

/// What may be typed or pasted.
#[derive(Default)]
pub(crate) struct Rules {
    pub accept: Option<Rc<dyn Fn(char) -> bool>>,
    /// In grapheme clusters.
    pub max_length: Option<usize>,
    /// The text is the raw value of this format.
    pub mask: Option<Mask>,
}

impl Rules {
    fn any(&self) -> bool {
        self.accept.is_some() || self.max_length.is_some() || self.mask.is_some()
    }

    /// What of `with` may go between `head` and `tail`, replacing `old`.
    fn shape(&self, head: &str, old: &str, tail: &str, with: &str) -> String {
        let mut with = match &self.mask {
            Some(mask) => mask.extract(with, head.chars().count()),
            None => with.to_owned(),
        };
        if let Some(accept) = &self.accept {
            with.retain(|c| accept(c));
        }
        let slots = self.mask.as_ref().map(Mask::slots);
        if let Some(max) = self.max_length.into_iter().chain(slots).min() {
            let length = |middle: &str| [head, middle, tail].concat().graphemes(true).count();
            // Text the application made longer than the limit may not grow.
            let max = max.max(length(old));
            let room = max.saturating_sub(length(""));
            let mut end = with
                .grapheme_indices(true)
                .nth(room + 1)
                .map_or(with.len(), |(i, _)| i);
            while end > 0 && length(&with[..end]) > max {
                end = with[..end]
                    .grapheme_indices(true)
                    .next_back()
                    .map_or(0, |(i, _)| i);
            }
            with.truncate(end);
        }
        with
    }
}

/// Edits requested by the context menu, which runs outside of the widget.
#[derive(Debug, Clone)]
enum MenuEdit {
    Undo,
    DeleteSelection,
    Paste(String),
    SelectAll,
    /// The clear button of a field.
    ReplaceAll(String),
}

#[derive(Clone)]
struct MenuQueue {
    edits: Rc<RefCell<Vec<MenuEdit>>>,
    changed: RwSignal<u64>,
}

impl MenuQueue {
    fn push(&self, edit: MenuEdit) {
        self.edits.borrow_mut().push(edit);
        self.changed.update(|n| *n = n.wrapping_add(1));
    }
}

/// Reactive text with caret, selection, bounded undo/redo, IME composition and context menu.
pub(crate) struct TextBuffer {
    text: Binding<String>,
    pub cached_text: String,
    pub caret: usize,
    pub anchor: usize,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    last_edit: Option<EditKind>,
    preedit: Option<Preedit>,
    drag: Option<Drag>,
    menu: MenuQueue,
    pub rules: Rules,
}

impl TextBuffer {
    pub fn new(text: impl Bind<String>) -> Self {
        let text = text.bind();
        let initial_len = text.with(|s| s.chars().count());
        Self {
            text,
            cached_text: String::new(),
            caret: initial_len,
            anchor: initial_len,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit: None,
            preedit: None,
            drag: None,
            menu: MenuQueue {
                edits: Rc::default(),
                changed: RwSignal::new(0),
            },
            rules: Rules::default(),
        }
    }

    /// Replaces the whole text as a user edit, from outside of the widget.
    pub fn replacer(&self) -> impl Fn(&str) + 'static {
        let menu = self.menu.clone();
        move |text| menu.push(MenuEdit::ReplaceAll(text.to_owned()))
    }

    pub fn char_len(&self) -> usize {
        self.cached_text.chars().count()
    }

    fn clamp_indices(&mut self) {
        let len = self.char_len();
        self.caret = boundary::snap_to_grapheme(&self.cached_text, self.caret.min(len));
        self.anchor = boundary::snap_to_grapheme(&self.cached_text, self.anchor.min(len));
    }

    pub fn selection_chars(&self) -> Option<(usize, usize)> {
        (self.caret != self.anchor).then(|| self.selection_or_caret())
    }

    fn selection_or_caret(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn preedit_chars(&self) -> Option<(usize, usize)> {
        self.preedit.as_ref().map(|p| (p.start, p.end))
    }

    /// The selection as shown, with the literals of a mask.
    fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_chars()?;
        let slice = |text: &str, start, end| {
            text[char_to_byte(text, start)..char_to_byte(text, end)].to_owned()
        };
        Some(match &self.rules.mask {
            Some(mask) => {
                let (shown, at) = mask.format(&self.cached_text);
                // Up to the last selected character, without the literals after it.
                slice(&shown, at[start], at[end - 1] + 1)
            }
            None => slice(&self.cached_text, start, end),
        })
    }

    pub fn select(&mut self, anchor: usize, caret: usize) {
        self.anchor = anchor;
        self.caret = caret;
        self.last_edit = None;
    }

    pub fn select_all(&mut self) {
        self.select(0, self.char_len());
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.cached_text.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.cached_text = snapshot.text;
        self.caret = snapshot.caret;
        self.anchor = snapshot.anchor;
        self.last_edit = None;
    }

    fn publish(&self) {
        self.text.set(self.cached_text.clone());
    }

    /// Replaces `start..end` as one undoable step (or as part of the previous one).
    fn replace(&mut self, kind: EditKind, (start, end): (usize, usize), with: &str) -> Outcome {
        if start == end && with.is_empty() {
            return Outcome::Handled;
        }
        let b0 = char_to_byte(&self.cached_text, start);
        let b1 = char_to_byte(&self.cached_text, end);
        let shaped;
        let with = if with.is_empty() || !self.rules.any() {
            with
        } else {
            let text = &self.cached_text;
            shaped = self
                .rules
                .shape(&text[..b0], &text[b0..b1], &text[b1..], with);
            // Rejected input does not delete the selection.
            if shaped.is_empty() {
                return Outcome::Handled;
            }
            &shaped
        };
        let starts_word = || {
            self.cached_text[..b0].ends_with(char::is_whitespace)
                && !with.starts_with(char::is_whitespace)
        };
        let joins = kind != EditKind::Other
            && self.last_edit == Some(kind)
            && self.caret == self.anchor
            && !(kind == EditKind::Typing && starts_word());
        if !joins {
            if self.undo_stack.len() >= MAX_UNDO {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(self.snapshot());
        }
        self.redo_stack.clear();
        // Deleting a selection is a step of its own.
        self.last_edit = Some(kind)
            .filter(|&k| k == EditKind::Typing || self.caret == self.anchor)
            .filter(|&k| k != EditKind::Other);
        self.cached_text.replace_range(b0..b1, with);
        self.caret = start + with.chars().count();
        if let Some(mask) = &self.rules.mask {
            // Characters that moved to a slot they do not fit are dropped.
            let head = &self.cached_text[..b0 + with.len()];
            self.caret = mask.conform(head).chars().count();
            self.cached_text = mask.conform(&self.cached_text);
        }
        self.anchor = self.caret;
        self.publish();
        Outcome::Edited
    }

    /// Replaces the selection with typed text.
    pub fn insert_typed(&mut self, text: &str, policy: EditPolicy) -> Outcome {
        let text = policy.filter(text);
        if !policy.editable || text.is_empty() {
            return Outcome::Handled;
        }
        self.cancel_preedit();
        let kind = if text.contains('\n') {
            EditKind::Other
        } else {
            EditKind::Typing
        };
        self.replace(kind, self.selection_or_caret(), &text)
    }

    /// Replaces the whole text as one undoable step (clear button, assistive technology).
    pub fn replace_all(&mut self, text: &str) -> Outcome {
        self.cancel_preedit();
        self.replace(EditKind::Other, (0, self.char_len()), text)
    }

    /// Loads unrelated text, forgetting the undo history.
    pub fn load(&mut self, text: String) {
        self.cached_text = text;
        self.forget_history();
        self.clamp_indices();
        self.publish();
    }

    fn forget_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_edit = None;
        self.preedit = None;
        self.drag = None;
    }

    fn undo(&mut self) -> Outcome {
        let Some(previous) = self.undo_stack.pop() else {
            return Outcome::Handled;
        };
        self.redo_stack.push(self.snapshot());
        self.restore(previous);
        self.publish();
        Outcome::Edited
    }

    fn redo(&mut self) -> Outcome {
        let Some(next) = self.redo_stack.pop() else {
            return Outcome::Handled;
        };
        self.undo_stack.push(self.snapshot());
        self.restore(next);
        self.publish();
        Outcome::Edited
    }

    /// Picks up outside writes to the text and edits requested by the context menu.
    /// Returns whether anything changed.
    pub fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| {
            self.menu.changed.get();
            self.text.get()
        });
        let mut changed = next != self.cached_text;
        if changed {
            // Like in a browser, text set by the application starts a new history: undo must
            // not bring back the contents of another document.
            self.cached_text = next;
            self.forget_history();
            self.clamp_indices();
        }
        let edits = std::mem::take(&mut *self.menu.edits.borrow_mut());
        for edit in edits {
            self.cancel_preedit();
            match edit {
                MenuEdit::Undo => {
                    self.undo();
                }
                MenuEdit::DeleteSelection => {
                    self.replace(EditKind::Other, self.selection_or_caret(), "");
                }
                MenuEdit::Paste(text) => {
                    self.replace(EditKind::Other, self.selection_or_caret(), &text);
                }
                MenuEdit::SelectAll => self.select_all(),
                MenuEdit::ReplaceAll(text) => {
                    self.replace_all(&text);
                }
            }
            changed = true;
        }
        (changed, deps)
    }

    /// Where a motion that does not depend on the layout leads.
    pub fn text_motion(&self, motion: Motion, policy: EditPolicy) -> Option<usize> {
        let text = &self.cached_text;
        Some(match motion {
            Motion::Left => boundary::prev_grapheme(text, self.caret),
            Motion::Right => boundary::next_grapheme(text, self.caret),
            Motion::WordLeft if policy.concealed => 0,
            Motion::WordRight if policy.concealed => self.char_len(),
            Motion::WordLeft => boundary::word_left(text, self.caret),
            Motion::WordRight => {
                let to_next_start = cfg!(any(windows, target_arch = "wasm32"));
                boundary::word_right(text, self.caret, to_next_start)
            }
            Motion::ParagraphBackward => {
                let start = boundary::line_range(text, self.caret).0;
                if start == self.caret && start > 0 {
                    boundary::line_range(text, start - 1).0
                } else {
                    start
                }
            }
            Motion::ParagraphForward => {
                (boundary::line_range(text, self.caret).1 + 1).min(self.char_len())
            }
            Motion::DocStart => 0,
            Motion::DocEnd => self.char_len(),
            Motion::Up
            | Motion::Down
            | Motion::PageUp
            | Motion::PageDown
            | Motion::LineStart
            | Motion::LineEnd => return None,
        })
    }

    /// Runs a command. `target` is where the motion of the command leads, if it has one and
    /// the widget supports it. The widget handles `ContextMenu` itself.
    pub fn execute(
        &mut self,
        cx: &mut Cx<'_>,
        command: EditCommand,
        target: Option<usize>,
        policy: EditPolicy,
    ) -> Outcome {
        if self.preedit.is_some() {
            // The IME owns the keyboard until it commits or cancels.
            return Outcome::Handled;
        }
        match command {
            EditCommand::Move(motion) => {
                let Some(mut target) = target else {
                    return Outcome::Ignored;
                };
                if let Some((start, end)) = self.selection_chars() {
                    match motion {
                        Motion::Left => target = start,
                        Motion::Right => target = end,
                        _ => {}
                    }
                }
                self.select(target, target);
                Outcome::Moved
            }
            EditCommand::Select(_) => {
                let Some(target) = target else {
                    return Outcome::Ignored;
                };
                self.select(self.anchor, target);
                Outcome::Moved
            }
            EditCommand::Delete(motion) => {
                if !policy.editable {
                    return Outcome::Ignored;
                }
                if let Some(selection) = self.selection_chars() {
                    return self.replace(EditKind::Other, selection, "");
                }
                let (kind, target) = match motion {
                    Motion::Left => (
                        EditKind::Backspace,
                        Some(boundary::backspace_start(&self.cached_text, self.caret)),
                    ),
                    Motion::Right => (EditKind::Delete, target),
                    _ => (EditKind::Other, target),
                };
                let Some(target) = target else {
                    return Outcome::Ignored;
                };
                let range = (target.min(self.caret), target.max(self.caret));
                self.replace(kind, range, "")
            }
            EditCommand::SelectAll => {
                self.select_all();
                Outcome::Moved
            }
            EditCommand::Copy | EditCommand::Cut => {
                let cut = command == EditCommand::Cut;
                if policy.concealed || cut && !policy.editable {
                    return Outcome::Handled;
                }
                let Some(selected) = self.selected_text() else {
                    return Outcome::Handled;
                };
                cx.clipboard_set(&selected);
                if cut {
                    self.replace(EditKind::Other, self.selection_or_caret(), "")
                } else {
                    Outcome::Handled
                }
            }
            EditCommand::Paste => {
                if !policy.editable {
                    return Outcome::Handled;
                }
                let text = policy.filter(&cx.clipboard_get().unwrap_or_default());
                if text.is_empty() {
                    return Outcome::Handled;
                }
                self.replace(EditKind::Other, self.selection_or_caret(), &text)
            }
            EditCommand::Undo if policy.editable => self.undo(),
            EditCommand::Redo if policy.editable => self.redo(),
            EditCommand::Undo | EditCommand::Redo => Outcome::Handled,
            EditCommand::InsertNewline if policy.editable && policy.multiline => {
                self.replace(EditKind::Other, self.selection_or_caret(), "\n")
            }
            EditCommand::InsertNewline | EditCommand::ContextMenu => Outcome::Ignored,
        }
    }

    // --- IME ---

    /// Removes text that is still being composed and brings back what it replaced.
    fn cancel_preedit(&mut self) -> bool {
        let Some(preedit) = self.preedit.take() else {
            return false;
        };
        self.restore(preedit.before);
        true
    }

    pub fn handle_ime(&mut self, event: &ImeEvent, policy: EditPolicy) -> Outcome {
        if !policy.editable {
            return Outcome::Ignored;
        }
        match event {
            ImeEvent::Enabled => Outcome::Ignored,
            ImeEvent::Commit(text) => self.insert_typed(text, policy),
            ImeEvent::Preedit { text, cursor } if !text.is_empty() && self.preedit_allowed() => {
                self.cancel_preedit();
                let before = self.snapshot();
                let (start, end) = self.selection_or_caret();
                let b0 = char_to_byte(&self.cached_text, start);
                let b1 = char_to_byte(&self.cached_text, end);
                self.cached_text.replace_range(b0..b1, text);
                let cursor = cursor.map_or(text.len(), |(_, end)| end);
                let before_cursor = text.get(..cursor).unwrap_or(text);
                self.caret = start + before_cursor.chars().count();
                self.anchor = self.caret;
                self.preedit = Some(Preedit {
                    before,
                    start,
                    end: start + text.chars().count(),
                });
                self.publish();
                Outcome::Edited
            }
            ImeEvent::Preedit { .. } | ImeEvent::Disabled => {
                if self.cancel_preedit() {
                    self.publish();
                    Outcome::Edited
                } else {
                    Outcome::Ignored
                }
            }
        }
    }

    /// Composed text is shown only when nothing restricts what may be entered; a
    /// length limit applies when it is committed.
    fn preedit_allowed(&self) -> bool {
        self.rules.accept.is_none() && self.rules.mask.is_none()
    }

    // --- Mouse ---

    fn unit_at(&self, granularity: Granularity, over: usize, concealed: bool) -> (usize, usize) {
        match granularity {
            _ if concealed => (0, self.char_len()),
            Granularity::Char => (over, over),
            Granularity::Word => boundary::word_at(&self.cached_text, over),
            Granularity::Line => {
                let (start, end) = boundary::line_range(&self.cached_text, over);
                (start, (end + 1).min(self.char_len()))
            }
        }
    }

    /// Starts a selection: `idx` is the caret position nearest to the pointer, `over` the
    /// character under it. Two clicks select a word, three a line, Shift extends.
    pub fn pointer_down(
        &mut self,
        idx: usize,
        over: usize,
        clicks: u8,
        shift: bool,
        concealed: bool,
    ) {
        if self.preedit.is_some() {
            return;
        }
        let idx = boundary::snap_to_grapheme(&self.cached_text, idx);
        let granularity = match clicks {
            _ if shift => Granularity::Char,
            2 => Granularity::Word,
            3.. => Granularity::Line,
            _ => Granularity::Char,
        };
        let origin = match granularity {
            Granularity::Char if shift => (self.anchor, self.anchor),
            Granularity::Char => (idx, idx),
            _ => self.unit_at(granularity, over, concealed),
        };
        self.drag = Some(Drag {
            granularity,
            origin,
        });
        let caret = if shift { idx } else { origin.1 };
        self.select(origin.0, caret);
    }

    /// Extends the selection started by [`pointer_down`](Self::pointer_down).
    pub fn pointer_drag(&mut self, idx: usize, over: usize, concealed: bool) {
        let Some(drag) = self.drag else {
            return;
        };
        let (start, end) = match drag.granularity {
            Granularity::Char => {
                let idx = boundary::snap_to_grapheme(&self.cached_text, idx);
                (idx, idx)
            }
            granularity => self.unit_at(granularity, over, concealed),
        };
        if start < drag.origin.0 {
            self.select(drag.origin.1, start);
        } else {
            self.select(drag.origin.0, end.max(drag.origin.1));
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    /// Before a context menu opens: a click outside of the selection moves the caret there.
    pub fn prepare_context_menu(&mut self, idx: usize) {
        let inside = self
            .selection_chars()
            .is_some_and(|(start, end)| (start..=end).contains(&idx));
        if !inside && self.preedit.is_none() {
            let idx = boundary::snap_to_grapheme(&self.cached_text, idx);
            self.select(idx, idx);
        }
    }

    pub fn open_context_menu(&self, cx: &mut Cx<'_>, pos: Point, policy: EditPolicy) {
        let action = |enabled: bool, run: Box<dyn Fn(&mut Cx<'_>)>| {
            if enabled {
                MenuItem::action("", run)
            } else {
                MenuItem::disabled("")
            }
        };
        let edit = |edit: MenuEdit| -> Box<dyn Fn(&mut Cx<'_>)> {
            let menu = self.menu.clone();
            Box::new(move |_| menu.push(edit.clone()))
        };
        let selected = self.selected_text();
        let has_selection = selected.is_some();
        let copyable = has_selection && !policy.concealed;
        let selected = selected.unwrap_or_default();
        let (cut_text, menu) = (selected.clone(), self.menu.clone());
        let cut = Box::new(move |cx: &mut Cx<'_>| {
            cx.clipboard_set(&cut_text);
            menu.push(MenuEdit::DeleteSelection);
        });
        let copy = Box::new(move |cx: &mut Cx<'_>| cx.clipboard_set(&selected));
        let menu = self.menu.clone();
        let paste = Box::new(move |cx: &mut Cx<'_>| {
            let text = policy.filter(&cx.clipboard_get().unwrap_or_default());
            if !text.is_empty() {
                menu.push(MenuEdit::Paste(text));
            }
        });
        let editable = policy.editable;
        let can_undo = editable && !self.undo_stack.is_empty();
        let items = vec![
            (Some(Message::Undo), action(can_undo, edit(MenuEdit::Undo))),
            (None, MenuItem::separator()),
            (Some(Message::Cut), action(editable && copyable, cut)),
            (Some(Message::Copy), action(copyable, copy)),
            (Some(Message::Paste), action(editable, paste)),
            (
                Some(Message::Delete),
                action(editable && has_selection, edit(MenuEdit::DeleteSelection)),
            ),
            (None, MenuItem::separator()),
            (
                Some(Message::SelectAll),
                action(!self.cached_text.is_empty(), edit(MenuEdit::SelectAll)),
            ),
        ];
        cx.open_popup(pos, localized_popup_menu(items).min_width(130.0));
    }
}

/// Repeats a drag that is held outside of the text, so the text keeps scrolling.
#[derive(Debug, Default)]
pub(crate) struct DragScroll {
    pos: Option<Point>,
    last: Option<Duration>,
}

impl DragScroll {
    /// Records the last drag position, `None` if the text needs no scrolling.
    pub fn set(&mut self, pos: Option<Point>) {
        self.pos = pos;
        if pos.is_none() {
            self.last = None;
        }
    }

    pub fn is_active(&self) -> bool {
        self.pos.is_some()
    }

    /// The position to repeat the drag at, if it is time to.
    pub fn due(&mut self, now: Duration) -> Option<Point> {
        let pos = self.pos?;
        let last = *self.last.get_or_insert(now);
        if now.saturating_sub(last) < DRAG_SCROLL_INTERVAL {
            return None;
        }
        self.last = Some(now);
        Some(pos)
    }
}

/// Lets a button inside a field hand the focus back to the editor.
#[derive(Default)]
pub(crate) struct Refocus {
    pub editor: Cell<NodeId>,
    /// The editor lost the focus and has not been painted since, so whatever
    /// is happening now is what took it.
    pub just_left: Cell<bool>,
    /// Set when the focus is being handed back: whether the caret goes to the
    /// end, as opposed to staying where it was.
    pub back: Cell<Option<bool>>,
}

/// A one-line text field without its frame.
pub(crate) struct SingleLineEditor {
    pub buf: TextBuffer,
    pub font_size: f64,
    pub padding: Insets,
    /// Shown instead of every character.
    pub mask: Option<char>,
    pub read_only: bool,
    /// Paints a `read_only` editor like any other: it only refuses typing,
    /// and its value is still chosen another way.
    pub plain: bool,
    /// Width kept free at the edges for what surrounds the text.
    pub left_reserve: f64,
    pub right_reserve: f64,
    /// Set when the field holds an error, for the frame.
    pub invalid: Option<Rc<Cell<bool>>>,
    /// Set when a button inside the field can take the focus from it.
    pub refocus: Option<Rc<Refocus>>,
    pub line_height: f64,
    /// x offset of the caret before each char (`len + 1` entries).
    char_x: Vec<f64>,
    scroll_x: f64,
    bounds: Rect,
    /// Focus arrived and nothing happened since: everything is selected.
    pub fresh_focus: bool,
    drag_scroll: DragScroll,
}

impl SingleLineEditor {
    pub fn new(text: impl Bind<String>, font_size: f64, padding: Insets) -> Self {
        Self {
            buf: TextBuffer::new(text),
            font_size,
            padding,
            mask: None,
            read_only: false,
            plain: false,
            left_reserve: 0.0,
            right_reserve: 0.0,
            invalid: None,
            refocus: None,
            line_height: font_size * 1.25,
            char_x: vec![0.0],
            scroll_x: 0.0,
            bounds: Rect::ZERO,
            fresh_focus: false,
            drag_scroll: DragScroll::default(),
        }
    }

    pub fn cached_text(&self) -> &str {
        &self.buf.cached_text
    }

    fn policy(&self) -> EditPolicy {
        EditPolicy {
            editable: !self.read_only,
            concealed: self.mask.is_some(),
            multiline: false,
        }
    }

    pub fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.buf.update_reactive()
    }

    pub fn display_text(&self) -> String {
        match self.mask {
            Some(mask) => mask.to_string().repeat(self.buf.char_len()),
            None => match &self.buf.rules.mask {
                Some(mask) => mask.format(&self.buf.cached_text).0,
                None => self.buf.cached_text.clone(),
            },
        }
    }

    /// Recomputes the caret offsets. Call whenever text, mask or font changed.
    pub fn measure(&mut self, measure: impl Fn(&str) -> Size) {
        let display = self.display_text();
        self.char_x.clear();
        self.char_x.push(0.0);
        // Keep short runs intact for pair positioning. Prefix measurement
        // over the entire line costs quadratic work on a long paste. A bounded
        // run keeps shaping work linear and never splits a grapheme.
        let mut start = 0;
        let mut advance = 0.0;
        for (offset, cluster) in display.grapheme_indices(true) {
            let end = offset + cluster.len();
            if end - start > 32 && offset > start {
                start = offset;
                advance = *self.char_x.last().unwrap();
            }
            let x = advance + measure(&display[start..end]).width;
            self.char_x
                .extend(std::iter::repeat_n(x, cluster.chars().count()));
        }
        self.line_height = measure("Ag").height;
        // The caret moves over the raw characters only.
        if let Some(format) = &self.buf.rules.mask
            && self.mask.is_none()
        {
            let (_, at) = format.format(&self.buf.cached_text);
            let shown = std::mem::take(&mut self.char_x);
            self.char_x = at.into_iter().map(|i| shown[i]).collect();
        }
    }

    /// Horizontal extent of the visible text.
    fn view(&self, bounds: Rect) -> (f64, f64) {
        let x0 = bounds.x0 + self.padding.x0.max(self.left_reserve);
        let x1 = bounds.x1 - self.padding.x1.max(self.right_reserve);
        (x0, x1.max(x0 + 1.0))
    }

    pub fn arrange(&mut self, bounds: Rect) {
        self.bounds = bounds;
        self.clamp_scroll(bounds);
    }

    fn clamp_scroll(&mut self, bounds: Rect) {
        let (x0, x1) = self.view(bounds);
        let width = self.char_x.last().copied().unwrap_or(0.0) + 2.0;
        self.scroll_x = self.scroll_x.clamp(0.0, (width - (x1 - x0)).max(0.0));
    }

    fn x_of(&self, idx: usize) -> f64 {
        let last = self.char_x.len() - 1;
        self.char_x[idx.min(last)]
    }

    fn reveal_caret(&mut self, bounds: Rect) {
        let (x0, x1) = self.view(bounds);
        let x = self.x_of(self.buf.caret);
        if x < self.scroll_x {
            self.scroll_x = x;
        } else if x + 2.0 > self.scroll_x + (x1 - x0) {
            self.scroll_x = x + 2.0 - (x1 - x0);
        }
        self.clamp_scroll(bounds);
    }

    /// The caret position nearest to window coordinate `x`, and the char under it.
    fn hit(&self, x: f64, bounds: Rect) -> (usize, usize) {
        let x = x - self.view(bounds).0 + self.scroll_x;
        let over = self.char_x[1..].partition_point(|&end| end <= x);
        let nearest = self
            .char_x
            .windows(2)
            .position(|pair| x < (pair[0] + pair[1]) * 0.5)
            .unwrap_or(self.char_x.len() - 1);
        (nearest, over)
    }

    pub fn caret_rect(&self, bounds: Rect) -> Rect {
        let x = self.view(bounds).0 - self.scroll_x + self.x_of(self.buf.caret);
        let y = bounds.y0 + (bounds.height() - self.line_height) * 0.5;
        Rect::new(x, y + 1.0, x + 1.5, y + self.line_height - 1.0)
    }

    /// Paints the standard frame and the text.
    pub fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags, placeholder: &str) {
        if let Some(refocus) = &self.refocus {
            refocus.just_left.set(false);
        }
        let invalid = self.invalid.as_ref().is_some_and(|i| i.get());
        let quiet = self.read_only && !self.plain;
        crate::chrome::field_with(cx, bounds, state, invalid, quiet, |_| {});
        self.paint_text(cx, bounds, state, placeholder);
    }

    pub fn paint_text(
        &self,
        cx: &mut PaintCx<'_>,
        bounds: Rect,
        state: NodeFlags,
        placeholder: &str,
    ) {
        let theme = *cx.theme();
        let focused = state.contains(NodeFlags::FOCUSED);
        let (x0, x1) = self.view(bounds);
        let text_x = x0 - self.scroll_x;
        let text_y = bounds.y0 + (bounds.height() - self.line_height) * 0.5;
        // A little slack keeps glyph overhang and the caret at column 0 visible.
        let clip = Rect::new(
            x0 - 2.0,
            bounds.y0 + 2.0,
            x1 + 2.0,
            (bounds.y1 - 2.0).max(bounds.y0 + 2.0),
        );
        cx.with_clip(clip, |cx| {
            if focused && let Some((start, end)) = self.buf.selection_chars() {
                let (s0, s1) = (text_x + self.x_of(start), text_x + self.x_of(end));
                cx.fill_rect(
                    Rect::new(s0, text_y, s1, text_y + self.line_height),
                    theme.colors.focus_soft,
                );
            }
            let ink = if state.contains(NodeFlags::DISABLED) {
                theme.colors.disabled_text
            } else {
                theme.colors.text
            };
            let (text, x, color) = if self.buf.cached_text.is_empty() && !placeholder.is_empty() {
                (placeholder.to_owned(), x0, theme.colors.muted)
            } else {
                (self.display_text(), text_x, ink)
            };
            cx.draw_text(text, Point::new(x, text_y), self.font_size, color);
            if let Some((start, end)) = self.buf.preedit_chars() {
                let y = text_y + self.line_height - 1.0;
                cx.fill_rect(
                    Rect::new(
                        text_x + self.x_of(start),
                        y,
                        text_x + self.x_of(end),
                        y + 1.0,
                    ),
                    theme.colors.text,
                );
            }
            if focused {
                cx.fill_rect(self.caret_rect(bounds), theme.colors.text);
            }
        });
    }

    /// Shows the result of a command and says whether it consumed the event.
    pub fn finish(&mut self, cx: &mut Cx<'_>, bounds: Rect, outcome: Outcome) -> Propagation {
        match outcome {
            Outcome::Ignored => return Propagation::Continue,
            Outcome::Handled => {}
            Outcome::Moved => {
                self.reveal_caret(bounds);
                cx.request_paint();
            }
            Outcome::Edited => {
                let font_size = self.font_size;
                self.measure(|s| cx.measure_text(s, font_size));
                self.reveal_caret(bounds);
                cx.request_layout();
            }
        }
        Propagation::Stop
    }

    fn drag_to(&mut self, pos: Point, bounds: Rect) {
        let (idx, over) = self.hit(pos.x, bounds);
        self.buf.pointer_drag(idx, over, self.mask.is_some());
        self.reveal_caret(bounds);
        let (x0, x1) = self.view(bounds);
        let outside = pos.x < x0 || pos.x > x1;
        self.drag_scroll.set(outside.then_some(pos));
    }

    /// Keeps scrolling while a drag is held outside; see `Widget::tick`.
    pub fn tick(&mut self, now: Duration) -> (bool, bool) {
        let before = (self.buf.caret, self.scroll_x);
        if let Some(pos) = self.drag_scroll.due(now) {
            self.drag_to(pos, self.bounds);
            if before == (self.buf.caret, self.scroll_x) {
                self.drag_scroll.set(None);
            }
        }
        let changed = before != (self.buf.caret, self.scroll_x);
        (changed, self.drag_scroll.is_active())
    }

    pub fn handle_event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let policy = self.policy();
        let focused = state.contains(NodeFlags::FOCUSED);
        let fresh_focus = match event {
            Event::PointerMove { .. } | Event::PointerLeave => false,
            _ => std::mem::take(&mut self.fresh_focus),
        };
        match event {
            Event::FocusGained => {
                match self.refocus.as_ref().and_then(|r| r.back.take()) {
                    Some(to_end) => {
                        if to_end {
                            let end = self.buf.char_len();
                            self.buf.select(end, end);
                        }
                        self.reveal_caret(bounds);
                    }
                    None => {
                        self.fresh_focus = true;
                        self.buf.select_all();
                    }
                }
                cx.request_paint();
                Propagation::Continue
            }
            Event::FocusLost => {
                if let Some(refocus) = &self.refocus {
                    refocus.just_left.set(true);
                }
                self.buf.end_drag();
                self.drag_scroll.set(None);
                if self.buf.handle_ime(&ImeEvent::Disabled, policy) == Outcome::Edited {
                    self.finish(cx, bounds, Outcome::Edited);
                }
                // Like in a browser, an unfocused field shows the start of its text.
                self.scroll_x = 0.0;
                cx.request_paint();
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                let idx = self.hit(pos.x, bounds).0;
                if fresh_focus {
                    self.buf.select(idx, idx);
                }
                self.buf.prepare_context_menu(idx);
                self.buf.open_context_menu(cx, *pos, policy);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                click_count,
                modifiers,
            } => {
                let (idx, over) = self.hit(pos.x, bounds);
                let shift = modifiers.contains(sagui_core::event::Modifiers::SHIFT) && !fresh_focus;
                self.buf
                    .pointer_down(idx, over, *click_count, shift, policy.concealed);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if self.buf.is_dragging() => {
                let before = (self.buf.caret, self.buf.anchor, self.scroll_x);
                self.drag_to(*pos, bounds);
                if before != (self.buf.caret, self.buf.anchor, self.scroll_x)
                    || self.drag_scroll.is_active()
                {
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::PointerUp { .. } | Event::PointerCancel => {
                self.buf.end_drag();
                self.drag_scroll.set(None);
                Propagation::Continue
            }
            Event::TextInput(text) if focused => {
                let outcome = self.buf.insert_typed(text, policy);
                self.finish(cx, bounds, outcome)
            }
            Event::Ime(ime) if focused => {
                let outcome = self.buf.handle_ime(ime, policy);
                self.finish(cx, bounds, outcome)
            }
            Event::KeyDown { key, modifiers } if focused => {
                let Some(command) = command_for(*key, *modifiers) else {
                    return Propagation::Continue;
                };
                if command == EditCommand::ContextMenu {
                    let caret = self.caret_rect(bounds);
                    self.buf
                        .open_context_menu(cx, Point::new(caret.x0, caret.y1), policy);
                    return Propagation::Stop;
                }
                let target = match command {
                    EditCommand::Move(m) | EditCommand::Select(m) | EditCommand::Delete(m) => {
                        self.resolve(m, policy)
                    }
                    _ => None,
                };
                let outcome = self.buf.execute(cx, command, target, policy);
                self.finish(cx, bounds, outcome)
            }
            _ => Propagation::Continue,
        }
    }

    /// Vertical motions mean nothing on one line: they are left to whoever contains the
    /// field (suggestion lists, spinners).
    fn resolve(&self, motion: Motion, policy: EditPolicy) -> Option<usize> {
        match motion {
            Motion::LineStart => Some(0),
            Motion::LineEnd => Some(self.buf.char_len()),
            Motion::Up
            | Motion::Down
            | Motion::PageUp
            | Motion::PageDown
            | Motion::ParagraphBackward
            | Motion::ParagraphForward => None,
            _ => self.buf.text_motion(motion, policy),
        }
    }
}
