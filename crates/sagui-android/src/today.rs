//! The clock of the user, as in `sagui-winit`.

/// Year, month and day on the user's clock.
pub(crate) fn local_today() -> (i32, u8, u8) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    sagui_core::host::date_of(now + i64::from(utc_offset(now).unwrap_or(0)))
}

/// `localtime_r` of the C library every Unix build already links. It
/// follows the time zone of the device.
#[doc(hidden)]
#[cfg(unix)]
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

/// The tests also run on Windows.
#[doc(hidden)]
#[cfg(not(unix))]
pub fn utc_offset(_: i64) -> Option<i32> {
    None
}
