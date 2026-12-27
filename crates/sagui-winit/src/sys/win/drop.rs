//! Files dragged in from other programs, through OLE.

use super::event::WindowEvent;
use super::event_loop::window_event;
use super::window::WindowId;
use std::cell::Cell;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{E_NOINTERFACE, E_POINTER, HWND, POINTL, S_OK};
use windows_sys::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL};
use windows_sys::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_NONE, RegisterDragDrop, ReleaseStgMedium,
};
use windows_sys::Win32::UI::Shell::DragQueryFileW;
use windows_sys::core::{GUID, HRESULT};

type This = *mut Target;

/// The functions of `IDropTarget`, in its order.
#[repr(C)]
struct Functions {
    query: unsafe extern "system" fn(This, *const GUID, *mut *mut c_void) -> HRESULT,
    add: unsafe extern "system" fn(This) -> u32,
    release: unsafe extern "system" fn(This) -> u32,
    enter: unsafe extern "system" fn(This, *mut c_void, u32, POINTL, *mut u32) -> HRESULT,
    over: unsafe extern "system" fn(This, u32, POINTL, *mut u32) -> HRESULT,
    leave: unsafe extern "system" fn(This) -> HRESULT,
    drop: unsafe extern "system" fn(This, *mut c_void, u32, POINTL, *mut u32) -> HRESULT,
}

#[repr(C)]
struct Target {
    functions: &'static Functions,
    /// Used on the thread of the window alone.
    count: Cell<u32>,
    window: HWND,
    /// What was last answered: files are taken, anything else is not.
    effect: Cell<u32>,
}

static FUNCTIONS: Functions = Functions {
    query,
    add,
    release,
    enter,
    over,
    leave,
    drop: dropped,
};

const IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IDROPTARGET: GUID = GUID::from_u128(0x00000122_0000_0000_c000_000000000046);

/// Lets files be dropped on `window`, until it is destroyed.
pub(super) fn accept(window: HWND) {
    let target = Box::into_raw(Box::new(Target {
        functions: &FUNCTIONS,
        count: Cell::new(1),
        window,
        effect: Cell::new(DROPEFFECT_NONE),
    }));
    // SAFETY: a COM object by its layout. Windows counts itself in, and our count goes.
    unsafe {
        RegisterDragDrop(window, target.cast());
        release(target);
    }
}

fn same(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

// SAFETY of all below: Windows calls them with the object `accept` made while it is
// counted, and with the pointers that the documentation of `IDropTarget` names.

unsafe extern "system" fn query(this: This, id: *const GUID, out: *mut *mut c_void) -> HRESULT {
    unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        if same(&*id, &IUNKNOWN) || same(&*id, &IDROPTARGET) {
            add(this);
            *out = this.cast();
            S_OK
        } else {
            *out = null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add(this: This) -> u32 {
    let count = unsafe { &(*this).count };
    count.set(count.get() + 1);
    count.get()
}

unsafe extern "system" fn release(this: This) -> u32 {
    let count = unsafe { &(*this).count };
    let left = count.get() - 1;
    count.set(left);
    if left == 0 {
        std::mem::drop(unsafe { Box::from_raw(this) });
    }
    left
}

fn tell(this: &Target, event: WindowEvent) {
    window_event(WindowId(this.window as isize), event);
}

unsafe extern "system" fn enter(
    this: This,
    data: *mut c_void,
    _: u32,
    _: POINTL,
    effect: *mut u32,
) -> HRESULT {
    unsafe {
        let this = &*this;
        let files = files(data);
        this.effect.set(if files.is_empty() {
            DROPEFFECT_NONE
        } else {
            DROPEFFECT_COPY
        });
        *effect = this.effect.get();
        for file in files {
            tell(this, WindowEvent::HoveredFile(file));
        }
    }
    S_OK
}

unsafe extern "system" fn over(this: This, _: u32, _: POINTL, effect: *mut u32) -> HRESULT {
    unsafe { *effect = (*this).effect.get() };
    S_OK
}

unsafe extern "system" fn leave(this: This) -> HRESULT {
    let this = unsafe { &*this };
    if this.effect.get() != DROPEFFECT_NONE {
        tell(this, WindowEvent::HoveredFileCancelled);
    }
    S_OK
}

unsafe extern "system" fn dropped(
    this: This,
    data: *mut c_void,
    _: u32,
    _: POINTL,
    effect: *mut u32,
) -> HRESULT {
    unsafe {
        *effect = (*this).effect.get();
        for file in files(data) {
            tell(&*this, WindowEvent::DroppedFile(file));
        }
    }
    S_OK
}

/// The start of the functions of `IDataObject`.
#[repr(C)]
struct DataFunctions {
    unknown: [usize; 3],
    get: unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
}

/// The paths in what is dragged, none if it is something else.
unsafe fn files(data: *mut c_void) -> Vec<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL as u32,
    };
    unsafe {
        let mut medium: STGMEDIUM = std::mem::zeroed();
        let functions = *data.cast::<*const DataFunctions>();
        if ((*functions).get)(data, &format, &mut medium) < 0 {
            return Vec::new();
        }
        let list = medium.u.hGlobal;
        let count = DragQueryFileW(list, u32::MAX, null_mut(), 0);
        let path = |index| {
            let length = DragQueryFileW(list, index, null_mut(), 0) as usize;
            let mut name = vec![0; length + 1];
            DragQueryFileW(list, index, name.as_mut_ptr(), name.len() as u32);
            PathBuf::from(OsString::from_wide(&name[..length]))
        };
        let paths = (0..count).map(path).collect();
        ReleaseStgMedium(&mut medium);
        paths
    }
}
