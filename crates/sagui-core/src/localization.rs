//! Language packs and formatting for Sagui's built-in controls.

mod closest;

pub use closest::closest;
use std::sync::Arc;

/// Stable keys for strings owned by Sagui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Message {
    Cut,
    Copy,
    Paste,
    PasswordShow,
    PasswordHide,
    FileHome,
    FileDesktop,
    FileDocuments,
    FileDownloads,
    FilePath,
    FileCancel,
    FileOpen,
    Undo,
    Redo,
    Delete,
    SelectAll,
    /// Shown by a dropdown that has nothing to list.
    NoItems,
    /// Shown by an input's `required()` rule.
    Required,
    /// Shown while a data widget waits for items.
    Loading,
    /// Shown when loading items failed without a message.
    LoadFailed,
    /// The button that loads again.
    Retry,
    /// Shown when a remote search needs more text.
    TypeToSearch,
    /// The button that removes one chosen item; `{}` is its name.
    Remove,
    /// The row that makes a new item; `{}` is the typed text.
    Create,
    /// Names the button that closes a toast.
    Close,
    /// Names the button that lists the tabs or breadcrumbs that do not fit.
    MoreItems,
    /// Shown after the label of a required input.
    RequiredMarker,
    /// Shown while an asynchronous validator is running.
    Checking,
    /// Shown when an asynchronous validator gave no answer.
    CheckFailed,
    /// Number below the minimum; `{value}` is the minimum.
    NumberTooSmall,
    /// Number above the maximum; `{value}` is the maximum.
    NumberTooLarge,
    /// Accessible name of the clear button.
    ClearText,
    /// Names the button that opens the calendar of a date field.
    OpenCalendar,
    /// Names the calendar's button to the month before.
    PreviousMonth,
    /// Names the calendar's button to the month after.
    NextMonth,
    /// Names the calendar's button to earlier years.
    PreviousYear,
    /// Names the calendar's button to later years.
    NextYear,
    /// Typed text that is not a date.
    InvalidDate,
    /// Date before the minimum; `{value}` is the minimum.
    DateTooEarly,
    /// Date after the maximum; `{value}` is the maximum.
    DateTooLate,
    /// A date the application disabled.
    DateUnavailable,
    /// A time that is only partly filled.
    InvalidTime,
    /// Names the hour segment of a time field.
    Hour,
    /// Names the minute segment.
    Minute,
    /// Names the second segment.
    Second,
    /// Names the AM/PM segment.
    DayPeriod,
    /// Names the hue slider of the colour picker.
    Hue,
    /// Names the saturation of the colour area.
    Saturation,
    /// Names the brightness of the colour area.
    Brightness,
    /// Names the opacity slider.
    Opacity,
    /// Names the hexadecimal colour input.
    HexColor,
    /// Typed text that is not a hexadecimal colour.
    InvalidColor,
    /// Names the preset colours.
    ColorSwatches,
    /// Accessible name of the lower handle of a range slider.
    RangeMinimum,
    /// Accessible name of the upper handle of a range slider.
    RangeMaximum,
    /// The Control key as written in a shortcut.
    KeyCtrl,
    /// The Shift key as written in a shortcut.
    KeyShift,
    /// The Delete key as written in a shortcut.
    KeyDelete,
    /// The Insert key as written in a shortcut.
    KeyInsert,
    /// The Escape key as written in a shortcut.
    KeyEscape,
    /// The Page Up key as written in a shortcut.
    KeyPageUp,
    /// The Page Down key as written in a shortcut.
    KeyPageDown,
    /// Names the button that folds and unfolds a navigation pane.
    ToggleNavigation,
    /// Names the way back to the page before.
    Back,
    /// Names what loads the content again.
    Refresh,
    /// Names a view that can be enlarged.
    Zoom,
    /// Names the command palette for screen readers.
    CommandPalette,
    /// The hint in the search box of the command palette.
    SearchCommands,
    /// Shown by the command palette when nothing matches.
    NoCommands,
    /// Said after one item is moved; `{name}`, `{position}` and `{total}`.
    ReorderMoved,
    /// Said after several items are moved; `{count}`, `{position}` and `{total}`.
    ReorderMovedMany,
    /// Said after one item without a text is moved; `{position}` and `{total}`.
    ReorderMovedUnnamed,
    /// Said after one item is moved into another; `{name}` and `{target}`.
    ReorderMovedInto,
    /// Said after several are; `{count}` and `{target}`.
    ReorderMovedManyInto,
    /// What a screen reader calls the handle of a splitter which was given no name.
    SplitterName,
    /// Moves a row up one place; an action for screen readers.
    MoveUp,
    /// Moves a row down one place.
    MoveDown,
    /// Makes a tree node the last child of the node above it.
    MoveIntoAbove,
    /// Moves a tree node out of its parent, to just after it.
    MoveOut,
    /// Moves a tab or a column one place to the left.
    MoveLeft,
    /// Moves a tab or a column one place to the right.
    MoveRight,
    /// Moves a tab to the next connected strip of tabs.
    MoveToNextTabs,
    /// Moves a tab to the previous connected strip of tabs.
    MoveToPreviousTabs,
    /// Names the list of places, such as Home, in a file dialog.
    FilePlaces,
    /// Makes a table column wider; an action for screen readers.
    WidenColumn,
    /// Makes a table column narrower.
    NarrowColumn,
    /// Shown where an embedded page, or another system view, failed to load.
    PageFailed,
    /// The button that shows an embedded page in the system's browser instead.
    OpenInBrowser,
    /// Shown where an embedded page would be, on a system that cannot show one.
    PageUnsupported,
    /// How the keyboard leaves a code box, where Tab indents.
    CodeBoxLeave,
    /// The kind of a marked range of code, said by screen readers.
    MarkError,
    /// As [`MarkError`](Self::MarkError).
    MarkWarning,
    /// As [`MarkError`](Self::MarkError).
    MarkInformation,
    /// As [`MarkError`](Self::MarkError).
    MarkHighlight,
    /// How many entries the command palette lists; `{count}` is the number.
    PaletteResults,
    /// The command palette's entry that lists the rest of a group; `{}` is the
    /// group.
    PaletteShowMore,
    /// Said after a value is copied by its button.
    Copied,
    /// Shown by a button whose action broke without saying why.
    ActionFailed,
}

impl Message {
    /// Every message, for a locale pack or a test that has to cover them all.
    pub const ALL: [Self; 98] = [
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::PasswordShow,
        Self::PasswordHide,
        Self::FileHome,
        Self::FileDesktop,
        Self::FileDocuments,
        Self::FileDownloads,
        Self::FilePath,
        Self::FileCancel,
        Self::FileOpen,
        Self::Undo,
        Self::Redo,
        Self::Delete,
        Self::SelectAll,
        Self::NoItems,
        Self::Required,
        Self::Loading,
        Self::LoadFailed,
        Self::Retry,
        Self::TypeToSearch,
        Self::Remove,
        Self::Create,
        Self::Close,
        Self::MoreItems,
        Self::RequiredMarker,
        Self::Checking,
        Self::CheckFailed,
        Self::NumberTooSmall,
        Self::NumberTooLarge,
        Self::ClearText,
        Self::OpenCalendar,
        Self::PreviousMonth,
        Self::NextMonth,
        Self::PreviousYear,
        Self::NextYear,
        Self::InvalidDate,
        Self::DateTooEarly,
        Self::DateTooLate,
        Self::DateUnavailable,
        Self::InvalidTime,
        Self::Hour,
        Self::Minute,
        Self::Second,
        Self::DayPeriod,
        Self::Hue,
        Self::Saturation,
        Self::Brightness,
        Self::Opacity,
        Self::HexColor,
        Self::InvalidColor,
        Self::ColorSwatches,
        Self::RangeMinimum,
        Self::RangeMaximum,
        Self::KeyCtrl,
        Self::KeyShift,
        Self::KeyDelete,
        Self::KeyInsert,
        Self::KeyEscape,
        Self::KeyPageUp,
        Self::KeyPageDown,
        Self::ToggleNavigation,
        Self::Back,
        Self::Refresh,
        Self::Zoom,
        Self::CommandPalette,
        Self::SearchCommands,
        Self::NoCommands,
        Self::ReorderMoved,
        Self::ReorderMovedMany,
        Self::ReorderMovedUnnamed,
        Self::ReorderMovedInto,
        Self::ReorderMovedManyInto,
        Self::SplitterName,
        Self::MoveUp,
        Self::MoveDown,
        Self::MoveIntoAbove,
        Self::MoveOut,
        Self::MoveLeft,
        Self::MoveRight,
        Self::MoveToNextTabs,
        Self::MoveToPreviousTabs,
        Self::FilePlaces,
        Self::WidenColumn,
        Self::NarrowColumn,
        Self::PageFailed,
        Self::OpenInBrowser,
        Self::PageUnsupported,
        Self::CodeBoxLeave,
        Self::MarkError,
        Self::MarkWarning,
        Self::MarkInformation,
        Self::MarkHighlight,
        Self::PaletteResults,
        Self::PaletteShowMore,
        Self::Copied,
        Self::ActionFailed,
    ];

    /// English text of keys added after the first release, so that custom catalogs written
    /// before them stay complete.
    pub(crate) fn default_text(self) -> Option<&'static str> {
        match self {
            Self::Undo => Some("Undo"),
            Self::Redo => Some("Redo"),
            Self::PageFailed => Some("This page could not be shown"),
            Self::OpenInBrowser => Some("Open in browser"),
            Self::PageUnsupported => Some("Web pages cannot be shown here"),
            Self::CodeBoxLeave => Some("Press Escape, then Tab to leave"),
            Self::MarkError => Some("Error"),
            Self::MarkWarning => Some("Warning"),
            Self::MarkInformation => Some("Information"),
            Self::MarkHighlight => Some("Highlight"),
            Self::PaletteResults => Some("Results: {count}"),
            Self::PaletteShowMore => Some("Show more in {}"),
            Self::Copied => Some("Copied"),
            Self::ActionFailed => Some("That did not work"),
            Self::Delete => Some("Delete"),
            Self::SelectAll => Some("Select all"),
            Self::NoItems => Some("No items"),
            Self::Required => Some("This field is required"),
            Self::Loading => Some("Loading…"),
            Self::LoadFailed => Some("Could not load"),
            Self::Retry => Some("Retry"),
            Self::TypeToSearch => Some("Type to search"),
            Self::Remove => Some("Remove {}"),
            Self::Create => Some("Create “{}”"),
            Self::Close => Some("Close"),
            Self::MoreItems => Some("More"),
            Self::RequiredMarker => Some("(required)"),
            Self::Checking => Some("Checking…"),
            Self::CheckFailed => Some("Could not check this value"),
            Self::NumberTooSmall => Some("Must be at least {value}"),
            Self::NumberTooLarge => Some("Must be at most {value}"),
            Self::ClearText => Some("Clear"),
            Self::OpenCalendar => Some("Open calendar"),
            Self::PreviousMonth => Some("Previous month"),
            Self::NextMonth => Some("Next month"),
            Self::PreviousYear => Some("Previous years"),
            Self::NextYear => Some("Next years"),
            Self::InvalidDate => Some("Enter a valid date"),
            Self::DateTooEarly => Some("Choose a date on or after {value}"),
            Self::DateTooLate => Some("Choose a date on or before {value}"),
            Self::DateUnavailable => Some("This date is not available"),
            Self::InvalidTime => Some("Enter a complete time"),
            Self::Hour => Some("Hour"),
            Self::Minute => Some("Minute"),
            Self::Second => Some("Second"),
            Self::DayPeriod => Some("AM or PM"),
            Self::Hue => Some("Hue"),
            Self::Saturation => Some("Saturation"),
            Self::Brightness => Some("Brightness"),
            Self::Opacity => Some("Opacity"),
            Self::HexColor => Some("Hex color"),
            Self::InvalidColor => Some("Enter a color such as #2563EB"),
            Self::ColorSwatches => Some("Preset colors"),
            Self::RangeMinimum => Some("Minimum"),
            Self::RangeMaximum => Some("Maximum"),
            Self::KeyCtrl => Some("Ctrl"),
            Self::KeyShift => Some("Shift"),
            Self::KeyDelete => Some("Del"),
            Self::KeyInsert => Some("Ins"),
            Self::KeyEscape => Some("Esc"),
            Self::KeyPageUp => Some("PgUp"),
            Self::KeyPageDown => Some("PgDn"),
            Self::ToggleNavigation => Some("Toggle navigation"),
            Self::Back => Some("Back"),
            Self::Refresh => Some("Refresh"),
            Self::Zoom => Some("Zoom"),
            Self::CommandPalette => Some("Command palette"),
            Self::SearchCommands => Some("Search commands"),
            Self::NoCommands => Some("No matching commands"),
            Self::ReorderMoved => Some("Moved {name} to position {position} of {total}"),
            Self::ReorderMovedMany => Some("Moved {count} items to position {position} of {total}"),
            Self::ReorderMovedUnnamed => Some("Moved the item to position {position} of {total}"),
            Self::ReorderMovedInto => Some("Moved {name} into {target}"),
            Self::ReorderMovedManyInto => Some("Moved {count} items into {target}"),
            Self::SplitterName => Some("Resize"),
            Self::MoveUp => Some("Move up"),
            Self::MoveDown => Some("Move down"),
            Self::MoveIntoAbove => Some("Move into the item above"),
            Self::MoveOut => Some("Move out a level"),
            Self::MoveLeft => Some("Move left"),
            Self::MoveRight => Some("Move right"),
            Self::MoveToNextTabs => Some("Move to the next tab group"),
            Self::MoveToPreviousTabs => Some("Move to the previous tab group"),
            Self::FilePlaces => Some("Places"),
            Self::WidenColumn => Some("Wider"),
            Self::NarrowColumn => Some("Narrower"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateOrder {
    MonthDayYear,
    DayMonthYear,
    YearMonthDay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weekday {
    Sunday,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
}

/// Formatting rules and calendar names for a built-in or custom locale.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct LocaleFormats {
    /// BCP 47 language tag, also used by backends that accept a text locale.
    pub language_tag: String,
    pub months: [String; 12],
    pub abbreviated_months: [String; 12],
    /// Names in Sunday-first order, independent of `first_weekday`.
    pub weekdays: [String; 7],
    pub first_weekday: Weekday,
    pub date_order: DateOrder,
    pub date_separator: char,
    /// Header template with `{month}` and `{year}` placeholders.
    pub month_year: String,
    pub decimal_separator: char,
    /// Full day names in Sunday-first order, used to name calendar days.
    pub weekday_names: [String; 7],
    /// A day written out, with `{weekday}`, `{day}`, `{month}` and `{year}`
    /// placeholders.
    pub long_date: String,
    /// Whether times are written with a 12 hour clock.
    pub hour12: bool,
    /// What a 12 hour clock shows before and after noon.
    pub day_periods: [String; 2],
}

/// The formats of US English: the start of a locale of your own, to be changed
/// field by field. A built-in pack gives them too, as `packs::...().formats().clone()`.
impl Default for LocaleFormats {
    fn default() -> Self {
        Self {
            language_tag: "en-US".into(),
            months: [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ]
            .map(str::to_owned),
            abbreviated_months: [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ]
            .map(str::to_owned),
            weekdays: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].map(str::to_owned),
            first_weekday: Weekday::Sunday,
            date_order: DateOrder::MonthDayYear,
            date_separator: '/',
            month_year: "{month} {year}".into(),
            decimal_separator: '.',
            weekday_names: [
                "Sunday",
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
            ]
            .map(str::to_owned),
            long_date: "{weekday}, {day} {month} {year}".into(),
            hour12: true,
            day_periods: ["AM", "PM"].map(str::to_owned),
        }
    }
}

impl LocaleFormats {
    pub fn month_name(&self, month: u8, abbreviated: bool) -> &str {
        let names = if abbreviated {
            &self.abbreviated_months
        } else {
            &self.months
        };
        names
            .get(month.wrapping_sub(1) as usize)
            .map_or("", String::as_str)
    }

    /// Returns the label for a calendar grid column.
    pub fn weekday_label(&self, column: usize) -> &str {
        &self.weekdays[(column % 7 + self.first_weekday as usize) % 7]
    }

    /// Converts a Sunday-based weekday into its grid column.
    pub fn weekday_column(&self, sunday_based: usize) -> usize {
        (sunday_based % 7 + 7 - self.first_weekday as usize) % 7
    }

    pub fn format_month_year(&self, year: i32, month: u8, abbreviated: bool) -> String {
        self.month_year
            .replace("{year}", &year.to_string())
            .replace("{month}", self.month_name(month, abbreviated))
    }

    pub fn format_date(&self, year: i32, month: u8, day: u8) -> String {
        let sep = self.date_separator;
        match self.date_order {
            DateOrder::MonthDayYear => format!("{month:02}{sep}{day:02}{sep}{year:04}"),
            DateOrder::DayMonthYear => format!("{day:02}{sep}{month:02}{sep}{year:04}"),
            DateOrder::YearMonthDay => format!("{year:04}{sep}{month:02}{sep}{day:02}"),
        }
    }

    /// A day written out in full; `sunday_based` is its day of the week.
    pub fn format_long_date(&self, year: i32, month: u8, day: u8, sunday_based: usize) -> String {
        self.long_date
            .replace("{weekday}", &self.weekday_names[sunday_based % 7])
            .replace("{day}", &day.to_string())
            .replace("{month}", self.month_name(month, false))
            .replace("{year}", &year.to_string())
    }

    /// A time of day from a 24 hour `hour`, on the clock of the locale.
    pub fn format_time(&self, hour: u8, minute: u8, second: Option<u8>) -> String {
        let shown = if self.hour12 {
            (hour + 11) % 12 + 1
        } else {
            hour
        };
        let mut text = format!("{shown:02}:{minute:02}");
        if let Some(second) = second {
            text += &format!(":{second:02}");
        }
        if self.hour12 {
            text.push(' ');
            text += &self.day_periods[usize::from(hour >= 12)];
        }
        text
    }

    /// The thousands separator that goes with `decimal_separator`: a no-break space
    /// in French, else a dot for a decimal comma and a comma for a decimal point.
    pub fn group_separator(&self) -> char {
        if self.language_tag.starts_with("fr") {
            '\u{a0}'
        } else if self.decimal_separator == ',' {
            '.'
        } else {
            ','
        }
    }

    pub fn format_decimal(&self, value: f64, decimals: usize) -> String {
        let mut formatted = format!("{value:.decimals$}");
        if self.decimal_separator != '.'
            && let Some(point) = formatted.find('.')
        {
            formatted.replace_range(
                point..point + 1,
                self.decimal_separator.encode_utf8(&mut [0; 4]),
            );
        }
        formatted
    }

    /// A whole number for people, with its thousands apart as the language
    /// writes them. Every bundled language groups by three digits.
    ///
    /// ```
    /// use sagui_core::localization::LocaleFormats;
    ///
    /// assert_eq!(LocaleFormats::default().integer(-1234567), "-1,234,567");
    /// ```
    pub fn integer(&self, value: i64) -> String {
        self.group(&value.to_string())
    }

    /// A number for people: `decimals` digits after the separator of the
    /// language, and the thousands apart. A value that is not finite is written
    /// as Rust writes it.
    ///
    /// ```
    /// use sagui_core::localization::LocaleFormats;
    ///
    /// assert_eq!(LocaleFormats::default().number(12345.678, 2), "12,345.68");
    /// ```
    pub fn number(&self, value: f64, decimals: usize) -> String {
        let written = format!("{value:.decimals$}");
        if !value.is_finite() {
            return written;
        }
        self.group(&written)
    }

    /// `written` as Rust writes a number, with the marks of the language.
    fn group(&self, written: &str) -> String {
        // What rounds to nothing has no sign.
        let zero = written.bytes().all(|b| matches!(b, b'-' | b'0' | b'.'));
        let (sign, digits) = match written.strip_prefix('-') {
            Some(digits) => (if zero { "" } else { "-" }, digits),
            None => ("", written),
        };
        let (whole, part) = match digits.split_once('.') {
            Some((whole, part)) => (whole, Some(part)),
            None => (digits, None),
        };
        let mut out = String::from(sign);
        for (i, digit) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i).is_multiple_of(3) {
                out.push(self.group_separator());
            }
            out.push(digit);
        }
        if let Some(part) = part {
            out.push(self.decimal_separator);
            out.push_str(part);
        }
        out
    }
}

/// The first required key missing from a custom catalog and its optional fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissingMessage(pub Message);

impl std::fmt::Display for MissingMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "missing Sagui localization message: {:?}", self.0)
    }
}

impl std::error::Error for MissingMessage {}

#[derive(Clone, Debug)]
struct Catalog {
    formats: LocaleFormats,
    messages: [String; Message::ALL.len()],
}

/// A complete locale for Sagui controls. Clones share the catalog.
#[derive(Clone, Debug)]
pub struct Localization(Arc<Catalog>);

impl Localization {
    /// Builds a custom catalog. Later entries override earlier entries for the same key.
    /// Missing keys use the supplied fallback, if any. Formatting always comes from `formats`.
    pub fn new(
        formats: LocaleFormats,
        messages: impl IntoIterator<Item = (Message, impl Into<String>)>,
        fallback: Option<&Self>,
    ) -> Result<Self, MissingMessage> {
        let mut catalog = std::array::from_fn(|_| String::new());
        for (key, text) in messages {
            catalog[key as usize] = text.into();
        }
        for key in Message::ALL {
            let entry = &mut catalog[key as usize];
            if entry.is_empty() {
                *entry = fallback
                    .map(|f| f.message(key))
                    .or(key.default_text())
                    .ok_or(MissingMessage(key))?
                    .to_owned();
            }
        }
        Ok(Self(Arc::new(Catalog {
            formats,
            messages: catalog,
        })))
    }

    pub fn with_override(mut self, key: Message, text: impl Into<String>) -> Self {
        Arc::make_mut(&mut self.0).messages[key as usize] = text.into();
        self
    }

    /// Changes formatting rules while keeping the current message catalog.
    pub fn with_formats(mut self, formats: LocaleFormats) -> Self {
        Arc::make_mut(&mut self.0).formats = formats;
        self
    }

    pub fn message(&self, key: Message) -> &str {
        &self.0.messages[key as usize]
    }

    pub(crate) fn same_catalog(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn formats(&self) -> &LocaleFormats {
        &self.0.formats
    }

    /// The highest-priority bundled locale, preferring English when available.
    pub fn bundled() -> Option<Self> {
        let locale = None;
        #[cfg(feature = "locale-en")]
        let locale = locale.or_else(|| Some(packs::english()));
        #[cfg(feature = "locale-pt-br")]
        let locale = locale.or_else(|| Some(packs::brazilian_portuguese()));
        #[cfg(feature = "locale-es-es")]
        let locale = locale.or_else(|| Some(packs::spanish()));
        #[cfg(feature = "locale-zh-cn")]
        let locale = locale.or_else(|| Some(packs::simplified_chinese()));
        #[cfg(feature = "locale-de-de")]
        let locale = locale.or_else(|| Some(packs::german()));
        #[cfg(feature = "locale-fr-fr")]
        let locale = locale.or_else(|| Some(packs::french()));
        #[cfg(feature = "locale-ja-jp")]
        let locale = locale.or_else(|| Some(packs::japanese()));
        locale
    }
}

/// Locale packs available through the corresponding Cargo features.
pub mod packs {
    #[cfg(any(
        feature = "locale-pt-br",
        feature = "locale-de-de",
        feature = "locale-es-es",
        feature = "locale-fr-fr",
        feature = "locale-ja-jp",
        feature = "locale-zh-cn"
    ))]
    use super::{DateOrder, Weekday};
    #[cfg(any(
        feature = "locale-en",
        feature = "locale-pt-br",
        feature = "locale-de-de",
        feature = "locale-es-es",
        feature = "locale-fr-fr",
        feature = "locale-ja-jp",
        feature = "locale-zh-cn"
    ))]
    use super::{LocaleFormats, Localization, Message};

    #[cfg(feature = "locale-en")]
    #[doc(hidden)]
    pub const ENGLISH_MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];

    /// US English widget text, calendar names, and formatting.
    #[cfg(feature = "locale-en")]
    pub fn english() -> Localization {
        use Message::*;
        Localization::new(
            LocaleFormats::default(),
            [
                (Cut, "Cut"),
                (Copy, "Copy"),
                (Paste, "Paste"),
                (Undo, "Undo"),
                (Redo, "Redo"),
                (Delete, "Delete"),
                (SelectAll, "Select all"),
                (Required, "This field is required"),
                (Close, "Close"),
                (MoreItems, "More"),
                (RangeMinimum, "Minimum"),
                (RangeMaximum, "Maximum"),
                (ToggleNavigation, "Toggle navigation"),
                (Back, "Back"),
                (Refresh, "Refresh"),
                (Zoom, "Zoom"),
                (SplitterName, "Resize"),
                (MoveUp, "Move up"),
                (MoveDown, "Move down"),
                (MoveIntoAbove, "Move into the item above"),
                (MoveOut, "Move out a level"),
                (MoveLeft, "Move left"),
                (MoveRight, "Move right"),
                (MoveToNextTabs, "Move to the next tab group"),
                (MoveToPreviousTabs, "Move to the previous tab group"),
                (WidenColumn, "Wider"),
                (NarrowColumn, "Narrower"),
                (CommandPalette, "Command palette"),
                (SearchCommands, "Search commands"),
                (NoCommands, "No matching commands"),
                (
                    ReorderMoved,
                    "Moved {name} to position {position} of {total}",
                ),
                (
                    ReorderMovedMany,
                    "Moved {count} items to position {position} of {total}",
                ),
                (
                    ReorderMovedUnnamed,
                    "Moved the item to position {position} of {total}",
                ),
                (ReorderMovedInto, "Moved {name} into {target}"),
                (ReorderMovedManyInto, "Moved {count} items into {target}"),
                (PasswordShow, "Show"),
                (PasswordHide, "Hide"),
                (FileHome, "Home"),
                (FileDesktop, "Desktop"),
                (FileDocuments, "Documents"),
                (FileDownloads, "Downloads"),
                (FilePath, "Path..."),
                (FileCancel, "Cancel"),
                (FileOpen, "Open"),
                (FilePlaces, "Places"),
                (NoItems, "No items"),
                (Loading, "Loading…"),
                (LoadFailed, "Could not load"),
                (Retry, "Retry"),
                (PageFailed, "This page could not be shown"),
                (OpenInBrowser, "Open in browser"),
                (PageUnsupported, "Web pages cannot be shown here"),
                (CodeBoxLeave, "Press Escape, then Tab to leave"),
                (TypeToSearch, "Type to search"),
                (Remove, "Remove {}"),
                (Create, "Create “{}”"),
                (RequiredMarker, "(required)"),
                (Checking, "Checking…"),
                (CheckFailed, "Could not check this value"),
                (NumberTooSmall, "Must be at least {value}"),
                (NumberTooLarge, "Must be at most {value}"),
                (ClearText, "Clear"),
                (OpenCalendar, "Open calendar"),
                (PreviousMonth, "Previous month"),
                (NextMonth, "Next month"),
                (PreviousYear, "Previous years"),
                (NextYear, "Next years"),
                (InvalidDate, "Enter a valid date"),
                (DateTooEarly, "Choose a date on or after {value}"),
                (DateTooLate, "Choose a date on or before {value}"),
                (DateUnavailable, "This date is not available"),
                (InvalidTime, "Enter a complete time"),
                (Hour, "Hour"),
                (Minute, "Minute"),
                (Second, "Second"),
                (DayPeriod, "AM or PM"),
                (Hue, "Hue"),
                (Saturation, "Saturation"),
                (Brightness, "Brightness"),
                (Opacity, "Opacity"),
                (HexColor, "Hex color"),
                (InvalidColor, "Enter a color such as #2563EB"),
                (ColorSwatches, "Preset colors"),
                (MarkError, "Error"),
                (MarkWarning, "Warning"),
                (MarkInformation, "Information"),
                (MarkHighlight, "Highlight"),
                (PaletteResults, "Results: {count}"),
                (PaletteShowMore, "Show more in {}"),
                (Copied, "Copied"),
                (ActionFailed, "That did not work"),
            ],
            None,
        )
        .expect("complete English catalog")
    }

    /// Brazilian Portuguese widget text, calendar names, and formatting.
    #[cfg(feature = "locale-pt-br")]
    pub fn brazilian_portuguese() -> Localization {
        use Message::*;
        Localization::new(
            LocaleFormats {
                language_tag: "pt-BR".into(),
                months: [
                    "janeiro",
                    "fevereiro",
                    "março",
                    "abril",
                    "maio",
                    "junho",
                    "julho",
                    "agosto",
                    "setembro",
                    "outubro",
                    "novembro",
                    "dezembro",
                ]
                .map(str::to_owned),
                abbreviated_months: [
                    "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.",
                    "nov.", "dez.",
                ]
                .map(str::to_owned),
                weekdays: ["dom.", "seg.", "ter.", "qua.", "qui.", "sex.", "sáb."]
                    .map(str::to_owned),
                first_weekday: Weekday::Sunday,
                date_order: DateOrder::DayMonthYear,
                date_separator: '/',
                month_year: "{month} de {year}".into(),
                decimal_separator: ',',
                weekday_names: [
                    "domingo",
                    "segunda-feira",
                    "terça-feira",
                    "quarta-feira",
                    "quinta-feira",
                    "sexta-feira",
                    "sábado",
                ]
                .map(str::to_owned),
                long_date: "{weekday}, {day} de {month} de {year}".into(),
                hour12: false,
                day_periods: ["AM", "PM"].map(str::to_owned),
            },
            [
                (Cut, "Recortar"),
                (Copy, "Copiar"),
                (Paste, "Colar"),
                (Undo, "Desfazer"),
                (Redo, "Refazer"),
                (Delete, "Excluir"),
                (SelectAll, "Selecionar tudo"),
                (Required, "Este campo é obrigatório"),
                (Close, "Fechar"),
                (MoreItems, "Mais"),
                (RangeMinimum, "Mínimo"),
                (RangeMaximum, "Máximo"),
                (ToggleNavigation, "Alternar navegação"),
                (Back, "Voltar"),
                (Refresh, "Atualizar"),
                (Zoom, "Zoom"),
                (SplitterName, "Redimensionar"),
                (MoveUp, "Mover para cima"),
                (MoveDown, "Mover para baixo"),
                (MoveIntoAbove, "Mover para dentro do item acima"),
                (MoveOut, "Mover um nível para fora"),
                (MoveLeft, "Mover para a esquerda"),
                (MoveRight, "Mover para a direita"),
                (MoveToNextTabs, "Mover para o próximo grupo de guias"),
                (MoveToPreviousTabs, "Mover para o grupo de guias anterior"),
                (WidenColumn, "Alargar"),
                (NarrowColumn, "Estreitar"),
                (CommandPalette, "Paleta de comandos"),
                (SearchCommands, "Pesquisar comandos"),
                (NoCommands, "Nenhum comando encontrado"),
                (
                    ReorderMoved,
                    "{name} movido para a posição {position} de {total}",
                ),
                (
                    ReorderMovedMany,
                    "{count} itens movidos para a posição {position} de {total}",
                ),
                (
                    ReorderMovedUnnamed,
                    "Item movido para a posição {position} de {total}",
                ),
                (ReorderMovedInto, "{name} movido para dentro de {target}"),
                (
                    ReorderMovedManyInto,
                    "{count} itens movidos para dentro de {target}",
                ),
                (PasswordShow, "Mostrar"),
                (PasswordHide, "Ocultar"),
                (FileHome, "Início"),
                (FileDesktop, "Área de Trabalho"),
                (FileDocuments, "Documentos"),
                (FileDownloads, "Downloads"),
                (FilePath, "Caminho..."),
                (FileCancel, "Cancelar"),
                (FileOpen, "Abrir"),
                (FilePlaces, "Locais"),
                (NoItems, "Nenhum item"),
                (Loading, "Carregando…"),
                (LoadFailed, "Não foi possível carregar"),
                (Retry, "Tentar novamente"),
                (PageFailed, "Não foi possível mostrar esta página"),
                (OpenInBrowser, "Abrir no navegador"),
                (PageUnsupported, "Não é possível mostrar páginas web aqui"),
                (CodeBoxLeave, "Pressione Escape e depois Tab para sair"),
                (TypeToSearch, "Digite para pesquisar"),
                (Remove, "Remover {}"),
                (Create, "Criar “{}”"),
                (RequiredMarker, "(obrigatório)"),
                (Checking, "Verificando…"),
                (CheckFailed, "Não foi possível verificar este valor"),
                (NumberTooSmall, "Deve ser no mínimo {value}"),
                (NumberTooLarge, "Deve ser no máximo {value}"),
                (ClearText, "Limpar"),
                (OpenCalendar, "Abrir calendário"),
                (PreviousMonth, "Mês anterior"),
                (NextMonth, "Próximo mês"),
                (PreviousYear, "Anos anteriores"),
                (NextYear, "Próximos anos"),
                (InvalidDate, "Informe uma data válida"),
                (DateTooEarly, "Escolha uma data a partir de {value}"),
                (DateTooLate, "Escolha uma data até {value}"),
                (DateUnavailable, "Esta data não está disponível"),
                (InvalidTime, "Informe o horário completo"),
                (Hour, "Hora"),
                (Minute, "Minuto"),
                (Second, "Segundo"),
                (DayPeriod, "AM ou PM"),
                (Hue, "Matiz"),
                (Saturation, "Saturação"),
                (Brightness, "Brilho"),
                (Opacity, "Opacidade"),
                (HexColor, "Cor hexadecimal"),
                (InvalidColor, "Informe uma cor como #2563EB"),
                (ColorSwatches, "Cores predefinidas"),
                (MarkError, "Erro"),
                (MarkWarning, "Aviso"),
                (MarkInformation, "Informação"),
                (MarkHighlight, "Destaque"),
                (PaletteResults, "Resultados: {count}"),
                (PaletteShowMore, "Mostrar mais em {}"),
                (Copied, "Copiado"),
                (ActionFailed, "Não foi possível concluir"),
            ],
            None,
        )
        .expect("catálogo pt-BR completo")
    }

    /// Spanish (Spain) widget text, calendar names, and formatting.
    #[cfg(feature = "locale-es-es")]
    pub fn spanish() -> Localization {
        use Message::*;
        Localization::new(
            LocaleFormats {
                language_tag: "es-ES".into(),
                months: [
                    "enero",
                    "febrero",
                    "marzo",
                    "abril",
                    "mayo",
                    "junio",
                    "julio",
                    "agosto",
                    "septiembre",
                    "octubre",
                    "noviembre",
                    "diciembre",
                ]
                .map(str::to_owned),
                abbreviated_months: [
                    "ene.", "feb.", "mar.", "abr.", "may.", "jun.", "jul.", "ago.", "sept.",
                    "oct.", "nov.", "dic.",
                ]
                .map(str::to_owned),
                weekdays: ["dom.", "lun.", "mar.", "mié.", "jue.", "vie.", "sáb."]
                    .map(str::to_owned),
                first_weekday: Weekday::Monday,
                date_order: DateOrder::DayMonthYear,
                date_separator: '/',
                month_year: "{month} de {year}".into(),
                decimal_separator: ',',
                weekday_names: [
                    "domingo",
                    "lunes",
                    "martes",
                    "miércoles",
                    "jueves",
                    "viernes",
                    "sábado",
                ]
                .map(str::to_owned),
                long_date: "{weekday}, {day} de {month} de {year}".into(),
                hour12: false,
                day_periods: ["a. m.", "p. m."].map(str::to_owned),
            },
            [
                (Cut, "Cortar"),
                (Copy, "Copiar"),
                (Paste, "Pegar"),
                (Undo, "Deshacer"),
                (Redo, "Rehacer"),
                (Delete, "Eliminar"),
                (SelectAll, "Seleccionar todo"),
                (Required, "Este campo es obligatorio"),
                (Close, "Cerrar"),
                (KeyShift, "Mayús"),
                (KeyDelete, "Supr"),
                (KeyPageUp, "RePág"),
                (KeyPageDown, "AvPág"),
                (MoreItems, "Más"),
                (RangeMinimum, "Mínimo"),
                (RangeMaximum, "Máximo"),
                (ToggleNavigation, "Mostrar u ocultar navegación"),
                (Back, "Atrás"),
                (Refresh, "Actualizar"),
                (Zoom, "Zoom"),
                (SplitterName, "Cambiar tamaño"),
                (MoveUp, "Subir"),
                (MoveDown, "Bajar"),
                (MoveIntoAbove, "Mover dentro del elemento anterior"),
                (MoveOut, "Sacar un nivel"),
                (MoveLeft, "Mover a la izquierda"),
                (MoveRight, "Mover a la derecha"),
                (MoveToNextTabs, "Mover al siguiente grupo de pestañas"),
                (MoveToPreviousTabs, "Mover al grupo de pestañas anterior"),
                (WidenColumn, "Ensanchar"),
                (NarrowColumn, "Estrechar"),
                (CommandPalette, "Paleta de comandos"),
                (SearchCommands, "Buscar comandos"),
                (NoCommands, "No hay comandos que coincidan"),
                (
                    ReorderMoved,
                    "{name} se ha movido a la posición {position} de {total}",
                ),
                (
                    ReorderMovedMany,
                    "{count} elementos movidos a la posición {position} de {total}",
                ),
                (
                    ReorderMovedUnnamed,
                    "El elemento se ha movido a la posición {position} de {total}",
                ),
                (ReorderMovedInto, "{name} se ha movido dentro de {target}"),
                (
                    ReorderMovedManyInto,
                    "{count} elementos movidos dentro de {target}",
                ),
                (PasswordShow, "Mostrar"),
                (PasswordHide, "Ocultar"),
                (FileHome, "Inicio"),
                (FileDesktop, "Escritorio"),
                (FileDocuments, "Documentos"),
                (FileDownloads, "Descargas"),
                (FilePath, "Ruta..."),
                (FileCancel, "Cancelar"),
                (FileOpen, "Abrir"),
                (FilePlaces, "Lugares"),
                (NoItems, "No hay elementos"),
                (Loading, "Cargando…"),
                (LoadFailed, "No se pudo cargar"),
                (Retry, "Reintentar"),
                (PageFailed, "No se pudo mostrar esta página"),
                (OpenInBrowser, "Abrir en el navegador"),
                (PageUnsupported, "Aquí no se pueden mostrar páginas web"),
                (CodeBoxLeave, "Pulsa Escape y luego Tab para salir"),
                (TypeToSearch, "Escribe para buscar"),
                (Remove, "Quitar {}"),
                (Create, "Crear “{}”"),
                (RequiredMarker, "(obligatorio)"),
                (Checking, "Comprobando…"),
                (CheckFailed, "No se pudo comprobar este valor"),
                (NumberTooSmall, "Debe ser como mínimo {value}"),
                (NumberTooLarge, "Debe ser como máximo {value}"),
                (ClearText, "Borrar"),
                (OpenCalendar, "Abrir calendario"),
                (PreviousMonth, "Mes anterior"),
                (NextMonth, "Mes siguiente"),
                (PreviousYear, "Años anteriores"),
                (NextYear, "Años siguientes"),
                (InvalidDate, "Introduce una fecha válida"),
                (DateTooEarly, "Elija una fecha a partir del {value}"),
                (DateTooLate, "Elija una fecha hasta el {value}"),
                (DateUnavailable, "Esta fecha no está disponible"),
                (InvalidTime, "Introduce la hora completa"),
                (Hour, "Hora"),
                (Minute, "Minuto"),
                (Second, "Segundo"),
                (DayPeriod, "AM o PM"),
                (Hue, "Tono"),
                (Saturation, "Saturación"),
                (Brightness, "Brillo"),
                (Opacity, "Opacidad"),
                (HexColor, "Color hexadecimal"),
                (InvalidColor, "Introduce un color como #2563EB"),
                (ColorSwatches, "Colores predefinidos"),
                (MarkError, "Error"),
                (MarkWarning, "Advertencia"),
                (MarkInformation, "Información"),
                (MarkHighlight, "Resaltado"),
                (PaletteResults, "Resultados: {count}"),
                (PaletteShowMore, "Mostrar más en {}"),
                (Copied, "Copiado"),
                (ActionFailed, "No se pudo completar"),
            ],
            None,
        )
        .expect("complete Spanish catalog")
    }

    /// Simplified Chinese (China) widget text, calendar names, and formatting.
    #[cfg(feature = "locale-zh-cn")]
    pub fn simplified_chinese() -> Localization {
        use Message::*;
        Localization::new(
            LocaleFormats {
                language_tag: "zh-CN".into(),
                months: [
                    "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                    "12月",
                ]
                .map(str::to_owned),
                abbreviated_months: [
                    "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                    "12月",
                ]
                .map(str::to_owned),
                weekdays: ["日", "一", "二", "三", "四", "五", "六"].map(str::to_owned),
                first_weekday: Weekday::Monday,
                date_order: DateOrder::YearMonthDay,
                date_separator: '/',
                month_year: "{year}年{month}".into(),
                decimal_separator: '.',
                weekday_names: [
                    "星期日",
                    "星期一",
                    "星期二",
                    "星期三",
                    "星期四",
                    "星期五",
                    "星期六",
                ]
                .map(str::to_owned),
                long_date: "{year}年{month}{day}日 {weekday}".into(),
                hour12: false,
                day_periods: ["上午", "下午"].map(str::to_owned),
            },
            [
                (Cut, "剪切"),
                (Copy, "复制"),
                (Paste, "粘贴"),
                (Undo, "撤销"),
                (Redo, "重做"),
                (Delete, "删除"),
                (SelectAll, "全选"),
                (Required, "此字段为必填项"),
                (Close, "关闭"),
                (MoreItems, "更多"),
                (RangeMinimum, "最小值"),
                (RangeMaximum, "最大值"),
                (ToggleNavigation, "切换导航"),
                (Back, "返回"),
                (Refresh, "刷新"),
                (Zoom, "缩放"),
                (SplitterName, "调整大小"),
                (MoveUp, "上移"),
                (MoveDown, "下移"),
                (MoveIntoAbove, "移入上一项"),
                (MoveOut, "移出一级"),
                (MoveLeft, "左移"),
                (MoveRight, "右移"),
                (MoveToNextTabs, "移到下一个标签组"),
                (MoveToPreviousTabs, "移到上一个标签组"),
                (WidenColumn, "加宽"),
                (NarrowColumn, "变窄"),
                (CommandPalette, "命令面板"),
                (SearchCommands, "搜索命令"),
                (NoCommands, "没有匹配的命令"),
                (
                    ReorderMoved,
                    "已将 {name} 移到第 {position} 位，共 {total} 项",
                ),
                (
                    ReorderMovedMany,
                    "已将 {count} 项移到第 {position} 位，共 {total} 项",
                ),
                (
                    ReorderMovedUnnamed,
                    "已将该项移到第 {position} 位，共 {total} 项",
                ),
                (ReorderMovedInto, "已将 {name} 移入 {target}"),
                (ReorderMovedManyInto, "已将 {count} 项移入 {target}"),
                (PasswordShow, "显示"),
                (PasswordHide, "隐藏"),
                (FileHome, "主目录"),
                (FileDesktop, "桌面"),
                (FileDocuments, "文档"),
                (FileDownloads, "下载"),
                (FilePath, "路径..."),
                (FileCancel, "取消"),
                (FileOpen, "打开"),
                (FilePlaces, "位置"),
                (NoItems, "没有项目"),
                (Loading, "正在加载…"),
                (LoadFailed, "加载失败"),
                (Retry, "重试"),
                (PageFailed, "无法显示此页面"),
                (OpenInBrowser, "在浏览器中打开"),
                (PageUnsupported, "此处无法显示网页"),
                (CodeBoxLeave, "按 Escape 键，再按 Tab 键即可离开"),
                (TypeToSearch, "输入以搜索"),
                (Remove, "移除 {}"),
                (Create, "创建“{}”"),
                (RequiredMarker, "（必填）"),
                (Checking, "正在检查…"),
                (CheckFailed, "无法检查此值"),
                (NumberTooSmall, "不能小于 {value}"),
                (NumberTooLarge, "不能大于 {value}"),
                (ClearText, "清除"),
                (OpenCalendar, "打开日历"),
                (PreviousMonth, "上个月"),
                (NextMonth, "下个月"),
                (PreviousYear, "前几年"),
                (NextYear, "后几年"),
                (InvalidDate, "请输入有效日期"),
                (DateTooEarly, "请选择 {value} 或之后的日期"),
                (DateTooLate, "请选择 {value} 或之前的日期"),
                (DateUnavailable, "该日期不可用"),
                (InvalidTime, "请输入完整时间"),
                (Hour, "时"),
                (Minute, "分"),
                (Second, "秒"),
                (DayPeriod, "上午或下午"),
                (Hue, "色相"),
                (Saturation, "饱和度"),
                (Brightness, "亮度"),
                (Opacity, "不透明度"),
                (HexColor, "十六进制颜色"),
                (InvalidColor, "请输入颜色，例如 #2563EB"),
                (ColorSwatches, "预设颜色"),
                (MarkError, "错误"),
                (MarkWarning, "警告"),
                (MarkInformation, "信息"),
                (MarkHighlight, "高亮"),
                (PaletteResults, "结果：{count}"),
                (PaletteShowMore, "显示“{}”中的更多结果"),
                (Copied, "已复制"),
                (ActionFailed, "操作失败"),
            ],
            None,
        )
        .expect("complete Simplified Chinese catalog")
    }

    /// German (Germany) widget text, calendar names, and formatting.
    #[cfg(feature = "locale-de-de")]
    pub fn german() -> Localization {
        use Message::*;
        Localization::new(
            LocaleFormats {
                language_tag: "de-DE".into(),
                months: [
                    "Januar",
                    "Februar",
                    "März",
                    "April",
                    "Mai",
                    "Juni",
                    "Juli",
                    "August",
                    "September",
                    "Oktober",
                    "November",
                    "Dezember",
                ]
                .map(str::to_owned),
                abbreviated_months: [
                    "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.",
                    "Nov.", "Dez.",
                ]
                .map(str::to_owned),
                weekdays: ["So.", "Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa."].map(str::to_owned),
                first_weekday: Weekday::Monday,
                date_order: DateOrder::DayMonthYear,
                date_separator: '.',
                month_year: "{month} {year}".into(),
                decimal_separator: ',',
                weekday_names: [
                    "Sonntag",
                    "Montag",
                    "Dienstag",
                    "Mittwoch",
                    "Donnerstag",
                    "Freitag",
                    "Samstag",
                ]
                .map(str::to_owned),
                long_date: "{weekday}, {day}. {month} {year}".into(),
                hour12: false,
                day_periods: ["AM", "PM"].map(str::to_owned),
            },
            [
                (Cut, "Ausschneiden"),
                (Copy, "Kopieren"),
                (Paste, "Einfügen"),
                (Undo, "Rückgängig"),
                (Redo, "Wiederholen"),
                (Delete, "Löschen"),
                (SelectAll, "Alles auswählen"),
                (Required, "Dieses Feld ist erforderlich"),
                (Close, "Schließen"),
                (KeyCtrl, "Strg"),
                (KeyShift, "Umschalt"),
                (KeyDelete, "Entf"),
                (KeyInsert, "Einfg"),
                (KeyPageUp, "Bild auf"),
                (KeyPageDown, "Bild ab"),
                (MoreItems, "Mehr"),
                (RangeMinimum, "Minimum"),
                (RangeMaximum, "Maximum"),
                (ToggleNavigation, "Navigation ein- oder ausblenden"),
                (Back, "Zurück"),
                (Refresh, "Aktualisieren"),
                (Zoom, "Zoom"),
                (SplitterName, "Größe ändern"),
                (MoveUp, "Nach oben"),
                (MoveDown, "Nach unten"),
                (MoveIntoAbove, "In das Element darüber verschieben"),
                (MoveOut, "Eine Ebene nach außen"),
                (MoveLeft, "Nach links"),
                (MoveRight, "Nach rechts"),
                (
                    MoveToNextTabs,
                    "In die nächste Registerkartengruppe verschieben",
                ),
                (
                    MoveToPreviousTabs,
                    "In die vorherige Registerkartengruppe verschieben",
                ),
                (WidenColumn, "Breiter"),
                (NarrowColumn, "Schmaler"),
                (CommandPalette, "Befehlspalette"),
                (SearchCommands, "Befehle suchen"),
                (NoCommands, "Keine passenden Befehle"),
                (
                    ReorderMoved,
                    "{name} an Position {position} von {total} verschoben",
                ),
                (
                    ReorderMovedMany,
                    "{count} Elemente an Position {position} von {total} verschoben",
                ),
                (
                    ReorderMovedUnnamed,
                    "Element an Position {position} von {total} verschoben",
                ),
                (ReorderMovedInto, "{name} in {target} verschoben"),
                (
                    ReorderMovedManyInto,
                    "{count} Elemente in {target} verschoben",
                ),
                (PasswordShow, "Anzeigen"),
                (PasswordHide, "Ausblenden"),
                (FileHome, "Persönlicher Ordner"),
                (FileDesktop, "Schreibtisch"),
                (FileDocuments, "Dokumente"),
                (FileDownloads, "Downloads"),
                (FilePath, "Pfad..."),
                (FileCancel, "Abbrechen"),
                (FileOpen, "Öffnen"),
                (FilePlaces, "Orte"),
                (NoItems, "Keine Elemente"),
                (Loading, "Wird geladen…"),
                (LoadFailed, "Laden fehlgeschlagen"),
                (Retry, "Erneut versuchen"),
                (PageFailed, "Diese Seite konnte nicht angezeigt werden"),
                (OpenInBrowser, "Im Browser öffnen"),
                (
                    PageUnsupported,
                    "Webseiten können hier nicht angezeigt werden",
                ),
                (
                    CodeBoxLeave,
                    "Zum Verlassen Escape und dann die Tabulatortaste drücken",
                ),
                (TypeToSearch, "Zum Suchen tippen"),
                (Remove, "{} entfernen"),
                (Create, "„{}“ erstellen"),
                (RequiredMarker, "(erforderlich)"),
                (Checking, "Wird geprüft…"),
                (CheckFailed, "Der Wert konnte nicht geprüft werden"),
                (NumberTooSmall, "Muss mindestens {value} sein"),
                (NumberTooLarge, "Darf höchstens {value} sein"),
                (ClearText, "Löschen"),
                (OpenCalendar, "Kalender öffnen"),
                (PreviousMonth, "Vorheriger Monat"),
                (NextMonth, "Nächster Monat"),
                (PreviousYear, "Frühere Jahre"),
                (NextYear, "Spätere Jahre"),
                (InvalidDate, "Gültiges Datum eingeben"),
                (DateTooEarly, "Wählen Sie ein Datum ab dem {value}"),
                (DateTooLate, "Wählen Sie ein Datum bis zum {value}"),
                (DateUnavailable, "Dieses Datum ist nicht verfügbar"),
                (InvalidTime, "Vollständige Uhrzeit eingeben"),
                (Hour, "Stunde"),
                (Minute, "Minute"),
                (Second, "Sekunde"),
                (DayPeriod, "AM oder PM"),
                (Hue, "Farbton"),
                (Saturation, "Sättigung"),
                (Brightness, "Helligkeit"),
                (Opacity, "Deckkraft"),
                (HexColor, "Hex-Farbe"),
                (InvalidColor, "Farbe wie #2563EB eingeben"),
                (ColorSwatches, "Vorgegebene Farben"),
                (MarkError, "Fehler"),
                (MarkWarning, "Warnung"),
                (MarkInformation, "Hinweis"),
                (MarkHighlight, "Markierung"),
                (PaletteResults, "Ergebnisse: {count}"),
                (PaletteShowMore, "Mehr in {} anzeigen"),
                (Copied, "Kopiert"),
                (ActionFailed, "Das hat nicht geklappt"),
            ],
            None,
        )
        .expect("complete German catalog")
    }

    /// French (France) widget text, calendar names, and formatting.
    #[cfg(feature = "locale-fr-fr")]
    pub fn french() -> Localization {
        use Message::*;
        Localization::new(
            LocaleFormats {
                language_tag: "fr-FR".into(),
                months: [
                    "janvier",
                    "février",
                    "mars",
                    "avril",
                    "mai",
                    "juin",
                    "juillet",
                    "août",
                    "septembre",
                    "octobre",
                    "novembre",
                    "décembre",
                ]
                .map(str::to_owned),
                abbreviated_months: [
                    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.",
                    "oct.", "nov.", "déc.",
                ]
                .map(str::to_owned),
                weekdays: ["Di", "Lu", "Ma", "Me", "Je", "Ve", "Sa"].map(str::to_owned),
                first_weekday: Weekday::Monday,
                date_order: DateOrder::DayMonthYear,
                date_separator: '/',
                month_year: "{month} {year}".into(),
                decimal_separator: ',',
                weekday_names: [
                    "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
                ]
                .map(str::to_owned),
                long_date: "{weekday} {day} {month} {year}".into(),
                hour12: false,
                day_periods: ["AM", "PM"].map(str::to_owned),
            },
            [
                (Cut, "Couper"),
                (Copy, "Copier"),
                (Paste, "Coller"),
                (Undo, "Annuler"),
                (Redo, "Rétablir"),
                (Delete, "Supprimer"),
                (SelectAll, "Tout sélectionner"),
                (Required, "Ce champ est obligatoire"),
                (Close, "Fermer"),
                (KeyShift, "Maj"),
                (KeyDelete, "Suppr"),
                (KeyInsert, "Inser"),
                (KeyEscape, "Échap"),
                (KeyPageUp, "Pg préc"),
                (KeyPageDown, "Pg suiv"),
                (MoreItems, "Plus"),
                (RangeMinimum, "Minimum"),
                (RangeMaximum, "Maximum"),
                (ToggleNavigation, "Afficher ou masquer la navigation"),
                (Back, "Retour"),
                (Refresh, "Actualiser"),
                (Zoom, "Zoom"),
                (SplitterName, "Redimensionner"),
                (MoveUp, "Monter"),
                (MoveDown, "Descendre"),
                (MoveIntoAbove, "Déplacer dans l’élément au-dessus"),
                (MoveOut, "Remonter d’un niveau"),
                (MoveLeft, "Déplacer à gauche"),
                (MoveRight, "Déplacer à droite"),
                (MoveToNextTabs, "Déplacer vers le groupe d’onglets suivant"),
                (
                    MoveToPreviousTabs,
                    "Déplacer vers le groupe d’onglets précédent",
                ),
                (WidenColumn, "Élargir"),
                (NarrowColumn, "Rétrécir"),
                (CommandPalette, "Palette de commandes"),
                (SearchCommands, "Rechercher une commande"),
                (NoCommands, "Aucune commande trouvée"),
                (
                    ReorderMoved,
                    "{name} déplacé à la position {position} sur {total}",
                ),
                (
                    ReorderMovedMany,
                    "{count} éléments déplacés à la position {position} sur {total}",
                ),
                (
                    ReorderMovedUnnamed,
                    "Élément déplacé à la position {position} sur {total}",
                ),
                (ReorderMovedInto, "{name} déplacé dans {target}"),
                (
                    ReorderMovedManyInto,
                    "{count} éléments déplacés dans {target}",
                ),
                (PasswordShow, "Afficher"),
                (PasswordHide, "Masquer"),
                (FileHome, "Dossier personnel"),
                (FileDesktop, "Bureau"),
                (FileDocuments, "Documents"),
                (FileDownloads, "Téléchargements"),
                (FilePath, "Chemin d’accès..."),
                (FileCancel, "Annuler"),
                (FileOpen, "Ouvrir"),
                (FilePlaces, "Emplacements"),
                (NoItems, "Aucun élément"),
                (Loading, "Chargement…"),
                (LoadFailed, "Échec du chargement"),
                (Retry, "Réessayer"),
                (PageFailed, "Impossible d’afficher cette page"),
                (OpenInBrowser, "Ouvrir dans le navigateur"),
                (PageUnsupported, "Impossible d’afficher des pages web ici"),
                (CodeBoxLeave, "Appuyez sur Échap, puis sur Tab pour quitter"),
                (TypeToSearch, "Saisissez pour rechercher"),
                (Remove, "Retirer {}"),
                (Create, "Créer « {} »"),
                (RequiredMarker, "(obligatoire)"),
                (Checking, "Vérification…"),
                (CheckFailed, "Impossible de vérifier cette valeur"),
                (NumberTooSmall, "Doit être au moins {value}"),
                (NumberTooLarge, "Doit être au plus {value}"),
                (ClearText, "Effacer"),
                (OpenCalendar, "Ouvrir le calendrier"),
                (PreviousMonth, "Mois précédent"),
                (NextMonth, "Mois suivant"),
                (PreviousYear, "Années précédentes"),
                (NextYear, "Années suivantes"),
                (InvalidDate, "Saisissez une date valide"),
                (DateTooEarly, "Choisissez une date à partir du {value}"),
                (DateTooLate, "Choisissez une date jusqu’au {value}"),
                (DateUnavailable, "Cette date n’est pas disponible"),
                (InvalidTime, "Saisissez l’heure complète"),
                (Hour, "Heure"),
                (Minute, "Minute"),
                (Second, "Seconde"),
                (DayPeriod, "AM ou PM"),
                (Hue, "Teinte"),
                (Saturation, "Saturation"),
                (Brightness, "Luminosité"),
                (Opacity, "Opacité"),
                (HexColor, "Couleur hexadécimale"),
                (InvalidColor, "Saisissez une couleur comme #2563EB"),
                (ColorSwatches, "Couleurs prédéfinies"),
                (MarkError, "Erreur"),
                (MarkWarning, "Avertissement"),
                (MarkInformation, "Information"),
                (MarkHighlight, "Surlignage"),
                (PaletteResults, "Résultats : {count}"),
                (PaletteShowMore, "Afficher plus dans {}"),
                (Copied, "Copié"),
                (ActionFailed, "L’action a échoué"),
            ],
            None,
        )
        .expect("complete French catalog")
    }

    /// Japanese (Japan) widget text, calendar names, and formatting.
    #[cfg(feature = "locale-ja-jp")]
    pub fn japanese() -> Localization {
        use Message::*;
        Localization::new(
            LocaleFormats {
                language_tag: "ja-JP".into(),
                months: [
                    "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                    "12月",
                ]
                .map(str::to_owned),
                abbreviated_months: [
                    "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                    "12月",
                ]
                .map(str::to_owned),
                weekdays: ["日", "月", "火", "水", "木", "金", "土"].map(str::to_owned),
                first_weekday: Weekday::Sunday,
                date_order: DateOrder::YearMonthDay,
                date_separator: '/',
                month_year: "{year}年{month}".into(),
                decimal_separator: '.',
                weekday_names: [
                    "日曜日",
                    "月曜日",
                    "火曜日",
                    "水曜日",
                    "木曜日",
                    "金曜日",
                    "土曜日",
                ]
                .map(str::to_owned),
                long_date: "{year}年{month}{day}日 {weekday}".into(),
                hour12: false,
                day_periods: ["午前", "午後"].map(str::to_owned),
            },
            [
                (Cut, "切り取り"),
                (Copy, "コピー"),
                (Paste, "貼り付け"),
                (Undo, "元に戻す"),
                (Redo, "やり直し"),
                (Delete, "削除"),
                (SelectAll, "すべて選択"),
                (Required, "この項目は必須です"),
                (Close, "閉じる"),
                (MoreItems, "その他"),
                (RangeMinimum, "最小値"),
                (RangeMaximum, "最大値"),
                (ToggleNavigation, "ナビゲーションの切り替え"),
                (Back, "戻る"),
                (Refresh, "更新"),
                (Zoom, "ズーム"),
                (SplitterName, "サイズ変更"),
                (MoveUp, "上へ移動"),
                (MoveDown, "下へ移動"),
                (MoveIntoAbove, "上の項目の中へ移動"),
                (MoveOut, "一階層外へ移動"),
                (MoveLeft, "左へ移動"),
                (MoveRight, "右へ移動"),
                (MoveToNextTabs, "次のタブ グループへ移動"),
                (MoveToPreviousTabs, "前のタブ グループへ移動"),
                (WidenColumn, "幅を広げる"),
                (NarrowColumn, "幅を狭める"),
                (CommandPalette, "コマンドパレット"),
                (SearchCommands, "コマンドを検索"),
                (NoCommands, "一致するコマンドがありません"),
                (
                    ReorderMoved,
                    "{name} を {total} 件中 {position} 番目に移動しました",
                ),
                (
                    ReorderMovedMany,
                    "{count} 件を {total} 件中 {position} 番目に移動しました",
                ),
                (
                    ReorderMovedUnnamed,
                    "項目を {total} 件中 {position} 番目に移動しました",
                ),
                (ReorderMovedInto, "{name} を {target} の中に移動しました"),
                (
                    ReorderMovedManyInto,
                    "{count} 件を {target} の中に移動しました",
                ),
                (PasswordShow, "表示"),
                (PasswordHide, "非表示"),
                (FileHome, "ホーム"),
                (FileDesktop, "デスクトップ"),
                (FileDocuments, "ドキュメント"),
                (FileDownloads, "ダウンロード"),
                (FilePath, "パス..."),
                (FileCancel, "キャンセル"),
                (FileOpen, "開く"),
                (FilePlaces, "場所"),
                (NoItems, "項目がありません"),
                (Loading, "読み込み中…"),
                (LoadFailed, "読み込めませんでした"),
                (Retry, "再試行"),
                (PageFailed, "このページを表示できませんでした"),
                (OpenInBrowser, "ブラウザーで開く"),
                (PageUnsupported, "ここではウェブページを表示できません"),
                (
                    CodeBoxLeave,
                    "移動するには Escape キーを押してから Tab キーを押します",
                ),
                (TypeToSearch, "入力して検索"),
                (Remove, "{} を削除"),
                (Create, "「{}」を作成"),
                (RequiredMarker, "（必須）"),
                (Checking, "確認中…"),
                (CheckFailed, "この値を確認できませんでした"),
                (NumberTooSmall, "{value} 以上にしてください"),
                (NumberTooLarge, "{value} 以下にしてください"),
                (ClearText, "クリア"),
                (OpenCalendar, "カレンダーを開く"),
                (PreviousMonth, "前の月"),
                (NextMonth, "次の月"),
                (PreviousYear, "前の年"),
                (NextYear, "次の年"),
                (InvalidDate, "正しい日付を入力してください"),
                (DateTooEarly, "{value} 以降の日付を選択してください"),
                (DateTooLate, "{value} 以前の日付を選択してください"),
                (DateUnavailable, "この日付は選択できません"),
                (InvalidTime, "時刻をすべて入力してください"),
                (Hour, "時"),
                (Minute, "分"),
                (Second, "秒"),
                (DayPeriod, "午前または午後"),
                (Hue, "色相"),
                (Saturation, "彩度"),
                (Brightness, "明度"),
                (Opacity, "不透明度"),
                (HexColor, "16進カラー"),
                (InvalidColor, "#2563EB のように入力してください"),
                (ColorSwatches, "プリセットの色"),
                (MarkError, "エラー"),
                (MarkWarning, "警告"),
                (MarkInformation, "情報"),
                (MarkHighlight, "ハイライト"),
                (PaletteResults, "結果：{count}"),
                (PaletteShowMore, "{} の結果をさらに表示"),
                (Copied, "コピーしました"),
                (ActionFailed, "操作に失敗しました"),
            ],
            None,
        )
        .expect("complete Japanese catalog")
    }
}

#[cfg(test)]
mod tests {
    use super::{Localization, Message, Weekday, packs};

    fn assert_complete(locale: &Localization) {
        for key in Message::ALL {
            assert!(!locale.message(key).is_empty(), "empty message: {key:?}");
        }
    }

    macro_rules! pack_test {
        (
            $name:ident,
            $feature:literal,
            $pack:ident,
            $tag:literal,
            $date:literal,
            $month_year:literal,
            $decimal:literal,
            $first_weekday:ident,
            $first_weekday_label:literal
        ) => {
            #[cfg(feature = $feature)]
            #[test]
            fn $name() {
                let locale = packs::$pack();
                assert_complete(&locale);
                let formats = locale.formats();
                assert_eq!(formats.language_tag, $tag);
                assert_eq!(formats.format_date(2026, 12, 31), $date);
                assert_eq!(formats.format_month_year(2026, 12, true), $month_year);
                assert_eq!(formats.format_decimal(12.5, 1), $decimal);
                assert_eq!(formats.first_weekday, Weekday::$first_weekday);
                assert_eq!(formats.weekday_label(0), $first_weekday_label);
            }
        };
    }

    pack_test!(
        english_pack_formats,
        "locale-en",
        english,
        "en-US",
        "12/31/2026",
        "Dec 2026",
        "12.5",
        Sunday,
        "Su"
    );
    pack_test!(
        brazilian_portuguese_pack_formats,
        "locale-pt-br",
        brazilian_portuguese,
        "pt-BR",
        "31/12/2026",
        "dez. de 2026",
        "12,5",
        Sunday,
        "dom."
    );
    pack_test!(
        spanish_pack_formats,
        "locale-es-es",
        spanish,
        "es-ES",
        "31/12/2026",
        "dic. de 2026",
        "12,5",
        Monday,
        "lun."
    );
    pack_test!(
        simplified_chinese_pack_formats,
        "locale-zh-cn",
        simplified_chinese,
        "zh-CN",
        "2026/12/31",
        "2026年12月",
        "12.5",
        Monday,
        "一"
    );
    pack_test!(
        german_pack_formats,
        "locale-de-de",
        german,
        "de-DE",
        "31.12.2026",
        "Dez. 2026",
        "12,5",
        Monday,
        "Mo."
    );
    pack_test!(
        french_pack_formats,
        "locale-fr-fr",
        french,
        "fr-FR",
        "31/12/2026",
        "déc. 2026",
        "12,5",
        Monday,
        "Lu"
    );
    pack_test!(
        japanese_pack_formats,
        "locale-ja-jp",
        japanese,
        "ja-JP",
        "2026/12/31",
        "2026年12月",
        "12.5",
        Sunday,
        "日"
    );
}
