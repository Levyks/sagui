//! Input translation (winit keys, mouse buttons, borderless resize edges, OS clipboard).

use crate::sys::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use crate::sys::event::{
    Ime, MouseButton as WinitMouseButton, MouseScrollDelta, TouchPhase as WinitTouchPhase,
};
use crate::sys::keyboard::{Key as WinitKey, ModifiersState, NamedKey};
use crate::sys::window::{CursorIcon, ResizeDirection, Window};
use sagui_core::event::{ImeEvent, Key, Modifiers, MouseButton};
use sagui_core::geometry::{Point, Rect};
#[cfg(not(target_arch = "wasm32"))]
use sagui_core::platform::Clipboard;
use sagui_core::touch::TouchPhase;
use sagui_core::tree::UiTree;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct OsClipboard(pub(crate) arboard::Clipboard);

#[cfg(not(target_arch = "wasm32"))]
impl Clipboard for OsClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.0.get_text().ok()
    }

    fn set_text(&mut self, text: &str) {
        let _ = self.0.set_text(text.to_owned());
    }

    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// Puts `paths` on the system clipboard if `clipboard` is that; `None` if it is
/// not.
#[cfg(not(target_arch = "wasm32"))]
#[inline(never)]
pub fn set_files_on(
    clipboard: &mut dyn std::any::Any,
    paths: &[std::path::PathBuf],
) -> Option<bool> {
    let os = clipboard.downcast_mut::<OsClipboard>()?;
    Some(os.0.set().file_list(paths).is_ok())
}

pub(crate) fn resize_direction_at(
    logical_pos: Point,
    phys_size: crate::sys::dpi::PhysicalSize<u32>,
    scale: f64,
) -> Option<ResizeDirection> {
    let w = phys_size.width as f64 / scale;
    let h = phys_size.height as f64 / scale;
    let edge = 6.0;
    let left = logical_pos.x < edge;
    let right = logical_pos.x > w - edge;
    let top = logical_pos.y < edge;
    let bottom = logical_pos.y > h - edge;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}

pub(crate) fn resize_cursor(dir: ResizeDirection) -> CursorIcon {
    match dir {
        ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::NwseResize,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::NeswResize,
    }
}

pub(crate) fn logical_point(pos: PhysicalPosition<f64>, scale: f64) -> Point {
    Point::new(pos.x / scale, pos.y / scale)
}

/// Wheel movement in lines. Pixel deltas are physical, so they depend on `scale`.
pub(crate) fn wheel_lines(delta: MouseScrollDelta, scale: f64) -> (f64, f64) {
    const LINE: f64 = 36.0;
    match delta {
        MouseScrollDelta::LineDelta(x, y) => (x as f64, y as f64),
        MouseScrollDelta::PixelDelta(p) => (p.x / scale / LINE, p.y / scale / LINE),
    }
}

pub(crate) fn map_touch_phase(phase: WinitTouchPhase) -> TouchPhase {
    match phase {
        WinitTouchPhase::Started => TouchPhase::Started,
        WinitTouchPhase::Moved => TouchPhase::Moved,
        WinitTouchPhase::Ended => TouchPhase::Ended,
        WinitTouchPhase::Cancelled => TouchPhase::Cancelled,
    }
}

pub(crate) fn map_mouse_button(button: WinitMouseButton) -> Option<MouseButton> {
    match button {
        WinitMouseButton::Left => Some(MouseButton::Left),
        WinitMouseButton::Right => Some(MouseButton::Right),
        WinitMouseButton::Middle => Some(MouseButton::Middle),
        WinitMouseButton::Back => Some(MouseButton::Back),
        WinitMouseButton::Forward => Some(MouseButton::Forward),
        WinitMouseButton::Other(_) => None,
    }
}

pub(crate) fn map_key(key: &WinitKey) -> Option<Key> {
    match key {
        WinitKey::Named(NamedKey::Tab) => Some(Key::Tab),
        WinitKey::Named(NamedKey::Enter) => Some(Key::Enter),
        WinitKey::Named(NamedKey::Space) => Some(Key::Space),
        WinitKey::Named(NamedKey::Escape) => Some(Key::Escape),
        WinitKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
        WinitKey::Named(NamedKey::Delete) => Some(Key::Delete),
        WinitKey::Named(NamedKey::ArrowLeft) => Some(Key::Left),
        WinitKey::Named(NamedKey::ArrowRight) => Some(Key::Right),
        WinitKey::Named(NamedKey::ArrowUp) => Some(Key::Up),
        WinitKey::Named(NamedKey::ArrowDown) => Some(Key::Down),
        WinitKey::Named(NamedKey::Home) => Some(Key::Home),
        WinitKey::Named(NamedKey::End) => Some(Key::End),
        WinitKey::Named(NamedKey::PageUp) => Some(Key::PageUp),
        WinitKey::Named(NamedKey::PageDown) => Some(Key::PageDown),
        WinitKey::Named(NamedKey::Insert) => Some(Key::Insert),
        WinitKey::Named(NamedKey::ContextMenu) => Some(Key::ContextMenu),
        WinitKey::Named(named) => function_key(*named).map(Key::F),
        WinitKey::Character(s) => s.chars().next().map(Key::Char),
        _ => None,
    }
}

fn function_key(key: NamedKey) -> Option<u8> {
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
    let index = KEYS.iter().position(|k| *k == key)?;
    Some(index as u8 + 1)
}

pub(crate) fn map_ime(ime: Ime) -> ImeEvent {
    match ime {
        Ime::Enabled => ImeEvent::Enabled,
        Ime::Preedit(text, cursor) => ImeEvent::Preedit { text, cursor },
        Ime::Commit(text) => ImeEvent::Commit(text),
        Ime::Disabled => ImeEvent::Disabled,
    }
}

/// Tells the IME where the caret is, if it moved, so that its candidate list opens there.
pub(crate) fn update_ime_area(window: &Window, tree: &UiTree, last: &mut Option<Rect>) {
    let area = tree.ime_cursor_area();
    if area == *last {
        return;
    }
    *last = area;
    if let Some(area) = area {
        window.set_ime_cursor_area(
            LogicalPosition::new(area.x0, area.y0),
            LogicalSize::new(area.width(), area.height()),
        );
    }
}

pub(crate) fn map_modifiers(state: ModifiersState) -> Modifiers {
    let mut m = Modifiers::empty();
    m.set(Modifiers::SHIFT, state.shift_key());
    m.set(Modifiers::CTRL, state.control_key());
    m.set(Modifiers::ALT, state.alt_key());
    m.set(Modifiers::META, state.super_key());
    m
}

/// The text a key press enters, or `None` if it is a shortcut or a control key.
pub(crate) fn typed_text(text: Option<&str>, modifiers: Modifiers) -> Option<&str> {
    let text = text.filter(|t| !t.is_empty() && !t.chars().all(char::is_control))?;
    let held = modifiers & (Modifiers::CTRL | Modifiers::ALT | Modifiers::META);
    let types = if held.is_empty() {
        true
    } else if cfg!(target_os = "macos") {
        // Option enters special characters.
        held == Modifiers::ALT
    } else {
        // AltGr may be reported as Ctrl+Alt. It enters symbols and accented letters, while
        // plain letters and digits with Ctrl+Alt are shortcuts.
        held == Modifiers::CTRL | Modifiers::ALT && !text.chars().all(|c| c.is_ascii_alphanumeric())
    };
    types.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_do_not_type_but_alt_gr_does() {
        let alt_gr = Modifiers::CTRL | Modifiers::ALT;
        assert_eq!(typed_text(Some("a"), Modifiers::SHIFT), Some("a"));
        assert_eq!(typed_text(Some("a"), Modifiers::CTRL), None);
        assert_eq!(typed_text(Some("\r"), Modifiers::empty()), None);
        assert_eq!(typed_text(None, Modifiers::empty()), None);
        if !cfg!(target_os = "macos") {
            assert_eq!(typed_text(Some("/"), alt_gr), Some("/"));
            assert_eq!(typed_text(Some("ą"), alt_gr), Some("ą"));
            assert_eq!(typed_text(Some("s"), alt_gr), None);
            assert_eq!(typed_text(Some("/"), Modifiers::ALT), None);
        }
    }

    #[test]
    fn physical_input_is_divided_by_the_scale_factor() {
        let p = PhysicalPosition::new(300.0, 150.0);
        assert_eq!(logical_point(p, 1.0), Point::new(300.0, 150.0));
        assert_eq!(logical_point(p, 2.0), Point::new(150.0, 75.0));

        let pixels = |y| MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y));
        assert_eq!(wheel_lines(pixels(72.0), 1.0), (0.0, 2.0));
        assert_eq!(wheel_lines(pixels(144.0), 2.0), (0.0, 2.0));
        // Lines are not a distance on screen.
        let lines = MouseScrollDelta::LineDelta(1.0, -3.0);
        assert_eq!(wheel_lines(lines, 2.0), (1.0, -3.0));
    }
}
