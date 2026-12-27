//! Shared text editing engine: [`TextBuffer`] (text, caret, selection, undo, IME, context
//! menu) used by every text widget, and [`SingleLineEditor`] on top of it for one-line ones.
//!
//! Widgets translate key presses with [`command_for`], resolve motions that depend on their
//! layout, and let [`TextBuffer::execute`] do the rest.

use crate::edit_command::{EditCommand, Motion, command_for};
use crate::mask::Mask;
use crate::menu::{MenuItem, localized_popup_menu};
use crate::text_area::TextAreaWidget;
use crate::text_boundary::{self as boundary, char_to_byte};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, ImeEvent, MouseButton, Propagation};
use sagui_core::geometry::{Insets, Point, Rect, Size};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::id::NodeId;
use sagui_core::id::SignalId;
use sagui_core::localization::Message;
use sagui_core::reactive::{self, Bind, Binding, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::TextInputState;
use sagui_core::tree::{Cx, NodeFlags};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

const MAX_UNDO: usize = 200;

/// What a finger does in text.
pub(crate) struct Fingers {
    open: fn(&TextBuffer, &mut Cx<'_>, Rect, EditPolicy),
    hold: fn(&mut TextBuffer, usize, usize, bool),
    move_end: fn(&mut TextBuffer, bool, usize),
    on_line: fn(&mut SingleLineEditor, &mut Cx<'_>, &Event, Rect) -> Propagation,
    line_ends: fn(&SingleLineEditor, Rect) -> Option<[Option<Rect>; 2]>,
    pub on_area: fn(&mut TextAreaWidget, &mut Cx<'_>, &Event, Rect) -> Propagation,
    pub area_ends: fn(&TextAreaWidget, Rect) -> [Option<Rect>; 2],
}

pub(crate) fn fingers() -> Option<&'static Fingers> {
    TOOLS.get()
}

static FINGERS: Fingers = Fingers {
    open: TextBuffer::open_tools_now,
    hold: TextBuffer::hold_now,
    move_end: TextBuffer::move_end_now,
    on_line: SingleLineEditor::finger_event,
    line_ends: SingleLineEditor::selection_ends_now,
    on_area: TextAreaWidget::finger_event,
    area_ends: TextAreaWidget::selection_ends,
};

thread_local! {
    static TOOLS: Cell<Option<&'static Fingers>> = const { Cell::new(None) };
}

/// Lets a finger select text, with a bar for Cut, Copy and Paste. For what starts
/// an application on a touch screen, next to
/// [`UiTree::use_touch_screen`](sagui_core::tree::UiTree::use_touch_screen). Other
/// programs do not link it.
pub fn use_text_tools() {
    TOOLS.set(Some(&FINGERS));
}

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

impl Outcome {
    /// At least a change of what is shown.
    fn or_moved(self) -> Self {
        if self == Self::Edited {
            self
        } else {
            Self::Moved
        }
    }
}

/// One step of the history: `removed` became `inserted` at byte `at`.
#[derive(Debug)]
struct Change {
    at: usize,
    removed: String,
    inserted: String,
    /// Caret and anchor to go back to: those before the edit while it can be undone,
    /// those left by the user while it can be redone.
    selection: (usize, usize),
}

impl Change {
    /// Adds a later edit, `removed` to `inserted` at `at` of `text` (the text before
    /// that edit), so that both undo together.
    fn join(&mut self, text: &str, at: usize, removed: &str, inserted: &str) {
        let end = self.at + self.inserted.len();
        if at == end && removed.is_empty() {
            return self.inserted.push_str(inserted);
        }
        let (from, to) = (self.at.min(at), end.max(at + removed.len()));
        self.removed = [&text[from..self.at], &self.removed, &text[end.min(to)..to]].concat();
        self.inserted = [&text[from..at], inserted, &text[at + removed.len()..to]].concat();
        self.at = from;
    }
}

/// The part of the text that changed since a widget last looked, in bytes: what was
/// `start..old_end` then is `start..new_end` now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Damage {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
}

impl Damage {
    /// Adds the replacement of `from..to` (in the text as it is now) with `len` bytes.
    fn add(damage: Option<Self>, from: usize, to: usize, len: usize) -> Self {
        let Some(old) = damage else {
            return Self {
                start: from,
                old_end: to,
                new_end: from + len,
            };
        };
        let end = old.new_end.max(to);
        Self {
            start: old.start.min(from),
            old_end: old.old_end + (end - old.new_end),
            new_end: end - (to - from) + len,
        }
    }
}

/// The smallest replacement that turns `old` into `new`: `(start, end)` in `old`, and
/// what goes there.
fn difference<'a>(old: &str, new: &'a str) -> (usize, usize, &'a str) {
    let same = |a: &u8, b: &u8| a == b;
    let pairs = old.bytes().zip(new.bytes());
    let mut head = pairs.take_while(|(a, b)| same(a, b)).count();
    while !old.is_char_boundary(head) || !new.is_char_boundary(head) {
        head -= 1;
    }
    let pairs = old[head..].bytes().rev().zip(new[head..].bytes().rev());
    let mut tail = pairs.take_while(|(a, b)| same(a, b)).count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    (head, old.len() - tail, &new[head..new.len() - tail])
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
    before: Change,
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
    pub accept: Option<RcFn<dyn Fn(char) -> bool>>,
    /// In grapheme clusters.
    pub max_length: Option<usize>,
    /// The text is the raw value of this format.
    pub mask: Option<Mask>,
}

impl Rules {
    fn any(&self) -> bool {
        self.accept.is_some() || self.max_length.is_some() || self.mask.is_some()
    }

    /// What of `with` may go between `head` and `tail`, replacing `old`. `cut` says
    /// whether `max_length` shortens it.
    fn shape(&self, head: &str, old: &str, tail: &str, with: &str, cut: bool) -> String {
        let mut with = match &self.mask {
            Some(mask) => mask.extract(with, head.chars().count()),
            None => with.to_owned(),
        };
        if let Some(accept) = &self.accept {
            with.retain(|c| accept(c));
        }
        let slots = self.mask.as_ref().map(Mask::slots);
        let max_length = self.max_length.filter(|_| cut);
        if let Some(max) = max_length.into_iter().chain(slots).min() {
            // No cluster spans a line break, so only the edited lines are joined.
            let from = head.rfind('\n').map_or(0, |i| i + 1);
            let to = tail.find('\n').unwrap_or(tail.len());
            let count = |text: &str| text.graphemes(true).count();
            let around = count(&head[..from]) + count(&tail[to..]);
            let length =
                |middle: &str| around + count(&[&head[from..], middle, &tail[..to]].concat());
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
    Redo,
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

/// What the requests of a [`TextHandle`](crate::TextHandle) did that the widget shows.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TextEffect {
    pub changed: bool,
    /// Scroll to the caret.
    pub reveal: bool,
    pub scroll: Option<TextScroll>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum TextScroll {
    /// This logical line to the top.
    Line(usize),
    /// As little as shows this char.
    Char(usize),
}

/// The handle of a box, as the box sees it. A trait object, so that an application
/// without a handle does not link it.
pub(crate) trait TextLink {
    /// Carries out the waiting requests, and says what to wake up for.
    fn run(
        &mut self,
        buf: &mut TextBuffer,
        policy: EditPolicy,
    ) -> (TextEffect, FxHashSet<SignalId>);
    /// Makes the selection and the history readable.
    fn publish(&mut self, buf: &TextBuffer, editable: bool);
}

/// Reactive text with caret, selection, bounded undo/redo, IME composition and context menu.
pub(crate) struct TextBuffer {
    text: Binding<String>,
    pub cached_text: String,
    pub caret: usize,
    pub anchor: usize,
    undo_stack: Vec<Change>,
    redo_stack: Vec<Change>,
    damage: Option<Damage>,
    /// The application wrote the text since a widget last looked.
    pub written: bool,
    last_edit: Option<EditKind>,
    preedit: Option<Preedit>,
    /// The characters an on-screen keyboard is composing. They are part of the text.
    underline: Option<(usize, usize)>,
    drag: Option<Drag>,
    menu: MenuQueue,
    pub rules: Rules,
    pub link: Option<Box<dyn TextLink>>,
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
            damage: None,
            written: false,
            last_edit: None,
            preedit: None,
            underline: None,
            drag: None,
            menu: MenuQueue {
                edits: Rc::default(),
                changed: RwSignal::new(0),
            },
            rules: Rules::default(),
            link: None,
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

    pub fn selection_or_caret(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn preedit_chars(&self) -> Option<(usize, usize)> {
        self.preedit
            .as_ref()
            .map(|p| (p.start, p.end))
            .or(self.underline)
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

    /// What changed since the last call, `None` if nothing did.
    pub fn take_damage(&mut self) -> Option<Damage> {
        self.damage.take()
    }

    /// Every change of the text goes through here.
    fn splice(&mut self, from: usize, to: usize, with: &str) {
        self.underline = None;
        self.damage = Some(Damage::add(self.damage, from, to, with.len()));
        self.cached_text.replace_range(from..to, with);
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
                .shape(&text[..b0], &text[b0..b1], &text[b1..], with, true);
            // Rejected input does not delete the selection.
            if shaped.is_empty() {
                return Outcome::Handled;
            }
            &shaped
        };
        self.apply(kind, start, (b0, b1), with);
        Outcome::Edited
    }

    /// Makes the change that the rules already allowed.
    fn apply(&mut self, kind: EditKind, start: usize, (b0, b1): (usize, usize), with: &str) {
        let starts_word = || {
            self.cached_text[..b0].ends_with(char::is_whitespace)
                && !with.starts_with(char::is_whitespace)
        };
        let joins = kind != EditKind::Other
            && self.last_edit == Some(kind)
            && self.caret == self.anchor
            && !(kind == EditKind::Typing && starts_word());
        let selection = (self.caret, self.anchor);
        // Deleting a selection is a step of its own.
        self.last_edit = Some(kind)
            .filter(|&k| k == EditKind::Typing || self.caret == self.anchor)
            .filter(|&k| k != EditKind::Other);
        let mut caret = start + with.chars().count();
        let conformed;
        let (b0, b1, with) = match &self.rules.mask {
            // Characters that moved to a slot they do not fit are dropped.
            Some(mask) => {
                let mut full = self.cached_text.clone();
                full.replace_range(b0..b1, with);
                caret = mask.conform(&full[..b0 + with.len()]).chars().count();
                conformed = mask.conform(&full);
                difference(&self.cached_text, &conformed)
            }
            None => (b0, b1, with),
        };
        let removed = &self.cached_text[b0..b1];
        match self.undo_stack.last_mut() {
            Some(last) if joins => last.join(&self.cached_text, b0, removed, with),
            _ => {
                if self.undo_stack.len() >= MAX_UNDO {
                    self.undo_stack.remove(0);
                }
                self.undo_stack.push(Change {
                    at: b0,
                    removed: removed.to_owned(),
                    inserted: with.to_owned(),
                    selection,
                });
            }
        }
        self.redo_stack.clear();
        self.splice(b0, b1, with);
        self.caret = caret;
        self.anchor = caret;
        self.publish();
    }

    pub fn run_link(&mut self, policy: EditPolicy) -> (TextEffect, FxHashSet<SignalId>) {
        let Some(mut link) = self.link.take() else {
            return Default::default();
        };
        let result = link.run(self, policy);
        link.publish(self, policy.editable);
        self.link = Some(link);
        result
    }

    pub fn publish_link(&mut self, editable: bool) {
        if let Some(mut link) = self.link.take() {
            link.publish(self, editable);
            self.link = Some(link);
        }
    }

    /// Whether there is something to undo and to redo.
    pub fn history(&self) -> (bool, bool) {
        (!self.undo_stack.is_empty(), !self.redo_stack.is_empty())
    }

    /// Drops text that is still being composed.
    pub fn end_composition(&mut self) {
        if self.cancel_preedit() {
            self.publish();
        }
    }

    /// Replaces `start..end` for the application, as one undoable step. `cut` says whether
    /// `max_length` shortens `with`. Returns the length of what went in, `None` if the
    /// rules refused it. A change that leaves the text as it was is not recorded.
    pub fn edit(
        &mut self,
        policy: EditPolicy,
        (start, end): (usize, usize),
        with: &str,
        cut: bool,
    ) -> Option<usize> {
        let with = policy.filter(with);
        let b0 = char_to_byte(&self.cached_text, start);
        let b1 = char_to_byte(&self.cached_text, end);
        let text = &self.cached_text;
        let with = if with.is_empty() || !self.rules.any() {
            with
        } else {
            let shaped = self
                .rules
                .shape(&text[..b0], &text[b0..b1], &text[b1..], &with, cut);
            if shaped.is_empty() {
                return None;
            }
            shaped
        };
        let len = with.chars().count();
        match &self.rules.mask {
            Some(mask) => {
                let mut full = text.clone();
                full.replace_range(b0..b1, &with);
                if mask.conform(&full) != *text {
                    self.apply(EditKind::Other, start, (b0, b1), &with);
                }
            }
            // Only what differs is stored and laid out again.
            None => {
                let (from, to, new) = difference(&text[b0..b1], &with);
                if from != to || !new.is_empty() {
                    let at = start + text[b0..b0 + from].chars().count();
                    self.apply(EditKind::Other, at, (b0 + from, b0 + to), new);
                }
            }
        }
        Some(len)
    }

    /// Replaces `start..end` as one undoable step with all of `with`, filtered as pasted
    /// text is, or changes nothing if it does not fit. Returns whether it did.
    pub fn insert_whole(
        &mut self,
        policy: EditPolicy,
        (start, end): (usize, usize),
        with: &str,
    ) -> bool {
        let mut with = policy.filter(with);
        let b0 = char_to_byte(&self.cached_text, start);
        let b1 = char_to_byte(&self.cached_text, end);
        let text = &self.cached_text;
        if self.rules.any() {
            let shape = |cut| {
                self.rules
                    .shape(&text[..b0], &text[b0..b1], &text[b1..], &with, cut)
            };
            let kept = shape(false);
            if kept != shape(true) {
                return false;
            }
            with = kept;
        }
        if let Some(mask) = &self.rules.mask {
            let mut full = text.clone();
            full.replace_range(b0..b1, &with);
            if mask.conform(&full) != full {
                return false;
            }
        }
        if with.is_empty() && start == end {
            return false;
        }
        self.apply(EditKind::Other, start, (b0, b1), &with);
        true
    }

    /// Replaces the selection with typed text.
    pub fn insert_typed(&mut self, text: &str, policy: EditPolicy) -> Outcome {
        let text = policy.filter(text);
        if !policy.editable || text.is_empty() {
            return Outcome::Handled;
        }
        let composed = self.cancel_preedit();
        let kind = if text.contains('\n') {
            EditKind::Other
        } else {
            EditKind::Typing
        };
        let outcome = self.replace(kind, self.selection_or_caret(), &text);
        self.settle(composed, outcome)
    }

    /// The text and the selection for [`Widget::text_input_state`](sagui_core::tree::Widget::text_input_state).
    pub fn input_state(&self) -> TextInputState<'_> {
        TextInputState {
            text: &self.cached_text,
            selection: (
                char_to_byte(&self.cached_text, self.anchor),
                char_to_byte(&self.cached_text, self.caret),
            ),
        }
    }

    /// An on-screen keyboard's edit, [`Event::ReplaceText`](sagui_core::event::Event::ReplaceText).
    /// The rules of typing apply, and if they change the edit, the caret stays where
    /// they put it.
    pub fn replace_text(
        &mut self,
        policy: EditPolicy,
        range: &Range<usize>,
        text: &str,
        (anchor, caret): (usize, usize),
        composing: Option<&Range<usize>>,
    ) -> Outcome {
        if !policy.editable {
            return Outcome::Handled;
        }
        // The host's ranges are over a text that holds what is being composed,
        // so that becomes text like any other, undone with what follows.
        let composed = self.preedit.take();
        let held = composed.as_ref().map(|_| self.cached_text.clone());
        if composed.is_some() {
            self.last_edit = None;
        }
        let underlined = self.underline.take().is_some();
        let chars =
            |text: &str, byte: usize| text.char_indices().take_while(|(at, _)| *at < byte).count();
        let with = policy.filter(text);
        let start = chars(&self.cached_text, range.start);
        let end = chars(&self.cached_text, range.end).max(start);
        let mut expected = self.cached_text.clone();
        expected.replace_range(
            char_to_byte(&expected, start)..char_to_byte(&expected, end),
            &with,
        );
        let mut outcome = Outcome::Handled;
        if start != end || !with.is_empty() {
            let kind = if start == end && !with.contains('\n') {
                EditKind::Typing
            } else if with.is_empty() && end - start == 1 {
                EditKind::Backspace
            } else {
                EditKind::Other
            };
            outcome = self.replace(kind, (start, end), &with);
        }
        if self.cached_text == expected {
            let selection = (chars(&expected, anchor), chars(&expected, caret));
            if selection != (self.anchor, self.caret) {
                self.select(selection.0, selection.1);
                outcome = outcome.or_moved();
            }
            self.underline = composing
                .map(|c| (chars(&expected, c.start), chars(&expected, c.end)))
                .filter(|(from, to)| from < to);
        }
        if underlined || self.underline.is_some() {
            outcome = outcome.or_moved();
        }
        if let (Some(composed), Some(mut original)) = (composed, held) {
            if outcome == Outcome::Edited {
                self.undo_stack.pop();
            }
            let before = composed.before;
            original.replace_range(
                before.at..before.at + before.inserted.len(),
                &before.removed,
            );
            let (from, to, new) = difference(&original, &self.cached_text);
            if from != to || !new.is_empty() {
                let step = Change {
                    at: from,
                    removed: original[from..to].to_owned(),
                    inserted: new.to_owned(),
                    selection: before.selection,
                };
                self.undo_stack.push(step);
                self.redo_stack.clear();
            }
            self.last_edit = None;
        }
        outcome
    }

    /// Replaces the whole text as one undoable step (clear button, assistive technology).
    pub fn replace_all(&mut self, text: &str) -> Outcome {
        let composed = self.cancel_preedit();
        let outcome = self.replace(EditKind::Other, (0, self.char_len()), text);
        self.settle(composed, outcome)
    }

    /// An edit refused after a composition was dropped, as over `max_length`,
    /// leaves the model with the composed text until it is written again.
    fn settle(&mut self, composed: bool, outcome: Outcome) -> Outcome {
        if composed && outcome != Outcome::Edited {
            self.publish();
            return Outcome::Edited;
        }
        outcome
    }

    #[cfg(test)]
    pub fn replace_all_range(&mut self, range: (usize, usize), with: &str) {
        self.replace(EditKind::Other, range, with);
    }

    /// Loads unrelated text, forgetting the undo history.
    pub fn load(&mut self, text: String) {
        self.splice(0, self.cached_text.len(), &text);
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

    pub fn undo(&mut self) -> Outcome {
        self.travel(false)
    }

    pub fn redo(&mut self) -> Outcome {
        self.travel(true)
    }

    fn travel(&mut self, forward: bool) -> Outcome {
        let change = if forward {
            self.redo_stack.pop()
        } else {
            self.undo_stack.pop()
        };
        let Some(mut change) = change else {
            return Outcome::Handled;
        };
        let (out, into) = if forward {
            (&change.removed, &change.inserted)
        } else {
            (&change.inserted, &change.removed)
        };
        self.splice(change.at, change.at + out.len(), into);
        let here = (self.caret, self.anchor);
        (self.caret, self.anchor) = std::mem::replace(&mut change.selection, here);
        self.last_edit = None;
        if forward {
            self.undo_stack.push(change);
        } else {
            self.redo_stack.push(change);
        }
        self.publish();
        Outcome::Edited
    }

    /// Picks up outside writes to the text and edits requested by the context menu.
    /// Returns whether anything changed.
    pub fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        // Only a text written by the application is copied.
        let (next, deps) = reactive::track_reads(|| {
            self.menu.changed.get();
            self.text
                .with(|text| (*text != self.cached_text).then(|| text.clone()))
        });
        let mut changed = next.is_some();
        if let Some(next) = next {
            // Like in a browser, text set by the application starts a new history: undo must
            // not bring back the contents of another document.
            let (from, to, new) = difference(&self.cached_text, &next);
            self.splice(from, to, new);
            self.written = true;
            self.forget_history();
            self.clamp_indices();
        }
        let edits = std::mem::take(&mut *self.menu.edits.borrow_mut());
        for edit in edits {
            let composed = self.cancel_preedit();
            match edit {
                MenuEdit::Undo => {
                    self.undo();
                }
                MenuEdit::Redo => {
                    self.redo();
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
            // Also when the edit did nothing, so the model is not left with it.
            if composed {
                self.publish();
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
                let text = policy.filter(&cx.clipboard_paste().unwrap_or_default());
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
        let Some(Preedit { before, .. }) = self.preedit.take() else {
            return false;
        };
        self.splice(
            before.at,
            before.at + before.inserted.len(),
            &before.removed,
        );
        (self.caret, self.anchor) = before.selection;
        self.last_edit = None;
        true
    }

    pub fn handle_ime(&mut self, event: &ImeEvent, policy: EditPolicy) -> Outcome {
        if !policy.editable {
            return Outcome::Ignored;
        }
        // handles every ImeEvent
        match event {
            ImeEvent::Enabled => Outcome::Ignored,
            ImeEvent::Commit(text) => self.insert_typed(text, policy),
            ImeEvent::Preedit { text, cursor } if !text.is_empty() && self.preedit_allowed() => {
                self.cancel_preedit();
                let (start, end) = self.selection_or_caret();
                let b0 = char_to_byte(&self.cached_text, start);
                let b1 = char_to_byte(&self.cached_text, end);
                let before = Change {
                    at: b0,
                    removed: self.cached_text[b0..b1].to_owned(),
                    inserted: text.clone(),
                    selection: (self.caret, self.anchor),
                };
                self.splice(b0, b1, text);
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
                } else if self.underline.take().is_some() {
                    Outcome::Moved
                } else {
                    Outcome::Ignored
                }
            }
            _ => {
                debug_assert!(false, "a new ImeEvent is not handled here");
                Outcome::Ignored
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

    /// A finger rests on char `over`: selects the word there, or the nearest one when it
    /// is on a space or past the end.
    pub fn hold(&mut self, idx: usize, over: usize, concealed: bool) {
        if let Some(fingers) = TOOLS.get() {
            (fingers.hold)(self, idx, over, concealed);
        }
    }

    fn hold_now(&mut self, idx: usize, over: usize, concealed: bool) {
        let chars: Vec<char> = self.cached_text.chars().collect();
        let is_word = |i: usize| chars.get(i).is_some_and(|c| !c.is_whitespace());
        let near = [Some(over), over.checked_sub(1), Some(over + 1)];
        let over = near
            .into_iter()
            .flatten()
            .find(|&i| is_word(i))
            .unwrap_or(over);
        self.pointer_down(idx, over, 2, false, concealed);
        // A double click takes the space after the word as well, a finger does not.
        let (start, mut end) = self.selection_or_caret();
        while !concealed && end > start + 1 && !is_word(end - 1) {
            end -= 1;
        }
        if let Some(drag) = &mut self.drag {
            drag.origin = (start, end);
        }
        self.select(start, end);
    }

    /// A finger moved the handle at the start or `end` of the selection to `idx`. The
    /// ends do not cross. With nothing selected the caret goes there.
    pub fn move_end(&mut self, end: bool, idx: usize) {
        if let Some(fingers) = TOOLS.get() {
            (fingers.move_end)(self, end, idx);
        }
    }

    fn move_end_now(&mut self, end: bool, idx: usize) {
        if self.preedit.is_some() {
            return;
        }
        let idx = boundary::snap_to_grapheme(&self.cached_text, idx);
        match (self.selection_chars(), end) {
            (None, _) => self.select(idx, idx),
            (Some((start, _)), true) => {
                let least = boundary::next_grapheme(&self.cached_text, start);
                self.select(start, idx.max(least));
            }
            (Some((_, last)), false) => {
                let most = boundary::prev_grapheme(&self.cached_text, last);
                self.select(last, idx.min(most));
            }
        }
    }

    /// The bar over text selected with a finger.
    pub fn open_tools(&self, cx: &mut Cx<'_>, area: Rect, policy: EditPolicy) {
        if let Some(fingers) = TOOLS.get() {
            (fingers.open)(self, cx, area, policy);
        }
    }

    fn open_tools_now(&self, cx: &mut Cx<'_>, area: Rect, policy: EditPolicy) {
        let mut tools: Vec<crate::text_tools::Tool> = Vec::new();
        if let Some(selected) = self.selected_text().filter(|_| !policy.concealed) {
            if policy.editable {
                let (text, menu) = (selected.clone(), self.menu.clone());
                tools.push((
                    Message::Cut,
                    BoxFn::new(Box::new(move |cx| {
                        cx.clipboard_set(&text);
                        menu.push(MenuEdit::DeleteSelection);
                    })),
                ));
            }
            tools.push((
                Message::Copy,
                BoxFn::new(Box::new(move |cx| cx.clipboard_set(&selected))),
            ));
        }
        if policy.editable {
            let menu = self.menu.clone();
            tools.push((
                Message::Paste,
                BoxFn::new(Box::new(move |cx| {
                    let text = policy.filter(&cx.clipboard_paste().unwrap_or_default());
                    if !text.is_empty() {
                        menu.push(MenuEdit::Paste(text));
                    }
                })),
            ));
        }
        let all = (0, self.char_len());
        if all.1 > 0 && self.selection_or_caret() != all {
            let menu = self.menu.clone();
            tools.push((
                Message::SelectAll,
                BoxFn::new(Box::new(move |_| menu.push(MenuEdit::SelectAll))),
            ));
        }
        crate::text_tools::open(cx, area, tools);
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
        let action = |enabled: bool, run: BoxFn<dyn Fn(&mut Cx<'_>)>| {
            if enabled {
                MenuItem::action("", move |cx| run(cx))
            } else {
                MenuItem::disabled("")
            }
        };
        let edit = |edit: MenuEdit| -> BoxFn<dyn Fn(&mut Cx<'_>)> {
            let menu = self.menu.clone();
            BoxFn::new(Box::new(move |_| menu.push(edit.clone())))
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
            let text = policy.filter(&cx.clipboard_paste().unwrap_or_default());
            if !text.is_empty() {
                menu.push(MenuEdit::Paste(text));
            }
        });
        let editable = policy.editable;
        let can_undo = editable && !self.undo_stack.is_empty();
        let can_redo = editable && !self.redo_stack.is_empty();
        let items = vec![
            (Some(Message::Undo), action(can_undo, edit(MenuEdit::Undo))),
            (Some(Message::Redo), action(can_redo, edit(MenuEdit::Redo))),
            (None, MenuItem::separator()),
            (
                Some(Message::Cut),
                action(editable && copyable, BoxFn::new(cut)),
            ),
            (Some(Message::Copy), action(copyable, BoxFn::new(copy))),
            (Some(Message::Paste), action(editable, BoxFn::new(paste))),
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
    /// Set by the `.style(...)` of a text box or number field.
    pub restyle: crate::textbox::InputRestyle,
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
            restyle: None,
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

    /// `None` while read-only: such a field takes no keyboard.
    pub fn input_state(&self) -> Option<TextInputState<'_>> {
        (!self.read_only).then(|| self.buf.input_state())
    }

    pub fn policy(&self) -> EditPolicy {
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
        self.reveal(self.buf.caret, bounds);
    }

    /// Where the handle of the box asked to scroll.
    pub fn scroll_as_asked(&mut self, effect: TextEffect, bounds: Rect) {
        if effect.reveal {
            self.reveal_caret(bounds);
        }
        match effect.scroll {
            Some(TextScroll::Line(_)) => self.scroll_x = 0.0,
            Some(TextScroll::Char(idx)) => self.reveal(idx, bounds),
            None => {}
        }
    }

    fn reveal(&mut self, idx: usize, bounds: Rect) {
        let (x0, x1) = self.view(bounds);
        let x = self.x_of(idx);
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

    fn finger_event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect) -> Propagation {
        let policy = self.policy();
        match *event {
            Event::LongPress { pos } => {
                let (idx, over) = self.hit(pos.x, bounds);
                self.buf.hold(idx, over, policy.concealed);
            }
            Event::MoveSelection { end, pos } => {
                self.buf.move_end(end, self.hit(pos.x, bounds).0);
                self.reveal_caret(bounds);
            }
            Event::TextTools { area } => self.buf.open_tools(cx, area, policy),
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }

    /// For `Widget::touch_info`.
    pub fn selection_ends(&self, bounds: Rect) -> Option<[Option<Rect>; 2]> {
        TOOLS
            .get()
            .and_then(|fingers| (fingers.line_ends)(self, bounds))
    }

    fn selection_ends_now(&self, bounds: Rect) -> Option<[Option<Rect>; 2]> {
        let (x0, x1) = self.view(bounds);
        let (start, end) = self.buf.selection_or_caret();
        Some([start, end].map(|idx| {
            let caret = self.caret_at(idx, bounds);
            (caret.x0 >= x0 - 2.0 && caret.x0 <= x1 + 2.0).then_some(caret)
        }))
    }

    pub fn caret_rect(&self, bounds: Rect) -> Rect {
        self.caret_at(self.buf.caret, bounds)
    }

    fn caret_at(&self, idx: usize, bounds: Rect) -> Rect {
        let x = self.view(bounds).0 - self.scroll_x + self.x_of(idx);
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
        let restyle = &self.restyle;
        crate::chrome::field_with(cx, bounds, state, invalid, quiet, restyle, |_, _| {});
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
        let propagation = self.on_event(cx, event, bounds, state);
        self.buf.publish_link(!self.read_only);
        propagation
    }

    fn on_event(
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
            Event::LongPress { .. } | Event::MoveSelection { .. } | Event::TextTools { .. } => {
                TOOLS.get().map_or(Propagation::Continue, |fingers| {
                    (fingers.on_line)(self, cx, event, bounds)
                })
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
            Event::ReplaceText {
                range,
                text,
                selection,
                composing,
            } if focused => {
                let outcome =
                    self.buf
                        .replace_text(policy, range, text, *selection, composing.as_ref());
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sagui_core::reactive::signal;

    /// A small deterministic generator: the same edits on every run.
    pub(crate) struct Random(pub u64);

    impl Random {
        pub fn below(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((self.0 >> 33) as usize) % n.max(1)
        }
    }

    const PIECES: [&str; 16] = [
        "a",
        "word",
        " ",
        "\t",
        "漢字",
        "😀",
        "e\u{301}",
        "\n",
        "x y\nz",
        "<!--",
        "-->",
        "<a b=\"",
        "\"",
        ">",
        "{{v}}",
        "👨\u{200d}👩",
    ];

    const POLICY: EditPolicy = EditPolicy {
        editable: true,
        concealed: false,
        multiline: true,
    };

    type State = (String, usize, usize);

    fn state(buf: &TextBuffer) -> State {
        (buf.cached_text.clone(), buf.caret, buf.anchor)
    }

    /// The history as it was first written: a copy of everything per step.
    #[derive(Default)]
    struct Model {
        undo: Vec<State>,
        redo: Vec<State>,
        last: Option<EditKind>,
    }

    impl Model {
        /// Records an edit of `start..end` into `with`, made on `before`.
        fn edit(&mut self, before: State, kind: EditKind, start: usize, with: &str) {
            let (text, caret, anchor) = &before;
            let head = &text[..char_to_byte(text, start)];
            let starts_word =
                head.ends_with(char::is_whitespace) && !with.starts_with(char::is_whitespace);
            let joins = kind != EditKind::Other
                && self.last == Some(kind)
                && caret == anchor
                && !(kind == EditKind::Typing && starts_word);
            self.last = Some(kind)
                .filter(|&k| k == EditKind::Typing || caret == anchor)
                .filter(|&k| k != EditKind::Other);
            if !joins {
                if self.undo.len() >= MAX_UNDO {
                    self.undo.remove(0);
                }
                self.undo.push(before);
            }
            self.redo.clear();
        }
    }

    /// One random thing a user or the application does, mirrored in the model.
    fn act(buf: &mut TextBuffer, model: &mut Model, random: &mut Random) {
        let before = state(buf);
        let len = buf.char_len();
        let selection = buf.selection_or_caret();
        let edit = |buf: &mut TextBuffer, model: &mut Model, kind, range: (usize, usize), with| {
            let with: &str = with;
            if range.0 != range.1 || !with.is_empty() {
                model.edit(before.clone(), kind, range.0, with);
                buf.replace(kind, range, with);
            }
        };
        match random.below(12) {
            0 => {
                let caret = random.below(len + 1);
                let anchor = if random.below(3) == 0 {
                    random.below(len + 1)
                } else {
                    caret
                };
                buf.select(anchor, caret);
                model.last = None;
            }
            1..=3 => {
                let piece = PIECES[random.below(PIECES.len())];
                let kind = if piece.contains('\n') {
                    EditKind::Other
                } else {
                    EditKind::Typing
                };
                edit(buf, model, kind, selection, piece);
            }
            4 if buf.selection_chars().is_none() => {
                let start = boundary::backspace_start(&buf.cached_text, buf.caret);
                edit(buf, model, EditKind::Backspace, (start, buf.caret), "");
            }
            5 if buf.selection_chars().is_none() => {
                let end = boundary::next_grapheme(&buf.cached_text, buf.caret);
                edit(buf, model, EditKind::Delete, (buf.caret, end), "");
            }
            4 | 5 => edit(buf, model, EditKind::Other, selection, ""),
            6 => edit(buf, model, EditKind::Other, (0, len), "new\n\ttext"),
            7 => {
                if let Some(to) = model.undo.pop() {
                    model.redo.push(before.clone());
                    model.last = None;
                    assert_eq!(buf.undo(), Outcome::Edited);
                    assert_eq!(state(buf), to, "undo");
                } else {
                    assert_eq!(buf.undo(), Outcome::Handled);
                }
            }
            8 => {
                if let Some(to) = model.redo.pop() {
                    model.undo.push(before.clone());
                    model.last = None;
                    assert_eq!(buf.redo(), Outcome::Edited);
                    assert_eq!(state(buf), to, "redo");
                } else {
                    assert_eq!(buf.redo(), Outcome::Handled);
                }
            }
            9 => {
                // Composing, then given up: nothing changed.
                let compose = |text: &str| ImeEvent::Preedit {
                    text: text.to_owned(),
                    cursor: None,
                };
                buf.handle_ime(&compose("に"), POLICY);
                buf.handle_ime(&compose("にほ"), POLICY);
                buf.handle_ime(&ImeEvent::Disabled, POLICY);
                assert_eq!(state(buf), before, "composition");
                model.last = None;
            }
            10 if random.below(4) == 0 => {
                let mut text = before.0.clone();
                text.push_str("\nappended 漢");
                buf.text.set(text);
                buf.update_reactive();
                *model = Model::default();
            }
            _ => {}
        }
    }

    #[test]
    fn random_edits_undo_and_redo_match_full_copies() {
        for seed in 0..300 {
            let mut random = Random(seed);
            let mut buf = TextBuffer::new(signal(String::from("one two\n\tthree")));
            buf.update_reactive();
            let mut model = Model::default();
            for _ in 0..400 {
                act(&mut buf, &mut model, &mut random);
                assert_eq!(buf.undo_stack.len(), model.undo.len(), "seed {seed}");
                assert_eq!(buf.text.with(String::clone), buf.cached_text, "seed {seed}");
            }
            // Everything can be taken back, step by step.
            while let Some(to) = model.undo.pop() {
                buf.undo();
                assert_eq!(state(&buf), to, "seed {seed}");
            }
        }
    }

    #[test]
    fn masked_text_undoes_to_what_it_was() {
        let mut buf = TextBuffer::new(signal(String::new()));
        buf.rules.mask = Some(Mask::new("AA-00-AA"));
        buf.update_reactive();
        let mut random = Random(7);
        let mut states = vec![state(&buf)];
        for _ in 0..500 {
            let at = random.below(buf.char_len() + 1);
            buf.select(at, at);
            let typed = ["a", "1", "b2", "cd34"][random.below(4)];
            let before = state(&buf);
            let steps = buf.undo_stack.len();
            buf.replace(EditKind::Other, (at, at), typed);
            if buf.undo_stack.len() > steps {
                states.push(before.clone());
                let after = state(&buf);
                buf.undo();
                assert_eq!(state(&buf), before);
                buf.redo();
                assert_eq!(state(&buf), after);
            }
            if buf.char_len() > 4 {
                buf.replace(EditKind::Other, (0, 3), "");
            }
        }
    }

    #[test]
    fn steps_store_the_change_and_not_the_text() {
        let mut buf = TextBuffer::new(signal("0123456789".repeat(10_000)));
        buf.update_reactive();
        buf.select(500, 500);
        for _ in 0..50 {
            buf.insert_typed("a", POLICY);
            buf.replace(EditKind::Backspace, (buf.caret - 1, buf.caret), "");
        }
        let held: usize = buf
            .undo_stack
            .iter()
            .map(|c| c.removed.len() + c.inserted.len())
            .sum();
        assert!(held <= 100, "{held} bytes held");
    }
}
