//! What a message takes for its parameters: values, signals, memos and closures.
use sagui_core::reactive::{Memo, ReadSignal, RwSignal};
use std::rc::Rc;

/// The value of a parameter.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Integer(i128),
    /// Shown with the decimal separator of the language.
    Float(f64),
}

pub(crate) type Read = Rc<dyn Fn() -> Value>;

impl Value {
    pub(crate) fn number(&self) -> f64 {
        match self {
            Self::Integer(n) => *n as f64,
            Self::Float(n) => *n,
            Self::Text(_) => f64::NAN,
        }
    }

    pub(crate) fn write(&self, decimal: char, out: &mut String) {
        match self {
            Self::Text(text) => out.push_str(text),
            Self::Integer(n) => out.push_str(&n.to_string()),
            Self::Float(n) => out.extend(
                n.to_string()
                    .chars()
                    .map(|c| if c == '.' { decimal } else { c }),
            ),
        }
    }
}

macro_rules! values {
    ($($t:ty),*: $value:expr) => {$(
        impl From<$t> for Value {
            fn from(value: $t) -> Self {
                $value(value.into())
            }
        }
    )*};
}
values!(&str, String, &String, char: Value::Text);
values!(i8, i16, i32, i64, i128, u8, u16, u32, u64: Value::Integer);
values!(f32, f64: Value::Float);

impl From<usize> for Value {
    fn from(value: usize) -> Self {
        Self::Integer(value as i128)
    }
}

impl From<isize> for Value {
    fn from(value: isize) -> Self {
        Self::Integer(value as i128)
    }
}

/// A type that counts something, for messages with plural forms.
pub trait Number: Into<Value> {}
macro_rules! numbers {
    ($($t:ty),*) => {$(impl Number for $t {})*};
}
numbers!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, usize, f32, f64
);

/// Tells a plain value, a signal and a closure apart. Never written out.
#[doc(hidden)]
pub mod kind {
    pub struct Plain;
    pub struct Signal;
    pub struct ReadSignal;
    pub struct Memo;
    pub struct Closure;
}

/// What a parameter takes: a text, a number, or a signal, memo or closure of one.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be put into a message",
    note = "give a text, a number, or a signal, memo or closure of one"
)]
pub trait Argument<Kind> {
    fn into_argument(self) -> Rc<dyn Fn() -> Value>;
}

/// As [`Argument`], for the `count` that picks a plural form: only numbers.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a number to count with",
    note = "give a number, or a signal, memo or closure of one"
)]
pub trait Count<Kind> {
    fn into_count(self) -> Rc<dyn Fn() -> Value>;
}

macro_rules! sources {
    ($trait:ident, $method:ident, $bound:path) => {
        impl<T: $bound> $trait<kind::Plain> for T
        where
            Value: From<T>,
        {
            fn $method(self) -> Read {
                let value = Value::from(self);
                Rc::new(move || value.clone())
            }
        }
        sources!($trait, $method, $bound, RwSignal, Signal);
        sources!($trait, $method, $bound, ReadSignal, ReadSignal);
        sources!($trait, $method, $bound, Memo, Memo);
        impl<T: $bound, F: Fn() -> T + 'static> $trait<kind::Closure> for F
        where
            Value: From<T>,
        {
            fn $method(self) -> Read {
                Rc::new(move || self().into())
            }
        }
    };
    ($trait:ident, $method:ident, $bound:path, $source:ident, $kind:ident) => {
        impl<T: $bound + Clone + 'static> $trait<kind::$kind> for $source<T>
        where
            Value: From<T>,
        {
            fn $method(self) -> Read {
                Rc::new(move || self.get().into())
            }
        }
    };
}

/// Anything with a [`Value`].
#[doc(hidden)]
pub trait Shown {}
impl<T> Shown for T where Value: From<T> {}

sources!(Argument, into_argument, Shown);
sources!(Count, into_count, Number);
