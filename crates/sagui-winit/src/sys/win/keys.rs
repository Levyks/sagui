//! From the keys of Windows to those of an application.

use super::event::{DeviceId, ElementState, KeyEvent, Modifiers, WindowEvent};
use super::event_loop::window_event;
use super::keyboard::{Key, ModifiersState, NamedKey};
use super::window::{State, WindowId};
use std::cell::Cell;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, GetKeyboardLayout, GetKeyboardState, ToUnicodeEx, VK_APPS, VK_BACK, VK_CONTROL,
    VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F12, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT,
    VK_LMENU, VK_LWIN, VK_MENU, VK_NEXT, VK_PACKET, VK_PRIOR, VK_PROCESSKEY, VK_RCONTROL,
    VK_RETURN, VK_RIGHT, VK_RMENU, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, MSG, PM_REMOVE, PeekMessageW, WM_CHAR, WM_DEADCHAR, WM_SYSCHAR, WM_SYSDEADCHAR,
};

fn down(key: u16) -> bool {
    // SAFETY: it only asks, for the message being answered.
    unsafe { GetKeyState(key.into()) < 0 }
}

/// Without changing which dead key is waiting.
const LEAVE_DEAD_KEYS: u32 = 1 << 2;

/// What `key` enters by the layout in use, with the keys of `held` down. Negative counts
/// are dead keys.
fn entered(key: u16, scan: u32, held: &[u8; 256]) -> (i32, [u16; 8]) {
    let mut text = [0; 8];
    // SAFETY: the buffers are as long as the call is told.
    let count = unsafe {
        ToUnicodeEx(
            key.into(),
            scan,
            held.as_ptr(),
            text.as_mut_ptr(),
            text.len() as i32,
            LEAVE_DEAD_KEYS,
            GetKeyboardLayout(0),
        )
    };
    (count, text)
}

/// Whether the right Alt key of the layout in use enters more characters.
fn has_alt_gr() -> bool {
    thread_local! {
        static KNOWN: Cell<(isize, bool)> = const { Cell::new((0, false)) };
    }
    // SAFETY: it only asks.
    let layout = unsafe { GetKeyboardLayout(0) } as isize;
    let (known, has) = KNOWN.get();
    if known == layout {
        return has;
    }
    let mut held = [0; 256];
    for key in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU] {
        held[key as usize] = 0x80;
    }
    let has = (0x30..=0xE2).any(|key| {
        let (count, text) = entered(key, 0, &held);
        count < 0 || count > 0 && text[0] >= 0x20
    });
    KNOWN.set((layout, has));
    has
}

fn alt_gr() -> bool {
    down(VK_RMENU) && has_alt_gr()
}

/// The modifiers held now. AltGr is none: it is part of the characters it enters.
fn modifiers() -> ModifiersState {
    let alt_gr = alt_gr();
    ModifiersState {
        shift: down(VK_SHIFT),
        control: down(VK_CONTROL) && !alt_gr,
        alt: down(VK_MENU) && !alt_gr,
        logo: down(VK_LWIN) || down(VK_RWIN),
    }
}

/// Tells of modifiers that changed, here or while another window had the keyboard.
pub(super) fn sync(state: &State, id: WindowId) {
    change(state, id, modifiers());
}

fn change(state: &State, id: WindowId, now: ModifiersState) {
    if state.with(|p| std::mem::replace(&mut p.modifiers, now)) != now {
        window_event(id, WindowEvent::ModifiersChanged(Modifiers(now)));
    }
}

fn named(key: u16) -> Option<NamedKey> {
    Some(match key {
        VK_TAB => NamedKey::Tab,
        VK_RETURN => NamedKey::Enter,
        VK_SPACE => NamedKey::Space,
        VK_ESCAPE => NamedKey::Escape,
        VK_BACK => NamedKey::Backspace,
        VK_DELETE => NamedKey::Delete,
        VK_LEFT => NamedKey::ArrowLeft,
        VK_RIGHT => NamedKey::ArrowRight,
        VK_UP => NamedKey::ArrowUp,
        VK_DOWN => NamedKey::ArrowDown,
        VK_HOME => NamedKey::Home,
        VK_END => NamedKey::End,
        VK_PRIOR => NamedKey::PageUp,
        VK_NEXT => NamedKey::PageDown,
        VK_INSERT => NamedKey::Insert,
        VK_APPS => NamedKey::ContextMenu,
        VK_F1..=VK_F12 => {
            const KEYS: [NamedKey; 12] = [
                NamedKey::F1,
                NamedKey::F2,
                NamedKey::F3,
                NamedKey::F4,
                NamedKey::F5,
                NamedKey::F6,
                NamedKey::F7,
                NamedKey::F8,
                NamedKey::F9,
                NamedKey::F10,
                NamedKey::F11,
                NamedKey::F12,
            ];
            KEYS[usize::from(key - VK_F1)]
        }
        _ => return None,
    })
}

/// The key itself: with Ctrl or Alt it is still the letter, so that shortcuts find it.
fn logical(key: u16, scan: u32) -> Key {
    if let Some(named) = named(key) {
        return Key::Named(named);
    }
    if matches!(key, VK_PROCESSKEY | VK_PACKET) {
        return Key::Unidentified;
    }
    let mut held = [0; 256];
    // SAFETY: the call writes 256 bytes.
    unsafe { GetKeyboardState(held.as_mut_ptr()) };
    if !alt_gr() {
        for key in [
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_MENU,
            VK_LMENU,
            VK_RMENU,
        ] {
            held[key as usize] = 0;
        }
    }
    let (count, text) = entered(key, scan, &held);
    let text = String::from_utf16_lossy(&text[..count.clamp(0, 8) as usize]);
    if text.is_empty() || text.starts_with(char::is_control) {
        return Key::Unidentified;
    }
    Key::Character(text)
}

/// Takes the characters `TranslateMessage` made of the press being answered, and says
/// whether it is that of a dead key, which waits for the next.
fn typed(state: &State, window: HWND, system: bool) -> (Option<String>, bool) {
    let (first, last) = if system {
        (WM_SYSCHAR, WM_SYSDEADCHAR)
    } else {
        (WM_CHAR, WM_DEADCHAR)
    };
    let mut dead = false;
    let mut units: Vec<u16> = state.with(|p| p.half.take()).into_iter().collect();
    // SAFETY: a MSG is plain data, and the calls get one that is valid.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, window, first, last, PM_REMOVE) != 0 {
            if message.message != first {
                dead |= message.message == last;
                continue;
            }
            let unit = message.wParam as u16;
            if system && unit == u16::from(b' ') {
                // Alt+Space opens the menu of the window.
                DefWindowProcW(window, first, message.wParam, message.lParam);
                continue;
            }
            units.push(unit);
        }
    }
    (text_of(state, units), dead)
}

/// Keeps back the first half of a character whose second comes with the next press.
fn text_of(state: &State, mut units: Vec<u16>) -> Option<String> {
    if let Some(half) = units.pop_if(|unit| (0xD800..0xDC00).contains(unit)) {
        state.with(|p| p.half = Some(half));
    }
    (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
}

fn key_event(id: WindowId, event: KeyEvent, is_synthetic: bool) {
    window_event(
        id,
        WindowEvent::KeyboardInput {
            device_id: DeviceId,
            event,
            is_synthetic,
        },
    );
}

pub(super) fn pressed(state: &State, window: HWND, key: u16, data: LPARAM, system: bool) {
    let id = WindowId(window as isize);
    sync(state, id);
    let scan = (data >> 16) as u32 & 0xFF;
    let (text, dead) = typed(state, window, system);
    let logical_key = match (key, &text) {
        // Characters that came from no key: an emoji panel, a program that types.
        (VK_PACKET, Some(text)) => Key::Character(text.clone()),
        _ if dead => Key::Unidentified,
        _ => logical(key, scan),
    };
    let event = KeyEvent {
        logical_key,
        text,
        state: ElementState::Pressed,
        repeat: data & (1 << 30) != 0,
    };
    state.with(|p| {
        p.held.retain(|(held, _)| *held != key);
        p.held.push((key, event.clone()));
    });
    key_event(id, event, false);
}

pub(super) fn released(state: &State, window: HWND, key: u16, data: LPARAM) {
    let id = WindowId(window as isize);
    sync(state, id);
    // As it was pressed: Shift may have been let go in between.
    let held = state.with(|p| {
        let at = p.held.iter().position(|(held, _)| *held == key)?;
        Some(p.held.swap_remove(at).1)
    });
    let logical_key = held.map_or_else(
        || logical(key, (data >> 16) as u32 & 0xFF),
        |event| event.logical_key,
    );
    key_event(id, let_go(logical_key), false);
}

fn let_go(logical_key: Key) -> KeyEvent {
    KeyEvent {
        logical_key,
        text: None,
        state: ElementState::Released,
        repeat: false,
    }
}

/// A character no press asked for, such as Alt with a number of the keypad.
pub(super) fn character(state: &State, window: HWND, unit: u16) {
    let mut units: Vec<u16> = state.with(|p| p.half.take()).into_iter().collect();
    units.push(unit);
    let Some(text) = text_of(state, units) else {
        return;
    };
    let event = KeyEvent {
        logical_key: Key::Unidentified,
        text: Some(text),
        state: ElementState::Pressed,
        repeat: false,
    };
    key_event(WindowId(window as isize), event, false);
}

/// The keyboard goes to another window, which gets the releases.
pub(super) fn leave(state: &State, id: WindowId) {
    let held = state.with(|p| {
        p.half = None;
        std::mem::take(&mut p.held)
    });
    for (_, event) in held {
        key_event(id, let_go(event.logical_key), true);
    }
    change(state, id, ModifiersState::default());
}
