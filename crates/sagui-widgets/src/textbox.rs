use crate::adornment::{Adornments, ButtonFace, FieldButton, Slots, adornment_methods};
use crate::chrome::Restyle;
use crate::label::{IntoTextSource, TextSource};
use crate::mask::Mask;
use crate::text_edit::Refocus;
use crate::text_edit::{SingleLineEditor, TextEffect, TextLink};
use crate::text_handle::TextHandle;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Rect, Size};
use sagui_core::held::RcFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::TextInputState;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TextInputKind, TreeLayoutCx, UiTree, View,
    Widget,
};
use std::cell::Cell;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

/// The list of suggestions under a text input. Only `.suggestions(..)` links
/// one, see `select::suggest`.
pub(crate) trait Suggest {
    /// The user changed the text.
    fn edited(&mut self, cx: &mut Cx<'_>, text: &str);
    /// Shows the list, if it is closed and has something. Returns whether it did.
    fn open(&mut self, cx: &mut Cx<'_>, text: &str) -> bool;
    fn close(&mut self, cx: &mut Cx<'_>);
    /// The suggestion the user took since the last call. Tracked.
    fn take(&mut self) -> Option<String>;
    /// Whether the open list has turned out to have nothing to offer. Signals
    /// read here are followed.
    fn outlived(&self) -> bool;
}

pub(crate) type SuggestFactory = Box<dyn FnOnce() -> Box<dyn Suggest>>;

/// What the text and password inputs have in common.
pub(crate) struct FieldSetup {
    pub text: Binding<String>,
    pub placeholder: TextSource,
    pub placeholder_key: Option<Message>,
    pub font_size: Option<f64>,
    pub width: ReactiveProp<f64>,
    pub around: Adornments,
    pub read_only: ReactiveProp<bool>,
    pub max_length: Option<usize>,
    pub show_count: bool,
    pub accept: Option<RcFn<dyn Fn(char) -> bool>>,
    pub suggestions: Option<SuggestFactory>,
    pub link: Option<Box<dyn TextLink>>,
    pub style: InputRestyle,
}

/// What a text box, a text area or a number field paints behind its text, for
/// their `.style(...)`.
///
/// Each call gets the style that the theme gives for the state and returns the
/// one to paint. Later releases may add fields, so write a style from the given
/// one, with `..s`:
/// `InputStyle { radius: 0.0, ..s }`.
#[derive(Clone, Copy, Debug)]
pub struct InputStyle {
    /// Fill of the field.
    pub background: Color,
    /// The line around it.
    pub border: Color,
    pub radius: f64,
}

type Custom = dyn Fn(InputStyle, &Theme, NodeFlags, bool) -> InputStyle;
pub(crate) type InputRestyle = Restyle<Custom>;

pub(crate) fn restyle(
    f: impl Fn(InputStyle, &Theme, NodeFlags) -> InputStyle + 'static,
) -> InputRestyle {
    Some(Rc::new(Box::new(
        move |style: InputStyle, theme: &Theme, state: NodeFlags, invalid: bool| {
            let mut own = f(style, theme, state);
            own.radius = own.radius.max(0.0);
            if state.contains(NodeFlags::DISABLED) {
                InputStyle {
                    radius: own.radius,
                    ..style
                }
            } else {
                // A field that is wrong keeps the line that says so.
                if invalid {
                    own.border = style.border;
                }
                own
            }
        },
    )))
}

/// `.style(...)`, on a type whose `$field` is an [`InputRestyle`].
macro_rules! input_style_method {
    ($($field:ident).+) => {
        /// Adjusts the colours and corner of the field. `f` receives the style
        /// the theme gives for the state and returns the one to paint. The focus
        /// ring stays, a disabled field keeps the disabled colours, and a wrong
        /// value keeps the line that says so.
        pub fn style(
            mut self,
            f: impl Fn(
                crate::textbox::InputStyle,
                &sagui_core::style::Theme,
                sagui_core::tree::NodeFlags,
            ) -> crate::textbox::InputStyle
            + 'static,
        ) -> Self {
            self.$($field).+ = crate::textbox::restyle(f);
            self
        }
    };
}
pub(crate) use input_style_method;

/// The default width of a text field; `.width(..)` overrides it.
const WIDTH: f64 = 240.0;

impl FieldSetup {
    pub fn new(text: impl Bind<String>) -> Self {
        Self {
            text: text.bind(),
            placeholder: "".into_text_source(),
            placeholder_key: None,
            font_size: None,
            width: WIDTH.into_reactive(),
            around: Adornments::default(),
            read_only: false.into_reactive(),
            max_length: None,
            show_count: false,
            accept: None,
            suggestions: None,
            link: None,
            style: None,
        }
    }

    pub fn build(
        mut self,
        mut options: crate::form::InputOptions<String>,
        tree: &mut UiTree,
        mask: Option<Mask>,
        clearable: ReactiveProp<bool>,
        secret: Option<char>,
    ) -> NodeId {
        let mut editor = SingleLineEditor::new(self.text.clone(), 0.0, Insets::ZERO);
        editor.mask = secret;
        editor.buf.rules.accept = self.accept.take();
        editor.buf.rules.max_length = self.max_length;
        editor.buf.rules.mask = mask;
        editor.buf.link = self.link.take();
        editor.restyle = self.style.take();
        let invalid = Rc::new(Cell::new(false));
        editor.invalid = Some(invalid.clone());
        options.invalid = Some(invalid);
        if self.show_count {
            let (text, max) = (self.text.clone(), self.max_length);
            let count = move || {
                let length = text.with(|t| t.graphemes(true).count());
                match max {
                    Some(max) => format!("{length}/{max}"),
                    None => length.to_string(),
                }
            };
            options.counter = Some(count.into_text_source());
        }
        let focused = signal(false);
        let revealed = secret.map(|_| signal(false));
        let built_in = if let Some(revealed) = revealed {
            let mut button = FieldButton::new(ButtonFace::Reveal(revealed), move || {
                revealed.update(|v| *v = !*v);
            });
            let refocus = Rc::<Refocus>::default();
            button.refocus = Some(refocus.clone());
            editor.refocus = Some(refocus);
            Some(button)
        } else if matches!(clearable, ReactiveProp::Static(false)) {
            None
        } else {
            let (text, read_only) = (self.text.clone(), self.read_only.clone());
            let replace = editor.buf.replacer();
            Some(
                FieldButton::new(ButtonFace::Clear, move || replace("")).shown_when(move || {
                    clearable.eval() && !read_only.eval() && text.with(|t| !t.is_empty())
                }),
            )
        };
        let (children, slots) = self.around.build(tree, focused, built_in);
        let placeholder = match self.placeholder_key {
            Some(key) => tree.localization().message(key).to_owned(),
            None => String::new(),
        };
        let widget = TextBoxWidget {
            editor,
            suggest: self.suggestions.take().map(|make| make()),
            close_list: false,
            placeholder_source: self.placeholder,
            placeholder,
            placeholder_key: self.placeholder_key,
            font_size: self.font_size,
            width_prop: self.width,
            width: WIDTH,
            read_only_prop: self.read_only,
            slots,
            focused,
            secret: secret.zip(revealed).map(|(mask, revealed)| Secret {
                mask,
                revealed,
                shown: false,
                redact: false,
            }),
            layout_changed: false,
            asked: None,
            over_child: false,
            disabled: false,
        };
        let refocus = widget.editor.refocus.clone();
        let id = options.insert_with_children(tree, self.text, widget, children);
        if let Some(refocus) = refocus {
            refocus.editor.set(id);
        }
        id
    }
}

/// Builder methods shared by the text and password inputs, over `self.field`.
macro_rules! text_field_methods {
    () => {
        /// A hint shown while the field is empty.
        #[inline(never)]
        pub fn placeholder(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.field.placeholder = text.into_text_source();
            self.field.placeholder_key = None;
            self
        }

        /// The text size in DIP. The default is the body size of the theme.
        #[inline(never)]
        pub fn font_size(mut self, size: impl Into<f64>) -> Self {
            self.field.font_size = Some(size.into());
            self
        }

        /// The default is 240 DIP.
        #[inline(never)]
        pub fn width(mut self, width: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.field.width = width.into_reactive();
            self.hug_width()
        }

        /// The text can be focused, selected and copied, but not changed.
        #[inline(never)]
        pub fn read_only(
            mut self,
            read_only: impl sagui_core::reactive::IntoReactive<bool>,
        ) -> Self {
            self.field.read_only = read_only.into_reactive();
            self
        }

        /// The longest text that can be typed or pasted, counted in grapheme
        /// clusters (what a user sees as one character). Longer text written by
        /// the application is shown whole.
        #[inline(never)]
        pub fn max_length(mut self, max: usize) -> Self {
            self.field.max_length = Some(max);
            self
        }

        /// Shows the number of characters under the field, with the limit of
        /// [`max_length`](Self::max_length) if there is one.
        #[inline(never)]
        pub fn show_count(mut self) -> Self {
            self.field.show_count = true;
            self
        }

        /// Drops typed and pasted characters for which `accept` returns false.
        /// Text composed with an input method appears only once committed.
        #[inline(never)]
        pub fn accept(mut self, accept: impl Fn(char) -> bool + 'static) -> Self {
            self.field.accept = Some(sagui_core::held::RcFn::new(std::rc::Rc::new(accept)));
            self
        }
    };
}
pub(crate) use text_field_methods;

pub struct TextBox {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<String>,
    field: FieldSetup,
    clearable: ReactiveProp<bool>,
    mask: Option<String>,
}

/// Creates a single-line editable `TextBox` with caret, selection, undo/redo, clear button,
/// validation error display, and clipboard support.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn text_box(text: impl Bind<String>) -> TextBox {
    TextBox {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        field: FieldSetup::new(text),
        clearable: false.into_reactive(),
        mask: None,
    }
}

impl TextBox {
    common_modifiers!();
    common_height!();
    common_size!();
    text_field_methods!();
    input_style_method!(field.style);

    /// Sets placeholder text that follows the tree's active locale.
    #[inline(never)]
    pub fn localized_placeholder(mut self, message: Message) -> Self {
        self.field.placeholder_key = Some(message);
        self
    }

    /// Offers the items of `source` while the user types: a `Vec` signal or
    /// memo, or a [`remote`](crate::remote) loader, as for
    /// [`select_of`](crate::select_of). The text stays free.
    ///
    /// Local items that have every word of the text are listed, in any order,
    /// ignoring case and accents;
    /// a remote source gets the text in its query. Nothing is highlighted until
    /// an arrow key is pressed, so Enter still submits. Enter or a click takes
    /// a suggestion, Escape closes the list and keeps the text, Tab moves on.
    /// Down opens a closed list. The items' labels must be unique.
    ///
    /// A remote source is asked once something is typed and typing pauses, and
    /// for empty text only when Down opens the list. Reopening for the same
    /// text shows what was loaded. [`preload`](crate::Remote::preload) asks at
    /// mount instead.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::text_box;
    /// let city = signal(String::new());
    /// let view = text_box(city).suggestions(signal(vec!["Porto", "Recife"]));
    /// ```
    #[inline(never)]
    pub fn suggestions<T: crate::Choice>(
        mut self,
        source: impl crate::IntoSource<T> + 'static,
    ) -> Self {
        self.field.suggestions = Some(crate::select::suggest::factory(source));
        self
    }

    /// Attaches a [`TextHandle`]: the selection, edits and scrolling, from the
    /// application.
    #[inline(never)]
    pub fn text_handle(mut self, handle: TextHandle) -> Self {
        self.field.link = Some(handle.link());
        self
    }

    /// Shows a button that empties the field.
    #[inline(never)]
    pub fn clearable(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.clearable = enabled.into_reactive();
        self
    }

    /// Types into a fixed format: `0` is a digit, `A` a letter, `*` either, and
    /// any other character is shown as it is. The bound value holds only what was
    /// entered, without those literals, so validation sees incomplete input as a
    /// short value. The caret skips literals; pasted text may include them or not.
    /// Characters of a value written by the application that do not fit are not
    /// shown.
    ///
    /// ```ignore
    /// text_input(cpf).mask("000.000.000-00")
    ///     .validate(|v| if v.len() == 11 { Ok(()) } else { Err("Incomplete") })
    /// ```
    #[inline(never)]
    pub fn mask(mut self, pattern: impl Into<String>) -> Self {
        self.mask = Some(pattern.into());
        self
    }
}

impl TextBox {
    crate::form::input_methods!(String);
    crate::form::string_methods!();
    adornment_methods!(field.around);
}

impl View for TextBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let mask = self.mask.as_deref().map(Mask::new);
        let Self {
            field,
            options,
            clearable,
            ..
        } = self;
        let id = if field.suggestions.is_some() {
            // Its engine lives as long as the input.
            tree.mount(move |tree| field.build(options, tree, mask, clearable, None))
        } else {
            field.build(options, tree, mask, clearable, None)
        };
        modifiers.apply(tree, id)
    }
}

struct Secret {
    mask: char,
    revealed: RwSignal<bool>,
    shown: bool,
    redact: bool,
}

struct TextBoxWidget {
    editor: SingleLineEditor,
    suggest: Option<Box<dyn Suggest>>,
    /// The open list is to close, which takes an event to do.
    close_list: bool,
    placeholder_source: TextSource,
    placeholder: String,
    placeholder_key: Option<Message>,
    font_size: Option<f64>,
    width_prop: ReactiveProp<f64>,
    width: f64,
    read_only_prop: ReactiveProp<bool>,
    slots: Slots,
    focused: RwSignal<bool>,
    /// A password field.
    secret: Option<Secret>,
    layout_changed: bool,
    /// What the handle asked to see, carried out at the next layout.
    asked: Option<TextEffect>,
    /// The pointer is over a child outside of the text.
    over_child: bool,
    disabled: bool,
}

impl TextBoxWidget {
    fn apply_secret(&mut self) {
        if let Some(secret) = &self.secret {
            self.editor.mask = (secret.redact || !secret.shown).then_some(secret.mask);
        }
    }

    #[cfg(feature = "a11y")]
    fn replace_all(&mut self, cx: &mut Cx<'_>, bounds: Rect, text: &str) {
        if !self.editor.read_only {
            let outcome = self.editor.buf.replace_all(text);
            self.editor.finish(cx, bounds, outcome);
        }
    }
}

impl Widget for TextBoxWidget {
    fn set_sensitive_redaction(&mut self, enabled: bool) {
        if let Some(secret) = &mut self.secret {
            secret.redact = enabled;
        }
        self.apply_secret();
    }
    fn debug_name(&self) -> &'static str {
        if self.secret.is_some() {
            "PasswordBoxWidget"
        } else {
            "TextBoxWidget"
        }
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        if let Some(key) = self.placeholder_key {
            localization.message(key).clone_into(&mut self.placeholder);
        }
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(if self.over_child {
            CursorType::Default
        } else {
            CursorType::Text
        })
    }

    fn has_pending_change(&self) -> bool {
        self.close_list
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let mut picked = FxHashSet::default();
        if let Some(suggest) = &mut self.suggest {
            let ((text, outlived), read) =
                reactive::track_reads(|| (suggest.take(), suggest.outlived()));
            picked = read;
            self.close_list = outlived;
            // As if typed: it can be undone and counts as the user's change.
            if let Some(text) = text.filter(|_| !self.editor.read_only) {
                (self.editor.buf.replacer())(&text);
            }
        }
        let (text_changed, mut deps) = self.editor.update_reactive();
        deps.extend(picked);
        let (prop_changed, pdeps) = reactive::track_reads(|| {
            let mut any = false;
            if self.placeholder_key.is_none() {
                let next = self.placeholder_source.eval();
                if next != self.placeholder {
                    self.placeholder = next;
                    any = true;
                }
            }
            let width = self.width_prop.update(&mut self.width);
            let read_only = self.read_only_prop.update(&mut self.editor.read_only);
            let mut revealed = false;
            if let Some(secret) = &mut self.secret {
                let next = secret.revealed.get();
                revealed = std::mem::replace(&mut secret.shown, next) != next;
            }
            self.layout_changed = text_changed || width || revealed;
            any || width || read_only || revealed
        });
        self.apply_secret();
        deps.extend(pdeps);
        // After the properties, so that the handle sees whether the field is read-only now.
        // The handle acts for the user, who cannot edit a disabled field.
        let mut policy = self.editor.policy();
        policy.editable &= !self.disabled;
        let (effect, handle_deps) = self.editor.buf.run_link(policy);
        deps.extend(handle_deps);
        if effect.changed {
            self.layout_changed = true;
            self.asked = Some(effect);
        }
        (text_changed || prop_changed || effect.changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let input = theme.input;
        let body = f64::from(theme.typography.body.size);
        let (x, y) = (f64::from(input.padding_x), f64::from(input.padding_y));
        self.editor.padding = Insets::new(x, y, x, y);
        let font_size = self.font_size.unwrap_or(body);
        self.editor.font_size = font_size;
        self.editor.measure(|s| cx.measure_text(s, font_size));
        let w = self.width.min(constraints.max.width);
        let h =
            (self.editor.line_height + self.editor.padding.y_value()).max(f64::from(input.height));
        (self.editor.left_reserve, self.editor.right_reserve) =
            self.slots.measure(cx, children, Size::new(w, h));
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.slots.arrange(cx, children, bounds, 0.0);
        self.editor.arrange(bounds);
        if let Some(effect) = self.asked.take() {
            self.editor.scroll_as_asked(effect, bounds);
        }
    }

    fn child_clip(&self, bounds: Rect, _: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(bounds))
    }

    fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        let editable = !self.editor.read_only && !disabled;
        self.editor.buf.publish_link(editable);
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        let result = self.editor.tick(now);
        self.editor
            .buf
            .publish_link(!self.editor.read_only && !self.disabled);
        result
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        (!self.editor.read_only).then(|| self.editor.caret_rect(bounds))
    }

    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::selection(self.editor.selection_ends(bounds))
    }

    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        // A password is not handed to the keyboard.
        self.editor.input_state().filter(|_| self.secret.is_none())
    }

    fn text_input_kind(&self) -> TextInputKind {
        if self.secret.is_some() {
            TextInputKind::Password
        } else {
            TextInputKind::Text
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        self.editor.paint(cx, bounds, state, &self.placeholder);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if matches!(event, Event::PendingChange) {
            if std::mem::take(&mut self.close_list)
                && let Some(suggest) = &mut self.suggest
            {
                suggest.close(cx);
            }
            return Propagation::Stop;
        }
        match *event {
            Event::FocusGained => {
                self.focused.set_if_changed(true);
            }
            Event::FocusLost => {
                self.focused.set_if_changed(false);
            }
            Event::PointerMove { pos, .. } => {
                let over = pos.x < bounds.x0 + self.editor.left_reserve
                    || pos.x > bounds.x1 - self.editor.right_reserve;
                self.over_child = over && !self.editor.buf.is_dragging();
            }
            _ => {}
        }
        let Some(suggest) = &mut self.suggest else {
            return self.editor.handle_event(cx, event, bounds, state);
        };
        let before = self.editor.buf.cached_text.clone();
        let result = self.editor.handle_event(cx, event, bounds, state);
        let text = &self.editor.buf.cached_text;
        match *event {
            Event::FocusLost => suggest.close(cx),
            // An open list takes Enter itself once a row is highlighted.
            Event::KeyDown {
                key: Key::Enter, ..
            } => suggest.close(cx),
            Event::KeyDown { key: Key::Down, .. } if !self.editor.read_only => {
                if suggest.open(cx, text) {
                    return Propagation::Stop;
                }
            }
            _ if *text != before => suggest.edited(cx, text),
            _ => {}
        }
        result
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(if self.secret.is_some() {
            Role::PasswordInput
        } else {
            Role::TextInput
        });
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        if self.suggest.is_some() {
            node.set_has_popup(sagui_core::accesskit::HasPopup::Listbox);
        }
        if self.secret.is_none() {
            node.set_value(self.editor.display_text());
        }
        if self.editor.read_only {
            node.set_read_only();
        } else {
            node.add_action(Action::SetValue);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        bounds: Rect,
        state: NodeFlags,
    ) {
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        if req.action == sagui_core::accesskit::Action::SetValue
            && let Some(sagui_core::accesskit::ActionData::Value(val)) = &req.data
        {
            self.replace_all(cx, bounds, val);
            // An open list would be about other text.
            if let Some(suggest) = &mut self.suggest {
                suggest.close(cx);
            }
        }
    }
}
