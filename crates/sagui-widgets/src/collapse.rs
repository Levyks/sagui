//! Groups that close: the state `list` and `table` keep, and the headers of a
//! collapsible list.

use rustc_hash::FxHashSet;
use sagui_core::event::Key;
use std::{cell::RefCell, rc::Rc};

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

/// The first row and name of each group. A closed one has no rows, so it starts
/// where the next one does.
type Groups = [(usize, Rc<str>)];

/// Where a key takes the keyboard in a list with collapsible groups.
pub(crate) enum Step {
    /// Not about headers: the list handles the key.
    Pass,
    Taken,
    Row(usize),
    Header(usize),
    Toggle(usize),
}

/// The headers of a collapsible list. A list without them links none of this.
pub(crate) trait Headers {
    fn is_open(&self, name: &str) -> bool;
    fn toggle(&mut self, name: &Rc<str>);
    /// The group whose header has the keyboard.
    fn current(&self, groups: &Groups) -> Option<usize>;
    /// Gives the keyboard to a header, or back to the rows.
    fn focus(&mut self, name: Option<Rc<str>>);
    /// `cursor` is the row the keyboard is on and `stepped` where the key would
    /// take it among `rows` rows.
    fn key(
        &self,
        key: Key,
        groups: &Groups,
        rows: usize,
        cursor: Option<usize>,
        stepped: Option<usize>,
        enabled: &dyn Fn(usize) -> bool,
    ) -> Step;
}

struct ListHeaders {
    /// Shared with the engine, which leaves their rows out.
    closed: Rc<RefCell<Closed>>,
    refresh: Box<dyn Fn()>,
    current: Option<Rc<str>>,
}

/// `refresh` makes the list read `closed` again.
pub(crate) fn headers(closed: Rc<RefCell<Closed>>, refresh: Box<dyn Fn()>) -> Box<dyn Headers> {
    Box::new(ListHeaders {
        closed,
        refresh,
        current: None,
    })
}

impl Headers for ListHeaders {
    fn is_open(&self, name: &str) -> bool {
        !self.closed.borrow().contains(name)
    }

    fn toggle(&mut self, name: &Rc<str>) {
        self.closed.borrow_mut().toggle(name);
        (self.refresh)();
    }

    fn current(&self, groups: &Groups) -> Option<usize> {
        let current = self.current.as_ref()?;
        groups.iter().position(|(_, name)| name == current)
    }

    fn focus(&mut self, name: Option<Rc<str>>) {
        self.current = name;
    }

    fn key(
        &self,
        key: Key,
        groups: &Groups,
        rows: usize,
        cursor: Option<usize>,
        stepped: Option<usize>,
        enabled: &dyn Fn(usize) -> bool,
    ) -> Step {
        if groups.is_empty() {
            return Step::Pass;
        }
        let end = |group: usize| groups.get(group + 1).map_or(rows, |next| next.0);
        if let Some(group) = self.current(groups) {
            let open = self.is_open(&groups[group].1);
            let start = groups[group].0;
            return match key {
                Key::Enter | Key::Space => Step::Toggle(group),
                Key::Left if open => Step::Toggle(group),
                Key::Right if !open => Step::Toggle(group),
                Key::Left | Key::Right | Key::ContextMenu => Step::Taken,
                Key::Down => match (start..end(group)).find(|&row| enabled(row)) {
                    Some(row) => Step::Row(row),
                    None if group + 1 < groups.len() => Step::Header(group + 1),
                    None => Step::Taken,
                },
                Key::Up if group > 0 => {
                    match (groups[group - 1].0..start).rfind(|&row| enabled(row)) {
                        Some(row) => Step::Row(row),
                        None => Step::Header(group - 1),
                    }
                }
                Key::Up => match (0..start).rfind(|&row| enabled(row)) {
                    Some(row) => Step::Row(row),
                    None => Step::Taken,
                },
                Key::Home if groups[0].0 == 0 => Step::Header(0),
                Key::End if end(groups.len() - 1) == groups[groups.len() - 1].0 => {
                    Step::Header(groups.len() - 1)
                }
                _ => Step::Pass,
            };
        }
        match key {
            Key::Down => {
                let next = match cursor {
                    Some(row) => groups.iter().position(|(start, _)| *start > row),
                    None => (groups[0].0 == 0).then_some(0),
                };
                let stepped = stepped.filter(|&to| cursor.is_none_or(|row| to > row));
                match next {
                    Some(group) if stepped.is_none_or(|to| groups[group].0 <= to) => {
                        Step::Header(group)
                    }
                    _ => Step::Pass,
                }
            }
            Key::Up => {
                let Some(row) = cursor else { return Step::Pass };
                let Some(group) = groups.iter().rposition(|(start, _)| *start <= row) else {
                    return Step::Pass;
                };
                match stepped.filter(|&to| to < row && to >= groups[group].0) {
                    Some(_) => Step::Pass,
                    None => Step::Header(group),
                }
            }
            Key::Home if groups[0].0 == 0 => Step::Header(0),
            Key::End if groups[groups.len() - 1].0 == rows => Step::Header(groups.len() - 1),
            _ => Step::Pass,
        }
    }
}
