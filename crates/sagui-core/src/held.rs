//! Closures held by views, widgets and signals.
//!
//! They are an `Rc` and a `Box` of which the compiler knows that dropping them does not
//! unwind. Views and widgets are made of many of these, and each one that could unwind
//! needs code to clean up all the others.

use std::{
    ops::{Deref, DerefMut},
    rc::Rc,
};

// `extern "C"` is what says it. A value that panics while it is dropped ends the program
// then, after its message. A debug build unwinds, so that a test only fails.
macro_rules! release {
    ($name:ident, $kind:ident) => {
        #[cfg(not(debug_assertions))]
        #[allow(improper_ctypes_definitions)]
        #[inline(never)]
        extern "C" fn $name<T: ?Sized>(held: Option<$kind<T>>) {
            drop(held);
        }
        #[cfg(debug_assertions)]
        fn $name<T: ?Sized>(held: Option<$kind<T>>) {
            drop(held);
        }
    };
}
release!(release_shared, Rc);
release!(release_owned, Box);

/// A closure with several owners: `Shared::new(Rc::new(|| 1))`.
pub struct Shared<T: ?Sized>(Option<Rc<T>>);

/// A closure with one owner: `Owned::new(Box::new(|| 1))`.
pub struct Owned<T: ?Sized>(Option<Box<T>>);

impl<T: ?Sized> Shared<T> {
    pub fn new(closure: Rc<T>) -> Self {
        Self(Some(closure))
    }
}

impl<T: ?Sized> Owned<T> {
    pub fn new(closure: Box<T>) -> Self {
        Self(Some(closure))
    }

    pub fn into_inner(mut self) -> Box<T> {
        self.0.take().unwrap_or_else(|| gone())
    }
}

/// Only `drop` and `into_inner` empty them, and both end their life.
#[cold]
#[inline(never)]
fn gone() -> ! {
    unreachable!()
}

impl<T: ?Sized> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: ?Sized> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0.as_deref().unwrap_or_else(|| gone())
    }
}

impl<T: ?Sized> Deref for Owned<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0.as_deref().unwrap_or_else(|| gone())
    }
}

impl<T: ?Sized> DerefMut for Owned<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0.as_deref_mut().unwrap_or_else(|| gone())
    }
}

impl<T: ?Sized> Drop for Shared<T> {
    fn drop(&mut self) {
        release_shared(self.0.take());
    }
}

impl<T: ?Sized> Drop for Owned<T> {
    fn drop(&mut self) {
        release_owned(self.0.take());
    }
}
