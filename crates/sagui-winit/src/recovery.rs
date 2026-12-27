//! What happens when a renderer stops working while its window is open.
//!
//! The window's host retries a failed frame a few times. After that the backend
//! is made anew for that window, and if it gives up again soon, every window
//! moves to the next backend of the fallback order. Nothing goes back, so two
//! failing backends cannot take turns. Once all have failed, one is tried every
//! few seconds.

use crate::backend::{RenderBackend, WindowRenderer};
use crate::sys::window::Window;
use crate::{FrameSchedule, WinitAppHandler};
use sagui_core::render::FrameError;
use sagui_core::tree::UiTree;
use std::sync::Arc;
use std::time::Duration;
use web_time::Instant;

/// A backend which was made anew and gives up again within this is given up on.
const GIVES_UP_AGAIN: Duration = Duration::from_secs(30);
/// The pause between attempts once every backend has failed.
pub(crate) const SLOW_RETRY: Duration = Duration::from_secs(2);

/// Whether the build has one renderer at most, so that there is never another to
/// move to. An enum with one variant takes no room, and being known when the
/// application is compiled, what only a chain needs is left out of it.
const ONE_RENDERER: bool = std::mem::size_of::<RenderBackend>() == 0;

/// One of the host's windows.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Slot {
    Main,
    Secondary(usize),
    #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
    Popup(usize),
}

struct Parts<'a> {
    window: Option<&'a Arc<Window>>,
    renderer: Option<&'a mut WindowRenderer>,
    tree: &'a mut UiTree,
    schedule: &'a mut FrameSchedule,
}

impl WinitAppHandler {
    fn slots(&self) -> Vec<Slot> {
        #[allow(unused_mut)]
        let mut slots: Vec<Slot> = self
            .window
            .iter()
            .map(|_| Slot::Main)
            .chain((0..self.secondary_windows.len()).map(Slot::Secondary))
            .collect();
        #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
        slots.extend((0..self.tray_popups.len()).map(Slot::Popup));
        slots
    }

    fn parts(&mut self, slot: Slot) -> Parts<'_> {
        match slot {
            Slot::Main => Parts {
                window: self.window.as_ref(),
                renderer: self.renderer.as_mut(),
                tree: &mut self.tree,
                schedule: &mut self.schedule,
            },
            Slot::Secondary(index) => {
                let it = &mut self.secondary_windows[index];
                Parts {
                    window: Some(&it.window),
                    renderer: Some(&mut it.renderer),
                    tree: &mut it.tree,
                    schedule: &mut it.schedule,
                }
            }
            #[cfg(all(not(target_arch = "wasm32"), any(feature = "tray", test)))]
            Slot::Popup(index) => {
                let it = &mut self.tray_popups[index];
                Parts {
                    window: Some(&it.window),
                    renderer: Some(&mut it.renderer),
                    tree: &mut it.tree,
                    schedule: &mut it.schedule,
                }
            }
        }
    }

    /// Makes the renderer of one window from scratch. The old one goes first,
    /// since a window takes one render target.
    fn rebuild(&mut self, slot: Slot, backend: RenderBackend) -> bool {
        let font_family = self.font_family.clone();
        let font_bytes = self.font_bytes.clone();
        let parts = self.parts(slot);
        let (Some(window), Some(renderer)) = (parts.window, parts.renderer) else {
            return false;
        };
        let size = window.inner_size();
        *renderer = WindowRenderer::Lost;
        let made = WindowRenderer::create(
            backend,
            window.clone(),
            size.width.max(1),
            size.height.max(1),
            font_family,
            font_bytes,
            parts.tree.language_tag(),
        );
        made.map(|made| *renderer = made).is_some()
    }

    /// Moves every window but `made`, which already has its renderer, to
    /// `backend`, with the text measurer that goes with it. Trees are kept, so
    /// focus, scroll positions, popups and compositions are too.
    fn adopt(&mut self, backend: RenderBackend, made: Option<Slot>) {
        self.resolved_backend = Some(backend);
        for slot in self.slots() {
            if Some(slot) != made {
                self.rebuild(slot, backend);
            }
            let measurer =
                backend.create_text_measurer(self.font_family.as_deref(), self.font_bytes.clone());
            let parts = self.parts(slot);
            parts.tree.set_text_measurer(measurer);
            parts.tree.set_backend_name(backend.name());
        }
    }

    /// Starts every window's retries over and draws them again, after `delay`.
    fn draw_again(&mut self, delay: Option<Duration>) {
        for slot in self.slots() {
            let parts = self.parts(slot);
            parts.schedule.failures = u8::from(delay.is_some());
            parts.schedule.deadline = delay.map(|delay| Instant::now() + delay);
            parts.tree.invalidate_all_paint();
            if delay.is_none()
                && let Some(window) = parts.window
            {
                window.request_redraw();
            }
        }
    }

    /// Tells the application which backend is in use.
    pub(crate) fn report_backend(&mut self, reason: Option<&str>) {
        let name = self.active_backend().name();
        if let Some(callback) = &mut self.on_backend {
            callback(name, reason);
        }
    }

    pub(crate) fn frame_presented(&mut self) {
        if std::mem::take(&mut self.all_failed) {
            self.report_backend(Some("rendering works again"));
        }
    }

    /// Acts on a failed frame once `gave_up` says the retries are used up.
    pub(crate) fn frame_failed(&mut self, slot: Slot, error: &FrameError, gave_up: bool) {
        if self.all_failed {
            self.try_slowly(slot);
            return;
        }
        if !gave_up {
            return;
        }
        let active = self.active_backend();
        let schedule = self.parts(slot).schedule;
        if schedule
            .recreated
            .is_none_or(|at| at.elapsed() >= GIVES_UP_AGAIN)
        {
            schedule.recreated = Some(Instant::now());
            if self.rebuild(slot, active) {
                let parts = self.parts(slot);
                parts.schedule.failures = 0;
                parts.schedule.deadline = None;
                parts.tree.invalidate_all_paint();
                if let Some(window) = parts.window {
                    window.request_redraw();
                }
                return;
            }
        }
        if !ONE_RENDERER && self.move_on(slot, active, error) {
            return;
        }
        self.all_failed = true;
        let reason = format!("every render backend failed: {error}");
        eprintln!("sagui: {reason}");
        self.report_backend(Some(&reason));
        self.try_slowly(slot);
    }

    /// Moves every window to the first backend after `active` which can be made
    /// for this one. `false` when there is none.
    fn move_on(&mut self, slot: Slot, active: RenderBackend, error: &FrameError) -> bool {
        let chain = self.backend_chain.clone();
        let after = chain.iter().position(|&b| b == active).map_or(0, |i| i + 1);
        for &next in &chain[after..] {
            if self.rebuild(slot, next) {
                let reason = format!("{} failed: {error}", active.name());
                eprintln!("sagui: {reason}; drawing with '{}' instead", next.name());
                self.adopt(next, Some(slot));
                for slot in self.slots() {
                    self.parts(slot).schedule.recreated = None;
                }
                self.draw_again(None);
                self.report_backend(Some(&reason));
                return true;
            }
        }
        false
    }

    /// Takes the next backend of the order, from the start again after the
    /// last, for an attempt in a few seconds. Only the first window moves on, so
    /// that several windows do not skip over the backend which would work. With
    /// one renderer, every window's is made anew instead.
    fn try_slowly(&mut self, slot: Slot) {
        if self.slots().first() == Some(&slot) {
            let active = self.active_backend();
            if ONE_RENDERER {
                for slot in self.slots() {
                    self.rebuild(slot, active);
                }
            } else {
                let chain = &self.backend_chain;
                let at = chain.iter().position(|&b| b == active).unwrap_or(0);
                let next = chain[(at + 1) % chain.len()];
                self.adopt(next, None);
            }
        }
        self.draw_again(Some(SLOW_RETRY));
    }
}

#[cfg(test)]
mod tests {
    use super::{ONE_RENDERER, RenderBackend};

    #[test]
    fn the_constant_knows_how_many_renderers_there_are() {
        assert_eq!(ONE_RENDERER, RenderBackend::fallback_chain().len() <= 1);
    }
}
