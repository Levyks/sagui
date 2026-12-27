//! Screen readers and other assistive technology, by the names of `accesskit_winit`.

#[cfg(any(target_arch = "wasm32", test))]
mod aria;
#[cfg(windows)]
mod provider;
#[cfg(all(test, windows))]
mod tests;
#[cfg(windows)]
mod tree;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(any(windows, target_arch = "wasm32")))]
pub use accesskit_winit::{Adapter, Event, WindowEvent};
#[cfg(any(windows, target_arch = "wasm32"))]
pub use events::{Event, WindowEvent};
#[cfg(target_arch = "wasm32")]
pub use web::Adapter;
#[cfg(windows)]
pub use windows::Adapter;

#[cfg(any(windows, target_arch = "wasm32"))]
mod events {
    use crate::sys::window::WindowId;
    use accesskit::ActionRequest;

    #[derive(Debug, Clone, PartialEq)]
    pub struct Event {
        pub window_id: WindowId,
        pub window_event: WindowEvent,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub enum WindowEvent {
        /// Somebody asks: the tree is to be given for the first time.
        InitialTreeRequested,
        ActionRequested(ActionRequest),
        AccessibilityDeactivated,
    }
}

#[cfg(windows)]
mod windows {
    use super::events::Event;
    use super::provider::{self, Shared};
    use crate::sys::event_loop::{ActiveEventLoop, EventLoopProxy};
    use crate::sys::window::Window;
    use accesskit::TreeUpdate;
    use std::sync::Arc;

    /// Answers what programs ask about a window, until it is dropped.
    pub struct Adapter(Arc<Shared>);

    impl Adapter {
        /// Before the window is shown.
        pub fn with_event_loop_proxy<T: From<Event> + Send>(
            _: &ActiveEventLoop,
            window: &Window,
            proxy: EventLoopProxy<T>,
        ) -> Self {
            let window_id = window.id();
            let tell = move |window_event| {
                let event = Event {
                    window_id,
                    window_event,
                };
                let _ = proxy.send_event(event.into());
            };
            let shared = Shared::new(window.hwnd() as isize, Box::new(tell));
            let answers = Arc::downgrade(&shared);
            window.set_access(Arc::new(move |message, w, l| {
                provider::answer(&answers.upgrade()?, message, w, l)
            }));
            Self(shared)
        }

        pub fn process_event(&mut self, _: &Window, _: &crate::sys::event::WindowEvent) {}

        /// Nothing until somebody has asked.
        pub fn update_if_active(&mut self, update: impl FnOnce() -> TreeUpdate) {
            if self.0.is_active() {
                self.0.update(update());
            }
        }
    }
}
