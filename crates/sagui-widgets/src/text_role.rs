//! Theme text roles and semantic colours shared by `label` and `text_block`.

use sagui_core::color::Color;
use sagui_core::style::{FontWeight, TextStyle, Theme};

/// Which typography entry a text follows.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum TextRole {
    #[default]
    Body,
    Title,
    Heading,
    FieldLabel,
    Description,
    Caption,
    Code,
}

impl TextRole {
    pub(crate) fn style(self, theme: &Theme) -> TextStyle {
        let type_scale = &theme.typography;
        match self {
            Self::Body => type_scale.body,
            Self::Title => type_scale.title,
            Self::Heading => type_scale.heading,
            Self::FieldLabel => type_scale.label,
            // The label size at regular weight, with room to breathe.
            Self::Description => TextStyle {
                size: type_scale.label.size,
                line_height: type_scale.body.line_height,
                weight: FontWeight::Normal,
            },
            Self::Caption => type_scale.caption,
            Self::Code => type_scale.code,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) enum Tone {
    #[default]
    Plain,
    Danger,
    Warning,
    Success,
}

/// An explicit colour wins, then a semantic tone, then muted.
pub(crate) fn text_color(theme: &Theme, color: Option<Color>, tone: Tone, muted: bool) -> Color {
    color.unwrap_or(match tone {
        Tone::Danger => theme.colors.danger,
        Tone::Warning => theme.colors.warning,
        Tone::Success => theme.colors.success,
        Tone::Plain if muted => theme.colors.muted,
        Tone::Plain => theme.colors.text,
    })
}

/// The preset and colour methods of `Label` and `TextBlock`. Sizes and colours
/// come from the theme in effect and change with it; `font_size`,
/// `font_weight` and `color` override them in any order.
macro_rules! text_presets {
    () => {
        /// Page title (`typography.title`).
        #[inline(never)]
        pub fn title(self) -> Self {
            self.role(crate::text_role::TextRole::Title)
        }
        /// Section heading (`typography.heading`).
        #[inline(never)]
        pub fn heading(self) -> Self {
            self.role(crate::text_role::TextRole::Heading)
        }
        /// Field or group label (`typography.label`).
        #[inline(never)]
        pub fn field_label(self) -> Self {
            self.role(crate::text_role::TextRole::FieldLabel)
        }
        /// Explanatory text: smaller and muted.
        #[inline(never)]
        pub fn description(self) -> Self {
            self.role(crate::text_role::TextRole::Description).muted()
        }
        /// Caption, badge or count (`typography.caption`).
        #[inline(never)]
        pub fn caption(self) -> Self {
            self.role(crate::text_role::TextRole::Caption)
        }
        /// Monospace text (`typography.code`).
        #[inline(never)]
        pub fn code(self) -> Self {
            self.role(crate::text_role::TextRole::Code).monospace()
        }
        fn role(mut self, role: crate::text_role::TextRole) -> Self {
            self.role = role;
            self
        }
        /// The theme's error colour.
        #[inline(never)]
        pub fn danger(mut self) -> Self {
            self.tone = crate::text_role::Tone::Danger;
            self
        }
        /// The theme's warning colour.
        #[inline(never)]
        pub fn warning(mut self) -> Self {
            self.tone = crate::text_role::Tone::Warning;
            self
        }
        /// The theme's success colour.
        #[inline(never)]
        pub fn success(mut self) -> Self {
            self.tone = crate::text_role::Tone::Success;
            self
        }
    };
}
