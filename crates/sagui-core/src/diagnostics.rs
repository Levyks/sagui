//! Frame timing and draw-call diagnostics (equivalent to MewUI's `FramePerformanceStats`
//! and `RenderPrimitiveStats`).
//!
//! The tree accumulates layout/paint timings as it works and the platform host commits
//! host-side phases (tick, rasterize, present) through [`UiTree::finish_frame`]. Widgets
//! such as the DevTools overlay read the last *published* snapshot through
//! [`crate::render::PaintCx::diagnostics`] while painting, so diagnostics never flow
//! through the reactive graph and cannot cause self-invalidation loops.
//!
//! [`UiTree::finish_frame`]: crate::tree::UiTree::finish_frame

use crate::render::RenderPrimitiveStats;
use std::collections::VecDeque;

const MAX_SAMPLES: usize = 240;

/// Rolling frame performance telemetry.
///
/// `fps()` is the wall-clock rate at which frames are actually presented (frames are
/// produced on demand in a retained GUI, so an idle application legitimately shows low
/// or zero FPS). `avg_frame_ms()`/`p95_frame_ms()` are the *cost* of producing one frame
/// once work is required — the number to optimize.
#[derive(Debug, Clone, Default)]
pub struct FramePerformanceStats {
    frame_times_ms: VecDeque<f64>,
    frame_deltas_ms: VecDeque<f64>,
    pub frame_count: u64,
    pub last_frame_ms: f64,
    pub last_tick_ms: f64,
    pub last_layout_ms: f64,
    pub last_paint_ms: f64,
    pub last_render_ms: f64,
    pub last_rasterize_ms: f64,
    pub last_present_ms: f64,
    /// Whether the last frame actually ran a measure/arrange pass (vs pure repaint).
    pub layout_ran: bool,
    /// Arranged children escaping a non-clipping parent's bounds in the last laid-out frame.
    /// Zero means the tree's overflow is either absent or intentionally clipped.
    pub overflow_count: u32,
    pub first_overflow: Option<(crate::id::NodeId, f64, f64)>,
    pub node_count: usize,
    pub primitives: RenderPrimitiveStats,
}

impl FramePerformanceStats {
    pub fn new() -> Self {
        Self::default()
    }

    /// Const empty snapshot backing `PaintCx` when no tree diagnostics are available.
    pub(crate) const fn const_empty() -> Self {
        Self {
            frame_times_ms: VecDeque::new(),
            frame_deltas_ms: VecDeque::new(),
            frame_count: 0,
            last_frame_ms: 0.0,
            last_tick_ms: 0.0,
            last_layout_ms: 0.0,
            last_paint_ms: 0.0,
            last_render_ms: 0.0,
            last_rasterize_ms: 0.0,
            last_present_ms: 0.0,
            layout_ran: false,
            overflow_count: 0,
            first_overflow: None,
            node_count: 0,
            primitives: RenderPrimitiveStats::const_empty(),
        }
    }

    /// Records one frame with the basic phase split (compatibility helper for tests).
    pub fn record_frame(
        &mut self,
        total_ms: f64,
        layout_ms: f64,
        paint_ms: f64,
        node_count: usize,
        primitives: RenderPrimitiveStats,
    ) {
        self.frame_count += 1;
        self.last_frame_ms = total_ms;
        self.last_layout_ms = layout_ms;
        self.last_paint_ms = paint_ms;
        self.layout_ran = layout_ms > 0.0;
        self.node_count = node_count;
        self.primitives = primitives;
        if self.frame_times_ms.len() >= MAX_SAMPLES {
            self.frame_times_ms.pop_front();
        }
        self.frame_times_ms.push_back(total_ms);
    }

    /// Average cost of producing one frame over the rolling window.
    pub fn avg_frame_ms(&self) -> f64 {
        if self.frame_times_ms.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.frame_times_ms.iter().sum();
        sum / self.frame_times_ms.len() as f64
    }

    pub fn p95_frame_ms(&self) -> f64 {
        if self.frame_times_ms.is_empty() {
            return 0.0;
        }
        let mut sorted: Vec<f64> = self.frame_times_ms.iter().copied().collect();
        crate::sort_f64(&mut sorted);
        let idx = ((sorted.len() as f64 * 0.95).floor() as usize).min(sorted.len() - 1);
        sorted[idx]
    }

    /// Wall-clock presentation rate over the rolling window. This measures how often
    /// frames are actually produced, not how fast they *could* be — in an idle on-demand
    /// GUI it correctly trends toward zero.
    pub fn fps(&self) -> f64 {
        if !self.frame_deltas_ms.is_empty() {
            let sum: f64 = self.frame_deltas_ms.iter().sum();
            let avg = sum / self.frame_deltas_ms.len() as f64;
            return if avg <= 0.001 { 0.0 } else { 1000.0 / avg };
        }
        let avg = self.avg_frame_ms();
        if avg <= 0.001 { 0.0 } else { 1000.0 / avg }
    }
}

/// Host-side per-frame phases the tree cannot measure itself (milliseconds).
#[derive(Debug, Clone, Copy, Default)]
pub struct HostFrameTimings {
    /// Animation/reactive tick time.
    pub tick_ms: f64,
    /// Total backend `render_frame` time (rasterize + present).
    pub render_ms: f64,
    /// Backend rasterization portion of `render_ms`, when the backend reports it.
    pub rasterize_ms: f64,
    /// Backend present/copy portion of `render_ms`, when the backend reports it.
    pub present_ms: f64,
}

/// Per-tree diagnostics accumulator. The tree records the phases it owns while they
/// happen; `finish_frame` publishes one coherent snapshot of the completed frame, so a
/// paint-time reader never observes a half-updated frame.
#[derive(Debug)]
pub(crate) struct FrameDiagnostics {
    published: FramePerformanceStats,
    pending_layout_ms: f64,
    pending_paint_ms: f64,
    pending_layout_ran: bool,
    last_layout_overflow_count: u32,
    first_overflow: Option<(crate::id::NodeId, f64, f64)>,
    pending_node_count: usize,
    pending_primitives: RenderPrimitiveStats,
    last_completion: Option<web_time::Instant>,
}

impl FrameDiagnostics {
    pub(crate) fn new() -> Self {
        Self {
            published: FramePerformanceStats::new(),
            pending_layout_ms: 0.0,
            pending_paint_ms: 0.0,
            pending_layout_ran: false,
            last_layout_overflow_count: 0,
            first_overflow: None,
            pending_node_count: 0,
            pending_primitives: RenderPrimitiveStats::default(),
            last_completion: None,
        }
    }

    pub(crate) fn record_layout(&mut self, ms: f64, ran: bool) {
        self.pending_layout_ms += ms;
        self.pending_layout_ran |= ran;
    }

    pub(crate) fn record_overflow(
        &mut self,
        count: u32,
        first: Option<(crate::id::NodeId, f64, f64)>,
    ) {
        self.first_overflow = first;
        self.last_layout_overflow_count = count;
    }

    pub(crate) fn record_paint(
        &mut self,
        ms: f64,
        node_count: usize,
        primitives: RenderPrimitiveStats,
    ) {
        self.pending_paint_ms += ms;
        self.pending_node_count = node_count;
        self.pending_primitives = primitives;
    }

    pub(crate) fn finish_frame(&mut self, host: HostFrameTimings) {
        let now = web_time::Instant::now();
        let delta_ms = self
            .last_completion
            .map(|prev| now.duration_since(prev).as_secs_f64() * 1000.0)
            .filter(|delta| *delta > 0.0);
        self.last_completion = Some(now);

        let total = host.tick_ms + self.pending_layout_ms + self.pending_paint_ms + host.render_ms;

        let published = &mut self.published;
        published.frame_count += 1;
        published.last_frame_ms = total;
        published.last_tick_ms = host.tick_ms;
        published.last_layout_ms = self.pending_layout_ms;
        published.last_paint_ms = self.pending_paint_ms;
        published.last_render_ms = host.render_ms;
        published.last_rasterize_ms = host.rasterize_ms;
        published.last_present_ms = host.present_ms;
        published.layout_ran = self.pending_layout_ran;
        published.overflow_count = self.last_layout_overflow_count;
        published.first_overflow = self.first_overflow;
        published.node_count = self.pending_node_count;
        published.primitives = self.pending_primitives;
        if published.frame_times_ms.len() >= MAX_SAMPLES {
            published.frame_times_ms.pop_front();
        }
        published.frame_times_ms.push_back(total);
        if let Some(delta) = delta_ms {
            if published.frame_deltas_ms.len() >= MAX_SAMPLES {
                published.frame_deltas_ms.pop_front();
            }
            published.frame_deltas_ms.push_back(delta);
        }

        self.pending_layout_ms = 0.0;
        self.pending_paint_ms = 0.0;
        self.pending_layout_ran = false;
    }

    pub(crate) fn published(&self) -> &FramePerformanceStats {
        &self.published
    }
}

/// What the application got wrong and a widget copes with, such as two rows with
/// the same key. Widgets tell in debug builds only. A test fails when there is one,
/// and the inspector lists them.
#[doc(hidden)]
pub mod mistakes {
    use std::{cell::RefCell, rc::Rc, rc::Weak};

    /// Stands as long as the widget keeps what [`tell`] gave it.
    #[derive(Clone)]
    pub struct Mistake {
        pub widget: &'static str,
        pub what: String,
        pub source: Option<String>,
    }

    thread_local! {
        static TOLD: RefCell<Vec<(Mistake, Weak<()>)>> = const { RefCell::new(Vec::new()) };
    }

    impl std::fmt::Display for Mistake {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "sagui: {}", self.what)?;
            match &self.source {
                Some(source) => write!(f, " ({source})"),
                None => Ok(()),
            }
        }
    }

    /// Prints it, and lists it until the result is dropped.
    pub fn tell(mistake: Mistake) -> Rc<()> {
        eprintln!("{mistake}");
        let stands = Rc::new(());
        TOLD.with(|told| {
            told.borrow_mut().push((mistake, Rc::downgrade(&stands)));
        });
        stands
    }

    /// Those that stand on this thread.
    pub fn all() -> Vec<Mistake> {
        TOLD.with(|told| {
            let mut told = told.borrow_mut();
            told.retain(|(_, stands)| stands.strong_count() > 0);
            told.iter().map(|(mistake, _)| mistake.clone()).collect()
        })
    }
}
