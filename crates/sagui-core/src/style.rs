//! Theme palette and shared layout/style enums.

use crate::color::Color;
use std::borrow::Cow;

/// Font weight for text rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontWeight {
    #[default]
    Normal,
    /// Weight 600. A family without a Semibold face is measured and drawn in
    /// [`Bold`](Self::Bold) instead.
    Semibold,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Touch,
}

impl crate::reactive::IntoReactive<Theme> for Theme {
    fn into_reactive(self) -> crate::reactive::ReactiveProp<Theme> {
        crate::reactive::ReactiveProp::Static(self)
    }
}

/// Semantic color palette for Light and Dark themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub selection: Color,
    pub selection_inactive: Color,
    pub accent_ink: Color,
    pub track: Color,
    pub disabled_bg: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
    pub divider: Color,
    pub control_height: u16,
    pub radius: u16,
    pub spacing: u16,
    pub body_size: u16,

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
    pub const fn light() -> Self {
        Self::LIGHT
    }
    pub const fn dark() -> Self {
        Self::DARK
    }
    pub fn density(mut self, d: Density) -> Self {
        (self.control_height, self.spacing, self.radius) = match d {
            Density::Compact => (26, 6, 4),
            Density::Comfortable => (32, 8, 6),
            Density::Touch => (44, 12, 8),
        };
        self
    }
    pub fn contrast(a: Color, b: Color) -> f64 {
        let (a, b) = (relative_luminance(a), relative_luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn foreground_on(bg: Color) -> Color {
        if Self::contrast(bg, Color::WHITE) >= Self::contrast(bg, Color::BLACK) {
            Color::WHITE
        } else {
            Color::BLACK
        }
    }

    pub const LIGHT: Self = Self {
        selection: Color::from_hex(0xDFE9FC),
        selection_inactive: Color::from_hex(0xE9EEF5),
        accent_ink: Color::from_hex(0x2056CC),
        track: Color::from_hex(0xDAE2EE),
        disabled_bg: Color::from_hex(0xE5EAF1),
        danger: Color::from_hex(0xB72032),
        success: Color::from_hex(0x107442),
        warning: Color::from_hex(0x965500),
        divider: Color::from_hex(0xCED8E5),
        control_height: 32,
        radius: 6,
        spacing: 8,
        body_size: 14,
        window_bg: Color::from_hex(0xF8FAFC),
        surface_bg: Color::from_hex(0xFFFFFF),
        surface_alt_bg: Color::from_hex(0xF1F5F9),
        border: Color::from_hex(0xCBD5E1),
        text: Color::from_hex(0x0F172A),
        muted_text: Color::from_hex(0x52637A),
        accent: Color::from_hex(0x235BD5),
        accent_hover: Color::from_hex(0x1C4EC1),
        accent_pressed: Color::from_hex(0x193FA5),
        accent_text: Color::WHITE,
        focus_ring: Color::rgba(59, 130, 246, 150),
        scrollbar_track: Color::from_hex(0xE2E8F0),
        scrollbar_thumb: Color::from_hex(0x94A3B8),
    };

    pub const DARK: Self = Self {
        selection: Color::from_hex(0x2A405E),
        selection_inactive: Color::from_hex(0x2E3D51),
        accent_ink: Color::from_hex(0x91BFFF),
        track: Color::from_hex(0x475569),
        disabled_bg: Color::from_hex(0x293649),
        danger: Color::from_hex(0xFF96A0),
        success: Color::from_hex(0x61DA93),
        warning: Color::from_hex(0xFFD380),
        divider: Color::from_hex(0x42546D),
        control_height: 32,
        radius: 6,
        spacing: 8,
        body_size: 14,
        window_bg: Color::from_hex(0x0F172A),
        surface_bg: Color::from_hex(0x1E293B),
        surface_alt_bg: Color::from_hex(0x334155),
        border: Color::from_hex(0x475569),
        text: Color::from_hex(0xF8FAFC),
        muted_text: Color::from_hex(0x94A3B8),
        accent: Color::from_hex(0x87B6FF),
        accent_hover: Color::from_hex(0xACCEFF),
        accent_pressed: Color::from_hex(0x72A6F8),
        accent_text: Color::from_hex(0x0F172A),
        focus_ring: Color::from_hex(0x93C5FD),
        scrollbar_track: Color::from_hex(0x475569),
        scrollbar_thumb: Color::from_hex(0x64748B),
    };

    /// Generates a contrast-checked Light or Dark [`Theme`] from a [`ThemeVariant`] and [`ThemeSeed`].
    pub fn from_seed(variant: ThemeVariant, seed: ThemeSeed) -> Self {
        let accent = seed.accent;
        let is_dark = variant == ThemeVariant::Dark;
        let accent_text = Self::foreground_on(accent);
        let (accent_hover, accent_pressed) = if accent_text == Color::BLACK {
            (lighten(accent, 0.12), lighten(accent, 0.23))
        } else {
            (darken(accent, 0.12), darken(accent, 0.24))
        };
        let base = if is_dark { Self::DARK } else { Self::LIGHT };
        let surface = seed.surface_bg.unwrap_or(base.surface_bg);
        let window = seed.window_bg.unwrap_or(base.window_bg);
        let accent_ink =
            if Self::contrast(accent, surface).min(Self::contrast(accent, window)) >= 4.5 {
                accent
            } else {
                base.accent_ink
            };
        let focus_ring = accent_ink;
        Self {
            window_bg: seed.window_bg.unwrap_or(base.window_bg),
            surface_bg: seed.surface_bg.unwrap_or(base.surface_bg),
            surface_alt_bg: base.surface_alt_bg,
            border: base.border,
            text: base.text,
            muted_text: base.muted_text,
            accent,
            accent_ink,
            selection: accent.with_alpha(38),
            accent_hover,
            accent_pressed,
            accent_text,
            focus_ring,
            scrollbar_track: base.scrollbar_track,
            scrollbar_thumb: base.scrollbar_thumb,
            ..base
        }
    }
}

fn relative_luminance(c: Color) -> f64 {
    let to_lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * to_lin(c.r) + 0.7152 * to_lin(c.g) + 0.0722 * to_lin(c.b)
}

fn lighten(c: Color, amount: f64) -> Color {
    let mix = |v: u8| ((v as f64) + (255.0 - v as f64) * amount).clamp(0.0, 255.0) as u8;
    Color::rgba(mix(c.r), mix(c.g), mix(c.b), c.a)
}

fn darken(c: Color, amount: f64) -> Color {
    let mix = |v: u8| ((v as f64) * (1.0 - amount)).clamp(0.0, 255.0) as u8;
    Color::rgba(mix(c.r), mix(c.g), mix(c.b), c.a)
}

/// Light or Dark theme variant (equivalent to MewUI's `ThemeVariant`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeVariant {
    #[default]
    Light,
    Dark,
}

/// Built-in accent color presets (equivalent to MewUI's `BuiltInAccent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BuiltInAccent {
    #[default]
    Blue,
    Indigo,
    Purple,
    Pink,
    Red,
    Orange,
    Amber,
    Green,
    Teal,
    Cyan,
    Terracotta,
}

impl BuiltInAccent {
    pub const fn color(self) -> Color {
        match self {
            Self::Blue => Color::from_hex(0x3B82F6),
            Self::Indigo => Color::from_hex(0x6366F1),
            Self::Purple => Color::from_hex(0x8B5CF6),
            Self::Pink => Color::from_hex(0xEC4899),
            Self::Red => Color::from_hex(0xEF4444),
            Self::Orange => Color::from_hex(0xF97316),
            Self::Amber => Color::from_hex(0xF59E0B),
            Self::Green => Color::from_hex(0x22C55E),
            Self::Teal => Color::from_hex(0x14B8A6),
            Self::Cyan => Color::from_hex(0x06B6D4),
            Self::Terracotta => Color::from_hex(0xE05A2B),
        }
    }
}

/// Seed configuration for generating a full [`Theme`] palette (equivalent to MewUI's `ThemeSeed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeSeed {
    pub accent: Color,
    pub window_bg: Option<Color>,
    pub surface_bg: Option<Color>,
}

impl ThemeSeed {
    pub const fn from_accent(accent: BuiltInAccent) -> Self {
        Self {
            accent: accent.color(),
            window_bg: None,
            surface_bg: None,
        }
    }

    pub const fn custom(accent: Color) -> Self {
        Self {
            accent,
            window_bg: None,
            surface_bg: None,
        }
    }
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

#[test]
fn accent_is_readable_across_states() {
    for theme in [Theme::LIGHT, Theme::DARK] {
        for color in [theme.accent, theme.accent_hover, theme.accent_pressed] {
            assert!(Theme::contrast(color, theme.accent_text) >= 4.5);
        }
    }
    for byte in 0..=255u8 {
        let t = Theme::from_seed(
            ThemeVariant::Light,
            ThemeSeed::custom(Color::rgb(byte, 255 - byte, byte)),
        );
        for color in [t.accent, t.accent_hover, t.accent_pressed] {
            assert!(Theme::contrast(color, t.accent_text) >= 4.5);
        }
    }
}
