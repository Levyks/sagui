//! Forms collect editable controls mounted inside them. Validation reads bindings
//! directly so submitting and pressing Enter share the same current model.
use crate::{
    button::button,
    label::{IntoTextSource, TextSource, label},
    stack::vstack,
};
use rustc_hash::FxHashSet;
use sagui_core::{
    event::{Event, ImeEvent, Key, Propagation},
    geometry::{BoxConstraints, Point, Rect, RoundedRect, Size},
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    reactive::{self, Binding, IntoReactive, ReactiveProp, RwSignal, ValidationError, signal},
    render::PaintCx,
    tree::{
        CursorType, Cx, Modifiers, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View,
        ViewExt, ViewTuple, Widget,
    },
};
use smallvec::smallvec;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

type Submit = Box<dyn FnMut(&mut Cx<'_>)>;
type Change<T> = Box<dyn FnMut(T, &mut Cx<'_>)>;
/// `Err(None)` is the built-in required rule, worded by the tree's locale.
type Validator<T> = Box<dyn Fn(&T) -> Result<(), Option<String>>>;

struct Registration {
    id: Cell<Option<NodeId>>,
    touched: RwSignal<bool>,
    invalid: Box<dyn Fn() -> bool>,
    dirty: Box<dyn Fn() -> bool>,
    reset: Box<dyn Fn()>,
}

#[derive(Default)]
struct State {
    fields: RefCell<Vec<Weak<Registration>>>,
    submit: RefCell<Weak<RefCell<Option<Submit>>>>,
}

/// Cloneable access to the fields in a mounted form. Mount one form per state.
#[derive(Default, Clone)]
pub struct FormState(Rc<State>);
thread_local! {
    static FORMS:RefCell<Vec<FormState>>=const {RefCell::new(Vec::new())};
}
fn current() -> Option<FormState> {
    FORMS.with(|forms| forms.borrow().last().cloned())
}

impl FormState {
    pub fn new() -> Self {
        Self::default()
    }
    fn fields(&self) -> Vec<Rc<Registration>> {
        let mut fields = self.0.fields.borrow_mut();
        fields.retain(|f| f.strong_count() > 0);
        fields.iter().filter_map(Weak::upgrade).collect()
    }
    /// True if a mounted field differs from its initial value.
    pub fn dirty(&self) -> bool {
        self.fields().iter().any(|f| (f.dirty)())
    }
    /// True after a field loses focus, is edited or validation is requested.
    pub fn touched(&self) -> bool {
        self.fields().iter().any(|f| f.touched.get())
    }
    /// Checks every mounted field. Submission ignores hidden and disabled fields.
    pub fn is_valid(&self) -> bool {
        self.fields().iter().all(|f| !(f.invalid)())
    }
    pub fn reset(&self) {
        reactive::batch(|| {
            for field in self.fields() {
                (field.reset)();
                field.touched.set_if_changed(false);
            }
        });
    }
    /// Validate interactive fields in declaration order. On failure, focus the
    /// first invalid input, display all errors and skip the submit callback.
    pub fn submit(&self, cx: &mut Cx<'_>) -> bool {
        let mut first = None;
        for field in self.fields() {
            if let Some(id) = field.id.get()
                && cx.can_interact(id)
            {
                field.touched.set_if_changed(true);
                if (field.invalid)() {
                    first.get_or_insert(id);
                }
            }
        }
        if let Some(id) = first {
            cx.focus(id);
            return false;
        }
        let Some(callback) = self.0.submit.borrow().upgrade() else {
            return false;
        };
        let Ok(mut submit) = callback.try_borrow_mut() else {
            return false;
        };
        if let Some(f) = submit.as_mut() {
            f(cx);
        }
        true
    }
}

pub struct Form<C> {
    modifiers: Modifiers,
    children: C,
    state: FormState,
    submit: Option<Submit>,
    gap: ReactiveProp<f64>,
}
pub fn form<C: ViewTuple>(children: C) -> Form<C> {
    Form {
        modifiers: Default::default(),
        children,
        state: FormState::new(),
        submit: None,
        gap: ReactiveProp::Static(12.),
    }
}
impl<C: ViewTuple> Form<C> {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
    pub fn state(mut self, state: FormState) -> Self {
        self.state = state;
        self
    }
    pub fn gap(mut self, gap: impl IntoReactive<f64>) -> Self {
        self.gap = gap.into_reactive();
        self
    }
    pub fn on_submit(self, mut submit: impl FnMut() + 'static) -> Self {
        self.on_submit_with(move |_| submit())
    }
    pub fn on_submit_with(mut self, submit: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.submit = Some(Box::new(submit));
        self
    }
}

struct BuildGuard;
impl Drop for BuildGuard {
    fn drop(&mut self) {
        FORMS.with(|forms| {
            forms.borrow_mut().pop();
        });
    }
}
impl<C: ViewTuple> View for Form<C> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            assert!(
                self.state.0.submit.borrow().upgrade().is_none(),
                "FormState already belongs to a mounted form"
            );
            let callback = Rc::new(RefCell::new(self.submit));
            *self.state.0.submit.borrow_mut() = Rc::downgrade(&callback);
            FORMS.with(|forms| forms.borrow_mut().push(self.state.clone()));
            let guard = BuildGuard;
            let child = vstack(self.children).gap(self.gap).build(tree);
            drop(guard);
            let id = tree.insert_widget(FormWidget(self.state, callback), smallvec![child]);
            self.modifiers.apply(tree, id)
        })
    }
}

// Keep the callback alive only until this mount is removed. It may hold a
// clone of its own FormState, so the back-reference on FormState is weak.
struct FormWidget(FormState, #[allow(dead_code)] Rc<RefCell<Option<Submit>>>);
impl Widget for FormWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        cx.measure_child(children[0], c)
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        if let Event::KeyDown {
            key: Key::Enter,
            modifiers,
        } = event
            && modifiers.is_empty()
        {
            self.0.submit(cx);
            return Propagation::Stop;
        }
        Propagation::Continue
    }
}

pub struct FormButton {
    modifiers: Modifiers,
    label: TextSource,
    reset: bool,
}
impl FormButton {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
}
/// Activate the surrounding form's submit guard.
pub fn submit_button(label: impl IntoTextSource) -> FormButton {
    FormButton {
        modifiers: Default::default(),
        label: label.into_text_source(),
        reset: false,
    }
}
pub fn reset_button(label: impl IntoTextSource) -> FormButton {
    FormButton {
        reset: true,
        ..submit_button(label)
    }
}
impl View for FormButton {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let state = current().expect("submit_button and reset_button need a surrounding form");
        let button = button(self.label);
        let button = if self.reset { button } else { button.primary() };
        let id = button
            .on_click_with(move |cx| {
                if self.reset {
                    state.reset();
                } else {
                    state.submit(cx);
                }
            })
            .build(tree);
        self.modifiers.apply(tree, id)
    }
}

/// Pair a static visible label and accessible name with any control.
/// Use an input's .label(...) method for reactive labels.
pub struct FormField<V> {
    modifiers: Modifiers,
    title: String,
    control: V,
}
pub fn field<V: View>(title: impl Into<String>, control: V) -> FormField<V> {
    FormField {
        modifiers: Default::default(),
        title: title.into(),
        control,
    }
}
impl<V: View> FormField<V> {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
}
impl<V: View> View for FormField<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = vstack((
            label(self.title.clone()).font_size(14),
            self.control.accessible_label(self.title),
        ))
        .gap(4)
        .stretch()
        .fill_width()
        .build(tree);
        self.modifiers.apply(tree, id)
    }
}

#[derive(Default)]
pub(crate) struct InputOptions<T> {
    pub label: Option<TextSource>,
    pub hint: Option<TextSource>,
    pub submit: Option<Submit>,
    pub change: Option<Change<T>>,
    pub validator: Vec<Validator<T>>,
    pub required: bool,
    pub error: Option<ReactiveProp<Option<ValidationError>>>,
    /// Set by single-line editors, which keep their own height when given more.
    natural_height: bool,
}

impl<T: Default> InputOptions<T> {
    pub(crate) fn single_line() -> Self {
        Self {
            natural_height: true,
            ..Self::default()
        }
    }
}

macro_rules! input_methods {
    ($ty:ty) => {
        pub fn label(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.options.label = Some(text.into_text_source());
            self
        }
        pub fn hint(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.options.hint = Some(text.into_text_source());
            self
        }
        pub fn validate(mut self, f: impl Fn(&$ty) -> Result<(), String> + 'static) -> Self {
            self.options
                .validator
                .push(Box::new(move |value| f(value).map_err(Some)));
            self
        }
        pub fn validation_error(
            mut self,
            error: impl sagui_core::reactive::IntoReactive<
                Option<sagui_core::reactive::ValidationError>,
            >,
        ) -> Self {
            self.options.error = Some(error.into_reactive());
            self
        }
        /// Runs on unmodified Enter after committing the current editor value.
        pub fn on_submit(self, mut handler: impl FnMut() + 'static) -> Self {
            self.on_submit_with(move |_| handler())
        }
        pub fn on_submit_with(
            mut self,
            handler: impl FnMut(&mut sagui_core::tree::Cx<'_>) + 'static,
        ) -> Self {
            self.options.submit = Some(Box::new(handler));
            self
        }
        /// Called for user edits, including accessibility writes. Application writes
        /// and transient input method composition are excluded.
        pub fn on_change(self, mut handler: impl FnMut($ty) + 'static) -> Self {
            self.on_change_with(move |value, _| handler(value))
        }
        pub fn on_change_with(
            mut self,
            handler: impl FnMut($ty, &mut sagui_core::tree::Cx<'_>) + 'static,
        ) -> Self {
            self.options.change = Some(Box::new(handler));
            self
        }
    };
}
pub(crate) use input_methods;

macro_rules! string_methods {
    () => {
        /// Rejects blank text and marks the label and the accessible node as required.
        /// The message follows the tree's locale. Rules run in the order they are added.
        pub fn required(mut self) -> Self {
            self.options.required = true;
            self.options.validator.push(Box::new(|value| {
                if value.trim().is_empty() {
                    Err(None)
                } else {
                    Ok(())
                }
            }));
            self
        }
    };
}
pub(crate) use string_methods;

/// The inner `None` stands for the localized required message.
type ErrorReader = Rc<dyn Fn() -> Option<Option<ValidationError>>>;

impl<T: Clone + PartialEq + 'static> InputOptions<T> {
    pub(crate) fn insert<W: Widget>(
        mut self,
        tree: &mut UiTree,
        binding: Binding<T>,
        inner: W,
    ) -> NodeId {
        let form = current();
        let bound_error = binding.error_signal();
        let natural_height = self.natural_height;
        // Single-line editors are wrapped even without decorations, to keep their height.
        if !natural_height
            && form.is_none()
            && self.label.is_none()
            && self.hint.is_none()
            && self.submit.is_none()
            && self.change.is_none()
            && self.error.is_none()
            && self.validator.is_empty()
            && bound_error.is_none()
        {
            return tree.insert_widget(inner, smallvec![]);
        }
        let validators = std::mem::take(&mut self.validator);
        let explicit = self.error.take();
        let model = binding.clone();
        let error: ErrorReader = Rc::new(move || {
            if let Some(error) = explicit
                .as_ref()
                .and_then(|e| e.eval())
                .or_else(|| bound_error.and_then(|m| m.get()))
            {
                return Some(Some(error));
            }
            if validators.is_empty() {
                return None;
            }
            model.with(|v| {
                validators
                    .iter()
                    .find_map(|check| check(v).err())
                    .map(|message| message.map(ValidationError::new))
            })
        });
        let registration = form.map(|form| {
            let initial = binding.get();
            let dirty = binding.clone();
            let reset = binding.clone();
            let baseline = initial.clone();
            let invalid = error.clone();
            let registration = Rc::new(Registration {
                id: Cell::new(None),
                touched: signal(false),
                invalid: Box::new(move || invalid().is_some()),
                reset: Box::new(move || reset.set(initial.clone())),
                dirty: Box::new(move || dirty.with(|v| *v != baseline)),
            });
            form.0
                .fields
                .borrow_mut()
                .push(Rc::downgrade(&registration));
            registration
        });
        let node = Rc::new(Cell::new(NodeId::default()));
        let locale = tree.language_tag().map(|_| tree.localization().clone());
        let id = tree.insert_widget(
            InputControl {
                node: node.clone(),
                locale,
                natural_height,
                editor_height: None,
                inner,
                binding,
                options: self,
                registration: registration.clone(),
                error,
                label: String::new(),
                hint: String::new(),
                message: None,
                composing: false,
                preedit_base: None,
                pending_change: false,
                top: 0.,
                bottom: 0.,
                decoration_changed: false,
            },
            smallvec![],
        );
        node.set(id);
        if let Some(reg) = registration {
            reg.id.set(Some(id));
        }
        id
    }
}

/// Decorate the actual leaf. Its node ID, focus, hit testing and semantics
/// remain on the editor whether or not a caption is present.
struct InputControl<T: 'static, W> {
    /// This widget's node, to ask the tree how its height was set.
    node: Rc<Cell<NodeId>>,
    locale: Option<Localization>,
    natural_height: bool,
    /// Height of a single-line editor. `None` fills the node.
    editor_height: Option<f64>,
    inner: W,
    binding: Binding<T>,
    options: InputOptions<T>,
    registration: Option<Rc<Registration>>,
    error: ErrorReader,
    label: String,
    hint: String,
    message: Option<Option<ValidationError>>,
    composing: bool,
    preedit_base: Option<T>,
    pending_change: bool,
    top: f64,
    bottom: f64,
    decoration_changed: bool,
}

impl<T: Clone + PartialEq, W: Widget> InputControl<T, W> {
    fn editor_rect(&self, bounds: Rect) -> Rect {
        let y0 = (bounds.y0 + self.top).min(bounds.y1);
        let mut y1 = bounds.y1 - self.bottom;
        if let Some(height) = self.editor_height {
            // Surplus height stays below the message.
            y1 = y1.min(y0 + height);
        }
        Rect::new(bounds.x0, y0, bounds.x1, y1.max(y0))
    }
    fn message_text(&self) -> Option<&str> {
        Some(match self.message.as_ref()? {
            Some(error) => &error.message,
            None => self
                .locale
                .as_ref()
                .map_or("This field is required", |l| l.message(Message::Required)),
        })
    }
    fn touch(&self) {
        if let Some(reg) = &self.registration {
            reg.touched.set_if_changed(true);
        }
    }
    fn value_before(&self) -> Option<T> {
        (self.registration.is_some() || self.options.change.is_some()).then(|| self.binding.get())
    }
    fn notify(&mut self, cx: &mut Cx<'_>, before: Option<T>) {
        if let Some(old) = before {
            let value = self.binding.get();
            if old != value {
                self.touch();
                if let Some(change) = &mut self.options.change {
                    change(value, cx);
                }
            }
        }
    }
}

impl<T: Clone + PartialEq, W: Widget> Widget for InputControl<T, W> {
    fn set_sensitive_redaction(&mut self, enabled: bool) {
        self.inner.set_sensitive_redaction(enabled);
    }
    fn debug_name(&self) -> &'static str {
        self.inner.debug_name()
    }
    fn localization_changed(&mut self, l: &Localization) {
        self.locale = Some(l.clone());
        self.inner.localization_changed(l);
    }
    fn initial_flags(&self) -> NodeFlags {
        self.inner.initial_flags()
    }
    fn prefers_fill_width(&self) -> bool {
        self.inner.prefers_fill_width()
    }
    fn cursor(&self) -> Option<CursorType> {
        self.inner.cursor()
    }
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.decoration_changed {
            ReactiveInvalidation::Layout
        } else {
            self.inner.reactive_invalidation()
        }
    }
    fn has_pending_change(&self) -> bool {
        self.pending_change
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        // Direct user edits and application writes have already changed the
        // binding before this pass. Context-menu edits are applied inside it.
        let before = reactive::untracked(|| self.value_before());
        let (changed, mut deps) = self.inner.update_reactive();
        self.pending_change = changed
            && before
                .is_some_and(|old| reactive::untracked(|| self.binding.with(|new| *new != old)));
        let ((label, hint, message), more) = reactive::track_reads(|| {
            let label = self
                .options
                .label
                .as_ref()
                .map(TextSource::eval)
                .unwrap_or_default();
            let hint = self
                .options
                .hint
                .as_ref()
                .map(TextSource::eval)
                .unwrap_or_default();
            let show = self
                .registration
                .as_ref()
                .is_none_or(|field| field.touched.get());
            (label, hint, if show { (self.error)() } else { None })
        });
        deps.extend(more);
        self.decoration_changed =
            self.label != label || self.hint != hint || self.message != message;
        self.label = label;
        self.hint = hint;
        self.message = message;
        (changed || self.decoration_changed, deps)
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        self.top = if self.label.is_empty() {
            0.
        } else {
            cx.measure_text("Ag", 14.).height + 4.
        };
        self.bottom = if self.message.is_none() && self.hint.is_empty() {
            0.
        } else {
            cx.measure_text("Ag", 12.).height + 4.
        };
        let extra = self.top + self.bottom;
        let inner = BoxConstraints::new(
            Size::new(c.min.width, (c.min.height - extra).max(0.)),
            Size::new(c.max.width, (c.max.height - extra).max(0.)),
        );
        let size = self.inner.measure(cx, children, inner);
        // Height the app asked for (`height`, `min_size`) goes to the editor, as does a
        // tight parent such as the window. Flex shares and stretching do not.
        let node = self.node.get();
        let (low, high) = cx.flex_limits(node, true);
        let asked = low == high || (cx.flex(node) == 0. && c.min.height > 0.);
        self.editor_height = (self.natural_height && !asked).then_some(size.height);
        c.constrain(Size::new(size.width, size.height + extra))
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.inner.arrange(cx, children, self.editor_rect(bounds));
    }
    fn tick(&mut self, now: Duration) -> (bool, bool) {
        self.inner.tick(now)
    }
    fn claims_touch_drag(&self, p: Point, dx: f64, dy: f64, b: Rect) -> bool {
        self.inner.claims_touch_drag(p, dx, dy, self.editor_rect(b))
    }
    fn ime_cursor_area(&self, b: Rect) -> Option<Rect> {
        self.inner.ime_cursor_area(self.editor_rect(b))
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let editor = self.editor_rect(bounds);
        let theme = *cx.theme();
        self.inner.paint(cx, editor, state);
        cx.with_clip(bounds, |cx| {
            if !self.label.is_empty() {
                let caption = if self.options.required {
                    format!("{} *", self.label)
                } else {
                    self.label.clone()
                };
                cx.draw_text(caption, bounds.origin(), 14., theme.colors.text);
            }
            let origin = Point::new(bounds.x0, editor.y1 + 3.);
            if let Some(error) = self.message_text() {
                cx.stroke_rounded_rect(
                    RoundedRect::from_rect(editor, 5.),
                    theme.colors.danger,
                    1.5,
                );
                cx.draw_text(error.to_owned(), origin, 12., theme.colors.danger);
            } else if !self.hint.is_empty() {
                cx.draw_text(self.hint.clone(), origin, 12., theme.colors.muted);
            }
        });
    }
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, b: Rect, state: NodeFlags) -> Propagation {
        if matches!(event, Event::PendingChange) {
            if std::mem::take(&mut self.pending_change) {
                self.touch();
                if let Some(change) = &mut self.options.change {
                    change(self.binding.get(), cx);
                }
            }
            return Propagation::Stop;
        }
        let enter = matches!(event,Event::KeyDown{key:Key::Enter,modifiers} if modifiers.is_empty()&&state.contains(NodeFlags::FOCUSED));
        if enter && self.composing {
            return Propagation::Stop;
        }
        let before = match event {
            Event::Ime(ImeEvent::Preedit { text, .. }) if !text.is_empty() => {
                if !self.composing {
                    self.preedit_base = self.value_before();
                }
                self.composing = true;
                None
            }
            Event::Ime(ImeEvent::Commit(_)) => {
                self.composing = false;
                self.preedit_base.take().or_else(|| self.value_before())
            }
            Event::Ime(ImeEvent::Preedit { .. } | ImeEvent::Disabled) => {
                self.composing = false;
                self.preedit_base = None;
                None
            }
            Event::FocusLost => {
                let was_composing = std::mem::take(&mut self.composing);
                self.preedit_base = None;
                self.touch();
                if was_composing {
                    None
                } else {
                    self.value_before()
                }
            }
            Event::PointerMove { .. } | Event::PointerLeave => None,
            _ => self.value_before(),
        };
        let result = self.inner.event(cx, event, self.editor_rect(b), state);
        self.notify(cx, before);
        if enter && result == Propagation::Continue && self.options.submit.is_some() {
            self.touch();
            if (self.error)().is_none()
                && let Some(submit) = &mut self.options.submit
            {
                submit(cx);
            }
            return Propagation::Stop;
        }
        result
    }
    #[cfg(feature = "a11y")]
    fn accessibility(&self, b: Rect, state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = self.inner.accessibility(self.editor_rect(b), state)?;
        if !self.label.is_empty() {
            node.set_label(self.label.clone());
        }
        if self.options.required {
            node.set_required();
        }
        if let Some(error) = self.message_text() {
            node.set_invalid(sagui_core::accesskit::Invalid::True);
            node.set_description(error.to_owned());
        } else if !self.hint.is_empty() {
            node.set_description(self.hint.clone());
        }
        Some(node)
    }
    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        b: Rect,
        state: NodeFlags,
    ) {
        let before = self.value_before();
        self.inner
            .on_accessibility_action(cx, req, self.editor_rect(b), state);
        self.notify(cx, before);
    }
}
