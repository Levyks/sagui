//! Input translation (winit keys, mouse buttons, borderless resize edges, OS clipboard).

use sagui_core::event::{Key, MouseButton};
use sagui_core::geometry::Point;
#[cfg(not(target_arch = "wasm32"))]
use sagui_core::platform::Clipboard;
use sagui_core::touch::TouchPhase;
use winit::dpi::PhysicalPosition;
use winit::event::{
    MouseButton as WinitMouseButton, MouseScrollDelta, TouchPhase as WinitTouchPhase,
};
use winit::keyboard::{Key as WinitKey, NamedKey};
use winit::window::{CursorIcon, ResizeDirection};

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
}

pub(crate) fn resize_direction_at(
    logical_pos: Point,
    phys_size: winit::dpi::PhysicalSize<u32>,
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
        WinitKey::Character(s) => s.chars().next().map(Key::Char),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
