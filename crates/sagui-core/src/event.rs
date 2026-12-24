use crate::geometry::Point;
use bitflags::bitflags;
use rustc_hash::FxHashMap;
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
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

#[derive(Debug, Clone, PartialEq)]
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
    Ime(ImeEvent),
    FocusGained,
    FocusLost,
    FileDropped(std::path::PathBuf),
    DragStart {
        pos: Point,
        data: Rc<DataObject>,
        effects: DragDropEffects,
    },
    DragOver {
        pos: Point,
        data: Rc<DataObject>,
        effects: DragDropEffects,
    },
    Drop {
        pos: Point,
        data: Rc<DataObject>,
        effects: DragDropEffects,
    },
    DragLeave,
}

impl Event {
    /// `(x, y)` in DIPs by which a wheel or pan event moves the content of a scrollable
    /// whose wheel step is `wheel_step`. Scroll offsets change by the opposite amount.
    /// `None` for every other event.
    pub fn scroll_delta(&self, wheel_step: f64) -> Option<(f64, f64)> {
        match *self {
            Event::PointerWheel {
                delta_x, delta_y, ..
            } => Some((delta_x * wheel_step, delta_y * wheel_step)),
            Event::PointerPan {
                delta_x, delta_y, ..
            } => Some((delta_x, delta_y)),
            _ => None,
        }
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
