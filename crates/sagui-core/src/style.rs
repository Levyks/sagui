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
    /// A weight by number, from 100 (thin) to 900 (black).
    ///
    /// A family without a face of that weight is measured and drawn in its
    /// nearest one, chosen as CSS does: 600 takes Bold, 300 the regular face.
    /// A variable font bundled with the application is set to the weight itself
    /// where the renderer can; see the rendering guide.
    ///
    /// ```
    /// use sagui_core::style::{FontFamily, FontSpec, FontWeight};
    /// let medium = FontSpec::new(FontFamily::System, FontWeight::Number(500));
    /// ```
    Number(u16),
}

impl FontWeight {
    /// The weight as a number, within 1 and 1000.
    pub const fn value(self) -> u16 {
        match self {
            Self::Normal => 400,
            Self::Semibold => 600,
            Self::Bold => 700,
            Self::Number(0) => 1,
            Self::Number(n) if n > 1000 => 1000,
            Self::Number(n) => n,
        }
    }
}

/// Font family selection for text rendering.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum FontFamily {
    /// Platform default UI sans-serif font (or app-configured default via `App::ui_font`/`font_bytes`).
    #[default]
    System,
    /// Platform monospace font (`Consolas` / `Menlo` / `DejaVu Sans Mono`), or the
    /// family of `App::mono_font`.
    Monospace,
    /// A family by name (e.g. `"Inter"`, `"Cascadia Code"`, `"Georgia"`): one bundled
    /// with `App::font`, else one installed on the system.
    Named(Cow<'static, str>),
}

impl FontFamily {
    pub fn named(name: impl Into<Cow<'static, str>>) -> Self {
        Self::Named(name.into())
    }
}

/// Everything about a font but its size.
///
/// ```
/// use sagui_core::style::{FontFamily, FontSpec, FontWeight};
/// let total = FontSpec::new(FontFamily::System, FontWeight::Bold)
///     .tabular()
///     .spacing(20);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct FontSpec {
    pub family: FontFamily,
    pub weight: FontWeight,
    /// Slanted text. Default `false`. A backend uses the family's italic face,
    /// or slants the upright one when there is none. The slant may reach a
    /// little past the measured advance, so custom widgets that draw it should
    /// leave room at the end.
    pub italic: bool,
    /// Digits of equal width, so that changing numbers do not move. Default
    /// `false`.
    pub tabular: bool,
    /// Extra space after every character, in thousandths of the font size; a
    /// negative value moves them together. Default 0.
    pub spacing: i16,
}

impl FontSpec {
    pub const fn new(family: FontFamily, weight: FontWeight) -> Self {
        Self {
            family,
            weight,
            italic: false,
            tabular: false,
            spacing: 0,
        }
    }

    /// The same font, slanted.
    pub const fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// The same font with digits of equal width.
    pub const fn tabular(mut self) -> Self {
        self.tabular = true;
        self
    }

    /// The same font with extra space after every character, in thousandths of
    /// the font size.
    pub const fn spacing(mut self, thousandths: i16) -> Self {
        self.spacing = thousandths;
        self
    }

    /// The extra space after every character at `font_size`.
    pub fn spacing_at(&self, font_size: f64) -> f64 {
        font_size * f64::from(self.spacing) / 1000.0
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
