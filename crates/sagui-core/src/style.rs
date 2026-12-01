//! Theme palette and shared layout/style enums.

use crate::color::Color;
use std::borrow::Cow;

/// Font weight for text rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontWeight {
    #[default]
    Normal,
    Bold,
}

/// Font family selection for text rendering.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum FontFamily {
    /// Platform default UI sans-serif font (or app-configured default via `App::font_family`/`font_bytes`).
    #[default]
    System,
    /// Platform monospace font (`Consolas` / `Menlo` / `DejaVu Sans Mono`).
    Monospace,
    /// Explicit installed font family name (e.g. `"Inter"`, `"Cascadia Code"`, `"Georgia"`).
    Named(Cow<'static, str>),
}

impl FontFamily {
    pub fn named(name: impl Into<Cow<'static, str>>) -> Self {
        Self::Named(name.into())
    }
}

/// Combined font family + weight specification.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct FontSpec {
    pub family: FontFamily,
    pub weight: FontWeight,
}

impl FontSpec {
    pub const fn new(family: FontFamily, weight: FontWeight) -> Self {
        Self { family, weight }
    }
}

/// Semantic color palette for Light and Dark themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub window_bg: Color,
    pub surface_bg: Color,
    pub surface_alt_bg: Color,
    pub border: Color,
    pub text: Color,
    pub muted_text: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub accent_text: Color,
    pub focus_ring: Color,
    pub scrollbar_track: Color,
    pub scrollbar_thumb: Color,
}

impl Theme {
    pub const LIGHT: Self = Self {
        window_bg: Color::from_hex(0xF8FAFC),
        surface_bg: Color::from_hex(0xFFFFFF),
        surface_alt_bg: Color::from_hex(0xF1F5F9),
        border: Color::from_hex(0xCBD5E1),
        text: Color::from_hex(0x0F172A),
        muted_text: Color::from_hex(0x64748B),
        accent: Color::from_hex(0x3B82F6),
        accent_hover: Color::from_hex(0x2563EB),
        accent_pressed: Color::from_hex(0x1D4ED8),
        accent_text: Color::WHITE,
        focus_ring: Color::rgba(59, 130, 246, 150),
        scrollbar_track: Color::from_hex(0xE2E8F0),
        scrollbar_thumb: Color::from_hex(0x94A3B8),
    };

    pub const DARK: Self = Self {
        window_bg: Color::from_hex(0x0F172A),
        surface_bg: Color::from_hex(0x1E293B),
        surface_alt_bg: Color::from_hex(0x334155),
        border: Color::from_hex(0x475569),
        text: Color::from_hex(0xF8FAFC),
        muted_text: Color::from_hex(0x94A3B8),
        accent: Color::from_hex(0x3B82F6),
        accent_hover: Color::from_hex(0x60A5FA),
        accent_pressed: Color::from_hex(0x2563EB),
        accent_text: Color::WHITE,
        focus_ring: Color::from_hex(0x93C5FD),
        scrollbar_track: Color::from_hex(0x1E293B),
        scrollbar_thumb: Color::from_hex(0x64748B),
    };
}

impl Default for Theme {
    fn default() -> Self {
        Self::LIGHT
    }
}

/// Edge docking position used by `DockPanel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dock {
    #[default]
    Left,
    Top,
    Right,
    Bottom,
}

/// Alignment along a single axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

/// Optional OS window backdrop material (Windows 11 DWM Mica / Acrylic / Tabbed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowBackdrop {
    #[default]
    None,
    Mica,
    Acrylic,
    Tabbed,
}
