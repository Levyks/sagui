use crate::geometry::{Point, Rect};
use crate::system::PickedFile;
use bitflags::bitflags;
use rustc_hash::FxHashMap;
use std::any::{Any, TypeId};
use std::cell::{Ref, RefCell};
use std::rc::Rc;
use std::time::Duration;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct Modifiers: u8 {
        const SHIFT = 1 << 0;
        const CTRL  = 1 << 1;
        const ALT   = 1 << 2;
        const META  = 1 << 3;
    }
}

bitflags! {
    /// Allowed/active drag-and-drop transfer effects (equivalent to MewUI's `DragDropEffects`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct DragDropEffects: u8 {
        const NONE = 0;
        const COPY = 1 << 0;
        const MOVE = 1 << 1;
        const LINK = 1 << 2;
    }
}

/// Multi-format data transfer container used by both in-app Drag-and-Drop and Rich Clipboard
/// (equivalent to MewUI's `DataObject` / `IDataObject`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataObject {
    formats: FxHashMap<String, Vec<u8>>,
}

impl DataObject {
    pub const TEXT_PLAIN: &'static str = "text/plain";
    pub const TEXT_HTML: &'static str = "text/html";
    pub const IMAGE_RGBA: &'static str = "image/rgba";

    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.set_text(text);
        self
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.formats
            .insert(Self::TEXT_PLAIN.to_string(), text.into().into_bytes());
    }

    pub fn get_text(&self) -> Option<String> {
        self.formats
            .get(Self::TEXT_PLAIN)
            .and_then(|b| String::from_utf8(b.clone()).ok())
    }

    pub fn set_html(&mut self, html: impl Into<String>) {
        self.formats
            .insert(Self::TEXT_HTML.to_string(), html.into().into_bytes());
    }

    pub fn get_html(&self) -> Option<String> {
        self.formats
            .get(Self::TEXT_HTML)
            .and_then(|b| String::from_utf8(b.clone()).ok())
    }

    pub fn set_bytes(&mut self, format: impl Into<String>, bytes: Vec<u8>) {
        self.formats.insert(format.into(), bytes);
    }

    pub fn get_bytes(&self, format: &str) -> Option<&[u8]> {
        self.formats.get(format).map(Vec::as_slice)
    }

    pub fn has_format(&self, format: &str) -> bool {
        self.formats.contains_key(format)
    }
}

/// IME text composition lifecycle event (CJK & dead-key input).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImeEvent {
    Enabled,
    Preedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    Commit(String),
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Key {
    Tab,
    Enter,
    Space,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    /// The menu key next to the right Ctrl key.
    ContextMenu,
    /// A function key: `F(1)` is F1.
    F(u8),
    Char(char),
}

/// The files of a file event. Reads as a slice of [`PickedFile`].
// Behind a trait object, so that the code for files is only in a program that makes
// one of these and not in every one that handles an `Event`.
#[derive(Clone)]
pub struct DroppedFiles(Rc<dyn FileList>);

trait FileList {
    fn files(&self) -> &[PickedFile];
    fn same(&self, other: &DroppedFiles) -> bool;
    fn write(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result;
}

impl FileList for Vec<PickedFile> {
    fn files(&self) -> &[PickedFile] {
        self
    }

    fn same(&self, other: &DroppedFiles) -> bool {
        self[..] == **other
    }

    fn write(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

impl std::ops::Deref for DroppedFiles {
    type Target = [PickedFile];

    fn deref(&self) -> &[PickedFile] {
        self.0.files()
    }
}

impl From<Vec<PickedFile>> for DroppedFiles {
    fn from(files: Vec<PickedFile>) -> Self {
        Self(Rc::new(files))
    }
}

impl FromIterator<PickedFile> for DroppedFiles {
    fn from_iter<I: IntoIterator<Item = PickedFile>>(files: I) -> Self {
        Self::from(files.into_iter().collect::<Vec<_>>())
    }
}

impl PartialEq for DroppedFiles {
    fn eq(&self, other: &Self) -> bool {
        self.0.same(other)
    }
}

impl std::fmt::Debug for DroppedFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.write(f)
    }
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Event {
    PointerMove {
        pos: Point,
        modifiers: Modifiers,
    },
    PointerLeave,
    /// Pointer capture ended without completing the gesture.
    PointerCancel,
    PointerDown {
        pos: Point,
        button: MouseButton,
        click_count: u8,
        modifiers: Modifiers,
    },
    PointerUp {
        pos: Point,
        button: MouseButton,
        modifiers: Modifiers,
    },
    PointerWheel {
        pos: Point,
        delta_x: f64,
        delta_y: f64,
        modifiers: Modifiers,
    },
    /// A finger drags the content by this many DIPs: positive deltas move it right / down.
    PointerPan {
        pos: Point,
        delta_x: f64,
        delta_y: f64,
    },
    KeyDown {
        key: Key,
        modifiers: Modifiers,
    },
    KeyUp {
        key: Key,
        modifiers: Modifiers,
    },
    /// Internal notification for an edit committed while processing reactive
    /// updates. Only the owning widget receives it. Hosts should never send it.
    PendingChange,
    TextInput(String),
    /// An on-screen keyboard or an input method edited the focused field's text,
    /// which it knows from [`Widget::text_input_state`](crate::tree::Widget::text_input_state).
    /// One user edit: typing rules, undo and change callbacks apply as to typed text.
    /// All offsets are bytes. With an empty `range` and `text`, only the selection
    /// or the composition changed.
    ReplaceText {
        /// What `text` replaces.
        range: std::ops::Range<usize>,
        text: String,
        /// Anchor and caret afterwards.
        selection: (usize, usize),
        /// What is still being composed, to be underlined.
        composing: Option<std::ops::Range<usize>>,
    },
    Ime(ImeEvent),
    FocusGained,
    FocusLost,
    /// One dropped file, sent to the root widget when nothing took
    /// [`Event::FilesDropped`]. Never in a browser, where files have no path.
    FileDropped(std::path::PathBuf),
    /// Files from another application are over the window. Return
    /// [`Propagation::Stop`] to be their target. Sent again as they move.
    FilesHovered {
        pos: Point,
        /// A browser tells only the MIME type of each until they are dropped: the
        /// names are made up and the files empty.
        files: DroppedFiles,
    },
    /// The files of one drop, all together. Return [`Propagation::Stop`] to take them.
    FilesDropped {
        pos: Point,
        files: DroppedFiles,
    },
    /// A drag started by this widget ([`Cx::start_drag`](crate::tree::Cx::start_drag))
    /// got under way.
    DragStart,
    /// Something is being dragged over this widget. It bubbles from the widget under
    /// the pointer. Call [`Cx::allow_drop`](crate::tree::Cx::allow_drop) to be the
    /// target, or return [`Propagation::Stop`] without it to refuse the drop here.
    DragOver(DragEvent),
    /// The drag was released on this widget, which allowed it.
    Drop(DragEvent),
    /// This widget stops being the target of a drag or of hovering files, whether
    /// they moved on, were cancelled or were dropped.
    DragLeave,
    /// A drag started by this widget is over: the effect of the drop, or `None` if it
    /// was cancelled or nothing took it.
    DragEnd {
        /// What the target did with the value, such as a copy or a move.
        effect: Option<DragDropEffects>,
    },
    /// A drag rests at `pos` while `seconds` pass. A scrolling widget near the pointer
    /// scrolls with [`Event::drag_scroll`] and returns [`Propagation::Stop`].
    DragScroll {
        pos: Point,
        /// The time since the last of these events, to scroll at the same speed at any frame rate.
        seconds: f64,
    },
    /// A finger has rested in one place. A widget may start a drag from it. One that
    /// takes it otherwise gets the finger's movement and release as those of a pointer.
    LongPress {
        pos: Point,
    },
    /// The finger of a pan that this widget captured
    /// ([`Cx::capture_pan`](crate::tree::Cx::capture_pan)) lifted, moving at this many
    /// DIPs per second. A gesture that is given up ends with
    /// [`PointerCancel`](Self::PointerCancel) instead, and should do nothing.
    PanEnd {
        velocity_x: f64,
        velocity_y: f64,
    },
    /// Two fingers around `pos` moved apart by the factor `scale` since the last such
    /// event, and together by the deltas. The first one of a gesture goes to what the first
    /// finger is on and changes nothing:
    /// return [`Propagation::Stop`] to get the others.
    Pinch {
        pos: Point,
        scale: f64,
        delta_x: f64,
        delta_y: f64,
    },
    /// A finger moves the handle at the start or the `end` of the selection to `pos`.
    /// Sent to a widget that answers
    /// [`TouchInfo::selection`](crate::tree::TouchInfo).
    MoveSelection {
        end: bool,
        pos: Point,
    },
    /// Show the bar with Cut, Copy and Paste next to `area`, the selected text.
    TextTools {
        area: Rect,
    },
}

/// What a drag carries: one value of any type, shared by everything that sees the drag.
#[derive(Clone)]
pub struct DragData {
    kind: TypeId,
    value: Rc<RefCell<Option<Box<dyn Any>>>>,
}

impl DragData {
    /// Wraps `value` to be dragged; only a target that asks for the type `T` can read it.
    pub fn new<T: 'static>(value: T) -> Self {
        Self {
            kind: TypeId::of::<T>(),
            value: Rc::new(RefCell::new(Some(Box::new(value)))),
        }
    }

    /// The type of the value.
    pub fn type_id(&self) -> TypeId {
        self.kind
    }

    /// Whether the value dragged is a `T`.
    pub fn is<T: 'static>(&self) -> bool {
        self.kind == TypeId::of::<T>()
    }

    /// The value, if it is a `T` that has not been taken.
    pub fn get<T: 'static>(&self) -> Option<Ref<'_, T>> {
        Ref::filter_map(self.value.borrow(), |v| v.as_ref()?.downcast_ref::<T>()).ok()
    }

    /// Moves the value out, for the target that is dropped on.
    pub fn take<T: 'static>(&self) -> Option<T> {
        if !self.is::<T>() {
            return None;
        }
        let value = self.value.borrow_mut().take()?;
        value.downcast().ok().map(|v| *v)
    }
}

impl std::fmt::Debug for DragData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DragData")
    }
}

impl PartialEq for DragData {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.value, &other.value)
    }
}

/// A drag as a widget sees it in [`Event::DragOver`] and [`Event::Drop`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DragEvent {
    /// The pointer, in window coordinates.
    pub pos: Point,
    pub modifiers: Modifiers,
    /// Everything the source allows.
    pub allowed: DragDropEffects,
    /// The one effect the keys held ask for. In [`Event::Drop`], the one allowed.
    pub effect: DragDropEffects,
    /// The value being dragged.
    pub data: DragData,
}

/// What a drop handler is told besides the payload.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct DropInfo {
    /// The pointer, relative to the top left corner of the target.
    pub position: Point,
    /// What the user asked for: move, copy or link.
    pub effect: DragDropEffects,
}

impl DragEvent {
    /// `data` dragged over `pos` with no key held, by a source that allows
    /// `effect` and nothing else. For testing a widget's handling of
    /// [`Event::DragOver`] and [`Event::Drop`].
    ///
    /// ```compile_fail
    /// use sagui_core::event::{DragData, DragDropEffects, DragEvent, Modifiers};
    /// let event = DragEvent {
    ///     pos: Default::default(),
    ///     modifiers: Modifiers::empty(),
    ///     allowed: DragDropEffects::MOVE,
    ///     effect: DragDropEffects::MOVE,
    ///     data: DragData::new(1),
    /// };
    /// ```
    pub fn new(pos: Point, data: DragData, effect: DragDropEffects) -> Self {
        Self {
            pos,
            modifiers: Modifiers::empty(),
            allowed: effect,
            effect,
            data,
        }
    }
}

impl DropInfo {
    /// What a drop handler is told, to call one in a test.
    ///
    /// ```compile_fail
    /// use sagui_core::event::{DragDropEffects, DropInfo};
    /// let info = DropInfo { position: Default::default(), effect: DragDropEffects::COPY };
    /// ```
    pub fn new(position: Point, effect: DragDropEffects) -> Self {
        Self { position, effect }
    }
}

/// How deep the band along an edge is that scrolls while a drag rests in it.
const EDGE: f64 = 40.0;
/// DIPs per second at the inner and outer side of that band.
const EDGE_SPEED: (f64, f64) = (80.0, 900.0);

impl Event {
    /// `(x, y)` in DIPs by which a wheel or pan event moves the content of a scrollable
    /// whose wheel step is `wheel_step`. Scroll offsets change by the opposite amount.
    /// `None` for every other event, and in the browser build for a wheel with Ctrl
    /// held, which zooms the page (as does a pinch on a touchpad) unless a widget
    /// reads the event itself and takes it.
    pub fn scroll_delta(&self, wheel_step: f64) -> Option<(f64, f64)> {
        match *self {
            Event::PointerWheel { modifiers, .. }
                if cfg!(target_arch = "wasm32") && modifiers.contains(Modifiers::CTRL) =>
            {
                None
            }
            Event::PointerWheel {
                delta_x, delta_y, ..
            } => Some((delta_x * wheel_step, delta_y * wheel_step)),
            Event::PointerPan {
                delta_x, delta_y, ..
            } => Some((delta_x, delta_y)),
            _ => None,
        }
    }

    /// For [`Event::DragScroll`] near an edge of `viewport`: the offset a scrolling
    /// widget moves to from `offset`, between zero and `max`. The closer to the edge,
    /// the faster. `None` if the pointer is not near an edge there is room to scroll
    /// toward, and for every other event. Scroll bars are not part of the viewport.
    pub fn drag_scroll(&self, viewport: Rect, offset: Point, max: Point) -> Option<Point> {
        let Event::DragScroll { pos, seconds } = *self else {
            return None;
        };
        let axis = |pos: f64, lo: f64, hi: f64, offset: f64, max: f64| {
            let edge = EDGE.min((hi - lo) / 4.0).max(1.0);
            let (depth, sign) = if pos < lo + edge {
                (lo + edge - pos, -1.0)
            } else if pos > hi - edge {
                (pos - (hi - edge), 1.0)
            } else {
                return (offset, false);
            };
            let room = if sign < 0.0 { offset } else { max - offset };
            if room <= 0.5 {
                return (offset, false);
            }
            let speed = EDGE_SPEED.0 + (EDGE_SPEED.1 - EDGE_SPEED.0) * (depth / edge).min(1.0);
            ((offset + sign * speed * seconds).clamp(0.0, max), true)
        };
        let (x, sideways) = axis(pos.x, viewport.x0, viewport.x1, offset.x, max.x);
        let (y, upright) = axis(pos.y, viewport.y0, viewport.y1, offset.y, max.y);
        (sideways || upright).then(|| Point::new(x, y))
    }
}

/// Counts consecutive presses of the same button at about the same place.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClickTracker {
    last: Option<(Duration, Point, MouseButton, u8)>,
}

impl ClickTracker {
    const MAX_INTERVAL: Duration = Duration::from_millis(500);

    /// Records a press and returns its click count (1 to 3, then 1 again). A press continues
    /// the count if it is quick and at most `tolerance` DIPs away on each axis.
    pub fn press(&mut self, now: Duration, pos: Point, button: MouseButton, tolerance: f64) -> u8 {
        let count = match self.last {
            Some((t, p, b, count))
                if count < 3
                    && b == button
                    && now.saturating_sub(t) <= Self::MAX_INTERVAL
                    && (p.x - pos.x).abs() <= tolerance
                    && (p.y - pos.y).abs() <= tolerance =>
            {
                count + 1
            }
            _ => 1,
        };
        self.last = Some((now, pos, button, count));
        count
    }
}

/// Controls whether an event continues bubbling up the widget tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Propagation {
    #[default]
    Continue,
    Stop,
}

/// Allows event handlers to return either `()` (defaulting to `Continue`) or `Propagation`.
pub trait IntoPropagation {
    fn into_propagation(self) -> Propagation;
}

impl IntoPropagation for () {
    #[inline]
    fn into_propagation(self) -> Propagation {
        Propagation::Continue
    }
}

impl IntoPropagation for Propagation {
    #[inline]
    fn into_propagation(self) -> Propagation {
        self
    }
}
