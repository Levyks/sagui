//! [`SimpleDate`] and [`SimpleTime`]: the calendar values of the date and time
//! fields, without a date crate.

use sagui_core::localization::{DateOrder, LocaleFormats};
use sagui_core::reactive::IntoReactive;

/// Lightweight Gregorian calendar date (zero external date-crate dependencies).
/// Dates compare in calendar order.
///
/// With the `chrono` feature, `chrono::NaiveDate` converts with `from` and back
/// with `try_from`, and [`SimpleTime`] does the same with `chrono::NaiveTime`:
///
/// ```ignore
/// let date = SimpleDate::from(naive);
/// let back = chrono::NaiveDate::try_from(date)?;
/// ```
///
/// Other date crates convert at the edge of the application.
///
/// With `time`:
///
/// ```ignore
/// let date = SimpleDate::new(d.year(), d.month() as u8, d.day());
/// let back = time::Date::from_calendar_date(date.year, date.month.try_into()?, date.day)?;
/// ```
///
/// A date and a time together are two fields side by side:
///
/// ```ignore
/// hstack((date_picker(day).label("Date"), time_input(at).label("Time")))
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SimpleDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl IntoReactive<SimpleDate> for SimpleDate {
    fn into_reactive(self) -> sagui_core::reactive::ReactiveProp<SimpleDate> {
        sagui_core::reactive::ReactiveProp::Static(self)
    }
}

impl IntoReactive<SimpleTime> for SimpleTime {
    fn into_reactive(self) -> sagui_core::reactive::ReactiveProp<SimpleTime> {
        sagui_core::reactive::ReactiveProp::Static(self)
    }
}

impl SimpleDate {
    /// `month` from 1 to 12 and `day` from 1 to the last of that month; values
    /// outside are limited, so 31 February is the last day of February. Use
    /// [`try_new`](Self::try_new) to refuse them instead.
    pub const fn new(year: i32, month: u8, day: u8) -> Self {
        let month = if month < 1 {
            1
        } else if month > 12 {
            12
        } else {
            month
        };
        let last = Self::days_in_month(year, month);
        let day = if day < 1 {
            1
        } else if day > last {
            last
        } else {
            day
        };
        Self { year, month, day }
    }

    /// The date, if the month and the day exist.
    pub const fn try_new(year: i32, month: u8, day: u8) -> Option<Self> {
        let date = Self::new(year, month, day);
        if date.month == month && date.day == day {
            Some(date)
        } else {
            None
        }
    }

    /// Today, from the source of the tree that is mounting the current view (see
    /// [`today_source`](sagui_core::host::today_source)). Outside a mount it is
    /// the system date in UTC.
    pub fn today() -> Self {
        let (year, month, day) = sagui_core::host::today_source()();
        Self::new(year, month, day)
    }

    pub const fn is_leap_year(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
    }

    pub const fn days_in_month(year: i32, month: u8) -> u8 {
        match month {
            2 if Self::is_leap_year(year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            _ => 30,
        }
    }

    /// Whether the month and the day exist.
    pub fn is_valid(self) -> bool {
        (1..=12).contains(&self.month)
            && self.day >= 1
            && self.day <= Self::days_in_month(self.year, self.month)
    }

    /// Day of week (`0` = Sunday .. `6` = Saturday) via Tomohiko Sakamoto's algorithm.
    pub fn weekday(year: i32, month: u8, day: u8) -> usize {
        const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = i64::from(year) - i64::from(month < 3);
        let m = (month.clamp(1, 12) - 1) as usize;
        (y + y.div_euclid(4) - y.div_euclid(100)
            + y.div_euclid(400)
            + i64::from(T[m])
            + i64::from(day))
        .rem_euclid(7) as usize
    }

    /// Days since 1 January 1970.
    fn number(self) -> i64 {
        let month = i64::from(self.month);
        let year = i64::from(self.year) - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    fn from_number(number: i64) -> Self {
        let z = number + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z.rem_euclid(146_097);
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let from_march = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * from_march + 2) / 5 + 1;
        let month = (from_march + 2) % 12 + 1;
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        Self::new(year as i32, month as u8, day as u8)
    }

    /// The date `days` later, or earlier when negative.
    pub fn add_days(self, days: i64) -> Self {
        Self::from_number(self.number() + days)
    }

    /// The same day `months` later or earlier. A day the month does not have
    /// becomes its last one: 31 January plus one month is the end of February.
    pub fn add_months(self, months: i32) -> Self {
        let total = self.year * 12 + i32::from(self.month) - 1 + months;
        let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u8 + 1);
        Self::new(year, month, self.day.min(Self::days_in_month(year, month)))
    }

    /// How many days after `earlier` this date is; negative if it is before.
    pub fn days_since(self, earlier: Self) -> i64 {
        self.number() - earlier.number()
    }

    /// Returns the English month name when the English pack is enabled.
    #[cfg(feature = "locale-en")]
    pub fn month_name(month: u8) -> &'static str {
        sagui_core::localization::packs::ENGLISH_MONTHS
            .get(month.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or("")
    }

    pub fn format_localized(self, formats: &LocaleFormats) -> String {
        formats.format_date(self.year, self.month, self.day)
    }

    /// Written out in full, such as "Thursday, 24 December 2026".
    #[cfg(feature = "a11y")]
    pub(crate) fn format_long(self, formats: &LocaleFormats) -> String {
        let weekday = Self::weekday(self.year, self.month, self.day);
        formats.format_long_date(self.year, self.month, self.day, weekday)
    }

    pub(crate) fn first_day_column(year: i32, month: u8, formats: &LocaleFormats) -> usize {
        formats.weekday_column(Self::weekday(year, month, 1))
    }

    pub fn format_iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Reads a date typed in the order of the locale, or as `2026-12-24`. The
    /// year has four digits. Eight digits alone are read in the locale's order.
    pub(crate) fn parse(text: &str, formats: &LocaleFormats) -> Option<Self> {
        let text = text.trim();
        let separator = |c: char| c == formats.date_separator || matches!(c, '/' | '-' | '.' | ' ');
        if !text.chars().all(|c| c.is_ascii_digit() || separator(c)) {
            return None;
        }
        let parts: smallvec::SmallVec<[&str; 3]> =
            text.split(separator).filter(|p| !p.is_empty()).collect();
        let order = formats.date_order;
        let parts: [&str; 3] = match parts[..] {
            [a, b, c] => [a, b, c],
            [all] if all.len() == 8 => match order {
                DateOrder::YearMonthDay => [&all[..4], &all[4..6], &all[6..]],
                _ => [&all[..2], &all[2..4], &all[4..]],
            },
            _ => return None,
        };
        let [a, b, c] = parts;
        let (year, month, day) = match order {
            _ if a.len() == 4 => (a, b, c),
            DateOrder::YearMonthDay => (a, b, c),
            DateOrder::DayMonthYear => (c, b, a),
            DateOrder::MonthDayYear => (c, a, b),
        };
        if year.len() != 4 || month.len() > 2 || day.len() > 2 {
            return None;
        }
        let date = Self::try_new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)?;
        (date.year > 0).then_some(date)
    }
}

/// A time of day on the 24 hour clock. Times compare in the order of the day.
/// How it is shown, with 12 or 24 hours, follows the locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct SimpleTime {
    /// Hour of the day, 0 to 23.
    pub hour: u8,
    /// Minute of the hour, 0 to 59.
    pub minute: u8,
    /// Second of the minute, 0 to 59.
    pub second: u8,
}

impl SimpleTime {
    /// `hour` from 0 to 23 and `minute` from 0 to 59; larger values are limited.
    pub const fn new(hour: u8, minute: u8) -> Self {
        Self {
            hour: if hour > 23 { 23 } else { hour },
            minute: if minute > 59 { 59 } else { minute },
            second: 0,
        }
    }

    /// The time, if the hour and the minute exist.
    pub const fn try_new(hour: u8, minute: u8) -> Option<Self> {
        if hour > 23 || minute > 59 {
            return None;
        }
        Some(Self::new(hour, minute))
    }

    /// The same time at another second; a value above 59 counts as 59.
    pub const fn with_second(mut self, second: u8) -> Self {
        self.second = if second > 59 { 59 } else { second };
        self
    }
}

/// A [`SimpleDate`] or [`SimpleTime`] whose fields do not name a real day or
/// time, or a day outside what the other type can hold.
#[cfg(feature = "chrono")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidDateTime;

#[cfg(feature = "chrono")]
impl std::fmt::Display for InvalidDateTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid date or time")
    }
}

#[cfg(feature = "chrono")]
impl std::error::Error for InvalidDateTime {}

#[cfg(feature = "chrono")]
impl From<chrono::NaiveDate> for SimpleDate {
    fn from(date: chrono::NaiveDate) -> Self {
        use chrono::Datelike;
        Self::new(date.year(), date.month() as u8, date.day() as u8)
    }
}

#[cfg(feature = "chrono")]
impl TryFrom<SimpleDate> for chrono::NaiveDate {
    type Error = InvalidDateTime;

    fn try_from(date: SimpleDate) -> Result<Self, InvalidDateTime> {
        Self::from_ymd_opt(date.year, date.month.into(), date.day.into()).ok_or(InvalidDateTime)
    }
}

/// Fractions of a second are dropped.
#[cfg(feature = "chrono")]
impl From<chrono::NaiveTime> for SimpleTime {
    fn from(time: chrono::NaiveTime) -> Self {
        use chrono::Timelike;
        Self::new(time.hour() as u8, time.minute() as u8).with_second(time.second() as u8)
    }
}

#[cfg(feature = "chrono")]
impl TryFrom<SimpleTime> for chrono::NaiveTime {
    type Error = InvalidDateTime;

    fn try_from(time: SimpleTime) -> Result<Self, InvalidDateTime> {
        Self::from_hms_opt(time.hour.into(), time.minute.into(), time.second.into())
            .ok_or(InvalidDateTime)
    }
}

mod sealed {
    use super::SimpleDate;

    pub trait Sealed: Sized {
        const OPTIONAL: bool;
        fn date(&self) -> Option<SimpleDate>;
        /// `None` only for an empty value of a type that cannot be empty.
        fn from_date(date: Option<SimpleDate>) -> Option<Self>;
    }
}

/// What [`date_picker`](crate::datepicker::date_picker) can edit: [`SimpleDate`],
/// or `Option<SimpleDate>` for a field that can be left empty. The trait is sealed.
pub trait DateValue: sealed::Sealed + Clone + PartialEq + 'static {}

impl sealed::Sealed for SimpleDate {
    const OPTIONAL: bool = false;
    fn date(&self) -> Option<SimpleDate> {
        Some(*self)
    }
    fn from_date(date: Option<SimpleDate>) -> Option<Self> {
        date
    }
}
impl DateValue for SimpleDate {}

impl sealed::Sealed for Option<SimpleDate> {
    const OPTIONAL: bool = true;
    fn date(&self) -> Option<SimpleDate> {
        *self
    }
    fn from_date(date: Option<SimpleDate>) -> Option<Self> {
        Some(date)
    }
}
impl DateValue for Option<SimpleDate> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "chrono")]
    #[test]
    fn dates_and_times_convert_to_and_from_chrono() {
        use chrono::{NaiveDate, NaiveTime};
        let leap = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        assert_eq!(SimpleDate::from(leap), SimpleDate::new(2024, 2, 29));
        assert_eq!(NaiveDate::try_from(SimpleDate::new(2024, 2, 29)), Ok(leap));
        for wrong in [(2025, 2, 29), (2025, 13, 1), (2025, 1, 0), (i32::MAX, 1, 1)] {
            let date = SimpleDate {
                year: wrong.0,
                month: wrong.1,
                day: wrong.2,
            };
            assert!(NaiveDate::try_from(date).is_err(), "{wrong:?}");
        }
        let at = NaiveTime::from_hms_milli_opt(23, 59, 58, 750).unwrap();
        let simple = SimpleTime::new(23, 59).with_second(58);
        assert_eq!(SimpleTime::from(at), simple, "fractions are dropped");
        assert_eq!(
            NaiveTime::try_from(simple),
            Ok(NaiveTime::from_hms_opt(23, 59, 58).unwrap())
        );
        // The fields are public, so a time can be out of range.
        let wrong = SimpleTime {
            hour: 24,
            minute: 0,
            second: 0,
        };
        assert_eq!(NaiveTime::try_from(wrong), Err(InvalidDateTime));
    }

    #[test]
    fn day_numbers_round_trip_across_months_and_leap_years() {
        let start = SimpleDate::new(1970, 1, 1);
        assert_eq!(start.days_since(start), 0);
        let mut date = SimpleDate::new(1999, 12, 30);
        for _ in 0..1600 {
            let next = date.add_days(1);
            assert!(next.is_valid() && next > date, "{next:?}");
            assert_eq!(next.days_since(date), 1);
            assert_eq!(next.add_days(-1), date);
            date = next;
        }
        assert_eq!(
            SimpleDate::new(2024, 1, 31).add_months(1),
            SimpleDate::new(2024, 2, 29)
        );
        assert_eq!(
            SimpleDate::new(2026, 1, 15).add_months(-1),
            SimpleDate::new(2025, 12, 15)
        );
    }
}
