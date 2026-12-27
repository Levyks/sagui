//! The objects through which UI Automation reads and uses a window.
//!
//! It calls them on threads of its own, so all they have is behind a lock, which is
//! never held while something of Windows is called.

// The names of `windows`.
#![allow(non_upper_case_globals)]

use super::tree::{self, At, Event, Tree, Value};
use super::windows::WindowEvent;
use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Point, Role, TreeId, TreeUpdate};
use sagui_core::tree::WINDOW_ROOT_ID;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM as Lparam, WPARAM as Wparam};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{
    VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_ARRAY, VT_I4, VT_UNKNOWN,
};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BOOL, BSTR, Error, HRESULT, IUnknown, Interface, PCWSTR, Result, implement};
use windows_core::IUnknownImpl;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Globalization::LocaleNameToLCID;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    OBJID_CLIENT, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE,
    WM_GETOBJECT, WM_KILLFOCUS, WM_SETFOCUS,
};

type Tell = dyn Fn(WindowEvent) + Send + Sync;

/// What the objects of a window share.
pub(super) struct Shared {
    window: isize,
    tell: Box<Tell>,
    /// Once somebody asked. Until the application gives it, it is the bare window.
    tree: Mutex<Option<Tree>>,
    focused: AtomicBool,
}

impl Shared {
    pub fn new(window: isize, tell: Box<Tell>) -> Arc<Self> {
        // Has UI Automation ready before Windows asks for the window: getting ready while
        // it answers would have it ask again from within.
        // SAFETY: a number for the name of a property, which it only reads.
        unsafe {
            UiaLookupId(
                AutomationIdentifierType_Property,
                &ControlType_Property_GUID,
            )
        };
        Arc::new(Self {
            window,
            tell,
            tree: Mutex::new(None),
            focused: AtomicBool::new(false),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Option<Tree>> {
        self.tree.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_active(&self) -> bool {
        self.lock().is_some()
    }

    pub fn update(self: &Arc<Self>, update: TreeUpdate) {
        let new = Tree::new(update, self.focused.load(Ordering::Relaxed));
        let events = {
            let mut tree = self.lock();
            let events = tree.as_ref().map(|old| tree::changes(old, &new));
            *tree = Some(new);
            events.unwrap_or_default()
        };
        self.raise(events);
    }

    fn focus(self: &Arc<Self>, focused: bool) {
        self.focused.store(focused, Ordering::Relaxed);
        let mut events = Vec::new();
        if let Some(tree) = &mut *self.lock()
            && tree.window_focused != focused
        {
            // Either before or after, the node with the keyboard.
            tree.window_focused = true;
            if let Some(at) = tree.focus() {
                let property = UIA_HasKeyboardFocusPropertyId;
                let (before, now) = (Value::Bool(!focused), Value::Bool(focused));
                events.push((at.id(), Event::Changed(property, before, now)));
                if focused {
                    events.push((at.id(), Event::Plain(UIA_AutomationFocusChangedEventId)));
                }
            }
            tree.window_focused = focused;
        }
        self.raise(events);
    }

    fn raise(self: &Arc<Self>, events: Vec<(NodeId, Event)>) {
        for (id, event) in events {
            let element: IRawElementProviderSimple = self.element(id);
            // SAFETY: an object and values of ours, which it reads or counts itself in.
            // If it fails, there is nobody to tell.
            let _ = unsafe {
                match event {
                    Event::Plain(event) => UiaRaiseAutomationEvent(&element, event),
                    Event::Changed(property, old, new) => {
                        let (old, new) = (self.variant(old), self.variant(new));
                        UiaRaiseAutomationPropertyChangedEvent(&element, property, &old, &new)
                    }
                }
            };
        }
    }

    fn element<T: From<Element>>(self: &Arc<Self>, id: NodeId) -> T {
        T::from(Element {
            shared: Arc::downgrade(self),
            id,
        })
    }

    fn variant(self: &Arc<Self>, value: Value) -> VARIANT {
        match value {
            Value::None => VARIANT::default(),
            Value::Bool(value) => value.into(),
            Value::Int(value) => value.into(),
            Value::Number(value) => value.into(),
            Value::Text(value) => BSTR::from(value).into(),
            Value::Nodes(nodes) => VARIANT {
                Anonymous: VARIANT_0 {
                    Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                        vt: windows::Win32::System::Variant::VARENUM(VT_ARRAY.0 | VT_UNKNOWN.0),
                        wReserved1: 0,
                        wReserved2: 0,
                        wReserved3: 0,
                        Anonymous: VARIANT_0_0_0 {
                            parray: self.array(nodes),
                        },
                    }),
                },
            },
        }
    }

    /// The array is for the caller to free.
    fn array(self: &Arc<Self>, nodes: Vec<NodeId>) -> *mut SAFEARRAY {
        // SAFETY: the array has a place for each, and counts itself in. Without memory
        // for it, it is null, which the calls refuse.
        unsafe {
            let array = SafeArrayCreateVector(VT_UNKNOWN, 0, nodes.len() as u32);
            for (i, id) in (0..).zip(nodes) {
                let element: IRawElementProviderSimple = self.element(id);
                let _ = SafeArrayPutElement(array, &i, element.as_raw());
            }
            array
        }
    }

    /// Where the content of the window begins on the screen.
    fn origin(&self) -> (f64, f64) {
        let mut origin = POINT { x: 0, y: 0 };
        // SAFETY: the point lives through the call.
        unsafe { ClientToScreen(self.window as *mut _, &mut origin) };
        (origin.x.into(), origin.y.into())
    }
}

/// The answer to a message of the window, or `None` for the usual one.
pub(super) fn answer(shared: &Arc<Shared>, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    match message {
        WM_GETOBJECT => {
            // Others ask for the parts of the frame, which Windows answers for.
            let object = l as i32;
            if object < 0 && object != UiaRootObjectId && object != OBJID_CLIENT {
                return None;
            }
            let first = {
                let mut tree = shared.lock();
                let first = tree.is_none();
                tree.get_or_insert_with(|| {
                    let window = Node::new(Role::Window);
                    let update = TreeUpdate {
                        nodes: vec![(WINDOW_ROOT_ID, window)],
                        tree: None,
                        tree_id: TreeId::ROOT,
                        focus: WINDOW_ROOT_ID,
                    };
                    Tree::new(update, shared.focused.load(Ordering::Relaxed))
                });
                first
            };
            if first {
                (shared.tell)(WindowEvent::InitialTreeRequested);
            }
            let root: IRawElementProviderSimple = shared.element(WINDOW_ROOT_ID);
            let window = HWND(shared.window as *mut _);
            // SAFETY: passes on what Windows gave, with an object it counts itself in.
            Some(unsafe { UiaReturnRawElementProvider(window, Wparam(w), Lparam(l), &root) }.0)
        }
        WM_SETFOCUS => {
            shared.focus(true);
            None
        }
        // A menu of the system has the keyboard while it is open.
        WM_KILLFOCUS | WM_ENTERMENULOOP | WM_ENTERSIZEMOVE => {
            shared.focus(false);
            None
        }
        WM_EXITMENULOOP | WM_EXITSIZEMOVE => {
            // SAFETY: it only asks.
            shared.focus(unsafe { GetFocus() } as isize == shared.window);
            None
        }
        _ => None,
    }
}

/// The number Windows has for a language.
pub(super) fn culture(name: &str) -> Option<i32> {
    /// Also a language without a country.
    const LOCALE_ALLOW_NEUTRAL_NAMES: u32 = 0x0800_0000;
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: the name ends with a zero.
    let number = unsafe { LocaleNameToLCID(name.as_ptr(), LOCALE_ALLOW_NEUTRAL_NAMES) };
    (number != 0).then_some(number as i32)
}

fn error(code: u32) -> Error {
    HRESULT(code as i32).into()
}

/// No such thing, which is not a failure.
fn nothing() -> Error {
    Error::empty()
}

/// A node, as long as it exists.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IToggleProvider,
    IInvokeProvider,
    IValueProvider,
    IRangeValueProvider,
    IScrollItemProvider,
    ISelectionItemProvider,
    ISelectionProvider,
    IExpandCollapseProvider,
    IWindowProvider
)]
struct Element {
    shared: Weak<Shared>,
    id: NodeId,
}

impl Element {
    fn shared(&self) -> Result<Arc<Shared>> {
        let shared = self.shared.upgrade();
        shared.ok_or_else(|| error(UIA_E_ELEMENTNOTAVAILABLE))
    }

    fn read<R>(&self, read: impl FnOnce(At) -> R) -> Result<R> {
        let shared = self.shared()?;
        let tree = shared.lock();
        let at = tree.as_ref().and_then(|tree| tree.find(self.id));
        at.map(read).ok_or_else(|| error(UIA_E_ELEMENTNOTAVAILABLE))
    }

    fn bool(&self, property: UIA_PROPERTY_ID) -> Result<BOOL> {
        let value = self.read(|at| at.value(property))?;
        Ok((value == Value::Bool(true)).into())
    }

    fn int(&self, property: UIA_PROPERTY_ID) -> Result<i32> {
        match self.read(|at| at.value(property))? {
            Value::Int(value) => Ok(value),
            _ => Err(error(UIA_E_INVALIDOPERATION)),
        }
    }

    fn number(&self, property: UIA_PROPERTY_ID) -> Result<f64> {
        match self.read(|at| at.value(property))? {
            Value::Number(value) => Ok(value),
            _ => Err(error(UIA_E_INVALIDOPERATION)),
        }
    }

    fn act(&self, action: Action, data: Option<ActionData>) -> Result<()> {
        if action != Action::ScrollIntoView && self.read(|at| at.node().is_disabled())? {
            return Err(error(UIA_E_ELEMENTNOTENABLED));
        }
        (self.shared()?.tell)(WindowEvent::ActionRequested(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: self.id,
            data,
        }));
        Ok(())
    }

    fn select(&self, selected: bool) -> Result<()> {
        if self.read(|at| at.is_selected())? == selected {
            return Ok(());
        }
        self.act(Action::Click, None)
    }

    fn expand(&self, expanded: bool) -> Result<()> {
        if self.read(|at| at.node().is_expanded())? != Some(!expanded) {
            return Err(error(UIA_E_INVALIDOPERATION));
        }
        let action = if expanded {
            Action::Expand
        } else {
            Action::Collapse
        };
        self.act(action, None)
    }

    fn other<T: From<Element>>(&self, id: Option<NodeId>) -> Result<T> {
        Ok(self.shared()?.element(id.ok_or_else(nothing)?))
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        if !self.read(|at| at.has(pattern))? {
            return Err(nothing());
        }
        // It asks this for the interface of the pattern.
        self.to_interface::<IRawElementProviderSimple>().cast()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let value = self.read(|at| at.value(property))?;
        Ok(self.shared()?.variant(value))
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        if self.id != WINDOW_ROOT_ID {
            return Err(nothing());
        }
        let window = HWND(self.shared()?.window as *mut _);
        // SAFETY: a window, or one that was: then it fails.
        unsafe { UiaHostProviderFromHwnd(window) }
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.other(self.read(|at| {
            let to = match direction {
                NavigateDirection_Parent => at.parent(),
                NavigateDirection_NextSibling => at.sibling(1),
                NavigateDirection_PreviousSibling => at.sibling(-1),
                NavigateDirection_FirstChild => at.children().first().copied(),
                NavigateDirection_LastChild => at.children().last().copied(),
                _ => None,
            };
            to.map(At::id)
        })?)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let id = [
            UiaAppendRuntimeId as i32,
            (self.id.0 >> 32) as i32,
            self.id.0 as i32,
        ];
        // SAFETY: the array has three places, and copies the numbers. The caller frees it.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 3);
            for (i, part) in (0..).zip(&id) {
                SafeArrayPutElement(array, &i, std::ptr::from_ref(part).cast())?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let bounds = self.read(|at| at.node().bounds())?;
        let (x, y) = self.shared()?.origin();
        Ok(bounds.map_or_else(UiaRect::default, |bounds| UiaRect {
            left: bounds.x0 + x,
            top: bounds.y0 + y,
            width: bounds.width(),
            height: bounds.height(),
        }))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.act(Action::Focus, None)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.other(Some(WINDOW_ROOT_ID))
    }
}

impl IRawElementProviderFragmentRoot_Impl for Element_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let origin = self.shared()?.origin();
        let point = Point::new(x - origin.0, y - origin.1);
        self.other(self.read(|at| at.hit(point).map(At::id))?)
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let focus = {
            let shared = self.shared()?;
            let tree = shared.lock();
            tree.as_ref().and_then(Tree::focus).map(At::id)
        };
        // Nothing says that it is the window itself.
        self.other(focus.filter(|id| *id != self.id))
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.act(Action::Click, None)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.int(UIA_ToggleToggleStatePropertyId).map(ToggleState)
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.act(Action::Click, None)
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, value: &PCWSTR) -> Result<()> {
        // SAFETY: text that ends with a zero, as the interface has it.
        let value = String::from_utf16_lossy(unsafe { value.as_wide() });
        self.act(Action::SetValue, Some(ActionData::Value(value.into())))
    }

    fn Value(&self) -> Result<BSTR> {
        match self.read(|at| at.value(UIA_ValueValuePropertyId))? {
            Value::Text(value) => Ok(value.into()),
            _ => Err(error(UIA_E_INVALIDOPERATION)),
        }
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.bool(UIA_ValueIsReadOnlyPropertyId)
    }
}

impl IRangeValueProvider_Impl for Element_Impl {
    fn SetValue(&self, value: f64) -> Result<()> {
        self.act(Action::SetValue, Some(ActionData::NumericValue(value)))
    }

    fn Value(&self) -> Result<f64> {
        self.number(UIA_RangeValueValuePropertyId)
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.bool(UIA_RangeValueIsReadOnlyPropertyId)
    }

    fn Maximum(&self) -> Result<f64> {
        self.number(UIA_RangeValueMaximumPropertyId)
    }

    fn Minimum(&self) -> Result<f64> {
        self.number(UIA_RangeValueMinimumPropertyId)
    }

    fn LargeChange(&self) -> Result<f64> {
        self.number(UIA_RangeValueLargeChangePropertyId)
    }

    fn SmallChange(&self) -> Result<f64> {
        self.number(UIA_RangeValueSmallChangePropertyId)
    }
}

impl IScrollItemProvider_Impl for Element_Impl {
    fn ScrollIntoView(&self) -> Result<()> {
        self.act(Action::ScrollIntoView, None)
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.select(true)
    }

    fn AddToSelection(&self) -> Result<()> {
        self.select(true)
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.select(false)
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.bool(UIA_SelectionItemIsSelectedPropertyId)
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        let holder = self.read(|at| at.selection_holder().map(At::id))?;
        self.other(Some(holder.ok_or_else(|| Error::from(E_FAIL))?))
    }
}

impl ISelectionProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let selection = self.read(|at| at.selection())?;
        Ok(self.shared()?.array(selection))
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        self.bool(UIA_SelectionCanSelectMultiplePropertyId)
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        self.bool(UIA_SelectionIsSelectionRequiredPropertyId)
    }
}

impl IExpandCollapseProvider_Impl for Element_Impl {
    fn Expand(&self) -> Result<()> {
        self.expand(true)
    }

    fn Collapse(&self) -> Result<()> {
        self.expand(false)
    }

    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        let state = self.int(UIA_ExpandCollapseExpandCollapseStatePropertyId);
        state.map(ExpandCollapseState)
    }
}

/// A dialog inside of the window, which can only say whether it holds the rest back.
impl IWindowProvider_Impl for Element_Impl {
    fn SetVisualState(&self, _: WindowVisualState) -> Result<()> {
        Err(error(UIA_E_NOTSUPPORTED))
    }

    fn Close(&self) -> Result<()> {
        Err(error(UIA_E_NOTSUPPORTED))
    }

    fn WaitForInputIdle(&self, _: i32) -> Result<BOOL> {
        Err(error(UIA_E_NOTSUPPORTED))
    }

    fn CanMaximize(&self) -> Result<BOOL> {
        Err(error(UIA_E_NOTSUPPORTED))
    }

    fn CanMinimize(&self) -> Result<BOOL> {
        Err(error(UIA_E_NOTSUPPORTED))
    }

    fn IsModal(&self) -> Result<BOOL> {
        self.bool(UIA_WindowIsModalPropertyId)
    }

    fn WindowVisualState(&self) -> Result<WindowVisualState> {
        Err(error(UIA_E_NOTSUPPORTED))
    }

    fn WindowInteractionState(&self) -> Result<WindowInteractionState> {
        Ok(WindowInteractionState_ReadyForUserInteraction)
    }

    fn IsTopmost(&self) -> Result<BOOL> {
        Err(error(UIA_E_NOTSUPPORTED))
    }
}

#[cfg(test)]
#[test]
fn languages_have_a_number() {
    assert_eq!(culture("pt-BR"), Some(1046));
    assert_eq!(culture("de"), Some(7));
    assert_eq!(culture("no such"), None);
}
