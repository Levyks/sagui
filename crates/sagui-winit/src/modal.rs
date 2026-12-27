//! While a window is moved or resized by its frame, or a menu of the system is
//! open, Windows runs a message loop of its own. winit still hands over user
//! events and redraws there, but never says it is about to wait, which is when
//! frames and timers are looked after. So between the start and the end of such
//! a loop a timer of Windows wakes the event loop to do it.

use crate::TrayUserEvent;
use crate::sys::event_loop::EventLoopProxy;
use std::cell::Cell;
use web_time::Duration;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CWPSTRUCT, CallNextHookEx, KillTimer, SetTimer, SetWindowsHookExW, WH_CALLWNDPROC,
    WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE,
};

/// The least time between two firings of the timer. Windows rounds it up to its
/// own tick, which is about 60 a second.
pub(crate) const FRAME: Duration = Duration::from_millis(15);

const SIZE_MOVE: u8 = 1;
const MENU: u8 = 2;

#[derive(Clone, Copy)]
struct State {
    /// The loops that are running.
    loops: u8,
    /// A wake is on its way.
    posted: bool,
    /// The timer fired, and nothing has answered it.
    fired: bool,
    /// `about_to_wait` is being called from within a loop.
    passing: bool,
    /// The timer, or zero, and its period.
    timer: usize,
    millis: u32,
}

const IDLE: State = State {
    loops: 0,
    posted: false,
    fired: false,
    passing: false,
    timer: 0,
    millis: 0,
};

thread_local! {
    static STATE: Cell<State> = const { Cell::new(IDLE) };
    /// Never dropped: a thread has one event loop, or a few in the tests.
    static PROXY: Cell<Option<&'static EventLoopProxy<TrayUserEvent>>> = const { Cell::new(None) };
}

/// Watches the windows of this thread, those of the tray and of its menu too.
pub(crate) fn install(proxy: EventLoopProxy<TrayUserEvent>) {
    if PROXY.replace(Some(Box::leak(Box::new(proxy)))).is_none() {
        // SAFETY: a hook for this thread alone, which ends with the thread.
        unsafe {
            SetWindowsHookExW(
                WH_CALLWNDPROC,
                Some(sent),
                std::ptr::null_mut(),
                GetCurrentThreadId(),
            );
        }
    }
}

/// Whether one of those loops is running.
pub(crate) fn active() -> bool {
    STATE.get().loops != 0
}

/// Asks for a turn of the event loop, if such a loop is running.
#[inline(never)]
pub(crate) fn poke() {
    let mut s = STATE.get();
    if s.loops == 0 || s.posted {
        return;
    }
    s.posted = true;
    STATE.set(s);
    if let Some(proxy) = PROXY.get() {
        let _ = proxy.send_event(TrayUserEvent::ReactiveWake);
    }
}

/// Takes the wake that is being answered. Whether the timer asked for it.
pub(crate) fn answer() -> bool {
    let s = STATE.get();
    STATE.set(State {
        posted: false,
        fired: false,
        ..s
    });
    s.fired
}

/// Says that the next call to `about_to_wait` is made from within a loop.
pub(crate) fn pass(passing: bool) {
    STATE.set(State {
        passing,
        ..STATE.get()
    });
}

/// Sets the timer for what comes `after` from now, or stops it. While frames
/// follow one another the period stays, so the timer keeps its beat.
pub(crate) fn wait(after: Option<Duration>) {
    let Some(after) = after else {
        return stop();
    };
    let millis = after.max(FRAME).as_millis().min(u32::MAX.into()) as u32 + 1;
    let mut s = STATE.get();
    if s.timer == 0 || millis != s.millis {
        // SAFETY: a timer of this thread, replacing the one there is.
        s.timer = unsafe { SetTimer(std::ptr::null_mut(), s.timer, millis, Some(elapsed)) };
        s.millis = millis;
        STATE.set(s);
    }
}

#[inline(never)]
fn stop() {
    let s = STATE.get();
    if s.timer != 0 {
        // SAFETY: the timer this thread made.
        unsafe { KillTimer(std::ptr::null_mut(), s.timer) };
        STATE.set(State { timer: 0, ..s });
    }
}

/// No loop of Windows is running: the event loop is about to wait, which it only
/// does in its own. A window that went away may never have said its loop ended.
pub(crate) fn leave() {
    if !STATE.get().passing {
        stop();
        STATE.set(IDLE);
    }
}

// Asked by the tests with hidden windows, which need the software renderer.
#[cfg(all(test, has_sw))]
pub(crate) fn timer_runs() -> bool {
    STATE.get().timer != 0
}

/// Nothing here may panic: it is called by Windows.
unsafe extern "system" fn sent(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: with a code of zero or more, `lparam` points to the message.
        let message = unsafe { (*(lparam as *const CWPSTRUCT)).message };
        let s = STATE.get();
        let loops = match message {
            WM_ENTERSIZEMOVE => s.loops | SIZE_MOVE,
            WM_EXITSIZEMOVE => s.loops & !SIZE_MOVE,
            WM_ENTERMENULOOP => s.loops | MENU,
            WM_EXITMENULOOP => s.loops & !MENU,
            _ => s.loops,
        };
        if loops != s.loops {
            STATE.set(State { loops, ..s });
            if loops > s.loops {
                poke();
            } else if loops == 0 {
                stop();
            }
        }
    }
    // SAFETY: passes on what was given.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// Nothing here may panic: it is called by Windows.
unsafe extern "system" fn elapsed(_: HWND, _: u32, _: usize, _: u32) {
    STATE.set(State {
        fired: true,
        ..STATE.get()
    });
    poke();
}
