//! The system's reduced-motion setting. Where it cannot be read with what is
//! already linked (Linux), motion stays on and `App::reduced_motion` turns it
//! off.

#[cfg(windows)]
pub(crate) fn system_reduced_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut animate = 1i32;
    // SAFETY: this action writes one BOOL through the pointer, which is valid
    // for the length of the call.
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0)
    };
    read != 0 && animate == 0
}

#[cfg(target_os = "macos")]
pub(crate) fn system_reduced_motion() -> bool {
    use objc2_app_kit::NSWorkspace;
    // SAFETY: both are plain getters of AppKit, asked on the main thread,
    // where the event loop runs.
    unsafe { NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn system_reduced_motion() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok())
        .flatten()
        .is_some_and(|query| query.matches())
}

#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
pub(crate) fn system_reduced_motion() -> bool {
    false
}
