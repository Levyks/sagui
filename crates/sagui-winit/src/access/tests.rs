//! Reads the same trees through our provider and through that of AccessKit, as a screen
//! reader would, and compares what they say.

use super::provider::{self, Shared};
use super::windows::WindowEvent as Asked;
use crate::sys::application::ApplicationHandler;
use crate::sys::event::WindowEvent;
use crate::sys::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use crate::sys::window::{Window, WindowId};
use accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler, HasPopup, Live, Node, NodeId, Rect,
    Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_windows::SubclassingAdapter;
use sagui_core::tree::WINDOW_ROOT_ID;
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_BSTR, VT_EMPTY, VT_I4, VT_R8};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface, Ref, Result, implement};
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_KILLFOCUS, WM_SETFOCUS};

type Job = Box<dyn FnOnce(&mut Ui) + Send>;

/// The two windows, on the thread that made them.
struct Ui {
    windows: Option<(Window, Window)>,
    ours: Option<Arc<Shared>>,
    theirs: Option<SubclassingAdapter>,
    asked: Sender<Asked>,
    done: bool,
}

struct Theirs(Sender<Asked>);

impl ActivationHandler for Theirs {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        None
    }
}

impl ActionHandler for Theirs {
    fn do_action(&mut self, request: ActionRequest) {
        self.0.send(Asked::ActionRequested(request)).unwrap();
    }
}

impl ApplicationHandler<Job> for Ui {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let window = || {
            let attributes = Window::default_attributes().with_visible(false);
            event_loop.create_window(attributes).unwrap()
        };
        let (a, b) = (window(), window());
        b.set_outer_position(a.outer_position().unwrap());
        let asked = Mutex::new(self.asked.clone());
        let tell = move |event| {
            if event != Asked::InitialTreeRequested {
                asked.lock().unwrap().send(event).unwrap();
            }
        };
        let ours = Shared::new(a.hwnd() as isize, Box::new(tell));
        let answers = Arc::downgrade(&ours);
        a.set_access(Arc::new(move |message, w, l| {
            provider::answer(&answers.upgrade()?, message, w, l)
        }));
        self.theirs = Some(SubclassingAdapter::new(
            accesskit_windows::HWND(b.hwnd()),
            Theirs(self.asked.clone()),
            Theirs(self.asked.clone()),
        ));
        self.ours = Some(ours);
        self.windows = Some((a, b));
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, job: Job) {
        job(self);
        if self.done {
            event_loop.exit();
        }
    }
}

/// The side of the screen reader.
struct Reader {
    proxy: EventLoopProxy<Job>,
    asked: Receiver<Asked>,
    automation: IUIAutomation,
    /// Ours and theirs.
    windows: [HWND; 2],
}

/// Runs `test` on another thread than that of the windows, as UI Automation wants it.
fn with_reader(test: fn(&Reader)) {
    // One at a time: UI Automation has trouble with several readers in one program.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut event_loop = EventLoop::<Job>::with_user_event().build().unwrap();
    let proxy = event_loop.create_proxy();
    let (asked, requests) = channel();
    let mut ui = Ui {
        windows: None,
        ours: None,
        theirs: None,
        asked,
        done: false,
    };
    let thread = std::thread::spawn(move || {
        struct Leave(EventLoopProxy<Job>);
        impl Drop for Leave {
            fn drop(&mut self) {
                let _ = self.0.send_event(Box::new(|ui| ui.done = true));
            }
        }
        let _leave = Leave(proxy.clone());
        // SAFETY: once on a thread that uses nothing else of COM.
        let automation = unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        let mut reader = Reader {
            proxy,
            asked: requests,
            automation,
            windows: [HWND::default(); 2],
        };
        let windows = reader.on_ui(|ui| {
            let (a, b) = ui.windows.as_ref().unwrap();
            [a.hwnd() as isize, b.hwnd() as isize]
        });
        reader.windows = windows.map(|window| HWND(window as *mut _));
        // The first question has each ask for its tree.
        reader.roots();
        test(&reader);
    });
    event_loop.run_app_on_demand(&mut ui).unwrap();
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}

const PROPERTIES: [UIA_PROPERTY_ID; 47] = [
    UIA_AutomationIdPropertyId,
    UIA_ControlTypePropertyId,
    UIA_LocalizedControlTypePropertyId,
    UIA_AriaRolePropertyId,
    UIA_NamePropertyId,
    UIA_FullDescriptionPropertyId,
    UIA_CulturePropertyId,
    UIA_HelpTextPropertyId,
    UIA_IsContentElementPropertyId,
    UIA_IsControlElementPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_LiveSettingPropertyId,
    UIA_ClassNamePropertyId,
    UIA_OrientationPropertyId,
    UIA_IsRequiredForFormPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_LevelPropertyId,
    UIA_PositionInSetPropertyId,
    UIA_SizeOfSetPropertyId,
    UIA_AriaPropertiesPropertyId,
    UIA_IsDialogPropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId,
    UIA_IsScrollItemPatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsSelectionPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsWindowPatternAvailablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_RangeValueIsReadOnlyPropertyId,
    UIA_RangeValueMinimumPropertyId,
    UIA_RangeValueMaximumPropertyId,
    UIA_RangeValueSmallChangePropertyId,
    UIA_RangeValueLargeChangePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_SelectionCanSelectMultiplePropertyId,
    UIA_SelectionIsSelectionRequiredPropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_WindowIsModalPropertyId,
    UIA_IsTextPatternAvailablePropertyId,
];

fn text(value: &VARIANT) -> String {
    // SAFETY: the field that the type of the value names.
    unsafe {
        let value = &value.Anonymous.Anonymous;
        match value.vt {
            VT_EMPTY => "-".into(),
            VT_BSTR => format!("{:?}", *value.Anonymous.bstrVal),
            VT_BOOL => value.Anonymous.boolVal.as_bool().to_string(),
            VT_I4 => value.Anonymous.lVal.to_string(),
            VT_R8 => value.Anonymous.dblVal.to_string(),
            other => format!("a value of type {other:?}"),
        }
    }
}

impl Reader {
    fn on_ui<R: Send + 'static>(&self, job: impl FnOnce(&mut Ui) -> R + Send + 'static) -> R {
        let (send, receive) = channel();
        let job: Job = Box::new(move |ui| send.send(job(ui)).unwrap());
        assert!(self.proxy.send_event(job).is_ok());
        receive.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    fn update(&self, update: TreeUpdate) {
        self.on_ui(move |ui| {
            ui.ours.as_ref().unwrap().update(update.clone());
            let theirs = ui.theirs.as_mut().unwrap();
            // Nothing to tell of a first tree, if the window has not the keyboard.
            if let Some(events) = theirs.update_if_active(|| update) {
                events.raise();
            }
        });
    }

    fn focus_window(&self, focused: bool) {
        self.on_ui(move |ui| {
            let message = if focused { WM_SETFOCUS } else { WM_KILLFOCUS };
            let (a, b) = ui.windows.as_ref().unwrap();
            for window in [a, b] {
                // SAFETY: a message without pointers, as Windows sends it.
                unsafe { SendMessageW(window.hwnd(), message, 0, 0) };
            }
        });
    }

    fn roots(&self) -> [IUIAutomationElement; 2] {
        self.windows.map(|window| {
            let mut tries = 20;
            loop {
                // SAFETY: only COM calls on objects that live.
                match unsafe { self.automation.ElementFromHandle(window) } {
                    Ok(root) => break root,
                    // While other tests make and close windows it fails at times.
                    Err(_) if tries > 0 => {
                        eprintln!("again {}", window == self.windows[0]);
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(error) => panic!("{error}"),
                }
                tries -= 1;
            }
        })
    }

    /// A line for each element, by its depth, with all it says.
    fn read(&self, root: &IUIAutomationElement) -> Vec<String> {
        // SAFETY: only COM calls on objects that live.
        unsafe {
            let request = self.automation.CreateCacheRequest().unwrap();
            for property in PROPERTIES {
                request.AddProperty(property).unwrap();
            }
            request
                .AddProperty(UIA_BoundingRectanglePropertyId)
                .unwrap();
            request.SetTreeScope(TreeScope_Subtree).unwrap();
            let all = self.automation.RawViewCondition().unwrap();
            request.SetTreeFilter(&all).unwrap();
            let root = root.BuildUpdatedCache(&request).unwrap();
            let mut lines = Vec::new();
            line(&root, 0, &mut lines);
            lines
        }
    }

    fn find(&self, window: usize, id: u64) -> IUIAutomationElement {
        // SAFETY: only COM calls on objects that live.
        unsafe {
            let id: VARIANT = BSTR::from(id.to_string()).into();
            let is = self
                .automation
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, &id)
                .unwrap();
            let root = &self.roots()[window];
            root.FindFirst(TreeScope_Subtree, &is).unwrap()
        }
    }
}

unsafe fn line(element: &IUIAutomationElement, depth: usize, lines: &mut Vec<String>) {
    // SAFETY: only COM calls on objects that live.
    unsafe {
        let mut line = "  ".repeat(depth);
        for property in PROPERTIES {
            let value = element.GetCachedPropertyValueEx(property, false);
            // It says so for what a provider does not know.
            let value = value.map_or_else(|_| "none".into(), |value| text(&value));
            line.push_str(&format!("{}={value}\t", property.0));
        }
        line.push_str(&format!("{:?}", element.CachedBoundingRectangle().unwrap()));
        lines.push(line);
        if let Ok(children) = element.GetCachedChildren() {
            for i in 0..children.Length().unwrap() {
                self::line(&children.GetElement(i).unwrap(), depth + 1, lines);
            }
        }
    }
}

/// Numbers that are the same in every run.
struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) % end
    }

    fn one_in(&mut self, of: u64) -> bool {
        self.below(of) == 0
    }
}

const ROLES: &[Role] = &[
    Role::Button,
    Role::ListBoxOption,
    Role::ColumnHeader,
    Role::Tab,
    Role::ComboBox,
    Role::Slider,
    Role::Link,
    Role::RadioButton,
    Role::GridCell,
    Role::MenuItem,
    Role::TreeItem,
    Role::Group,
    Role::Label,
    Role::MultilineTextInput,
    Role::TextInput,
    Role::ListBox,
    Role::Splitter,
    Role::Dialog,
    Role::CheckBox,
    Role::Row,
    Role::Status,
    Role::SpinButton,
    Role::Grid,
    Role::Image,
    Role::Switch,
    Role::PasswordInput,
    Role::MenuItemCheckBox,
    Role::ColorWell,
    Role::ScrollView,
    Role::RadioGroup,
    Role::Heading,
    Role::DateInput,
    Role::Alert,
    Role::Tooltip,
    Role::MenuItemRadio,
    Role::Tree,
    Role::SearchInput,
    Role::ProgressIndicator,
    Role::Menu,
    Role::List,
    Role::Navigation,
    Role::MenuBar,
    Role::Toolbar,
    Role::TimeInput,
    Role::Table,
    Role::TabList,
    Role::GenericContainer,
    Role::GenericContainer,
    Role::EditableComboBox,
    Role::TreeGrid,
    Role::ScrollBar,
    Role::ListItem,
    Role::DefaultButton,
    Role::DateTimeInput,
    Role::Code,
    Role::Cell,
    Role::Caption,
    Role::AlertDialog,
    Role::Pane,
    Role::Unknown,
];

/// A node with some of what widgets say about themselves.
fn node(id: u64, r: &mut Random) -> Node {
    let mut node = Node::new(ROLES[r.below(ROLES.len() as u64) as usize]);
    node.set_author_id(id.to_string());
    let (x, y) = (r.below(500) as f64, r.below(500) as f64);
    node.set_bounds(Rect::new(x, y, x + 40.0, y + 20.0));
    fill(&mut node, r);
    node
}

fn fill(node: &mut Node, r: &mut Random) {
    if r.one_in(2) {
        node.set_label(format!("name {} é😀", r.below(1000)));
    }
    if r.one_in(3) {
        let same = "\u{2022}".repeat(r.below(5) as usize);
        let value = format!("value {}", r.below(1000));
        node.set_value(if r.one_in(3) { same } else { value });
    }
    if r.one_in(4) {
        node.set_toggled([Toggled::True, Toggled::False, Toggled::Mixed][r.below(3) as usize]);
    }
    // AccessKit has no way to press what is selected and not an item of a list.
    let item = matches!(
        node.role(),
        Role::ListBoxOption | Role::ListItem | Role::Tab | Role::TreeItem | Role::GridCell
    );
    if item && r.one_in(2) {
        node.set_selected(r.one_in(3));
    }
    if r.one_in(5) {
        node.set_expanded(r.one_in(2));
    }
    if r.one_in(4) {
        node.set_numeric_value(r.below(100) as f64);
        node.set_min_numeric_value(1.5);
        node.set_max_numeric_value(100.0);
        if r.one_in(2) {
            node.set_numeric_value_step(0.5);
        }
        if r.one_in(3) {
            node.set_numeric_value_jump(10.0);
        }
    }
    if r.one_in(2) {
        node.add_action(Action::Click);
    }
    if r.one_in(3) {
        node.add_action(Action::Focus);
    }
    if r.one_in(5) {
        node.add_action(Action::ScrollIntoView);
    }
    if r.one_in(6) {
        node.set_disabled();
    }
    if r.one_in(12) {
        node.set_hidden();
    }
    if r.one_in(8) {
        node.set_description("more");
    }
    if r.one_in(8) {
        node.set_placeholder("type here");
    }
    if r.one_in(8) {
        node.set_role_description("a thing");
    }
    if r.one_in(10) {
        node.set_live([Live::Off, Live::Polite, Live::Assertive][r.below(3) as usize]);
    }
    if r.one_in(8) {
        node.set_has_popup([HasPopup::Menu, HasPopup::Listbox][r.below(2) as usize]);
    }
    if r.one_in(8) {
        node.set_level(r.below(5) as usize);
        node.set_position_in_set(r.below(5) as usize);
    }
    if r.one_in(8) {
        node.set_size_of_set(r.below(50) as usize);
    }
    if r.one_in(10) {
        node.set_language(["pt-BR", "de"][r.below(2) as usize]);
    }
    if r.one_in(10) {
        node.set_url("https://example.com/");
    }
    if r.one_in(6) {
        node.set_busy();
    }
    if r.one_in(6) {
        node.set_read_only();
    }
    if r.one_in(6) {
        node.set_required();
    }
    if r.one_in(4) {
        node.set_multiselectable();
    }
    if r.one_in(4) {
        node.set_modal();
    }
}

/// With ids of its own in each round, so that late words of the last are told apart.
fn tree(r: &mut Random, round: u64, count: u64) -> TreeUpdate {
    let mut window = Node::new(Role::Window);
    window.set_label("window");
    let mut nodes = vec![(WINDOW_ROOT_ID, window)];
    let mut children = vec![Vec::new()];
    for i in 1..count {
        let id = NodeId(1000 * (round + 1) + i);
        // Under one of those before it, more often a late one.
        let above = r.below(i).max(r.below(i));
        children[above as usize].push(id);
        nodes.push((id, node(id.0, r)));
        children.push(Vec::new());
    }
    for ((_, node), children) in nodes.iter_mut().zip(children) {
        node.set_children(children);
    }
    TreeUpdate {
        focus: focus(&nodes, r),
        nodes,
        tree: Some(TreeInfo::new(WINDOW_ROOT_ID)),
        tree_id: TreeId::ROOT,
    }
}

/// What is hidden, with all that is in it.
fn hidden(nodes: &[(NodeId, Node)]) -> Vec<NodeId> {
    let mut hidden: Vec<NodeId> = Vec::new();
    // Parents come first.
    for (id, node) in nodes {
        if node.is_hidden() || hidden.contains(id) {
            hidden.push(*id);
            hidden.extend(node.children());
        }
    }
    hidden
}

/// A node that has the keyboard, which is never in what is hidden.
fn focus(nodes: &[(NodeId, Node)], r: &mut Random) -> NodeId {
    let hidden = hidden(nodes);
    let shown: Vec<_> = nodes
        .iter()
        .filter(|(id, _)| !hidden.contains(id))
        .collect();
    shown[r.below(shown.len() as u64) as usize].0
}

fn assert_same(ours: &[String], theirs: &[String], tree: &str) {
    for (ours, theirs) in ours.iter().zip(theirs) {
        if ours != theirs {
            let differ = |(a, b): &(&str, &str)| a != b;
            let parts = ours.split('\t').zip(theirs.split('\t')).filter(differ);
            panic!(
                "{tree}\nours   {ours}\ntheirs {theirs}\n{:?}",
                parts.collect::<Vec<_>>()
            );
        }
    }
    assert_eq!(ours.len(), theirs.len(), "{tree}");
}

#[test]
fn elements_say_what_they_said_through_accesskit() {
    with_reader(|reader| {
        let mut random = Random(0x5A60_1234_5678_9ABC);
        let mut count = 0;
        for round in 0..12 {
            reader.focus_window(round % 2 == 0);
            let update = tree(&mut random, round, 120);
            reader.update(update);
            let [ours, theirs] = reader.roots().map(|root| reader.read(&root));
            count += ours.len();
            assert_same(&ours, &theirs, &format!("round {round}"));
        }
        // Those under a hidden node are not there.
        assert!(count > 300, "{count} elements");
    });
}

#[test]
fn what_is_used_asks_the_application() {
    with_reader(|reader| {
        let mut all = vec![(WINDOW_ROOT_ID, Node::new(Role::Window))];
        let mut add = |id: u64, role, change: &dyn Fn(&mut Node)| {
            let mut node = Node::new(role);
            node.set_author_id(id.to_string());
            change(&mut node);
            all.push((NodeId(id), node));
        };
        add(2, Role::Button, &|n| n.add_action(Action::Click));
        add(3, Role::CheckBox, &|n| n.set_toggled(Toggled::False));
        add(4, Role::TextInput, &|n| n.set_value("a"));
        add(5, Role::Slider, &|n| n.set_numeric_value(1.0));
        add(6, Role::ListBox, &|n| {
            n.set_children(vec![NodeId(7), NodeId(8)]);
        });
        add(7, Role::ListBoxOption, &|n| n.set_selected(true));
        add(8, Role::ListBoxOption, &|n| n.set_selected(false));
        add(9, Role::ComboBox, &|n| n.set_expanded(false));
        add(10, Role::Button, &|n| {
            n.add_action(Action::Click);
            n.set_disabled();
        });
        let children = [2, 3, 4, 5, 6, 9, 10].map(NodeId);
        all[0].1.set_children(children.to_vec());
        reader.update(TreeUpdate {
            nodes: all,
            tree: Some(TreeInfo::new(WINDOW_ROOT_ID)),
            tree_id: TreeId::ROOT,
            focus: WINDOW_ROOT_ID,
        });
        let said = [0, 1].map(|window| {
            let mut said = Vec::new();
            let mut note = |what: &str, result: Result<()>| {
                // Windows asks for the focus first, by itself.
                let mut requests = Vec::new();
                while let Ok(asked) = reader.asked.recv_timeout(Duration::from_millis(100)) {
                    requests.push(asked);
                }
                let result = result.map_err(|e| e.code());
                said.push(format!("{what}: {result:?} {requests:?}"));
            };
            let at = |id| reader.find(window, id);
            // SAFETY: only COM calls on objects that live.
            unsafe {
                note("focus", at(2).SetFocus());
                let pattern = at(2).GetCurrentPattern(UIA_InvokePatternId).unwrap();
                let invoke: IUIAutomationInvokePattern = pattern.cast().unwrap();
                note("invoke", invoke.Invoke());
                let pattern = at(3).GetCurrentPattern(UIA_TogglePatternId).unwrap();
                let toggle: IUIAutomationTogglePattern = pattern.cast().unwrap();
                note("toggle", toggle.Toggle());
                let pattern = at(4).GetCurrentPattern(UIA_ValuePatternId).unwrap();
                let value: IUIAutomationValuePattern = pattern.cast().unwrap();
                note("value", value.SetValue(&BSTR::from("é😀")));
                let pattern = at(5).GetCurrentPattern(UIA_RangeValuePatternId).unwrap();
                let range: IUIAutomationRangeValuePattern = pattern.cast().unwrap();
                note("range", range.SetValue(2.5));
                for id in [7, 8] {
                    let pattern = at(id).GetCurrentPattern(UIA_SelectionItemPatternId);
                    let item: IUIAutomationSelectionItemPattern = pattern.unwrap().cast().unwrap();
                    note("select", item.Select());
                    note("leave", item.RemoveFromSelection());
                    let holder = item.CurrentSelectionContainer().unwrap();
                    assert_eq!(holder.CurrentAutomationId().unwrap(), "6");
                }
                let pattern = at(6).GetCurrentPattern(UIA_SelectionPatternId).unwrap();
                let selection: IUIAutomationSelectionPattern = pattern.cast().unwrap();
                let selected = selection.GetCurrentSelection().unwrap();
                assert_eq!(selected.Length().unwrap(), 1);
                let only = selected.GetElement(0).unwrap();
                assert_eq!(only.CurrentAutomationId().unwrap(), "7");
                let pattern = at(9).GetCurrentPattern(UIA_ExpandCollapsePatternId);
                let expand: IUIAutomationExpandCollapsePattern = pattern.unwrap().cast().unwrap();
                note("expand", expand.Expand());
                note("collapse", expand.Collapse());
                let pattern = at(10).GetCurrentPattern(UIA_InvokePatternId).unwrap();
                let invoke: IUIAutomationInvokePattern = pattern.cast().unwrap();
                note("disabled", invoke.Invoke());
            }
            said
        });
        assert_eq!(said[0], said[1]);
        assert_eq!(said[0].len(), 12);
    });
}

type Heard = Arc<Mutex<Vec<String>>>;

#[implement(
    IUIAutomationEventHandler,
    IUIAutomationPropertyChangedEventHandler,
    IUIAutomationFocusChangedEventHandler
)]
struct Listener(Heard);

impl Listener {
    fn hear(&self, sender: Ref<IUIAutomationElement>, what: &str) {
        // SAFETY: only COM calls on objects that live.
        let id =
            unsafe { sender.unwrap().CachedAutomationId() }.map(|id| String::from_utf16_lossy(&id));
        if let Ok(id) = id {
            self.0.lock().unwrap().push(format!("{id} {what}"));
        }
    }
}

impl IUIAutomationEventHandler_Impl for Listener_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: Ref<IUIAutomationElement>,
        event: UIA_EVENT_ID,
    ) -> Result<()> {
        self.hear(sender, &format!("event {}", event.0));
        Ok(())
    }
}

impl IUIAutomationPropertyChangedEventHandler_Impl for Listener_Impl {
    fn HandlePropertyChangedEvent(
        &self,
        sender: Ref<IUIAutomationElement>,
        property: UIA_PROPERTY_ID,
        value: &VARIANT,
    ) -> Result<()> {
        self.hear(sender, &format!("property {} {}", property.0, text(value)));
        // `windows` clears the value after this, which is the caller's to clear.
        // SAFETY: a copy of the value, passed for this call alone.
        unsafe {
            let copy = std::ptr::from_ref(value) as usize as *mut VARIANT;
            copy.write(VARIANT::default());
        }
        Ok(())
    }
}

impl IUIAutomationFocusChangedEventHandler_Impl for Listener_Impl {
    fn HandleFocusChangedEvent(&self, sender: Ref<IUIAutomationElement>) -> Result<()> {
        self.hear(sender, "focus");
        Ok(())
    }
}

/// Another tree with some nodes changed, some gone and the focus elsewhere.
fn change(update: &TreeUpdate, r: &mut Random) -> TreeUpdate {
    let mut update = update.clone();
    let leaf = |node: &Node| {
        // AccessKit also tells of items that leave and were not selected.
        node.children().is_empty() && node.is_selected().is_none() && node.toggled().is_none()
    };
    let gone: Vec<NodeId> = update.nodes[1..]
        .iter()
        .filter(|(_, node)| leaf(node) && r.one_in(4))
        .map(|(id, _)| *id)
        .collect();
    update.nodes.retain(|(id, _)| !gone.contains(id));
    for (id, node) in &mut update.nodes[1..] {
        if r.one_in(4) {
            let children = node.children().to_vec();
            *node = Node::new(node.role());
            node.set_author_id(id.0.to_string());
            node.set_children(children);
            fill(node, r);
        }
    }
    for (_, node) in &mut update.nodes {
        let children = node.children().iter().filter(|id| !gone.contains(id));
        let children: Vec<_> = children.copied().collect();
        node.set_children(children);
    }
    update.focus = focus(&update.nodes, r);
    update
}

/// Waits until nothing more is heard, after the word of the end if there is to be one.
fn quiet(heard: &[Heard; 2], ends: bool) {
    let ended = |heard: &Heard| {
        let heard = heard.lock().unwrap();
        !ends || heard.iter().any(|what| what.starts_with("last "))
    };
    let count = |heard: &Heard| heard.lock().unwrap().len();
    let mut counts = [usize::MAX; 2];
    for _ in 0..40 {
        let now = heard.each_ref().map(count);
        if now == counts && heard.iter().all(ended) {
            break;
        }
        counts = now;
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
fn changes_are_told_as_through_accesskit() {
    with_reader(|reader| {
        const EVENTS: [UIA_EVENT_ID; 9] = [
            UIA_LiveRegionChangedEventId,
            UIA_Window_WindowOpenedEventId,
            UIA_Window_WindowClosedEventId,
            UIA_SelectionItem_ElementSelectedEventId,
            UIA_SelectionItem_ElementAddedToSelectionEventId,
            UIA_SelectionItem_ElementRemovedFromSelectionEventId,
            UIA_Selection_InvalidatedEventId,
            UIA_AutomationPropertyChangedEventId,
            UIA_Text_TextChangedEventId,
        ];
        let properties: Vec<_> = PROPERTIES.iter().map(|property| property.0).collect();
        let heard = [Heard::default(), Heard::default()];
        // SAFETY: only COM calls on objects that live.
        unsafe {
            let request = reader.automation.CreateCacheRequest().unwrap();
            request.AddProperty(UIA_AutomationIdPropertyId).unwrap();
            for (root, heard) in reader.roots().iter().zip(&heard) {
                let listener: IUIAutomationEventHandler = Listener(heard.clone()).into();
                for event in EVENTS {
                    if event == UIA_AutomationPropertyChangedEventId {
                        continue;
                    }
                    let automation = &reader.automation;
                    automation
                        .AddAutomationEventHandler(
                            event,
                            root,
                            TreeScope_Subtree,
                            &request,
                            &listener,
                        )
                        .unwrap();
                }
                let listener: IUIAutomationPropertyChangedEventHandler = listener.cast().unwrap();
                reader
                    .automation
                    .AddPropertyChangedEventHandlerNativeArray(
                        root,
                        TreeScope_Subtree,
                        &request,
                        &listener,
                        std::mem::transmute::<&[i32], &[UIA_PROPERTY_ID]>(&properties),
                    )
                    .unwrap();
            }
        }
        let mut random = Random(0x1357_9BDF_0246_8ACE);
        for round in 0..8 {
            reader.focus_window(round != 3);
            let first = tree(&mut random, round, 80);
            let mut second = change(&first, &mut random);
            let before = first.nodes.clone();
            reader.update(first);
            quiet(&heard, false);
            heard.iter().for_each(|heard| heard.lock().unwrap().clear());
            // The last to be told, which says that all is.
            let end = format!("the end {round}");
            let mut last = Node::new(Role::Label);
            last.set_author_id("last");
            last.set_live(Live::Polite);
            last.set_value(end);
            second.nodes.push((NodeId(99999), last));
            let mut children = second.nodes[0].1.children().to_vec();
            children.push(NodeId(99999));
            second.nodes[0].1.set_children(children);
            // AccessKit tells of some of these, which nobody can get to.
            let hidden = hidden(&second.nodes);
            // And only at times of what changes with a parent.
            let unchanged: Vec<String> = second
                .nodes
                .iter()
                .filter(|node| before.contains(node))
                .map(|(id, _)| format!("{} ", id.0))
                .collect();
            let hidden: Vec<String> = hidden.iter().map(|id| format!("{} ", id.0)).collect();
            reader.update(second);
            quiet(&heard, true);
            let said = |heard: &Heard| -> BTreeSet<String> {
                let this = (round + 1).to_string();
                let heard = heard.lock().unwrap();
                let of_this = heard.iter().filter(|what| what.starts_with(&this));
                of_this
                    .filter(|what| !hidden.iter().any(|id| what.starts_with(id)))
                    .cloned()
                    .collect()
            };
            let [a, b] = reader.roots().map(|root| reader.read(&root));
            assert_same(&a, &b, &format!("round {round}"));
            // Some come late, and now and then one of AccessKit's, told in no order, is lost
            // on the way.
            let mut tries = 40;
            let (ours, theirs) = loop {
                let [ours, theirs] = heard.each_ref().map(said);
                tries -= 1;
                if theirs.is_subset(&ours) || tries == 0 {
                    break (ours, theirs);
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            let more: Vec<_> = ours
                .difference(&theirs)
                .filter(|what| !unchanged.iter().any(|id| what.starts_with(id)))
                .collect();
            let less: Vec<_> = theirs.difference(&ours).collect();
            assert!(
                more.len() <= 2 && less.is_empty(),
                "round {round}\nonly ours {more:#?}\nonly theirs {less:#?}"
            );
            assert!(ours.len() > 20, "{ours:?}");
        }
    });
}
