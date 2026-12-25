//! The types that may grow are `#[non_exhaustive]`, and an application can still
//! make every one of them: from a constructor, or by changing a clone.
#![cfg(feature = "headless")]

use sagui::core::channel::SendError;
use sagui::core::command::InputMapMatch;
use sagui::core::localization::{DateOrder, LocaleFormats, Weekday};
use sagui::core::platform::{TrayMenuMode, WindowStartupLocation};
use sagui::core::render::{PathOp, RenderPrimitiveStats};
use sagui::core::style::{Colors, Metrics, Theme, Typography};
use sagui::headless::{Role, TestApp};
use sagui::prelude::syntax::{CLike, Quote, Token};
use sagui::prelude::*;
use sagui::widgets::IntoTextSource;
use sagui::widgets::syntax::TokenKind;
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn theme_parts_are_changed_on_a_clone() {
    let theme = Theme::sagui();
    let mut colors: Colors = theme.colors;
    colors.accent = Color::rgb(1, 2, 3);
    let mut metrics: Metrics = theme.metrics;
    metrics.icon_size += 1.0;
    let mut typography: Typography = theme.typography;
    typography.body.size += 1.0;
    assert_ne!(colors, theme.colors);
    assert_ne!(metrics, theme.metrics);
    assert_ne!(typography, theme.typography);
}

#[test]
fn locale_formats_start_from_english() {
    let mut formats = LocaleFormats::default();
    assert_eq!(formats.first_weekday, Weekday::Sunday);
    formats.first_weekday = Weekday::Monday;
    formats.date_order = DateOrder::DayMonthYear;
    assert_eq!(formats.months[0], "January");
}

#[test]
fn menu_items_have_a_constructor_or_a_builder_for_each_field() {
    let grid = signal(true);
    let ran = Rc::new(Cell::new(false));
    let run = ran.clone();
    let items = vec![
        MenuItem::action("Save", move |_| run.set(true))
            .shortcut("Ctrl+S")
            .icon("S")
            .danger()
            .enabled(true)
            .checked(grid),
        MenuItem::checkable("Grid", grid),
        MenuItem::submenu("More", vec![MenuItem::disabled("Nothing")])
            .icon("M")
            .enabled(true),
        MenuItem::separator(),
    ];
    let mut ui = TestApp::builder().mount(move || menu_bar(vec![("File", items)]));
    ui.by_text("File").click();
    ui.by_role(Role::MenuItemCheckBox)
        .name("Save")
        .expect_checked();
    ui.by_role(Role::MenuItemCheckBox).name("Save").click();
    assert!(ran.get());
    assert!(grid.get_untracked(), "`checked` marks, the action decides");
}

#[test]
fn enum_values_are_written_as_before() {
    let _ = (
        BadgeTone::Danger,
        ButtonVariant::Primary,
        CalendarMode::Month,
        ContentTransitionKind::Fade,
        GlyphKind::Check,
        PromptIconKind::Warning,
        MessageButtonRole::Accept,
        PaneDisplayMode::Auto,
        TokenKind::Keyword,
        TabStyle::Underline,
        TabPlacement::Top,
        ToastPlacement::BottomRight,
        SendError::<()>::Closed,
        TrayMenuMode::Native,
        WindowStartupLocation::CenterScreen,
    );
}

#[test]
fn what_a_test_of_a_loader_or_a_row_view_needs_can_be_made() {
    let query = Query::default()
        .text("ada")
        .sort(Sort::new("total").descending())
        .offset(50)
        .limit(25)
        .cursor("next");
    assert_eq!((query.sort[0].column.as_str(), query.limit), ("total", 25));
    assert_eq!(Query::default().limit, 50);

    let mut row = TreeRow::new(7u32, "Seven");
    row.checked = Some(CheckState::Mixed);
    let mut moved = TabMove::new("a", 0usize, 1);
    moved.at = Some(("b", DropEdge::Before));
    assert_eq!(moved.to, 1);
    let reorder = Reorder::new(vec![1u32], 2, DropEdge::After);
    assert_eq!((row.depth, reorder.target), (0, 2));
    let mut stats = RenderPrimitiveStats::default();
    stats.texts = 3;
    let token = Token::new(0..2, TokenKind::Keyword);
    assert_eq!((stats.texts, token.end), (3, 2));
}

static RULES: CLike = CLike::EMPTY
    .keywords(&["let"])
    .types(&["u8"])
    .capitalized_types()
    .line_comment("#")
    .block_comment("{-", "-}")
    .quotes(&[Quote::new("'", "'").escape('^').multiline()]);

#[test]
fn a_language_is_described_by_methods() {
    assert_eq!(RULES.quotes[0].escape, Some('^'));
    assert_eq!(RULES.line_comment, Some("#"));
}

#[test]
fn the_other_enums_are_written_as_before() {
    let _ = (
        Density::Touch,
        ImageFit::Cover,
        TextTrimming::WordEllipsis,
        DispatcherPriority::High,
        TableSelection::<u32>::Keys(Default::default()),
        InputMapMatch::Pending,
        ReactiveInvalidation::PaintOnly,
        PathOp::Close,
        ItemIcon::Text("*".into_text_source()),
        ThemeSource::Fixed(Theme::sagui()),
    );
}
