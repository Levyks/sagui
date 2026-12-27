//! Windows and events of Windows.

mod drop;
pub mod event_loop;
mod ime;
mod keys;
mod proc;
#[cfg(test)]
mod tests;
mod theme;
pub mod window;

pub use dpi;
pub use raw_window_handle;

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
    use super::dpi::{PhysicalPosition, PhysicalSize};
    use super::keyboard::{Key, ModifiersState};
    use super::window::Theme;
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
    pub struct Modifiers(pub(super) ModifiersState);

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
        pub(super) shift: bool,
        pub(super) control: bool,
        pub(super) alt: bool,
        pub(super) logo: bool,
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

pub mod error {
    /// A call to Windows that failed, by its code.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OsError(pub(super) u32);

    impl OsError {
        pub(super) fn last() -> Self {
            // SAFETY: it only reads the thread's last error.
            Self(unsafe { windows_sys::Win32::Foundation::GetLastError() })
        }
    }

    impl std::fmt::Display for OsError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Windows error ")?;
            std::fmt::Display::fmt(&self.0, f)
        }
    }

    impl std::error::Error for OsError {}
}

/// `text` for Windows: UTF-16 with a zero at its end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
