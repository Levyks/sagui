//! The icons of a window: what the application gives, or those of its program file.

use super::window::Icon;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HMODULE, HWND, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{EnumResourceNamesW, GetModuleHandleW};
use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
    RT_GROUP_ICON, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
};

/// The small one is in the title bar, the big one in the taskbar and Alt+Tab. Zero is
/// none, and both are one if the application gave it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Icons {
    pub small: isize,
    pub big: isize,
}

impl Icons {
    /// None if Windows does not take it.
    pub fn given(mut icon: Icon) -> Self {
        let mut mask = Vec::with_capacity(icon.rgba.len() / 4);
        for pixel in icon.rgba.as_chunks_mut::<4>().0 {
            mask.push(!pixel[3]);
            pixel.swap(0, 2);
        }
        // SAFETY: both have a value for each pixel, and are copied.
        let icon = unsafe {
            CreateIcon(
                null_mut(),
                icon.width as i32,
                icon.height as i32,
                1,
                32,
                mask.as_ptr(),
                icon.rgba.as_ptr(),
            ) as isize
        };
        Self {
            small: icon,
            big: icon,
        }
    }

    /// Those of the program file, which Explorer shows, in the sizes for `dpi`.
    pub fn of_program(dpi: u32) -> Self {
        // SAFETY: the program's own module.
        Self::of(unsafe { GetModuleHandleW(std::ptr::null()) }, dpi)
    }

    /// The first icon of `module`, whatever its name is.
    pub fn of(module: HMODULE, dpi: u32) -> Self {
        struct Search {
            dpi: u32,
            found: Icons,
        }
        unsafe extern "system" fn first(
            module: HMODULE,
            _: *const u16,
            name: *const u16,
            search: isize,
        ) -> i32 {
            // SAFETY: the search below, which lives through the call, as the name does.
            unsafe {
                let search = &mut *(search as *mut Search);
                let load = |metric| {
                    let size = GetSystemMetricsForDpi(metric, search.dpi);
                    LoadImageW(module, name, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) as isize
                };
                search.found = Icons {
                    small: load(SM_CXSMICON),
                    big: load(SM_CXICON),
                };
            }
            0
        }
        let mut search = Search {
            dpi,
            found: Self::default(),
        };
        // SAFETY: `first` gets the search for the length of the call.
        unsafe { EnumResourceNamesW(module, RT_GROUP_ICON, Some(first), &raw mut search as isize) };
        search.found
    }

    /// Has `window` show them. They live until it shows others or is gone.
    pub fn show(self, window: HWND) {
        for (which, icon) in [(ICON_SMALL, self.small), (ICON_BIG, self.big)] {
            if icon != 0 {
                // SAFETY: icons of this process.
                unsafe { SendMessageW(window, WM_SETICON, which as WPARAM, icon) };
            }
        }
    }

    /// Once no window shows them.
    pub fn free(self) {
        // SAFETY: made above, and nothing uses them after. Zero is refused.
        unsafe {
            DestroyIcon(self.small as _);
            if self.big != self.small {
                DestroyIcon(self.big as _);
            }
        }
    }
}
