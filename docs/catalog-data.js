// Complete sagui component catalog metadata (live WebAssembly slots).
// Every `slot` index matches `crates/sagui-wasm-demo/src/catalog.rs` 1-to-1.

export const CATALOG = [
  // ---- Showcase ----
  {
    id: "full-app-demo",
    name: "Full App Demo",
    category: "Showcase",
    expanded: true,
    description: "Realistic multi-page desktop application (Service Deployment Studio) combining MenuBar, ToolBar, NavigationView, forms, a table, custom 2D Canvas sparkline, ToastHost, and clock-driven animations.",
    variants: [
      {
        label: "Service Deployment Studio",
        slot: 57,
        code: `// Composing a realistic multi-page desktop app with sagui:
toast_host(
    messages,
    dock_panel((
        vstack((top_menu, top_toolbar)).dock_top(),
        navigation_view(
            nav_page,
            vec![
                nav_item("Deploy Form", form_page).icon("D"),
                nav_item("Services", services_page).icon("S"),
                nav_item("Animations", motion_page).icon("A"),
            ],
        )
        .pane_width(145.0),
    )),
)`
      }
    ]
  },

  // ---- Buttons & Actions ----
  {
    id: "button",
    name: "Button",
    category: "Buttons & Actions",
    description: "Interactive push button supporting keyboard activation (Space/Enter), neutral, primary, quiet and link styles, and disabled state.",
    variants: [
      {
        label: "Default",
        slot: 0,
        code: `let clicks = signal(0);

hstack((
    button("Click me").on_click(move || clicks.update(|c| *c += 1)),
    label(move || format!("Clicked {} times", clicks.get())).muted(),
))
.spacing(12.0)
.align(Alignment::Center)`
      },
      {
        label: "Pill / Rounded",
        slot: 1,
        code: `let clicks = signal(0);

button("Save Changes")
    .primary()
    .corner_radius(20.0)
    .on_click(move || clicks.update(|c| *c += 1))`
      },
      {
        label: "Disabled",
        slot: 2,
        code: `hstack((
    button("Disabled").disabled(true),
    button("Rounded Disabled").corner_radius(20.0).disabled(true),
))
.spacing(12.0)`
      }
    ]
  },
  {
    id: "toggle-button",
    name: "ToggleButton",
    category: "Buttons & Actions",
    description: "Latched push button bound to an RwSignal<bool>, ideal for formatting toolbars.",
    variants: [
      {
        label: "Default",
        slot: 3,
        code: `let bold = signal(true);
let italic = signal(false);

hstack((
    toggle_button("Bold", bold),
    toggle_button("Italic", italic),
))
.spacing(8.0)`
      }
    ]
  },
  {
    id: "dropdown-button",
    name: "DropDownButton",
    category: "Buttons & Actions",
    description: "Button with a trailing chevron that opens a floating PopupMenu anchored below it.",
    variants: [
      {
        label: "Default",
        slot: 4,
        code: `drop_down_button(
    "Export",
    vec![
        MenuItem::action("Export PNG", |_| { /* ... */ }),
        MenuItem::action("Export SVG", |_| { /* ... */ }),
        MenuItem::separator(),
        MenuItem::action("Export PDF", |_| { /* ... */ }),
    ],
)`
      }
    ]
  },
  {
    id: "split-button",
    name: "SplitButton",
    category: "Buttons & Actions",
    description: "Primary action button paired with an independent dropdown menu chevron segment.",
    variants: [
      {
        label: "Default",
        slot: 5,
        code: `split_button(
    "Run",
    |_cx| println!("Primary Run clicked!"),
    vec![
        MenuItem::action("Run with Debug", |_| {}),
        MenuItem::action("Run Release", |_| {}),
    ],
)`
      }
    ]
  },
  {
    id: "toolbar",
    name: "ToolBar",
    category: "Buttons & Actions",
    description: "Styled horizontal action strip with subtle surface background and bottom divider.",
    variants: [
      {
        label: "Default",
        slot: 6,
        code: `let bold = signal(true);

tool_bar((
    button("New"),
    button("Save"),
    vseparator(),
    toggle_button("Bold", bold),
    vseparator(),
    drop_down_button("More", vec![MenuItem::action("About", |_| {})]),
))`
      }
    ]
  },

  // ---- Text & Inputs ----
  {
    id: "label",
    name: "Label",
    category: "Text & Inputs",
    description: "Static or reactive text display with configurable font size, weight, monospace family, and muted styling.",
    variants: [
      {
        label: "Normal",
        slot: 7,
        code: `label("The quick brown fox jumps over the lazy dog.")`
      },
      {
        label: "Bold & Heading",
        slot: 8,
        code: `vstack((
    label("Dashboard Overview").font_size(22.0).bold(),
    label("Subheading in bold weight").font_size(15.0).bold(),
))
.spacing(8.0)`
      },
      {
        label: "Monospace",
        slot: 9,
        code: `label("let count = signal(42);").monospace()`
      },
      {
        label: "Muted",
        slot: 10,
        code: `label("Secondary helper text rendered with theme.colors.muted.").muted()`
      }
    ]
  },
  {
    id: "textbox",
    name: "TextBox",
    category: "Text & Inputs",
    description: "Single-line text input with caret navigation, selection, Undo/Redo (Ctrl+Z/Y), clipboard, and right-click Cut/Copy/Paste menu.",
    variants: [
      {
        label: "Default",
        slot: 11,
        code: `let name = signal("Hello sagui!".to_owned());

text_input(name)
    .placeholder("Type something...")
    .width(300.0)`
      }
    ]
  },
  {
    id: "password-box",
    name: "PasswordBox",
    category: "Text & Inputs",
    description: "Masked single-line password input with built-in Show/Hide toggle and UIA PasswordInput role.",
    variants: [
      {
        label: "Default (•)",
        slot: 12,
        code: `let secret = signal("s3cr3t-pass".to_owned());

password_input(secret)
    .placeholder("Enter password")
    .width(280.0)`
      },
      {
        label: "Custom Mask (*)",
        slot: 13,
        code: `let pin = signal("custom-mask".to_owned());

password_input(pin)
    .placeholder("Enter PIN")
    .mask_char('*')
    .width(280.0)`
      }
    ]
  },
  {
    id: "multiline-textbox",
    name: "MultiLineTextBox",
    category: "Text & Inputs",
    description: "Multi-line text editor with Enter newlines, Up/Down/Home/End navigation, horizontal + vertical scrolling, word wrap, Undo/Redo, context menu, optional syntax highlighting (Rust/JSON/C#/XML + {{placeholders}}), and a read-only mode.",
    variants: [
      {
        label: "Default",
        slot: 14,
        code: `let notes = signal("Line 1\nLine 2".to_owned());

multi_line_text_box(notes)
    .placeholder("Write notes...")
    .size(460.0, 140.0)`
      },
      {
        label: "XML editor",
        slot: 58,
        code: `let xml = signal(r#"<Request id="{{requestId}}">...</Request>"#.to_owned());

code_box(xml)
    .language(syntax::XML)
    .highlight_placeholders(true)
    .size(460.0, 160.0)`
      },
      {
        label: "Read-only",
        slot: 59,
        code: `let response = signal(soap_response);

code_box(response)
    .language(syntax::XML)
    .line_numbers(false)
    .read_only(true)
    .word_wrap(true)
    .size(460.0, 120.0)`
      }
    ]
  },
  {
    id: "numeric-up-down",
    name: "NumericUpDown",
    category: "Text & Inputs",
    description: "Clamped numeric stepper with +/- buttons, Up/Down arrow keys, and mouse-wheel adjustment.",
    variants: [
      {
        label: "Integer",
        slot: 15,
        code: `let qty = signal(42.0);

number_input(qty)
    .range(0.0, 100.0)
    .step(1.0)
    .width(140.0)`
      },
      {
        label: "Decimal",
        slot: 16,
        code: `let scale = signal(1.5);

number_input(scale)
    .range(0.0, 10.0)
    .step(0.25)
    .decimals(2)
    .width(140.0)`
      }
    ]
  },

  // ---- Selection & Pickers ----
  {
    id: "checkbox",
    name: "CheckBox",
    category: "Selection & Pickers",
    description: "Boolean checkbox control with keyboard Space toggle and reactive RwSignal<bool> binding.",
    variants: [
      {
        label: "Default",
        slot: 17,
        code: `let accel = signal(true);
let tray = signal(false);

vstack((
    checkbox("Enable hardware acceleration", accel),
    checkbox("Start minimized to tray", tray),
))
.spacing(10.0)`
      }
    ]
  },
  {
    id: "radio-button",
    name: "RadioButton",
    category: "Selection & Pickers",
    description: "Mutually exclusive option group sharing any PartialEq + Clone signal value.",
    variants: [
      {
        label: "Default",
        slot: 18,
        code: `let backend = signal("GDI+".to_owned());

vstack((
    radio_button("Software (tiny-skia)", "Software".into(), backend),
    radio_button("Win32 GDI+ (tiny-gdi)", "GDI+".into(), backend),
    radio_button("Direct2D (sagui-d2d)", "Direct2D".into(), backend),
))
.spacing(8.0)`
      }
    ]
  },
  {
    id: "toggle-switch",
    name: "ToggleSwitch",
    category: "Selection & Pickers",
    description: "Modern pill switch with smooth clock-driven knob animation.",
    variants: [
      {
        label: "Default",
        slot: 19,
        code: `let auto_save = signal(true);

toggle_switch("Auto-save documents", auto_save)`
      }
    ]
  },
  {
    id: "segmented-control",
    name: "Segmented",
    category: "Selection & Pickers",
    description: "A strip of segments for one typed value, with Left/Right keyboard navigation.",
    variants: [
      {
        label: "Default",
        slot: 20,
        code: `let range = signal("Week");

segmented(["Day", "Week", "Month", "Year"], range).label(|p| p)`
      }
    ]
  },
  {
    id: "slider",
    name: "Slider",
    category: "Selection & Pickers",
    description: "Draggable horizontal range slider with configurable min, max, and step snapping.",
    variants: [
      {
        label: "Continuous (step 1)",
        slot: 21,
        code: `let volume = signal(62.0);

slider(volume, 0.0, 100.0).width(320.0)`
      },
      {
        label: "Stepped (step 10)",
        slot: 22,
        code: `let quality = signal(40.0);

slider(quality, 0.0, 100.0)
    .step(10.0)
    .width(320.0)`
      }
    ]
  },
  {
    id: "select",
    name: "Select",
    category: "Selection & Pickers",
    description: "Keyed dropdown that opens a floating list, with optional search, several choices and remote items.",
    variants: [
      {
        label: "Default",
        slot: 23,
        code: `let selected = signal(Some("Rust 2024".to_owned()));

select_of(signal(vec![
    "Rust 2024".to_owned(),
    "WebAssembly".to_owned(),
    "Win32 GDI+".to_owned(),
]))
.selected(selected)
.width(240.0)`
      }
    ]
  },
  {
    id: "date-picker",
    name: "DatePicker",
    category: "Selection & Pickers",
    description: "Zero-dependency calendar popup date picker backed by SimpleDate.",
    variants: [
      {
        label: "Default",
        slot: 24,
        code: `let date = signal(SimpleDate::new(2026, 12, 1));

date_picker(date).width(180.0)`
      }
    ]
  },
  {
    id: "color-picker",
    name: "ColorPicker",
    category: "Selection & Pickers",
    description: "Color swatch button opening an HSV saturation/value box, hue slider, preset swatches, and hex readout.",
    variants: [
      {
        label: "Default",
        slot: 25,
        code: `let color = signal(Color::rgb(37, 99, 235));

color_picker(color)`
      }
    ]
  },

  // ---- Display & Feedback ----
  {
    id: "progress-bar",
    name: "ProgressBar",
    category: "Display & Feedback",
    description: "Reactive progress indicator supporting both determinate values and an animated indeterminate marquee sweep.",
    variants: [
      {
        label: "Determinate",
        slot: 26,
        code: `let progress = signal(68.0);

progress_bar(progress).width(340.0)`
      },
      {
        label: "Indeterminate",
        slot: 55,
        code: `let value = signal(0.0);
let loading = signal(true);

progress_bar(value)
    .width(340.0)
    .indeterminate_signal(loading)`
      }
    ]
  },
  {
    id: "animations",
    name: "Animations",
    category: "Display & Feedback",
    description: "Clock-driven animations via AnimatedValue, Easing (Linear, EaseOutCubic, EaseInOutCubic), and Widget::tick — deterministically testable with VirtualClock.",
    variants: [
      {
        label: "Easing Curves",
        slot: 56,
        code: `use sagui_core::animation::{AnimatedValue, Easing};
use std::time::Duration;

let mut anim = AnimatedValue::new(0.0, Duration::from_millis(700), Easing::EaseOutCubic);
anim.animate_to(1.0);

// Inside Widget::tick(&mut self, now: Duration) -> (bool, bool):
let changed = anim.tick(now);
(changed, anim.is_active())`
      }
    ]
  },
  {
    id: "progress-ring",
    name: "ProgressRing",
    category: "Display & Feedback",
    description: "Indeterminate clock-animated circular loading spinner.",
    variants: [
      {
        label: "Sizes",
        slot: 27,
        code: `hstack((
    progress_ring().size(24.0),
    progress_ring().size(36.0),
    progress_ring().size(48.0),
))
.spacing(20.0)`
      },
      {
        label: "Reactive Active",
        slot: 28,
        code: `let loading = signal(true);

hstack((
    progress_ring().size(36.0).active(loading),
    toggle_switch("Loading", loading),
))
.spacing(16.0)`
      }
    ]
  },
  {
    id: "image",
    name: "Image",
    category: "Display & Feedback",
    description: "Raster RGBA image display widget supporting Contain, Cover, and Fill scaling modes across all backends.",
    variants: [
      {
        label: "Contain",
        slot: 29,
        code: `let img = ImageData::from_rgba(32, 32, rgba_bytes);

image_view(img)
    .size(180.0, 100.0)
    .fit(ImageFit::Contain)
    .bordered()`
      },
      {
        label: "Cover",
        slot: 30,
        code: `image_view(img)
    .size(180.0, 100.0)
    .fit(ImageFit::Cover)
    .bordered()`
      },
      {
        label: "Fill",
        slot: 31,
        code: `image_view(img)
    .size(180.0, 100.0)
    .fit(ImageFit::Fill)
    .bordered()`
      }
    ]
  },
  {
    id: "canvas",
    name: "Canvas",
    category: "Display & Feedback",
    description: "Custom 2D drawing surface exposing PaintCx directly (lines, filled/stroked circles, rounded rects, images, text).",
    variants: [
      {
        label: "Default",
        slot: 32,
        code: `canvas(420.0, 140.0, |cx, bounds| {
    let accent = cx.theme().colors.accent;
    cx.draw_line(
        Point::new(bounds.x0 + 20.0, bounds.y1 - 24.0),
        Point::new(bounds.x1 - 20.0, bounds.y0 + 24.0),
        accent,
        3.0,
    );
    cx.fill_circle(Point::new(bounds.x0 + 90.0, bounds.y0 + 70.0), 32.0, accent);
    cx.stroke_circle(Point::new(bounds.x0 + 210.0, bounds.y0 + 70.0), 36.0, accent, 3.0);
})`
      }
    ]
  },
  {
    id: "separator",
    name: "Separator",
    category: "Display & Feedback",
    description: "Thin themed divider line for separating groups horizontally or vertically.",
    variants: [
      {
        label: "Horizontal",
        slot: 33,
        code: `vstack((
    label("Section Above"),
    hseparator(),
    label("Section Below"),
))
.spacing(8.0)`
      },
      {
        label: "Vertical",
        slot: 34,
        code: `hstack((
    label("Left"),
    vseparator(),
    label("Center"),
    vseparator(),
    label("Right"),
))
.spacing(12.0)`
      }
    ]
  },
  {
    id: "toast-host",
    name: "ToastHost",
    category: "Display & Feedback",
    description: "Wraps a root view and shows queued notifications in its corner, with levels, actions and timeouts.",
    variants: [
      {
        label: "Default",
        slot: 35,
        code: `let messages = toasts();
messages.success("File saved successfully!").persistent();

toast_host(
    messages,
    hstack((
        button("Show Toast").on_click(move || {
            messages.show("New notification from sagui!");
        }),
        button("With undo").on_click(move || {
            messages.show("Deleted").action("Undo", || {});
        }),
    )),
)`
      }
    ]
  },
  {
    id: "tooltip",
    name: "ToolTip",
    category: "Display & Feedback",
    description: "Hover overlay wrapper displaying contextual hint text over any child widget.",
    variants: [
      {
        label: "Default",
        slot: 36,
        code: `tooltip(button("Hover me"), "Saves the active project (Ctrl+S)")`
      }
    ]
  },

  // ---- Data & Navigation ----
  {
    id: "list",
    name: "List",
    category: "Data & Navigation",
    description: "O(visible) virtualized list supporting tens of thousands of rows, keyboard navigation, and a draggable scrollbar.",
    variants: [
      {
        label: "10,000 Rows",
        slot: 37,
        code: `let selected = signal(Some("Row #2".to_owned()));
let items = signal((0..10_000).map(|i| format!("Row #{i}")).collect::<Vec<_>>());

list(items, String::clone)
    .label(|row| row)
    .selected(selected)
    .size(340.0, 170.0)`
      }
    ]
  },
  {
    id: "tree",
    name: "Checkable tree",
    category: "Data & Navigation",
    description: "Select rows or check entire groups. Space toggles checks, Enter selects, and arrows navigate.",
    variants: [
      {
        label: "Default",
        slot: 38,
        code: `struct Package {
    name: &'static str,
    children: Vec<Package>,
}

let selected = signal(Some("sagui-core".to_owned()));
let roots = signal(vec![Package {
    name: "crates",
    children: vec![
        Package { name: "sagui-core", children: vec![] },
        Package { name: "sagui-widgets", children: vec![] },
    ],
}]);

tree(roots, |node: &Package| node.name.to_owned())
    .children(|node| &node.children)
    .label(|node| node.name)
    .expanded(signal(std::collections::HashSet::from(["crates".to_owned()])))
    .selected(selected)
    .checkboxes()
    .size(320, 170)`
      }
    ]
  },
  {
    id: "table",
    name: "Table",
    category: "Data & Navigation",
    description: "Virtualized multi-column data table with clickable column sorting and draggable header column dividers.",
    variants: [
      {
        label: "Default",
        slot: 39,
        code: `let selected = signal(Some("sagui (GDI)".to_owned()));
let rows: Signal<Vec<Vec<String>>> = signal(vec![
    vec!["sagui (GDI)".into(), "1.16 MB".into(), "8.8 MB".into()],
    vec!["MewUI (GDI)".into(), "6.25 MB".into(), "17.1 MB".into()],
]);

table(rows, |row| row[0].clone())
    .columns([
        Column::text("Framework", |row: &Vec<String>| &row[0]).width(160),
        Column::text("Binary", |row: &Vec<String>| &row[1]).width(110),
        Column::text("RAM", |row: &Vec<String>| &row[2]).width(110),
    ])
    .selected(selected)
    .size(420.0, 175.0)`
      }
    ]
  },
  {
    id: "tab-control",
    name: "TabControl",
    category: "Data & Navigation",
    description: "Tabbed page container that only lays out and paints the currently selected tab. Closable tabs close with their cross, Delete or a middle click.",
    variants: [
      {
        label: "Default",
        slot: 40,
        code: `let active_tab = signal(0usize);

tabs(
    active_tab,
    vec![
        tab("Overview", label("Overview tab content")),
        tab("Settings", label("Settings tab content")),
        tab("About", label("sagui — tiny Rust GUI")),
    ],
)`
      }
    ]
  },
  {
    id: "navigation-view",
    name: "NavigationView",
    category: "Data & Navigation",
    description: "WinUI-style collapsible left navigation sidebar with hamburger toggle and active content pane.",
    variants: [
      {
        label: "Expanded",
        slot: 41,
        code: `let page = signal(0usize);

navigation_view(
    page,
    vec![
        nav_item("Home", label("Home Page").bold()).icon("H"),
        nav_item("Analytics", label("Analytics").bold()).icon("A"),
        nav_item("Settings", label("Settings").bold()).icon("S"),
    ],
)
.pane_width(150.0)`
      },
      {
        label: "Collapsed",
        slot: 42,
        code: `navigation_view(page, items)
    .pane_width(150.0)
    .collapsed(true)`
      }
    ]
  },
  {
    id: "menus",
    name: "MenuBar & ContextMenu",
    category: "Data & Navigation",
    description: "Top-level dropdown MenuBar and right-click ContextMenu with nested submenu safe-triangle tracking.",
    variants: [
      {
        label: "Default",
        slot: 43,
        code: `menu_bar(vec![
    ("File", vec![
        MenuItem::action("New", |_| {}),
        MenuItem::separator(),
        MenuItem::action("Exit", |cx| cx.close_window()),
    ]),
]);

context_menu(
    card(label("Right-click me!")),
    vec![MenuItem::action("Copy", |_| {})],
)`
      }
    ]
  },
  {
    id: "expander",
    name: "Expander",
    category: "Data & Navigation",
    description: "Collapsible accordion section bound to an RwSignal<bool>.",
    variants: [
      {
        label: "Default",
        slot: 44,
        code: `let open = signal(true);

expander(
    "Advanced Options",
    open,
    label("Hidden details live inside this container."),
)`
      }
    ]
  },

  // ---- Layouts ----
  {
    id: "stack-panel",
    name: "StackPanel",
    category: "Layouts",
    description: "Linear vertical (vstack) and horizontal (hstack) containers with spacing, padding, and cross-axis alignment.",
    variants: [
      {
        label: "Vertical (vstack)",
        slot: 45,
        code: `vstack((
    card(label("Row 1")),
    card(label("Row 2")),
    card(label("Row 3")),
))
.spacing(8.0)`
      },
      {
        label: "Horizontal (hstack)",
        slot: 46,
        code: `hstack((
    card(label("Col 1")),
    card(label("Col 2")),
    card(label("Col 3")),
))
.spacing(10.0)`
      }
    ]
  },
  {
    id: "grid",
    name: "Grid",
    category: "Layouts",
    description: "2D CSS-like grid supporting Px, Auto, and proportional Star tracks plus row_span and col_span.",
    variants: [
      {
        label: "Default",
        slot: 47,
        code: `grid((
    card(label("Px(100)")).grid_cell(0, 0),
    card(label("Star(1)")).grid_cell(0, 1),
    card(label("Star(2)")).grid_cell(0, 2),
    card(label("Full-width")).grid_cell(1, 0).col_span(3),
))
.rows([GridLength::Px(42.0), GridLength::Px(42.0)])
.columns([GridLength::Px(100.0), GridLength::Star(1.0), GridLength::Star(2.0)])
.spacing(8.0)`
      }
    ]
  },
  {
    id: "dock-panel",
    name: "DockPanel",
    category: "Layouts",
    description: "Edge-docking layout panel (dock_top, dock_bottom, dock_left, dock_right) with the last child filling remaining space.",
    variants: [
      {
        label: "Default",
        slot: 48,
        code: `dock_panel((
    card(label("Top Dock")).dock_top(),
    card(label("Left")).dock_left(),
    card(label("Bottom Status")).dock_bottom(),
    card(label("Fill Center Content")),
))`
      }
    ]
  },
  {
    id: "wrap-panel",
    name: "WrapPanel",
    category: "Layouts",
    description: "Flow layout that automatically wraps children onto subsequent rows when exceeding available width.",
    variants: [
      {
        label: "Default",
        slot: 49,
        code: `wrap_panel((
    button("Alpha"),
    button("Beta"),
    button("Gamma"),
    button("Delta"),
    button("Epsilon"),
))
.spacing(8.0)`
      }
    ]
  },
  {
    id: "splitter",
    name: "Splitter",
    category: "Layouts",
    description: "Draggable two-pane split container in horizontal (hsplitter) or vertical (vsplitter) orientation.",
    variants: [
      {
        label: "Horizontal",
        slot: 50,
        code: `let ratio = signal(0.45);

hsplitter(
    ratio,
    card(label("Left Pane")),
    card(label("Right Pane")),
)`
      },
      {
        label: "Vertical",
        slot: 51,
        code: `let ratio = signal(0.48);

vsplitter(
    ratio,
    card(label("Top Pane")),
    card(label("Bottom Pane")),
)`
      }
    ]
  },
  {
    id: "border-groupbox",
    name: "Border & GroupBox",
    category: "Layouts",
    description: "Themed surface containers: card(), custom border(), and titled group_box().",
    variants: [
      {
        label: "Border & Card",
        slot: 52,
        code: `hstack((
    card(label("Default themed card()")).padding(Insets::uniform(16.0)),
    border(label("Custom accent border"))
        .border_color(Color::rgb(37, 99, 235))
        .border_width(2.0)
        .corner_radius(10.0)
        .padding(Insets::uniform(16.0)),
))
.spacing(16.0)`
      },
      {
        label: "GroupBox",
        slot: 53,
        code: `group_box(
    "Connection Settings",
    vstack((
        label("Host: localhost:5432"),
        label("TLS: Enabled").muted(),
    ))
    .spacing(6.0),
)`
      }
    ]
  },
  {
    id: "scroll-viewer",
    name: "ScrollViewer",
    category: "Layouts",
    description: "Scrollable clipped viewport with mouse-wheel scrolling and a draggable scrollbar thumb.",
    variants: [
      {
        label: "Default",
        slot: 54,
        code: `scroll_viewer(
    vstack((
        label("Scrollable item 1"),
        label("Scrollable item 2"),
        label("Scrollable item 3"),
        label("Scrollable item 4"),
        // ...
    ))
    .spacing(12.0)
    .padding(Insets::uniform(12.0)),
)
.size(420.0, 175.0)`
      }
    ]
  }
];
