//! Light and dark, of the system and of a title bar.

use super::window::Theme;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};

/// What the user chose for applications. A contrast theme brings its own colours.
pub(super) fn system() -> Theme {
    let key = super::wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = super::wide("AppsUseLightTheme");
    let (mut light, mut size) = (1_u32, size_of::<u32>() as u32);
    // SAFETY: the strings end in zeros, and `size` is that of what `light` points to.
    let dark = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut light).cast(),
            &mut size,
        )
    } == 0
        && light == 0;
    if dark && !high_contrast() {
        Theme::Dark
    } else {
        Theme::Light
    }
}

fn high_contrast() -> bool {
    let size = size_of::<HIGHCONTRASTW>() as u32;
    // SAFETY: plain data, which the call fills in; its size goes with it.
    unsafe {
        let mut contrast = HIGHCONTRASTW {
            cbSize: size,
            ..std::mem::zeroed()
        };
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, (&raw mut contrast).cast(), 0) != 0
            && contrast.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

/// Paints the title bar of `window` in `theme`.
pub(super) fn paint_title_bar(window: HWND, theme: Theme) {
    let dark = i32::from(theme == Theme::Dark);
    // DWMWA_USE_IMMERSIVE_DARK_MODE, and its number before Windows 10 2004.
    for attribute in [20, 19] {
        // SAFETY: the value is a BOOL, whose size goes with it.
        let set = unsafe {
            DwmSetWindowAttribute(
                window,
                attribute,
                (&raw const dark).cast(),
                size_of::<i32>() as u32,
            )
        };
        if set == 0 {
            break;
        }
    }
}
