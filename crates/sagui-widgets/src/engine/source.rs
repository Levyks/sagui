//! Where the items of a data widget come from.
use super::Items;
use sagui_core::held::BoxFn;
use sagui_core::{
    id::SignalId,
    reactive::{Memo, ReadSignal, RwSignal, signal},
};
use std::marker::PhantomData;

/// The items of a data widget: a local `Vec` signal or memo, a
/// [`remote`](crate::remote) loader, or a plain `Vec` or array for items that do
/// not change.
///
/// ```
/// use sagui_widgets::list;
/// let view = list(["Ada", "Grace"], |name| *name).label(|name| name);
/// ```
pub trait IntoSource<T: 'static> {
    #[doc(hidden)]
    fn into_source(self) -> Source<T>;
}

/// Not nameable outside the crate, which seals [`IntoSource`].
pub struct Source<T: 'static>(pub(crate) Kind, PhantomData<fn(T) -> T>);

impl<T: 'static> Source<T> {
    pub(super) fn new(kind: Kind) -> Self {
        Self(kind, PhantomData)
    }
}

pub(crate) enum Kind {
    Local(Local),
    /// Boxed so that the loading code is linked only when `remote` is used.
    Remote(Box<dyn FnOnce() -> Box<dyn super::remote::Driver>>),
}

/// For a widget that is configured before it builds its engine.
impl<T: 'static> IntoSource<T> for Source<T> {
    fn into_source(self) -> Source<T> {
        self
    }
}

/// Hands the items to the function it is given.
type ReadItems = BoxFn<dyn Fn(&mut dyn FnMut(&dyn Items))>;

/// A tracked reader of a model that lives in the application.
pub(crate) struct Local {
    pub id: SignalId,
    pub read: ReadItems,
}

macro_rules! local_source {
    ($($signal:ident),+) => {$(
        impl<T: 'static> IntoSource<T> for $signal<Vec<T>> {
            fn into_source(self) -> Source<T> {
                Source::new(Kind::Local(Local {
                    id: self.id(),
                    read: BoxFn::new(Box::new(move |f| self.with(|items| f(items)))),
                }))
            }
        }
    )+};
}
local_source!(RwSignal, ReadSignal, Memo);

/// Items that do not change: a signal is made to hold them.
impl<T: 'static> IntoSource<T> for Vec<T> {
    fn into_source(self) -> Source<T> {
        signal(self).into_source()
    }
}

impl<T: 'static, const N: usize> IntoSource<T> for [T; N] {
    fn into_source(self) -> Source<T> {
        Vec::from(self).into_source()
    }
}
