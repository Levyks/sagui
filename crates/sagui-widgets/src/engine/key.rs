//! Keys without their type. As with [items](super::item), the engine and the
//! widgets over it know only [`AnyKey`], a number, so that they are compiled once
//! and not for each key type. [`Names`] tells which key of the application a
//! number stands for, and is used where a key is given or taken.
use super::{AnyItem, Read, typed};
use crate::scroll::RowKey;
use sagui_core::map::Map;
use std::{any::Any, cell::RefCell, hash::Hash, marker::PhantomData, rc::Rc};

/// What stands for the key of an item. Equal keys of one widget have the same,
/// and others another.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnyKey(pub(crate) u64);

macro_rules! numbers {
    ($($number:ty),+) => {
        /// The key as a number, if its type is one. The compiler knows the answer.
        #[inline(always)]
        fn to_number<K: 'static>(key: &K) -> Option<u64> {
            let key: &dyn Any = key;
            $(if let Some(n) = key.downcast_ref::<$number>() {
                return Some(*n as u64);
            })+
            // One that is stored like a key of the application.
            key.downcast_ref::<AnyKey>().map(|key| key.0)
        }

        /// The key a number came from, or `None` if its type is not one.
        #[inline(always)]
        fn from_number<K: 'static>(number: u64) -> Option<K> {
            let mut key: Option<K> = None;
            let slot: &mut dyn Any = &mut key;
            $(if let Some(slot) = slot.downcast_mut::<Option<$number>>() {
                *slot = Some(number as $number);
            })+
            if let Some(slot) = slot.downcast_mut::<Option<AnyKey>>() {
                *slot = Some(AnyKey(number));
            }
            key
        }
    };
}
numbers!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);

/// The keys of one widget by what stands for them: a number for itself, and then
/// nothing is kept here. Any other key has its hash, or the next number that no
/// other key took.
pub struct Names<K>(Rc<RefCell<Map<u64, K>>>);

impl<K> Clone for Names<K> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K: Clone + Eq + Hash + 'static> Names<K> {
    pub fn new() -> Self {
        Self(Rc::default())
    }

    /// What stands for a key, or would if it was [kept](Self::keep).
    pub fn find(&self, key: &K) -> AnyKey {
        if let Some(number) = to_number(key) {
            return AnyKey(number);
        }
        let known = self.0.borrow();
        let mut name = crate::list::key_id(key);
        while known.get(&name).is_some_and(|other| other != key) {
            name = name.wrapping_add(1);
        }
        AnyKey(name)
    }

    /// [`find`](Self::find) for a key that is to be read back.
    pub fn keep(&self, key: &K) -> AnyKey {
        let name = self.find(key);
        if to_number(key).is_none() && !self.0.borrow().contains_key(&name.0) {
            self.0.borrow_mut().insert(name.0, key.clone());
        }
        name
    }

    /// Reads a key that is kept. `f` must not run code of the application but
    /// what compares keys: [`get`](Self::get) one for that.
    pub fn read<R>(&self, name: AnyKey, f: impl FnOnce(&K) -> R) -> Option<R> {
        match from_number(name.0) {
            Some(key) => Some(f(&key)),
            None => self.0.borrow().get(&name.0).map(f),
        }
    }

    pub fn get(&self, name: AnyKey) -> Option<K> {
        self.read(name, K::clone)
    }

    fn forget(&self, name: AnyKey) {
        if from_number::<K>(name.0).is_some() {
            return;
        }
        let mut known = self.0.borrow_mut();
        // The one after may have been pushed there by this one.
        if !known.contains_key(&name.0.wrapping_add(1)) {
            known.remove(&name.0);
        }
    }
}

/// Tells the key of an item.
pub(crate) trait KeyOf {
    fn key(&self, item: &AnyItem) -> AnyKey;
    /// Whether the item has this key.
    fn is(&self, item: &AnyItem, key: AnyKey) -> bool;
    /// What stands for a key asked for from outside, if it has the right type.
    fn find(&self, key: RowKey<'_>) -> Option<AnyKey>;
    /// No item has this key any more, nor does the widget need it.
    fn forget(&self, key: AnyKey);
}

struct Named<T, K, F> {
    key: F,
    names: Names<K>,
    item: PhantomData<fn(&T)>,
}

impl<T: 'static, K: Clone + Eq + Hash + 'static, F: Fn(&T) -> K> KeyOf for Named<T, K, F> {
    fn key(&self, item: &AnyItem) -> AnyKey {
        self.names.keep(&(self.key)(typed(item)))
    }
    fn is(&self, item: &AnyItem, key: AnyKey) -> bool {
        let new = (self.key)(typed(item));
        self.names.read(key, |key| *key == new).unwrap_or(false)
    }
    fn find(&self, key: RowKey<'_>) -> Option<AnyKey> {
        Some(self.names.find(key.get()?))
    }
    fn forget(&self, key: AnyKey) {
        self.names.forget(key);
    }
}

pub(crate) fn named<T: 'static, K: Clone + Eq + Hash + 'static>(
    key: impl Fn(&T) -> K + 'static,
    names: &Names<K>,
) -> Rc<dyn KeyOf> {
    Rc::new(Named {
        key,
        names: names.clone(),
        item: PhantomData,
    })
}

/// Items that have a number already.
struct Numbered(Read<u64>);

impl KeyOf for Numbered {
    fn key(&self, item: &AnyItem) -> AnyKey {
        AnyKey((self.0)(item))
    }
    fn is(&self, item: &AnyItem, key: AnyKey) -> bool {
        self.key(item) == key
    }
    fn find(&self, _: RowKey<'_>) -> Option<AnyKey> {
        None
    }
    fn forget(&self, _: AnyKey) {}
}

pub(crate) fn numbered(number: Read<u64>) -> Rc<dyn KeyOf> {
    Rc::new(Numbered(number))
}
