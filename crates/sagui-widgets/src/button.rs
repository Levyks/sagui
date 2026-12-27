use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::{FontFamily, FontSpec, FontWeight, Theme};
use sagui_core::tree::{
    Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, ViewExt, Widget,
};
use smallvec::SmallVec;
use std::rc::Rc;
use std::time::Duration;

pub(crate) type ClickHandler = BoxFn<dyn FnMut(&mut Cx<'_>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ButtonVariant {
    #[default]
    Secondary,
    Primary,
    Quiet,
    Link,
}
#[derive(Clone, Copy, Debug)]
pub struct ButtonStyle {
    /// The fill behind the label.
    pub background: Color,
    /// The colour of the label and icon.
    pub foreground: Color,
    /// The colour of the outline, or `None` for no outline.
    pub border: Option<Color>,
    pub radius: f64,
}
type ButtonPainter =
    BoxFn<dyn Fn(ButtonStyle, &sagui_core::style::Theme, NodeFlags) -> ButtonStyle>;
type DrawIcon = fn(&mut PaintCx<'_>, Icon, Rect, Color);
fn paint_icon(cx: &mut PaintCx<'_>, icon: Icon, rect: Rect, color: Color) {
    cx.draw_icon(icon, rect, color);
}
type Spinner = (
    fn(Duration) -> f64,
    fn(&mut PaintCx<'_>, Point, f64, f64, Color),
);

/// See [`button`].
pub struct Button(Box<ButtonParts>);
boxed_builder!(Button, ButtonParts);

#[doc(hidden)]
pub struct ButtonParts {
    variant: ButtonVariant,
    destructive: bool,
    style: Option<ButtonPainter>,
    content: Option<sagui_core::tree::AnyView>,
    action: Option<sagui_core::command::UiAction>,

    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    text_key: Option<Message>,
    /// `None` follows the theme, as do `padding` and `corner_radius`.
    font_size: Option<ReactiveProp<f64>>,
    padding: Option<ReactiveProp<Insets>>,
    corner_radius: Option<ReactiveProp<f64>>,
    icon: Option<Icon>,
    trailing_icon: Option<Icon>,
    /// Set by `icon`, `trailing_icon`, `icon_button`, and `UiAction` so apps
    /// without vector icons on buttons do not link `PaintCx::draw_icon`.
    draw_icon: Option<DrawIcon>,
    /// The text icon of a `UiAction`, drawn before the label.
    text_icon: Option<String>,
    shortcut: Option<TextSource>,
    busy: ReactiveProp<bool>,
    /// Set by `busy`, so apps without busy buttons do not link `progress_ring::spinner`.
    spinner: Option<Spinner>,
    /// What went wrong with its [`action`](Button::action).
    /// Behind a trait, so that only a button with an action has its code.
    failure: Option<Box<dyn Failing>>,
    icon_only: bool,

    on_click: Option<ClickHandler>,
}

/// Creates a focusable, clickable `Button` (activates via left-click, Enter, or Space).
#[inline(never)]
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn button(source: impl IntoButton) -> Button {
    source.into_button()
}

pub trait IntoButton {
    fn into_button(self) -> Button;
}
impl<T: IntoTextSource> IntoButton for T {
    #[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
    fn into_button(self) -> Button {
        plain(self)
    }
}
impl IntoButton for sagui_core::command::UiAction {
    #[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
    fn into_button(self) -> Button {
        let mut button = plain(move || self.label())
            .enabled(move || self.is_enabled())
            .on_click(move || {
                self.invoke();
            });
        button.action = Some(self);
        button.icon = self.vector_icon();
        if button.icon.is_some() {
            button.draw_icon = Some(paint_icon);
        }
        button.text_icon = self.icon_text();
        button
    }
}
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
fn plain(text: impl IntoTextSource) -> Button {
    make(text.into_text_source())
}
#[inline(never)]
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
fn make(source: TextSource) -> Button {
    Button(Box::new(ButtonParts {
        variant: ButtonVariant::Secondary,
        style: None,
        content: None,
        action: None,
        destructive: false,
        modifiers: Default::default(),
        text: source,
        text_key: None,
        font_size: None,
        padding: None,
        corner_radius: None,
        icon: None,
        trailing_icon: None,
        draw_icon: None,
        text_icon: None,
        shortcut: None,
        busy: ReactiveProp::Static(false),
        spinner: None,
        failure: None,
        icon_only: false,
        on_click: None,
    }))
}

/// A square button that shows only `icon`. `name` is required: it is the
/// accessible name and the tooltip, so nobody has to guess what the icon does.
///
/// ```ignore
/// icon_button(icons::TRASH, "Delete").quiet().on_click(remove)
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn icon_button(icon: Icon, name: impl IntoTextSource) -> Button {
    let mut button = plain(name);
    let name = button.text.clone();
    button
        .modifiers
        .push(ViewExt::with_tooltip((), move || name.eval()));
    button.icon = Some(icon);
    button.draw_icon = Some(paint_icon);
    button.icon_only = true;
    button
}

/// Creates a button whose label follows a message in the tree's active locale.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn localized_button(message: Message) -> Button {
    let mut button = button("");
    button.text_key = Some(message);
    button
}

impl Button {
    #[inline(never)]
    pub fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }
    #[inline(never)]
    pub fn secondary(mut self) -> Self {
        self.variant = ButtonVariant::Secondary;
        self
    }
    #[inline(never)]
    pub fn quiet(mut self) -> Self {
        self.variant = ButtonVariant::Quiet;
        self
    }
    #[inline(never)]
    pub fn link(mut self) -> Self {
        self.variant = ButtonVariant::Link;
        self
    }
    #[inline(never)]
    pub fn danger(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// Adjusts the look. `f` receives the style the theme and variant give in
    /// the current state and returns the one to paint, so
    /// `.style(|s, _, _| ButtonStyle { radius: 0.0, ..s })` changes one value.
    /// Disabled buttons still get the disabled colours on top.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(ButtonStyle, &sagui_core::style::Theme, NodeFlags) -> ButtonStyle + 'static,
    ) -> Self {
        self.style = Some(BoxFn::new(Box::new(f)));
        self
    }
    /// The button label remains its accessible name. Content is decorative.
    #[inline(never)]
    pub fn content(mut self, view: impl View + 'static) -> Self {
        self.content = Some(view.boxed());
        self
    }
    /// An icon before the label, in the theme's icon size.
    #[inline(never)]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self.draw_icon = Some(paint_icon);
        self.text_icon = None;
        self
    }
    /// An icon after the label.
    #[inline(never)]
    pub fn trailing_icon(mut self, icon: Icon) -> Self {
        self.trailing_icon = Some(icon);
        self.draw_icon = Some(paint_icon);
        self
    }
    /// A keyboard shortcut shown after the label, such as `"Ctrl S"`, and read
    /// by assistive technology. It does not bind the key.
    #[inline(never)]
    pub fn shortcut_hint(mut self, hint: impl IntoTextSource) -> Self {
        self.shortcut = Some(hint.into_text_source());
        self
    }
    /// While `true`, a spinner takes the place of the leading icon (or of the
    /// label when there is none), the button does not respond and it is reported
    /// as disabled and busy. Its width does not change.
    #[inline(never)]
    pub fn busy(mut self, busy: impl IntoReactive<bool>) -> Self {
        self.busy = busy.into_reactive();
        self.spinner = Some((
            crate::progress_ring::spinner_phase,
            crate::progress_ring::spinner,
        ));
        self
    }

    /// Runs `action` on a click. The button is [`busy`](Self::busy) until it is
    /// over and so cannot start it twice. After a failure it has a red outline,
    /// with the message as its tooltip and for screen readers. It replaces
    /// `on_click` and `busy`. An action that takes an argument is run from
    /// `on_click` instead.
    ///
    /// ```ignore
    /// let delete = task(move |()| async move { api.delete(id).await });
    /// button("Delete stream").danger().action(delete)
    /// ```
    #[inline(never)]
    pub fn action<T: 'static>(mut self, action: crate::Action<(), T>) -> Self {
        let name = self.icon_only.then(|| self.text.clone());
        self.modifiers.push(ViewExt::with_tooltip((), move || {
            action
                .error()
                .filter(|message| !message.is_empty())
                .or_else(|| name.as_ref().map(TextSource::eval))
                .unwrap_or_default()
        }));
        self.failure = Some(Box::new(Failure {
            read: move || action.error(),
            message: None,
            untold: String::new(),
        }));
        self.busy(move || action.busy())
            .on_click(move || action.run(()))
    }

    #[inline(never)]
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive());
        self
    }

    #[inline(never)]
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }

    #[inline(never)]
    pub fn corner_radius(mut self, radius: impl IntoReactive<f64>) -> Self {
        self.corner_radius = Some(radius.into_reactive());
        self
    }

    #[inline(never)]
    pub fn on_click(self, mut handler: impl FnMut() + 'static) -> Self {
        self.on_click_with(move |_| handler())
    }

    #[inline(never)]
    pub fn on_click_with(mut self, handler: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.on_click = Some(BoxFn::new(Box::new(handler)));
        self
    }
}

thread_local! {
    /// How many outlined buttons the [`button_group`](crate::button_group) being
    /// built has taken in; `None` outside one.
    static GROUP: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// The buttons of that group, for it to share its width among.
    static SLOTS: std::cell::RefCell<Vec<Rc<Slot>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What a button and the group around it tell each other.
#[derive(Default)]
pub(crate) struct Slot {
    pub node: std::cell::Cell<Option<NodeId>>,
    /// How much narrower the button gets before its text is cut, and the least
    /// it can be.
    pub spare: std::cell::Cell<f64>,
    pub floor: std::cell::Cell<f64>,
    /// The whole text, while what is drawn is cut.
    pub cut: std::cell::RefCell<Option<String>>,
    /// Cuts the button's text where there is no room for all of it. Set by
    /// [`cuts_its_name`], so that a button outside a group links none of it.
    shorten: std::cell::Cell<Option<Shorten>>,
}

type Shorten = fn(&mut ButtonWidget, &mut TreeLayoutCx<'_>, f64);

/// Lets the button of `slot` end its text in an ellipsis.
pub(crate) fn cuts_its_name(slot: &Slot) {
    slot.shorten.set(Some(ButtonWidget::shorten));
}

/// Runs `build` for the children of a button group. Outlined buttons among them
/// give up their own outline to the group's; the second value says whether any did.
pub(crate) fn joined<R>(build: impl FnOnce() -> R) -> (R, bool, Vec<Rc<Slot>>) {
    let outer = GROUP.replace(Some(0));
    let outer_slots = SLOTS.take();
    let built = build();
    let taken = GROUP.replace(outer).unwrap_or(0);
    (built, taken > 0, SLOTS.replace(outer_slots))
}

/// What a button shows of the failure of its [`action`](Button::action).
trait Failing {
    /// Reads the action again. `true` if what is shown changed.
    fn update(&mut self) -> bool;
    fn localize(&mut self, localization: &Localization);
    fn mark(&self, theme: &Theme, style: &mut ButtonStyle);
    #[cfg(feature = "a11y")]
    fn describe(&self, node: &mut sagui_core::accesskit::Node);
}

struct Failure<F> {
    read: F,
    message: Option<String>,
    /// Said of a failure that has no words of its own.
    untold: String,
}

impl<F: Fn() -> Option<String>> Failing for Failure<F> {
    fn update(&mut self) -> bool {
        let message = (self.read)();
        let changed = self.message != message;
        self.message = message;
        changed
    }

    fn localize(&mut self, localization: &Localization) {
        localization
            .message(Message::ActionFailed)
            .clone_into(&mut self.untold);
    }

    fn mark(&self, theme: &Theme, style: &mut ButtonStyle) {
        if self.message.is_some() {
            style.border = Some(theme.colors.danger);
        }
    }

    #[cfg(feature = "a11y")]
    fn describe(&self, node: &mut sagui_core::accesskit::Node) {
        if let Some(message) = &self.message {
            let said = if message.is_empty() {
                &self.untold
            } else {
                message
            };
            node.set_description(said.clone());
            node.set_live(sagui_core::accesskit::Live::Polite);
        }
    }
}

struct ButtonWidget {
    /// An outlined button in a group, which draws the outline for it.
    joined: bool,
    source: Button,
    custom_content: bool,
    text: String,
    shortcut: String,
    busy: bool,
    /// Turns of the busy spinner.
    phase: f64,
    font_size: Option<f64>,
    padding: Option<Insets>,
    corner_radius: Option<f64>,
    layout_changed: bool,
    fade: Fade,
    /// Sizes of the last layout.
    content: Size,
    text_size: Size,
    lead: f64,
    shortcut_size: Size,
    trail: f64,
    /// Set in a button group.
    slot: Option<Rc<Slot>>,
    /// The text as drawn where there is no room for all of it, and its width.
    short: Option<(String, f64)>,
    /// How much of the content is cut, outside of a group.
    unfit: f64,
}

impl Button {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Button {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let text = match self.text_key {
                Some(key) => tree.localization().message(key).to_owned(),
                None => String::new(),
            };
            let action = self.action.take();
            let mut children = SmallVec::new();
            if let Some(content) = self.content.take() {
                children.push(content.build(tree));
            }
            let slot = GROUP.get().is_some().then(Rc::<Slot>::default);
            let view = ButtonWidget {
                slot: slot.clone(),
                short: None,
                unfit: 0.0,
                joined: self.variant == ButtonVariant::Secondary
                    && self.style.is_none()
                    && GROUP.with(|group| {
                        let taken = group.get();
                        group.set(taken.map(|n| n + 1));
                        taken.is_some()
                    }),
                source: self,
                custom_content: !children.is_empty(),
                text,
                shortcut: String::new(),
                busy: false,
                phase: 0.0,
                font_size: None,
                padding: None,
                corner_radius: None,
                layout_changed: false,
                fade: Fade::default(),
                content: Size::ZERO,
                text_size: Size::ZERO,
                lead: 0.0,
                shortcut_size: Size::ZERO,
                trail: 0.0,
            };
            let id = tree.insert_widget(view, children);
            if let Some(slot) = slot {
                slot.node.set(Some(id));
                SLOTS.with_borrow_mut(|slots| slots.push(slot));
            }
            if let Some(action) = action {
                tree.bind_action(id, action);
            }
            id
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ButtonWidget {
    fn semantic_leaf(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        if let Some(key) = self.source.text_key {
            localization.message(key).clone_into(&mut self.text);
        }
        if let Some(failure) = &mut self.source.failure {
            failure.localize(localization);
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

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let mut layout = false;
            if self.source.text_key.is_none() {
                let text = self.source.text.eval();
                layout |= self.text != text;
                self.text = text;
            }
            let shortcut = self
                .source
                .shortcut
                .as_ref()
                .map(TextSource::eval)
                .unwrap_or_default();
            layout |= self.shortcut != shortcut;
            self.shortcut = shortcut;
            layout |= update_override(&self.source.font_size, &mut self.font_size);
            layout |= update_override(&self.source.padding, &mut self.padding);
            let radius = update_override(&self.source.corner_radius, &mut self.corner_radius);
            let busy = self.source.busy.update(&mut self.busy);
            let failed = self.source.failure.as_mut().is_some_and(|f| f.update());
            self.layout_changed = layout;
            layout | radius | busy | failed
        })
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        if !self.busy {
            return (false, false);
        }
        let Some((phase_fn, _)) = self.source.spinner else {
            return (false, false);
        };
        let next = phase_fn(now);
        let changed = (next - self.phase).abs() > 1e-3;
        self.phase = next;
        (changed, true)
    }

    fn is_child_visible(&self, _index: usize) -> bool {
        !self.busy
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let font = self.font();
        let size = self.size_of_text(&theme);
        let icon = f64::from(theme.metrics.icon_size);
        let gap = gap(&theme);
        let padding = self.insets(&theme);
        self.text_size = cx.measure_text_styled(&self.text, size, &font);
        // Height from the font's line box (not the label's glyphs) so every button with
        // the same font has the same height.
        self.text_size.height = cx.measure_text_styled("Ag", size, &font).height;
        self.lead = match &self.source.text_icon {
            Some(text) => cx.measure_text_styled(text, size, &font).width,
            None if self.source.icon.is_some() => icon,
            None => 0.0,
        };
        self.trail = if self.source.trailing_icon.is_some() {
            icon
        } else {
            0.0
        };
        self.shortcut_size = if self.shortcut.is_empty() {
            Size::ZERO
        } else {
            cx.measure_text(&self.shortcut, f64::from(theme.typography.caption.size))
        };
        let min_height = f64::from(theme.button.height);
        if let Some(slot) = &self.slot
            && children.is_empty()
            && !self.source.icon_only
        {
            let least = padding.x0.min(f64::from(theme.metrics.gap_label));
            let dots = cx.measure_text_styled("...", size, &font).width;
            let text = self.text_size.width;
            slot.spare.set(padding.x_value() - least * 2.0);
            slot.floor
                .set(self.beside_text(gap) + text.min(dots) + least * 2.0);
        }
        if let Some(&child) = children.first() {
            self.content = cx.measure_child(
                child,
                BoxConstraints::loose(Size::new(
                    (constraints.max.width - padding.x_value()).max(0.),
                    (constraints.max.height - padding.y_value()).max(0.),
                )),
            );
        } else if self.source.icon_only {
            let side = (icon + padding.y_value()).max(min_height);
            self.content = Size::new(icon, icon);
            return constraints.constrain(Size::new(side, side));
        } else {
            let parts = [
                self.lead,
                self.text_size.width,
                self.shortcut_size.width,
                self.trail,
            ];
            let present = parts.iter().filter(|w| **w > 0.0).count();
            let width = parts.iter().sum::<f64>() + gap * present.saturating_sub(1) as f64;
            let height = self.text_size.height;
            self.content = Size::new(width, height);
            // A group shortens the text.
            self.unfit = if self.slot.is_some() {
                0.0
            } else {
                cx.cut_off(width, constraints)
            };
        }
        // MewUI contract: a leaf control never reports a desired size larger than the
        // constraints it was offered; painting clips the text to the arranged bounds
        // so the control can never ink outside them.
        constraints.constrain(Size::new(
            self.content.width + padding.x_value(),
            (self.content.height + padding.y_value()).max(min_height),
        ))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], b: Rect) {
        if let Some(&child) = children.first() {
            cx.arrange_child(child, Rect::from_center_size(b.center(), self.content));
        } else if let Some(shorten) = self.slot.as_ref().and_then(|slot| slot.shorten.get())
            && !self.source.icon_only
        {
            shorten(self, cx, b.width());
        }
    }
    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn child_clip(&self, b: Rect, _: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(b))
    }
    fn hit_test_overlay(&self, b: Rect, p: Point) -> bool {
        b.contains(p)
    }
    fn paint_bounds(&self, bounds: Rect) -> Rect {
        // Room for the focus ring, whose width the theme decides.
        bounds.inflate(RING_ROOM, RING_ROOM)
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let state = if self.busy {
            state | NodeFlags::DISABLED
        } else {
            state
        };
        let radius = self
            .corner_radius
            .unwrap_or_else(|| f64::from(theme.button.radius));
        let mut style = self.fade.style(cx, state, &|state| {
            let mut style = colors(&theme, self.source.variant, self.source.destructive, state);
            style.radius = radius;
            match &self.source.style {
                Some(custom) => custom(style, &theme, state),
                None => style,
            }
        });
        if state.contains(NodeFlags::DISABLED) {
            disable(&theme, &mut style);
        }
        if self.joined {
            style.border = None;
            // At rest the group's own surface shows through.
            if style.background == theme.colors.surface {
                style.background = Color::TRANSPARENT;
            }
        }
        if let Some(failure) = &self.source.failure {
            failure.mark(&theme, &mut style);
        }
        paint_surface(cx, bounds, &style);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, bounds, style.radius as f32);
        }
        // When arranged narrower than the content, clip so the control never inks
        // outside its own rect. The clip is conditional to avoid command bloat.
        if self.drawn_width() > bounds.width() + 0.5 || self.content.height > bounds.height() {
            cx.with_clip(bounds, |cx| {
                self.paint_content(cx, bounds, style.foreground, state)
            });
        } else {
            self.paint_content(cx, bounds, style.foreground, state);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => Propagation::Stop,
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.activate(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.activate(cx);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Button);
        node.set_label(self.text.clone());
        if !self.shortcut.is_empty() {
            node.set_keyboard_shortcut(self.shortcut.clone());
        }
        if let Some(failure) = &self.source.failure {
            failure.describe(&mut node);
        }
        if self.busy {
            node.set_busy();
            node.set_disabled();
        } else {
            node.add_action(sagui_core::accesskit::Action::Click);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        state: NodeFlags,
    ) {
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        if req.action == sagui_core::accesskit::Action::Click {
            self.activate(cx);
        }
    }
}

impl ButtonWidget {
    /// The width of what stands beside the text, with the gaps to it.
    fn beside_text(&self, gap: f64) -> f64 {
        [self.lead, self.shortcut_size.width, self.trail]
            .into_iter()
            .filter(|w| *w > 0.0)
            .map(|w| w + gap)
            .sum()
    }

    fn drawn_width(&self) -> f64 {
        let cut = self
            .short
            .as_ref()
            .map_or(0.0, |(_, width)| self.text_size.width - width);
        self.content.width - cut
    }

    /// Ends the text in an ellipsis where `width` cannot take all of it.
    fn shorten(&mut self, cx: &mut TreeLayoutCx<'_>, width: f64) {
        let theme = *cx.theme();
        let (font, size) = (self.font(), self.size_of_text(&theme));
        let least = self
            .insets(&theme)
            .x0
            .min(f64::from(theme.metrics.gap_label));
        let room = width - least * 2.0 - self.beside_text(gap(&theme));
        self.short = (self.text_size.width > room + 0.5).then(|| {
            let short = crate::rich_text::trim_line(
                &self.text,
                room,
                crate::rich_text::TextTrimming::CharacterEllipsis,
                &|s| cx.measure_text_styled(s, size, &font).width,
            );
            let width = cx.measure_text_styled(&short, size, &font).width;
            (short, width)
        });
        if let Some(slot) = &self.slot {
            *slot.cut.borrow_mut() = self.short.as_ref().map(|_| self.text.clone());
        }
    }

    fn activate(&mut self, cx: &mut Cx<'_>) {
        if self.busy {
            return;
        }
        if let Some(handler) = &mut self.source.on_click {
            handler(cx);
        }
        cx.request_paint();
    }

    /// The main button is set in the semibold face.
    fn font(&self) -> FontSpec {
        let weight = if self.source.variant == ButtonVariant::Primary {
            FontWeight::Semibold
        } else {
            FontWeight::Normal
        };
        FontSpec::new(FontFamily::System, weight)
    }
    fn size_of_text(&self, theme: &Theme) -> f64 {
        self.font_size
            .unwrap_or_else(|| f64::from(theme.typography.body.size))
    }
    fn insets(&self, theme: &Theme) -> Insets {
        self.padding.unwrap_or_else(|| {
            // A link is text: it starts where the text around it starts.
            let x = match self.source.variant {
                ButtonVariant::Link => 0.0,
                _ => theme.button.padding_x.into(),
            };
            let y = theme.button.padding_y.into();
            Insets::new(x, y, x, y)
        })
    }

    fn paint_content(&self, cx: &mut PaintCx<'_>, bounds: Rect, ink: Color, state: NodeFlags) {
        let theme = *cx.theme();
        let icon = f64::from(theme.metrics.icon_size);
        let gap = gap(&theme);
        let center = bounds.center();
        let square = |x: f64| {
            let y = center.y - icon * 0.5;
            Rect::new(x, y, x + icon, y + icon)
        };
        let spin = |cx: &mut PaintCx<'_>, at: Point| {
            if let Some((_, draw)) = self.source.spinner {
                draw(cx, at, icon * 0.5, self.phase, ink);
            }
        };
        let draw_icon = |cx: &mut PaintCx<'_>, glyph: Icon, rect: Rect| {
            if let Some(draw) = self.source.draw_icon {
                draw(cx, glyph, rect, ink);
            }
        };
        if self.custom_content {
            if self.busy {
                spin(cx, center);
            }
            return;
        }
        if self.source.icon_only {
            match self.source.icon {
                _ if self.busy => spin(cx, center),
                Some(glyph) => draw_icon(cx, glyph, square(center.x - icon * 0.5)),
                None => {}
            }
            return;
        }
        let mut x = bounds.x0 + (bounds.width() - self.drawn_width()).max(0.0) * 0.5;
        let text_y = bounds.y0 + (bounds.height() - self.text_size.height).max(0.0) * 0.5;
        let size = self.size_of_text(&theme);
        if self.lead > 0.0 {
            match (&self.source.text_icon, self.source.icon) {
                _ if self.busy => spin(cx, Point::new(x + self.lead * 0.5, center.y)),
                (Some(text), _) => {
                    cx.draw_text_styled(text.clone(), Point::new(x, text_y), size, self.font(), ink)
                }
                (None, Some(glyph)) => draw_icon(cx, glyph, square(x)),
                (None, None) => {}
            }
            x += self.lead + gap;
        }
        if self.text_size.width > 0.0 {
            if self.busy && self.lead == 0.0 {
                spin(cx, Point::new(x + self.text_size.width * 0.5, center.y));
            } else {
                let text = self.short.as_ref().map_or(&self.text, |(short, _)| short);
                cx.draw_text_styled(text.clone(), Point::new(x, text_y), size, self.font(), ink);
            }
            x += self.short.as_ref().map_or(self.text_size.width, |s| s.1) + gap;
        }
        if self.shortcut_size.width > 0.0 {
            let hint = if state.contains(NodeFlags::DISABLED) {
                ink
            } else {
                ink.with_alpha(SHORTCUT_ALPHA)
            };
            cx.draw_text(
                self.shortcut.clone(),
                Point::new(x, center.y - self.shortcut_size.height * 0.5),
                f64::from(theme.typography.caption.size),
                hint,
            );
            x += self.shortcut_size.width + gap;
        }
        if let Some(glyph) = self.source.trailing_icon {
            draw_icon(cx, glyph, square(x));
        }
    }
}

const SHORTCUT_ALPHA: u8 = 190;
/// Damage room around a button, enough for any reasonable focus ring.
pub(crate) const RING_ROOM: f64 = 6.0;

/// Space between an icon, the label and the shortcut.
pub(crate) fn gap(theme: &Theme) -> f64 {
    f64::from(theme.metrics.gap_label) * 2.0
}

/// Takes a new value of an override into `cached`, reporting whether it changed.
fn update_override<T: Clone + PartialEq>(
    source: &Option<ReactiveProp<T>>,
    cached: &mut Option<T>,
) -> bool {
    let next = source.as_ref().map(ReactiveProp::eval);
    let changed = next != *cached;
    *cached = next;
    changed
}

/// The colours of every button-like control at rest, under the pointer and
/// pressed. Disabled colours come from [`disable`].
pub(crate) fn colors(
    theme: &Theme,
    variant: ButtonVariant,
    destructive: bool,
    state: NodeFlags,
) -> ButtonStyle {
    let c = theme.colors;
    let down = state.contains(NodeFlags::PRESSED);
    let hover = state.contains(NodeFlags::HOVERED);
    let mut style = ButtonStyle {
        background: Color::TRANSPARENT,
        foreground: c.text,
        border: None,
        radius: theme.button.radius.into(),
    };
    let accent = if destructive { c.danger } else { c.accent_ink };
    match variant {
        ButtonVariant::Primary if destructive => {
            let ink = Theme::foreground_on(c.danger);
            style.foreground = ink;
            // Move away from the ink so the label stays readable.
            let away = if ink == Color::WHITE {
                Color::BLACK
            } else {
                Color::WHITE
            };
            style.background = match () {
                () if down => mix(c.danger, away, 16),
                () if hover => mix(c.danger, away, 8),
                () => c.danger,
            };
        }
        ButtonVariant::Primary => {
            style.foreground = c.on_primary;
            style.background = match () {
                () if down => c.primary_pressed,
                () if hover => c.primary_hover,
                () => c.primary,
            };
        }
        ButtonVariant::Secondary | ButtonVariant::Quiet => {
            if variant == ButtonVariant::Secondary {
                style.border = Some(c.field);
                style.background = c.surface;
            }
            if down {
                style.background = c.pressed;
            } else if hover {
                style.background = c.hover;
            }
            if destructive {
                style.foreground = accent;
            }
        }
        ButtonVariant::Link => style.foreground = accent,
    }
    style
}

/// `percent` of `toward` over `color`.
fn mix(color: Color, toward: Color, percent: u16) -> Color {
    let channel =
        |a: u8, b: u8| ((u16::from(a) * (100 - percent) + u16::from(b) * percent) / 100) as u8;
    Color::rgb(
        channel(color.r, toward.r),
        channel(color.g, toward.g),
        channel(color.b, toward.b),
    )
}

/// Greys out a style. An outlined button keeps a faint outline.
pub(crate) fn disable(theme: &Theme, style: &mut ButtonStyle) {
    style.foreground = theme.colors.disabled_text;
    if style.border.is_some() {
        style.border = Some(theme.colors.hairline);
    } else if style.background.a != 0 {
        style.background = theme.colors.disabled_fill;
    }
}

/// The hover and press looks of a button, which appear at once and fade away.
#[derive(Default)]
pub(crate) struct Fade {
    hover: Transition,
    press: Transition,
}

impl Fade {
    /// `look` of `state`, with what is left of a hover or press that has ended.
    pub(crate) fn style(
        &self,
        cx: &mut PaintCx<'_>,
        state: NodeFlags,
        look: &dyn Fn(NodeFlags) -> ButtonStyle,
    ) -> ButtonStyle {
        let mut style = look(state);
        for (fade, flag) in [
            (&self.hover, NodeFlags::HOVERED),
            (&self.press, NodeFlags::PRESSED),
        ] {
            let on = state.contains(flag);
            let left = fade.highlight(cx, on);
            if on || left <= 0.0 || state.contains(NodeFlags::DISABLED) {
                continue;
            }
            let lit = look(state | flag);
            style.background = crate::chrome::mix(style.background, lit.background, left);
            if let (Some(from), Some(to)) = (style.border, lit.border) {
                style.border = Some(crate::chrome::mix(from, to, left));
            }
        }
        style
    }

    /// The fill of a part drawn inside a field: nothing at rest, then the hover
    /// and press colours of a quiet button.
    pub(crate) fn fill(&self, cx: &mut PaintCx<'_>, state: NodeFlags, radius: f64) -> ButtonStyle {
        let c = cx.theme().colors;
        self.style(cx, state, &|state| ButtonStyle {
            background: match () {
                () if state.contains(NodeFlags::DISABLED) => Color::rgba(0, 0, 0, 0),
                () if state.contains(NodeFlags::PRESSED) => c.pressed,
                () if state.contains(NodeFlags::HOVERED) => c.hover,
                () => Color::rgba(0, 0, 0, 0),
            },
            foreground: c.text,
            border: None,
            radius,
        })
    }
}

pub(crate) fn paint_surface(cx: &mut PaintCx<'_>, bounds: Rect, style: &ButtonStyle) {
    let shape = RoundedRect::from_rect(bounds, style.radius);
    if style.background.a > 0 {
        cx.fill_rounded_rect(shape, style.background);
    }
    if let Some(stroke) = style.border {
        cx.stroke_rounded_rect(shape, stroke, 1.);
    }
}
