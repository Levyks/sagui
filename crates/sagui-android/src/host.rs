//! One sagui window in an Android view: the tree, its input and its frames. Nothing
//! here calls Java, so it is tested on the desktop.

use crate::encode::Encoder;
use crate::text::{Fonts, SharedText};
use sagui_core::color::{Brush, Color};
use sagui_core::event::{ClickTracker, Event, Key, Modifiers, MouseButton};
use sagui_core::geometry::{Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::platform::{AppConfig, Clipboard, RootBuilder, UiDispatcher};
use sagui_core::reactive::{SignalObserver, observe_writes};
use sagui_core::render::{RenderCommand, RenderList};
use sagui_core::touch::{TouchGesture, TouchPhase};
use sagui_core::tree::{Haptic, TextInputKind, UiTree, WindowCommand};
use std::any::Any;
use std::cell::Cell;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::Duration;

thread_local! {
    static PANIC: Cell<Option<Box<dyn Any + Send>>> = const { Cell::new(None) };
}

/// Runs the start function for `sagui::android_main!`. A panic must not leave its
/// `extern "C"` function, which would abort, so it is kept for [`carry_on`].
pub fn start(run: fn()) {
    if let Err(panic) = catch_unwind(AssertUnwindSafe(run)) {
        PANIC.set(Some(panic));
    }
}

/// Goes on with a panic that [`start`] caught, where it can reach Java.
pub(crate) fn carry_on() {
    if let Some(panic) = PANIC.take() {
        resume_unwind(panic);
    }
}

/// What the system lends to the application.
pub struct System {
    pub fonts: Box<dyn Fonts>,
    pub clipboard: Box<dyn Clipboard>,
    pub dispatcher: UiDispatcher,
    /// Asks for [`Host::state`] to be looked at again.
    pub wake: Box<dyn Fn()>,
    pub dark: bool,
    pub reduced_motion: bool,
    /// The size of text chosen in the system's settings.
    pub text_scale: f32,
}

/// What the view should do now. The bits are read in `SaguiView.java`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State(pub u64);

impl State {
    pub const REDRAW: u64 = 1;
    /// The Back gesture is ours: something is open that it closes.
    pub const TAKES_BACK: u64 = 1 << 1;
    /// The bars around the window need light icons.
    pub const DARK: u64 = 1 << 2;
    /// A text field has the focus.
    pub const TYPING: u64 = 1 << 3;
    /// The keyboard may read and correct the field's text.
    pub const MIRRORED: u64 = 1 << 4;
    /// The user tapped the focused field.
    pub const SHOW_KEYBOARD: u64 = 1 << 5;
    pub const CLOSE: u64 = 1 << 6;
    /// A finger moves an end of selected text, at `Host::magnified`.
    pub const MAGNIFY: u64 = 1 << 7;
    const KIND_AT: u32 = 8;
    /// Counts changes of the focused field.
    const FIELD_AT: u32 = 16;
    /// Which vibration to play, 0 for none.
    const HAPTIC_AT: u32 = 24;
    /// Milliseconds to the next timer, plus one.
    const TIMER_AT: u32 = 32;
}

struct Boxed(Box<dyn Fonts>);

impl Fonts for Boxed {
    fn define(
        &self,
        id: u32,
        family: Option<&str>,
        mono: bool,
        font: &sagui_core::style::FontSpec,
    ) {
        self.0.define(id, family, mono, font);
    }
    fn metrics(&self, id: u32, size: f32) -> (f32, f32) {
        self.0.metrics(id, size)
    }
    fn width(&self, id: u32, size: f32, text: &str) -> f32 {
        self.0.width(id, size, text)
    }
}

struct SharedClipboard(Box<dyn Clipboard>);

impl Clipboard for SharedClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.0.get_text()
    }
    fn set_text(&mut self, text: &str) {
        self.0.set_text(text);
    }
}

pub struct Host {
    pub(crate) tree: UiTree,
    _writes: SignalObserver,
    touch: TouchGesture,
    pub(crate) list: RenderList,
    encoder: Encoder,
    #[cfg(all(feature = "inspect", debug_assertions))]
    pub(crate) text: SharedText,
    pub(crate) background: Option<Color>,
    edge: Color,
    on_closing: Option<Box<dyn FnMut() -> bool>>,
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    pub(crate) title: String,
    /// Logical, without the parts under bars and the keyboard.
    size: Size,
    now: Duration,
    deadline: Option<Duration>,
    clicks: ClickTracker,
    /// Where the finger went down, while it may still be tapping.
    tap: Option<Point>,
    show_keyboard: bool,
    reveal: bool,
    /// A widget moves by itself, such as a spinner.
    ticking: bool,
    /// When a slow movement, such as a pulse, wants its next frame.
    frame_due: Option<Duration>,
    closing: bool,
    field: Option<(NodeId, TextInputKind)>,
    field_changes: u8,
    /// The text the view was last told of or changed itself.
    told: Option<String>,
    #[cfg(all(feature = "inspect", debug_assertions))]
    pub(crate) inspector: Option<crate::inspect::Inspector>,
}

pub fn byte_at(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (at, c) in text.char_indices() {
        if seen >= units {
            return at;
        }
        seen += c.len_utf16();
    }
    text.len()
}

pub fn units_at(text: &str, byte: usize) -> usize {
    let end = (0..=byte.min(text.len()))
        .rev()
        .find(|&at| text.is_char_boundary(at));
    text[..end.unwrap_or(0)].encode_utf16().count()
}

impl Host {
    pub fn new(config: AppConfig, build: Option<RootBuilder>, system: System) -> Self {
        let mut tree = match (config.localization_signal, config.localization) {
            (Some(signal), _) => UiTree::with_localization_signal(signal),
            (None, Some(localization)) => UiTree::with_localization(localization),
            (None, None) => UiTree::new(),
        };
        // A write from outside an event, such as in a timer, must wake the view.
        let writes = observe_writes(system.wake);
        tree.set_dispatcher(system.dispatcher.clone());
        tree.set_reduced_motion(config.reduced_motion.unwrap_or(system.reduced_motion));
        tree.set_today_source(crate::today::local_today);
        tree.set_backend_name("android");
        tree.set_text_scale(system.text_scale);
        tree.use_touch_screen();
        tree.use_overscroll();
        let text = SharedText::new(Boxed(system.fonts));
        tree.set_text_measurer(text.clone());
        tree.set_clipboard(SharedClipboard(system.clipboard));
        tree.set_theme_source(config.theme);
        if let Some(mode) = config.theme_mode {
            tree.set_theme_mode(mode);
        }
        tree.set_system_dark(Some(system.dark));
        if let Some(prepare) = config.prepare_tree {
            prepare(&mut tree);
        }
        if let Some(ready) = config.on_dispatcher_ready {
            ready(system.dispatcher);
        }
        if let Some(build) = build {
            let root = build(&mut tree);
            tree.set_root(root);
        }
        if let Some(mut told) = config.on_backend {
            told("android", None);
        }
        Self {
            tree,
            _writes: writes,
            touch: TouchGesture::new(),
            list: RenderList::new(),
            #[cfg(all(feature = "inspect", debug_assertions))]
            text: text.clone(),
            encoder: Encoder::new(text),
            background: config.background,
            edge: Color::TRANSPARENT,
            on_closing: config.on_closing,
            title: config.title,
            size: Size::ZERO,
            now: Duration::ZERO,
            deadline: None,
            clicks: ClickTracker::default(),
            tap: None,
            show_keyboard: false,
            reveal: false,
            ticking: false,
            frame_due: None,
            closing: false,
            field: None,
            field_changes: 0,
            told: None,
            #[cfg(all(feature = "inspect", debug_assertions))]
            inspector: None,
        }
    }

    /// A new view took over: it has none of our images and knows no text.
    pub fn attach(&mut self) {
        self.encoder.reset();
        self.told = None;
        self.field_changes = self.field_changes.wrapping_add(1);
        // What closed the last view must not close this one.
        self.closing = false;
        self.tree.cancel_close_request();
        self.tree.take_window_commands();
        self.tree.set_window_hidden(false);
        self.tree.invalidate_all_paint();
    }

    pub fn set_look(&mut self, dark: bool, text_scale: f32) {
        self.tree.set_system_dark(Some(dark));
        self.tree.set_text_scale(text_scale);
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        self.tree.set_window_hidden(hidden);
    }

    /// Milliseconds a finger rests for a long press, from the system's settings.
    pub fn set_hold_time(&mut self, ms: i32) {
        let ms = ms.max(1).unsigned_abs();
        self.tree.set_hold_time(Duration::from_millis(ms.into()));
    }

    /// Where the text is that a finger hides while it moves an end of the selection.
    pub fn magnified(&self) -> Point {
        self.tree.magnified().unwrap_or(Point::ORIGIN)
    }

    /// The colour to continue behind the bars: the window's own, under whatever
    /// fills the whole window, such as what a dialog dims it with.
    pub fn edge_color(&self) -> Color {
        self.edge
    }

    fn find_edge(&self) -> Color {
        let mut edge = self.clear_color();
        let mut clips = 0;
        for command in self.list.commands() {
            match command {
                RenderCommand::PushClip(_) => clips += 1,
                RenderCommand::PopClip => clips -= 1,
                RenderCommand::FillRect {
                    rect,
                    brush: Brush::Solid(over),
                } if clips == 0
                    && rect.x0 <= 0.0
                    && rect.y0 <= 0.0
                    && rect.x1 >= self.size.width
                    && rect.y1 >= self.size.height =>
                {
                    let mix = |a: u8, b: u8| {
                        let alpha = u32::from(over.a);
                        ((u32::from(a) * (255 - alpha) + u32::from(b) * alpha + 127) / 255) as u8
                    };
                    edge = Color::rgba(
                        mix(edge.r, over.r),
                        mix(edge.g, over.g),
                        mix(edge.b, over.b),
                        255,
                    );
                }
                _ => {}
            }
        }
        edge
    }

    /// What the window is cleared to before a frame.
    pub fn clear_color(&self) -> Color {
        self.background
            .unwrap_or_else(|| self.tree.theme().colors.window)
    }

    /// Lays out and paints a frame of `width` by `height` physical pixels.
    pub fn frame(&mut self, now: Duration, width: f64, height: f64, scale: f64) -> &[u32] {
        self.now = now;
        self.touch.tick(&mut self.tree, now);
        self.ticking = self.tree.tick_animations(now);
        self.tree.set_dpi_scale(scale);
        let size = Size::new(width / scale, height / scale);
        // The keyboard opened over the field, or a tap opened it.
        let shrunk = size.height < self.size.height;
        self.size = size;
        self.tree.layout(size);
        if (shrunk || std::mem::take(&mut self.reveal)) && self.typing().is_some() {
            self.tree
                .reveal_ime_caret(Rect::from_origin_size(Point::ORIGIN, size));
            self.tree.layout(size);
        }
        self.tree.paint(&mut self.list);
        // A view of the system's, such as a web page, learns here that it cannot
        // be shown: there is nothing to put it in.
        self.tree.sync_native_views(&());
        #[cfg(all(feature = "inspect", debug_assertions))]
        self.mark();
        self.edge = self.find_edge();
        self.tree.take_dirty_region();
        // A wait longer than a screen's frame is slept through on a timer.
        self.frame_due = self
            .tree
            .next_frame_in()
            .filter(|wait| *wait > Duration::from_millis(16))
            .map(|wait| now + wait);
        self.tree.finish_frame(Default::default());
        self.encoder
            .encode(&self.list, scale, self.tree.overscroll())
    }

    /// Whether the last frame must be followed by another.
    fn moving(&self) -> bool {
        let soon = |wait| wait <= Duration::from_millis(16);
        self.ticking || self.touch.is_flinging() || self.tree.next_frame_in().is_some_and(soon)
    }

    fn typing(&self) -> Option<(NodeId, TextInputKind)> {
        // Only text widgets have a caret to place a keyboard at.
        self.tree.ime_cursor_area()?;
        Some((self.tree.focused()?, self.tree.text_input_kind()))
    }

    pub fn state(&mut self, now: Duration) -> State {
        self.now = now;
        self.tree.process_reactive_updates();
        self.deadline = self.tree.tick_timers(now);
        let mut bits = 0;
        let mut set = |on: bool, bit: u64| bits |= if on { bit } else { 0 };
        let mut close = self.tree.close_requested();
        for command in self.tree.take_window_commands() {
            close |= matches!(command, WindowCommand::Close);
        }
        if !self.tree.take_new_window_requests().is_empty() {
            crate::warn("an Android application has one window; use a dialog instead");
        }
        if close && !self.closing {
            // As on the desktop, `App::on_closing` may refuse.
            self.closing = self.on_closing.as_mut().is_none_or(|ask| ask());
            if !self.closing {
                self.tree.cancel_close_request();
            }
        }
        set(self.closing, State::CLOSE);
        let due = self.frame_due.is_some_and(|at| at <= now);
        if !due {
            self.deadline = [self.deadline, self.frame_due].into_iter().flatten().min();
        }
        set(
            self.tree.needs_redraw() || self.moving() || due,
            State::REDRAW,
        );
        set(self.takes_back(), State::TAKES_BACK);
        set(self.tree.theme().dark, State::DARK);
        let field = self.typing();
        if field != self.field {
            self.field = field;
            self.field_changes = self.field_changes.wrapping_add(1);
            self.told = None;
        }
        let show = std::mem::take(&mut self.show_keyboard);
        if let Some((_, kind)) = field {
            set(true, State::TYPING);
            set(self.tree.text_input_state().is_some(), State::MIRRORED);
            set(show, State::SHOW_KEYBOARD);
            let kind: u64 = match kind {
                TextInputKind::Password => 1,
                TextInputKind::Decimal => 2,
                TextInputKind::Multiline => 3,
                TextInputKind::Code => 4,
                _ => 0,
            };
            bits |= kind << State::KIND_AT;
        }
        if self.tree.magnified().is_some() {
            bits |= State::MAGNIFY;
        }
        let haptic: u64 = match self.tree.take_haptic() {
            None => 0,
            Some(Haptic::LongPress) => 1,
            Some(Haptic::Tick) => 2,
            Some(Haptic::Confirm) => 3,
            Some(_) => 4,
        };
        bits |= haptic << State::HAPTIC_AT;
        bits |= u64::from(self.field_changes) << State::FIELD_AT;
        if let Some(at) = self.deadline {
            let wait = at.saturating_sub(now).as_millis().min(0x7fff_fffe) as u64;
            bits |= (wait + 1) << State::TIMER_AT;
        }
        State(bits)
    }

    fn takes_back(&self) -> bool {
        #[cfg(all(feature = "inspect", debug_assertions))]
        if self.picking() {
            return true;
        }
        self.tree.can_go_back() || self.on_closing.is_some()
    }

    /// The Back gesture. Returns whether the application may be left.
    pub fn back(&mut self) -> bool {
        #[cfg(all(feature = "inspect", debug_assertions))]
        if self.stop_picking() {
            return false;
        }
        if self.tree.go_back() {
            return false;
        }
        self.on_closing.as_mut().is_none_or(|ask| ask())
    }

    pub fn touch(&mut self, phase: TouchPhase, finger: u64, pos: Point, now: Duration) {
        self.now = now;
        #[cfg(all(feature = "inspect", debug_assertions))]
        if self.picks_by_touch(phase, pos) {
            return;
        }
        if phase == TouchPhase::Started {
            self.tap = Some(pos);
        }
        // A hold counts from the touch, and is over when its time is, also if no frame
        // came in between.
        self.tree.tick_timers(now);
        self.touch
            .touch(&mut self.tree, phase, finger, pos, now, Modifiers::empty());
        self.tree.tick_timers(now);
        // Asked before it is over, when the gesture still knows.
        if self.touch.claim().is_some() && phase == TouchPhase::Moved {
            self.tap = None;
        }
        if phase == TouchPhase::Ended
            && self.tap.take().is_some()
            && let Some((id, _)) = self.typing()
            && self.tree.bounds(id).is_some_and(|b| b.contains(pos))
        {
            self.show_keyboard = true;
            self.reveal = true;
        }
    }

    /// A mouse or a trackpad.
    pub fn pointer(&mut self, event: Pointer, pos: Point, modifiers: Modifiers, now: Duration) {
        self.now = now;
        #[cfg(all(feature = "inspect", debug_assertions))]
        if self.picks_by_pointer(event, pos) {
            return;
        }
        let event = match event {
            Pointer::Move => Event::PointerMove { pos, modifiers },
            Pointer::Leave => Event::PointerLeave,
            Pointer::Down(button) => Event::PointerDown {
                pos,
                button,
                click_count: self.clicks.press(now, pos, button, 4.0),
                modifiers,
            },
            Pointer::Up(button) => Event::PointerUp {
                pos,
                button,
                modifiers,
            },
            Pointer::Wheel(delta_x, delta_y) => Event::PointerWheel {
                pos,
                delta_x,
                delta_y,
                modifiers,
            },
        };
        self.tree.dispatch_event(&event);
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers, down: bool) {
        self.tree.dispatch_event(&if down {
            Event::KeyDown { key, modifiers }
        } else {
            Event::KeyUp { key, modifiers }
        });
    }

    pub fn type_text(&mut self, text: String) {
        self.tree.dispatch_event(&Event::TextInput(text));
    }

    /// The field's text if it is not what the view holds, and that the view holds
    /// it from now on.
    pub fn changed_text(&mut self) -> Option<String> {
        let state = self.tree.text_input_state()?;
        if self.told.as_deref() == Some(state.text) {
            return None;
        }
        let text = state.text.to_owned();
        self.told = Some(text.clone());
        Some(text)
    }

    /// Anchor and caret in UTF-16 units.
    pub fn selection(&self) -> (usize, usize) {
        let Some(state) = self.tree.text_input_state() else {
            return (0, 0);
        };
        let (anchor, caret) = state.selection;
        (units_at(state.text, anchor), units_at(state.text, caret))
    }

    /// The keyboard replaced `range` by `text`, all in UTF-16 units. `selection` and
    /// `composing` are places in the text afterwards.
    pub fn replace(
        &mut self,
        range: Range<usize>,
        text: String,
        selection: (usize, usize),
        composing: Option<Range<usize>>,
    ) {
        let Some(state) = self.tree.text_input_state() else {
            return;
        };
        let old = state.text;
        let start = byte_at(old, range.start);
        let range = start..byte_at(old, range.end).max(start);
        let mut new = old.to_owned();
        new.replace_range(range.clone(), &text);
        let at = |units| byte_at(&new, units);
        let event = Event::ReplaceText {
            range,
            text,
            selection: (at(selection.0), at(selection.1)),
            composing: composing.map(|c| at(c.start)..at(c.end)),
        };
        self.told = Some(new);
        self.tree.dispatch_event(&event);
        self.reveal = true;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer {
    Move,
    Leave,
    Down(MouseButton),
    Up(MouseButton),
    /// Lines to the right and down.
    Wheel(f64, f64),
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testing::FakeFonts;
    use sagui_core::platform::MemoryClipboard;
    use sagui_core::reactive::{RwSignal, signal};
    use sagui_core::tree::{
        NativeContent, NativeEvents, NativePlacement, NativeStatus, NativeView, View, native_view,
    };
    use sagui_widgets::{
        button, label, progress_ring, pull_to_refresh, scroll_viewer, swipe_actions, text_box,
        vstack,
    };
    use std::rc::Rc;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    pub(crate) fn host<V: View + 'static>(build: impl FnOnce() -> V + 'static) -> Host {
        host_with(AppConfig::default(), build)
    }

    fn host_with<V: View + 'static>(
        config: AppConfig,
        build: impl FnOnce() -> V + 'static,
    ) -> Host {
        let system = System {
            fonts: Box::new(FakeFonts),
            clipboard: Box::new(MemoryClipboard::new()),
            dispatcher: UiDispatcher::new(|task| task()),
            wake: Box::new(|| {}),
            dark: false,
            reduced_motion: true,
            text_scale: 1.0,
        };
        let root: RootBuilder = Box::new(move |tree| tree.mount(|tree| build().build(tree)));
        let mut host = Host::new(config, Some(root), system);
        host.frame(ms(0), 800.0, 1600.0, 2.0);
        host
    }

    #[test]
    fn a_native_view_fails_at_once_instead_of_loading_for_ever() {
        struct Nothing;
        impl NativeContent for Nothing {
            fn attach(
                &self,
                _: &dyn std::any::Any,
                _: NativeEvents,
                _: &NativePlacement,
            ) -> Result<Box<dyn NativeView>, String> {
                Err("no such view here".into())
            }
        }
        let seen = signal(None);
        let mut host = host(move || {
            native_view(Nothing).cover(move |cx| {
                seen.set(Some(cx.status));
                label("cover")
            })
        });
        for now in [16, 32] {
            host.frame(ms(now), 800.0, 1600.0, 2.0);
        }
        assert_eq!(seen.get(), Some(NativeStatus::Failed));
    }

    fn tap(host: &mut Host, at: Point, now: u64) {
        host.touch(TouchPhase::Started, 0, at, ms(now));
        host.touch(TouchPhase::Ended, 0, at, ms(now + 50));
        host.frame(ms(now + 60), 800.0, 1600.0, 2.0);
    }

    fn field() -> (Host, RwSignal<String>, Point) {
        let text = signal(String::from("olá 😀"));
        let mut host = host(move || vstack((button("Before"), text_box(text))));
        // Tab goes to the button and then to the field.
        host.key(Key::Tab, Modifiers::empty(), true);
        host.key(Key::Tab, Modifiers::empty(), true);
        let at = host.tree.center_of(host.tree.focused().unwrap()).unwrap();
        host.tree.set_focus(None);
        (host, text, at)
    }

    fn vibrates(state: State) -> u64 {
        state.0 >> State::HAPTIC_AT & 7
    }

    #[test]
    fn a_long_press_takes_as_long_as_the_system_says() {
        for (hold, early, late) in [(300, 290, 320), (1000, 700, 1020)] {
            let text = signal(String::from("one two three"));
            sagui_widgets::use_text_tools();
            let mut host = host(move || vstack((text_box(text).width(300.0),)));
            host.set_hold_time(hold);
            host.touch(TouchPhase::Started, 0, Point::new(47.0, 16.0), ms(0));
            host.state(ms(0));
            assert_eq!(vibrates(host.state(ms(early))), 0);
            assert_eq!(vibrates(host.state(ms(late))), 1);
        }
    }

    #[test]
    fn holding_a_word_selects_it_and_the_handles_change_the_selection() {
        let text = signal(String::from("one two three"));
        sagui_widgets::use_text_tools();
        let mut host = host(move || vstack((text_box(text).width(300.0),)));
        let at = Point::new(12.0 + 5.0 * 7.0, 16.0);
        host.touch(TouchPhase::Started, 0, at, ms(0));
        host.state(ms(10));
        let held = host.state(ms(700));
        assert_eq!(vibrates(held), 1);
        host.touch(TouchPhase::Ended, 0, at, ms(800));
        let selected = |host: &Host| {
            let (a, b) = host.selection();
            text.get()[a.min(b)..a.max(b)].to_owned()
        };
        let word = selected(&host);
        assert!(["one", "two", "three"].contains(&word.as_str()), "{word}");
        assert!(host.tree.has_open_popups(), "the bar with Copy is open");

        // The later handle, below and right of its caret, goes to the end.
        host.frame(ms(810), 800.0, 1600.0, 2.0);
        let id = host.tree.focused().unwrap();
        let ends = host.tree.selection_ends(id).unwrap();
        let caret = ends[1].unwrap();
        let grip = Point::new(caret.x1 + 8.0, caret.y1 + 8.0);
        host.touch(TouchPhase::Started, 0, grip, ms(900));
        assert!(!host.tree.has_open_popups(), "the bar is away meanwhile");
        host.touch(
            TouchPhase::Moved,
            0,
            Point::new(grip.x + 250.0, grip.y),
            ms(950),
        );
        let moving = host.state(ms(951));
        assert_ne!(moving.0 & State::MAGNIFY, 0);
        assert_eq!(vibrates(moving), 2);
        host.touch(
            TouchPhase::Ended,
            0,
            Point::new(grip.x + 250.0, grip.y),
            ms(1000),
        );
        assert!(selected(&host).ends_with("three"));
        assert!(host.tree.has_open_popups());

        // Typing over it takes everything away.
        host.type_text("x".into());
        assert!(!host.tree.has_open_popups());
        assert!(host.tree.magnified().is_none());
    }

    #[test]
    fn content_pulled_past_its_start_stretches_and_springs_back() {
        let list = || scroll_viewer(vstack((label("tall").height(3000.0),)));
        let mut host = host(list);
        host.tree.set_reduced_motion(false);
        host.frame(ms(10), 800.0, 1600.0, 2.0);
        let at = Point::new(100.0, 100.0);
        host.touch(TouchPhase::Started, 0, at, ms(20));
        for step in 1..10 {
            let to = Point::new(100.0, 100.0 + f64::from(step) * 10.0);
            host.touch(TouchPhase::Moved, 0, to, ms(20 + step as u64 * 10));
        }
        assert!(host.tree.overscroll().is_some_and(|o| o.y > 50.0));
        let words = host.frame(ms(130), 800.0, 1600.0, 2.0).to_vec();
        assert!(words.contains(&14), "the scale is in the frame");
        host.touch(TouchPhase::Ended, 0, Point::new(100.0, 190.0), ms(140));
        for frame in 0..80 {
            host.frame(ms(150 + frame * 16), 800.0, 1600.0, 2.0);
        }
        assert!(host.tree.overscroll().is_none());
    }

    #[test]
    fn content_inside_other_views_stretches_at_its_end_too() {
        let row = || swipe_actions(label("row").height(100.0));
        let rows = move || {
            let list = scroll_viewer(vstack((
                row(),
                row(),
                row(),
                label("tall").height(2700.15),
                row(),
            )));
            vstack((
                label("top").height(50.0),
                pull_to_refresh(false, || {}, list).flex(1.0),
            ))
        };
        let mut host = host(rows);
        host.tree.set_reduced_motion(false);
        host.frame(ms(10), 1050.0, 2100.0, 2.625);
        for turn in 0..12u64 {
            let start = 100 + turn * 1000;
            host.touch(TouchPhase::Started, 0, Point::new(100.0, 700.0), ms(start));
            for step in 1..=10u64 {
                let to = Point::new(100.0, 700.0 - step as f64 * 50.0);
                host.touch(TouchPhase::Moved, 0, to, ms(start + step * 30));
                host.frame(ms(start + step * 30), 1050.0, 2100.0, 2.625);
            }
            if turn == 11 {
                break;
            }
            host.touch(
                TouchPhase::Ended,
                0,
                Point::new(100.0, 200.0),
                ms(start + 500),
            );
        }
        let pull = host.tree.overscroll().expect("pulled past the end");
        assert!(pull.y < -100.0, "{pull:?}");
        let words = host.frame(ms(99_000), 1050.0, 2100.0, 2.625);
        assert!(words.contains(&14));
    }

    #[test]
    fn larger_text_in_the_system_enlarges_text_and_controls() {
        let mut host = host(|| vstack((button("Save"),)));
        let height = |host: &Host| host.tree.theme().button.height;
        let before = height(&host);
        host.set_look(false, 1.5);
        assert!(height(&host) > before + 5.0);
        host.set_look(false, 1.0);
        assert_eq!(height(&host), before);
    }

    #[test]
    fn a_spinner_keeps_asking_for_frames() {
        let mut host = host(|| progress_ring().size(24.0));
        assert_ne!(host.state(ms(0)).0 & State::REDRAW, 0, "the first frame");
        for frame in 1..6 {
            host.frame(ms(frame * 16), 400.0, 800.0, 1.0);
            assert_ne!(
                host.state(ms(frame * 16)).0 & State::REDRAW,
                0,
                "frame {frame}"
            );
        }
    }

    #[test]
    fn a_tap_presses_and_a_tapped_field_asks_for_the_keyboard() {
        let presses = Rc::new(Cell::new(0));
        let count = presses.clone();
        let mut host = host(move || button("Go").on_click(move || count.set(count.get() + 1)));
        host.key(Key::Tab, Modifiers::empty(), true);
        let at = host.tree.center_of(host.tree.focused().unwrap()).unwrap();
        tap(&mut host, at, 100);
        assert_eq!(presses.get(), 1);
        assert_eq!(
            host.state(ms(200)).0 & (State::TYPING | State::SHOW_KEYBOARD),
            0
        );

        let (mut host, _, at) = field();
        assert_eq!(host.state(ms(0)).0 & State::TYPING, 0);
        tap(&mut host, at, 100);
        let wanted = State::TYPING | State::MIRRORED | State::SHOW_KEYBOARD;
        assert_eq!(host.state(ms(200)).0 & wanted, wanted);
        // Asked once, not after every event.
        assert_eq!(host.state(ms(200)).0 & State::SHOW_KEYBOARD, 0);
    }

    #[test]
    fn the_keyboard_edits_in_utf16_and_is_not_told_its_own_edit() {
        let (mut host, text, at) = field();
        tap(&mut host, at, 100);
        assert_eq!(host.changed_text().as_deref(), Some("olá 😀"));
        assert_eq!(host.changed_text(), None);
        // The emoji is units 4 to 6.
        host.replace(4..6, "mundo".into(), (9, 9), Some(4..9));
        assert_eq!(text.get(), "olá mundo");
        assert_eq!(host.selection(), (9, 9));
        assert_eq!(host.changed_text(), None);
        // A change by the application is news.
        text.set("é".into());
        host.state(ms(300));
        assert_eq!(host.changed_text().as_deref(), Some("é"));
    }

    #[test]
    fn a_new_view_is_told_everything_again() {
        let (mut host, text, at) = field();
        tap(&mut host, at, 100);
        host.replace(0..0, "x".into(), (1, 1), None);
        let before = host.state(ms(200)).0;
        host.attach();
        assert_eq!(text.get(), "xolá 😀");
        assert_eq!(host.changed_text().as_deref(), Some("xolá 😀"));
        let after = host.state(ms(200)).0;
        assert_ne!(
            before >> State::FIELD_AT & 0xff,
            after >> State::FIELD_AT & 0xff
        );
        assert_ne!(after & State::REDRAW, 0);
    }

    fn closer() -> impl View {
        button("Close").on_click_with(|cx| cx.close_window())
    }

    fn click(host: &mut Host, now: u64) {
        host.key(Key::Tab, Modifiers::empty(), true);
        let at = host.tree.center_of(host.tree.focused().unwrap()).unwrap();
        tap(host, at, now);
    }

    #[test]
    fn an_application_that_closed_itself_can_be_opened_again() {
        let mut host = host(closer);
        click(&mut host, 100);
        assert_ne!(host.state(ms(200)).0 & State::CLOSE, 0);
        host.attach();
        assert_eq!(host.state(ms(300)).0 & State::CLOSE, 0);
    }

    #[test]
    fn on_closing_can_refuse_an_application_that_closes_itself() {
        let may = Rc::new(Cell::new(false));
        let answer = may.clone();
        let config = AppConfig {
            on_closing: Some(Box::new(move || answer.get())),
            ..AppConfig::default()
        };
        let mut host = host_with(config, closer);
        click(&mut host, 100);
        assert_eq!(host.state(ms(200)).0 & State::CLOSE, 0);
        may.set(true);
        assert_eq!(host.state(ms(300)).0 & State::CLOSE, 0, "asked once");
        click(&mut host, 400);
        assert_ne!(host.state(ms(500)).0 & State::CLOSE, 0);
    }

    #[test]
    fn a_panic_while_starting_is_kept_and_then_goes_on() {
        start(|| panic!("no database"));
        let panic = catch_unwind(carry_on).expect_err("the panic goes on");
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"no database"));
        carry_on();
    }

    #[test]
    fn a_field_in_a_bottom_sheet_stays_above_the_keyboard() {
        let open = signal(true);
        let note = signal(String::new());
        let mut host = host(move || {
            sagui_widgets::bottom_sheet(open, move || {
                vstack((
                    label("above").height(500.0),
                    text_box(note),
                    label("below").height(200.0),
                ))
            })
            .title("Note")
        });
        host.state(ms(10));
        host.frame(ms(16), 800.0, 1600.0, 2.0);
        host.key(Key::Tab, Modifiers::empty(), true);
        let id = host.tree.focused().unwrap();
        assert!(host.typing().is_some(), "Tab goes to the field");
        let at = host.tree.center_of(id).unwrap();
        tap(&mut host, at, 100);
        // The keyboard takes the lower half.
        for step in 0..3 {
            host.frame(ms(300 + step * 16), 800.0, 800.0, 2.0);
            host.state(ms(300 + step * 16));
        }
        let field = host.tree.bounds(id).unwrap();
        assert!(field.y0 >= 0.0 && field.y1 <= 400.0, "{field:?}");
    }

    #[test]
    fn what_dims_the_window_dims_its_edges() {
        let open = signal(false);
        let mut host = host(move || sagui_widgets::dialog(open, || button("Go")));
        let window = host.clear_color();
        assert_eq!(host.edge_color(), window);
        open.set(true);
        host.state(ms(10));
        host.frame(ms(16), 800.0, 1600.0, 2.0);
        assert!(host.edge_color().r < window.r);
        assert_eq!(host.clear_color(), window);
        // Back closes the dialog before it leaves the application.
        assert_ne!(host.state(ms(20)).0 & State::TAKES_BACK, 0);
        assert!(!host.back());
        assert!(!open.get());
        assert!(host.back());
    }

    #[test]
    fn a_window_at_rest_asks_for_nothing() {
        let mut host = host(|| button("Go"));
        host.frame(ms(16), 800.0, 1600.0, 2.0);
        let state = host.state(ms(20)).0;
        assert_eq!(state & State::REDRAW, 0);
        assert_eq!(state >> State::TIMER_AT, 0);
        assert!(host.back());
    }

    #[test]
    fn places_in_a_text_are_never_inside_a_character() {
        assert_eq!(units_at("é😀a", 6), 3);
        assert_eq!(units_at("é😀a", 4), 1);
        assert_eq!(byte_at("é😀a", 3), 6);
        assert_eq!(byte_at("é", 9), 2);
    }
}
