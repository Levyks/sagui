//! `sagui` — A tiny, agile, code-first cross-platform Rust GUI framework.

pub use sagui_core as core;
pub use sagui_widgets as widgets;

#[cfg(feature = "winit")]
pub use sagui_winit as winit;

#[cfg(feature = "wgpu")]
pub use sagui_wgpu as wgpu;

#[cfg(feature = "sw")]
pub use sagui_sw as sw;

#[cfg(feature = "gdi")]
pub use sagui_gdi as gdi;

#[cfg(feature = "d2d")]
pub use sagui_d2d as d2d;

#[cfg(feature = "headless")]
pub use sagui_headless as headless;

pub use sagui_core::app::App;
pub use sagui_core::localization;

/// Convenience extension on `App` to run with the default enabled `PlatformHost`.
#[cfg(all(
    feature = "winit",
    any(
        feature = "sw",
        all(feature = "gdi", windows),
        all(feature = "d2d", windows),
        feature = "wgpu"
    )
))]
pub trait AppRunExt {
    fn run<V: sagui_core::tree::View + 'static>(self, build_root: impl FnOnce() -> V + 'static);
    fn run_with_backend<V: sagui_core::tree::View + 'static>(
        self,
        backend: sagui_winit::RenderBackend,
        build_root: impl FnOnce() -> V + 'static,
    );
    fn run_windowless(self);
}

#[cfg(all(
    feature = "winit",
    any(
        feature = "sw",
        all(feature = "gdi", windows),
        all(feature = "d2d", windows),
        feature = "wgpu"
    )
))]
impl AppRunExt for App {
    fn run<V: sagui_core::tree::View + 'static>(self, build_root: impl FnOnce() -> V + 'static) {
        self.run_with(sagui_winit::WinitPlatformHost::new(), build_root);
    }

    fn run_with_backend<V: sagui_core::tree::View + 'static>(
        self,
        backend: sagui_winit::RenderBackend,
        build_root: impl FnOnce() -> V + 'static,
    ) {
        self.run_with(
            sagui_winit::WinitPlatformHost::with_backend(backend),
            build_root,
        );
    }

    fn run_windowless(self) {
        self.run_windowless_with(sagui_winit::WinitPlatformHost::new());
    }
}

pub mod prelude {
    pub use sagui_core::animation::{
        AnimatedValue, DiscreteKeyframeTrack, Easing, Keyframe, KeyframeTrack, Lerp,
    };
    pub use sagui_core::app::App;
    pub use sagui_core::channel::{SendError, UiSender};
    pub use sagui_core::color::{
        Brush, Color, GradientStop, LinearGradient, RadialGradient, StrokeLineCap, StrokeLineJoin,
        StrokeStyle,
    };
    pub use sagui_core::command::{
        CommandId, CommandRouter, InputMap, InputMapMatch, KeyChord, KeySequence, StandardCommands,
    };
    pub use sagui_core::diagnostics::FramePerformanceStats;
    pub use sagui_core::event::{
        DataObject, DragDropEffects, ImeEvent, Key, Modifiers, MouseButton,
    };
    pub use sagui_core::geometry::{Affine, Insets, Point, Rect, Size};
    pub use sagui_core::id::NodeId;
    pub use sagui_core::platform::{
        DispatcherMergeKey, DispatcherPriority, PlatformHost, TrayClickDisambiguator,
        TrayIconConfig, TrayMenuItem, TrayMenuMode, UiDispatcher, WindowStartupLocation,
    };
    pub use sagui_core::reactive::{
        Effect, IntoReactive, Memo, ReactiveProp, ReactiveScope, ReadSignal, RwSignal, Signal,
        SignalSlice, ValidatedSignal, ValidationError, WriteSignal, batch, on_cleanup, signal,
    };
    pub use sagui_core::render::{
        BitmapCache, FillRule, ImageData, ImageFilter, PathGeometry, PathOp, RenderPrimitiveStats,
        apply_image_filter,
    };
    pub use sagui_core::style::{
        Alignment, BuiltInAccent, Dock, FontFamily, FontSpec, FontWeight, StyleRule, StyleSheet,
        Theme, ThemeSeed, ThemeVariant, VisualState, WindowBackdrop,
    };
    pub use sagui_core::tree::{
        CursorType, Cx, NodeRef, ReactiveInvalidation, View, ViewExt, WindowCommand, scoped_view,
    };
    pub use sagui_widgets::{
        CalendarMode, CanvasExt, CanvasItem, ContentTransitionKind, ControlTemplate, DockExt,
        GlyphKind, GridCellExt, GridColumn, GridLength, ImageFit, ImageOrientation,
        ItemsPresenterMode, ItemsSelectionMode, ItemsView, MenuItem, MessageButton,
        MessageButtonRole, NavItem, PaneDisplayMode, PopupPlacement, PromptIconKind, Run,
        ScrollBarVisibility, SelectionSet, SimpleDate, SortDirection, Stretch, StretchDirection,
        SyntaxLanguage, TabPlacement, TextAlignment, TextTrimming, TextWrapping, ToolTipPlacement,
        TreeLoadCompletion, TreeNode, WriteableBitmap, access_text, adorner_layer, border,
        busy_indicator, button, button_group, calendar, canvas, card, checkbox, color_picker,
        combo_box, context_menu, custom_paint, date_picker, decode_bmp, dock_panel,
        drop_down_button, dyn_view, either, expander, file_dialog_view, for_each, for_each_keyed,
        glyph, grid, grid_view, group_box, hseparator, hsplitter, hsplitter_lengths, hstack,
        image_view, items_control, label, list_box, localized_button, markup_text_block, menu_bar,
        message_box_view, multi_line_text_box, nav_factory_item, nav_item, navigation_view,
        numeric_up_down, orient_image, password_box, path_shape, popup, progress_bar,
        progress_ring, prompt_icon, radio_button, repeat_button, rotation_decorator, scroll_viewer,
        segmented_control, shadow_decorator, shape_ellipse, shape_line, shape_rect, show, slider,
        split_button, syntax_viewer, tab_control, tab_factory_item, tab_item, text_block, text_box,
        toast_host, toggle_button, toggle_switch, tool_bar, tool_bar_host, tooltip,
        transform_decorator, transition_content, tree_view, uniform_grid, viewbox, vseparator,
        vsplitter, vsplitter_lengths, vstack, window_drag_area, wrap_panel,
    };

    #[cfg(feature = "devtools")]
    pub use sagui_widgets::{DevToolsOverlay, dev_tools_overlay};

    #[cfg(all(
        feature = "winit",
        any(
            feature = "sw",
            all(feature = "gdi", windows),
            all(feature = "d2d", windows),
            feature = "wgpu"
        )
    ))]
    pub use crate::AppRunExt as _;
    #[cfg(feature = "winit")]
    pub use sagui_winit::RenderBackend;
    #[cfg(all(feature = "winit", feature = "dialogs", not(target_arch = "wasm32")))]
    pub use sagui_winit::dialogs::{FileDialog, MessageBox};
}
