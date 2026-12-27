//! Where the items of a data widget come from.
use sagui_core::{
    id::SignalId,
    reactive::{Memo, ReadSignal, RwSignal, signal},
};
use std::rc::Rc;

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
pub struct Source<T: 'static>(pub(crate) Kind<T>);

pub(crate) enum Kind<T: 'static> {
    Local(Local<T>),
    /// Boxed so that the loading code is linked only when `remote` is used.
    Remote(Box<dyn FnOnce() -> Box<dyn super::remote::Driver<T>>>),
}

/// For a widget that is configured before it builds its engine.
impl<T: 'static> IntoSource<T> for Source<T> {
    fn into_source(self) -> Source<T> {
        self
    }
}

/// Hands the items to the function it is given.
type Read<T> = Rc<dyn Fn(&mut dyn FnMut(&[T]))>;

/// A tracked reader of a model that lives in the application.
pub(crate) struct Local<T> {
    pub id: SignalId,
    read: Read<T>,
}

impl<T> Clone for Local<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            read: self.read.clone(),
        }
    }
}

impl<T> Local<T> {
    pub fn with<R>(&self, f: impl FnOnce(&[T]) -> R) -> R {
        let (mut f, mut result) = (Some(f), None);
        (self.read)(&mut |items| result = f.take().map(|f| f(items)));
        result.unwrap_or_else(|| missing_read())
    }

    pub fn with_mut(&self, f: &mut dyn FnMut(&[T])) {
        (self.read)(f);
    }
}

#[cold]
#[inline(never)]
fn missing_read() -> ! {
    panic!("a source reads its items once")
}

macro_rules! local_source {
    ($($signal:ident),+) => {$(
        impl<T: 'static> IntoSource<T> for $signal<Vec<T>> {
            fn into_source(self) -> Source<T> {
                Source(Kind::Local(Local {
                    id: self.id(),
                    read: Rc::new(move |f| self.with(|items| f(items))),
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
