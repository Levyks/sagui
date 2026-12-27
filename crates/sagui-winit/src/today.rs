//! The clock of the user: how far it is from UTC, and the date it shows.

/// Year, month and day on the user's clock. Where the platform is not covered
/// this is the date in UTC.
pub(crate) fn local_today() -> (i32, u8, u8) {
    let now = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    sagui_core::host::date_of(now + i64::from(utc_offset(now).unwrap_or(0)))
}

/// How many seconds the user's clock is ahead of UTC at `at`, in seconds since the start
/// of 1970. `None` where the system does not say.
#[doc(hidden)]
#[cfg(windows)]
pub fn utc_offset(at: i64) -> Option<i32> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx},
    };
    // In steps of 100 ns since the start of 1601.
    let ticks = at.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (Default::default(), Default::default());
    // SAFETY: the pointers are valid for the calls. No zone means that of the user, with
    // the rules of the year in question.
    unsafe {
        if ticks < 0
            || FileTimeToSystemTime(&file, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
    }
    let shown = sagui_core::host::seconds_of(
        (local.wYear.into(), local.wMonth.into(), local.wDay.into()),
        (
            local.wHour.into(),
            local.wMinute.into(),
            local.wSecond.into(),
        ),
    );
    i32::try_from(shown - at).ok()
}

#[doc(hidden)]
#[cfg(target_arch = "wasm32")]
pub fn utc_offset(at: i64) -> Option<i32> {
    use wasm_bindgen::prelude::wasm_bindgen;
    #[wasm_bindgen]
    extern "C" {
        type Date;
        #[wasm_bindgen(constructor)]
        fn new(milliseconds: f64) -> Date;
        /// The minutes that UTC is ahead, not a number for a date out of range.
        #[wasm_bindgen(method, js_name = getTimezoneOffset)]
        fn behind(this: &Date) -> f64;
    }
    let behind = Date::new(at as f64 * 1000.0).behind();
    behind.is_finite().then_some((behind * -60.0) as i32)
}

/// `localtime_r` of the C library every Unix build already links. Where `long`
/// may not be the width of `time_t` (32 bit systems other than Linux) nothing is said.
#[doc(hidden)]
#[cfg(all(unix, any(target_pointer_width = "64", target_os = "linux")))]
pub fn utc_offset(at: i64) -> Option<i32> {
    use std::ffi::{c_int, c_long};
    /// The nine integers every `struct tm` starts with, and more room than
    /// any C library's extra fields take.
    #[repr(C)]
    struct Tm {
        fields: [c_int; 9],
        rest: [u64; 8],
    }
    unsafe extern "C" {
        fn localtime_r(time: *const c_long, result: *mut Tm) -> *mut Tm;
    }
    let time = c_long::try_from(at).ok()?;
    let mut tm = Tm {
        fields: [0; 9],
        rest: [0; 8],
    };
    // SAFETY: both pointers are valid for the call, and `Tm` is at least as
    // large and as aligned as the C struct.
    if unsafe { localtime_r(&time, &mut tm) }.is_null() {
        return None;
    }
    let [second, minute, hour, day, month, year, ..] = tm.fields.map(i64::from);
    let shown = sagui_core::host::seconds_of((year + 1900, month + 1, day), (hour, minute, second));
    i32::try_from(shown - at).ok()
}

#[doc(hidden)]
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    all(unix, any(target_pointer_width = "64", target_os = "linux"))
)))]
pub fn utc_offset(_: i64) -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_date_is_within_a_day_of_utc() {
        let days = |date: (i32, u8, u8)| {
            let date = (date.0.into(), date.1.into(), date.2.into());
            sagui_core::host::seconds_of(date, (0, 0, 0)) / 86_400
        };
        let apart = days(local_today()) - days(sagui_core::host::today_source()());
        assert!((-1..=1).contains(&apart), "{apart}");
    }

    #[test]
    fn the_clock_is_a_whole_number_of_minutes_from_utc() {
        for year in 1995..2035 {
            for month in [1, 7] {
                let at = sagui_core::host::seconds_of((year, month, 15), (12, 34, 56));
                let offset = utc_offset(at).expect("this platform has a local clock");
                assert!(
                    offset % 60 == 0 && offset.abs() <= 14 * 3600,
                    "{year}: {offset}"
                );
            }
        }
        assert_eq!(utc_offset(i64::MAX), None);
    }
}
