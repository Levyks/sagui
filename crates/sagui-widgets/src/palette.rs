//! [`command_palette`]: find and run an application's actions from the keyboard.

use crate::chrome;
use crate::engine::Status;
use crate::label::{IntoTextSource, TextSource};
use crate::list::{ListModel, ListPane, PaneStyle, Picker, Synced};
use crate::menu::{ItemIcon, chord_text, key_names, localized_keys};
use crate::scroll::{RowKey, ScrollHandle, scroll_handle};
use crate::select::search::{self, Editor};
use crate::status::{Retry, StatusViews};
use crate::virtual_rows::{Built, RowViews};
use rustc_hash::FxHashSet;
use sagui_core::command::{KeyChord, UiAction, action};
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::{TextStyle, Theme};
use sagui_core::tree::TextInputState;
use sagui_core::tree::{
    CloseReason, Cx, NodeFlags, PopupFocus, PopupHandle, PopupOptions, TreeLayoutCx, UiTree, View,
    Widget,
};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

/// Rows shown before the list scrolls.
const MAX_ROWS: usize = 8;
/// How many commands are remembered as recent.
const RECENT: usize = 8;

/// A search box over a list of the application's [`UiAction`]s, opened in the middle
/// of the window near its top.
///
/// Each command shows the action's icon, label and shortcut, and the group it was
/// added with. Typing searches labels, groups and
/// [`keywords`](UiAction::keywords) without regard to case or accents, and
/// highlights what matched in a label. With no text, the commands run last come first.
/// Up and Down move, Enter runs, Escape closes and focus goes back to where it was.
/// A disabled action is listed but cannot be run.
///
/// The palette takes no space where it is placed. No key opens it unless the
/// application gives one; Ctrl+K is a common choice.
///
/// ```ignore
/// command_palette()
///     .group("File", [open_file, save])
///     .actions([settings])
///     .shortcut(KeyChord::ctrl(Key::Char('k')))
/// ```
pub fn command_palette() -> CommandPalette {
    CommandPalette {
        commands: Vec::new(),
        shortcut: None,
        open: None,
    }
}

/// Builder made by [`command_palette`].
pub struct CommandPalette {
    commands: Vec<Command>,
    shortcut: Option<KeyChord>,
    open: Option<Binding<bool>>,
}

struct Command {
    action: UiAction,
    group: Option<Rc<TextSource>>,
}

impl CommandPalette {
    /// Adds commands without a group.
    pub fn actions(mut self, actions: impl IntoIterator<Item = UiAction>) -> Self {
        let commands = actions.into_iter().map(|action| Command {
            action,
            group: None,
        });
        self.commands.extend(commands);
        self
    }

    /// Adds commands shown with the name of their group, which the search also
    /// looks in.
    pub fn group(
        mut self,
        title: impl IntoTextSource,
        actions: impl IntoIterator<Item = UiAction>,
    ) -> Self {
        let title = Rc::new(title.into_text_source());
        let commands = actions.into_iter().map(|action| Command {
            action,
            group: Some(title.clone()),
        });
        self.commands.extend(commands);
        self
    }

    /// The keys that open the palette from anywhere in its window.
    pub fn shortcut(mut self, chord: KeyChord) -> Self {
        self.shortcut = Some(chord);
        self
    }

    /// Opens the palette while `open` is true, for a button or menu item. The
    /// palette sets it back to false when it closes.
    pub fn open(mut self, open: impl Bind<bool>) -> Self {
        self.open = Some(open.bind());
        self
    }
}

impl View for CommandPalette {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            let open = self.open.unwrap_or_else(|| signal(false).bind());
            let id = tree.insert_widget(
                Host {
                    shared: Rc::new(Shared {
                        commands: self.commands,
                        recent: RefCell::default(),
                    }),
                    open: open.clone(),
                    alive: signal(()),
                    cached_open: false,
                    handle: None,
                },
                Default::default(),
            );
            if let Some(chord) = self.shortcut {
                let opener = action(String::new())
                    .shortcut(chord)
                    .run(move || open.set(true));
                tree.bind_action(id, opener);
            }
            id
        })
    }
}

/// What lasts from one opening to the next.
struct Shared {
    commands: Vec<Command>,
    /// Indexes of the commands run, the last one first.
    recent: RefCell<Vec<usize>>,
}

impl Shared {
    /// The commands to list for `query`.
    fn matching(&self, query: &str) -> Vec<usize> {
        let all = 0..self.commands.len();
        if query.is_empty() {
            let recent = self.recent.borrow();
            let rest = all.filter(|i| !recent.contains(i));
            return recent.iter().copied().chain(rest).collect();
        }
        let in_label = |i: usize| crate::fold::find(&self.commands[i].action.label(), query);
        let found = |text: String| crate::fold::find(&text, query).is_some();
        let mut shown: Vec<usize> = all
            .filter(|&i| {
                let command = &self.commands[i];
                in_label(i).is_some()
                    || command.group.as_ref().is_some_and(|g| found(g.eval()))
                    || command.action.keyword_text().is_some_and(found)
            })
            .collect();
        // What the label says comes before what only the group or keywords do.
        shown.sort_by_key(|&i| in_label(i).is_none());
        shown
    }

    fn ran(&self, command: usize) {
        let mut recent = self.recent.borrow_mut();
        recent.retain(|&other| other != command);
        recent.insert(0, command);
        recent.truncate(RECENT);
    }
}

/// What one opening of the palette shares between its search box and its list.
struct Session {
    shared: Rc<Shared>,
    query: RwSignal<String>,
    /// The commands listed.
    shown: RefCell<Vec<usize>>,
    /// The highlighted row.
    cursor: Cell<Option<usize>>,
    /// Counts the moves of the highlight made by the search box.
    moved: RwSignal<u32>,
    /// The command to run once the palette has closed.
    chosen: Cell<Option<usize>>,
    scroll: ScrollHandle,
}

impl Session {
    fn command(&self, row: usize) -> Option<&Command> {
        let index = *self.shown.borrow().get(row)?;
        self.shared.commands.get(index)
    }

    fn enabled(&self, row: usize) -> bool {
        self.command(row).is_some_and(|c| c.action.is_enabled())
    }

    /// Moves the highlight `by` enabled rows, stopping at the ends.
    fn step(&self, by: isize) -> Option<usize> {
        let len = self.shown.borrow().len();
        let mut at = self.cursor.get().filter(|&row| row < len)?;
        let mut next = at;
        let mut left = by.unsigned_abs();
        while left > 0 {
            let Some(row) = next.checked_add_signed(by.signum()).filter(|&r| r < len) else {
                break;
            };
            next = row;
            if self.enabled(row) {
                at = row;
                left -= 1;
            }
        }
        self.cursor.set(Some(at));
        self.moved.update(|n| *n += 1);
        self.scroll.scroll_to_key(at);
        Some(at)
    }
}

struct Model {
    session: Rc<Session>,
    query: Option<String>,
    names: Vec<(&'static str, String)>,
    /// The text at the end of each command's row and its width.
    ends: RefCell<rustc_hash::FxHashMap<usize, (String, f64)>>,
}

impl Model {
    /// The group and the shortcut of a command, as written at the end of its row.
    fn end_text(&self, command: &Command) -> String {
        let group = command.group.as_ref().map(|g| g.eval());
        let keys = self.keys_of(command);
        match (group, keys) {
            (Some(group), Some(keys)) => format!("{group}    {keys}"),
            (group, keys) => group.or(keys).unwrap_or_default(),
        }
    }

    fn keys_of(&self, command: &Command) -> Option<String> {
        let chord = command.action.key()?;
        Some(localized_keys(&chord_text(chord), &self.names))
    }

    fn end_style(theme: &Theme) -> TextStyle {
        theme.typography.caption
    }
}

impl RowViews for Model {
    fn id(&self, row: usize) -> u64 {
        self.session.shown.borrow()[row] as u64
    }

    fn mount(&mut self, _: usize, _: &mut TreeLayoutCx<'_>) -> Option<Built> {
        None
    }

    fn find(&self, key: RowKey<'_>) -> Option<usize> {
        key.get::<usize>().copied()
    }
}

impl ListModel for Model {
    fn sync(&mut self) -> Synced {
        let session = &self.session;
        session.moved.get();
        let query = session.query.get();
        if self.query.as_ref() == Some(&query) {
            return Synced::default();
        }
        *session.shown.borrow_mut() = reactive::untracked(|| session.shared.matching(&query));
        let len = session.shown.borrow().len();
        session
            .cursor
            .set((0..len).find(|&row| session.enabled(row)));
        self.query = Some(query);
        Synced {
            data: true,
            requery: true,
            ..Synced::default()
        }
    }

    fn len(&self) -> usize {
        self.session.shown.borrow().len()
    }

    fn status(&self) -> Status {
        Status::Ready
    }

    fn groups(&self) -> Vec<(usize, Rc<str>)> {
        Vec::new()
    }

    fn label(&self, row: usize) -> Option<String> {
        Some(self.session.command(row)?.action.label())
    }

    fn enabled(&self, row: usize) -> bool {
        self.session.enabled(row)
    }

    fn selected(&self, _: usize) -> bool {
        false
    }

    fn multiple(&self) -> bool {
        false
    }

    fn cursor(&self) -> Option<usize> {
        self.session.cursor.get()
    }

    fn set_cursor(&mut self, row: usize) {
        self.session.cursor.set(Some(row));
    }

    fn choose(&mut self, _: usize, _: bool, _: bool) {}

    fn activate(&mut self, row: usize) {
        let index = self.session.shown.borrow().get(row).copied();
        self.session.chosen.set(index);
    }

    fn has_views(&self) -> bool {
        false
    }

    fn retry(&self) -> Retry {
        Rc::new(|| {})
    }

    fn mark(&self, text: &str) -> Option<Range<usize>> {
        crate::fold::find(text, self.query.as_deref()?)
    }

    fn lead(&self, theme: &Theme) -> f64 {
        let commands = &self.session.shared.commands;
        let any = commands
            .iter()
            .any(|c| c.action.icon_text().is_some() || c.action.vector_icon().is_some());
        if any {
            f64::from(theme.metrics.icon_size + 2. * theme.metrics.gap_label)
        } else {
            0.
        }
    }

    fn trail(&self, cx: &TreeLayoutCx<'_>, row: usize) -> f64 {
        let Some(command) = self.session.command(row) else {
            return 0.;
        };
        let theme = cx.theme();
        let text = self.end_text(command);
        if text.is_empty() {
            return 0.;
        }
        let width = chrome::measure(cx, &text, Self::end_style(theme)).width;
        let index = self.session.shown.borrow()[row];
        self.ends.borrow_mut().insert(index, (text, width));
        width + f64::from(theme.metrics.gap_label) * 4.
    }

    fn adorn(&self, cx: &mut PaintCx<'_>, row: usize, rect: Rect, enabled: bool) {
        let Some(command) = self.session.command(row) else {
            return;
        };
        let theme = *cx.theme();
        let (colors, padding) = (theme.colors, f64::from(theme.row.padding_x));
        let ink = if enabled {
            colors.muted
        } else {
            colors.disabled_text
        };
        let side = f64::from(theme.metrics.icon_size);
        let square = Rect::from_origin_size(
            Point::new(rect.x0 + padding, rect.center().y - side * 0.5),
            Size::new(side, side),
        );
        let icon = command.action.vector_icon().map(ItemIcon::Vector);
        let text = || command.action.icon_text().map(TextSource::Static);
        if let Some(icon) = icon.or_else(|| text().map(ItemIcon::Text)) {
            icon.paint(cx, square, ink);
        }
        let index = self.session.shown.borrow()[row];
        if let Some((text, width)) = self.ends.borrow().get(&index) {
            let x = rect.x1 - padding - width;
            let style = Self::end_style(&theme);
            chrome::text(cx, text.clone(), x, rect.center().y, style, ink);
        }
    }

    #[cfg(feature = "a11y")]
    fn keys(&self, row: usize) -> Option<String> {
        self.keys_of(self.session.command(row)?)
    }
}

/// Sits where the palette was declared and opens it.
struct Host {
    shared: Rc<Shared>,
    open: Binding<bool>,
    alive: RwSignal<()>,
    cached_open: bool,
    handle: Option<PopupHandle>,
}

impl Widget for Host {
    fn is_collapsed(&self) -> bool {
        true
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.open.get());
        let changed = next != self.cached_open;
        self.cached_open = next;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if !self.cached_open {
            tree.close_popup_for(self_id);
            return false;
        }
        if self.handle.is_some_and(|h| tree.is_popup_open(h)) {
            return false;
        }
        let (shared, open, alive) = (self.shared.clone(), self.open.clone(), self.alive);
        // Filled in by the view as it is built, and read when it closes.
        let session: Rc<RefCell<Option<Rc<Session>>>> = Rc::default();
        let content = Content {
            open: open.clone(),
            alive,
            shared: shared.clone(),
            session: session.clone(),
        };
        let options = PopupOptions::new()
            .modal()
            .fill_window()
            .focus(PopupFocus::MoveInside)
            .on_close(move |reason| {
                if alive.is_alive() && open.get() {
                    open.set(false);
                }
                // Run now that focus is back, so the command acts where the user was.
                let chosen = session.borrow().as_ref().and_then(|s| s.chosen.take());
                if let Some(index) = chosen.filter(|_| reason == CloseReason::Chosen)
                    && shared.commands[index].action.invoke()
                {
                    shared.ran(index);
                }
            });
        self.handle = Some(tree.show_popup(Some(self_id), Point::ORIGIN, options, content));
        true
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::ZERO)
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

struct Content {
    open: Binding<bool>,
    alive: RwSignal<()>,
    shared: Rc<Shared>,
    session: Rc<RefCell<Option<Rc<Session>>>>,
}

fn localized(tree: &UiTree, message: Message) -> String {
    match tree.language_tag() {
        Some(_) => tree.localization().message(message).to_owned(),
        None => String::new(),
    }
}

impl View for Content {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            crate::dialog::close_with_content(self.open, self.alive);
            let query = signal(String::new());
            let session = Rc::new(Session {
                shared: self.shared,
                query,
                shown: RefCell::default(),
                cursor: Cell::new(None),
                moved: signal(0),
                chosen: Cell::new(None),
                scroll: scroll_handle(),
            });
            *self.session.borrow_mut() = Some(session.clone());
            let field = tree.insert_widget(
                SearchBox {
                    editor: search::editor(query),
                    session: session.clone(),
                    placeholder: localized(tree, Message::SearchCommands),
                    text: Rect::ZERO,
                },
                Default::default(),
            );
            let mut picker = Picker::new(MAX_ROWS);
            picker.space = false;
            let style = PaneStyle {
                picker: Some(picker),
                bare: true,
                ..PaneStyle::default()
            };
            let empty = localized(tree, Message::NoCommands);
            let views = StatusViews {
                empty: Some(Rc::new(move || {
                    use sagui_core::tree::ViewExt;
                    crate::label::label(empty.clone()).caption().boxed()
                })),
                loading: None,
                failed: None,
            };
            let names = tree
                .language_tag()
                .map(|_| key_names(tree.localization()))
                .unwrap_or_default();
            let scroll = session.scroll;
            let model = Model {
                session,
                query: None,
                names,
                ends: RefCell::default(),
            };
            let list = ListPane::insert(tree, Box::new(model), style, views, Some(scroll));
            let title = localized(tree, Message::CommandPalette);
            tree.insert_widget(
                Surface {
                    title,
                    panel: Rect::ZERO,
                    field: 0.,
                },
                [field, list].into_iter().collect(),
            )
        })
    }
}

/// The search box, which keeps the focus and moves the highlight of the list.
struct SearchBox {
    session: Rc<Session>,
    editor: Box<dyn Editor>,
    placeholder: String,
    text: Rect,
}

impl Widget for SearchBox {
    fn debug_name(&self) -> &'static str {
        "CommandSearch"
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.placeholder = localization.message(Message::SearchCommands).to_owned();
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.editor.update_reactive()
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        self.editor.tick(now)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let height = f64::from(cx.theme().input.height);
        constraints.constrain(Size::new(constraints.max.width, height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let input = cx.theme().input;
        let x = f64::from(input.padding_x);
        let line = f64::from(cx.theme().typography.body.line_height);
        let y = ((bounds.height() - line) * 0.5).max(0.);
        self.text = bounds - Insets::new(x, y, x, y);
        self.editor.layout(cx, self.text);
    }

    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::selection(self.editor.selection_ends(self.text))
    }

    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        self.editor.input_state()
    }

    fn ime_cursor_area(&self, _: Rect) -> Option<Rect> {
        Some(self.editor.caret(self.text))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        chrome::field(cx, bounds, state, false);
        self.editor.paint(cx, self.text, state, &self.placeholder);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        if let Event::KeyDown { key, modifiers } = *event {
            let by = match key {
                Key::Up => Some(-1),
                Key::Down => Some(1),
                Key::PageUp => Some(-(MAX_ROWS as isize)),
                Key::PageDown => Some(MAX_ROWS as isize),
                _ => None,
            };
            if let Some(by) = by.filter(|_| modifiers.is_empty()) {
                if let Some(row) = self.session.step(by)
                    && let Some(command) = self.session.command(row)
                {
                    cx.announce(command.action.label());
                }
                return Propagation::Stop;
            }
            if key == Key::Enter {
                let row = self.session.cursor.get();
                if let Some(row) = row.filter(|&row| self.session.enabled(row)) {
                    let index = self.session.shown.borrow()[row];
                    self.session.chosen.set(Some(index));
                    cx.choose_popup();
                }
                return Propagation::Stop;
            }
        }
        self.editor.event(cx, event, self.text, state)
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::SearchInput);
        node.set_label(self.placeholder.clone());
        node.set_value(self.session.query.get_untracked());
        node.add_action(Action::SetValue);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        _: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _: NodeFlags,
    ) {
        use sagui_core::accesskit::{Action, ActionData};
        if request.action == Action::SetValue
            && let Some(ActionData::Value(value)) = &request.data
        {
            self.session.query.set(value.to_string());
        }
    }
}

/// Width of the list under a search box `field` wide: the floating padding it
/// insets its rows by on each side, and the half unit past the box that
/// `ListPane` keeps for the thumb.
fn list_width(theme: &Theme, field: f64) -> f64 {
    field + 2. * f64::from(theme.floating.padding) + 0.5 * f64::from(theme.metrics.gap_label)
}

/// Fills the window: the palette near its top, and a press beside it closes it.
struct Surface {
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    title: String,
    panel: Rect,
    /// Height of the search box.
    field: f64,
}

impl Widget for Surface {
    fn localization_changed(&mut self, localization: &Localization) {
        self.title = localization.message(Message::CommandPalette).to_owned();
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let window = constraints.max;
        let theme = *cx.theme();
        let edge = f64::from(theme.floating.padding) * 2.;
        let control = f64::from(theme.metrics.control_height);
        let width = (control * 17.).min((window.width - 2. * edge).max(0.));
        let top = (control * 2.).min((window.height * 0.15).max(edge));
        let inner = (width - 2. * edge).max(0.);
        let field = cx.measure_child(
            children[0],
            BoxConstraints::loose(Size::new(inner, window.height)),
        );
        let room = (window.height - top - field.height - 3. * edge).max(0.);
        let across = list_width(&theme, inner);
        let list = cx.measure_child(
            children[1],
            BoxConstraints::new(Size::new(across, 0.), Size::new(across, room)),
        );
        self.field = field.height;
        self.panel = Rect::from_origin_size(
            Point::new(((window.width - width) * 0.5).max(0.), top),
            // The list pads itself by half the edge: the other half is here.
            Size::new(width, edge * 1.5 + field.height + list.height),
        );
        window
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let edge = f64::from(theme.floating.padding) * 2.;
        let panel = self.panel + bounds.origin().to_vec2();
        let field = Rect::new(
            panel.x0 + edge,
            panel.y0 + edge,
            panel.x1 - edge,
            panel.y0 + edge + self.field,
        );
        cx.arrange_child(children[0], field);
        // The list insets its rows by the floating padding, to line up with
        // the search box.
        let padding = f64::from(theme.floating.padding);
        let left = field.x0 - padding;
        let list = Rect::new(
            left,
            field.y1,
            left + list_width(&theme, field.width()),
            panel.y1 - padding,
        );
        cx.arrange_child(children[1], list);
        // The panel changes size inside bounds that do not.
        cx.request_paint();
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        chrome::floating(cx, self.panel + bounds.origin().to_vec2());
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if !(self.panel + bounds.origin().to_vec2()).contains(pos) => {
                cx.close_popup();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Dialog);
        node.set_label(self.title.clone());
        node.set_modal();
        Some(node)
    }
}
