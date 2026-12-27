use std::{
    alloc::{GlobalAlloc, Layout, System, handle_alloc_error},
    ptr::NonNull,
};

/// Makes a program about a tenth smaller when it is built with `lto = "fat"`, over the
/// memory of the system or another allocator:
///
/// ```
/// #[global_allocator]
/// static ALLOCATOR: sagui::Allocator = sagui::Allocator::system();
/// # fn main() {}
/// ```
///
/// Rust copies the calls of an allocator to every place that makes or drops something,
/// and with them what happens when there is no memory left. Here that is in one place, so
/// the compiler leaves it out everywhere else.
///
/// A program without memory ends with the same message as before. The one difference:
/// `try_reserve` and the like end it too, and do not return an error. Only an application
/// can choose its allocator, so sagui does not set this by itself. One that uses another
/// already wraps it with [`over`](Self::over).
#[derive(Debug, Clone, Copy, Default)]
pub struct Allocator<A = System>(A);

impl Allocator {
    /// Over the allocator of the system, which Rust uses by default.
    pub const fn system() -> Self {
        Self(System)
    }
}

impl<A> Allocator<A> {
    /// Over another allocator:
    /// `static ALLOCATOR: sagui::Allocator<MiMalloc> = sagui::Allocator::over(MiMalloc);`
    pub const fn over(allocator: A) -> Self {
        Self(allocator)
    }
}

// These return a pointer that is not null by its type, which is what tells the compiler
// that the checks of the callers are of no use.

fn checked(ptr: *mut u8, layout: Layout) -> NonNull<u8> {
    NonNull::new(ptr).unwrap_or_else(|| handle_alloc_error(layout))
}

impl<A: GlobalAlloc> Allocator<A> {
    #[inline(never)]
    fn block(&self, layout: Layout) -> NonNull<u8> {
        // SAFETY: the caller of `alloc` keeps its contract, which is that of the other.
        checked(unsafe { self.0.alloc(layout) }, layout)
    }

    #[inline(never)]
    fn zeroed(&self, layout: Layout) -> NonNull<u8> {
        // SAFETY: as in `block`.
        checked(unsafe { self.0.alloc_zeroed(layout) }, layout)
    }

    #[inline(never)]
    fn resized(&self, ptr: *mut u8, layout: Layout, size: usize) -> NonNull<u8> {
        // SAFETY: as in `block`. The new layout is one that the caller promised is valid.
        unsafe {
            let new = Layout::from_size_align_unchecked(size, layout.align());
            checked(self.0.realloc(ptr, layout, size), new)
        }
    }
}

// SAFETY: everything is passed on to the other allocator, and nothing unwinds:
// `handle_alloc_error` ends the process.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Allocator<A> {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.block(layout).as_ptr()
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.zeroed(layout).as_ptr()
    }

    #[inline(never)]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as in `block`.
        unsafe { self.0.dealloc(ptr, layout) }
    }

    #[inline]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        self.resized(ptr, layout, size).as_ptr()
    }
}
