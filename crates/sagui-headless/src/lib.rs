//! Headless test harness, deterministic virtual clock, and command-stream recorder for `sagui`.

mod builder;
mod clipboard;
#[doc(hidden)]
pub use clipboard::set_files_on;
#[cfg(feature = "a11y")]
mod query;
mod replies;
#[cfg(feature = "a11y")]
mod select;
mod system;
pub use builder::TestBuilder;
#[cfg(feature = "a11y")]
pub use query::Locator;
pub use replies::{Replies, Request};
/// The role used by [`TestHarness::by_role`](TestApp::by_role) and found on every semantic node.
#[cfg(feature = "a11y")]
pub use sagui_core::accesskit::Role;
#[cfg(feature = "a11y")]
pub use select::SelectDriver;
pub use system::FakeSystem;
pub type TestApp = TestHarness;
#[cfg(feature = "pixels")]
mod pixels;

use clipboard::TestClipboard;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton};
use sagui_core::geometry::{Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::platform::{Clock, UiDispatcher};
use sagui_core::render::{RenderCommand, RenderList, Renderer};
use sagui_core::touch::{TouchGesture, TouchPhase};
use sagui_core::tree::{UiTree, View};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Deterministic clock for testing timers and animations without sleeping.
#[derive(Debug, Default, Clone)]
pub struct VirtualClock {
    elapsed: Duration,
}

impl VirtualClock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn advance(&mut self, delta: Duration) {
        self.elapsed += delta;
    }
}

impl Clock for VirtualClock {
    fn now(&self) -> Duration {
        self.elapsed
    }
}

/// Captures recorded frames for headless assertions without needing a GPU or display server.
#[derive(Debug, Default)]
pub struct RecordingRenderer {
    pub last_clear: Option<Color>,
    pub last_size: (u32, u32),
    pub last_dpi_scale: f64,
    pub commands: Vec<RenderCommand>,
    pub frames_rendered: u64,
}

impl RecordingRenderer {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Renderer for RecordingRenderer {
    fn begin_frame(&mut self, width: u32, height: u32, dpi_scale: f64, clear: Color) {
        self.last_size = (width, height);
        self.last_dpi_scale = dpi_scale;
        self.last_clear = Some(clear);
        self.commands.clear();
    }

    fn replay(&mut self, list: &RenderList) {
        self.commands.extend_from_slice(list.commands());
    }

    fn end_frame(&mut self) {
        self.frames_rendered += 1;
    }
}

/// Drives a `sagui` UI tree headlessly (no OS window, parallel-safe under `cargo test`).
pub struct TestHarness {
    tree: UiTree,
    viewport: Size,
    #[cfg(feature = "pixels")]
    pixels: Option<sagui_sw::SoftwareRenderer>,
    clock: VirtualClock,
    render_list: RenderList,
    renderer: RecordingRenderer,
    touch: TouchGesture,
    tasks: TaskQueue,
    system: FakeSystem,
    repeated_keys: bool,
}

/// Work posted to the harness dispatcher, run only when the test asks for it.
#[derive(Clone, Default)]
struct TaskQueue(Arc<Mutex<VecDeque<Task>>>);
type Task = Box<dyn FnOnce() + Send>;

impl TaskQueue {
    fn dispatcher(&self) -> UiDispatcher {
        let queue = self.0.clone();
        UiDispatcher::new(move |task| queue.lock().unwrap().push_back(task))
    }
    fn pop(&self) -> Option<Task> {
        self.0.lock().unwrap().pop_front()
    }
    fn is_empty(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }
}

impl TestHarness {
    pub fn new(root: impl View) -> Self {
        let mut tree = UiTree::new();
        tree.set_clipboard(TestClipboard::default());
        Self::with_tree(root, tree)
    }

    /// Builds and renders a view using an explicit locale.
    pub fn with_localization(
        root: impl View,
        localization: sagui_core::localization::Localization,
    ) -> Self {
        Self::with_tree(root, UiTree::with_localization(localization))
    }

    /// Builds a view whose existing controls follow the locale signal.
    pub fn with_localization_signal(
        root: impl View,
        localization: sagui_core::reactive::RwSignal<sagui_core::localization::Localization>,
    ) -> Self {
        Self::with_tree(
            root,
            UiTree::with_localization_signal(localization.read_only()),
        )
    }

    fn with_tree(root: impl View, tree: UiTree) -> Self {
        TestBuilder::new(tree).mount(|| root)
    }
    pub fn with_size(mut self, width: f64, height: f64) -> Self {
        self.viewport = Size::new(width, height);
        self.force_frame();
        self
    }

    /// Replaces the tree's text measurer (e.g. a counting or fixed-advance measurer) and
    /// re-renders.
    pub fn with_text_measurer(
        mut self,
        measurer: impl sagui_core::render::TextMeasurer + 'static,
    ) -> Self {
        #[cfg(feature = "pixels")]
        assert!(
            self.pixels.is_none(),
            "cannot replace the pixel renderer text service"
        );
        self.tree.set_text_measurer(measurer);
        self.force_frame();
        self
    }

    fn force_frame(&mut self) {
        self.tree.layout(self.viewport);
        self.tree.paint(&mut self.render_list);
        // As a window host does, for the stand-in of a native view.
        self.tree.sync_native_views(&());
        let scale = self.tree.dpi_scale();
        let extent = |logical: f64| {
            let pixels = (logical * scale).round();
            assert!(
                pixels.is_finite() && pixels >= 1. && pixels <= u32::MAX as f64,
                "invalid viewport extent"
            );
            pixels as u32
        };
        let (width, height) = (extent(self.viewport.width), extent(self.viewport.height));
        let record = |renderer: &mut dyn Renderer| {
            renderer.begin_frame(width, height, scale, self.tree.theme().colors.window);
            renderer.replay(&self.render_list);
            renderer.end_frame();
        };
        record(&mut self.renderer);
        #[cfg(feature = "pixels")]
        if let Some(pixels) = &mut self.pixels {
            record(pixels);
        }
        self.tree.finish_frame(Default::default());
        if !self.repeated_keys
            && let Some(mistake) = sagui_core::diagnostics::mistakes::all().first()
        {
            panic!("{mistake}. `TestBuilder::allow_repeated_keys` lets a test go on.");
        }
    }

    pub fn bind_theme(
        mut self,
        theme: impl sagui_core::reactive::IntoReactive<sagui_core::style::Theme>,
    ) -> Self {
        self.tree.bind_theme(theme);
        self.pump_frame();
        self
    }

    /// Light, dark or the system's, as [`App::theme_mode`] does for a window.
    /// The system is what [`set_system_dark`](Self::set_system_dark) says.
    ///
    /// [`App::theme_mode`]: sagui_core::app::App::theme_mode
    pub fn theme_mode(
        mut self,
        mode: impl sagui_core::reactive::IntoReactive<sagui_core::style::ThemeMode>,
    ) -> Self {
        self.tree.set_theme_mode(mode);
        self.pump_frame();
        self
    }

    /// Stands for the system switching between light and dark.
    pub fn set_system_dark(&mut self, dark: bool) {
        self.tree.set_system_dark(Some(dark));
        self.pump_frame();
    }

    /// The theme in effect.
    pub fn theme(&self) -> sagui_core::style::Theme {
        self.tree.theme()
    }

    /// Stands for the window being minimised, or the page or activity going to
    /// the background, and coming back.
    pub fn set_window_hidden(&mut self, hidden: bool) {
        self.tree.set_window_hidden(hidden);
        self.pump_frame();
    }

    /// What the application asked of the system, and what it will be told.
    pub fn system(&self) -> FakeSystem {
        self.system.clone()
    }

    pub fn clock(&self) -> &VirtualClock {
        &self.clock
    }

    pub fn advance_time(&mut self, delta: Duration) {
        // Calls made since the last frame start counting before time moves.
        self.tree.tick_timers(self.clock.now());
        self.clock.advance(delta);
        self.touch.tick(&mut self.tree, self.clock.now());
        self.tree.tick_animations(self.clock.now());
        self.drain_tasks();
        self.pump_frame();
    }

    #[cfg(feature = "a11y")]
    pub fn accessibility_tree(&self) -> sagui_core::accesskit::TreeUpdate {
        self.tree.build_accessibility_update("Test Window")
    }

    #[cfg(feature = "a11y")]
    pub fn perform_accessibility_action(&mut self, req: sagui_core::accesskit::ActionRequest) {
        self.tree.handle_accessibility_action(&req);
        self.pump_frame();
    }

    pub fn bounds_of(&self, id: NodeId) -> Rect {
        self.tree.bounds(id).expect("unknown NodeId")
    }

    pub fn center_of(&self, id: NodeId) -> Point {
        self.tree.center_of(id).expect("unknown NodeId")
    }

    pub fn focused(&self) -> Option<NodeId> {
        self.tree.focused()
    }

    pub fn hit_test(&self, pos: Point) -> Option<NodeId> {
        self.tree.hit_test(pos)
    }

    pub fn move_to(&mut self, pos: Point) {
        self.tree.dispatch_event(&Event::PointerMove {
            pos,
            modifiers: Modifiers::empty(),
        });
        self.pump_frame();
    }

    pub fn click_at(&mut self, pos: Point) {
        self.tree.dispatch_event(&Event::PointerMove {
            pos,
            modifiers: Modifiers::empty(),
        });
        self.tree.dispatch_event(&Event::PointerDown {
            pos,
            button: MouseButton::Left,
            click_count: 1,
            modifiers: Modifiers::empty(),
        });
        self.tree.dispatch_event(&Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::empty(),
        });
        self.pump_frame();
    }

    pub fn click_at_with_modifiers(&mut self, pos: Point, modifiers: Modifiers) {
        self.tree
            .dispatch_event(&Event::PointerMove { pos, modifiers });
        self.tree.dispatch_event(&Event::PointerDown {
            pos,
            button: MouseButton::Left,
            click_count: 1,
            modifiers,
        });
        self.tree.dispatch_event(&Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers,
        });
        self.pump_frame();
    }

    pub fn click(&mut self, id: NodeId) {
        let center = self.center_of(id);
        self.click_at(center);
    }

    /// Deliver a raw event and commit a frame if the tree needs it.
    pub fn dispatch(&mut self, event: Event) {
        self.tree.dispatch_event(&event);
        self.pump_frame();
    }

    pub fn double_click_at(&mut self, pos: Point) {
        self.click_at(pos);
        self.tree.dispatch_event(&Event::PointerDown {
            pos,
            button: MouseButton::Left,
            click_count: 2,
            modifiers: Modifiers::empty(),
        });
        self.tree.dispatch_event(&Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::empty(),
        });
        self.pump_frame();
    }

    /// The title of a window from [`take_windows`](Self::take_windows), as it
    /// reads now. `None` for the window that the test mounted itself.
    ///
    /// ```
    /// use sagui_headless::TestApp;
    /// use sagui_widgets::button;
    /// use sagui_core::geometry::Size;
    ///
    /// let mut ui = TestApp::new(button("Log").on_click_with(|cx| {
    ///     cx.open_window("Log", Size::new(300.0, 200.0), button("Clear"));
    /// }));
    /// ui.by_text("Log").click();
    /// let log = ui.take_windows().remove(0);
    /// assert_eq!(log.window_title().as_deref(), Some("Log"));
    /// ```
    pub fn window_title(&self) -> Option<String> {
        self.tree.window_title()
    }

    pub fn take_window_commands(&mut self) -> Vec<sagui_core::tree::WindowCommand> {
        self.tree.take_window_commands()
    }

    pub fn right_click_at(&mut self, pos: Point) {
        self.tree.dispatch_event(&Event::PointerMove {
            pos,
            modifiers: Modifiers::empty(),
        });
        self.tree.dispatch_event(&Event::PointerDown {
            pos,
            button: MouseButton::Right,
            click_count: 1,
            modifiers: Modifiers::empty(),
        });
        self.tree.dispatch_event(&Event::PointerUp {
            pos,
            button: MouseButton::Right,
            modifiers: Modifiers::empty(),
        });
        self.pump_frame();
    }

    /// Sends one touch of finger `id` through the same gesture recognizer the platform
    /// hosts use, at the current virtual time.
    pub fn touch(&mut self, phase: TouchPhase, id: u64, pos: Point) {
        // As the hosts of touch screens do: a hold counts from here.
        self.tree.tick_timers(self.clock.now());
        self.touch.touch(
            &mut self.tree,
            phase,
            id,
            pos,
            self.clock.now(),
            Modifiers::empty(),
        );
        self.tree.tick_timers(self.clock.now());
        self.pump_frame();
    }

    /// Puts a finger down at `pos` and lifts it again.
    pub fn tap_at(&mut self, pos: Point) {
        self.touch(TouchPhase::Started, 0, pos);
        self.touch(TouchPhase::Ended, 0, pos);
    }

    /// Behaves as a touch screen does: holding opens menus, and text selected with a
    /// finger gets handles. Its bar with Copy needs `sagui_widgets::use_text_tools`.
    pub fn with_touch_screen(mut self) -> Self {
        self.tree.use_touch_screen();
        self.tree.use_overscroll();
        self
    }

    /// The Back gesture of a phone. Returns whether something handled it.
    pub fn go_back(&mut self) -> bool {
        let handled = self.tree.go_back();
        self.pump_frame();
        handled
    }

    /// Whether a released pan is still scrolling by momentum.
    pub fn is_flinging(&self) -> bool {
        self.touch.is_flinging()
    }

    pub fn has_open_popups(&self) -> bool {
        self.tree.has_open_popups()
    }

    pub fn wheel_at(&mut self, pos: Point, delta_x: f64, delta_y: f64) {
        self.tree.dispatch_event(&Event::PointerWheel {
            pos,
            delta_x,
            delta_y,
            modifiers: Modifiers::empty(),
        });
        self.pump_frame();
    }

    pub fn wheel_at_with_modifiers(
        &mut self,
        pos: Point,
        delta_x: f64,
        delta_y: f64,
        modifiers: Modifiers,
    ) {
        self.tree.dispatch_event(&Event::PointerWheel {
            pos,
            delta_x,
            delta_y,
            modifiers,
        });
        self.pump_frame();
    }

    pub fn press_key(&mut self, key: Key, modifiers: Modifiers) {
        self.tree.dispatch_event(&Event::KeyDown { key, modifiers });
        self.tree.dispatch_event(&Event::KeyUp { key, modifiers });
        self.pump_frame();
    }

    pub fn type_text(&mut self, text: &str) {
        self.tree.dispatch_event(&Event::TextInput(text.to_owned()));
        self.pump_frame();
    }

    /// Presses at `from`, moves to `to` in a few steps and releases there. This is
    /// also how a `draggable` view is dropped on a target.
    pub fn drag(&mut self, from: Point, to: Point) {
        self.drag_with_modifiers(from, to, Modifiers::empty());
    }

    /// [`drag`](Self::drag) with keys held, such as Ctrl to copy.
    pub fn drag_with_modifiers(&mut self, from: Point, to: Point, modifiers: Modifiers) {
        self.press_at(from);
        for step in 1..=4 {
            self.tree.dispatch_event(&Event::PointerMove {
                pos: from.lerp(to, f64::from(step) / 4.0),
                modifiers,
            });
            self.pump_frame();
        }
        self.tree.dispatch_event(&Event::PointerUp {
            pos: to,
            button: MouseButton::Left,
            modifiers,
        });
        self.pump_frame();
    }

    /// Moves to `pos` and holds the left button down there, for looking at a drag
    /// before [`release_at`](Self::release_at). Move with [`move_to`](Self::move_to).
    pub fn press_at(&mut self, pos: Point) {
        self.move_to(pos);
        self.dispatch(Event::PointerDown {
            pos,
            button: MouseButton::Left,
            click_count: 1,
            modifiers: Modifiers::empty(),
        });
    }

    /// Releases the left button at `pos`.
    pub fn release_at(&mut self, pos: Point) {
        self.dispatch(Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::empty(),
        });
    }

    /// Whether something is being dragged inside the window.
    pub fn is_dragging(&self) -> bool {
        self.tree.is_dragging()
    }

    /// Files from another application are over `pos`: paths, or
    /// [`PickedFile`](sagui_core::system::PickedFile)s.
    pub fn hover_files<F: Into<sagui_core::system::PickedFile>>(
        &mut self,
        pos: Point,
        files: impl IntoIterator<Item = F>,
    ) {
        let files = files.into_iter().map(Into::into).collect();
        self.tree.use_file_drop();
        self.dispatch(Event::FilesHovered { pos, files });
    }

    /// Drops files at `pos`, all in one event: paths, or
    /// [`PickedFile`](sagui_core::system::PickedFile)s, which can have contents without
    /// a file on disk.
    pub fn drop_files<F: Into<sagui_core::system::PickedFile>>(
        &mut self,
        pos: Point,
        files: impl IntoIterator<Item = F>,
    ) {
        let files = files.into_iter().map(Into::into).collect();
        self.tree.use_file_drop();
        self.dispatch(Event::FilesDropped { pos, files });
    }

    /// The hovering files left the window without being dropped.
    pub fn cancel_files(&mut self) {
        self.dispatch(Event::DragLeave);
    }

    pub fn clipboard_text(&mut self) -> Option<String> {
        self.tree.clipboard_mut().get_text()
    }

    /// The files last put on the clipboard with `Cx::clipboard_set_files`, if
    /// they are still there.
    pub fn clipboard_files(&mut self) -> Vec<std::path::PathBuf> {
        let data = self.tree.clipboard_mut().get_data();
        let names = data.get_bytes(clipboard::FILES);
        names.map_or_else(Vec::new, |names| {
            names
                .split(|&b| b == 0)
                .map(|name| String::from_utf8_lossy(name).into_owned().into())
                .collect()
        })
    }

    pub fn set_clipboard_text(&mut self, text: &str) {
        self.tree.clipboard_mut().set_text(text);
    }

    /// Runs everything posted to the tree's dispatcher, in posting order, then
    /// renders. Tasks posted by those tasks run too. A worker thread has only
    /// posted once its call returned, so join it first for a repeatable test.
    pub fn run_tasks(&mut self) {
        self.drain_tasks();
        self.pump_frame();
    }

    fn drain_tasks(&mut self) {
        // Re-read the queue each time: a task may post another one.
        for _ in 0..10_000 {
            let Some(task) = self.tasks.pop() else {
                return;
            };
            task();
        }
        panic!("the dispatcher queue keeps refilling itself");
    }

    pub fn pump_frame(&mut self) {
        self.tree.tick_timers(self.clock.now());
        if !self.tree.needs_redraw() {
            return;
        }
        self.force_frame();
    }

    pub fn commands(&self) -> &[RenderCommand] {
        &self.renderer.commands
    }

    pub fn drawn_texts(&self) -> Vec<&str> {
        self.renderer
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                RenderCommand::DrawText { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    pub fn frames_rendered(&self) -> u64 {
        self.renderer.frames_rendered
    }

    /// Last fully committed frame's diagnostics snapshot (layout/paint timings, node
    /// count, primitive stats) as published by the tree's out-of-band profiler.
    pub fn performance_stats(&self) -> &sagui_core::diagnostics::FramePerformanceStats {
        self.tree.performance_stats()
    }

    /// Captures a deterministic [`SmokeSnapshot`] of the current rendered frame for automated
    /// visual regression testing (equivalent to MewUI's `SmokeCapture`).
    pub fn smoke_capture(&self) -> SmokeSnapshot {
        SmokeSnapshot {
            viewport: self.viewport,
            node_count: self.tree.node_count(),
            stats: self.render_list.stats(),
            commands: self.renderer.commands.clone(),
        }
    }
}

/// Captured headless frame snapshot for automated regression tests (`SmokeCapture`).
#[derive(Debug, Clone, PartialEq)]
pub struct SmokeSnapshot {
    pub viewport: Size,
    pub node_count: usize,
    pub stats: sagui_core::render::RenderPrimitiveStats,
    pub commands: Vec<RenderCommand>,
}

impl SmokeSnapshot {
    /// Compares two RGBA pixel buffers with per-channel tolerance; returns count of differing pixels.
    /// Panics for unequal lengths or incomplete pixels. Check image dimensions separately.
    pub fn diff_rgba(a: &[u8], b: &[u8], tolerance: u8) -> usize {
        assert_eq!(a.len(), b.len(), "RGBA buffers have different lengths");
        assert_eq!(a.len() % 4, 0, "expected whole RGBA pixels");
        a.as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .filter(|(pa, pb)| (0..4).any(|c| pa[c].abs_diff(pb[c]) > tolerance))
            .count()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod code_indent_tests;
#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod handle_tests;

#[cfg(test)]
mod text_input_tests;
#[cfg(test)]
mod text_layout_tests;

#[cfg(test)]
mod touch_tests;

#[cfg(all(test, feature = "a11y"))]
mod system_tests;

#[cfg(test)]
mod layout_regressions;

#[cfg(test)]
mod control_regressions;

#[cfg(all(test, feature = "a11y"))]
mod driver_tests;

#[cfg(all(test, feature = "a11y"))]
mod drag_tests;

#[cfg(all(test, feature = "a11y"))]
mod data_tests;

#[cfg(all(test, feature = "a11y"))]
mod dialog_tests;

#[cfg(all(test, feature = "a11y"))]
mod popup_layer_tests;

#[cfg(all(test, feature = "a11y"))]
mod popup_placement_tests;

#[cfg(all(test, feature = "a11y"))]
mod popup_tests;

#[cfg(all(test, feature = "a11y"))]
mod control_fix_tests;

#[cfg(all(test, feature = "a11y"))]
mod read_only_tests;
#[cfg(test)]
mod text_model_tests;

#[cfg(all(test, feature = "a11y"))]
mod core_review_tests;
