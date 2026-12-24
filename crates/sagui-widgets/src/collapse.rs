//! Groups that close: the state `list` and `table` keep.

use rustc_hash::FxHashSet;
use std::rc::Rc;

/// The groups that are closed, by their name. All start open.
#[derive(Default)]
pub(crate) struct Closed(FxHashSet<Rc<str>>);

impl Closed {
    pub fn contains(&self, name: &str) -> bool {
        self.0.contains(name)
    }

    pub fn toggle(&mut self, name: &Rc<str>) {
        if !self.0.remove(name) {
            self.0.insert(name.clone());
        }
    }
}
