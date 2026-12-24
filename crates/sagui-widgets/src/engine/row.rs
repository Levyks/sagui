//! The handle a custom row view reads its item through.
use sagui_core::reactive::{RwSignal, signal, untracked};
use std::rc::Rc;

/// Gives the item to the function, or does nothing when the source no longer has it.
type Read<T> = Rc<dyn Fn(&mut dyn FnMut(&T))>;

/// One item of a data widget, as its custom view sees it.
///
/// The view is built once and keeps this handle. Read the item inside reactive
/// closures (`label(move || row.with(|p| p.name.clone()))`) and an edit of the
/// item updates the view in place, without building it again. Reading it once
/// while building, as in `label(row.with(|p| p.name.clone()))`, keeps the old
/// text until the view is built again.
///
/// Items are not compared, so every change of the source tells every built row
/// to read again. The handle is `Copy` and belongs to the row's view, like a
/// signal made in it: do not keep it after the view is gone.
pub struct Row<T: 'static> {
    // A signal so that the handle is `Copy` and reading it can be tracked.
    read: RwSignal<Read<T>>,
}

impl<T> Clone for Row<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Row<T> {}

impl<T> Row<T> {
    /// Create inside the scope that owns the row's view. `read` runs untracked:
    /// call [`Row::touch`] when the item may have changed.
    pub(crate) fn new(read: impl Fn(&mut dyn FnMut(&T)) + 'static) -> Self {
        Self {
            read: signal(Rc::new(read)),
        }
    }

    /// Tells the readers to read again.
    pub(crate) fn touch(self) {
        self.read.update(|_| {});
    }

    /// Reads the item, tracked. `None` once the source no longer has it.
    pub fn try_with<R>(self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let read = self.read.with(Rc::clone);
        let (mut f, mut result) = (Some(f), None);
        untracked(|| read(&mut |item| result = f.take().map(|f| f(item))));
        result
    }

    /// Reads the item, tracked. The item may be gone: the source can drop it a
    /// moment before the view is removed, and then this gives the default value.
    ///
    /// That is why the result must implement `Default`. For a type that has no
    /// sensible default, such as one of the application's enums, use
    /// [`try_with`](Self::try_with), which returns an `Option`, instead of
    /// deriving `Default` for it.
    pub fn with<R: Default>(self, f: impl FnOnce(&T) -> R) -> R {
        self.try_with(f).unwrap_or_default()
    }
}
