//! Rows that are commands, around the items: "Select all" above and "Create" below.

use crate::{
    CheckState,
    engine::Status,
    list::{ListModel, Synced},
    scroll::RowKey,
    status::Retry,
    virtual_rows::{Built, RowViews},
};
use sagui_core::held::BoxFn;
use sagui_core::{
    geometry::Point,
    tree::{Cx, TreeLayoutCx},
};
use std::{ops::Range, rc::Rc};

pub(crate) struct Action {
    /// `None` hides the row. Tracked.
    pub text: BoxFn<dyn Fn() -> Option<String>>,
    /// The state of its check box, if it has one. Tracked.
    pub check: Option<BoxFn<dyn Fn() -> CheckState>>,
    pub run: BoxFn<dyn Fn()>,
}

type Shown = Option<(String, Option<CheckState>)>;

enum At {
    Lead,
    Item(usize),
    Trail,
}

pub(crate) struct WithActions {
    inner: Box<dyn ListModel>,
    lead: Option<Action>,
    trail: Option<Action>,
    shown: [Shown; 2],
    /// The command the highlight is on, when it is not on an item.
    on: Option<usize>,
}

impl WithActions {
    pub fn new(inner: Box<dyn ListModel>, lead: Option<Action>, trail: Option<Action>) -> Self {
        Self {
            inner,
            lead,
            trail,
            shown: [None, None],
            on: None,
        }
    }

    fn offset(&self) -> usize {
        usize::from(self.shown[0].is_some())
    }

    fn at(&self, row: usize) -> At {
        let offset = self.offset();
        if row < offset {
            At::Lead
        } else if row - offset < self.inner.len() {
            At::Item(row - offset)
        } else {
            At::Trail
        }
    }

    fn command(&self, which: usize) -> &(String, Option<CheckState>) {
        self.shown[which].as_ref().expect("a command row is shown")
    }

    fn item<R>(&self, row: usize, command: R, f: impl FnOnce(&dyn ListModel, usize) -> R) -> R {
        match self.at(row) {
            At::Item(row) => f(&*self.inner, row),
            _ => command,
        }
    }
}

impl RowViews for WithActions {
    fn id(&self, row: usize) -> u64 {
        match self.at(row) {
            At::Lead => u64::MAX,
            At::Item(row) => self.inner.id(row),
            At::Trail => u64::MAX - 1,
        }
    }

    fn mount(&mut self, row: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built> {
        match self.at(row) {
            At::Item(row) => self.inner.mount(row, cx),
            _ => None,
        }
    }

    fn find(&self, key: RowKey<'_>) -> Option<usize> {
        self.inner.find(key).map(|row| row + self.offset())
    }
}

impl ListModel for WithActions {
    fn sync(&mut self) -> Synced {
        let mut synced = self.inner.sync();
        let lead = self
            .lead
            .as_ref()
            .filter(|_| self.inner.len() > 0)
            .and_then(|a| Some(((a.text)()?, a.check.as_ref().map(|c| c()))));
        let trail = self
            .trail
            .as_ref()
            .and_then(|a| Some(((a.text)()?, a.check.as_ref().map(|c| c()))));
        let shown = [lead, trail];
        if shown != self.shown {
            self.shown = shown;
            synced.data = true;
        }
        if synced.requery || self.on.is_some_and(|which| self.shown[which].is_none()) {
            self.on = None;
        }
        synced
    }

    fn len(&self) -> usize {
        self.offset() + self.inner.len() + usize::from(self.shown[1].is_some())
    }

    fn total(&self) -> usize {
        self.inner.total() + self.len() - self.inner.len()
    }

    fn status(&self) -> Status {
        self.inner.status()
    }

    fn groups(&self) -> Vec<(usize, Rc<str>)> {
        let offset = self.offset();
        let mut groups = self.inner.groups();
        groups.iter_mut().for_each(|group| group.0 += offset);
        groups
    }

    fn label(&self, row: usize) -> Option<String> {
        match self.at(row) {
            At::Lead => Some(self.command(0).0.clone()),
            At::Item(row) => self.inner.label(row),
            At::Trail => Some(self.command(1).0.clone()),
        }
    }

    fn enabled(&self, row: usize) -> bool {
        self.item(row, true, |model, row| model.enabled(row))
    }

    fn selected(&self, row: usize) -> bool {
        self.item(row, false, |model, row| model.selected(row))
    }

    fn multiple(&self) -> bool {
        self.inner.multiple()
    }

    fn cursor(&self) -> Option<usize> {
        match self.on {
            Some(0) => Some(0),
            Some(_) => Some(self.len() - 1),
            None => self.inner.cursor().map(|row| row + self.offset()),
        }
    }

    fn set_cursor(&mut self, row: usize) {
        match self.at(row) {
            At::Lead => self.on = Some(0),
            At::Trail => self.on = Some(1),
            At::Item(row) => {
                self.on = None;
                self.inner.set_cursor(row);
            }
        }
    }

    fn choose(&mut self, row: usize, toggle: bool, range: bool) {
        let command = match self.at(row) {
            At::Item(row) => return self.inner.choose(row, toggle, range),
            At::Lead => &self.lead,
            At::Trail => &self.trail,
        };
        if let Some(command) = command {
            (command.run)();
        }
    }

    fn select_all(&mut self) {
        self.inner.select_all();
    }

    fn activate(&mut self, row: usize) {
        if let At::Item(row) = self.at(row) {
            self.inner.activate(row);
        }
    }

    fn menu(&mut self, cx: &mut Cx<'_>, row: usize, at: Point) -> bool {
        match self.at(row) {
            At::Item(row) => self.inner.menu(cx, row, at),
            _ => false,
        }
    }

    fn has_views(&self) -> bool {
        self.inner.has_views()
    }

    fn is_text(&self, row: usize) -> bool {
        self.item(row, true, |model, row| model.is_text(row))
    }

    fn height(&self, row: usize) -> Option<f64> {
        self.item(row, None, |model, row| model.height(row))
    }

    fn has_heights(&self) -> bool {
        self.inner.has_heights()
    }

    fn near(&mut self, rows: Range<usize>) {
        let offset = self.offset();
        self.inner
            .near(rows.start.saturating_sub(offset)..rows.end.saturating_sub(offset));
    }

    fn retry(&self) -> Retry {
        self.inner.retry()
    }

    fn has_descriptions(&self) -> bool {
        self.inner.has_descriptions()
    }

    fn description(&self, row: usize) -> Option<String> {
        self.item(row, None, |model, row| model.description(row))
    }

    fn mark(&self, text: &str) -> Option<Range<usize>> {
        self.inner.mark(text)
    }

    fn checks(&self) -> bool {
        self.inner.checks()
    }

    fn check(&self, row: usize) -> Option<CheckState> {
        match self.at(row) {
            At::Lead => self.command(0).1,
            At::Item(row) => self.inner.check(row),
            At::Trail => self.command(1).1,
        }
    }

    fn home(&self) -> Option<usize> {
        // The first match, not "Select all".
        (self.len() > 0).then(|| {
            if self.inner.len() > 0 {
                self.offset()
            } else {
                0
            }
        })
    }
}
