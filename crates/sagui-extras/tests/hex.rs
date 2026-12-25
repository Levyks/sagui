use sagui::core::accesskit::Role;
use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui_extras::{HexHighlight, HexSelection, hex_view};

fn view(len: usize, selection: RwSignal<Option<HexSelection>>) -> TestApp {
    let bytes: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
    let mut ui = TestApp::new(
        hex_view(bytes)
            .selection(selection)
            .highlights(vec![
                HexHighlight::new(0..4, BadgeTone::Accent).label("magic"),
            ])
            .accessible_label("Payload")
            .height(200),
    )
    .with_size(700., 200.);
    ui.pump_frame();
    ui
}

fn ctrl_c(ui: &mut TestApp) -> String {
    ui.press_key(Key::Char('c'), Modifiers::CTRL);
    ui.clipboard_text().unwrap_or_default()
}

#[test]
fn only_the_rows_in_sight_are_built_and_named() {
    let mut ui = view(1_000_000, signal(None));
    let drawn = ui.drawn_texts().len();
    assert!(drawn < 80, "{drawn}");
    ui.expect_text("00000000");
    let row = ui
        .by_role(Role::ListBoxOption)
        .name("00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F, ................, magic")
        .resolve();
    assert_eq!(row.node.position_in_set(), Some(1));
    ui.by_role(Role::ListBox).name("Payload").resolve();
    ui.expect_no_overflow();
    ui.assert_accessible();
}

#[test]
fn keys_select_across_rows_and_copy_both_ways() {
    let selection = signal(None);
    let mut ui = view(100, selection);
    let bounds = ui.by_role(Role::ListBox).bounds();
    ui.click_at(Point::new(bounds.x0 + 100., bounds.y0 + 5.));
    let start = selection.get().unwrap().caret;
    ui.press_key(Key::Home, Modifiers::empty());
    ui.press_key(Key::Down, Modifiers::SHIFT);
    assert_eq!(
        selection.get(),
        Some(HexSelection::new(0, 16)),
        "from {start}"
    );
    assert!(ctrl_c(&mut ui).starts_with("00 01 02"));
    ui.press_key(Key::Char('c'), Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(ui.clipboard_text().unwrap(), ".................");
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    assert_eq!(selection.get().unwrap().range(), 0..100);
    ui.press_key(Key::Escape, Modifiers::empty());
    assert_eq!(selection.get(), None);
    // The last row is short: Down ends on the last byte.
    selection.set(Some(HexSelection::new(94, 94)));
    ui.pump_frame();
    ui.press_key(Key::Down, Modifiers::empty());
    assert_eq!(selection.get().unwrap().caret, 99);
}

#[test]
fn the_caret_scrolls_into_view_and_a_set_selection_too() {
    let selection = signal(None);
    let mut ui = view(10_000, selection);
    selection.set(Some(HexSelection::new(5000, 5000)));
    ui.pump_frame();
    ui.pump_frame();
    ui.expect_text("00001380");
    let bounds = ui.by_role(Role::ListBox).bounds();
    assert!(bounds.height() > 0.);
    let at = ui.by_role(Role::ListBoxOption).name_contains_row(0x1380);
    ui.click_at(at);
    ui.press_key(Key::End, Modifiers::CTRL);
    ui.pump_frame();
    ui.expect_text("00002700");
    assert_eq!(selection.get().unwrap().caret, 9999);
}

trait RowLocator {
    fn name_contains_row(self, offset: usize) -> Point;
}

impl RowLocator for sagui::headless::Locator<'_> {
    fn name_contains_row(self, offset: usize) -> Point {
        let bytes: Vec<u8> = (offset..offset + 16).map(|i| (i % 251) as u8).collect();
        let name = format!(
            "{offset:08X}: {}, {}",
            sagui_extras::format_hex(&bytes),
            sagui_extras::format_text(&bytes)
        );
        self.name(&name).center()
    }
}

#[test]
fn a_drag_selects_and_keeps_scrolling_outside() {
    let selection = signal(None);
    let mut ui = view(10_000, selection);
    let bounds = ui.by_role(Role::ListBox).bounds();
    let from = Point::new(bounds.x0 + 100., bounds.y0 + 5.);
    ui.press_at(from);
    let anchor = selection.get().unwrap().caret;
    ui.move_to(Point::new(from.x, from.y + 45.));
    let two = selection.get().unwrap();
    assert_eq!(two.anchor, anchor);
    assert!(two.caret >= anchor + 32);
    ui.move_to(Point::new(from.x, 260.));
    for _ in 0..20 {
        ui.advance_time(std::time::Duration::from_millis(50));
        ui.pump_frame();
    }
    let far = selection.get().unwrap().caret;
    assert!(far > 400, "{far}");
    ui.release_at(Point::new(from.x, 260.));
    for _ in 0..5 {
        ui.advance_time(std::time::Duration::from_millis(50));
        ui.pump_frame();
    }
    assert_eq!(selection.get().unwrap().caret, far);
}

// Tab reveals the focused widget, which for one taller than its scroll view
// means scrolling to its top. `reveal_offset` in sagui should leave a target
// that already covers the viewport where it is.
#[test]
#[ignore = "needs a fix in sagui's focus reveal"]
fn tab_keeps_the_scroll_position() {
    let selection = signal(None);
    let mut ui = view(10_000, selection);
    let bounds = ui.by_role(Role::ListBox).bounds();
    ui.wheel_at(Point::new(bounds.x0 + 100., 100.), 0., -10.);
    ui.pump_frame();
    assert!(!ui.drawn_texts().contains(&"00000000"));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.pump_frame();
    ui.pump_frame();
    assert!(!ui.drawn_texts().contains(&"00000000"));
}

#[test]
fn nothing_repaints_at_rest_and_empty_data_says_so() {
    let bytes = signal(Vec::<u8>::new());
    let mut ui = TestApp::new(hex_view(bytes).height(100));
    ui.pump_frame();
    ui.expect_text("No data");
    let frames = ui.frames_rendered();
    ui.pump_frame();
    assert_eq!(ui.frames_rendered(), frames);
    bytes.set(b"abc".to_vec());
    ui.pump_frame();
    ui.expect_text("61 62 63");
}
