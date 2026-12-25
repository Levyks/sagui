//! The types that may grow are `#[non_exhaustive]`, and an application can still
//! make every one of them: from a constructor, or by changing a clone.
#![cfg(feature = "headless")]

use sagui::core::channel::SendError;
use sagui::core::localization::{DateOrder, LocaleFormats, Weekday};
use sagui::core::platform::{TrayMenuMode, WindowStartupLocation};
use sagui::core::style::{Colors, Metrics, Theme, Typography};
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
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
    let mut typography: Typography = theme.typography.clone();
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
