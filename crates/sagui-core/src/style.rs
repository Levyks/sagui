//! Theme and shared layout/style enums.

use std::borrow::Cow;

mod theme;
pub use theme::*;

/// Font weight for text rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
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

/// Combined font family, weight and italic specification.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct FontSpec {
    pub family: FontFamily,
    pub weight: FontWeight,
    /// Slanted text. Default `false`. A backend uses the family's italic face,
    /// or slants the upright one when there is none. The slant may reach a
    /// little past the measured advance, so custom widgets that draw it should
    /// leave room at the end.
    pub italic: bool,
}

impl FontSpec {
    pub const fn new(family: FontFamily, weight: FontWeight) -> Self {
        Self {
            family,
            weight,
            italic: false,
        }
    }

    /// The same font, slanted.
    pub const fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Touch,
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
#[non_exhaustive]
pub enum WindowBackdrop {
    #[default]
    None,
    Mica,
    Acrylic,
    Tabbed,
}
