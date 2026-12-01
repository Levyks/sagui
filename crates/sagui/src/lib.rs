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
        self.run_with(sagui_winit::WinitPlatformHost::with_backend(backend), build_root);
    }

    fn run_windowless(self) {
        self.run_windowless_with(sagui_winit::WinitPlatformHost::new());
    }
}

pub mod prelude {
    pub use sagui_core::app::App;
    pub use sagui_core::color::{Brush, Color};
    pub use sagui_core::event::{Key, Modifiers, MouseButton};
    pub use sagui_core::geometry::{Insets, Point, Rect, Size};
    pub use sagui_core::id::NodeId;
    pub use sagui_core::platform::{
        PlatformHost, TrayClickDisambiguator, TrayIconConfig, TrayMenuItem, TrayMenuMode,
        UiDispatcher,
    };
    pub use sagui_core::reactive::RwSignal;
    pub use sagui_core::render::ImageData;
    pub use sagui_core::style::{
        Alignment, Dock, FontFamily, FontSpec, FontWeight, Theme, WindowBackdrop,
    };
    pub use sagui_core::tree::{Cx, View, WindowCommand};
    pub use sagui_widgets::{
        DockExt, GridCellExt, GridColumn, GridLength, ImageFit, MenuItem, NavItem, SimpleDate,
        SortDirection, TreeNode, border, button, canvas, card, checkbox, color_picker, combo_box,
        context_menu, date_picker, dock_panel, drop_down_button, expander, grid, grid_view,
        group_box, hseparator, hsplitter, hstack, image_view, label, list_box, menu_bar,
        multi_line_text_box, nav_item, navigation_view, numeric_up_down, password_box,
        progress_bar, progress_ring, radio_button, scroll_viewer, segmented_control, slider,
        split_button, tab_control, tab_item, text_box, toast_host, toggle_button, toggle_switch,
        tool_bar, tooltip, tree_view, vseparator, vsplitter, vstack, window_drag_area, wrap_panel,
    };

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
