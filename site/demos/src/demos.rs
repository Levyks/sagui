//! One file per demo. The macro lists them once.
use crate::Demo;
use sagui::prelude::*;

macro_rules! demos {
    ($($name:ident)*) => {
        $(pub mod $name;)*
        pub const DEMOS: &[Demo] = &[$((stringify!($name), || $name::view().boxed())),*];
    };
}

demos! {
    counter
    split_bill
    field_notes
    equalizer
    workspace
    button
    menu_buttons
    toggle_buttons
    toolbar
    menus
    palette
    text_input
    password
    multiline
    number
    select_box
    choices
    segments
    sliders
    dates
    calendars
    colors
    forms
    lists
    tables
    trees
    virtual_items
    badges
    toast
    tooltips
    progress
    loading
    empty
    dialogs
    popups
    tabs
    navigation
    crumbs
    expanders
    stacks
    grids
    splitters
    wrapping
    adaptive
    drawing
    icon_set
    code
    board
    look
    phone_shopping
    phone_pages
    phone_sheet
    phone_swipe
    phone_refresh
    phone_zoom
    phone_bar
    tabs_linked
    rich_text
    custom_look
    tokens
    aligned
}
