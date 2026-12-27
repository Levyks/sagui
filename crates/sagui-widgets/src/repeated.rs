//! Two rows with the same key: every row is shown all the same, and debug builds
//! say so once for each widget.

#[cfg(debug_assertions)]
use std::{cell::RefCell, panic::Location, rc::Rc};

/// Which widget to name, and where the application made it. Nothing in a release
/// build.
#[derive(Clone, Copy)]
pub(crate) struct Made {
    #[cfg(debug_assertions)]
    widget: &'static str,
    #[cfg(debug_assertions)]
    at: Option<&'static Location<'static>>,
}

impl Made {
    /// For a function that is `track_caller` in debug builds.
    #[cfg_attr(debug_assertions, track_caller)]
    #[inline(always)]
    pub fn here(_widget: &'static str) -> Self {
        Self {
            #[cfg(debug_assertions)]
            widget: _widget,
            #[cfg(debug_assertions)]
            at: Some(Location::caller()),
        }
    }
}

/// For a widget that looks for them itself, or that has no name.
impl Default for Made {
    fn default() -> Self {
        Self {
            #[cfg(debug_assertions)]
            widget: "",
            #[cfg(debug_assertions)]
            at: None,
        }
    }
}

/// What a widget told of its repeated keys.
#[derive(Default)]
pub(crate) struct Told {
    /// `None` inside once they are gone. It is not said a second time.
    #[cfg(debug_assertions)]
    said: RefCell<Option<Option<Rc<()>>>>,
}

impl Told {
    /// Takes the first two rows with the same key, or `None` when there are none.
    #[inline(always)]
    pub fn check(&self, _made: Made, _rows: Option<(usize, usize)>) {
        #[cfg(debug_assertions)]
        self.say(_made, _rows);
    }

    #[cfg(debug_assertions)]
    fn say(&self, made: Made, rows: Option<(usize, usize)>) {
        use sagui_core::diagnostics::mistakes::{Mistake, tell};
        let mut said = self.said.borrow_mut();
        match (rows, &mut *said) {
            (None, Some(stands)) => *stands = None,
            (Some((first, second)), None) if !made.widget.is_empty() => {
                let widget = made.widget;
                *said = Some(Some(tell(Mistake {
                    widget,
                    what: format!("rows {first} and {second} of the {widget} have the same key"),
                    source: made.at.map(|at| format!("{}:{}", at.file(), at.line())),
                })));
            }
            _ => {}
        }
    }
}
