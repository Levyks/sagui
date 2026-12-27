//! Built-in desktop controls and layout panels for `sagui`.
//!
//! The guides are in the package `sagui`, in `docs`. AI agents start with
//! [`docs/ai-agents.md`](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/ai-agents.md).

#[macro_use]
mod text_role;
mod text_tools;

// All concrete builders expose the same modifiers. A single property pass
// at build time preserves their inherent methods regardless of modifier order.
macro_rules! common_size {
    () => {
        #[inline(never)]
        pub fn size(
            self,
            w: impl sagui_core::reactive::IntoReactive<f64>,
            h: impl sagui_core::reactive::IntoReactive<f64>,
        ) -> Self {
            self.frame_size(w, h)
        }
    };
}
macro_rules! common_width {
    () => {
        #[inline(never)]
        pub fn width(self, w: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.frame_width(w)
        }
    };
}
macro_rules! common_height {
    () => {
        #[inline(never)]
        pub fn height(self, h: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.frame_height(h)
        }
    };
}
/// A limit on one side of a view, as a method of its builder.
macro_rules! common_limit {
    ($($name:ident)*) => {$(
        #[doc = concat!("Sets `", stringify!($name), "`, in DIPs, of the view's outer size.")]
        pub fn $name(mut self, value: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::$name((), value));
            self
        }
    )*};
}
/// Makes `$name` hold its fields, `$parts`, in one box. A chain of modifiers then moves
/// a pointer, and what a panic in the middle of it has to clean up is one call: with the
/// fields by value both are repeated in the application for each builder it writes.
///
/// For the same reason modifiers are not inlined: an application calls them everywhere.
macro_rules! boxed_builder {
    ($name:ident, $parts:ident) => {
        impl std::ops::Deref for $name {
            type Target = $parts;
            fn deref(&self) -> &$parts {
                &self.0
            }
        }
        impl std::ops::DerefMut for $name {
            fn deref_mut(&mut self) -> &mut $parts {
                &mut self.0
            }
        }
    };
}
macro_rules! common_modifiers {
    () => {
        common_limit!(min_width max_height);
        common_modifiers!(without min_width max_height);
    };
    // For a builder whose own `min_width` or `max_height` means something else.
    (without min_width) => {
        common_limit!(max_height);
        common_modifiers!(without min_width max_height);
    };
    (without max_height) => {
        common_limit!(min_width);
        common_modifiers!(without min_width max_height);
    };
    (without min_width max_height) => {
        common_limit!(max_width min_height);
        #[inline(never)]
        pub fn visible(mut self, value: impl sagui_core::reactive::IntoReactive<bool>) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::visible((), value));
            self
        }
        #[inline(never)]
        pub fn clip_to_bounds(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<bool>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::clip_to_bounds((), value));
            self
        }
        #[inline(never)]
        pub fn enabled(mut self, value: impl sagui_core::reactive::IntoReactive<bool>) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::enabled((), value));
            self
        }
        #[inline(never)]
        pub fn disabled(self, value: impl sagui_core::reactive::IntoReactive<bool>) -> Self {
            self.disabled_when(value)
        }
        #[inline(never)]
        pub fn disabled_when(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<bool>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::disabled_when((), value));
            self
        }
        #[inline(never)]
        pub fn margin(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<sagui_core::geometry::Insets>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::margin((), value));
            self
        }
        #[inline(never)]
        pub fn align_self(
            mut self,
            first: impl sagui_core::reactive::IntoReactive<sagui_core::style::Alignment>,
            second: impl sagui_core::reactive::IntoReactive<sagui_core::style::Alignment>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::align_self((), first, second));
            self
        }
        #[inline(never)]
        pub fn h_align(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<sagui_core::style::Alignment>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::h_align((), value));
            self
        }
        #[inline(never)]
        pub fn v_align(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<sagui_core::style::Alignment>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::v_align((), value));
            self
        }
        #[inline(never)]
        pub fn frame_width(mut self, value: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::frame_width((), value));
            self
        }
        #[inline(never)]
        pub fn frame_height(mut self, value: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::frame_height((), value));
            self
        }
        #[inline(never)]
        pub fn frame_width_auto(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<Option<f64>>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::frame_width_auto((), value));
            self
        }
        #[inline(never)]
        pub fn frame_height_auto(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<Option<f64>>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::frame_height_auto((), value));
            self
        }
        #[inline(never)]
        pub fn frame_size(
            mut self,
            first: impl sagui_core::reactive::IntoReactive<f64>,
            second: impl sagui_core::reactive::IntoReactive<f64>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::frame_size((), first, second));
            self
        }
        #[inline(never)]
        pub fn min_size(
            mut self,
            first: impl sagui_core::reactive::IntoReactive<f64>,
            second: impl sagui_core::reactive::IntoReactive<f64>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::min_size((), first, second));
            self
        }
        #[inline(never)]
        pub fn max_size(
            mut self,
            first: impl sagui_core::reactive::IntoReactive<f64>,
            second: impl sagui_core::reactive::IntoReactive<f64>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::max_size((), first, second));
            self
        }
        #[inline(never)]
        pub fn cursor(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<sagui_core::tree::CursorType>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::cursor((), value));
            self
        }
        #[inline(never)]
        pub fn tooltip(self, text: impl sagui_core::reactive::IntoReactive<String>) -> Self {
            self.with_tooltip(text)
        }
        #[inline(never)]
        pub fn with_tooltip(
            mut self,
            value: impl sagui_core::reactive::IntoReactive<String>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::with_tooltip((), value));
            self
        }
        #[inline(never)]
        pub fn accessible_label(mut self, label: impl crate::label::IntoTextSource) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::accessible_label((), label.into_text_source()));
            self
        }
        #[inline(never)]
        pub fn test_id(mut self, id: impl Into<String>) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::test_id((), id));
            self
        }
        #[inline(never)]
        pub fn flex(mut self, weight: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::flex((), weight));
            self
        }
        #[inline(never)]
        pub fn bind_ref(mut self, node_ref: sagui_core::tree::NodeRef) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::bind_ref((), node_ref));
            self
        }
        #[inline(never)]
        pub fn fill_width(mut self) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::fill_width(()));
            self
        }
        /// The width of the parent up to `max_width`, in the middle of it.
        #[inline(never)]
        pub fn centered(
            mut self,
            max_width: impl sagui_core::reactive::IntoReactive<f64>,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::centered((), max_width));
            self
        }
        #[inline(never)]
        pub fn hug_width(mut self) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::hug_width(()));
            self
        }
        /// Lets the view be dragged, carrying what `payload` returns when the drag starts.
        #[inline(never)]
        pub fn draggable<Payload: 'static>(
            mut self,
            payload: impl Fn() -> Payload + 'static,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::draggable((), payload));
            self
        }
        /// Which effects, such as copying or moving, a drag of this view offers.
        #[inline(never)]
        pub fn drag_effects(mut self, effects: sagui_core::event::DragDropEffects) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::drag_effects((), effects));
            self
        }
        /// What follows the pointer while this view is dragged.
        #[inline(never)]
        pub fn drag_preview<Preview: sagui_core::tree::View + 'static>(
            mut self,
            view: impl Fn() -> Preview + 'static,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::drag_preview((), view));
            self
        }
        /// Called when a drag of this view ends, with what the target did or `None`.
        #[inline(never)]
        pub fn on_drag_end(
            mut self,
            f: impl FnMut(Option<sagui_core::event::DragDropEffects>) + 'static,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::on_drag_end((), f));
            self
        }
        /// Takes values of type `Payload` dropped on this view.
        #[inline(never)]
        pub fn on_drop<Payload: 'static>(
            mut self,
            f: impl FnMut(Payload, sagui_core::event::DropInfo) + 'static,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::on_drop((), f));
            self
        }
        /// Refuses the dropped values for which `f` says `false`.
        #[inline(never)]
        pub fn accept_drop<Payload: 'static>(
            mut self,
            f: impl Fn(&Payload) -> bool + 'static,
        ) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::accept_drop((), f));
            self
        }
        /// Which effects a drop on this view may have.
        #[inline(never)]
        pub fn drop_effects(mut self, effects: sagui_core::event::DragDropEffects) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::drop_effects((), effects));
            self
        }
        /// Called with `true` when a drag this view would take is over it, and `false` when not.
        #[inline(never)]
        pub fn on_drag_over(mut self, f: impl FnMut(bool) + 'static) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::on_drag_over((), f));
            self
        }
        /// Whether the view is outlined while a drag it would take is over it.
        #[inline(never)]
        pub fn drop_highlight(mut self, highlight: bool) -> Self {
            self.modifiers
                .push(sagui_core::tree::ViewExt::drop_highlight((), highlight));
            self
        }
    };
}
mod adornment;
pub mod badge;
pub mod border;
pub mod breadcrumbs;
pub mod button;
pub mod calendar;
pub mod canvas;
pub mod checkbox;
mod click_open;
mod clicks;
mod collapse;
pub mod colorpicker;
mod control_line;
pub mod custom_paint;
mod cut_tip;
mod fold;
pub mod select;
pub use engine::Row;
pub mod empty_state;
mod mask;
pub mod skeleton;
pub use engine::SelectedKeys;
pub use engine::{IntoSource, Query, Remote, Reply, Sort, remote};
mod date;
pub use select::{
    BeforeRules, Choice, HasRules, NoRules, OptionState, Select, SelectValue, select, select_of,
};
pub mod datepicker;
pub mod daterange;
pub mod decorators;
#[cfg(feature = "devtools")]
pub mod devtools;
pub mod dialog;
pub mod dock;
pub mod drag;
pub mod drop_zone;
pub mod dynamic;
mod palette;
pub mod timeinput;
// Not yet used by the widgets: select, table and list move onto it next.
mod edit_command;
#[allow(dead_code, unused_imports)]
mod engine;
pub mod expander;
pub mod extra_buttons;
mod fit;
pub mod form;
mod list_reorder;
mod load;
pub use load::{Action, Load, LoadState, LoadView, load, task};
pub mod reorder;
mod row_drag;
pub use form::{Form, FormButton, FormField, FormState, field, form, reset_button, submit_button};
pub mod glyph;
pub mod grid;
pub mod group_box;
pub mod icon;
// `field` and `floating` gain callers as widgets move to them.
#[allow(dead_code)]
mod chrome;
mod details;
mod icon_press;
mod icons;
pub mod image;
mod info_bar;
pub mod label;
mod list;
mod list_fold;
mod master_detail;
mod metric_card;
mod status;
mod status_dot;
pub use list::{List, list};
mod virtual_list;
mod virtual_rows;
pub use virtual_list::{VirtualGrid, VirtualItems, VirtualList, virtual_grid, virtual_list};
mod code_box;
mod code_indent;
mod code_marks;
pub mod managed_dialogs;
mod markup_link;
pub mod menu;
pub mod misc;
pub mod multiline_textbox;
pub mod nav_view;
pub mod numeric;
mod page_stack;
pub mod password;
pub mod popup;
pub mod progress;
pub mod progress_ring;
pub mod radio;
mod refresh;
pub mod responsive;
pub mod rich_text;
mod router;
pub mod scroll;
pub mod segmented;
pub mod separator;
pub mod shapes;
pub mod slider;
pub mod split_button;
pub mod splitter;
pub mod stack;
mod swipe;
pub mod syntax;
pub mod table;
pub mod tabs;
mod text_area;
mod text_boundary;
mod text_edit;
pub mod text_handle;
mod text_lines;
pub mod textbox;
pub mod toast;
pub mod toggle;
pub mod toggle_button;
pub mod toolbar;
pub mod tooltip;
pub mod tree;
mod zoom;
pub use tree::{CheckBehavior, CheckSet, CheckState, Tree, TreeLoad, TreeRow, tree};
pub mod uniform_grid;
pub mod viewbox;
pub mod window_drag;
pub mod wrap;

pub use badge::BadgeTone;
pub use badge::{Badge, badge, count_pill};
pub use border::{Border, border, card};
pub use breadcrumbs::{Breadcrumbs, Crumb, breadcrumbs, crumb};
pub use button::icon_button;
pub use button::{Button, button, localized_button};
pub use calendar::{Calendar, CalendarMode, calendar};
pub use canvas::{Canvas, CanvasExt, CanvasItem, CanvasSlot, canvas};
pub use checkbox::{CheckBox, checkbox};
pub use colorpicker::{ColorPicker, color_picker};
pub use custom_paint::{CustomPaint, custom_paint};
#[cfg(feature = "chrono")]
pub use date::InvalidDateTime;
pub use date::{DateValue, SimpleTime};
pub use datepicker::{DatePicker, SimpleDate, date_picker};
pub use daterange::{DateRangePicker, date_range_picker};
pub use decorators::{ControlTemplate, ShadowDecorator, shadow_decorator};
pub use details::{Detail, DetailView, Details, detail, detail_view, details};
#[cfg(feature = "devtools")]
pub use devtools::{DevToolsOverlay, dev_tools_overlay};
pub use dialog::{Dialog, bottom_sheet, dialog};
pub use dialog::{DialogButtons, dialog_buttons};
pub use dock::{DockExt, DockItem, DockPanel, dock_panel};
pub use drag::{DropEdge, drop_edge, paint_drop_mark};
pub use drop_zone::{DropZone, drop_zone};
pub use dynamic::{
    AdornerLayer, BusyIndicator, ContentTransitionKind, DynView, Either, ItemsControl,
    ItemsPresenterMode, Show, TransitionContent, adorner_layer, busy_indicator, dyn_view, either,
    for_each, for_each_keyed, items_control, show, transition_content,
};
pub use empty_state::{EmptyState, empty_state};
pub use expander::{Expander, expander};
pub use extra_buttons::{ButtonGroup, RepeatButton, button_group, repeat_button};
pub use form::{FormControl, ValidationReply, form_field};
pub use glyph::{Glyph, GlyphKind, PromptIcon, PromptIconKind, glyph, prompt_icon};
pub use grid::{Grid, GridCellExt, GridItem, GridLength, grid};
pub use icon::{IconView, icon};
pub use image::{
    Image, ImageFit, ImageOrientation, WriteableBitmap, decode_bmp, image_view, orient_image,
};
pub use info_bar::{InfoBar, info_bar};
pub use label::{IntoTextSource, Label, label};
pub use managed_dialogs::{MessageButton, MessageButtonRole, file_dialog_view, message_box_view};
pub use master_detail::{MasterDetail, master_detail};
pub use menu::{ContextMenu, MenuBar, MenuItem, PopupMenu, context_menu, menu_bar, popup_menu};
pub use menu::{IntoItemIcon, ItemIcon};
pub use metric_card::{MetricCard, metric_card};
pub use misc::{
    GroupBox, ProgressRing, Segmented, Separator, ToastHost, ToggleButton, group_box, hseparator,
    progress_ring, segmented, toast_host, toggle_button, vseparator,
};
pub use multiline_textbox::{MultiLineTextBox, multi_line_text_box};
pub use nav_view::{
    NavItem, NavigationView, PaneDisplayMode, nav_factory_item, nav_item, nav_route, nav_routes,
    nav_section, navigation_view,
};
pub use numeric::{NumberValue, NumericUpDown, numeric_up_down};
pub use page_stack::{PageStack, Pages, page_stack};
pub use palette::{CommandPalette, PaletteItem, command_palette, palette_item};
pub use password::{PasswordBox, password_box};
pub use popup::{Popup, PopupPlacement, popup};
pub use progress::{ProgressBar, progress_bar};
pub use radio::{IntoOptions, RadioGroup, radio_group};
pub use radio::{RadioButton, radio_button};
pub use refresh::{PullToRefresh, pull_to_refresh};
pub use reorder::Reorder;
pub use responsive::{Breakpoints, Responsive, breakpoints, responsive};
pub use rich_text::{
    MarkupTextBlock, Run, TextAlignment, TextBlock, TextTrimming, TextWrapping, access_text,
    markup_text_block, text_block,
};
#[doc(hidden)]
pub use router::link_routes;
pub use router::{Leaving, Link, PathParts, RoutePath, Router, RouterView, link, router};
pub use scroll::{ScrollBarVisibility, ScrollHandle, ScrollViewer, scroll_handle, scroll_viewer};
pub use shapes::{Shape, path_shape, shape_ellipse, shape_line, shape_rect};
pub use skeleton::{Skeleton, skeleton, skeleton_text};
pub use slider::{RangeSlider, range_slider};
pub use slider::{Slider, slider};
pub use split_button::{DropDownButton, SplitButton, drop_down_button, split_button};
pub use splitter::{Splitter, hsplitter, hsplitter_lengths, vsplitter, vsplitter_lengths};
pub use stack::{Orientation, StackPanel, hstack, layers, spacer, vstack};
pub use status_dot::{StatusDot, status_dot};
pub use swipe::{SwipeAction, SwipeActions, swipe_action, swipe_actions};
pub use syntax::{Language, LineState, Token, TokenKind, token_color};
pub use table::{CellEditor, Column, Table, TableSelection, TableState, table, table_state};
pub use tabs::{
    TabControl, TabItem, TabPlacement, TabsStyle, tab_control, tab_factory_item, tab_item,
};
pub use tabs::{TabDrag, TabLink, TabMove, tab_link};
#[doc(hidden)]
pub use text_edit::use_text_tools;
pub use textbox::{InputStyle, TextBox, text_box};
pub use timeinput::{TimeInput, time_input};
pub use toast::{ToastId, ToastPlacement, ToastRef, Toasts, toasts};
pub use toggle::{ToggleSwitch, toggle_switch};
pub use toolbar::{ToolBar, tool_bar, tool_bar_host};
pub use tooltip::tooltip_view;
pub use tooltip::{ToolTip, ToolTipPlacement, tooltip};
pub use tree::ScrollBehavior;
pub use uniform_grid::{UniformGrid, uniform_grid};
pub use viewbox::{Stretch, StretchDirection, Viewbox, viewbox};
pub use window_drag::{WindowDragArea, window_drag_area};
pub use wrap::{WrapPanel, wrap_panel};
pub use zoom::{Zoomable, zoomable};

/// The text matching of the built-in searches, for filters of your own.
pub mod search {
    pub use crate::fold::{fold, matches_words};
}
pub use code_box::{CodeBox, IntoCode, code_box};
pub use code_marks::{CodeMark, MarkTone};
pub use text_handle::{TextHandle, text_handle};

use sagui_core::{id::NodeId, tree::UiTree};

/// Reads a widget's source and builds it.
type Build<'a> = Box<dyn FnOnce(&mut UiTree) -> NodeId + 'a>;

/// `tree.mount` for the data widgets, out of line: inlined into a `build`, every
/// item type would get a copy of it.
#[inline(never)]
fn mount_out_of_line(tree: &mut UiTree, make: Build<'_>) -> NodeId {
    tree.mount(move |tree| make(tree))
}
