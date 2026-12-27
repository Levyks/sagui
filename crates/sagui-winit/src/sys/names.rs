//! The names both hosts of our own have: events, and what a window is made with. They
//! are those of `winit`, as far as sagui uses them.

use super::dpi::{self, Position, Size};
use super::window::MonitorHandle;
use super::{event_loop, window};

pub mod application {
    use super::event::WindowEvent;
    use super::event_loop::ActiveEventLoop;
    use super::window::WindowId;

    /// What the event loop calls.
    pub trait ApplicationHandler<T: 'static = ()> {
        /// The loop runs: windows can be made.
        fn resumed(&mut self, event_loop: &ActiveEventLoop);
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent);
        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: T) {
            let _ = (event_loop, event);
        }
        /// Every message is answered.
        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            let _ = event_loop;
        }
        fn exiting(&mut self, event_loop: &ActiveEventLoop) {
            let _ = event_loop;
        }
    }
}

pub mod event {
    use super::Theme;
    use super::dpi::{PhysicalPosition, PhysicalSize};
    use super::keyboard::{Key, ModifiersState};
    use std::path::PathBuf;

    /// Here for the shape of the events: nothing tells devices apart.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DeviceId;

    impl DeviceId {
        pub const fn dummy() -> Self {
            Self
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ElementState {
        Pressed,
        Released,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MouseButton {
        Left,
        Right,
        Middle,
        Back,
        Forward,
        Other(u16),
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum MouseScrollDelta {
        LineDelta(f32, f32),
        PixelDelta(PhysicalPosition<f64>),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TouchPhase {
        Started,
        Moved,
        Ended,
        Cancelled,
    }

    /// A finger or a pen.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Touch {
        pub phase: TouchPhase,
        pub location: PhysicalPosition<f64>,
        pub id: u64,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Ime {
        Enabled,
        /// The text being composed and what is marked in it, in bytes.
        Preedit(String, Option<(usize, usize)>),
        Commit(String),
        Disabled,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct KeyEvent {
        /// The key by the layout in use, without Ctrl and Alt.
        pub logical_key: Key,
        /// What the press enters, control characters too.
        pub text: Option<String>,
        pub state: ElementState,
        pub repeat: bool,
    }

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct Modifiers(pub(in crate::sys) ModifiersState);

    impl Modifiers {
        pub fn state(&self) -> ModifiersState {
            self.0
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub enum WindowEvent {
        Resized(PhysicalSize<u32>),
        Moved(PhysicalPosition<i32>),
        CloseRequested,
        Focused(bool),
        /// Never sent on Windows, which says nothing of it.
        Occluded(bool),
        ScaleFactorChanged {
            scale_factor: f64,
        },
        ThemeChanged(Theme),
        RedrawRequested,
        ModifiersChanged(Modifiers),
        KeyboardInput {
            device_id: DeviceId,
            event: KeyEvent,
            /// Not from the user: a held key whose window lost the focus.
            is_synthetic: bool,
        },
        Ime(Ime),
        CursorMoved {
            device_id: DeviceId,
            position: PhysicalPosition<f64>,
        },
        CursorLeft {
            device_id: DeviceId,
        },
        MouseInput {
            device_id: DeviceId,
            state: ElementState,
            button: MouseButton,
        },
        MouseWheel {
            device_id: DeviceId,
            delta: MouseScrollDelta,
            phase: TouchPhase,
        },
        Touch(Touch),
        HoveredFile(PathBuf),
        HoveredFileCancelled,
        DroppedFile(PathBuf),
    }
}

pub mod keyboard {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Key {
        Named(NamedKey),
        Character(String),
        /// A modifier, a dead key, or one nothing asks about.
        Unidentified,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum NamedKey {
        Tab,
        Enter,
        Space,
        Escape,
        Backspace,
        Delete,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        ArrowDown,
        Home,
        End,
        PageUp,
        PageDown,
        Insert,
        ContextMenu,
        F1,
        F2,
        F3,
        F4,
        F5,
        F6,
        F7,
        F8,
        F9,
        F10,
        F11,
        F12,
    }

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct ModifiersState {
        pub(in crate::sys) shift: bool,
        pub(in crate::sys) control: bool,
        pub(in crate::sys) alt: bool,
        pub(in crate::sys) logo: bool,
    }

    impl ModifiersState {
        pub fn shift_key(&self) -> bool {
            self.shift
        }
        pub fn control_key(&self) -> bool {
            self.control
        }
        pub fn alt_key(&self) -> bool {
            self.alt
        }
        pub fn super_key(&self) -> bool {
            self.logo
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WindowLevel {
    #[default]
    Normal,
    AlwaysOnTop,
}

/// Over the whole of a monitor, the one the window is on if it names none.
#[derive(Debug, Clone, PartialEq)]
pub enum Fullscreen {
    Borderless(Option<MonitorHandle>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeDirection {
    East,
    North,
    NorthEast,
    NorthWest,
    South,
    SouthEast,
    SouthWest,
    West,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CursorIcon {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    NotAllowed,
    Wait,
    Progress,
    NsResize,
    EwResize,
    NeswResize,
    NwseResize,
    Grab,
    Grabbing,
}

/// A picture for a window, in RGBA. A page shows none.
#[derive(Debug, Clone)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct Icon {
    pub(in crate::sys) rgba: Vec<u8>,
    pub(in crate::sys) width: u32,
    pub(in crate::sys) height: u32,
}

/// The bytes are not those of a picture of that size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadIcon;

impl Icon {
    pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> Result<Self, BadIcon> {
        let bytes = u64::from(width) * u64::from(height) * 4;
        if bytes == 0 || bytes != rgba.len() as u64 {
            return Err(BadIcon);
        }
        Ok(Self {
            rgba,
            width,
            height,
        })
    }
}

#[derive(Debug, Clone)]
pub struct WindowAttributes {
    pub title: String,
    pub inner_size: Option<Size>,
    pub min_inner_size: Option<Size>,
    pub max_inner_size: Option<Size>,
    pub position: Option<Position>,
    pub resizable: bool,
    pub decorations: bool,
    pub visible: bool,
    pub active: bool,
    pub maximized: bool,
    pub fullscreen: Option<Fullscreen>,
    pub window_level: WindowLevel,
    pub window_icon: Option<Icon>,
    /// `None` follows the system.
    pub preferred_theme: Option<Theme>,
    pub skip_taskbar: bool,
}

impl Default for WindowAttributes {
    fn default() -> Self {
        Self {
            title: String::new(),
            inner_size: None,
            min_inner_size: None,
            max_inner_size: None,
            position: None,
            resizable: true,
            decorations: true,
            visible: true,
            active: true,
            maximized: false,
            fullscreen: None,
            window_level: WindowLevel::Normal,
            window_icon: None,
            preferred_theme: None,
            skip_taskbar: false,
        }
    }
}

impl WindowAttributes {
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    pub fn with_inner_size(mut self, size: impl Into<Size>) -> Self {
        self.inner_size = Some(size.into());
        self
    }
    pub fn with_min_inner_size(mut self, size: impl Into<Size>) -> Self {
        self.min_inner_size = Some(size.into());
        self
    }
    pub fn with_max_inner_size(mut self, size: impl Into<Size>) -> Self {
        self.max_inner_size = Some(size.into());
        self
    }
    pub fn with_position(mut self, position: impl Into<Position>) -> Self {
        self.position = Some(position.into());
        self
    }
    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
    pub fn with_decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }
    pub fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
    /// Whether showing the window takes the focus.
    pub fn with_active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    pub fn with_fullscreen(mut self, fullscreen: Option<Fullscreen>) -> Self {
        self.fullscreen = fullscreen;
        self
    }
    pub fn with_window_level(mut self, level: WindowLevel) -> Self {
        self.window_level = level;
        self
    }
    pub fn with_window_icon(mut self, icon: Option<Icon>) -> Self {
        self.window_icon = icon;
        self
    }
    pub fn with_theme(mut self, theme: Option<Theme>) -> Self {
        self.preferred_theme = theme;
        self
    }
    pub fn with_skip_taskbar(mut self, skip: bool) -> Self {
        self.skip_taskbar = skip;
        self
    }
}
