//! Screen readers and other assistive technology, by the names of `accesskit_winit`.

#[cfg(not(windows))]
pub use accesskit_winit::{Adapter, Event, WindowEvent};
#[cfg(windows)]
pub use windows::{Adapter, Event, WindowEvent};

#[cfg(windows)]
mod windows {
    use crate::sys::event_loop::{ActiveEventLoop, EventLoopProxy};
    use crate::sys::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use crate::sys::window::{Window, WindowId};
    use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
    use accesskit_windows::{HWND, SubclassingAdapter};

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

    struct Teller<T: 'static> {
        window_id: WindowId,
        proxy: EventLoopProxy<T>,
    }

    impl<T: From<Event> + Send> Teller<T> {
        fn tell(&self, window_event: WindowEvent) {
            let event = Event {
                window_id: self.window_id,
                window_event,
            };
            let _ = self.proxy.send_event(event.into());
        }
    }

    impl<T: From<Event> + Send> ActivationHandler for Teller<T> {
        fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
            self.tell(WindowEvent::InitialTreeRequested);
            None
        }
    }

    impl<T: From<Event> + Send> ActionHandler for Teller<T> {
        fn do_action(&mut self, request: ActionRequest) {
            self.tell(WindowEvent::ActionRequested(request));
        }
    }

    pub struct Adapter(SubclassingAdapter);

    impl Adapter {
        /// Before the window is shown.
        pub fn with_event_loop_proxy<T: From<Event> + Send>(
            _: &ActiveEventLoop,
            window: &Window,
            proxy: EventLoopProxy<T>,
        ) -> Self {
            let teller = |proxy| Teller {
                window_id: window.id(),
                proxy,
            };
            let handle = match window.window_handle().map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
                _ => unreachable!("a window of Windows"),
            };
            Self(SubclassingAdapter::new(
                HWND(handle as *mut _),
                teller(proxy.clone()),
                teller(proxy),
            ))
        }

        pub fn process_event(&mut self, _: &Window, _: &crate::sys::event::WindowEvent) {}

        pub fn update_if_active(&mut self, update: impl FnOnce() -> TreeUpdate) {
            if let Some(events) = self.0.update_if_active(update) {
                events.raise();
            }
        }
    }
}
