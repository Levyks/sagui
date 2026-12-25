//! While a window is moved or resized by its frame, or a menu of the system is
//! open, Windows runs a message loop of its own. winit still hands over user
//! events and redraws there, but never says it is about to wait, which is when
//! frames and timers are looked after. So between the start and the end of such
//! a loop a timer of Windows wakes the event loop to do it.

use crate::TrayUserEvent;
use std::cell::{Cell, OnceCell, RefCell};
use web_time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CWPSTRUCT, CallNextHookEx, KillTimer, SetTimer, SetWindowsHookExW, WH_CALLWNDPROC,
    WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE,
};
use winit::event_loop::EventLoopProxy;

/// The least time between two wakes of the timer. Windows rounds it up to its
/// own tick, which is about 60 a second.
pub(crate) const FRAME: Duration = Duration::from_millis(15);

const SIZE_MOVE: u8 = 1;
const MENU: u8 = 2;

#[derive(Clone, Copy)]
struct State {
    /// The loops that are running.
    loops: u8,
    /// The timer, or zero.
    timer: usize,
    period: Duration,
    /// When the timer fires next.
    due: Instant,
    /// A wake is on its way.
    posted: bool,
    /// The timer fired, and nothing has answered it.
    fired: bool,
}

thread_local! {
    static STATE: Cell<Option<State>> = const { Cell::new(None) };
    static PROXY: RefCell<Option<EventLoopProxy<TrayUserEvent>>> = const { RefCell::new(None) };
    static HOOKED: OnceCell<()> = const { OnceCell::new() };
}

/// Watches the windows of this thread, those of the tray and of its menu too.
pub(crate) fn install(proxy: EventLoopProxy<TrayUserEvent>) {
    PROXY.set(Some(proxy));
    HOOKED.with(|hooked| {
        hooked.get_or_init(|| {
            // SAFETY: a hook for this thread alone, which ends with the thread.
            unsafe {
                SetWindowsHookExW(
                    WH_CALLWNDPROC,
                    Some(sent),
                    std::ptr::null_mut(),
                    GetCurrentThreadId(),
                );
            }
        });
    });
}

fn state() -> State {
    STATE.get().unwrap_or_else(|| State {
        loops: 0,
        timer: 0,
        period: Duration::ZERO,
        due: Instant::now(),
        posted: false,
        fired: false,
    })
}

/// Whether one of those loops is running.
pub(crate) fn active() -> bool {
    STATE.get().is_some_and(|s| s.loops != 0)
}

/// Asks for a turn of the event loop, if such a loop is running.
pub(crate) fn poke() {
    if !active() {
        return;
    }
    let mut s = state();
    if s.posted {
        return;
    }
    s.posted = true;
    STATE.set(Some(s));
    PROXY.with_borrow(|proxy| {
        if let Some(proxy) = proxy {
            let _ = proxy.send_event(TrayUserEvent::ReactiveWake);
        }
    });
}

/// Takes the wake that is being answered. Whether the timer asked for it.
pub(crate) fn answer() -> bool {
    let mut s = state();
    let fired = s.fired;
    (s.posted, s.fired) = (false, false);
    STATE.set(Some(s));
    fired
}

/// Sets the timer for what comes `after` from now. With nothing to come it is
/// stopped, but only when it was the timer that found so: otherwise a frame that
/// was asked for may not have been drawn yet.
pub(crate) fn wait(after: Option<Duration>, fired: bool) {
    let mut s = state();
    let Some(after) = after else {
        if fired {
            stop(&mut s);
            STATE.set(Some(s));
        }
        return;
    };
    let after = after.max(FRAME);
    let now = Instant::now();
    // A timer that is about right keeps its beat.
    if s.timer == 0 || now + after + FRAME < s.due || after > 2 * s.period {
        let millis = u32::try_from(after.as_micros().div_ceil(1000)).unwrap_or(u32::MAX);
        // SAFETY: a timer of this thread, replacing the one there is.
        s.timer = unsafe { SetTimer(std::ptr::null_mut(), s.timer, millis, Some(elapsed)) };
        (s.period, s.due) = (after, now + after);
        STATE.set(Some(s));
    }
}

fn stop(s: &mut State) {
    if s.timer != 0 {
        // SAFETY: the timer this thread made.
        unsafe { KillTimer(std::ptr::null_mut(), s.timer) };
        s.timer = 0;
    }
}

/// No loop of Windows is running: the event loop is about to wait, which it only
/// does in its own. A window that went away may never have said its loop ended.
pub(crate) fn leave() {
    if let Some(mut s) = STATE.get() {
        stop(&mut s);
        STATE.set(None);
    }
}

#[cfg(test)]
pub(crate) fn timer_runs() -> bool {
    STATE.get().is_some_and(|s| s.timer != 0)
}

/// Nothing here may panic: it is called by Windows.
unsafe extern "system" fn sent(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: with a code of zero or more, `lparam` points to the message.
        let message = unsafe { (*(lparam as *const CWPSTRUCT)).message };
        let (bit, entered) = match message {
            WM_ENTERSIZEMOVE => (SIZE_MOVE, true),
            WM_EXITSIZEMOVE => (SIZE_MOVE, false),
            WM_ENTERMENULOOP => (MENU, true),
            WM_EXITMENULOOP => (MENU, false),
            _ => (0, false),
        };
        if bit != 0 {
            let mut s = state();
            if entered {
                s.loops |= bit;
                STATE.set(Some(s));
                poke();
            } else {
                s.loops &= !bit;
                if s.loops == 0 {
                    stop(&mut s);
                    s.fired = false;
                }
                STATE.set(Some(s));
            }
        }
    }
    // SAFETY: passes on what was given.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// Nothing here may panic: it is called by Windows.
unsafe extern "system" fn elapsed(_: HWND, _: u32, _: usize, _: u32) {
    let mut s = state();
    s.fired = true;
    s.due = Instant::now() + s.period;
    STATE.set(Some(s));
    poke();
}
