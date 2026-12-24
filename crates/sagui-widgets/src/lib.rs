//! Built-in desktop controls and layout panels for `sagui`.

pub mod border;
pub mod button;
pub mod calendar;
pub mod canvas;
pub mod checkbox;
pub mod colorpicker;
pub mod combobox;
pub mod custom_paint;
pub mod datepicker;
pub mod decorators;
#[cfg(feature = "devtools")]
pub mod devtools;
pub mod dock;
pub mod dynamic;
mod edit_command;
pub mod expander;
pub mod extra_buttons;
pub mod glyph;
pub mod grid;
pub mod gridview;
pub mod group_box;
mod icons;
pub mod image;
pub mod items;
pub mod label;
pub mod listbox;
pub mod managed_dialogs;
pub mod menu;
pub mod metrics;
pub mod misc;
pub mod multiline_textbox;
pub mod nav_view;
pub mod numeric;
pub mod password;
pub mod popup;
pub mod progress;
pub mod progress_ring;
pub mod radio;
pub mod rich_text;
pub mod scroll;
pub mod segmented;
pub mod separator;
pub mod shapes;
pub mod slider;
pub mod split_button;
pub mod splitter;
pub mod stack;
pub mod syntax;
pub mod syntax_viewer;
pub mod tabs;
mod text_boundary;
mod text_edit;
pub mod textbox;
pub mod toast;
pub mod toggle;
pub mod toggle_button;
pub mod toolbar;
pub mod tooltip;
pub mod treeview;
pub mod uniform_grid;
pub mod viewbox;
pub mod window_drag;
pub mod wrap;

pub use border::{Border, border, card};
pub use button::{Button, button, localized_button};
pub use calendar::{Calendar, CalendarMode, calendar};
pub use canvas::{Canvas, CanvasExt, CanvasItem, CanvasSlot, canvas};
pub use checkbox::{CheckBox, checkbox};
pub use colorpicker::{ColorPicker, color_picker};
pub use combobox::{ComboBox, combo_box};
pub use custom_paint::{CustomPaint, custom_paint};
pub use datepicker::{DatePicker, SimpleDate, date_picker};
pub use decorators::{
    ControlTemplate, ShadowDecorator, TransformDecorator, rotation_decorator, shadow_decorator,
    transform_decorator,
};
#[cfg(feature = "devtools")]
pub use devtools::{DevToolsOverlay, dev_tools_overlay};
pub use dock::{DockExt, DockItem, DockPanel, dock_panel};
pub use dynamic::{
    AdornerLayer, BusyIndicator, ContentTransitionKind, DynView, Either, ItemsControl,
    ItemsPresenterMode, Show, TransitionContent, adorner_layer, busy_indicator, dyn_view, either,
    for_each, for_each_keyed, items_control, show, transition_content,
};
pub use expander::{Expander, expander};
pub use extra_buttons::{ButtonGroup, RepeatButton, button_group, repeat_button};
pub use glyph::{Glyph, GlyphKind, PromptIcon, PromptIconKind, glyph, prompt_icon};
pub use grid::{Grid, GridCellExt, GridItem, GridLength, grid};
pub use gridview::{GridColumn, GridView, SortDirection, grid_view};
pub use image::{
    Image, ImageFit, ImageOrientation, WriteableBitmap, decode_bmp, image_view, orient_image,
};
pub use items::{ItemsSelectionMode, ItemsView, SelectionSet};
pub use label::{IntoTextSource, Label, label};
pub use listbox::{ListBox, list_box};
pub use managed_dialogs::{MessageButton, MessageButtonRole, file_dialog_view, message_box_view};
pub use menu::{ContextMenu, MenuBar, MenuItem, PopupMenu, context_menu, menu_bar, popup_menu};
pub use misc::{
    GroupBox, ProgressRing, SegmentedControl, Separator, ToastHost, ToggleButton, group_box,
    hseparator, progress_ring, segmented_control, toast_host, toggle_button, vseparator,
};
pub use multiline_textbox::{MultiLineTextBox, multi_line_text_box};
pub use nav_view::{
    NavItem, NavigationView, PaneDisplayMode, nav_factory_item, nav_item, navigation_view,
};
pub use numeric::{NumericUpDown, numeric_up_down};
pub use password::{PasswordBox, password_box};
pub use popup::{Popup, PopupPlacement, popup};
pub use progress::{ProgressBar, progress_bar};
pub use radio::{RadioButton, radio_button};
pub use rich_text::{
    MarkupTextBlock, Run, TextAlignment, TextBlock, TextTrimming, TextWrapping, access_text,
    markup_text_block, text_block,
};
pub use scroll::{ScrollBarVisibility, ScrollViewer, scroll_viewer};
pub use shapes::{Shape, path_shape, shape_ellipse, shape_line, shape_rect};
pub use slider::{Slider, slider};
pub use split_button::{DropDownButton, SplitButton, drop_down_button, split_button};
pub use splitter::{Splitter, hsplitter, hsplitter_lengths, vsplitter, vsplitter_lengths};
pub use stack::{Orientation, StackPanel, hstack, vstack};
pub use syntax::{SyntaxLanguage, Token, TokenKind, token_color, tokenize};
pub use syntax_viewer::{SyntaxViewer, syntax_viewer};
pub use tabs::{TabControl, TabItem, TabPlacement, tab_control, tab_factory_item, tab_item};
pub use textbox::{TextBox, text_box};
pub use toggle::{ToggleSwitch, toggle_switch};
pub use toolbar::{ToolBar, tool_bar, tool_bar_host};
pub use tooltip::{ToolTip, ToolTipPlacement, tooltip};
pub use treeview::{TreeLoadCompletion, TreeNode, TreeView, tree_view};
pub use uniform_grid::{UniformGrid, uniform_grid};
pub use viewbox::{Stretch, StretchDirection, Viewbox, viewbox};
pub use window_drag::{WindowDragArea, window_drag_area};
pub use wrap::{WrapPanel, wrap_panel};
