//! Composing text with an input method.

use super::event::{Ime, WindowEvent};
use super::event_loop::window_event;
use super::window::{Composing, State, WindowId};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::UI::Input::Ime::{
    ATTR_TARGET_CONVERTED, ATTR_TARGET_NOTCONVERTED, CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT,
    COMPOSITIONFORM, GCS_COMPATTR, GCS_COMPSTR, GCS_CURSORPOS, GCS_RESULTSTR, HIMC, IACE_CHILDREN,
    IACE_DEFAULT, ImmAssociateContextEx, ImmGetCompositionStringW, ImmGetContext,
    ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow,
};

pub(super) fn allow(window: HWND, allowed: bool) {
    let how = if allowed { IACE_DEFAULT } else { IACE_CHILDREN };
    // SAFETY: a window of this process, and no context of ours.
    unsafe { ImmAssociateContextEx(window, null_mut(), how) };
}

/// The input context of a window, given back when dropped.
struct Context(HWND, HIMC);

impl Context {
    fn of(window: HWND) -> Option<Self> {
        // SAFETY: a window of this process.
        let context = unsafe { ImmGetContext(window) };
        (!context.is_null()).then_some(Self(window, context))
    }

    fn read<T: Copy + Default>(&self, what: u32) -> Vec<T> {
        // SAFETY: the first call says how many bytes the second one writes, and `T` is
        // a plain number.
        unsafe {
            let bytes = ImmGetCompositionStringW(self.1, what, null_mut(), 0);
            let mut out = vec![T::default(); bytes.max(0) as usize / size_of::<T>()];
            if !out.is_empty() {
                let room = std::mem::size_of_val(out.as_slice()) as u32;
                ImmGetCompositionStringW(self.1, what, out.as_mut_ptr().cast(), room);
            }
            out
        }
    }

    fn finished(&self) -> Option<String> {
        let text = self.read::<u16>(GCS_RESULTSTR);
        (!text.is_empty()).then(|| String::from_utf16_lossy(&text))
    }

    fn composed(&self) -> Ime {
        let text = self.read::<u16>(GCS_COMPSTR);
        let marks = self.read::<u8>(GCS_COMPATTR);
        // SAFETY: this one returns the place, and writes nothing.
        let caret =
            unsafe { ImmGetCompositionStringW(self.1, GCS_CURSORPOS, null_mut(), 0) }.max(0);
        let range = marked(&marks).unwrap_or((caret as usize, caret as usize));
        // From UTF-16 to the bytes of the text.
        let byte = |unit: usize| String::from_utf16_lossy(&text[..unit.min(text.len())]).len();
        let range = (!text.is_empty()).then(|| (byte(range.0), byte(range.1)));
        Ime::Preedit(String::from_utf16_lossy(&text), range)
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context got from this window.
        unsafe { ImmReleaseContext(self.0, self.1) };
    }
}

/// The part being converted.
fn marked(marks: &[u8]) -> Option<(usize, usize)> {
    let target =
        |mark: &u8| [ATTR_TARGET_CONVERTED, ATTR_TARGET_NOTCONVERTED].contains(&u32::from(*mark));
    let first = marks.iter().position(target)?;
    let last = marks.iter().rposition(target)?;
    Some((first, last + 1))
}

/// Where the list of candidates opens: beside `area`, in pixels of the window.
pub(super) fn place(window: HWND, area: RECT) {
    let Some(context) = Context::of(window) else {
        return;
    };
    let at = POINT {
        x: area.left,
        y: area.top,
    };
    // SAFETY: both live through the calls.
    unsafe {
        ImmSetCompositionWindow(
            context.1,
            &COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: at,
                rcArea: area,
            },
        );
        ImmSetCandidateWindow(
            context.1,
            &CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_EXCLUDE,
                ptCurrentPos: at,
                rcArea: area,
            },
        );
    }
}

pub(super) fn started(state: &State, id: WindowId) {
    if state
        .with(|p| p.ime.then(|| p.composing = Composing::Started))
        .is_some()
    {
        window_event(id, WindowEvent::Ime(Ime::Enabled));
    }
}

fn commit(id: WindowId, text: String) {
    window_event(id, WindowEvent::Ime(Ime::Preedit(String::new(), None)));
    window_event(id, WindowEvent::Ime(Ime::Commit(text)));
}

pub(super) fn changed(state: &State, window: HWND, what: LPARAM) {
    let id = WindowId(window as isize);
    if state.with(|p| !p.ime || p.composing == Composing::No) {
        return;
    }
    if what == 0 {
        window_event(id, WindowEvent::Ime(Ime::Preedit(String::new(), None)));
    }
    let Some(context) = Context::of(window) else {
        return;
    };
    // Some input methods send both: what is done, and what is composed next.
    if what as u32 & GCS_RESULTSTR != 0
        && let Some(text) = context.finished()
    {
        state.with(|p| p.composing = Composing::Started);
        commit(id, text);
    }
    if what as u32 & GCS_COMPSTR != 0 {
        state.with(|p| p.composing = Composing::Shown);
        let composed = context.composed();
        window_event(id, WindowEvent::Ime(composed));
    }
}

pub(super) fn ended(state: &State, window: HWND) {
    let id = WindowId(window as isize);
    let before = state.with(|p| std::mem::replace(&mut p.composing, Composing::No));
    if before == Composing::No {
        return;
    }
    // The Korean one says what was composed only after this.
    if before == Composing::Shown
        && let Some(text) = Context::of(window).and_then(|context| context.finished())
    {
        commit(id, text);
    }
    window_event(id, WindowEvent::Ime(Ime::Disabled));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_being_converted_is_marked() {
        let (on, off) = (ATTR_TARGET_CONVERTED as u8, 2);
        assert_eq!(marked(&[off, on, on, off]), Some((1, 3)));
        assert_eq!(marked(&[off, off]), None);
    }
}
