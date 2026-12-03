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

    /// Generates a contrast-checked Light or Dark [`Theme`] from a [`ThemeVariant`] and [`ThemeSeed`].
    pub fn from_seed(variant: ThemeVariant, seed: ThemeSeed) -> Self {
        let accent = seed.accent;
        let is_dark = variant == ThemeVariant::Dark;
        let (accent_hover, accent_pressed) = if is_dark {
            (lighten(accent, 0.16), darken(accent, 0.14))
        } else {
            (darken(accent, 0.12), darken(accent, 0.24))
        };
        let accent_text = if relative_luminance(accent) > 0.42 {
            Color::from_hex(0x0F172A)
        } else {
            Color::WHITE
        };
        let focus_ring = Color::rgba(accent.r, accent.g, accent.b, 160);
        let base = if is_dark { Self::DARK } else { Self::LIGHT };
        Self {
            window_bg: seed.window_bg.unwrap_or(base.window_bg),
            surface_bg: seed.surface_bg.unwrap_or(base.surface_bg),
            surface_alt_bg: base.surface_alt_bg,
            border: base.border,
            text: base.text,
            muted_text: base.muted_text,
            accent,
            accent_hover,
            accent_pressed,
            accent_text,
            focus_ring,
            scrollbar_track: base.scrollbar_track,
            scrollbar_thumb: base.scrollbar_thumb,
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

/// Visual state selector for [`StyleSheet`] rules (equivalent to MewUI's `VisualStateFlags` / `StateTrigger`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VisualState {
    #[default]
    Normal,
    Hovered,
    Pressed,
    Focused,
    Disabled,
}

/// Style properties that can be applied by a [`StyleSheet`] rule.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StyleRule {
    pub background: Option<Color>,
    pub foreground: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: Option<f64>,
    pub corner_radius: Option<f64>,
    pub transition_ms: Option<u64>,
}

impl StyleRule {
    pub fn merge(self, overlay: StyleRule) -> StyleRule {
        StyleRule {
            background: overlay.background.or(self.background),
            foreground: overlay.foreground.or(self.foreground),
            border_color: overlay.border_color.or(self.border_color),
            border_width: overlay.border_width.or(self.border_width),
            corner_radius: overlay.corner_radius.or(self.corner_radius),
            transition_ms: overlay.transition_ms.or(self.transition_ms),
        }
    }
}

/// Class-based stylesheet with state triggers (equivalent to MewUI's `StyleSheet` + `Style`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleSheet {
    rules: rustc_hash::FxHashMap<(String, VisualState), StyleRule>,
}

impl StyleSheet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_rule(&mut self, class: impl Into<String>, state: VisualState, rule: StyleRule) {
        self.rules.insert((class.into(), state), rule);
    }

    /// Resolves the merged `StyleRule` for `class` in `state` (merging `Normal` base + state override).
    pub fn resolve(&self, class: &str, state: VisualState) -> StyleRule {
        let base = self
            .rules
            .get(&(class.to_string(), VisualState::Normal))
            .copied()
            .unwrap_or_default();
        if state == VisualState::Normal {
            return base;
        }
        let ov = self
            .rules
            .get(&(class.to_string(), state))
            .copied()
            .unwrap_or_default();
        base.merge(ov)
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
