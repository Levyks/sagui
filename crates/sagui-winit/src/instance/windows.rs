//! A named mutex says who is first, and `WM_COPYDATA` to a window that only takes
//! messages carries the rest. Both are of the session of the user.

use super::{CLOSING, LARGEST, SecondStart, decode, receive};
use sagui_core::platform::UiDispatcher;
use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use web_time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowExW,
    GetWindowThreadProcessId, HWND_MESSAGE, RegisterClassW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    WM_COPYDATA, WNDCLASSW,
};

/// Marks a message as ours, and is the answer to one that was taken.
const MARK: usize = 0x5347_0001;

thread_local! {
    /// Where the window's messages go once the application listens.
    static DISPATCHER: RefCell<Option<UiDispatcher>> = const { RefCell::new(None) };
    /// What came before that: the system delivers a message while a window is
    /// being made, too.
    static EARLY: RefCell<Vec<SecondStart>> = const { RefCell::new(Vec::new()) };
}

/// Held until the process ends, which frees both, also after a crash.
pub(crate) struct Claim;

pub(super) enum Start {
    First(Claim),
    HandedOver,
    Alone,
}

pub(super) fn bytes(string: &OsStr) -> Vec<u8> {
    string.encode_wide().flat_map(u16::to_le_bytes).collect()
}

pub(super) fn string(bytes: &[u8]) -> Option<OsString> {
    let (pairs, odd) = bytes.as_chunks::<2>();
    let wide: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    odd.is_empty().then(|| OsString::from_wide(&wide))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub(super) fn claim(app_id: &str, message: &[u8]) -> Start {
    let name = wide(&format!("Local\\sagui-instance-{app_id}"));
    // SAFETY: the name ends in a zero and lives through the call.
    let mutex: HANDLE = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    // SAFETY: nothing ran since the call it asks about.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if mutex.is_null() {
        return Start::Alone;
    }
    if !existed {
        return match listener(&name) {
            true => Start::First(Claim),
            false => Start::Alone,
        };
    }
    let handed = hand_over(&name, message);
    // SAFETY: the handle is ours and is not used again.
    unsafe { CloseHandle(mutex) };
    match handed {
        true => Start::HandedOver,
        false => Start::Alone,
    }
}

/// The window that second starts look for, on the thread of the event loop, which
/// hands it its messages.
fn listener(name: &[u16]) -> bool {
    // SAFETY: the class and its procedure live as long as the program, the name ends
    // in a zero, and the other pointers may be null.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class) != 0
            && !CreateWindowExW(
                0,
                name.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                class.hInstance,
                null(),
            )
            .is_null()
    }
}

fn hand_over(name: &[u16], message: &[u8]) -> bool {
    if message.len() > LARGEST {
        return false;
    }
    // Two started at once: the window of the first may be a moment away.
    let until = Instant::now() + Duration::from_secs(2);
    let window = loop {
        // SAFETY: the class name ends in a zero.
        let window = unsafe { FindWindowExW(HWND_MESSAGE, null_mut(), name.as_ptr(), null()) };
        if !window.is_null() {
            break window;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let data = COPYDATASTRUCT {
        dwData: MARK,
        cbData: message.len() as u32,
        lpData: message.as_ptr().cast_mut().cast(),
    };
    let (mut process, mut answer) = (0, 0);
    // SAFETY: `data` and what it points to live through the call, which does not
    // change them, and the two out parameters are ours.
    unsafe {
        GetWindowThreadProcessId(window, &mut process);
        // This process was just started by the user, so it may pass that on.
        AllowSetForegroundWindow(process);
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            0,
            &data as *const COPYDATASTRUCT as LPARAM,
            SMTO_ABORTIFHUNG,
            5000,
            &mut answer,
        ) != 0
            && answer == MARK
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message != WM_COPYDATA {
        // SAFETY: passed on as it came.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    // SAFETY: the system made `lparam` point to a copy of the structure and of what
    // it points to, for as long as this call takes.
    let data = unsafe { &*(lparam as *const COPYDATASTRUCT) };
    if CLOSING.load(Ordering::Acquire)
        || data.dwData != MARK
        || data.lpData.is_null()
        || data.cbData as usize > LARGEST
    {
        return 0;
    }
    // SAFETY: as above, `cbData` bytes are there.
    let bytes =
        unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize) };
    let Some(second) = decode(bytes) else {
        return 0;
    };
    // Not here: the event loop may be in the middle of something else.
    DISPATCHER.with_borrow(|dispatcher| match dispatcher {
        Some(dispatcher) => dispatcher.post(move || receive(second)),
        None => EARLY.with_borrow_mut(|early| {
            if early.len() < 16 {
                early.push(second);
            }
        }),
    });
    MARK as LRESULT
}

pub(super) fn serve(_: Claim, dispatcher: UiDispatcher) {
    for second in EARLY.take() {
        dispatcher.post(move || receive(second));
    }
    DISPATCHER.set(Some(dispatcher));
}
