//! The local calendar date, for widgets that mark "today".

/// Year, month and day on the user's clock. Where the platform is not covered
/// this is the date in UTC, the tree's own default.
pub(crate) fn local_today() -> (i32, u8, u8) {
    local().unwrap_or_else(|| sagui_core::host::today_source()())
}

#[cfg(windows)]
fn local() -> Option<(i32, u8, u8)> {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut now = Default::default();
    // SAFETY: fills the struct it is given and cannot fail.
    unsafe { GetLocalTime(&mut now) };
    Some((now.wYear.into(), now.wMonth as u8, now.wDay as u8))
}

#[cfg(target_arch = "wasm32")]
fn local() -> Option<(i32, u8, u8)> {
    use wasm_bindgen::prelude::wasm_bindgen;
    #[wasm_bindgen]
    extern "C" {
        type Date;
        #[wasm_bindgen(constructor)]
        fn new() -> Date;
        #[wasm_bindgen(method, js_name = getFullYear)]
        fn full_year(this: &Date) -> i32;
        #[wasm_bindgen(method, js_name = getMonth)]
        fn month(this: &Date) -> u8;
        #[wasm_bindgen(method, js_name = getDate)]
        fn day(this: &Date) -> u8;
    }
    let now = Date::new();
    Some((now.full_year(), now.month() + 1, now.day()))
}

/// `localtime_r` of the C library every Unix build already links. Where `long`
/// may not be the width of `time_t` (32 bit systems other than Linux) UTC is
/// used instead.
#[cfg(all(unix, any(target_pointer_width = "64", target_os = "linux")))]
fn local() -> Option<(i32, u8, u8)> {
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
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let time = c_long::try_from(seconds).ok()?;
    let mut tm = Tm {
        fields: [0; 9],
        rest: [0; 8],
    };
    // SAFETY: both pointers are valid for the call, and `Tm` is at least as
    // large and as aligned as the C struct.
    if unsafe { localtime_r(&time, &mut tm) }.is_null() {
        return None;
    }
    let [_, _, _, day, month, year, ..] = tm.fields;
    Some((year + 1900, (month + 1) as u8, day as u8))
}

#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    all(unix, any(target_pointer_width = "64", target_os = "linux"))
)))]
fn local() -> Option<(i32, u8, u8)> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_local_date_is_within_a_day_of_utc() {
        let days = |(y, m, d): (i32, u8, u8)| {
            // Enough to compare neighbouring dates.
            i64::from(y) * 372 + i64::from(m) * 31 + i64::from(d)
        };
        let local = super::local().expect("this platform has a local clock");
        let utc = sagui_core::host::today_source()();
        let apart = (days(local) - days(utc)).abs();
        // One day, or the step over the end of a month or a year.
        assert!(apart <= 4, "{local:?} and {utc:?}");
    }
}
