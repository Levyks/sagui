use std::{
    alloc::{GlobalAlloc, Layout, System, handle_alloc_error},
    ptr::NonNull,
};

/// The memory of the system, asked for by calls that never fail, which makes a program
/// about a tenth smaller when it is built with `lto = "fat"`:
///
/// ```
/// #[global_allocator]
/// static ALLOCATOR: sagui::Allocator = sagui::Allocator;
/// # fn main() {}
/// ```
///
/// Rust copies the calls of the system's allocator to every place that makes or drops
/// something, and with them what happens when there is no memory left. Here that is in
/// one place, so the compiler leaves it out everywhere else.
///
/// A program without memory ends with the same message as before. The one difference:
/// `try_reserve` and the like end it too, and do not return an error. Only an application
/// can choose its allocator, so sagui does not set this by itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct Allocator;

// These return a pointer that is not null by its type, which is what tells the compiler
// that the checks of the callers are of no use.

#[inline(never)]
fn checked(ptr: *mut u8, layout: Layout) -> NonNull<u8> {
    NonNull::new(ptr).unwrap_or_else(|| handle_alloc_error(layout))
}

#[inline(never)]
fn new(layout: Layout) -> NonNull<u8> {
    // SAFETY: the caller of `alloc` keeps its contract, which is that of the system's.
    checked(unsafe { System.alloc(layout) }, layout)
}

#[inline(never)]
fn zeroed(layout: Layout) -> NonNull<u8> {
    // SAFETY: as in `new`.
    checked(unsafe { System.alloc_zeroed(layout) }, layout)
}

// SAFETY: everything is passed on to the system's allocator, and nothing unwinds:
// `handle_alloc_error` ends the process.
unsafe impl GlobalAlloc for Allocator {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        new(layout).as_ptr()
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        zeroed(layout).as_ptr()
    }

    #[inline(never)]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as in `new`.
        unsafe { System.dealloc(ptr, layout) }
    }

    #[inline]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        #[inline(never)]
        unsafe fn resized(ptr: *mut u8, layout: Layout, size: usize) -> NonNull<u8> {
            // SAFETY: as in `new`. The new layout is one that the caller promised is valid.
            unsafe {
                let new = Layout::from_size_align_unchecked(size, layout.align());
                checked(System.realloc(ptr, layout, size), new)
            }
        }
        // SAFETY: the same.
        unsafe { resized(ptr, layout, size) }.as_ptr()
    }
}
