//! What a window answers to Windows.

use super::dpi::{PhysicalPosition, PhysicalSize};
use super::event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent,
};
use super::event_loop::window_event;
use super::window::{State, WindowId, given};
use super::{ime, keys, theme};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, ScreenToClient,
};
use windows_sys::Win32::System::Ole::RevokeDragDrop;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::Ime::ISC_SHOWUICOMPOSITIONWINDOW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_F4,
};
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerInfo, GetPointerType, POINTER_FLAG_CANCELED, POINTER_FLAG_INCONTACT, POINTER_INFO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HTCAPTION, HTCLIENT, IsZoomed,
    MINMAXINFO, MNC_CLOSE, NCCALCSIZE_PARAMS, PT_PEN, PT_TOUCH, PostMessageW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, SetCursor, SetWindowLongPtrW, SetWindowPos, WHEEL_DELTA, WINDOWPOS,
    WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_EXITSIZEMOVE,
    WM_GETMINMAXINFO, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_SETCONTEXT,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MENUCHAR, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCCREATE, WM_NCDESTROY, WM_NCLBUTTONDOWN, WM_PAINT,
    WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERUP, WM_POINTERUPDATE, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOMMAND,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_WINDOWPOSCHANGED, WM_XBUTTONDOWN, WM_XBUTTONUP,
};
#[cfg(feature = "a11y")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_GETOBJECT,
};

/// The command that starts the screen saver, which windows-sys does not name.
const SC_SCREENSAVE: u32 = 0xF140;

/// Asks the window's own thread to destroy it.
pub(super) const DESTROY: u32 = WM_APP + 2;

fn low(value: usize) -> u16 {
    value as u16
}

fn high(value: usize) -> u16 {
    (value >> 16) as u16
}

/// A place in a message: two signed numbers, as monitors may lie left of the first.
fn point(l: LPARAM) -> (i32, i32) {
    (
        i32::from(low(l as usize) as i16),
        i32::from(high(l as usize) as i16),
    )
}

/// The procedure of every window. Nothing here panics: the application is told through
/// `window_event`, which holds its panics back.
pub(super) unsafe extern "system" fn answer(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    // SAFETY: passes on what Windows gave. The state is one that `WM_NCCREATE` put
    // there with a count of its own, which `WM_NCDESTROY` takes back.
    unsafe {
        let default = || DefWindowProcW(window, message, w, l);
        if message == WM_NCCREATE {
            let state = given(l as *const _);
            Arc::increment_strong_count(state);
            (*state).set_window(window);
            SetWindowLongPtrW(window, GWLP_USERDATA, state as _);
            return default();
        }
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        if state.is_null() {
            return default();
        }
        if message == WM_NCDESTROY {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            std::mem::drop(Arc::from_raw(state));
            return default();
        }
        // A count of its own: the application may drop the window meanwhile.
        Arc::increment_strong_count(state);
        let state = Arc::from_raw(state);
        handle(&state, window, message, w, l).unwrap_or_else(default)
    }
}

/// The answer, or `None` for that of Windows.
///
/// # Safety
///
/// `w` and `l` are what Windows gave with `message`.
unsafe fn handle(
    state: &State,
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> Option<LRESULT> {
    let id = WindowId(window as isize);
    let tell = |event| window_event(id, event);
    #[cfg(feature = "a11y")]
    if matches!(
        message,
        WM_GETOBJECT
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_ENTERMENULOOP
            | WM_EXITMENULOOP
            | WM_ENTERSIZEMOVE
            | WM_EXITSIZEMOVE
    ) && let Some(access) = state.with(|p| p.access.clone())
        && let Some(answer) = access(message, w, l)
    {
        return Some(answer);
    }
    match message {
        WM_PAINT => {
            // First, as it marks the window as painted: the application may ask for
            // another frame while it paints this one.
            // SAFETY: passes on what Windows gave.
            let answer = unsafe { DefWindowProcW(window, message, w, l) };
            tell(WindowEvent::RedrawRequested);
            return Some(answer);
        }
        WM_CLOSE => tell(WindowEvent::CloseRequested),
        DESTROY => {
            // SAFETY: on the thread that made the window.
            unsafe { DestroyWindow(window) };
        }
        WM_DESTROY => {
            // SAFETY: gives back what `drop::accept` registered.
            unsafe { RevokeDragDrop(window) };
        }
        WM_NCCALCSIZE => {
            if w == 0 || state.with(|p| p.decorations) {
                return None;
            }
            // SAFETY: with a true `w`, `l` is this. The content takes all of the window,
            // and of a maximized one what the taskbar leaves, as its frame lies outside.
            unsafe {
                let params = &mut *(l as *mut NCCALCSIZE_PARAMS);
                if IsZoomed(window) != 0 {
                    params.rgrc[0] = work_area(&params.rgrc[0]);
                }
            }
        }
        WM_NCACTIVATE => {
            state.with(|p| p.frame_active = w != 0);
            focus(state, id);
            if state.with(|p| p.decorations) {
                return None;
            }
            // Without a frame to paint, which -1 says.
            // SAFETY: as the documentation of the message has it.
            return Some(unsafe { DefWindowProcW(window, message, w, -1) });
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            state.with(|p| p.has_keyboard = message == WM_SETFOCUS);
            focus(state, id);
        }
        WM_NCLBUTTONDOWN => {
            if w == HTCAPTION as usize {
                // Windows waits half a second for a double click before it lets the loop
                // go on. A movement ends that; it is not told to the application.
                // SAFETY: a message without pointers.
                unsafe { PostMessageW(window, WM_MOUSEMOVE, 0, 0) };
            }
            return None;
        }
        WM_EXITSIZEMOVE => {
            // Windows took the release that ended it.
            if state.with(|p| std::mem::take(&mut p.dragged)) {
                // SAFETY: a message without pointers.
                unsafe { PostMessageW(window, WM_LBUTTONUP, 0, l) };
            }
        }
        WM_WINDOWPOSCHANGED => {
            // SAFETY: `l` is this for the message.
            let at = unsafe { &*(l as *const WINDOWPOS) };
            if at.flags & SWP_NOMOVE == 0 {
                tell(WindowEvent::Moved(PhysicalPosition::new(at.x, at.y)));
            }
            // `WM_SIZE` comes from the answer of Windows.
            return None;
        }
        WM_SIZE => {
            let size = PhysicalSize::new(low(l as usize).into(), high(l as usize).into());
            tell(WindowEvent::Resized(size));
        }
        WM_GETMINMAXINFO => {
            // SAFETY: `l` is this for the message.
            limit(state, window, unsafe { &mut *(l as *mut MINMAXINFO) });
        }
        WM_DPICHANGED => {
            let scale = f64::from(low(w)) / 96.0;
            state.with(|p| p.scale = scale);
            state.fit_icons(u32::from(low(w)));
            tell(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
            if state.with(|p| p.fullscreen.is_none()) {
                // SAFETY: `l` is the place Windows suggests, which keeps the window as
                // large to the eye and the pointer on the new monitor.
                unsafe {
                    let r = &*(l as *const RECT);
                    let (width, height) = (r.right - r.left, r.bottom - r.top);
                    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                    let none = std::ptr::null_mut();
                    SetWindowPos(window, none, r.left, r.top, width, height, flags);
                }
            }
        }
        WM_SETTINGCHANGE => {
            let theme = theme::system();
            let changed = state.with(|p| {
                let follows = p.preferred.is_none();
                follows && std::mem::replace(&mut p.theme, theme) != theme
            });
            if changed {
                theme::paint_title_bar(window, theme);
                tell(WindowEvent::ThemeChanged(theme));
            }
            return None;
        }
        WM_SYSCOMMAND => {
            // No screen saver over a window that fills the screen.
            let saver = w & 0xFFF0 == SC_SCREENSAVE as usize;
            return (saver && state.with(|p| p.fullscreen.is_some())).then_some(0);
        }
        // Alt with a letter: no menu has it, and Windows would beep.
        WM_MENUCHAR => return Some((MNC_CLOSE << 16) as LRESULT),
        WM_SETCURSOR => {
            if u32::from(low(l as usize)) != HTCLIENT {
                return None;
            }
            // SAFETY: a cursor of the system.
            unsafe { SetCursor(state.with(|p| p.cursor) as _) };
            return Some(1);
        }
        WM_MOUSEMOVE => moved(state, window, l),
        WM_MOUSELEAVE => {
            state.with(|p| p.inside = false);
            tell(WindowEvent::CursorLeft {
                device_id: DeviceId,
            });
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            keys::sync(state, id);
            let turned = f32::from(high(w) as i16) / WHEEL_DELTA as f32;
            let delta = if message == WM_MOUSEWHEEL {
                MouseScrollDelta::LineDelta(0.0, turned)
            } else {
                // To the right is positive here, and down is not.
                MouseScrollDelta::LineDelta(-turned, 0.0)
            };
            tell(WindowEvent::MouseWheel {
                device_id: DeviceId,
                delta,
                phase: TouchPhase::Moved,
            });
        }
        WM_LBUTTONDOWN => button(state, window, MouseButton::Left, true),
        WM_LBUTTONUP => button(state, window, MouseButton::Left, false),
        WM_RBUTTONDOWN => button(state, window, MouseButton::Right, true),
        WM_RBUTTONUP => button(state, window, MouseButton::Right, false),
        WM_MBUTTONDOWN => button(state, window, MouseButton::Middle, true),
        WM_MBUTTONUP => button(state, window, MouseButton::Middle, false),
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let which = match high(w) {
                1 => MouseButton::Back,
                2 => MouseButton::Forward,
                other => MouseButton::Other(other),
            };
            button(state, window, which, message == WM_XBUTTONDOWN);
            return Some(1);
        }
        WM_CAPTURECHANGED => {
            if l != window as isize {
                state.with(|p| p.buttons = 0);
            }
        }
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERCAPTURECHANGED => {
            let touch = touch(window, message, w)?;
            if let Some(touch) = touch {
                tell(WindowEvent::Touch(touch));
            }
        }
        // Alt+F4 is for Windows, which asks the window to close.
        WM_SYSKEYDOWN if low(w) == VK_F4 => return None,
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let system = message == WM_SYSKEYDOWN;
            keys::pressed(state, window, low(w), l, system);
            if system {
                return None;
            }
        }
        // Not to Windows: the release of Alt would go to a menu bar there is not.
        WM_KEYUP | WM_SYSKEYUP => keys::released(state, window, low(w), l),
        WM_CHAR => keys::character(state, window, low(w)),
        WM_IME_STARTCOMPOSITION => {
            ime::started(state, id);
            return None;
        }
        // Not to Windows, which would draw the text itself.
        WM_IME_COMPOSITION => ime::changed(state, window, l),
        WM_IME_ENDCOMPOSITION => {
            ime::ended(state, window);
            return None;
        }
        WM_IME_SETCONTEXT => {
            let l = l & !(ISC_SHOWUICOMPOSITIONWINDOW as isize);
            // SAFETY: passes on what Windows gave, less one flag.
            return Some(unsafe { DefWindowProcW(window, message, w, l) });
        }
        _ => return None,
    }
    Some(0)
}

fn work_area(rect: &RECT) -> RECT {
    // SAFETY: plain data, which the call fills in; its size goes with it.
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..std::mem::zeroed()
        };
        let monitor = MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return *rect;
        }
        info.rcWork
    }
}

/// The least and the most a window can be sized to.
fn limit(state: &State, window: HWND, info: &mut MINMAXINFO) {
    let (min, max, scale) = state.with(|p| (p.min, p.max, p.scale));
    // SAFETY: it only asks.
    let dpi = unsafe { GetDpiForWindow(window) }.max(96);
    let outer = |size: super::dpi::Size| {
        let (x, y) = state.outer(size.to_physical(scale), dpi);
        POINT { x, y }
    };
    if let Some(min) = min {
        info.ptMinTrackSize = outer(min);
    }
    if let Some(max) = max {
        info.ptMaxTrackSize = outer(max);
    }
}

/// A window has the focus when it is the active one and none of its children, such as a
/// web view, has the keyboard.
fn focus(state: &State, id: WindowId) {
    let changed = state.with(|p| {
        let now = p.frame_active && p.has_keyboard;
        (std::mem::replace(&mut p.focused, now) != now).then_some(now)
    });
    match changed {
        Some(true) => {
            keys::sync(state, id);
            window_event(id, WindowEvent::Focused(true));
        }
        Some(false) => {
            keys::leave(state, id);
            window_event(id, WindowEvent::Focused(false));
        }
        None => {}
    }
}

fn moved(state: &State, window: HWND, l: LPARAM) {
    let (x, y) = point(l);
    // Windows also says so when the pointer rests and something under it changes.
    let (entered, moved) = state.with(|p| {
        (
            !std::mem::replace(&mut p.inside, true),
            p.pointer.replace((x, y)) != Some((x, y)),
        )
    });
    if entered {
        // SAFETY: the request lives through the call, and its size goes with it.
        unsafe {
            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            })
        };
    }
    if moved {
        let id = WindowId(window as isize);
        keys::sync(state, id);
        window_event(
            id,
            WindowEvent::CursorMoved {
                device_id: DeviceId,
                position: PhysicalPosition::new(x.into(), y.into()),
            },
        );
    }
}

/// The window keeps the mouse while a button is held, also outside of it.
fn button(state: &State, window: HWND, button: MouseButton, down: bool) {
    let buttons = state.with(|p| {
        p.buttons = if down {
            p.buttons + 1
        } else {
            p.buttons.saturating_sub(1)
        };
        p.buttons
    });
    // SAFETY: a window of this thread.
    unsafe {
        if down {
            SetCapture(window);
        } else if buttons == 0 {
            ReleaseCapture();
        }
    }
    let id = WindowId(window as isize);
    keys::sync(state, id);
    let state = if down {
        ElementState::Pressed
    } else {
        ElementState::Released
    };
    window_event(
        id,
        WindowEvent::MouseInput {
            device_id: DeviceId,
            state,
            button,
        },
    );
}

/// What a finger or a pen did. `None` is for Windows to answer, which makes a mouse of
/// it; `Some(None)` is nothing to tell.
fn touch(window: HWND, message: u32, w: WPARAM) -> Option<Option<Touch>> {
    let pointer = u32::from(low(w));
    // SAFETY: plain data, which the calls fill in.
    unsafe {
        let mut kind = 0;
        if GetPointerType(pointer, &mut kind) == 0 || ![PT_TOUCH, PT_PEN].contains(&kind) {
            return None;
        }
        let mut info: POINTER_INFO = std::mem::zeroed();
        if GetPointerInfo(pointer, &mut info) == 0 {
            return None;
        }
        let ended =
            info.pointerFlags & POINTER_FLAG_CANCELED != 0 || message == WM_POINTERCAPTURECHANGED;
        let phase = match message {
            _ if ended => TouchPhase::Cancelled,
            WM_POINTERDOWN => TouchPhase::Started,
            WM_POINTERUP => TouchPhase::Ended,
            // A pen above the screen.
            _ if info.pointerFlags & POINTER_FLAG_INCONTACT == 0 => return Some(None),
            _ => TouchPhase::Moved,
        };
        let mut at = info.ptPixelLocation;
        ScreenToClient(window, &mut at);
        Some(Some(Touch {
            phase,
            location: PhysicalPosition::new(at.x.into(), at.y.into()),
            id: pointer.into(),
        }))
    }
}
