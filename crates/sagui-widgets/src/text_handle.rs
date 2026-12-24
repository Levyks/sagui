//! [`TextHandle`]: what an application does to a text box from outside, and reads from it.
//!
//! Nothing here is reachable from a box without a handle: the only way in is the trait
//! object that the `text_handle` modifier creates.

use crate::text_boundary::char_to_byte;
use crate::text_edit::{EditPolicy, TextBuffer, TextEffect, TextLink, TextScroll};
use rustc_hash::FxHashSet;
use sagui_core::id::SignalId;
use sagui_core::reactive::{self, RwSignal, signal};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

/// Reads and changes the selection of a text box, edits it, and scrolls it. Create one
/// with [`text_handle`] and attach it with `.text_handle(h)` to a
/// [`multi_line_text_box`](crate::multi_line_text_box), a
/// [`code_box`](crate::code_box) or a [`text_box`](crate::text_box).
///
/// Positions are **byte** offsets in the bound `String`. Offsets past the end or inside a
/// character are moved back to the nearest boundary; nothing here panics on them.
///
/// The handle is `Copy`. It belongs to the component that created it, like a signal.
///
/// Requests are carried out in order, at the next update after the code that made them,
/// against the text the signal holds then: after `text.set(document); h.select(0..0)`, the
/// selection is in `document`. Nothing is read back before that update.
///
/// - Requests made before the box is mounted wait for it. Edits still waiting when the box
///   is removed, and edits made while it is gone, are dropped.
/// - No request takes the focus, and they work on a box without it.
/// - Edits count as the user's: each is one undo step, calls `on_change` and marks the
///   field as visited. One that leaves the text as it was does none of this.
/// - On a read-only or disabled box, [`insert`](Self::insert), [`replace`](Self::replace),
///   [`replace_all`](Self::replace_all), [`undo`](Self::undo) and [`redo`](Self::redo)
///   do nothing. The application can still write the signal.
/// - The character filter and the mask of a [`text_box`](crate::text_box) apply to what
///   is inserted. `max_length` shortens only [`insert`](Self::insert), as it does a paste.
///
/// Use one handle per box. If two boxes hold the same one, requests act on both and the
/// readings are those of whichever changed last.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{button, multi_line_text_box, text_handle, vstack};
/// let json = signal(String::from("{}"));
/// let editor = text_handle();
/// let view = vstack((
///     button("Format").on_click(move || editor.replace_all(json.get().replace(',', ",\n"))),
///     button("Undo")
///         .enabled(move || editor.can_undo())
///         .on_click(move || editor.undo()),
///     multi_line_text_box(json).text_handle(editor),
/// ));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct TextHandle {
    shared: RwSignal<Rc<RefCell<Shared>>>,
    /// Counts the requests, to wake the box.
    wake: RwSignal<u64>,
    selection: RwSignal<(usize, usize)>,
    history: RwSignal<(bool, bool)>,
}

/// Creates a [`TextHandle`].
pub fn text_handle() -> TextHandle {
    TextHandle {
        shared: signal(Rc::default()),
        wake: signal(0),
        selection: signal((0, 0)),
        history: signal((false, false)),
    }
}

#[derive(Debug, Default)]
struct Shared {
    /// Waiting requests with their numbers.
    queue: Vec<(u64, Request)>,
    last: u64,
    /// The number of the last request a box carried out.
    done: u64,
    /// For each mounted box, the last request it carried out.
    boxes: Vec<Rc<Cell<u64>>>,
    /// A box was mounted and none is now.
    gone: bool,
}

#[derive(Debug, Clone)]
enum Request {
    Select(Range<usize>),
    Insert(String),
    Replace(Range<usize>, String),
    ReplaceAll(String),
    Undo,
    Redo,
    ScrollToLine(usize),
    Reveal(usize),
}

impl Request {
    fn edits(&self) -> bool {
        !matches!(
            self,
            Self::Select(_) | Self::ScrollToLine(_) | Self::Reveal(_)
        )
    }
}

impl TextHandle {
    /// The selection, start before end; an empty range is the caret. `0..0` until the box
    /// is mounted. Kept while the box is not focused. Tracked.
    pub fn selection(self) -> Range<usize> {
        let (start, end) = self.selection.get();
        start..end
    }

    /// Whether [`undo`](Self::undo) would change the text. Tracked.
    pub fn can_undo(self) -> bool {
        self.history.get().0
    }

    /// Whether [`redo`](Self::redo) would change the text. Tracked.
    pub fn can_redo(self) -> bool {
        self.history.get().1
    }

    /// Selects `range`, with the caret at its end. It does not scroll; see
    /// [`reveal`](Self::reveal).
    pub fn select(self, range: Range<usize>) {
        self.ask(Request::Select(range));
    }

    /// Replaces the selection with `text`, as a paste does, and puts the caret after it.
    pub fn insert(self, text: impl Into<String>) {
        self.ask(Request::Insert(text.into()));
    }

    /// Replaces `range` with `text`. A selection or caret outside the range stays on the
    /// same text; one that touches it ends as a caret after the new text.
    pub fn replace(self, range: Range<usize>, text: impl Into<String>) {
        self.ask(Request::Replace(range, text.into()));
    }

    /// Replaces the whole text, keeping the caret and the scroll position as near as they
    /// can stay. Unlike writing the signal, this can be undone.
    pub fn replace_all(self, text: impl Into<String>) {
        self.ask(Request::ReplaceAll(text.into()));
    }

    /// Like Ctrl+Z in the box.
    pub fn undo(self) {
        self.ask(Request::Undo);
    }

    /// Like Ctrl+Y in the box.
    pub fn redo(self) {
        self.ask(Request::Redo);
    }

    /// Scrolls so that line `line`, counted from 0 between line breaks, is at the top, or
    /// as near to it as the text allows. In a one-line box, shows the start of the text.
    pub fn scroll_to_line(self, line: usize) {
        self.ask(Request::ScrollToLine(line));
    }

    /// Scrolls as little as needed to show `position`.
    pub fn reveal(self, position: usize) {
        self.ask(Request::Reveal(position));
    }

    fn ask(self, request: Request) {
        let shared = self.shared.get_untracked();
        {
            let mut shared = shared.borrow_mut();
            if shared.gone && request.edits() {
                return;
            }
            shared.last += 1;
            let number = shared.last;
            shared.queue.push((number, request));
        }
        self.wake.update(|n| *n = n.wrapping_add(1));
    }

    /// The side of the handle that a box keeps.
    pub(crate) fn link(self) -> Box<dyn TextLink> {
        Box::new(Link {
            handle: self,
            shared: self.shared.get_untracked(),
            seen: None,
        })
    }
}

struct Link {
    handle: TextHandle,
    shared: Rc<RefCell<Shared>>,
    /// `None` until the box is mounted.
    seen: Option<Rc<Cell<u64>>>,
}

impl Link {
    /// The requests this box has not carried out yet.
    fn take(&mut self) -> Vec<Request> {
        let mut shared = self.shared.borrow_mut();
        let Some(seen) = &self.seen else {
            // The box is being built and does not know yet whether what holds it is
            // disabled, so what is waiting is carried out at the next update.
            let seen = Rc::new(Cell::new(shared.done));
            let waiting = shared.queue.iter().any(|(number, _)| *number > seen.get());
            shared.boxes.push(seen.clone());
            shared.gone = false;
            self.seen = Some(seen);
            drop(shared);
            if waiting {
                self.handle.wake.update(|n| *n = n.wrapping_add(1));
            }
            return Vec::new();
        };
        let new: Vec<Request> = shared
            .queue
            .iter()
            .filter(|(number, _)| *number > seen.get())
            .map(|(_, request)| request.clone())
            .collect();
        seen.set(shared.last);
        shared.done = shared.last;
        let everyone = shared.boxes.iter().map(|b| b.get()).min().unwrap_or(0);
        shared.queue.retain(|(number, _)| *number > everyone);
        new
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let Some(seen) = &self.seen else {
            return;
        };
        let mut shared = self.shared.borrow_mut();
        shared.boxes.retain(|b| !Rc::ptr_eq(b, seen));
        if shared.boxes.is_empty() {
            shared.gone = true;
            shared.queue.retain(|(_, request)| !request.edits());
        }
    }
}

/// The char index of byte `position` of `text`, moved back to a char boundary.
fn char_at(text: &str, position: usize) -> usize {
    let mut position = position.min(text.len());
    while !text.is_char_boundary(position) {
        position -= 1;
    }
    text[..position].chars().count()
}

fn apply(buf: &mut TextBuffer, request: Request, policy: EditPolicy, effect: &mut TextEffect) {
    if request.edits() && !policy.editable {
        return;
    }
    buf.end_composition();
    effect.changed = true;
    match request {
        Request::Select(range) => {
            let start = char_at(&buf.cached_text, range.start);
            let end = char_at(&buf.cached_text, range.end);
            buf.select(start, end);
        }
        Request::Insert(text) => {
            let (start, end) = buf.selection_or_caret();
            if let Some(len) = buf.edit(policy, (start, end), &text, true) {
                buf.select(start + len, start + len);
                effect.reveal = true;
                effect.scroll = None;
            }
        }
        Request::Replace(range, text) => {
            let a = char_at(&buf.cached_text, range.start);
            let b = char_at(&buf.cached_text, range.end);
            let (a, b) = (a.min(b), a.max(b));
            let (caret, anchor) = (buf.caret, buf.anchor);
            let (first, last) = buf.selection_or_caret();
            let Some(len) = buf.edit(policy, (a, b), &text, false) else {
                return;
            };
            if last < a {
                buf.select(anchor, caret);
            } else if first > b {
                let moved = |p: usize| p + len - (b - a);
                buf.select(moved(anchor), moved(caret));
            } else {
                buf.select(a + len, a + len);
            }
        }
        Request::ReplaceAll(text) => {
            let old = buf.cached_text.clone();
            let (caret, anchor) = (buf.caret, buf.anchor);
            let old_len = buf.char_len();
            if buf.edit(policy, (0, old_len), &text, false).is_none() {
                return;
            }
            let new = &buf.cached_text;
            let new_len = new.chars().count();
            let head = old
                .chars()
                .zip(new.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let tail = old
                .chars()
                .rev()
                .zip(new.chars().rev())
                .take_while(|(a, b)| a == b)
                .count()
                .min(old_len.min(new_len) - head);
            // What did not change keeps its place; the rest stays at the same offset.
            let moved = |p: usize| {
                if p <= head {
                    p
                } else if p >= old_len - tail {
                    p + new_len - old_len
                } else {
                    p.min(new_len - tail)
                }
            };
            buf.select(moved(anchor), moved(caret));
        }
        Request::Undo | Request::Redo => {
            let undone = if matches!(request, Request::Undo) {
                buf.undo()
            } else {
                buf.redo()
            };
            if undone == crate::text_edit::Outcome::Edited {
                effect.reveal = true;
                effect.scroll = None;
            }
        }
        Request::ScrollToLine(line) => effect.scroll = Some(TextScroll::Line(line)),
        Request::Reveal(position) => {
            let at = char_at(&buf.cached_text, position);
            effect.scroll = Some(TextScroll::Char(at));
        }
    }
}

impl TextLink for Link {
    fn run(
        &mut self,
        buf: &mut TextBuffer,
        policy: EditPolicy,
    ) -> (TextEffect, FxHashSet<SignalId>) {
        let (_, deps) = reactive::track_reads(|| self.handle.wake.get());
        let mut effect = TextEffect::default();
        for request in self.take() {
            apply(buf, request, policy, &mut effect);
        }
        (effect, deps)
    }

    fn publish(&mut self, buf: &TextBuffer, editable: bool) {
        if self.seen.is_none() {
            return;
        }
        let (start, end) = buf.selection_or_caret();
        let start_byte = char_to_byte(&buf.cached_text, start);
        let end_byte = start_byte + char_to_byte(&buf.cached_text[start_byte..], end - start);
        self.handle.selection.set_if_changed((start_byte, end_byte));
        let (undo, redo) = buf.history();
        self.handle
            .history
            .set_if_changed((editable && undo, editable && redo));
    }
}
