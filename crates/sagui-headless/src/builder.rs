use super::*;
use sagui_core::{localization::Localization, render::TextMeasurer, style::Theme};

/// Configures the environment before invoking the root builder.
pub struct TestBuilder {
    tree: UiTree,
    viewport: Size,
    clock: VirtualClock,
    tasks: TaskQueue,
    system: FakeSystem,
    repeated_keys: bool,
    #[cfg(feature = "pixels")]
    renderer: Option<sagui_sw::SoftwareRenderer>,
}
impl TestBuilder {
    pub(super) fn new(tree: UiTree) -> Self {
        let tasks = TaskQueue::default();
        let system = FakeSystem::new(tasks.dispatcher());
        system.install();
        Self::sharing(tree, tasks, system)
    }
    /// Another window of an application: the same event loop and system.
    pub(super) fn sharing(mut tree: UiTree, tasks: TaskQueue, system: FakeSystem) -> Self {
        tree.set_clipboard(crate::clipboard::TestClipboard::default());
        tree.set_redact_secrets(true);
        // Tests see where things end up, unless they ask to watch them move.
        tree.set_reduced_motion(true);
        tree.set_dispatcher(tasks.dispatcher());
        Self {
            tasks,
            system,
            tree,
            viewport: Size::new(400., 300.),
            clock: VirtualClock::new(),
            repeated_keys: false,
            #[cfg(feature = "pixels")]
            renderer: None,
        }
    }
    pub fn size(mut self, w: impl Into<f64>, h: impl Into<f64>) -> Self {
        self.viewport = Size::new(w.into(), h.into());
        self
    }
    /// Tests run with reduced motion, so that transitions are already over in
    /// every frame. Pass `false` to step through them with `advance_time`.
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.tree.set_reduced_motion(reduced);
        self
    }
    pub fn scale(mut self, scale: f64) -> Self {
        assert!(
            scale.is_finite() && scale > 0.,
            "scale must be finite and positive"
        );
        self.tree.set_dpi_scale(scale);
        self
    }
    pub fn theme(mut self, theme: Theme) -> Self {
        self.tree.set_theme(theme);
        self
    }
    pub fn locale(mut self, locale: Localization) -> Self {
        self.tree.set_localization(locale);
        self
    }
    /// Disable only with synthetic values when testing password reveal.
    pub fn redact_secrets(mut self, enabled: bool) -> Self {
        self.tree.set_redact_secrets(enabled);
        self
    }
    /// Fixes the date that calendars and date fields take for today.
    pub fn today(mut self, year: i32, month: u8, day: u8) -> Self {
        self.tree.set_today_source(move || (year, month, day));
        self
    }
    /// Fixes what `sagui::utc_offset` answers on this thread, in seconds, so that times
    /// read the same on every computer. Tests of other threads are not concerned.
    pub fn utc_offset(self, seconds: i32) -> Self {
        sagui_core::host::fix_utc_offset(Some(seconds));
        self
    }
    /// Lets the test go on when two rows of a list, table, select or tree have the
    /// same key. It fails otherwise in a debug build, as this is a mistake that a
    /// user hardly sees: both rows are shown, and choosing one chooses the other.
    pub fn allow_repeated_keys(mut self) -> Self {
        self.repeated_keys = true;
        self
    }
    pub fn clipboard(mut self, text: &str) -> Self {
        self.tree.clipboard_mut().set_text(text);
        self
    }
    pub fn clock(mut self, clock: VirtualClock) -> Self {
        self.clock = clock;
        self
    }
    pub fn text_measurer(mut self, m: impl TextMeasurer + 'static) -> Self {
        #[cfg(feature = "pixels")]
        assert!(
            self.renderer.is_none(),
            "pixel snapshots must use the renderer's text service"
        );
        self.tree.set_text_measurer(m);
        self
    }

    #[cfg(feature = "pixels")]
    pub fn pixels(self) -> Self {
        self.software(sagui_sw::SoftwareRenderer::default())
    }

    #[cfg(feature = "pixels")]
    pub fn software(mut self, renderer: sagui_sw::SoftwareRenderer) -> Self {
        self.tree.set_text_measurer(renderer.text_measurer());
        self.renderer = Some(renderer);
        self
    }

    pub fn mount<V: View>(mut self, build: impl FnOnce() -> V) -> TestApp {
        sagui_core::host::accept_pc_shortcuts();
        let root = self.tree.mount(|tree| build().build(tree));
        self.tree.set_root(root);
        let mut app = TestHarness {
            tree: self.tree,
            viewport: self.viewport,
            clock: self.clock,
            render_list: RenderList::new(),
            renderer: RecordingRenderer::new(),
            touch: TouchGesture::new(),
            tasks: self.tasks,
            system: self.system,
            repeated_keys: self.repeated_keys,
            #[cfg(feature = "pixels")]
            pixels: self.renderer,
        };
        app.force_frame();
        app
    }
}

impl TestHarness {
    pub fn builder() -> TestBuilder {
        TestBuilder::new(UiTree::new())
    }
    /// Whether the last frame left a transition unfinished, so that a real
    /// window would draw another.
    pub fn is_animating(&self) -> bool {
        self.tree.is_animating()
    }
    /// How soon a real window would draw the frame after the last one, or
    /// `None` when nothing in view moves. See `UiTree::next_frame_in`.
    pub fn next_frame_in(&self) -> Option<Duration> {
        self.tree.next_frame_in()
    }
    /// Mount pending secondary windows with their requested logical size,
    /// inheriting locale, scale and the current theme from the opener.
    pub fn take_windows(&mut self) -> Vec<TestApp> {
        self.tree
            .take_new_window_requests()
            .into_iter()
            .map(|request| {
                // Child windows post to the opener's queue and ask the same
                // system, as they share one event loop on a real host.
                let (tasks, system) = (self.tasks.clone(), self.system.clone());
                let mut tree = self.tree.new_child_tree();
                tree.set_window_title(request.title);
                let mut builder = TestBuilder::sharing(tree, tasks, system);
                builder.repeated_keys = self.repeated_keys;
                builder
                    .size(request.size.width, request.size.height)
                    .scale(self.tree.dpi_scale())
                    .theme(self.tree.theme())
                    .clock(self.clock.clone())
                    .mount(|| RootFactory(request.builder))
            })
            .collect()
    }
    pub fn set_theme(&mut self, theme: Theme) {
        self.tree.set_theme(theme);
        self.pump_frame();
    }
    pub fn set_scale(&mut self, scale: f64) {
        assert!(scale.is_finite() && scale > 0.);
        self.tree.set_dpi_scale(scale);
        self.pump_frame();
    }
    pub fn resize(&mut self, w: impl Into<f64>, h: impl Into<f64>) {
        self.viewport = Size::new(w.into(), h.into());
        self.force_frame();
    }
    pub fn replay_into(&self, renderer: &mut impl Renderer) {
        let (w, h) = self.renderer.last_size;
        renderer.begin_frame(
            w,
            h,
            self.renderer.last_dpi_scale,
            self.renderer.last_clear.unwrap(),
        );
        renderer.replay(&self.render_list);
        renderer.end_frame();
    }

    /// Advance at most two seconds of virtual time. Posted tasks run, and a
    /// debounced callback due within the budget fires. Panics if something is
    /// still moving, such as a spinner, which never stops: sample those with
    /// advance_time instead.
    #[track_caller]
    pub fn run_until_idle(&mut self) {
        self.run_until_idle_for(Duration::from_secs(2));
    }

    #[track_caller]
    pub fn run_until_idle_for(&mut self, budget: Duration) {
        let start = self.clock.now();
        loop {
            self.drain_tasks();
            self.pump_frame();
            let active = self.tree.tick_animations(self.clock.now());
            self.pump_frame();
            let timer_due = self
                .tree
                .tick_timers(self.clock.now())
                .is_some_and(|at| at <= start + budget);
            if !active
                && !self.is_flinging()
                && !self.tree.needs_redraw()
                && !self.tree.is_animating()
                && self.tasks.is_empty()
                && !timer_due
            {
                return;
            }
            let remaining = budget.saturating_sub(self.clock.now() - start);
            assert!(
                !remaining.is_zero(),
                "UI still active after {budget:?}. Spinners and other endless animations never \
                 settle: sample them with advance_time. Animating: [{}], fling {}, pending frame {}",
                self.tree
                    .animation_owners()
                    .iter()
                    .map(|&id| self.tree.node_path(id))
                    .collect::<Vec<_>>()
                    .join(", "),
                self.is_flinging(),
                self.tree.needs_redraw()
            );
            self.clock.advance(remaining.min(Duration::from_millis(16)));
            self.touch.tick(&mut self.tree, self.clock.now());
        }
    }

    #[track_caller]
    pub fn expect_no_overflow(&self) {
        assert_eq!(
            self.performance_stats().overflow_count,
            0,
            "layout overflow at {:?}\n{}",
            self.viewport,
            self.tree.overflow_report()
        );
    }
}

struct RootFactory(Box<dyn FnOnce(&mut UiTree) -> sagui_core::id::NodeId>);
impl View for RootFactory {
    fn build(self, tree: &mut UiTree) -> sagui_core::id::NodeId {
        (self.0)(tree)
    }
}
