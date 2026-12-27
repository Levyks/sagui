//! Types that describe themselves to [`select_of`](super::select_of).

use std::{borrow::Cow, hash::Hash};

/// An item that knows how a select should show it, so that
/// [`select_of`](crate::select_of) needs no closures. Strings, `&'static str`
/// and the integer types implement it, with the value as its own key.
///
/// For a type from another crate, use [`select`](crate::select()) with closures.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{Choice, select_of};
/// use std::borrow::Cow;
///
/// #[derive(Clone, Copy, PartialEq, Eq, Hash)]
/// enum Plan {
///     Free,
///     Team,
/// }
///
/// impl Choice for Plan {
///     type Key = Plan;
///     fn key(&self) -> Plan {
///         *self
///     }
///     fn label(&self) -> Cow<'_, str> {
///         match self {
///             Plan::Free => "Free".into(),
///             Plan::Team => "Team".into(),
///         }
///     }
/// }
///
/// let plan = signal(Some(Plan::Free));
/// let view = select_of(signal(vec![Plan::Free, Plan::Team])).selected(plan);
/// ```
pub trait Choice: 'static {
    /// What is selected. Keys should be unique among the items.
    type Key: Clone + Eq + Hash + 'static;

    /// The key which stands for this item in the selection.
    fn key(&self) -> Self::Key;

    /// The text of the item. It is also what typing and search match.
    fn label(&self) -> Cow<'_, str>;

    /// Shown, but cannot be chosen.
    fn disabled(&self) -> bool {
        false
    }

    /// The heading the item goes under. Give one to every item or to none.
    fn group(&self) -> Option<Cow<'_, str>> {
        None
    }

    /// A second, muted line.
    fn description(&self) -> Option<Cow<'_, str>> {
        None
    }
}

impl Choice for String {
    type Key = String;

    fn key(&self) -> String {
        self.clone()
    }

    fn label(&self) -> Cow<'_, str> {
        self.as_str().into()
    }
}

impl Choice for &'static str {
    type Key = &'static str;

    fn key(&self) -> &'static str {
        self
    }

    fn label(&self) -> Cow<'_, str> {
        (*self).into()
    }
}

macro_rules! integers {
    ($($number:ty),+) => {$(
        impl Choice for $number {
            type Key = $number;

            fn key(&self) -> $number {
                *self
            }

            fn label(&self) -> Cow<'_, str> {
                self.to_string().into()
            }
        }
    )+};
}
integers!(
    u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
);
