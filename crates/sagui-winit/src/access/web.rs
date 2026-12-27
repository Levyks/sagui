//! A browser has no accessibility yet.

use super::Event;
use crate::sys::event_loop::{ActiveEventLoop, EventLoopProxy};
use crate::sys::window::Window;
use accesskit::TreeUpdate;

pub struct Adapter;

impl Adapter {
    pub fn with_event_loop_proxy<T: From<Event> + Send>(
        _: &ActiveEventLoop,
        _: &Window,
        _: EventLoopProxy<T>,
    ) -> Self {
        Self
    }

    pub fn process_event(&mut self, _: &Window, _: &crate::sys::event::WindowEvent) {}

    pub fn update_if_active(&mut self, _: impl FnOnce() -> TreeUpdate) {}
}
