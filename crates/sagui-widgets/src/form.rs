//! Forms collect editable controls mounted inside them. Validation reads bindings
//! directly so submitting and pressing Enter share the same current model.
use crate::{
    button::button,
    label::{IntoTextSource, TextSource, label},
    stack::{hstack, vstack},
};
use rustc_hash::FxHashSet;
use sagui_core::tree::TextInputKind;
use sagui_core::tree::TextInputState;
use sagui_core::{
    event::{Event, ImeEvent, Key, Propagation},
    geometry::Insets,
    geometry::{BoxConstraints, Point, Rect, RoundedRect, Size},
    host::ui_dispatcher,
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    platform::UiDispatcher,
    reactive::{
        self, Bind, Binding, Effect, IntoReactive, ReactiveProp, ReadSignal, RwSignal,
        ValidationError, on_cleanup, signal,
    },
    render::PaintCx,
    style::{FontFamily, FontSpec},
    timer::{Debounced, debounce},
    tree::{
        CursorType, Cx, Modifiers, NodeFlags, NodeRef, ReactiveInvalidation, TreeLayoutCx, UiTree,
        View, ViewExt, ViewTuple, Widget,
    },
};
use smallvec::{SmallVec, smallvec};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

type Submit = Box<dyn FnMut(&mut Cx<'_>)>;
type Change<T> = Box<dyn FnMut(T, &mut Cx<'_>)>;
/// `Err(None)` is the built-in required rule, worded by the tree's locale.
type Missing<T> = Rc<dyn Fn(&T) -> bool>;
type Validator<T> = Box<dyn Fn(&T) -> Result<(), ValidationError>>;
type Check<T> = Box<dyn Fn(&T, ValidationReply)>;
type StartCheck<T> = Box<dyn FnOnce(Binding<T>, ErrorReader) -> (RwSignal<CheckState>, Debounced)>;

/// How long the value must rest before an asynchronous validator runs.
const CHECK_DELAY: Duration = Duration::from_millis(250);

/// Where the asynchronous check of a field stands.
#[derive(Clone, PartialEq)]
enum CheckState {
    Passed,
    Pending,
    Failed(ValidationError),
}

type Mailbox = Arc<Mutex<Vec<(u64, Option<ValidationError>)>>>;
type Receiver = Rc<dyn Fn()>;
thread_local! {
    static RECEIVERS: RefCell<Vec<(usize, Receiver)>> = const { RefCell::new(Vec::new()) };
}
static NEXT_RECEIVER: AtomicUsize = AtomicUsize::new(1);

fn receive(id: usize) {
    let receiver = RECEIVERS.with(|r| {
        r.borrow()
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, v)| v.clone())
    });
    if let Some(receiver) = receiver {
        receiver();
    }
}

/// The answer to one asynchronous validation, see `.validate_async(..)`.
///
/// It is `Send`: answer from any thread. An answer about a value that has since
/// changed is ignored, and dropping the reply without answering fails the field.
pub struct ValidationReply {
    mailbox: Mailbox,
    generation: u64,
    receiver: usize,
    dispatcher: UiDispatcher,
    answered: bool,
}

impl ValidationReply {
    /// The value is acceptable.
    pub fn ok(mut self) {
        self.send(None);
    }
    /// The value is rejected with this message.
    pub fn fail(mut self, error: impl Into<ValidationError>) {
        self.send(Some(error.into()));
    }
    /// [`ok`](Self::ok) or [`fail`](Self::fail), from a `Result`.
    pub fn answer<E: Into<ValidationError>>(self, result: Result<(), E>) {
        match result {
            Ok(()) => self.ok(),
            Err(error) => self.fail(error),
        }
    }
    fn send(&mut self, error: Option<ValidationError>) {
        self.answered = true;
        if let Ok(mut mailbox) = self.mailbox.lock() {
            mailbox.push((self.generation, error));
        }
        let receiver = self.receiver;
        self.dispatcher.post(move || receive(receiver));
    }
}

impl Drop for ValidationReply {
    fn drop(&mut self) {
        if !self.answered {
            self.send(Some(ValidationError::keyed(Message::CheckFailed)));
        }
    }
}

struct Registration {
    id: Cell<Option<NodeId>>,
    touched: RwSignal<bool>,
    invalid: Box<dyn Fn() -> bool>,
    dirty: Box<dyn Fn() -> bool>,
    reset: Box<dyn Fn()>,
    /// Told of every reset, see [`InputOptions::resets`].
    resets: Option<RwSignal<u32>>,
    /// The asynchronous check that is waiting or running, if any.
    check: Option<(RwSignal<CheckState>, Debounced)>,
    /// What takes the focus instead of the field's own node.
    focus: Option<NodeRef>,
    /// Where the field was last arranged.
    bounds: Cell<Rect>,
    /// Joined after the form was built and not yet placed among the others.
    unplaced: Cell<bool>,
}

impl Registration {
    fn pending(&self) -> bool {
        self.check
            .as_ref()
            .is_some_and(|(state, _)| state.with(|s| *s == CheckState::Pending))
    }
}

#[derive(Default)]
struct State {
    fields: RefCell<Vec<Weak<Registration>>>,
    submit: RefCell<Weak<RefCell<Option<Submit>>>>,
}

/// Cloneable access to the fields in a mounted form. Mount one form per state.
#[derive(Default, Clone)]
pub struct FormState(Rc<State>);
/// How many fields are mounted. No labels and no values: one may be a password.
impl std::fmt::Debug for FormState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fields = self.0.fields.try_borrow().map_or(0, |fields| {
            fields
                .iter()
                .filter(|field| field.strong_count() > 0)
                .count()
        });
        f.debug_struct("FormState")
            .field("fields", &fields)
            .finish()
    }
}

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
    /// Moves each field that joined late before the first one shown after it.
    /// Done on submission, when every field has been laid out where it is.
    fn place_late_fields(&self) {
        let late: Vec<_> = self
            .fields()
            .into_iter()
            .filter(|f| f.unplaced.get())
            .collect();
        let mut fields = self.0.fields.borrow_mut();
        for field in late {
            fields.retain(|f| f.as_ptr() != Rc::as_ptr(&field));
            let at = field.bounds.get();
            let after = |other: Rect| {
                other.y0 > at.y0 + 0.5 || (other.y0 > at.y0 - 0.5 && other.x0 > at.x0 + 0.5)
            };
            let index = fields
                .iter()
                .position(|f| {
                    f.upgrade()
                        .is_some_and(|f| !f.unplaced.get() && after(f.bounds.get()))
                })
                .unwrap_or(fields.len());
            fields.insert(index, Rc::downgrade(&field));
            field.unplaced.set(false);
        }
    }
    /// True while an asynchronous validator of a mounted field is waiting or
    /// running. Submission is refused meanwhile.
    pub fn pending(&self) -> bool {
        self.fields().iter().any(|f| f.pending())
    }
    /// True if a mounted field differs from its initial value.
    pub fn dirty(&self) -> bool {
        self.fields().iter().any(|f| (f.dirty)())
    }
    /// True after a field loses focus, is edited or validation is requested.
    pub fn touched(&self) -> bool {
        self.fields().iter().any(|f| f.touched.get())
    }
    /// Checks every mounted field. A field with a pending asynchronous check is
    /// not valid yet. Submission ignores hidden and disabled fields.
    pub fn is_valid(&self) -> bool {
        self.fields().iter().all(|f| !(f.invalid)() && !f.pending())
    }
    pub fn reset(&self) {
        reactive::batch(|| {
            for field in self.fields() {
                (field.reset)();
                if let Some(resets) = field.resets {
                    resets.set(resets.get_untracked().wrapping_add(1));
                }
                field.touched.set_if_changed(false);
            }
        });
    }
    /// Validate interactive fields in declaration order (fields mounted later
    /// count where they are shown). On failure, focus the first invalid input,
    /// display all errors and skip the submit callback. An asynchronous check
    /// that has not answered also stops the submission: it is started at once if
    /// it was still waiting, and the user submits again when it passes.
    pub fn submit(&self, cx: &mut Cx<'_>) -> bool {
        let mut first = None;
        let mut pending = false;
        self.place_late_fields();
        for field in self.fields() {
            if let Some(id) = field.id.get()
                && cx.can_interact(id)
            {
                field.touched.set_if_changed(true);
                if let Some((_, check)) = &field.check {
                    check.flush();
                }
                pending |= field.pending();
                if (field.invalid)() {
                    let target = field.focus.as_ref().and_then(NodeRef::id);
                    first.get_or_insert(target.unwrap_or(id));
                }
            }
        }
        if let Some(id) = first {
            cx.focus_and_reveal(id);
            return false;
        }
        if pending {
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

pub struct Form {
    modifiers: Modifiers,
    children: Vec<sagui_core::tree::AnyView>,
    state: FormState,
    submit: Option<Submit>,
    gap: Option<ReactiveProp<f64>>,
    padding: Option<ReactiveProp<Insets>>,
}
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn form<C: ViewTuple>(children: C) -> Form {
    Form {
        modifiers: Default::default(),
        children: children.into_children(),
        state: FormState::new(),
        submit: None,
        gap: None,
        padding: None,
    }
}
impl Form {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
    #[inline(never)]
    pub fn state(mut self, state: FormState) -> Self {
        self.state = state;
        self
    }
    #[inline(never)]
    pub fn gap(mut self, gap: impl IntoReactive<f64>) -> Self {
        self.gap = Some(gap.into_reactive());
        self
    }
    /// Space around the fields, as on a stack. Default: none.
    #[inline(never)]
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }
    #[inline(never)]
    pub fn on_submit(self, mut submit: impl FnMut() + 'static) -> Self {
        self.on_submit_with(move |_| submit())
    }
    #[inline(never)]
    pub fn on_submit_with(mut self, submit: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.submit = Some(Box::new(submit));
        self
    }
}

/// Makes `state` the form that controls join until dropped.
struct BuildGuard;
impl BuildGuard {
    fn enter(state: &FormState) -> Self {
        FORMS.with(|forms| forms.borrow_mut().push(state.clone()));
        Self
    }
}
impl Drop for BuildGuard {
    fn drop(&mut self) {
        FORMS.with(|forms| {
            forms.borrow_mut().pop();
        });
    }
}
impl View for Form {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            assert!(
                self.state.0.submit.borrow().upgrade().is_none(),
                "FormState already belongs to a mounted form"
            );
            let callback = Rc::new(RefCell::new(self.submit));
            *self.state.0.submit.borrow_mut() = Rc::downgrade(&callback);
            let guard = BuildGuard::enter(&self.state);
            let gap = self
                .gap
                .unwrap_or_else(|| ReactiveProp::Static(f64::from(tree.theme().metrics.gap_field)));
            let child = vstack(self.children).gap(gap).build(tree);
            drop(guard);
            let id = tree.insert_widget(FormWidget(self.state, callback), smallvec![child]);
            let id = crate::stack::padded(tree, id, self.padding, true);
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
        // Controls mounted since the form was built join it while being laid out.
        let _guard = BuildGuard::enter(&self.0);
        cx.measure_child(children[0], c)
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let _guard = BuildGuard::enter(&self.0);
        cx.arrange_child(children[0], bounds);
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
    busy: ReactiveProp<bool>,
}
impl FormButton {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
    /// While `true`, a spinner shows and the button does not respond, as with
    /// [`Button::busy`](crate::button::Button::busy). Default: false.
    #[inline(never)]
    pub fn busy(mut self, busy: impl IntoReactive<bool>) -> Self {
        self.busy = busy.into_reactive();
        self
    }
}
/// Activate the surrounding form's submit guard.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn submit_button(label: impl IntoTextSource) -> FormButton {
    FormButton {
        modifiers: Default::default(),
        label: label.into_text_source(),
        reset: false,
        busy: ReactiveProp::Static(false),
    }
}
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn reset_button(label: impl IntoTextSource) -> FormButton {
    FormButton {
        reset: true,
        ..submit_button(label)
    }
}
impl View for FormButton {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let state = current().expect("submit_button and reset_button need a surrounding form");
        let busy = self.busy;
        let button = button(self.label).busy(move || busy.eval());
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
pub struct FormField {
    modifiers: Modifiers,
    title: TextSource,
    control: sagui_core::tree::AnyView,
}
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn field<V: View>(title: impl IntoTextSource, control: V) -> FormField {
    FormField {
        modifiers: Default::default(),
        title: title.into_text_source(),
        control: control.into_child(),
    }
}
impl FormField {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
}
/// A view that is already in the tree.
struct Built(NodeId);
impl View for Built {
    fn build(self, _: &mut UiTree) -> NodeId {
        self.0
    }
}

impl View for FormField {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let gap = f64::from(tree.theme().metrics.gap_label);
        // The control first: it says whether it is required.
        let outer = UNMARKED.replace(false);
        let control = self
            .control
            .accessible_label(self.title.clone())
            .build(tree);
        let required = UNMARKED.replace(outer);
        titled(tree, self.title, control, required, gap, self.modifiers)
    }
}

/// The part of [`FormField::build`] that does not know its control.
#[inline(never)]
fn titled(
    tree: &mut UiTree,
    title: TextSource,
    control: NodeId,
    required: bool,
    gap: f64,
    modifiers: Modifiers,
) -> NodeId {
    let mut title = label(title).field_label().boxed();
    if required {
        let marker = crate::label::localized_label(Message::RequiredMarker).muted();
        title = hstack((title, marker)).gap(gap).boxed();
    }
    let mut column = vstack((title, Built(control)))
        .gap(gap)
        .stretch()
        .fill_width();
    column = column.control_child(1);
    let id = column.build(tree);
    modifiers.apply(tree, id)
}

/// A custom control that takes part in forms, see [`form_field`].
pub struct FormControl<T: 'static, V> {
    modifiers: Modifiers,
    options: InputOptions<T>,
    value: Binding<T>,
    control: V,
}

/// Lets any view edit `value` as a form field.
///
/// The view writes the value (a signal, `field!(..)` or any [`Bind`]). The
/// wrapper gives it what built-in inputs have: label, hint, validation messages,
/// and membership of the surrounding [`form`], also when mounted later. The form
/// includes it in `dirty`, `reset`, `is_valid` and `submit`. Its error shows once
/// the value differs from the one at mount, or after a submission.
///
/// A failed submission focuses the control's root view. When the root is a
/// container, name the part to focus with [`focus_target`](FormControl::focus_target).
///
/// ```ignore
/// let stars = signal(0u8);
/// form_field(stars, button("Add a star").on_click(move || stars.update(|n| *n += 1)))
///     .label("Rating")
///     .required_when(|n| *n == 0)
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn form_field<T: Clone + PartialEq + 'static, V: View>(
    value: impl Bind<T>,
    control: V,
) -> FormControl<T, V> {
    FormControl {
        modifiers: Default::default(),
        options: InputOptions {
            custom: true,
            report: Some(signal(false)),
            // What a custom control looks like is unknown, so it gets the message
            // only and no outline.
            invalid: Some(Rc::default()),
            ..InputOptions::default()
        },
        value: value.bind(),
        control,
    }
}

impl<T: Clone + PartialEq + 'static, V: View> FormControl<T, V> {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
    field_methods!(T);
    /// Whether an error is on show under the control, to style it with. A rule
    /// that fails before the user has touched the field does not count yet.
    pub fn invalid(&self) -> ReadSignal<bool> {
        self.options
            .report
            .expect("form_field makes it")
            .read_only()
    }
    /// Marks the field as required and shows the localized message while
    /// `missing` returns true.
    #[inline(never)]
    pub fn required_when(mut self, missing: impl Fn(&T) -> bool + 'static) -> Self {
        self.options.require(missing);
        self
    }
    /// The view to focus when a submission finds this field invalid.
    #[inline(never)]
    pub fn focus_target(mut self, target: NodeRef) -> Self {
        self.options.focus = Some(target);
        self
    }
}

impl<T: Clone + PartialEq + 'static, V: View> View for FormControl<T, V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let target = self.options.focus.clone();
        let child = match target {
            Some(_) => self.control.build(tree),
            None => {
                let root = NodeRef::new();
                self.options.focus = Some(root.clone());
                self.control.bind_ref(root).build(tree)
            }
        };
        let id = self.options.insert_with_children(
            tree,
            self.value,
            FieldBody::default(),
            smallvec![child],
        );
        self.modifiers.apply(tree, id)
    }
}

/// The node around a custom control: it carries the field's semantics.
#[derive(Default)]
struct FieldBody {
    control: Option<(f64, f64)>,
}
impl Widget for FieldBody {
    fn control_box(&self, size: Size) -> (f64, f64) {
        self.control.unwrap_or((0.0, size.height))
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let size = cx.measure_child(children[0], c);
        let (top, height) = cx.control_box(children[0], size);
        // A view of several rows with no control of its own: its first row.
        let row = f64::from(cx.theme().metrics.control_height);
        let tall = top == 0. && height >= size.height && height > row;
        self.control = Some((top, if tall { row } else { height }));
        size
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Group,
        ))
    }
}

pub(crate) struct InputOptions<T: 'static> {
    pub label: Option<TextSource>,
    pub hint: Option<TextSource>,
    pub submit: Option<Submit>,
    pub change: Option<Change<T>>,
    pub validator: Vec<Validator<T>>,
    /// The asynchronous check, ready to start. Made by
    /// [`check_later`](Self::check_later), so that only forms which use one
    /// link what runs it.
    check: Option<StartCheck<T>>,
    pub required: bool,
    /// What the required rule asks, to know before the field was touched.
    missing: Option<Missing<T>>,
    pub error: Option<ReactiveProp<Option<ValidationError>>>,
    /// Text under the editor, at the end of the line: a character count.
    pub counter: Option<TextSource>,
    /// Follows whether an error is on show, for whoever styles a control.
    pub report: Option<RwSignal<bool>>,
    /// Set by widgets that show the error themselves: editors in their frame,
    /// choice controls in their box. The flag says whether an error is on show,
    /// and without it an outline is painted around the whole control.
    pub invalid: Option<Rc<Cell<bool>>>,
    /// Given by controls made of several focus stops, which mark the field
    /// touched themselves when focus leaves one of them.
    pub touched: Option<RwSignal<bool>>,
    /// A custom control: its error shows as soon as its value changes.
    custom: bool,
    focus: Option<NodeRef>,
    /// Set by single-line editors, which keep their own height when given more.
    natural_height: bool,
    /// Counts the resets, for editors that hold text or segments which never
    /// reached the value, and have to drop them.
    pub resets: Option<RwSignal<u32>>,
}

impl<T: 'static> Default for InputOptions<T> {
    fn default() -> Self {
        Self {
            label: None,
            hint: None,
            submit: None,
            change: None,
            validator: Vec::new(),
            check: None,
            required: false,
            missing: None,
            error: None,
            counter: None,
            report: None,
            invalid: None,
            touched: None,
            custom: false,
            focus: None,
            natural_height: false,
            resets: None,
        }
    }
}

impl<T: 'static> InputOptions<T> {
    pub(crate) fn single_line() -> Self {
        Self {
            natural_height: true,
            ..Self::default()
        }
    }
    pub(crate) fn set_single_line(&mut self) {
        self.natural_height = true;
    }
}

impl<T: 'static> InputOptions<T> {
    pub(crate) fn check_later(&mut self, check: impl Fn(&T, ValidationReply) + 'static)
    where
        T: Clone + PartialEq + 'static,
    {
        self.check = Some(Box::new(move |binding, sync_error| {
            start_check(binding, Box::new(check), sync_error)
        }));
    }
    pub(crate) fn require(&mut self, missing: impl Fn(&T) -> bool + 'static)
    where
        T: 'static,
    {
        self.required = true;
        let missing: Missing<T> = Rc::new(missing);
        self.missing = Some(missing.clone());
        self.validator.push(Box::new(move |value| {
            if missing(value) {
                Err(ValidationError::keyed(Message::Required))
            } else {
                Ok(())
            }
        }));
    }
}

thread_local! {
    /// A required control without a label of its own was just built.
    static UNMARKED: Cell<bool> = const { Cell::new(false) };
}

/// Label, hint and validation, shared by built-in inputs and [`form_field`].
macro_rules! field_methods {
    ($ty:ty) => {
        #[inline(never)]
        pub fn label(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.options.label = Some(crate::stack::caption(text));
            self
        }
        #[inline(never)]
        pub fn hint(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.options.hint = Some(text.into_text_source());
            self
        }
        /// Rejects the values for which `f` returns an error: a `String`, a `&str`,
        /// a locale `Message` or a `ValidationError`. Rules run in the order they
        /// are added and the first error is shown.
        #[inline(never)]
        pub fn validate<E: Into<sagui_core::reactive::ValidationError>>(
            mut self,
            f: impl Fn(&$ty) -> Result<(), E> + 'static,
        ) -> Self {
            self.options
                .validator
                .push(Box::new(move |value| f(value).map_err(Into::into)));
            self
        }
        /// A check that takes time, such as asking a server whether a name is
        /// taken. `check` runs on the UI thread 250 ms after the value stops
        /// changing, or at once on focus loss and submission, and only while the
        /// other rules pass. It must not block: start the work and answer the
        /// [`ValidationReply`](crate::form::ValidationReply) later, from any
        /// thread. The field shows that it is checking and cannot be submitted
        /// meanwhile. The value at mount counts as valid and is not checked.
        #[inline(never)]
        pub fn validate_async(
            mut self,
            check: impl Fn(&$ty, crate::form::ValidationReply) + 'static,
        ) -> Self {
            self.options.check_later(check);
            self
        }
        #[inline(never)]
        pub fn validation_error(
            mut self,
            error: impl sagui_core::reactive::IntoReactive<
                Option<sagui_core::reactive::ValidationError>,
            >,
        ) -> Self {
            self.options.error = Some(error.into_reactive());
            self
        }
    };
}
pub(crate) use field_methods;

macro_rules! input_methods {
    ($ty:ty) => {
        crate::form::field_methods!($ty);
        /// Runs on unmodified Enter after committing the current editor value.
        #[inline(never)]
        pub fn on_submit(self, mut handler: impl FnMut() + 'static) -> Self {
            self.on_submit_with(move |_| handler())
        }
        #[inline(never)]
        pub fn on_submit_with(
            mut self,
            handler: impl FnMut(&mut sagui_core::tree::Cx<'_>) + 'static,
        ) -> Self {
            self.options.submit = Some(Box::new(handler));
            self
        }
        /// Called for user edits, including accessibility writes. Application writes
        /// and transient input method composition are excluded.
        #[inline(never)]
        pub fn on_change(self, mut handler: impl FnMut($ty) + 'static) -> Self {
            self.on_change_with(move |value, _| handler(value))
        }
        #[inline(never)]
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
        #[inline(never)]
        pub fn required(mut self) -> Self {
            self.options.require(|value| value.trim().is_empty());
            self
        }
    };
}
pub(crate) use string_methods;

type ErrorReader = Rc<dyn Fn() -> Option<ValidationError>>;

/// Runs the asynchronous validator of one field whenever its value changes.
fn start_check<T: Clone + PartialEq + 'static>(
    binding: Binding<T>,
    check: Check<T>,
    sync_error: ErrorReader,
) -> (RwSignal<CheckState>, Debounced) {
    let state = signal(CheckState::Passed);
    let generation = Rc::new(Cell::new(0u64));
    let receiver = NEXT_RECEIVER.fetch_add(1, Ordering::Relaxed);
    let mailbox = Mailbox::default();
    let dispatcher = ui_dispatcher().expect(
        "validate_async() needs a tree whose host set a dispatcher (UiTree::set_dispatcher)",
    );
    let (answers, current) = (mailbox.clone(), generation.clone());
    RECEIVERS.with(|r| {
        r.borrow_mut().push((
            receiver,
            Rc::new(move || {
                let answers = match answers.lock() {
                    Ok(mut answers) => std::mem::take(&mut *answers),
                    Err(_) => return,
                };
                for (generation, error) in answers {
                    if generation == current.get() {
                        state.set(error.map_or(CheckState::Passed, CheckState::Failed));
                    }
                }
            }),
        ));
    });
    on_cleanup(move || {
        let _ = RECEIVERS.try_with(|r| r.borrow_mut().retain(|(k, _)| *k != receiver));
    });
    let (model, current) = (binding.clone(), generation.clone());
    let run = debounce(CHECK_DELAY, move || {
        let reply = ValidationReply {
            mailbox: mailbox.clone(),
            generation: current.get(),
            receiver,
            dispatcher: dispatcher.clone(),
            answered: false,
        };
        reactive::untracked(|| model.with(|value| check(value, reply)));
    });
    let initial = reactive::untracked(|| binding.get());
    let mut last = initial.clone();
    let pending = run.clone();
    Effect::new(move || {
        let value = binding.get();
        if value == last {
            return;
        }
        last = value;
        generation.set(generation.get() + 1);
        let skip = last == initial || reactive::untracked(|| sync_error().is_some());
        if skip {
            pending.cancel();
            state.set_if_changed(CheckState::Passed);
        } else {
            state.set_if_changed(CheckState::Pending);
            pending.call();
        }
    });
    (state, run)
}

#[inline(never)]
fn make_sync_error(
    explicit: Rc<Option<ReactiveProp<Option<ValidationError>>>>,
    bound_error: Option<reactive::Memo<Option<ValidationError>>>,
    validate: Option<ErrorReader>,
) -> ErrorReader {
    Rc::new(move || {
        explicit
            .as_ref()
            .as_ref()
            .and_then(|e| e.eval())
            .or_else(|| bound_error.and_then(|m| m.get()))
            .or_else(|| validate.as_ref().and_then(|v| v()))
    })
}

impl<T: Clone + PartialEq + 'static> InputOptions<T> {
    #[inline]
    pub(crate) fn insert<W: Widget>(
        self,
        tree: &mut UiTree,
        binding: Binding<T>,
        inner: W,
    ) -> NodeId {
        self.insert_boxed(tree, binding, Box::new(inner), SmallVec::new())
    }

    /// Like [`insert`](Self::insert), for editors with child views.
    #[inline]
    pub(crate) fn insert_with_children<W: Widget>(
        self,
        tree: &mut UiTree,
        binding: Binding<T>,
        inner: W,
        children: SmallVec<[NodeId; 8]>,
    ) -> NodeId {
        self.insert_boxed(tree, binding, Box::new(inner), children)
    }

    // Kept out of the builders that call it, once per value type (independent of widget type).
    #[inline(never)]
    fn insert_boxed(
        mut self,
        tree: &mut UiTree,
        binding: Binding<T>,
        inner: Box<dyn Widget>,
        children: SmallVec<[NodeId; 8]>,
    ) -> NodeId {
        let bound_error = binding.error_signal();
        let validators = std::mem::take(&mut self.validator);
        let app_error = Rc::new(self.error.take());
        let validate: Option<ErrorReader> = (!validators.is_empty()).then(|| {
            let model = binding.clone();
            Rc::new(move || model.with(|v| validators.iter().find_map(|check| check(v).err())))
                as ErrorReader
        });
        let sync_error = make_sync_error(app_error.clone(), bound_error, validate);
        let check = self
            .check
            .take()
            .map(|start| start(binding.clone(), sync_error.clone()));
        let value: Box<dyn Value> = Box::new(Model {
            binding,
            change: self.change.take(),
            missing: self.missing.take(),
        });
        let options = Shown {
            label: self.label,
            hint: self.hint,
            submit: self.submit,
            counter: self.counter,
            report: self.report,
            invalid: self.invalid,
            required: self.required,
            custom: self.custom,
            focus: self.focus,
            natural_height: self.natural_height,
            resets: self.resets,
        };
        finish_insert(
            tree,
            inner,
            value,
            options,
            self.touched.take(),
            app_error,
            check,
            sync_error,
            children,
        )
    }
}

/// The part of [`InputOptions::insert`] that does not depend on the value or widget type.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn finish_insert(
    tree: &mut UiTree,
    inner: Box<dyn Widget>,
    value: Box<dyn Value>,
    options: Shown,
    touched: Option<RwSignal<bool>>,
    app_error: Rc<Option<ReactiveProp<Option<ValidationError>>>>,
    check: Option<(RwSignal<CheckState>, Debounced)>,
    sync_error: ErrorReader,
    children: SmallVec<[NodeId; 8]>,
) -> NodeId {
    if options.required && options.label.is_none() {
        // Whoever draws the label, `field`, is to show the marker.
        UNMARKED.set(true);
    }
    let locale = tree.language_tag().map(|_| tree.localization().clone());
    let touched = touched.unwrap_or_else(|| signal(false));
    let control = build_control(
        locale, inner, value, options, touched, app_error, check, sync_error,
    );
    place(tree, control, children)
}

#[allow(clippy::too_many_arguments)]
fn build_control<I: Widget + ?Sized>(
    locale: Option<Localization>,
    inner: Box<I>,
    value: Box<dyn Value>,
    options: Shown,
    touched: RwSignal<bool>,
    app_error: Rc<Option<ReactiveProp<Option<ValidationError>>>>,
    check: Option<(RwSignal<CheckState>, Debounced)>,
    sync_error: ErrorReader,
) -> InputControl<I> {
    let error: ErrorReader = match &check {
        None => sync_error,
        Some((state, _)) => {
            let state = *state;
            Rc::new(move || {
                sync_error().or_else(|| match state.get() {
                    CheckState::Failed(error) => Some(error),
                    _ => None,
                })
            })
        }
    };
    InputControl {
        node: Rc::new(Cell::new(NodeId::default())),
        locale,
        editor_height: None,
        narrowed: None,
        inner,
        value,
        options,
        touched,
        app_error,
        registration: None,
        check,
        error,
        label: String::new(),
        hint: String::new(),
        counter: String::new(),
        failure: None,
        message: None,
        pending: false,
        lines: Vec::new(),
        label_width: 0.0,
        counter_width: 0.0,
        composing: false,
        preedit_base: None,
        pending_change: false,
        top: 0.,
        bottom: 0.,
        decoration_changed: false,
    }
}

#[cfg(test)]
impl<T: Clone + PartialEq + 'static> InputOptions<T> {
    fn wrap<I: Widget + ?Sized>(
        mut self,
        locale: Option<Localization>,
        binding: Binding<T>,
        inner: Box<I>,
    ) -> InputControl<I> {
        let bound_error = binding.error_signal();
        let validators = std::mem::take(&mut self.validator);
        let app_error = Rc::new(self.error.take());
        let validate: Option<ErrorReader> = (!validators.is_empty()).then(|| {
            let model = binding.clone();
            Rc::new(move || model.with(|v| validators.iter().find_map(|check| check(v).err())))
                as ErrorReader
        });
        let sync_error = make_sync_error(app_error.clone(), bound_error, validate);
        let check = self
            .check
            .take()
            .map(|start| start(binding.clone(), sync_error.clone()));
        let value: Box<dyn Value> = Box::new(Model {
            binding,
            change: self.change.take(),
            missing: self.missing.take(),
        });
        let options = Shown {
            label: self.label,
            hint: self.hint,
            submit: self.submit,
            counter: self.counter,
            report: self.report,
            invalid: self.invalid,
            required: self.required,
            custom: self.custom,
            focus: self.focus,
            natural_height: self.natural_height,
            resets: self.resets,
        };
        let touched = self.touched.take().unwrap_or_else(|| signal(false));
        build_control(
            locale, inner, value, options, touched, app_error, check, sync_error,
        )
    }
}

/// Puts a wrapped editor in the tree and in the form being built.
fn place(
    tree: &mut UiTree,
    mut control: InputControl<dyn Widget>,
    children: SmallVec<[NodeId; 8]>,
) -> NodeId {
    let registration = current().map(|form| control.join(&form, false));
    let node = control.node.clone();
    let id = tree.insert_widget(control, children);
    node.set(id);
    if let Some(registration) = registration {
        registration.id.set(Some(id));
    }
    id
}

/// Whether the value differs from what it was, and putting that back.
type Baseline = (Box<dyn Fn() -> bool>, Box<dyn Fn()>);

/// A value as it was, to tell later whether it changed.
type Snapshot = Box<dyn Any>;

/// The bound value and what needs its type.
trait Value {
    fn snapshot(&self) -> Snapshot;
    fn differs(&self, old: &dyn Any) -> bool;
    fn has_change(&self) -> bool;
    /// Calls the change handler with the value.
    fn change(&mut self, cx: &mut Cx<'_>);
    /// Whether the value is what the required rule asks for.
    fn missing(&self) -> bool;
    /// Against the value of this moment.
    fn baseline(&self) -> Baseline;
}

struct Model<T: 'static> {
    binding: Binding<T>,
    change: Option<Change<T>>,
    missing: Option<Missing<T>>,
}

impl<T: Clone + PartialEq + 'static> Value for Model<T> {
    fn snapshot(&self) -> Snapshot {
        Box::new(self.binding.get())
    }
    fn differs(&self, old: &dyn Any) -> bool {
        old.downcast_ref::<T>()
            .is_some_and(|old| self.binding.with(|new| new != old))
    }
    fn has_change(&self) -> bool {
        self.change.is_some()
    }
    fn change(&mut self, cx: &mut Cx<'_>) {
        if let Some(change) = &mut self.change {
            change(self.binding.get(), cx);
        }
    }
    fn missing(&self) -> bool {
        self.missing
            .as_ref()
            .is_some_and(|missing| self.binding.with(|value| missing(value)))
    }
    fn baseline(&self) -> Baseline {
        let initial = reactive::untracked(|| self.binding.get());
        let (dirty, reset) = (self.binding.clone(), self.binding.clone());
        let baseline = initial.clone();
        (
            Box::new(move || dirty.with(|v| *v != baseline)),
            Box::new(move || reset.set(initial.clone())),
        )
    }
}

/// What of [`InputOptions`] the control keeps: none of it needs the value.
struct Shown {
    label: Option<TextSource>,
    hint: Option<TextSource>,
    submit: Option<Submit>,
    counter: Option<TextSource>,
    report: Option<RwSignal<bool>>,
    invalid: Option<Rc<Cell<bool>>>,
    required: bool,
    custom: bool,
    focus: Option<NodeRef>,
    natural_height: bool,
    resets: Option<RwSignal<u32>>,
}

/// Decorate the actual leaf. Its node ID, focus, hit testing and semantics
/// remain on the editor whether or not a caption is present.
struct InputControl<I: ?Sized> {
    /// This widget's node, to ask the tree how its height was set.
    node: Rc<Cell<NodeId>>,
    locale: Option<Localization>,
    /// Height of a single-line editor. `None` fills the node.
    editor_height: Option<f64>,
    /// The editor's width and the field's, when the message made the field the wider one.
    narrowed: Option<(f64, f64)>,
    inner: Box<I>,
    value: Box<dyn Value>,
    options: Shown,
    touched: RwSignal<bool>,
    /// The error the application sets, apart from what the rules find.
    app_error: Rc<Option<ReactiveProp<Option<ValidationError>>>>,
    registration: Option<Rc<Registration>>,
    check: Option<(RwSignal<CheckState>, Debounced)>,
    error: ErrorReader,
    label: String,
    hint: String,
    counter: String,
    /// The error on show.
    failure: Option<ValidationError>,
    /// Its text in the current locale.
    message: Option<String>,
    pending: bool,
    /// The message or hint, wrapped to the width.
    lines: Vec<String>,
    label_width: f64,
    counter_width: f64,
    composing: bool,
    preedit_base: Option<Snapshot>,
    pending_change: bool,
    top: f64,
    bottom: f64,
    decoration_changed: bool,
}

fn worded(locale: Option<&Localization>, error: &ValidationError) -> String {
    match locale {
        Some(locale) => error.message_in(locale),
        None => error.message.clone(),
    }
}

/// Splits `text` so every line is at most `width` wide.
fn wrap(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> Vec<String> {
    if measure(text) <= width {
        return vec![text.to_owned()];
    }
    let joined = crate::rich_text::collapsed(text);
    sagui_core::line_break::wrap(&joined, true, &|s| measure(s) <= width)
        .into_iter()
        .map(|r| joined[r].to_string())
        .collect()
}

impl<I: Widget + ?Sized> InputControl<I> {
    fn join(&mut self, form: &FormState, late: bool) -> Rc<Registration> {
        let (dirty, reset) = self.value.baseline();
        let invalid = self.error.clone();
        let registration = Rc::new(Registration {
            id: Cell::new(None),
            touched: self.touched,
            invalid: Box::new(move || invalid().is_some()),
            reset,
            resets: self.options.resets,
            dirty,
            check: self.check.clone(),
            focus: self.options.focus.clone(),
            bounds: Cell::new(Rect::ZERO),
            unplaced: Cell::new(late),
        });
        form.0
            .fields
            .borrow_mut()
            .push(Rc::downgrade(&registration));
        self.registration = Some(registration.clone());
        registration
    }
    /// Reads what is shown around the editor. Returns whether it changed.
    fn refresh(&mut self) -> bool {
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
        let counter = self
            .options
            .counter
            .as_ref()
            .map(TextSource::eval)
            .unwrap_or_default();
        // Read even outside a form, so that joining one later needs no new subscription.
        let touched = self.touched.get();
        let show = match &self.registration {
            // Outside a form only "required" waits, see `unvisited`.
            None => true,
            Some(field) => touched || self.options.custom && (field.dirty)(),
        };
        let pending = self
            .check
            .as_ref()
            .is_some_and(|(state, _)| state.with(|s| *s == CheckState::Pending));
        let unvisited = self.registration.is_none() && !touched;
        let failure = if show && !pending {
            (self.error)().filter(|error| !(unvisited && self.waits(error)))
        } else {
            None
        };
        let message = failure
            .as_ref()
            .map(|error| worded(self.locale.as_ref(), error));
        let changed = self.label != label
            || self.hint != hint
            || self.counter != counter
            || self.pending != pending
            || self.message != message;
        self.label = label;
        self.hint = hint;
        self.counter = counter;
        self.pending = pending;
        self.failure = failure;
        self.message = message;
        if let Some(report) = self.options.report {
            let invalid = self.message.is_some();
            if reactive::untracked(|| report.get()) != invalid {
                report.set(invalid);
            }
        }
        if let Some(flag) = &self.options.invalid {
            flag.set(self.message.is_some());
        }
        changed
    }
    /// Whether `error` is not to show on a standalone field nobody has touched: the
    /// required rule, and what other rules say about the value that is missing.
    fn waits(&self, error: &ValidationError) -> bool {
        // By its key, which is how the error of `#[form(required)]` arrives too.
        error.key == Some(Message::Required)
            || self.value.missing()
                && self
                    .app_error
                    .as_ref()
                    .as_ref()
                    .and_then(|e| e.eval())
                    .is_none()
    }
    fn text(&self, key: Message, fallback: &'static str) -> String {
        self.locale
            .as_ref()
            .map_or(fallback, |l| l.message(key))
            .to_owned()
    }
    /// The line under the editor and whether it is an error.
    fn note(&self) -> Option<(String, bool)> {
        match &self.message {
            _ if self.pending => Some((self.text(Message::Checking, "Checking…"), false)),
            Some(message) => Some((message.clone(), true)),
            None => (!self.hint.is_empty()).then(|| (self.hint.clone(), false)),
        }
    }
    fn editor_rect(&self, bounds: Rect) -> Rect {
        let y0 = (bounds.y0 + self.top).min(bounds.y1);
        let mut y1 = bounds.y1 - self.bottom;
        if let Some(height) = self.editor_height {
            // Surplus height stays below the message.
            y1 = y1.min(y0 + height);
        }
        let mut x1 = bounds.x1;
        if let Some((editor, field)) = self.narrowed
            && bounds.width() <= field + 0.5
        {
            // Stretched further than it asked, the field gives the editor all of it.
            x1 = x1.min(bounds.x0 + editor);
        }
        Rect::new(bounds.x0, y0, x1, y1.max(y0))
    }
    /// Left once, changed by the user, or asked to submit. A form's registration
    /// shares the flag.
    fn touch(&self) {
        self.touched.set_if_changed(true);
    }
    fn value_before(&self) -> Option<Snapshot> {
        let wanted = self.registration.is_some()
            || self.value.has_change()
            || !reactive::untracked(|| self.touched.get());
        wanted.then(|| self.value.snapshot())
    }
    fn notify(&mut self, cx: &mut Cx<'_>, before: Option<Snapshot>) {
        if let Some(old) = before
            && self.value.differs(&*old)
        {
            self.touch();
            self.value.change(cx);
        }
    }
}

#[cfg(feature = "a11y")]
impl<I: Widget + ?Sized> InputControl<I> {
    /// Required, invalid and the hint or error text.
    fn describe_state(&self, node: &mut sagui_core::accesskit::Node) {
        if self.options.required {
            node.set_required();
        }
        if let Some((note, error)) = self.note() {
            if error {
                node.set_invalid(sagui_core::accesskit::Invalid::True);
            }
            // After a name already put there.
            match node.description() {
                Some(name) => node.set_description(format!("{name}. {note}")),
                None => node.set_description(note),
            }
        }
    }
}

impl<I: Widget + ?Sized> Widget for InputControl<I> {
    fn set_sensitive_redaction(&mut self, enabled: bool) {
        self.inner.set_sensitive_redaction(enabled);
    }
    fn set_disabled(&mut self, disabled: bool) {
        self.inner.set_disabled(disabled);
    }
    fn preview_key(&mut self, key: Key, modifiers: sagui_core::event::Modifiers) -> bool {
        self.inner.preview_key(key, modifiers)
    }
    fn focused_by_tab(&mut self) {
        self.inner.focused_by_tab();
    }
    fn wants_focus_on_press(&self) -> bool {
        self.inner.wants_focus_on_press()
    }
    fn keeps_focus_on_press(&self, pos: Point, b: Rect) -> bool {
        self.inner.keeps_focus_on_press(pos, self.editor_rect(b))
    }

    fn debug_name(&self) -> &'static str {
        self.inner.debug_name()
    }
    // What a custom control's field says belongs on the control itself.
    #[cfg(feature = "a11y")]
    fn decorates_content(&self) -> bool {
        self.options.custom
    }

    #[cfg(feature = "a11y")]
    fn decorate_content(&self, node: &mut sagui_core::accesskit::Node, first: bool) {
        if !first {
            return;
        }
        if !self.label.is_empty() {
            match node.label() {
                None | Some("") => node.set_label(self.label.clone()),
                // It has a name of its own: say which field it is for too.
                Some(_) => node.set_description(self.label.clone()),
            }
        }
        self.describe_state(node);
    }

    fn localization_changed(&mut self, l: &Localization) {
        self.locale = Some(l.clone());
        self.message = self.failure.as_ref().map(|e| e.message_in(l));
        self.inner.localization_changed(l);
    }
    fn initial_flags(&self) -> NodeFlags {
        let mut flags = self.inner.initial_flags();
        flags.set(NodeFlags::CAPTIONED, self.options.label.is_some());
        flags
    }
    fn prefers_fill_width(&self) -> bool {
        self.inner.prefers_fill_width()
    }
    fn cursor(&self) -> Option<CursorType> {
        self.inner.cursor()
    }
    fn child_clip(&self, b: Rect, index: usize) -> Option<sagui_core::tree::ChildClip> {
        self.inner.child_clip(self.editor_rect(b), index)
    }
    fn blocks_outside_press(&self) -> bool {
        self.inner.blocks_outside_press()
    }
    fn scrolls_when_short(&self) -> bool {
        self.inner.scrolls_when_short()
    }
    fn unfit_width(&self) -> f64 {
        self.inner.unfit_width()
    }
    fn hit_test_overlay(&self, b: Rect, p: Point) -> bool {
        self.inner.hit_test_overlay(self.editor_rect(b), p)
    }
    fn hit_test_visible(&self) -> bool {
        self.inner.hit_test_visible()
    }
    fn is_collapsed(&self) -> bool {
        self.inner.is_collapsed()
    }
    fn is_child_visible(&self, index: usize) -> bool {
        self.inner.is_child_visible(index)
    }
    fn update_dynamic_children(&mut self, tree: &mut UiTree, id: NodeId) -> bool {
        self.inner.update_dynamic_children(tree, id)
    }
    fn semantic_leaf(&self) -> bool {
        self.inner.semantic_leaf()
    }
    fn scroll_to_rect(&mut self, viewport: Rect, target: Rect) -> bool {
        self.inner.scroll_to_rect(viewport, target)
    }
    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, role: sagui_core::accesskit::Role, name: &str) -> Vec<usize> {
        self.inner.find_virtual_items(role, name)
    }
    #[cfg(feature = "a11y")]
    fn reveal_virtual_item(&mut self, index: usize) {
        self.inner.reveal_virtual_item(index);
    }
    #[cfg(feature = "a11y")]
    fn named_role(&self) -> Option<sagui_core::accesskit::Role> {
        self.inner.named_role()
    }
    #[cfg(feature = "a11y")]
    fn semantic_children(&self, b: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        self.inner.semantic_children(self.editor_rect(b))
    }
    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        let before = self.value_before();
        self.inner.on_child_action(cx, key, action);
        self.notify(cx, before);
    }
    fn paint_overlay(&self, cx: &mut PaintCx<'_>, b: Rect, state: NodeFlags) {
        self.inner.paint_overlay(cx, self.editor_rect(b), state);
    }
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.decoration_changed {
            ReactiveInvalidation::Layout
        } else {
            self.inner.reactive_invalidation()
        }
    }
    fn has_pending_change(&self) -> bool {
        self.pending_change || self.inner.has_pending_change()
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        // Direct user edits and application writes have already changed the
        // binding before this pass. Context-menu edits are applied inside it.
        let before = reactive::untracked(|| self.value_before());
        let (changed, mut deps) = self.inner.update_reactive();
        self.pending_change =
            changed && before.is_some_and(|old| reactive::untracked(|| self.value.differs(&*old)));
        let (decoration_changed, more) = reactive::track_reads(|| self.refresh());
        deps.extend(more);
        self.decoration_changed = decoration_changed;
        (changed || decoration_changed, deps)
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        if self.registration.is_none()
            && let Some(form) = current()
        {
            let registration = self.join(&form, true);
            registration.id.set(Some(self.node.get()));
            reactive::untracked(|| self.refresh());
        }
        let typography = cx.theme().typography;
        let gap = f64::from(cx.theme().metrics.gap_label);
        let line = f64::from(typography.label.line_height);
        let style = typography.label;
        let font = FontSpec::new(FontFamily::System, style.weight);
        self.label_width = cx
            .measure_text_styled(&self.label, style.size.into(), &font)
            .width;
        self.counter_width = if self.counter.is_empty() {
            0.
        } else {
            cx.measure_text(&self.counter, typography.caption.size.into())
                .width
        };
        self.top = if self.label.is_empty() {
            0.
        } else {
            line + gap
        };
        let caption = f64::from(typography.caption.size);
        let note_line = f64::from(typography.caption.line_height);
        // Above and below the editor it is left what the label and the message do not take.
        let room = |extra: f64| {
            BoxConstraints::new(
                Size::new(c.min.width, (c.min.height - extra).max(0.)),
                Size::new(c.max.width, (c.max.height - extra).max(0.)),
            )
        };
        let mut size = self.inner.measure(cx, children, room(self.top));
        // Along a row nothing limits the width, and a message must not push the
        // neighbours away: it wraps under the control, or a little wider than it.
        let offered = if c.max.width.is_finite() && !cx.in_line() {
            c.max.width
        } else {
            size.width
                .max(5. * f64::from(cx.theme().metrics.control_height))
                .min(c.max.width)
        };
        self.lines = match self.note() {
            Some((note, _)) => {
                let mut width = offered;
                if !self.counter.is_empty() {
                    width -= self.counter_width + gap;
                }
                wrap(&note, width.max(1.), |s| cx.measure_text(s, caption).width)
            }
            None => Vec::new(),
        };
        let rows = self.lines.len().max(usize::from(!self.counter.is_empty()));
        self.bottom = if rows == 0 {
            0.
        } else {
            gap + rows as f64 * note_line
        };
        let extra = self.top + self.bottom;
        if self.bottom > 0. && c.max.height.is_finite() {
            size = self.inner.measure(cx, children, room(extra));
        }
        // A message under a narrow editor takes the width on offer. The field grows
        // for it, not the editor.
        let beside = if self.counter.is_empty() {
            0.
        } else {
            self.counter_width + gap
        };
        let note_width = self
            .lines
            .iter()
            .map(|s| cx.measure_text(s, caption).width + beside)
            .fold(0., f64::max)
            .min(offered);
        let width = size.width.max(note_width);
        self.narrowed = (width > size.width + 0.5).then_some((size.width, width));
        // Height the app asked for (`height`, `min_size`) goes to the editor, as does a
        // tight parent such as the window. Flex shares and stretching do not.
        let node = self.node.get();
        let (low, high) = cx.flex_limits(node, true);
        let asked = low == high || (cx.flex(node) == 0. && c.min.height > 0.);
        self.editor_height = (self.options.natural_height && !asked).then_some(size.height);
        c.constrain(Size::new(width, size.height + extra))
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(registration) = &self.registration {
            registration.bounds.set(bounds);
        }
        self.inner.arrange(cx, children, self.editor_rect(bounds));
    }
    fn tick(&mut self, now: Duration) -> (bool, bool) {
        self.inner.tick(now)
    }
    fn control_box(&self, size: Size) -> (f64, f64) {
        let editor = self.editor_rect(Rect::from_origin_size(Point::ZERO, size));
        let (top, height) = self.inner.control_box(editor.size());
        (editor.y0 + top, height)
    }
    fn claims_touch_drag(&self, p: Point, dx: f64, dy: f64, b: Rect) -> bool {
        self.inner.claims_touch_drag(p, dx, dy, self.editor_rect(b))
    }
    fn ime_cursor_area(&self, b: Rect) -> Option<Rect> {
        self.inner.ime_cursor_area(self.editor_rect(b))
    }
    fn text_input_kind(&self) -> TextInputKind {
        self.inner.text_input_kind()
    }
    fn touch_info(&self, b: Rect) -> sagui_core::tree::TouchInfo {
        self.inner.touch_info(self.editor_rect(b))
    }
    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        self.inner.text_input_state()
    }
    fn paint_bounds(&self, bounds: Rect) -> Rect {
        let own = self.inner.paint_bounds(self.editor_rect(bounds));
        bounds.inflate(4., 4.).union(own)
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let editor = self.editor_rect(bounds);
        let theme = cx.theme();
        let (c, typography) = (theme.colors, theme.typography);
        let (radius, gap) = (theme.input.radius, f64::from(theme.metrics.gap_label));
        self.inner.paint(cx, editor, state);
        // An editor with a frame of its own shows the error in it.
        if self.message.is_some() && self.options.invalid.is_none() {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(editor, f64::from(radius)),
                c.danger,
                1.0,
            );
        }
        let disabled = state.contains(NodeFlags::DISABLED);
        cx.with_clip(bounds, |cx| {
            if !self.label.is_empty() {
                let style = typography.label;
                let size = f64::from(style.size);
                let font = FontSpec::new(FontFamily::System, style.weight);
                let y = bounds.y0 + (f64::from(style.line_height) - size * 1.33) * 0.5;
                let ink = if disabled { c.disabled_text } else { c.text };
                cx.draw_text_styled(
                    self.label.clone(),
                    Point::new(bounds.x0, y),
                    size,
                    font.clone(),
                    ink,
                );
                if self.options.required {
                    let width = self.label_width;
                    cx.draw_text(
                        self.text(Message::RequiredMarker, "(required)"),
                        Point::new(bounds.x0 + width + gap, y),
                        size,
                        if disabled { c.disabled_text } else { c.muted },
                    );
                }
            }
            let style = typography.caption;
            let (size, line) = (f64::from(style.size), f64::from(style.line_height));
            let y = editor.y1 + gap + (line - size * 1.33) * 0.5;
            let color = match self.note() {
                Some((_, true)) => c.danger,
                _ => c.muted,
            };
            for (row, text) in self.lines.iter().enumerate() {
                let origin = Point::new(bounds.x0, y + row as f64 * line);
                cx.draw_text(text.clone(), origin, size, color);
            }
            if !self.counter.is_empty() {
                let origin = Point::new(bounds.x1 - self.counter_width, y);
                cx.draw_text(self.counter.clone(), origin, size, c.muted);
            }
        });
    }
    /// The field counts as visited once focus is out of its editor, its
    /// buttons and its popups.
    fn focus_left(&mut self, cx: &mut Cx<'_>) {
        self.touch();
        self.inner.focus_left(cx);
    }
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, b: Rect, state: NodeFlags) -> Propagation {
        if matches!(event, Event::PendingChange) {
            let own = std::mem::take(&mut self.pending_change);
            if self.inner.has_pending_change() {
                let before = self.value_before().filter(|_| !own);
                self.inner.event(cx, event, self.editor_rect(b), state);
                self.notify(cx, before);
            }
            if own {
                self.touch();
                self.value.change(cx);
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
                if let Some((_, check)) = &self.check {
                    check.flush();
                }
                let was_composing = std::mem::take(&mut self.composing);
                self.preedit_base = None;
                if was_composing {
                    None
                } else {
                    self.value_before()
                }
            }
            // A move changes a value only by dragging it, which a slider claims and a
            // text does not.
            Event::PointerMove { pos, .. }
                if self
                    .inner
                    .claims_touch_drag(*pos, 1.0, 1.0, self.editor_rect(b)) =>
            {
                self.value_before()
            }
            // Nothing to compare after these, so the value is not copied.
            Event::PointerMove { .. }
            | Event::PointerLeave
            | Event::FocusGained
            | Event::DragStart
            | Event::DragOver(_)
            | Event::DragLeave
            | Event::DragScroll { .. }
            | Event::FilesHovered { .. } => None,
            _ => self.value_before(),
        };
        let result = self.inner.event(cx, event, self.editor_rect(b), state);
        self.notify(cx, before);
        if enter && result == Propagation::Continue && self.options.submit.is_some() {
            self.touch();
            if let Some((_, check)) = &self.check {
                check.flush();
            }
            let pending = self
                .check
                .as_ref()
                .is_some_and(|(state, _)| state.with(|s| *s == CheckState::Pending));
            if (self.error)().is_none()
                && !pending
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
        if !self.options.custom {
            self.describe_state(&mut node);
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

#[cfg(all(test, feature = "a11y"))]
mod forwarding {
    use super::*;
    use sagui_core::accesskit::{Node, Role};
    use sagui_core::tree::{ChildClip, SemanticChild, TextInputKind};

    /// Answers every query of the trait with something other than the default.
    #[derive(Default)]
    struct Probe {
        revealed: Vec<usize>,
        redacted: bool,
    }

    impl Widget for Probe {
        fn set_sensitive_redaction(&mut self, enabled: bool) {
            self.redacted = enabled;
        }
        fn initial_flags(&self) -> NodeFlags {
            NodeFlags::FOCUSABLE
        }
        fn child_clip(&self, bounds: Rect, _: usize) -> Option<ChildClip> {
            Some(ChildClip::rect(bounds))
        }
        fn blocks_outside_press(&self) -> bool {
            false
        }
        fn scrolls_when_short(&self) -> bool {
            true
        }
        fn unfit_width(&self) -> f64 {
            7.0
        }
        fn hit_test_overlay(&self, _: Rect, _: Point) -> bool {
            true
        }
        fn hit_test_visible(&self) -> bool {
            false
        }
        fn debug_name(&self) -> &'static str {
            "Probe"
        }
        fn prefers_fill_width(&self) -> bool {
            true
        }
        fn is_collapsed(&self) -> bool {
            true
        }
        fn is_child_visible(&self, _: usize) -> bool {
            false
        }
        fn has_pending_change(&self) -> bool {
            true
        }
        fn reactive_invalidation(&self) -> ReactiveInvalidation {
            ReactiveInvalidation::PaintOnly
        }
        fn cursor(&self) -> Option<CursorType> {
            Some(CursorType::Text)
        }
        fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
            c.min
        }
        fn paint_bounds(&self, bounds: Rect) -> Rect {
            bounds.inflate(50.0, 50.0)
        }
        fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
        fn claims_touch_drag(&self, _: Point, _: f64, _: f64, _: Rect) -> bool {
            true
        }
        fn named_role(&self) -> Option<Role> {
            Some(Role::Image)
        }
        fn scroll_to_rect(&mut self, _: Rect, _: Rect) -> bool {
            true
        }
        fn find_virtual_items(&self, _: Role, _: &str) -> Vec<usize> {
            vec![3]
        }
        fn reveal_virtual_item(&mut self, index: usize) {
            self.revealed.push(index);
        }
        fn semantic_leaf(&self) -> bool {
            true
        }
        fn semantic_children(&self, bounds: Rect) -> Vec<SemanticChild> {
            vec![SemanticChild::new("a", bounds, Node::new(Role::Button))]
        }
        fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
            Some(bounds)
        }
        fn text_input_kind(&self) -> TextInputKind {
            TextInputKind::Code
        }
        fn tick(&mut self, _: Duration) -> (bool, bool) {
            (true, true)
        }
    }

    #[test]
    fn the_wrapper_answers_as_the_widget_it_wraps() {
        let mut control = InputOptions::default().wrap(
            None,
            sagui_core::reactive::Bind::bind(signal(false)),
            Box::new(Probe::default()),
        );
        let area = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(control.initial_flags(), NodeFlags::FOCUSABLE);
        assert!(control.child_clip(area, 0).is_some());
        assert!(!control.blocks_outside_press());
        assert!(control.scrolls_when_short());
        assert_eq!(control.unfit_width(), 7.0);
        assert!(control.hit_test_overlay(area, Point::ZERO));
        assert!(!control.hit_test_visible());
        assert_eq!(control.debug_name(), "Probe");
        assert!(control.prefers_fill_width());
        assert!(control.is_collapsed());
        assert!(!control.is_child_visible(0));
        assert!(control.has_pending_change());
        assert_eq!(
            control.reactive_invalidation(),
            ReactiveInvalidation::PaintOnly
        );
        assert_eq!(control.cursor(), Some(CursorType::Text));
        assert!(control.paint_bounds(area).x0 <= -50.0);
        assert!(control.claims_touch_drag(Point::ZERO, 1.0, 0.0, area));
        assert_eq!(control.named_role(), Some(Role::Image));
        assert!(control.scroll_to_rect(area, area));
        assert_eq!(control.find_virtual_items(Role::Button, "a"), [3]);
        control.reveal_virtual_item(3);
        assert_eq!(control.inner.revealed, [3]);
        assert!(control.semantic_leaf());
        assert_eq!(control.semantic_children(area).len(), 1);
        assert_eq!(control.ime_cursor_area(area), Some(area));
        assert_eq!(control.text_input_kind(), TextInputKind::Code);
        assert_eq!(control.tick(Duration::ZERO), (true, true));
        control.set_sensitive_redaction(true);
        assert!(control.inner.redacted);
    }
}

#[cfg(test)]
mod wrapping {
    #[test]
    fn a_hint_breaks_a_path_at_its_slashes() {
        let by_chars = |s: &str| s.chars().count() as f64;
        assert_eq!(
            super::wrap("put it in C:/Users/maria", 10.0, by_chars),
            ["put it in", "C:/Users/", "maria"]
        );
    }
}

#[cfg(test)]
mod keyboard_kind {
    use crate::{code_box, multi_line_text_box, numeric_up_down, password_box, text_box};
    use sagui_core::reactive::signal;
    use sagui_core::tree::{TextInputKind, UiTree, View};

    fn focused(view: impl View) -> (Option<TextInputKind>, UiTree) {
        let mut tree = UiTree::new();
        let root = view.build(&mut tree);
        tree.set_root(root);
        tree.layout(sagui_core::geometry::Size::new(400.0, 300.0));
        tree.focus_next();
        let kind = tree.ime_cursor_area().map(|_| tree.text_input_kind());
        (kind, tree)
    }

    #[test]
    fn a_field_says_what_it_takes_and_a_read_only_one_nothing() {
        let text = signal(String::new());
        assert_eq!(focused(text_box(text)).0, Some(TextInputKind::Text));
        assert_eq!(focused(password_box(text)).0, Some(TextInputKind::Password));
        assert_eq!(
            focused(multi_line_text_box(text)).0,
            Some(TextInputKind::Multiline)
        );
        assert_eq!(focused(code_box(text)).0, Some(TextInputKind::Code));
        let number = signal(1.0);
        assert_eq!(
            focused(numeric_up_down(number)).0,
            Some(TextInputKind::Text)
        );
        assert_eq!(
            focused(numeric_up_down(number).range(0.0, 9.0)).0,
            Some(TextInputKind::Decimal)
        );
        let unsigned = signal(1u32);
        assert_eq!(
            focused(numeric_up_down(unsigned)).0,
            Some(TextInputKind::Decimal)
        );
        assert_eq!(
            focused(numeric_up_down(number).range(-1.0, 9.0)).0,
            Some(TextInputKind::Text)
        );
        assert_eq!(focused(text_box(text).read_only(true)).0, None);
        assert_eq!(focused(numeric_up_down(number).read_only(true)).0, None);
        assert_eq!(focused(text_box(text).enabled(false)).0, None);
    }
}
