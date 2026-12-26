//! The application theme: colours, sizes, text styles and per-widget tokens.

use crate::color::Color;
use crate::reactive::{IntoReactive, ReactiveProp};
use crate::style::{Density, FontWeight};
use web_time::Duration;

/// Colour tokens. `Theme::sagui()` and `Theme::windows()` fill them for light
/// and dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Colors {
    /// Window background.
    pub window: Color,
    /// Background of cards, inputs, lists, tables and neutral buttons.
    pub surface: Color,
    /// Background of menus, popups and dialogs.
    pub surface_raised: Color,
    /// Fill under the pointer on neutral buttons, rows, headers and items.
    pub hover: Color,
    /// Fill of a neutral button or item while it is pressed.
    pub pressed: Color,
    /// Body and control text.
    pub text: Color,
    /// Secondary text: descriptions, placeholders, hints and idle icons.
    pub muted: Color,
    /// Text of disabled controls.
    pub disabled_text: Color,
    /// Background of disabled controls.
    pub disabled_fill: Color,
    /// Faint line around containers and between sections.
    pub hairline: Color,
    /// Outline of checkboxes, radios and switches.
    pub control: Color,
    /// Outline of inputs and neutral buttons.
    pub field: Color,
    /// Bottom edge of inputs, stronger than `field` in the Windows theme.
    pub field_bottom: Color,
    /// Fill of what is checked, selected or active.
    pub accent: Color,
    /// Text and marks drawn on `accent`.
    pub on_accent: Color,
    /// The accent used as text or thin strokes on `window` and `surface`.
    pub accent_ink: Color,
    /// Background of selected rows and text in the focused widget.
    pub selection: Color,
    /// Background of selected rows while the widget is not focused.
    pub selection_inactive: Color,
    /// Background of badges and count pills.
    pub pill: Color,
    /// Text on `pill`.
    pub on_pill: Color,
    /// Fill of the main button.
    pub primary: Color,
    /// Main button under the pointer.
    pub primary_hover: Color,
    /// Main button while pressed.
    pub primary_pressed: Color,
    /// Text on the main button.
    pub on_primary: Color,
    /// Error and destructive ink.
    pub danger: Color,
    /// Success ink.
    pub success: Color,
    /// Warning ink.
    pub warning: Color,
    /// Background behind `danger` text.
    pub danger_soft: Color,
    /// Background behind `success` text.
    pub success_soft: Color,
    /// Background behind `warning` text.
    pub warning_soft: Color,
    /// Keyboard focus ring and focused input border.
    pub focus_ring: Color,
    /// Translucent halo around a focused input.
    pub focus_soft: Color,
    /// Connector lines in trees.
    pub tree_line: Color,
    /// Unfilled part of sliders and progress bars.
    pub track: Color,
    /// Scrollbar thumb.
    pub scrollbar: Color,
    /// Shadow of floating surfaces.
    pub shadow: Color,
    /// Dimmed background behind a modal dialog.
    pub scrim: Color,
}

/// Sizes shared by the whole theme, in DIPs. Changing one of these by hand does
/// not change the matching per-widget token; use [`Theme::radius`] and
/// [`Theme::density`] to change both.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Metrics {
    /// Height of buttons and single-line inputs.
    pub control_height: f32,
    /// Height of list, table and tree rows.
    pub row_height: f32,
    /// Side of checkboxes and radios.
    pub check_size: f32,
    /// Side of icons.
    pub icon_size: f32,
    /// Corner radius of controls.
    pub radius: f32,
    /// Corner radius of cards, menus and dialogs.
    pub container_radius: f32,
    /// Corner radius of checkboxes.
    pub check_radius: f32,
    /// Space between a field label and its control.
    pub gap_label: f32,
    /// Space between two fields.
    pub gap_field: f32,
    /// Space between sections.
    pub gap_section: f32,
    /// Space between the window edge and its content.
    pub window_padding: f32,
}

/// How long the short transitions take. Zero makes one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct MotionTokens {
    /// A hover or press look fading out.
    pub fade: Duration,
    /// A switch thumb, tab underline or segment moving, and an expander,
    /// navigation pane or branch of rows opening and closing.
    pub slide: Duration,
    /// How long the pointer rests before a tooltip appears.
    /// [`Tooltip::delay`](crate::tree::Tooltip::delay) sets it for one.
    pub tooltip_delay: Duration,
}

/// Size and weight of one text role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// Font size in DIPs.
    pub size: f32,
    /// Height of one line in DIPs.
    pub line_height: f32,
    /// Font weight.
    pub weight: FontWeight,
}

/// Text styles by role.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Typography {
    /// `.title()`: page titles.
    pub title: TextStyle,
    /// `.heading()`: section headings.
    pub heading: TextStyle,
    /// Body text, controls, and labels without a preset.
    pub body: TextStyle,
    /// `.field_label()`: field and group labels.
    pub label: TextStyle,
    /// `.caption()`: captions, badges and counts.
    pub caption: TextStyle,
    /// `.code()`: monospace text.
    pub code: TextStyle,
}

/// Button sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ButtonTokens {
    /// Smallest height.
    pub height: f32,
    /// Corner radius.
    pub radius: f32,
    /// Space left and right of the content.
    pub padding_x: f32,
    /// Space above and below the content.
    pub padding_y: f32,
    /// Width of the keyboard focus ring.
    pub focus_width: f32,
    /// Space between the button and its focus ring.
    pub focus_gap: f32,
}

/// Input sizes (text, password, number, select and date fields).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct InputTokens {
    /// Smallest height of a single-line input.
    pub height: f32,
    /// Corner radius.
    pub radius: f32,
    /// Space left and right of the text.
    pub padding_x: f32,
    /// Space above and below the text.
    pub padding_y: f32,
    /// Width of the soft ring around a focused input.
    pub ring_width: f32,
}

/// Checkbox, radio and switch sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct CheckTokens {
    /// Side of the box or circle.
    pub size: f32,
    /// Corner radius of the box.
    pub radius: f32,
    /// Space between the box and its text.
    pub gap: f32,
}

/// Card and group box sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ContainerTokens {
    /// Corner radius.
    pub radius: f32,
    /// Space inside the edge.
    pub padding: f32,
}

/// List, table and tree row sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct RowTokens {
    /// Row height.
    pub height: f32,
    /// Corner radius of the selection and hover fill in lists, trees and sidebars.
    /// The rows of a table are square.
    pub radius: f32,
    /// Space left and right of the content.
    pub padding_x: f32,
    /// Width of the accent bar on a selected row; zero draws none.
    pub accent_bar: f32,
}

/// Menu, popup and dialog sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct FloatingTokens {
    /// Corner radius of the surface.
    pub radius: f32,
    /// Space inside the edge of a menu.
    pub padding: f32,
    /// Height of a menu row.
    pub row_height: f32,
    /// Upper corner radius of a dialog that is a sheet at the bottom of the window.
    pub sheet_radius: f32,
    /// Corner radius of the fill under a menu row.
    pub row_radius: f32,
    /// In a narrow window with controls of a size for touch, dialogs and the lists of
    /// selects and pickers open from the bottom edge. Turn it off with
    /// `.configure(|t| t.floating.sheets = false)`.
    pub sheets: bool,
}

/// Sizes of [`slider`] and [`range_slider`].
///
/// [`slider`]: https://docs.rs/sagui/latest/sagui/prelude/fn.slider.html
/// [`range_slider`]: https://docs.rs/sagui/latest/sagui/widgets/fn.range_slider.html
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct SliderTokens {
    /// Diameter of a thumb.
    pub thumb: f32,
    /// Thickness of the track, at most that of the thumb.
    pub track: f32,
}

/// Sizes of the track of a switch. The knob follows the height.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ToggleTokens {
    pub width: f32,
    pub height: f32,
}

/// Sizes of a progress bar.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ProgressTokens {
    /// Height of a bar that was given none.
    pub height: f32,
}

/// Geometry of badges and count pills. Their height is a line of caption text
/// and the padding above and below it.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct BadgeTokens {
    /// Corner radius; `None` rounds the ends fully.
    pub radius: Option<f32>,
    /// Space left and right of the text.
    pub padding_x: f32,
    /// Space above and below the line of text.
    pub padding_y: f32,
}

/// Geometry of toasts.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ToastTokens {
    /// Width in a window with room for it.
    pub width: f32,
}

/// Geometry of tab strips.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TabsTokens {
    /// Height of a horizontal strip.
    pub height: f32,
    /// Space left and right of a header.
    pub padding_x: f32,
    /// Corner radius of a card or pill and of the fill under the pointer.
    pub radius: f32,
    /// Thickness of the line under the chosen tab of an underline strip.
    pub indicator: f32,
}

/// Thickness of scroll bar thumbs. Rows that scroll leave room for the wider one.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ScrollbarTokens {
    /// At rest.
    pub width: f32,
    /// Under the pointer and while dragged.
    pub hover_width: f32,
}

/// Geometry of tables.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TableTokens {
    /// Height of the row of column headers.
    pub header_height: f32,
}

/// The bars of a phone.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct BarsTokens {
    /// Height of the bar over a page of a `page_stack`, with its title.
    pub page_height: f32,
    /// Height of the bar along the bottom of a `navigation_view`.
    pub bottom_height: f32,
}

/// Accent colour of a theme. `Indigo` and `Blue` are tuned by hand; the others
/// are derived so that text stays readable, which may darken (light mode) or
/// lighten (dark mode) a custom colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Accent {
    Indigo,
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Amber,
    Green,
    Teal,
    Cyan,
    /// Any other colour.
    Custom(Color),
}

impl Accent {
    fn seed(self) -> Color {
        Color::from_hex(match self {
            Self::Indigo => 0x674ACD,
            Self::Blue => 0x2C5CC5,
            Self::Purple => 0x8B5CF6,
            Self::Pink => 0xEC4899,
            Self::Red => 0xEF4444,
            Self::Orange => 0xF97316,
            Self::Amber => 0xF59E0B,
            Self::Green => 0x22C55E,
            Self::Teal => 0x14B8A6,
            Self::Cyan => 0x06B6D4,
            Self::Custom(color) => return color.with_alpha(255),
        })
    }
}

/// The colours an accent replaces, for one mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AccentColors {
    accent: Color,
    on_accent: Color,
    selection: Color,
    pill: Color,
    on_pill: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Preset {
    Sagui,
    Windows,
}

/// Colours, sizes and text styles used by every widget.
///
/// Start from [`Theme::sagui`] (the default) or [`Theme::windows`] and chain
/// [`dark`](Self::dark), [`accent`](Self::accent), [`radius`](Self::radius),
/// [`density`](Self::density) and [`configure`](Self::configure).
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    /// Dark colours. Also sets the native title bar.
    pub dark: bool,
    /// Colour tokens.
    pub colors: Colors,
    /// Shared sizes.
    pub metrics: Metrics,
    /// Text styles.
    pub typography: Typography,
    /// Button sizes.
    pub button: ButtonTokens,
    /// Input sizes.
    pub input: InputTokens,
    /// Checkbox, radio and switch sizes.
    pub check: CheckTokens,
    /// Card and group box sizes.
    pub container: ContainerTokens,
    /// List, table and tree row sizes.
    pub row: RowTokens,
    /// Menu, popup and dialog sizes.
    pub floating: FloatingTokens,
    pub slider: SliderTokens,
    pub toggle: ToggleTokens,
    pub progress: ProgressTokens,
    pub badge: BadgeTokens,
    pub toast: ToastTokens,
    pub tabs: TabsTokens,
    pub scrollbar: ScrollbarTokens,
    pub table: TableTokens,
    pub bars: BarsTokens,
    /// Transition times.
    pub motion: MotionTokens,
    preset: Preset,
    /// Light and dark colours of the chosen accent. Derived once in `accent`,
    /// so apps that never call it do not link the derivation.
    accent_colors: Option<[AccentColors; 2]>,
    /// Set by `dark` and `light`: the app chose a mode, so a theme given to
    /// `App::theme` no longer follows the system.
    pinned: bool,
}

/// Compares how two themes look, not whether their mode was chosen.
impl PartialEq for Theme {
    fn eq(&self, other: &Self) -> bool {
        // Destructured so that a new field cannot be forgotten.
        let Self {
            dark,
            colors,
            metrics,
            typography,
            button,
            input,
            check,
            container,
            row,
            floating,
            slider,
            toggle,
            progress,
            badge,
            toast,
            tabs,
            scrollbar,
            table,
            bars,
            motion,
            preset,
            accent_colors,
            pinned: _,
        } = *self;
        dark == other.dark
            && colors == other.colors
            && metrics == other.metrics
            && typography == other.typography
            && button == other.button
            && input == other.input
            && check == other.check
            && container == other.container
            && row == other.row
            && floating == other.floating
            && slider == other.slider
            && toggle == other.toggle
            && progress == other.progress
            && badge == other.badge
            && toast == other.toast
            && tabs == other.tabs
            && scrollbar == other.scrollbar
            && table == other.table
            && bars == other.bars
            && motion == other.motion
            && preset == other.preset
            && accent_colors == other.accent_colors
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::sagui()
    }
}

impl Theme {
    /// The library's own look and the default, light: near-black main button and the
    /// [`Indigo`](Accent::Indigo) accent. [`accent`](Self::accent) changes the latter.
    pub const fn sagui() -> Self {
        Self::preset(Preset::Sagui, SAGUI_LIGHT, 7.0, 9.0, 4.0, 0.0)
    }

    /// A theme that follows the Windows 11 look, light.
    pub const fn windows() -> Self {
        Self::preset(Preset::Windows, WINDOWS_LIGHT, 4.0, 6.0, 3.0, 3.0)
    }

    const fn preset(
        preset: Preset,
        colors: Colors,
        radius: f32,
        container_radius: f32,
        check_radius: f32,
        accent_bar: f32,
    ) -> Self {
        const fn text(size: f32, line_height: f32, weight: FontWeight) -> TextStyle {
            TextStyle {
                size,
                line_height,
                weight,
            }
        }
        Self {
            dark: false,
            colors,
            metrics: Metrics {
                control_height: 32.0,
                row_height: 32.0,
                check_size: 16.0,
                icon_size: 16.0,
                radius,
                container_radius,
                check_radius,
                gap_label: 4.0,
                gap_field: 16.0,
                gap_section: 16.0,
                window_padding: 20.0,
            },
            typography: Typography {
                title: text(20.0, 28.0, FontWeight::Semibold),
                heading: text(16.0, 22.0, FontWeight::Semibold),
                body: text(14.0, 20.0, FontWeight::Normal),
                label: text(13.0, 18.0, FontWeight::Semibold),
                caption: text(12.0, 16.0, FontWeight::Normal),
                code: text(13.0, 20.0, FontWeight::Normal),
            },
            button: ButtonTokens {
                height: 32.0,
                radius,
                padding_x: 16.0,
                padding_y: 6.0,
                focus_width: 2.0,
                focus_gap: 2.0,
            },
            input: InputTokens {
                height: 32.0,
                radius,
                padding_x: 10.0,
                padding_y: 6.0,
                ring_width: 2.0,
            },
            check: CheckTokens {
                size: 16.0,
                radius: check_radius,
                gap: 8.0,
            },
            container: ContainerTokens {
                radius: container_radius,
                padding: 16.0,
            },
            row: RowTokens {
                height: 32.0,
                radius: check_radius,
                padding_x: 8.0,
                accent_bar,
            },
            floating: FloatingTokens {
                radius: container_radius,
                padding: 4.0,
                row_height: 28.0,
                sheet_radius: container_radius,
                row_radius: check_radius,
                sheets: true,
            },
            slider: SliderTokens {
                thumb: 16.0,
                track: 4.0,
            },
            toggle: ToggleTokens {
                width: 32.0,
                height: 18.0,
            },
            progress: ProgressTokens { height: 6.0 },
            badge: BadgeTokens {
                radius: None,
                padding_x: 8.0,
                padding_y: 2.0,
            },
            toast: ToastTokens { width: 364.0 },
            tabs: TabsTokens {
                height: 36.0,
                padding_x: 12.0,
                radius,
                indicator: 2.0,
            },
            scrollbar: ScrollbarTokens {
                width: 4.0,
                hover_width: 8.0,
            },
            table: TableTokens {
                header_height: 32.0,
            },
            bars: BarsTokens {
                page_height: 40.0,
                bottom_height: 50.0,
            },
            motion: MotionTokens {
                fade: Duration::from_millis(100),
                slide: Duration::from_millis(150),
                tooltip_delay: Duration::from_millis(500),
            },
            preset,
            accent_colors: None,
            pinned: false,
        }
    }

    /// Whether `.dark()` or `.light()` chose the mode.
    pub(crate) fn pinned(&self) -> bool {
        self.pinned
    }

    /// The same theme with dark colours. Passed to `App::theme`, it stays dark
    /// whatever the system setting is. Colour edits made with
    /// [`configure`](Self::configure) are replaced when this changes the mode.
    pub fn dark(mut self) -> Self {
        self.pinned = true;
        self.mode(true)
    }

    /// The same theme with light colours. Passed to `App::theme`, it stays
    /// light whatever the system setting is. Colour edits made with
    /// [`configure`](Self::configure) are replaced when this changes the mode.
    pub fn light(mut self) -> Self {
        self.pinned = true;
        self.mode(false)
    }

    fn mode(mut self, dark: bool) -> Self {
        if self.dark != dark {
            self.dark = dark;
            self.colors = *preset_colors(self.preset, dark);
            self.apply_accent();
        }
        self
    }

    /// Replaces the accent in both modes: what is checked, selected or focused,
    /// plus the main button in the Windows theme. Text on the new colours keeps
    /// a contrast of at least 4.5:1.
    pub fn accent(mut self, accent: Accent) -> Self {
        self.accent_colors =
            Some([false, true].map(|dark| derive(accent, preset_colors(self.preset, dark), dark)));
        self.apply_accent();
        self
    }

    fn apply_accent(&mut self) {
        let Some(sets) = self.accent_colors else {
            return;
        };
        let set = sets[usize::from(self.dark)];
        let c = &mut self.colors;
        c.accent = set.accent;
        c.on_accent = set.on_accent;
        c.accent_ink = set.accent;
        c.selection = set.selection;
        c.pill = set.pill;
        c.on_pill = set.on_pill;
        c.focus_ring = set.accent;
        c.focus_soft = set.accent.with_alpha(FOCUS_SOFT_ALPHA);
        if self.preset == Preset::Windows {
            // Move away from the text colour so it stays readable.
            let away = if set.on_accent == Color::WHITE {
                Color::BLACK
            } else {
                Color::WHITE
            };
            c.primary = set.accent;
            c.primary_hover = mix(set.accent, away, 8);
            c.primary_pressed = mix(set.accent, away, 16);
            c.on_primary = set.on_accent;
        }
    }

    /// Sets the corner radius of controls and scales container and checkbox
    /// corners in proportion.
    pub fn radius(mut self, radius: f32) -> Self {
        let (control, container, check) = match self.preset {
            Preset::Sagui => (7.0, 9.0, 4.0),
            Preset::Windows => (4.0, 6.0, 3.0),
        };
        let radius = radius.max(0.0);
        let container = radius * container / control;
        let check = radius * check / control;
        self.metrics.radius = radius;
        self.metrics.container_radius = container;
        self.metrics.check_radius = check;
        self.button.radius = radius;
        self.input.radius = radius;
        self.check.radius = check;
        self.row.radius = check;
        self.container.radius = container;
        self.floating.radius = container;
        self.floating.row_radius = check;
        self.floating.sheet_radius = container;
        self.tabs.radius = radius;
        self
    }

    /// Sets control and row heights (26, 32 or 44 DIPs) and matching paddings.
    pub fn density(mut self, density: Density) -> Self {
        let (height, padding_y, button_x, input_x, menu_row) = match density {
            Density::Compact => (26.0, 3.0, 12.0, 8.0, 24.0),
            Density::Comfortable => (32.0, 6.0, 16.0, 10.0, 28.0),
            Density::Touch => (44.0, 12.0, 20.0, 12.0, 44.0),
        };
        self.metrics.control_height = height;
        self.metrics.row_height = height;
        self.button.height = height;
        self.button.padding_x = button_x;
        self.button.padding_y = padding_y;
        self.input.height = height;
        self.input.padding_x = input_x;
        self.input.padding_y = padding_y;
        self.row.height = height;
        self.floating.row_height = menu_row;
        self.tabs.height = height + self.metrics.gap_label;
        self.table.header_height = height;
        self.bars.page_height = height + self.metrics.gap_label * 2.0;
        self
    }

    /// Text `factor` times as large, with the controls and rows around it grown by as
    /// much as a line of text did. For the text size a user chose in the system.
    pub fn scale_text(mut self, factor: f32) -> Self {
        if factor == 1.0 {
            return self;
        }
        let room = self.typography.body.line_height * (factor - 1.0);
        // The bar along the bottom holds a caption under an icon.
        self.bars.bottom_height += self.typography.caption.line_height * (factor - 1.0);
        self.toast.width *= factor;
        let t = &mut self.typography;
        for style in [
            &mut t.title,
            &mut t.heading,
            &mut t.body,
            &mut t.label,
            &mut t.caption,
            &mut t.code,
        ] {
            style.size *= factor;
            style.line_height *= factor;
        }
        for height in [
            &mut self.metrics.control_height,
            &mut self.metrics.row_height,
            &mut self.button.height,
            &mut self.input.height,
            &mut self.row.height,
            &mut self.floating.row_height,
            &mut self.tabs.height,
            &mut self.table.header_height,
            &mut self.bars.page_height,
        ] {
            *height += room;
        }
        self
    }

    /// Changes any token by hand, for example
    /// `.configure(|t| t.button.radius = 0.0)`. Nothing is recomputed from the
    /// edit, so call it after `dark`, `light` and `accent`.
    ///
    /// Following the system loads the colours of the other mode, which drops
    /// colour edits. To keep your own colours in both modes, give `App::theme`
    /// a pair: `App::theme((light, dark))` uses each exactly as configured.
    pub fn configure(mut self, edit: impl FnOnce(&mut Self)) -> Self {
        edit(&mut self);
        self
    }

    /// WCAG contrast ratio between two opaque colours, from 1 to 21.
    pub fn contrast(a: Color, b: Color) -> f64 {
        let (a, b) = (relative_luminance(a), relative_luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Black or white, whichever reads better on `background`.
    pub fn foreground_on(background: Color) -> Color {
        if Self::contrast(background, Color::WHITE) >= Self::contrast(background, Color::BLACK) {
            Color::WHITE
        } else {
            Color::BLACK
        }
    }
}

/// Forces light or dark, over what the theme given to `App::theme` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// No override. A theme follows the operating system, also while running,
    /// unless `.dark()` or `.light()` chose its mode.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// Where the theme of an application comes from.
// One value per application, so the unequal variants cost nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
#[non_exhaustive]
pub enum ThemeSource {
    /// One theme.
    Fixed(Theme),
    /// The theme for a light system and the one for a dark system.
    Pair(Theme, Theme),
    /// A signal, memo or closure that owns the theme.
    Live(ReactiveProp<Theme>),
}

impl ThemeSource {
    /// The theme to show. `system_dark` is `None` where the system does not say.
    pub fn resolve(&self, mode: ThemeMode, system_dark: Option<bool>) -> Theme {
        let forced = match mode {
            ThemeMode::System => None,
            ThemeMode::Light => Some(false),
            ThemeMode::Dark => Some(true),
        };
        match self {
            Self::Fixed(theme) => forced
                .or(system_dark.filter(|_| !theme.pinned))
                .map_or(*theme, |dark| theme.mode(dark)),
            Self::Pair(light, dark) => {
                if forced.or(system_dark) == Some(true) {
                    *dark
                } else {
                    *light
                }
            }
            Self::Live(source) => source.eval(),
        }
    }

    /// Whether a change of the system setting changes the theme.
    pub fn follows_os(&self, mode: ThemeMode) -> bool {
        mode == ThemeMode::System
            && match self {
                Self::Fixed(theme) => !theme.pinned,
                Self::Pair(..) => true,
                Self::Live(_) => false,
            }
    }
}

/// What `App::theme` accepts: a [`Theme`], a `(light, dark)` pair of themes, or
/// a signal, memo or closure that yields one theme.
pub trait IntoThemeSource {
    /// Turns the value into the source the application reads its theme from.
    fn into_theme_source(self) -> ThemeSource;
}

impl<T: IntoReactive<Theme>> IntoThemeSource for T {
    fn into_theme_source(self) -> ThemeSource {
        match self.into_reactive() {
            ReactiveProp::Static(theme) => ThemeSource::Fixed(theme),
            live => ThemeSource::Live(live),
        }
    }
}

impl IntoThemeSource for (Theme, Theme) {
    fn into_theme_source(self) -> ThemeSource {
        ThemeSource::Pair(self.0, self.1)
    }
}

impl IntoReactive<Theme> for Theme {
    fn into_reactive(self) -> ReactiveProp<Theme> {
        ReactiveProp::Static(self)
    }
}

fn preset_colors(preset: Preset, dark: bool) -> &'static Colors {
    match (preset, dark) {
        (Preset::Sagui, false) => &SAGUI_LIGHT,
        (Preset::Sagui, true) => &SAGUI_DARK,
        (Preset::Windows, false) => &WINDOWS_LIGHT,
        (Preset::Windows, true) => &WINDOWS_DARK,
    }
}

fn derive(accent: Accent, base: &Colors, dark: bool) -> AccentColors {
    let hex = Color::from_hex;
    // A selected row has to read stronger than one in a list without the focus,
    // which a pale tint, or one made for the other preset, would not.
    let (end, margin) = if dark {
        (Color::WHITE, 1.03)
    } else {
        (Color::BLACK, 1.004)
    };
    let floor = Theme::contrast(base.selection_inactive, base.surface) * margin;
    let strong = |tint| stand_out(tint, end, base.surface, floor);
    match (accent, dark) {
        (Accent::Indigo, false) => AccentColors {
            accent: hex(0x674ACD),
            on_accent: Color::WHITE,
            selection: strong(hex(0xE8E4FF)),
            pill: hex(0xE2DBFC),
            on_pill: hex(0x4B2FAE),
        },
        (Accent::Indigo, true) => AccentColors {
            accent: hex(0xB5A2FF),
            on_accent: hex(0x221844),
            selection: strong(hex(0x3D3860)),
            pill: hex(0x423B64),
            on_pill: hex(0xE4DDFF),
        },
        (Accent::Blue, false) => AccentColors {
            accent: hex(0x2C5CC5),
            on_accent: Color::WHITE,
            selection: strong(hex(0xDDE7FC)),
            pill: hex(0xD6E2FA),
            on_pill: hex(0x1E4390),
        },
        (Accent::Blue, true) => AccentColors {
            accent: hex(0x9DBBFF),
            on_accent: hex(0x0F1D3D),
            selection: strong(hex(0x2C3A61)),
            pill: hex(0x384669),
            on_pill: hex(0xDCE7FF),
        },
        _ => {
            let seed = accent.seed();
            // Tint the surface as much as text and outlines on it allow.
            let mut amount = if dark { 22 } else { 10 };
            let selection = loop {
                let tint = mix(base.surface, seed, amount);
                if amount == 0
                    || (Theme::contrast(base.text, tint) >= 4.5
                        && Theme::contrast(base.muted, tint) >= 4.5
                        && Theme::contrast(base.control, tint) >= 3.0)
                {
                    break tint;
                }
                amount -= 1;
            };
            let selection = strong(selection);
            let pill = mix(base.surface, seed, if dark { 35 } else { 20 });
            let away = if dark { Color::WHITE } else { Color::BLACK };
            let accent = readable(
                seed,
                away,
                &[base.window, base.surface, base.surface_raised, selection],
            );
            AccentColors {
                accent,
                on_accent: Theme::foreground_on(accent),
                selection,
                pill,
                on_pill: readable(accent, away, &[pill]),
            }
        }
    }
}

/// `color` moved towards `end` just far enough to read on every background.
fn readable(color: Color, end: Color, backgrounds: &[Color]) -> Color {
    (0..100)
        .map(|amount| mix(color, end, amount))
        .find(|c| backgrounds.iter().all(|bg| Theme::contrast(*c, *bg) >= 4.5))
        .unwrap_or(end)
}

/// `color` moved towards `end` until its contrast with `surface` is `ratio`.
fn stand_out(color: Color, end: Color, surface: Color, ratio: f64) -> Color {
    // Finer steps than `mix`: there is little room before an outline on the
    // tint stops being readable.
    (0..400)
        .map(|step| crate::animation::Lerp::lerp(&color, &end, f64::from(step) / 400.0))
        .find(|c| Theme::contrast(*c, surface) >= ratio)
        .unwrap_or(end)
}

/// `percent` of the way from `a` to `b`.
fn mix(a: Color, b: Color, percent: u32) -> Color {
    let channel =
        |a: u8, b: u8| ((u32::from(a) * (100 - percent) + u32::from(b) * percent + 50) / 100) as u8;
    Color::rgb(channel(a.r, b.r), channel(a.g, b.g), channel(a.b, b.b))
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

const FOCUS_SOFT_ALPHA: u8 = 64;

macro_rules! colors {
    ($($field:ident: $value:expr,)+) => {
        Colors { $($field: Color::from_hex($value),)+
            focus_soft: Color::from_hex(0).with_alpha(0),
            shadow: Color::from_hex(0).with_alpha(0),
            scrim: Color::from_hex(0).with_alpha(0),
        }
    };
}

/// Fills the translucent tokens, which a hex value cannot express.
const fn translucent(mut c: Colors, shadow: u8, scrim: u8) -> Colors {
    c.focus_soft = c.focus_ring.with_alpha(FOCUS_SOFT_ALPHA);
    c.shadow = Color::rgba(0, 0, 0, shadow);
    c.scrim = Color::rgba(0, 0, 0, scrim);
    c
}

const SAGUI_LIGHT: Colors = translucent(
    colors! {
        window: 0xFCFCFD,
        surface: 0xFFFFFF,
        surface_raised: 0xFFFFFF,
        hover: 0xECECF1,
        pressed: 0xE4E4EA,
        text: 0x17171B,
        muted: 0x60616B,
        disabled_text: 0x9C9DA6,
        disabled_fill: 0xEFEFF2,
        hairline: 0xE3E3E8,
        control: 0x82838F,
        field: 0xC3C4CE,
        field_bottom: 0xC3C4CE,
        accent: 0x674ACD,
        on_accent: 0xFFFFFF,
        accent_ink: 0x674ACD,
        selection: 0xE8E4FF,
        selection_inactive: 0xE7E7EC,
        pill: 0xE2DBFC,
        on_pill: 0x4B2FAE,
        primary: 0x202024,
        primary_hover: 0x35353B,
        primary_pressed: 0x4A4A52,
        on_primary: 0xFFFFFF,
        danger: 0xB42330,
        success: 0x12713F,
        warning: 0x8F5300,
        danger_soft: 0xFDECEE,
        success_soft: 0xE6F6EC,
        warning_soft: 0xFFF3DB,
        focus_ring: 0x674ACD,
        tree_line: 0xD9D9E1,
        track: 0xDEDEE4,
        scrollbar: 0xA9AAB4,
    },
    40,
    90,
);

const SAGUI_DARK: Colors = translucent(
    colors! {
        window: 0x18181D,
        surface: 0x1F1F25,
        surface_raised: 0x26262D,
        hover: 0x34343E,
        pressed: 0x3E3E49,
        text: 0xF6F6FA,
        muted: 0xB1B0BD,
        disabled_text: 0x6E6E79,
        disabled_fill: 0x2A2A31,
        hairline: 0x33333A,
        control: 0x868694,
        field: 0x4A4A56,
        field_bottom: 0x4A4A56,
        accent: 0xB5A2FF,
        on_accent: 0x221844,
        accent_ink: 0xB5A2FF,
        selection: 0x3D3860,
        selection_inactive: 0x393943,
        pill: 0x423B64,
        on_pill: 0xE4DDFF,
        primary: 0xF3F3FA,
        primary_hover: 0xDEDEE6,
        primary_pressed: 0xC9C9D2,
        on_primary: 0x19191F,
        danger: 0xFF97A0,
        success: 0x66D996,
        warning: 0xFFD27D,
        danger_soft: 0x46252B,
        success_soft: 0x1F3A2B,
        warning_soft: 0x43341C,
        focus_ring: 0xB5A2FF,
        tree_line: 0x45454F,
        track: 0x3A3A43,
        scrollbar: 0x5C5C68,
    },
    110,
    140,
);

const WINDOWS_LIGHT: Colors = translucent(
    colors! {
        window: 0xF3F3F3,
        surface: 0xFBFBFB,
        surface_raised: 0xFFFFFF,
        hover: 0xECECEC,
        pressed: 0xE4E4E4,
        text: 0x1A1A1A,
        muted: 0x5C5C5C,
        disabled_text: 0xA0A0A0,
        disabled_fill: 0xEDEDED,
        hairline: 0xE1E1E1,
        control: 0x7E7E7E,
        field: 0xDADADA,
        field_bottom: 0x858585,
        accent: 0x005FB8,
        on_accent: 0xFFFFFF,
        accent_ink: 0x005FB8,
        selection: 0xE2E2E2,
        selection_inactive: 0xE6E6E6,
        pill: 0xDADADA,
        on_pill: 0x1A1A1A,
        primary: 0x005FB8,
        primary_hover: 0x0057A9,
        primary_pressed: 0x00509B,
        on_primary: 0xFFFFFF,
        danger: 0xB3261A,
        success: 0x0E6F0E,
        warning: 0x8A5200,
        danger_soft: 0xFDE7E9,
        success_soft: 0xDFF6DD,
        warning_soft: 0xFFF4CE,
        focus_ring: 0x005FB8,
        tree_line: 0xD6D6D6,
        track: 0xD6D6D6,
        scrollbar: 0xA0A0A0,
    },
    40,
    90,
);

const WINDOWS_DARK: Colors = translucent(
    colors! {
        window: 0x202020,
        surface: 0x2B2B2B,
        surface_raised: 0x313131,
        hover: 0x3E3E3E,
        pressed: 0x474747,
        text: 0xFFFFFF,
        muted: 0xC0C0C0,
        disabled_text: 0x787878,
        disabled_fill: 0x333333,
        hairline: 0x3D3D3D,
        control: 0x9A9A9A,
        field: 0x454545,
        field_bottom: 0x9A9A9A,
        accent: 0x60CDFF,
        on_accent: 0x000000,
        accent_ink: 0x60CDFF,
        selection: 0x4A4A4A,
        selection_inactive: 0x434343,
        pill: 0x484848,
        on_pill: 0xFFFFFF,
        primary: 0x60CDFF,
        primary_hover: 0x6DD1FF,
        primary_pressed: 0x79D5FF,
        on_primary: 0x000000,
        danger: 0xFF99A4,
        success: 0x6CCB5F,
        warning: 0xFCE100,
        danger_soft: 0x442726,
        success_soft: 0x393D1B,
        warning_soft: 0x433519,
        focus_ring: 0x60CDFF,
        tree_line: 0x4A4A4A,
        track: 0x4A4A4A,
        scrollbar: 0x6A6A6A,
    },
    110,
    140,
);

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "source_tests.rs"]
mod source_tests;
