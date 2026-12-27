//! Items without their type. The engine and the widgets over it hold every item
//! as an [`AnyItem`], so that they are compiled once and not for each type. Only
//! the functions an application gives name it: [`reader`] wraps them where they
//! are handed over.
use sagui_core::held::RcFn;
use std::{any::Any, rc::Rc};

pub(crate) type AnyItem = dyn Any;

/// A function that reads an item.
pub(crate) type Read<R> = RcFn<dyn Fn(&AnyItem) -> R>;

/// The item as what it is.
#[inline]
pub(crate) fn typed<T: 'static>(item: &AnyItem) -> &T {
    match item.downcast_ref() {
        Some(item) => item,
        None => wrong_type(),
    }
}

/// A widget only gets items and functions of one type, so this never runs.
#[cold]
#[inline(never)]
fn wrong_type() -> ! {
    unreachable!("an item of another type")
}

pub(crate) fn reader<T: 'static, R>(f: impl Fn(&T) -> R + 'static) -> Read<R> {
    RcFn::new(Rc::new(move |item| f(typed(item))))
}

/// Items by position.
pub(crate) trait Items {
    fn count(&self) -> usize;
    /// `None` past the end and for a row that is not loaded.
    fn at(&self, slot: usize) -> Option<&AnyItem>;
    /// The `Vec` that holds the items of a local source, for who knows their type.
    fn whole(&self) -> Option<&dyn Any> {
        None
    }
}

impl<T: 'static> Items for Vec<T> {
    fn count(&self) -> usize {
        self.len()
    }
    fn at(&self, slot: usize) -> Option<&AnyItem> {
        self.get(slot).map(|item| item as &AnyItem)
    }
    fn whole(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

/// The children of an item of a tree.
impl<T: 'static> Items for &[T] {
    fn count(&self) -> usize {
        self.len()
    }
    fn at(&self, slot: usize) -> Option<&AnyItem> {
        self.get(slot).map(|item| item as &AnyItem)
    }
}
