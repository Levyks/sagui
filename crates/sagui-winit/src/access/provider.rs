//! The objects through which UI Automation reads and uses a window.
//!
//! It calls them on threads of its own, so all they have is behind a lock, which is
//! never held while something of Windows is called.

// The names of Windows.
#![allow(non_upper_case_globals)]

use super::WindowEvent;
use super::tree::{self, At, Event, Tree, Value};
use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Point, Role, TreeId, TreeUpdate};
use sagui_core::tree::WINDOW_ROOT_ID;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering, fence};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use windows_sys::Win32::Foundation::{
    E_FAIL, E_NOINTERFACE, E_OUTOFMEMORY, E_POINTER, LPARAM, LRESULT, POINT, S_OK,
    SysAllocStringLen, VARIANT_BOOL, WPARAM,
};
use windows_sys::Win32::Globalization::LocaleNameToLCID;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Com::{CoCreateFreeThreadedMarshaler, SAFEARRAY};
use windows_sys::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows_sys::Win32::System::Variant::{
    VARIANT, VT_ARRAY, VT_BOOL, VT_BSTR, VT_I4, VT_R8, VT_UNKNOWN, VariantClear,
};
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    OBJID_CLIENT, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE,
    WM_GETOBJECT, WM_KILLFOCUS, WM_SETFOCUS,
};
use windows_sys::core::{BOOL, BSTR, GUID, HRESULT, IID_IUnknown, PCWSTR};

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
            let element = self.element(id, SIMPLE);
            // SAFETY: an object and values of ours, which it reads or counts itself in,
            // and which are let go after. If it fails, there is nobody to tell.
            unsafe {
                match event {
                    Event::Plain(event) => {
                        UiaRaiseAutomationEvent(element, event);
                    }
                    Event::Changed(property, old, new) => {
                        let (mut old, mut new) = (self.variant(old), self.variant(new));
                        UiaRaiseAutomationPropertyChangedEvent(element, property, old, new);
                        VariantClear(&mut old);
                        VariantClear(&mut new);
                    }
                }
                release(element);
            }
        }
    }

    /// An object with one owner, who has it by the interface at `place`.
    fn element(self: &Arc<Self>, id: NodeId, place: usize) -> *mut c_void {
        let element = Box::into_raw(Box::new(Element {
            tables: TABLES.0,
            owners: AtomicU32::new(1),
            marshaler: AtomicPtr::new(null_mut()),
            shared: Arc::downgrade(self),
            id,
        }));
        // SAFETY: the tables come first.
        unsafe { element.cast::<*const ()>().add(place).cast() }
    }

    /// What it holds is for the caller to free.
    fn variant(self: &Arc<Self>, value: Value) -> VARIANT {
        let mut variant = VARIANT::default();
        // SAFETY: all zeroes are a value of every field, and each type goes with its own.
        unsafe {
            let of = &mut variant.Anonymous.Anonymous;
            match value {
                Value::None => {}
                Value::Bool(value) => {
                    of.vt = VT_BOOL;
                    of.Anonymous.boolVal = -VARIANT_BOOL::from(value);
                }
                Value::Int(value) => {
                    of.vt = VT_I4;
                    of.Anonymous.lVal = value;
                }
                Value::Number(value) => {
                    of.vt = VT_R8;
                    of.Anonymous.dblVal = value;
                }
                Value::Text(value) => {
                    of.vt = VT_BSTR;
                    of.Anonymous.bstrVal = text(&value);
                }
                Value::Nodes(nodes) => {
                    of.vt = VT_ARRAY | VT_UNKNOWN;
                    of.Anonymous.parray = self.array(nodes);
                }
            }
        }
        variant
    }

    /// The array is for the caller to free.
    fn array(self: &Arc<Self>, nodes: Vec<NodeId>) -> *mut SAFEARRAY {
        // SAFETY: the array has a place for each, and counts itself in. Without memory
        // for it, it is null, which the calls refuse.
        unsafe {
            let array = SafeArrayCreateVector(VT_UNKNOWN, 0, nodes.len() as u32);
            for (i, id) in (0..).zip(nodes) {
                let element = self.element(id, SIMPLE);
                SafeArrayPutElement(array, &i, element);
                release(element);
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
            let root = shared.element(WINDOW_ROOT_ID, SIMPLE);
            // SAFETY: passes on what Windows gave, with an object it counts itself in.
            Some(unsafe {
                let answer = UiaReturnRawElementProvider(shared.window as *mut _, w, l, root);
                release(root);
                answer
            })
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

/// Text as COM passes it, for the caller to free. Empty text is null there.
fn text(text: &str) -> BSTR {
    if text.is_empty() {
        return null_mut();
    }
    let text: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: it copies as many as there are.
    unsafe { SysAllocStringLen(text.as_ptr(), text.len() as u32) }
}

/// A value, or the code of an error. `S_OK` is for no such thing, which is not a failure.
type Answer<T = ()> = Result<T, HRESULT>;

const NOTHING: HRESULT = S_OK;
const GONE: HRESULT = UIA_E_ELEMENTNOTAVAILABLE as HRESULT;
const DISABLED: HRESULT = UIA_E_ELEMENTNOTENABLED as HRESULT;
const INVALID: HRESULT = UIA_E_INVALIDOPERATION as HRESULT;
const UNSUPPORTED: HRESULT = UIA_E_NOTSUPPORTED as HRESULT;

fn code(answer: Answer) -> HRESULT {
    answer.err().unwrap_or(S_OK)
}

/// # Safety
/// `out` is a place for a `T`, for which all zeroes are a value.
unsafe fn give<T>(out: *mut T, answer: Answer<T>) -> HRESULT {
    // SAFETY: as above. What was there is not ours to drop.
    unsafe {
        match answer {
            Ok(value) => {
                out.write(value);
                S_OK
            }
            Err(code) => {
                out.write_bytes(0, 1);
                code
            }
        }
    }
}

/// A node, as long as it exists. COM has it by a pointer to one of the `tables`, from
/// which the alignment leads back to the start.
#[repr(C, align(128))]
struct Element {
    /// The methods of each interface, in the order of [`INTERFACES`].
    tables: [*const (); INTERFACES.len()],
    owners: AtomicU32,
    /// Has COM pass this between threads as it is. Once somebody asked, and ours to
    /// release.
    marshaler: AtomicPtr<c_void>,
    shared: Weak<Shared>,
    id: NodeId,
}

const _: () = assert!(size_of::<[*const (); INTERFACES.len()]>() <= align_of::<Element>());

const IMarshal: GUID = GUID::from_u128(0x00000003_0000_0000_c000_000000000046);
/// Says that any thread may call, and has no methods.
const IAgileObject: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);

/// What an element is, whatever its node is: UI Automation asks for the patterns first.
static INTERFACES: [GUID; 12] = [
    // IRawElementProviderSimple
    GUID::from_u128(0xd6dd68d1_86fd_4332_8666_9abedea2d24c),
    // IRawElementProviderFragment
    GUID::from_u128(0xf7063da8_8359_439c_9297_bbc5299a7d87),
    // IRawElementProviderFragmentRoot
    GUID::from_u128(0x620ce2a5_ab8f_40a9_86cb_de3c75599b58),
    // IToggleProvider
    GUID::from_u128(0x56d00bd0_c4f4_433c_a836_1a52a57e0892),
    // IInvokeProvider
    GUID::from_u128(0x54fcb24b_e18e_47a2_b4d3_eccbe77599a2),
    // IValueProvider
    GUID::from_u128(0xc7935180_6fb3_4201_b174_7df73adbf64a),
    // IRangeValueProvider
    GUID::from_u128(0x36dc7aef_33e6_4691_afe1_2be7274b3d33),
    // IScrollItemProvider
    GUID::from_u128(0x2360c714_4bf1_4b26_ba65_9b21316127eb),
    // ISelectionItemProvider
    GUID::from_u128(0x2acad808_b2d4_452d_a407_91ff1ad167b2),
    // ISelectionProvider
    GUID::from_u128(0xfb8b03af_3bdf_48d4_bd36_1a65793be168),
    // IExpandCollapseProvider
    GUID::from_u128(0xd847d3a5_cab0_4a98_8c32_ecb45c59ad24),
    // IWindowProvider
    GUID::from_u128(0x987df77b_db06_4d77_8f8a_86a9c3bb90b9),
];

/// The places in [`INTERFACES`] of those that are given without being asked for by name.
const SIMPLE: usize = 0;
const FRAGMENT: usize = 1;
const ROOT: usize = 2;

struct Table<const N: usize>([*const (); N]);

// SAFETY: pointers to functions and to other tables, which nobody writes.
unsafe impl<const N: usize> Sync for Table<N> {}

macro_rules! table {
    ($($method:expr),*) => {{
        static TABLE: Table<{ 3 + [$(stringify!($method)),*].len() }> = Table([
            query as *const (),
            add as *const (),
            release as *const (),
            $($method as *const ()),*
        ]);
        (&raw const TABLE).cast()
    }};
}

/// In the order of [`INTERFACES`], with the methods in the order of Windows.
static TABLES: Table<{ INTERFACES.len() }> = Table([
    table![options, pattern, property, host],
    table![navigate, runtime_id, bounds, embedded, focus, root],
    table![from_point, focused],
    table![click, int::<UIA_ToggleToggleStatePropertyId>],
    table![click],
    table![set_text, text_value, truth::<UIA_ValueIsReadOnlyPropertyId>],
    table![
        set_number,
        number::<UIA_RangeValueValuePropertyId>,
        truth::<UIA_RangeValueIsReadOnlyPropertyId>,
        number::<UIA_RangeValueMaximumPropertyId>,
        number::<UIA_RangeValueMinimumPropertyId>,
        number::<UIA_RangeValueLargeChangePropertyId>,
        number::<UIA_RangeValueSmallChangePropertyId>
    ],
    table![scroll_to],
    table![
        select,
        select,
        unselect,
        truth::<UIA_SelectionItemIsSelectedPropertyId>,
        holder
    ],
    table![
        selection,
        truth::<UIA_SelectionCanSelectMultiplePropertyId>,
        truth::<UIA_SelectionIsSelectionRequiredPropertyId>
    ],
    table![
        expand,
        collapse,
        int::<UIA_ExpandCollapseExpandCollapseStatePropertyId>
    ],
    // A dialog inside of the window, which can only say whether it holds the rest back.
    table![
        refuse_state,
        refuse,
        refuse_to_wait,
        refuse_to_tell,
        refuse_to_tell,
        truth::<UIA_WindowIsModalPropertyId>,
        refuse_to_tell,
        interaction,
        refuse_to_tell
    ],
]);

impl Element {
    fn shared(&self) -> Answer<Arc<Shared>> {
        self.shared.upgrade().ok_or(GONE)
    }

    fn read<R>(&self, read: impl FnOnce(At) -> R) -> Answer<R> {
        let (mut read, mut found) = (Some(read), None);
        self.visit(&mut |at| found = read.take().map(|read| read(at)))?;
        found.ok_or(GONE)
    }

    /// Of [`Self::read`], what is the same for all.
    fn visit(&self, read: &mut dyn FnMut(At)) -> Answer {
        let shared = self.shared()?;
        let tree = shared.lock();
        let at = tree.as_ref().and_then(|tree| tree.find(self.id));
        at.map(read).ok_or(GONE)
    }

    fn value(&self, property: UIA_PROPERTY_ID) -> Answer<Value> {
        self.read(|at| at.value(property))
    }

    fn act(&self, action: Action, data: Option<ActionData>) -> Answer {
        if action != Action::ScrollIntoView && self.read(|at| at.node().is_disabled())? {
            return Err(DISABLED);
        }
        (self.shared()?.tell)(WindowEvent::ActionRequested(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: self.id,
            data,
        }));
        Ok(())
    }

    fn select(&self, selected: bool) -> Answer {
        if self.read(|at| at.is_selected())? == selected {
            return Ok(());
        }
        self.act(Action::Click, None)
    }

    fn expand(&self, expanded: bool) -> Answer {
        if self.read(|at| at.node().is_expanded())? != Some(!expanded) {
            return Err(INVALID);
        }
        let action = if expanded {
            Action::Expand
        } else {
            Action::Collapse
        };
        self.act(action, None)
    }

    fn other(&self, id: Option<NodeId>, place: usize) -> Answer<*mut c_void> {
        Ok(self.shared()?.element(id.ok_or(NOTHING)?, place))
    }

    /// # Safety
    /// As [`query`], for `IMarshal`.
    unsafe fn marshal(&self, this: *mut c_void, out: *mut *mut c_void) -> HRESULT {
        // SAFETY: the marshaler is a part of this object: it sends its owners here, and
        // lives until this does. One made at the same time as another is let go.
        unsafe {
            let mut marshaler = self.marshaler.load(Ordering::Acquire);
            if marshaler.is_null() {
                let failed = CoCreateFreeThreadedMarshaler(this, &mut marshaler);
                if failed < 0 {
                    return failed;
                }
                let (new, old) = (Ordering::AcqRel, Ordering::Acquire);
                let set = self
                    .marshaler
                    .compare_exchange(null_mut(), marshaler, new, old);
                if let Err(there) = set {
                    release_other(marshaler);
                    marshaler = there;
                }
            }
            let methods = *marshaler.cast::<*const Query>();
            (*methods)(marshaler, &IMarshal, out)
        }
    }
}

impl Drop for Element {
    fn drop(&mut self) {
        let marshaler = *self.marshaler.get_mut();
        if !marshaler.is_null() {
            // SAFETY: the one reference that `marshal` kept.
            unsafe { release_other(marshaler) };
        }
    }
}

type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type Count = unsafe extern "system" fn(*mut c_void) -> u32;

/// # Safety
/// An object of COM, not of ours, with a reference to give up.
unsafe fn release_other(object: *mut c_void) {
    // SAFETY: the third method of every object.
    unsafe {
        let methods = *object.cast::<*const Count>();
        (*methods.add(2))(object);
    }
}

// From here on, what COM calls. That a function is of the "system" also has a panic end the
// program, and not go on into code that knows nothing of it.
//
// Safety, for all: `this` is a pointer to one of the tables of an element with an owner,
// and `out` is a place for the answer.

/// # Safety
/// See above.
unsafe fn start(this: *mut c_void) -> *mut Element {
    // The pointers given out are into the first bytes of the box, and may reach all of it.
    this.map_addr(|place| place & !(align_of::<Element>() - 1))
        .cast()
}

/// # Safety
/// See above.
unsafe fn element<'a>(this: *mut c_void) -> &'a Element {
    // SAFETY: see above.
    unsafe { &*start(this) }
}

unsafe extern "system" fn query(
    this: *mut c_void,
    id: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if id.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: see above.
    unsafe {
        *out = null_mut();
        let id = bits(&*id);
        let place = if [IID_IUnknown, IAgileObject]
            .iter()
            .any(|own| bits(own) == id)
        {
            SIMPLE
        } else if let Some(place) = INTERFACES.iter().position(|own| bits(own) == id) {
            place
        } else if bits(&IMarshal) == id {
            return element(this).marshal(start(this).cast(), out);
        } else {
            return E_NOINTERFACE;
        };
        add(this);
        *out = start(this).cast::<*const ()>().add(place).cast();
    }
    S_OK
}

fn bits(id: &GUID) -> u128 {
    // SAFETY: sixteen bytes, and none between the fields.
    unsafe { std::mem::transmute(*id) }
}

unsafe extern "system" fn add(this: *mut c_void) -> u32 {
    // SAFETY: see above.
    let owners = unsafe { &element(this).owners };
    owners.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: see above. The last owner lets go of the box, after all that others did.
    unsafe {
        let owners = element(this).owners.fetch_sub(1, Ordering::Release) - 1;
        if owners == 0 {
            fence(Ordering::Acquire);
            drop(Box::from_raw(start(this)));
        }
        owners
    }
}

/// The element itself, which UI Automation asks for the interface of the pattern.
unsafe extern "system" fn pattern(
    this: *mut c_void,
    pattern: UIA_PATTERN_ID,
    out: *mut *mut c_void,
) -> HRESULT {
    // SAFETY: see above.
    unsafe {
        let own = match element(this).read(|at| at.has(pattern)) {
            Ok(true) => {
                add(this);
                Ok(start(this).cast())
            }
            Ok(false) => Err(NOTHING),
            Err(code) => Err(code),
        };
        give(out, own)
    }
}

unsafe extern "system" fn truth<const PROPERTY: UIA_PROPERTY_ID>(
    this: *mut c_void,
    out: *mut BOOL,
) -> HRESULT {
    // SAFETY: see above.
    unsafe { truth_of(this, PROPERTY, out) }
}

unsafe extern "system" fn int<const PROPERTY: UIA_PROPERTY_ID>(
    this: *mut c_void,
    out: *mut i32,
) -> HRESULT {
    // SAFETY: see above.
    unsafe { int_of(this, PROPERTY, out) }
}

unsafe extern "system" fn number<const PROPERTY: UIA_PROPERTY_ID>(
    this: *mut c_void,
    out: *mut f64,
) -> HRESULT {
    // SAFETY: see above.
    unsafe { number_of(this, PROPERTY, out) }
}

/// Methods as COM has them: the element, what goes in, and where the answer goes.
macro_rules! methods {
    ($(fn $name:ident($of:ident $(, $in:ident: $type:ty)*) $(-> $out:ty)? $body:block)*) => {$(
        methods!(@ $name $of ($($in: $type),*) ($($out)?) $body);
    )*};
    (@ $name:ident $of:ident ($($in:ident: $type:ty),*) () $body:block) => {
        unsafe extern "system" fn $name(this: *mut c_void $(, $in: $type)*) -> HRESULT {
            fn answer($of: &Element $(, $in: $type)*) -> Answer $body
            // SAFETY: see above.
            code(answer(unsafe { element(this) } $(, $in)*))
        }
    };
    (@ $name:ident $of:ident ($($in:ident: $type:ty),*) ($out:ty) $body:block) => {
        unsafe extern "system" fn $name(
            this: *mut c_void $(, $in: $type)*, out: *mut $out
        ) -> HRESULT {
            fn answer($of: &Element $(, $in: $type)*) -> Answer<$out> $body
            // SAFETY: see above.
            unsafe { give(out, answer(element(this) $(, $in)*)) }
        }
    };
}

methods! {
    fn truth_of(of, property: UIA_PROPERTY_ID) -> BOOL {
        Ok((of.value(property)? == Value::Bool(true)).into())
    }

    fn int_of(of, property: UIA_PROPERTY_ID) -> i32 {
        match of.value(property)? {
            Value::Int(value) => Ok(value),
            _ => Err(INVALID),
        }
    }

    fn number_of(of, property: UIA_PROPERTY_ID) -> f64 {
        match of.value(property)? {
            Value::Number(value) => Ok(value),
            _ => Err(INVALID),
        }
    }

    fn options(_of) -> ProviderOptions {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn property(of, property: UIA_PROPERTY_ID) -> VARIANT {
        let value = of.value(property)?;
        Ok(of.shared()?.variant(value))
    }

    fn host(of) -> *mut c_void {
        if of.id != WINDOW_ROOT_ID {
            return Err(NOTHING);
        }
        let mut host = null_mut();
        // SAFETY: a window, or one that was: then it fails.
        let failed = unsafe { UiaHostProviderFromHwnd(of.shared()?.window as *mut _, &mut host) };
        if failed < 0 { Err(failed) } else { Ok(host) }
    }

    fn navigate(of, direction: NavigateDirection) -> *mut c_void {
        let to = of.read(|at| {
            let to = match direction {
                NavigateDirection_Parent => at.parent(),
                NavigateDirection_NextSibling => at.sibling(1),
                NavigateDirection_PreviousSibling => at.sibling(-1),
                NavigateDirection_FirstChild => at.children().first().copied(),
                NavigateDirection_LastChild => at.children().last().copied(),
                _ => None,
            };
            to.map(At::id)
        })?;
        of.other(to, FRAGMENT)
    }

    fn runtime_id(of) -> *mut SAFEARRAY {
        let id = [UiaAppendRuntimeId as i32, (of.id.0 >> 32) as i32, of.id.0 as i32];
        // SAFETY: the array has three places, and copies the numbers. The caller frees it.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 3);
            if array.is_null() {
                return Err(E_OUTOFMEMORY);
            }
            for (i, part) in (0..).zip(&id) {
                SafeArrayPutElement(array, &i, std::ptr::from_ref(part).cast());
            }
            Ok(array)
        }
    }

    fn bounds(of) -> UiaRect {
        let bounds = of.read(|at| at.node().bounds())?;
        let (x, y) = of.shared()?.origin();
        Ok(bounds.map_or_else(UiaRect::default, |bounds| UiaRect {
            left: bounds.x0 + x,
            top: bounds.y0 + y,
            width: bounds.width(),
            height: bounds.height(),
        }))
    }

    fn embedded(_of) -> *mut SAFEARRAY {
        Ok(null_mut())
    }

    fn focus(of) {
        of.act(Action::Focus, None)
    }

    fn root(of) -> *mut c_void {
        of.other(Some(WINDOW_ROOT_ID), ROOT)
    }

    fn from_point(of, x: f64, y: f64) -> *mut c_void {
        let origin = of.shared()?.origin();
        let point = Point::new(x - origin.0, y - origin.1);
        of.other(of.read(|at| at.hit(point).map(At::id))?, FRAGMENT)
    }

    fn focused(of) -> *mut c_void {
        let focus = of.read(|at| at.focus().map(At::id))?;
        // Nothing says that it is the window itself.
        of.other(focus.filter(|id| *id != of.id), FRAGMENT)
    }

    fn click(of) {
        of.act(Action::Click, None)
    }

    fn set_text(of, value: PCWSTR) {
        // SAFETY: text that ends with a zero, as the interface has it.
        let value = unsafe {
            let length = (0..).take_while(|i| *value.add(*i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(value, length))
        };
        of.act(Action::SetValue, Some(ActionData::Value(value.into())))
    }

    fn text_value(of) -> BSTR {
        match of.value(UIA_ValueValuePropertyId)? {
            Value::Text(value) => Ok(text(&value)),
            _ => Err(INVALID),
        }
    }

    fn set_number(of, value: f64) {
        of.act(Action::SetValue, Some(ActionData::NumericValue(value)))
    }

    fn scroll_to(of) {
        of.act(Action::ScrollIntoView, None)
    }

    fn select(of) {
        of.select(true)
    }

    fn unselect(of) {
        of.select(false)
    }

    fn holder(of) -> *mut c_void {
        let holder = of.read(|at| at.selection_holder().map(At::id))?;
        of.other(Some(holder.ok_or(E_FAIL)?), SIMPLE)
    }

    fn selection(of) -> *mut SAFEARRAY {
        let selection = of.read(|at| at.selection())?;
        Ok(of.shared()?.array(selection))
    }

    fn expand(of) {
        of.expand(true)
    }

    fn collapse(of) {
        of.expand(false)
    }

    fn refuse(_of) {
        Err(UNSUPPORTED)
    }

    fn refuse_state(_of, _state: WindowVisualState) {
        Err(UNSUPPORTED)
    }

    fn refuse_to_wait(_of, _time: i32) -> BOOL {
        Err(UNSUPPORTED)
    }

    fn refuse_to_tell(_of) -> i32 {
        Err(UNSUPPORTED)
    }

    fn interaction(_of) -> WindowInteractionState {
        Ok(WindowInteractionState_ReadyForUserInteraction)
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn languages_have_a_number() {
        assert_eq!(culture("pt-BR"), Some(1046));
        assert_eq!(culture("de"), Some(7));
        assert_eq!(culture("no such"), None);
    }

    #[test]
    fn an_element_lives_until_its_last_owner_leaves() {
        let shared = Shared::new(0, Box::new(|_| {}));
        let simple = shared.element(WINDOW_ROOT_ID, SIMPLE);
        let ask = |of, id| {
            let mut out = null_mut();
            // SAFETY: an object with an owner.
            (unsafe { query(of, &id, &mut out) }, out)
        };
        // SAFETY: each is released once for each time it was given.
        unsafe {
            for (place, id) in INTERFACES.into_iter().enumerate() {
                let (code, out) = ask(simple, id);
                assert_eq!(
                    (code, out),
                    (S_OK, simple.byte_add(place * size_of::<usize>()))
                );
                // Any of them says that it is the same object.
                assert_eq!(ask(out, IID_IUnknown), (S_OK, simple));
                assert_eq!(release(out), 2);
                assert_eq!(release(simple), 1);
            }
            let (code, marshaler) = ask(simple, IMarshal);
            assert_eq!(code, S_OK);
            let methods = *marshaler.cast::<*const Query>();
            let mut out = null_mut();
            assert_eq!((*methods)(marshaler, &INTERFACES[ROOT], &mut out), S_OK);
            assert_eq!(out, simple.byte_add(ROOT * size_of::<usize>()));
            release(out);
            assert_eq!(ask(simple, IMarshal), (S_OK, marshaler));
            release_other(marshaler);
            release_other(marshaler);
            assert_eq!(ask(simple, GUID::from_u128(1)), (E_NOINTERFACE, null_mut()));

            let mut answer = VARIANT::default();
            let name = UIA_NamePropertyId;
            assert_eq!(property(simple, name, &mut answer), GONE);
            let mut nodes = shared.variant(Value::Nodes(vec![WINDOW_ROOT_ID; 3]));
            assert_eq!(Arc::weak_count(&shared), 4);
            VariantClear(&mut nodes);
            assert_eq!(Arc::weak_count(&shared), 1);
            assert_eq!(release(simple), 0);
        }
        assert_eq!(Arc::weak_count(&shared), 0);
    }
}
