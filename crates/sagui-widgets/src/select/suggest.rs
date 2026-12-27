//! `text_input(..).suggestions(..)`: the dropdown of a select under a text field
//! whose text stays free.
//!
//! The input only holds a factory, so one without suggestions links none of this.

use super::Choice;
use crate::{
    engine::{Engine, Grouping, IntoSource, Read, Rules, Status, reader, typed},
    list::{ListData, ListPane, PaneStyle, Picker, Rows},
    status::StatusViews,
    textbox::{Suggest, SuggestFactory},
};
use sagui_core::{
    id::NodeId,
    reactive::{self, RwSignal, signal},
    tree::{CloseReason, Cx, PopupHandle, UiTree, View},
};
use std::{cell::Cell, hash::Hash, rc::Rc};

/// Rows the list shows before it scrolls.
const MAX_ROWS: usize = 8;

struct Suggestions<K: 'static> {
    engine: Engine<K>,
    label: Read<String>,
    description: Read<Option<String>>,
    /// The text the list is for.
    query: RwSignal<String>,
    /// A suggestion the user took, for the input to apply.
    picked: RwSignal<Option<String>>,
    open: Rc<Cell<bool>>,
    /// Down asked for the list, so it shows whatever it holds.
    asked: bool,
    handle: Option<PopupHandle>,
}

struct Pane(Box<dyn FnOnce(&mut UiTree) -> NodeId>);

impl View for Pane {
    fn build(self, tree: &mut UiTree) -> NodeId {
        (self.0)(tree)
    }
}

/// Call the factory inside a mounted view, which owns the engine.
pub(crate) fn factory<T: Choice>(source: impl IntoSource<T> + 'static) -> SuggestFactory {
    Box::new(move || {
        let finder = std::cell::RefCell::new(crate::fold::Finder::default());
        let rules = Rules {
            filter: None,
            disabled: Some(reader(T::disabled)),
            group: Some(Grouping::new(reader(|item: &T| {
                item.group().map(|g| g.into_owned()).unwrap_or_default()
            }))),
            matcher: Some(Rc::new(move |item, text| {
                finder
                    .borrow_mut()
                    .matches(text, [typed::<T>(item).label()])
            })),
            columns: None,
        };
        let engine = Engine::new(source, reader(T::key), rules);
        engine.set_narrowing();
        engine.start_lazy();
        Box::new(Suggestions {
            engine,
            label: reader(|item: &T| item.label().into_owned()),
            description: reader(|item: &T| item.description().map(|d| d.into_owned())),
            query: signal(String::new()),
            picked: signal(None),
            open: Rc::default(),
            asked: false,
            handle: None,
        })
    })
}

impl<K: Clone + Eq + Hash + 'static> Suggestions<K> {
    /// Whether there is something to show for the text.
    fn worth_showing(&self, text: &str) -> bool {
        if self.engine.is_remote() {
            !text.is_empty()
        } else {
            reactive::untracked(|| self.engine.len()) > 0
        }
    }

    /// Whether all that is offered is the text as it stands, so that taking it
    /// would change nothing.
    fn nothing_to_offer(&self) -> bool {
        let text = self.query.get();
        self.engine.status() == Status::Ready && self.engine.len() == 1 && {
            let mut same = false;
            self.engine
                .item(0, &mut |item| same = (self.label)(item) == text);
            same
        }
    }

    /// `now` when the user asked for the list, rather than typed.
    fn look_up(&mut self, text: &str, now: bool) {
        self.engine.set_text(text);
        self.engine.want(now);
        self.query.set_if_changed(text.to_owned());
    }

    fn show(&mut self, cx: &mut Cx<'_>) {
        if self.open.get() {
            return;
        }
        let (engine, query, picked) = (self.engine.clone(), self.query, self.picked);
        let rows = Rows {
            label: Some(self.label.clone()),
            description: Some(self.description.clone()),
            ..Rows::default()
        };
        let pane = Pane(Box::new(move |tree: &mut UiTree| {
            tree.mount(move |tree| build_pane(tree, engine, rows, query, picked))
        }));
        let open = self.open.clone();
        open.set(true);
        let unsent = self.engine.clone();
        self.handle = Some(
            cx.popup(pane)
                .match_width()
                .press_through()
                .on_close(move |_: CloseReason| {
                    open.set(false);
                    unsent.cancel_text();
                })
                .open(),
        );
    }
}

impl<K: Clone + Eq + Hash + 'static> Suggest for Suggestions<K> {
    fn edited(&mut self, cx: &mut Cx<'_>, text: &str) {
        // Empty text asks a remote source nothing; Down does.
        if text.is_empty() && self.engine.is_remote() {
            self.engine.cancel_text();
            self.close(cx);
            return;
        }
        self.asked = false;
        self.look_up(text, false);
        let nothing = reactive::untracked(|| self.nothing_to_offer());
        if !text.is_empty() && self.worth_showing(text) && !nothing {
            self.show(cx);
        } else {
            self.close(cx);
        }
    }

    fn open(&mut self, cx: &mut Cx<'_>, text: &str) -> bool {
        if self.open.get() {
            return false;
        }
        self.asked = true;
        self.look_up(text, true);
        let idle = reactive::untracked(|| self.engine.status()) == Status::Idle;
        let shown = self.worth_showing(text) || self.engine.is_remote() && !idle;
        if shown {
            self.show(cx);
        }
        shown
    }

    fn close(&mut self, cx: &mut Cx<'_>) {
        if let Some(handle) = self.handle.take().filter(|_| self.open.get()) {
            cx.close_popup_of(handle);
        }
    }

    fn outlived(&self) -> bool {
        // An answer that came after the list opened.
        self.nothing_to_offer() && !self.asked && self.open.get()
    }

    fn take(&mut self) -> Option<String> {
        let picked = self.picked.get();
        if picked.is_some() {
            self.picked.set(None);
        }
        picked
    }
}

fn build_pane<K: Clone + Eq + Hash + 'static>(
    tree: &mut UiTree,
    engine: Engine<K>,
    rows: Rows<K>,
    query: RwSignal<String>,
    picked: RwSignal<Option<String>>,
) -> NodeId {
    let label = rows.label.clone();
    let mut data = ListData::new(engine.clone(), rows, None);
    data.query = Some(query);
    data.mark = Some(crate::fold::find);
    data.keep_missing = true;
    data.on_activate = Some(Rc::new(move |key: &K| {
        let mut text = None;
        reactive::untracked(|| {
            engine.item_of(key, &mut |item| {
                text = label.as_ref().map(|label| label(item))
            });
        });
        picked.set(text);
    }));
    let mut picker = Picker::new(MAX_ROWS);
    // Enter, Space, Home and End stay with the text until a row is highlighted.
    picker.highlight_first = false;
    picker.editing = Rc::new(Cell::new(true));
    let style = PaneStyle {
        picker: Some(picker),
        separators: false,
        bare: false,
        ..PaneStyle::default()
    };
    ListPane::insert(tree, Box::new(data), style, StatusViews::default(), None)
}
