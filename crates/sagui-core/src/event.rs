use crate::geometry::Point;
use bitflags::bitflags;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct Modifiers: u8 {
        const SHIFT = 1 << 0;
        const CTRL  = 1 << 1;
        const ALT   = 1 << 2;
        const META  = 1 << 3;
    }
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
    Char(char),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    PointerMove {
        pos: Point,
        modifiers: Modifiers,
    },
    PointerLeave,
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
    KeyDown {
        key: Key,
        modifiers: Modifiers,
    },
    KeyUp {
        key: Key,
        modifiers: Modifiers,
    },
    TextInput(String),
    FocusGained,
    FocusLost,
    FileDropped(std::path::PathBuf),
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
