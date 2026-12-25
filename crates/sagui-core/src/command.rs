//! Declarative command routing, standard commands, and multi-key chord [`InputMap`]
//! (equivalent to MewUI's `Commands/` and `Input/InputMap` + `KeySequence`).

use crate::event::{Key, Modifiers};
use crate::render::Icon;
use rustc_hash::FxHashMap;
use std::borrow::Cow;

/// Identifier for a routed application command.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CommandId(pub Cow<'static, str>);

impl CommandId {
    pub const fn from_static(id: &'static str) -> Self {
        Self(Cow::Borrowed(id))
    }

    pub fn new(id: impl Into<String>) -> Self {
        Self(Cow::Owned(id.into()))
    }
}

/// Built-in standard desktop command IDs (equivalent to MewUI's `StandardCommands`).
pub struct StandardCommands;

impl StandardCommands {
    pub const NEW: CommandId = CommandId::from_static("app.new");
    pub const OPEN: CommandId = CommandId::from_static("app.open");
    pub const SAVE: CommandId = CommandId::from_static("app.save");
    pub const CLOSE: CommandId = CommandId::from_static("app.close");
    pub const CUT: CommandId = CommandId::from_static("edit.cut");
    pub const COPY: CommandId = CommandId::from_static("edit.copy");
    pub const PASTE: CommandId = CommandId::from_static("edit.paste");
    pub const UNDO: CommandId = CommandId::from_static("edit.undo");
    pub const REDO: CommandId = CommandId::from_static("edit.redo");
    pub const SELECT_ALL: CommandId = CommandId::from_static("edit.select_all");
    pub const DELETE: CommandId = CommandId::from_static("edit.delete");
    pub const FIND: CommandId = CommandId::from_static("edit.find");
    pub const REFRESH: CommandId = CommandId::from_static("view.refresh");
}

/// Single key press + modifiers pair (e.g., `Ctrl+S`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyChord {
    pub const fn new(key: Key, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }

    /// `key` with Control, on a Mac too: there Cmd is [`Modifiers::META`], for
    /// [`new`](Self::new).
    pub const fn ctrl(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers::CTRL,
        }
    }
}

/// Ordered sequence of one or more [`KeyChord`]s (e.g., `Ctrl+K, Ctrl+C`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeySequence(pub Vec<KeyChord>);

impl KeySequence {
    pub fn single(chord: KeyChord) -> Self {
        Self(vec![chord])
    }

    pub fn chord(chords: impl Into<Vec<KeyChord>>) -> Self {
        Self(chords.into())
    }
}

/// Result of feeding a key event into [`InputMap`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputMapMatch {
    None,
    /// Prefix of a multi-key chord matched; waiting for the next key.
    Pending,
    /// Full sequence matched a command.
    Matched(CommandId),
}

/// Maps [`KeySequence`]s to [`CommandId`]s and tracks in-progress multi-key chords.
#[derive(Default)]
pub struct InputMap {
    bindings: Vec<(KeySequence, CommandId)>,
    pending: Vec<KeyChord>,
}

impl InputMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bind(&mut self, sequence: KeySequence, command: CommandId) {
        self.bindings.push((sequence, command));
    }

    pub fn clear_pending(&mut self) {
        self.pending.clear();
    }

    pub fn feed(&mut self, chord: KeyChord) -> InputMapMatch {
        self.pending.push(chord);

        // Exact match?
        if let Some((_, cmd)) = self.bindings.iter().find(|(seq, _)| seq.0 == self.pending) {
            let matched = cmd.clone();
            self.pending.clear();
            return InputMapMatch::Matched(matched);
        }

        // Prefix match?
        let is_prefix = self
            .bindings
            .iter()
            .any(|(seq, _)| seq.0.len() > self.pending.len() && seq.0.starts_with(&self.pending));
        if is_prefix {
            return InputMapMatch::Pending;
        }

        // Retry with just the latest chord if previous chord didn't complete.
        self.pending.clear();
        if let Some((_, cmd)) = self
            .bindings
            .iter()
            .find(|(seq, _)| seq.0.len() == 1 && seq.0[0] == chord)
        {
            return InputMapMatch::Matched(cmd.clone());
        }
        InputMapMatch::None
    }
}

/// Command handler registration with `can_execute` guard and `execute` callback.
struct CommandHandler {
    can_execute: Box<dyn Fn() -> bool>,
    execute: Box<dyn FnMut()>,
}

/// Routes [`CommandId`] invocations to registered handlers (equivalent to MewUI's `CommandRouter`).
#[derive(Default)]
pub struct CommandRouter {
    handlers: FxHashMap<CommandId, CommandHandler>,
}

impl CommandRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        id: CommandId,
        can_execute: impl Fn() -> bool + 'static,
        execute: impl FnMut() + 'static,
    ) {
        self.handlers.insert(
            id,
            CommandHandler {
                can_execute: Box::new(can_execute),
                execute: Box::new(execute),
            },
        );
    }

    pub fn can_execute(&self, id: &CommandId) -> bool {
        self.handlers.get(id).is_some_and(|h| (h.can_execute)())
    }

    pub fn execute(&mut self, id: &CommandId) -> bool {
        let Some(h) = self.handlers.get_mut(id) else {
            return false;
        };
        if !(h.can_execute)() {
            return false;
        }
        (h.execute)();
        true
    }
}

/// What [`UiAction::icon`] accepts: a short text such as an emoji, or a vector
/// [`Icon`].
#[non_exhaustive]
pub enum ActionIcon {
    /// A short text drawn in the icon's place, such as an emoji or a letter.
    Text(String),
    /// A vector icon, drawn in the colour of the control it is on.
    Vector(Icon),
}
impl From<&str> for ActionIcon {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}
impl From<String> for ActionIcon {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}
impl From<&String> for ActionIcon {
    fn from(text: &String) -> Self {
        Self::Text(text.clone())
    }
}
impl From<char> for ActionIcon {
    fn from(text: char) -> Self {
        Self::Text(text.into())
    }
}
impl From<Cow<'_, str>> for ActionIcon {
    fn from(text: Cow<'_, str>) -> Self {
        Self::Text(text.into_owned())
    }
}
impl From<Icon> for ActionIcon {
    fn from(icon: Icon) -> Self {
        Self::Vector(icon)
    }
}

/// A shared, UI-local command. Create it in the owning view builder.
#[derive(Clone, Copy)]
pub struct UiAction(crate::reactive::RwSignal<ActionSpec>);
impl std::fmt::Debug for UiAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiAction").finish_non_exhaustive()
    }
}

struct ActionSpec {
    label: crate::reactive::ReactiveProp<String>,
    enabled: crate::reactive::ReactiveProp<bool>,
    handler: Option<std::rc::Rc<std::cell::RefCell<dyn FnMut()>>>,
    shortcut: Option<KeyChord>,
    icon: Option<ActionIcon>,
    keywords: Option<crate::reactive::ReactiveProp<String>>,
}
/// A command of the application with its label, such as "Save", written once
/// and given to `button`, `menu_item` and the command palette. It
/// is enabled and does nothing until [`run`](UiAction::run) gives it something
/// to do.
///
/// ```ignore
/// let save = action("Save")
///     .shortcut(KeyChord::ctrl(Key::Char('s')))
///     .run(move || store.save());
/// ```
pub fn action(label: impl crate::reactive::IntoReactive<String>) -> UiAction {
    UiAction(crate::reactive::signal(ActionSpec {
        label: label.into_reactive(),
        enabled: crate::reactive::ReactiveProp::Static(true),
        handler: None,
        shortcut: None,
        icon: None,
        keywords: None,
    }))
}
impl UiAction {
    /// Whether it can be used, as a value or a signal. Buttons and menu items of
    /// a disabled action are disabled, and its shortcut does nothing. Default:
    /// true.
    pub fn enabled(self, value: impl crate::reactive::IntoReactive<bool>) -> Self {
        self.0.update(|a| a.enabled = value.into_reactive());
        self
    }
    /// The keys that run it. Buttons and menus show them. Default: none. They
    /// work while a `button` made from the action is in the view.
    pub fn shortcut(self, chord: KeyChord) -> Self {
        self.0.update(|a| a.shortcut = Some(chord));
        self
    }
    /// The icon buttons and menus show before the label: a text or a vector
    /// [`Icon`]. The last call wins.
    pub fn icon(self, icon: impl Into<ActionIcon>) -> Self {
        self.0.update(|a| a.icon = Some(icon.into()));
        self
    }
    /// Other words a search finds this action by, separated by spaces, such as
    /// "exit close" for Quit. They are not shown. The last call wins.
    pub fn keywords(self, words: impl crate::reactive::IntoReactive<String>) -> Self {
        self.0.update(|a| a.keywords = Some(words.into_reactive()));
        self
    }
    /// What it does. The last call wins. A handler that invokes its own action
    /// again while running is not entered twice.
    pub fn run(self, handler: impl FnMut() + 'static) -> Self {
        self.0
            .update(|a| a.handler = Some(std::rc::Rc::new(std::cell::RefCell::new(handler))));
        self
    }
    /// The label as it reads now.
    pub fn label(self) -> String {
        self.0.with(|a| a.label.eval())
    }
    /// The words given to [`keywords`](Self::keywords).
    pub fn keyword_text(self) -> Option<String> {
        self.0
            .with(|a| a.keywords.as_ref().map(|words| words.eval()))
    }
    /// The icon given as text, if it is one.
    pub fn icon_text(self) -> Option<String> {
        self.0.with(|a| match &a.icon {
            Some(ActionIcon::Text(text)) => Some(text.clone()),
            _ => None,
        })
    }
    /// The vector icon, if the icon is one.
    pub fn vector_icon(self) -> Option<Icon> {
        self.0.with(|a| match a.icon {
            Some(ActionIcon::Vector(icon)) => Some(icon),
            _ => None,
        })
    }
    pub fn key(self) -> Option<KeyChord> {
        self.0.with(|a| a.shortcut)
    }
    pub fn is_enabled(self) -> bool {
        self.0.is_alive() && self.0.with(|a| a.enabled.eval())
    }
    /// Runs the handler if the action is enabled. Returns whether it ran: false
    /// when disabled, without a handler or already running.
    pub fn invoke(self) -> bool {
        if !self.is_enabled() {
            return false;
        }
        if let Some(callback) = self.0.with(|a| a.handler.clone())
            && let Ok(mut handler) = callback.try_borrow_mut()
        {
            handler();
            true
        } else {
            false
        }
    }
    /// Native tray menus use a snapshot at open. Rebuild via the tray menu builder.
    pub fn tray_item(self) -> crate::platform::TrayMenuItem {
        if self.is_enabled() {
            crate::platform::TrayMenuItem::action(self.label(), move || {
                self.invoke();
            })
        } else {
            crate::platform::TrayMenuItem::disabled(self.label())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn an_action_icon_is_text_or_vector_and_the_last_wins() {
        const DOT: Icon = Icon::from_data(&[0, 120, 120]);
        crate::reactive::ReactiveScope::new().run(|| {
            let a = action("Save").icon("x");
            assert_eq!((a.icon_text(), a.vector_icon()), (Some("x".into()), None));
            let a = a.icon(DOT);
            assert_eq!((a.icon_text(), a.vector_icon()), (None, Some(DOT)));
        });
    }

    #[test]
    fn multi_key_chord_and_command_router() {
        let mut map = InputMap::new();
        map.bind(
            KeySequence::chord([
                KeyChord::ctrl(Key::Char('k')),
                KeyChord::ctrl(Key::Char('c')),
            ]),
            CommandId::from_static("editor.comment"),
        );
        assert_eq!(
            map.feed(KeyChord::ctrl(Key::Char('k'))),
            InputMapMatch::Pending
        );
        assert_eq!(
            map.feed(KeyChord::ctrl(Key::Char('c'))),
            InputMapMatch::Matched(CommandId::from_static("editor.comment"))
        );

        let ran = Rc::new(Cell::new(false));
        let ran2 = ran.clone();
        let mut router = CommandRouter::new();
        router.register(StandardCommands::SAVE, || true, move || ran2.set(true));
        assert!(router.can_execute(&StandardCommands::SAVE));
        assert!(router.execute(&StandardCommands::SAVE));
        assert!(ran.get());
    }
}
