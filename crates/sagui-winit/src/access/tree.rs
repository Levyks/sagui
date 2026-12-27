//! What a window says about itself, and how UI Automation calls it.

// The names of Windows.
#![allow(non_upper_case_globals)]

use accesskit::{
    Action, AriaCurrent, HasPopup, Live, Node, NodeId, Orientation, Role, SortDirection, Toggled,
    TreeUpdate,
};
use windows_sys::Win32::UI::Accessibility::*;

/// The nodes of a window. A new one takes the place of the old with every change.
pub(super) struct Tree {
    nodes: Vec<(NodeId, Node)>,
    /// Where each parent is in `nodes`; [`NONE`] for the first and for nodes on their own.
    parents: Vec<u32>,
    /// By id, for the search.
    places: Vec<(u64, u32)>,
    /// The node with the keyboard, or the one it says it is on.
    focus: u32,
    pub window_focused: bool,
}

const NONE: u32 = u32::MAX;

/// A property as UI Automation has it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    None,
    Bool(bool),
    Int(i32),
    Number(f64),
    Text(String),
    Nodes(Vec<NodeId>),
}

/// Whether a node is there for the programs that ask.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Yes,
    /// Its children are, in its place.
    Children,
    No,
}

pub(super) enum Event {
    Plain(UIA_EVENT_ID),
    Changed(UIA_PROPERTY_ID, Value, Value),
}

/// The properties whose changes are told. From [`OF_PATTERNS`] on, only while the node
/// can be used in the way of their pattern.
const TOLD: [UIA_PROPERTY_ID; 37] = [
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
    UIA_AutomationIdPropertyId,
    UIA_ClassNamePropertyId,
    UIA_OrientationPropertyId,
    UIA_IsRequiredForFormPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_LevelPropertyId,
    UIA_PositionInSetPropertyId,
    UIA_SizeOfSetPropertyId,
    UIA_AriaPropertiesPropertyId,
    UIA_IsDialogPropertyId,
    UIA_ControllerForPropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_RangeValueIsReadOnlyPropertyId,
    UIA_RangeValueMinimumPropertyId,
    UIA_RangeValueMaximumPropertyId,
    UIA_RangeValueSmallChangePropertyId,
    UIA_RangeValueLargeChangePropertyId,
    UIA_SelectionCanSelectMultiplePropertyId,
    UIA_SelectionIsSelectionRequiredPropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_WindowIsModalPropertyId,
];

const OF_PATTERNS: usize = 24;

impl Tree {
    pub fn new(update: TreeUpdate, window_focused: bool) -> Self {
        let nodes = update.nodes;
        let mut places: Vec<_> = (0..).zip(&nodes).map(|(i, (id, _))| (id.0, i)).collect();
        places.sort_unstable();
        let mut tree = Self {
            parents: vec![NONE; nodes.len()],
            nodes,
            places,
            focus: NONE,
            window_focused,
        };
        for (i, (_, node)) in (0..).zip(&tree.nodes) {
            for child in node.children() {
                if let Some(child) = tree.place(*child) {
                    tree.parents[child as usize] = i;
                }
            }
        }
        if let Some(focus) = tree.place(update.focus) {
            let active = tree.nodes[focus as usize].1.active_descendant();
            tree.focus = active.and_then(|id| tree.place(id)).unwrap_or(focus);
        }
        tree
    }

    fn place(&self, id: NodeId) -> Option<u32> {
        let found = self.places.binary_search_by_key(&id.0, |place| place.0);
        found.ok().map(|i| self.places[i].1)
    }

    fn at(&self, place: u32) -> Option<At<'_>> {
        (place != NONE).then_some(At { tree: self, place })
    }

    pub fn find(&self, id: NodeId) -> Option<At<'_>> {
        self.at(self.place(id)?)
    }

    /// The node with the keyboard, if the window has it.
    pub fn focus(&self) -> Option<At<'_>> {
        self.at(self.focus).filter(|_| self.window_focused)
    }

    fn all(&self) -> impl Iterator<Item = At<'_>> {
        (0..self.nodes.len() as u32).map(|place| At { tree: self, place })
    }
}

/// A node in its tree.
#[derive(Clone, Copy)]
pub(super) struct At<'a> {
    tree: &'a Tree,
    place: u32,
}

impl<'a> At<'a> {
    pub fn node(self) -> &'a Node {
        &self.tree.nodes[self.place as usize].1
    }

    pub fn id(self) -> NodeId {
        self.tree.nodes[self.place as usize].0
    }

    fn above(self) -> Option<Self> {
        self.tree.at(self.tree.parents[self.place as usize])
    }

    fn below(self) -> impl DoubleEndedIterator<Item = Self> {
        let children = self.node().children().iter();
        children.filter_map(move |id| self.tree.find(*id))
    }

    /// The node with the keyboard, wherever it is.
    pub fn focus(self) -> Option<Self> {
        self.tree.focus()
    }

    fn focused(self) -> bool {
        self.tree.window_focused && self.tree.focus == self.place
    }

    fn shown(self) -> Shown {
        let node = self.node();
        if self.focused() {
            Shown::Yes
        } else if node.is_hidden() || self.above().is_some_and(|above| above.shown() == Shown::No) {
            Shown::No
        } else if matches!(node.role(), Role::GenericContainer | Role::TextRun) {
            Shown::Children
        } else {
            Shown::Yes
        }
    }

    pub fn parent(self) -> Option<Self> {
        let mut at = self.above()?;
        while at.shown() != Shown::Yes {
            at = at.above()?;
        }
        Some(at)
    }

    pub fn children(self) -> Vec<Self> {
        let mut children = Vec::new();
        self.add_children(&mut children);
        children
    }

    fn add_children(self, children: &mut Vec<Self>) {
        for child in self.below() {
            match child.shown() {
                Shown::Yes => children.push(child),
                Shown::Children => child.add_children(children),
                Shown::No => {}
            }
        }
    }

    /// The one `by` places after this among its siblings, or before.
    pub fn sibling(self, by: isize) -> Option<Self> {
        let all = self.parent()?.children();
        let here = all.iter().position(|at| at.place == self.place)?;
        all.get(here.checked_add_signed(by)?).copied()
    }

    /// The node at a point of the window, which the last of its siblings covers.
    pub fn hit(self, point: accesskit::Point) -> Option<Self> {
        let shown = self.shown();
        if shown == Shown::No {
            return None;
        }
        let own = || {
            let bounds = self.node().bounds()?;
            (shown == Shown::Yes && bounds.contains(point)).then_some(self)
        };
        self.below()
            .rev()
            .find_map(|child| child.hit(point))
            .or_else(own)
    }

    fn is_field(self) -> bool {
        use Role::*;
        matches!(
            self.node().role(),
            TextInput
                | MultilineTextInput
                | SearchInput
                | DateInput
                | DateTimeInput
                | WeekInput
                | MonthInput
                | TimeInput
                | EmailInput
                | NumberInput
                | PasswordInput
                | PhoneNumberInput
                | UrlInput
                | EditableComboBox
                | SpinButton
        )
    }

    fn is_dialog(self) -> bool {
        matches!(self.node().role(), Role::Dialog | Role::AlertDialog)
    }

    fn text(self) -> Option<String> {
        let node = self.node();
        let value = node.value()?;
        // One character for each, unless the widget sees to it.
        let mut characters = value.chars();
        let first = characters.next();
        if node.role() == Role::PasswordInput && characters.any(|c| Some(c) != first) {
            return Some("\u{2022}".repeat(value.chars().count()));
        }
        Some(value.to_owned())
    }

    fn own_name(self) -> Option<String> {
        if self.node().role() == Role::Label {
            self.text()
        } else {
            self.node().label().map(str::to_owned)
        }
    }

    /// The name of its own, or of what is written on it.
    fn name(self) -> Option<String> {
        use Role::*;
        let node = self.node();
        if node.role() == Label || node.label().is_some() {
            return self.own_name();
        }
        let mut names = Vec::new();
        for id in node.labelled_by() {
            names.extend(self.tree.find(*id).and_then(Self::own_name));
        }
        if node.labelled_by().is_empty()
            && matches!(
                node.role(),
                Button
                    | CheckBox
                    | DefaultButton
                    | Link
                    | MenuItem
                    | MenuItemCheckBox
                    | MenuItemRadio
                    | RadioButton
            )
        {
            self.add_written(&mut names);
        }
        (!names.is_empty()).then(|| names.join(" "))
    }

    fn add_written(self, names: &mut Vec<String>) {
        for child in self.below() {
            match child.node().role() {
                Role::Label | Role::Image => names.extend(child.own_name()),
                Role::GenericContainer => child.add_written(names),
                _ => {}
            }
        }
    }

    fn live(self) -> Live {
        let own = self.node().live();
        own.unwrap_or_else(|| self.above().map_or(Live::Off, Self::live))
    }

    fn language(self) -> Option<&'a str> {
        let own = self.node().language();
        own.or_else(|| self.above()?.language())
    }

    /// Of the set this is in.
    fn set_size(self) -> Option<usize> {
        let holder = self.parent()?;
        holder.node().size_of_set().or_else(|| holder.set_size())
    }

    fn is_read_only(self) -> bool {
        use Role::*;
        let writes = self.is_field()
            || matches!(
                self.node().role(),
                CheckBox
                    | ColorWell
                    | ComboBox
                    | Grid
                    | ListBox
                    | MenuItemCheckBox
                    | MenuItemRadio
                    | MenuListPopup
                    | RadioButton
                    | RadioGroup
                    | Slider
                    | Switch
                    | TreeGrid
            );
        self.node().is_read_only() || !writes
    }

    fn url(self) -> Option<&'a str> {
        let node = self.node();
        node.url().filter(|_| node.role() == Role::Link)
    }

    fn holds_selection(self) -> bool {
        use Role::*;
        matches!(
            self.node().role(),
            ComboBox
                | EditableComboBox
                | Grid
                | ListBox
                | ListGrid
                | Menu
                | MenuBar
                | MenuListPopup
                | RadioGroup
                | TabList
                | Toolbar
                | Tree
                | TreeGrid
        )
    }

    /// What this is selected in.
    pub fn selection_holder(self) -> Option<Self> {
        let mut at = self.parent()?;
        while !at.holds_selection() {
            at = at.parent()?;
        }
        Some(at)
    }

    pub fn is_selected(self) -> bool {
        let node = self.node();
        match node.role() {
            Role::RadioButton | Role::MenuItemRadio => node.toggled() == Some(Toggled::True),
            _ => node.is_selected() == Some(true),
        }
    }

    /// What is selected in this.
    pub fn selection(self) -> Vec<NodeId> {
        let mut found = Vec::new();
        for child in self.children() {
            if !child.has(UIA_SelectionItemPatternId) {
                found.extend(child.selection());
            } else if child.is_selected() {
                found.push(child.id());
            }
        }
        found
    }

    /// Whether a node can be used in the way of `pattern`.
    pub fn has(self, pattern: UIA_PATTERN_ID) -> bool {
        let node = self.node();
        let role = node.role();
        match pattern {
            UIA_TogglePatternId => {
                node.toggled().is_some() && !self.has(UIA_SelectionItemPatternId)
            }
            // What does something, and keeps no state that is told in another way.
            UIA_InvokePatternId => {
                node.supports_action(Action::Click)
                    && !self.is_field()
                    && !matches!(role, Role::Document | Role::Terminal)
                    && node.toggled().is_none()
                    && !self.has(UIA_ExpandCollapsePatternId)
                    // A link to the open page is selected, and still a link.
                    && (node.is_selected().is_none() || !self.has(UIA_SelectionItemPatternId))
            }
            UIA_ValuePatternId => {
                self.url().is_some() || (node.value().is_some() && role != Role::Label)
            }
            UIA_RangeValuePatternId => node.numeric_value().is_some(),
            UIA_ScrollItemPatternId => node.supports_action(Action::ScrollIntoView),
            UIA_SelectionItemPatternId => match role {
                Role::RadioButton | Role::MenuItemRadio => {
                    matches!(node.toggled(), Some(Toggled::True | Toggled::False))
                }
                Role::ListBoxOption
                | Role::ListItem
                | Role::MenuListOption
                | Role::Tab
                | Role::TreeItem => node.is_selected().is_some(),
                Role::GridCell => true,
                _ => false,
            },
            UIA_SelectionPatternId => self.holds_selection(),
            UIA_ExpandCollapsePatternId => {
                node.has_popup().is_some()
                    || node.is_expanded().is_some()
                    || matches!(
                        role,
                        Role::ComboBox
                            | Role::EditableComboBox
                            | Role::DisclosureTriangle
                            | Role::TreeItem
                    )
            }
            UIA_WindowPatternId => self.is_dialog(),
            _ => false,
        }
    }

    pub fn value(self, property: UIA_PROPERTY_ID) -> Value {
        let node = self.node();
        let when = |pattern, value: &dyn Fn() -> Value| {
            if self.has(pattern) {
                value()
            } else {
                Value::None
            }
        };
        let text = |text: Option<&str>| match text {
            Some(text) => Value::Text(text.to_owned()),
            None => Value::None,
        };
        let int = |number: Option<usize>| match number.map(i32::try_from) {
            Some(Ok(number)) => Value::Int(number),
            _ => Value::None,
        };
        let range = |value: Option<f64>| {
            let value = Value::Number(value.unwrap_or(0.0));
            when(UIA_RangeValuePatternId, &|| value.clone())
        };
        match property {
            UIA_ControlTypePropertyId => Value::Int(kind(node.role()).0),
            UIA_AriaRolePropertyId => match kind(node.role()).1 {
                "" => Value::None,
                role => Value::Text(role.to_owned()),
            },
            UIA_LocalizedControlTypePropertyId => text(node.role_description()),
            UIA_NamePropertyId => self.name().map_or(Value::None, Value::Text),
            UIA_FullDescriptionPropertyId => text(node.description()),
            UIA_CulturePropertyId => {
                let culture = self.language().and_then(super::provider::culture);
                culture.map_or(Value::None, Value::Int)
            }
            UIA_HelpTextPropertyId => text(node.placeholder().filter(|_| self.is_field())),
            UIA_IsContentElementPropertyId | UIA_IsControlElementPropertyId => {
                Value::Bool(self.shown() == Shown::Yes)
            }
            UIA_IsEnabledPropertyId => Value::Bool(!node.is_disabled()),
            UIA_IsKeyboardFocusablePropertyId => {
                let focused = self.tree.focus == self.place;
                Value::Bool(node.supports_action(Action::Focus) || focused)
            }
            UIA_HasKeyboardFocusPropertyId => Value::Bool(self.focused()),
            UIA_LiveSettingPropertyId => Value::Int(match self.live() {
                Live::Off => 0,
                Live::Polite => 1,
                Live::Assertive => 2,
            }),
            UIA_AutomationIdPropertyId => text(node.html_id().or(node.author_id())),
            UIA_ClassNamePropertyId => text(node.class_name()),
            UIA_OrientationPropertyId => {
                let orientation = node.orientation().or(match node.role() {
                    Role::ListBox => Some(Orientation::Vertical),
                    Role::TabList => Some(Orientation::Horizontal),
                    _ => None,
                });
                Value::Int(match orientation {
                    None => 0,
                    Some(Orientation::Horizontal) => 1,
                    Some(Orientation::Vertical) => 2,
                })
            }
            UIA_IsRequiredForFormPropertyId => Value::Bool(node.is_required()),
            UIA_IsPasswordPropertyId => Value::Bool(node.role() == Role::PasswordInput),
            // Counted from one there, and from zero here.
            UIA_LevelPropertyId => int(node.level().map(|level| level + 1)),
            UIA_PositionInSetPropertyId => int(node.position_in_set().map(|place| place + 1)),
            UIA_SizeOfSetPropertyId => int(self.set_size()),
            UIA_AriaPropertiesPropertyId => self.aria(),
            UIA_IsDialogPropertyId => Value::Bool(self.is_dialog()),
            UIA_ControllerForPropertyId => {
                let there = |id: &NodeId| {
                    let at = self.tree.find(*id);
                    at.is_some_and(|at| at.shown() == Shown::Yes)
                };
                let nodes: Vec<_> = node.controls().iter().copied().filter(there).collect();
                if nodes.is_empty() {
                    Value::None
                } else {
                    Value::Nodes(nodes)
                }
            }
            UIA_ToggleToggleStatePropertyId => when(UIA_TogglePatternId, &|| {
                Value::Int(match node.toggled() {
                    Some(Toggled::True) => 1,
                    Some(Toggled::Mixed) => 2,
                    _ => 0,
                })
            }),
            UIA_ValueValuePropertyId => when(UIA_ValuePatternId, &|| {
                let value = self.url().map(str::to_owned).or_else(|| self.text());
                Value::Text(value.unwrap_or_default())
            }),
            UIA_ValueIsReadOnlyPropertyId => {
                when(UIA_ValuePatternId, &|| Value::Bool(self.is_read_only()))
            }
            UIA_RangeValueIsReadOnlyPropertyId => when(UIA_RangeValuePatternId, &|| {
                Value::Bool(self.is_read_only())
            }),
            UIA_RangeValueValuePropertyId => range(node.numeric_value()),
            UIA_RangeValueMinimumPropertyId => range(node.min_numeric_value()),
            UIA_RangeValueMaximumPropertyId => range(node.max_numeric_value()),
            UIA_RangeValueSmallChangePropertyId => range(node.numeric_value_step()),
            UIA_RangeValueLargeChangePropertyId => {
                range(node.numeric_value_jump().or(node.numeric_value_step()))
            }
            UIA_SelectionItemIsSelectedPropertyId => when(UIA_SelectionItemPatternId, &|| {
                Value::Bool(self.is_selected())
            }),
            UIA_SelectionCanSelectMultiplePropertyId => when(UIA_SelectionPatternId, &|| {
                Value::Bool(node.is_multiselectable())
            }),
            UIA_SelectionIsSelectionRequiredPropertyId => {
                when(UIA_SelectionPatternId, &|| Value::Bool(node.is_required()))
            }
            UIA_ExpandCollapseExpandCollapseStatePropertyId => {
                when(UIA_ExpandCollapsePatternId, &|| {
                    Value::Int(match node.is_expanded() {
                        Some(false) => 0,
                        Some(true) => 1,
                        None => 3,
                    })
                })
            }
            UIA_WindowIsModalPropertyId => {
                when(UIA_WindowPatternId, &|| Value::Bool(node.is_modal()))
            }
            UIA_FrameworkIdPropertyId | UIA_ProviderDescriptionPropertyId => text(Some("sagui")),
            _ => Value::None,
        }
    }

    /// What UI Automation has no property for.
    fn aria(self) -> Value {
        let node = self.node();
        let yes = |is: bool| is.then_some("true");
        let level = node.level().map(|level| level.to_string());
        let all = [
            ("atomic", yes(node.is_live_atomic())),
            ("braillelabel", node.braille_label()),
            ("brailleroledescription", node.braille_role_description()),
            ("busy", yes(node.is_busy())),
            ("colindextext", node.column_index_text()),
            (
                "current",
                node.aria_current().and_then(|current| match current {
                    AriaCurrent::False => None,
                    AriaCurrent::True => Some("true"),
                    AriaCurrent::Page => Some("page"),
                    AriaCurrent::Step => Some("step"),
                    AriaCurrent::Location => Some("location"),
                    AriaCurrent::Date => Some("date"),
                    AriaCurrent::Time => Some("time"),
                }),
            ),
            (
                "haspopup",
                node.has_popup().map(|popup| match popup {
                    HasPopup::Menu => "menu",
                    HasPopup::Listbox => "listbox",
                    HasPopup::Tree => "tree",
                    HasPopup::Grid => "grid",
                    HasPopup::Dialog => "dialog",
                }),
            ),
            ("level", level.as_deref()),
            ("multiline", yes(node.role() == Role::MultilineTextInput)),
            ("rowindextext", node.row_index_text()),
            (
                "sort",
                node.sort_direction().map(|direction| match direction {
                    SortDirection::Ascending => "ascending",
                    SortDirection::Descending => "descending",
                    SortDirection::Other => "other",
                }),
            ),
        ];
        let mut written = String::new();
        for (name, value) in all {
            if let Some(value) = value {
                if !written.is_empty() {
                    written.push(';');
                }
                written.push_str(name);
                written.push('=');
                written.push_str(value);
            }
        }
        if written.is_empty() {
            Value::None
        } else {
            Value::Text(written)
        }
    }
}

/// The type of control and the role of ARIA.
fn kind(role: Role) -> (UIA_CONTROLTYPE_ID, &'static str) {
    use Role::*;
    match role {
        Unknown => (UIA_CustomControlTypeId, "region"),
        Cell => (UIA_DataItemControlTypeId, "cell"),
        GridCell => (UIA_DataItemControlTypeId, "gridcell"),
        Row => (UIA_DataItemControlTypeId, "row"),
        RowHeader => (UIA_DataItemControlTypeId, "rowheader"),
        ColumnHeader => (UIA_DataItemControlTypeId, "columnheader"),
        LayoutTableCell | LayoutTableRow => (UIA_DataItemControlTypeId, "group"),
        Table => (UIA_TableControlTypeId, "table"),
        LayoutTable => (UIA_TableControlTypeId, "group"),
        Grid | ListGrid => (UIA_DataGridControlTypeId, "grid"),
        TreeGrid => (UIA_DataGridControlTypeId, "treegrid"),
        Label | Abbr | Legend | LineBreak | RubyAnnotation => (UIA_TextControlTypeId, ""),
        Alert => (UIA_TextControlTypeId, "alert"),
        Caption | FigureCaption => (UIA_TextControlTypeId, "caption"),
        Code => (UIA_TextControlTypeId, "code"),
        Emphasis => (UIA_TextControlTypeId, "emphasis"),
        Heading => (UIA_TextControlTypeId, "heading"),
        Mark => (UIA_TextControlTypeId, "marker"),
        Marquee => (UIA_TextControlTypeId, "marquee"),
        Strong => (UIA_TextControlTypeId, "strong"),
        Time => (UIA_TextControlTypeId, "time"),
        Image | Canvas => (UIA_ImageControlTypeId, "img"),
        Link => (UIA_HyperlinkControlTypeId, "link"),
        ListItem => (UIA_ListItemControlTypeId, "listitem"),
        ListBoxOption | MenuListOption => (UIA_ListItemControlTypeId, "option"),
        Term => (UIA_ListItemControlTypeId, "term"),
        List | DescriptionList | MenuListPopup => (UIA_ListControlTypeId, "list"),
        ListBox => (UIA_ListControlTypeId, "listbox"),
        Tree => (UIA_TreeControlTypeId, "tree"),
        TreeItem => (UIA_TreeItemControlTypeId, "treeitem"),
        Menu => (UIA_MenuControlTypeId, "menu"),
        MenuBar => (UIA_MenuBarControlTypeId, "menubar"),
        MenuItem => (UIA_MenuItemControlTypeId, "menuitem"),
        MenuItemCheckBox => (UIA_CheckBoxControlTypeId, "menuitemcheckbox"),
        MenuItemRadio => (UIA_RadioButtonControlTypeId, "menuitemradio"),
        CheckBox => (UIA_CheckBoxControlTypeId, "checkbox"),
        RadioButton => (UIA_RadioButtonControlTypeId, "radio"),
        Button | DefaultButton => (UIA_ButtonControlTypeId, "button"),
        Switch => (UIA_ButtonControlTypeId, "switch"),
        ColorWell => (UIA_ButtonControlTypeId, "textbox"),
        DisclosureTriangle => (UIA_ButtonControlTypeId, ""),
        SearchInput => (UIA_EditControlTypeId, "searchbox"),
        TextInput | MultilineTextInput | DateInput | DateTimeInput | WeekInput | MonthInput
        | TimeInput | EmailInput | NumberInput | PasswordInput | PhoneNumberInput | UrlInput => {
            (UIA_EditControlTypeId, "textbox")
        }
        ComboBox | EditableComboBox => (UIA_ComboBoxControlTypeId, "combobox"),
        SpinButton => (UIA_SpinnerControlTypeId, "spinbutton"),
        Slider => (UIA_SliderControlTypeId, "slider"),
        ScrollBar => (UIA_ScrollBarControlTypeId, "scrollbar"),
        ProgressIndicator => (UIA_ProgressBarControlTypeId, "progressbar"),
        Meter => (UIA_ProgressBarControlTypeId, "meter"),
        Splitter => (UIA_SeparatorControlTypeId, "separator"),
        Status => (UIA_StatusBarControlTypeId, "status"),
        Tab => (UIA_TabItemControlTypeId, "tab"),
        TabList => (UIA_TabControlTypeId, "tablist"),
        TabPanel => (UIA_PaneControlTypeId, "tabpanel"),
        Toolbar => (UIA_ToolBarControlTypeId, "toolbar"),
        Tooltip => (UIA_ToolTipControlTypeId, "tooltip"),
        Window => (UIA_WindowControlTypeId, "region"),
        Dialog => (UIA_WindowControlTypeId, "dialog"),
        AlertDialog => (UIA_WindowControlTypeId, "alertdialog"),
        Pane | ScrollView | Keyboard => (UIA_PaneControlTypeId, "region"),
        Application => (UIA_PaneControlTypeId, "application"),
        Timer => (UIA_PaneControlTypeId, "timer"),
        TitleBar | EmbeddedObject | ImeCandidate => (UIA_PaneControlTypeId, "group"),
        Document | Terminal | WebView | RootWebArea | Iframe => {
            (UIA_DocumentControlTypeId, "document")
        }
        Article => (UIA_GroupControlTypeId, "article"),
        Banner | Header => (UIA_GroupControlTypeId, "banner"),
        Blockquote => (UIA_GroupControlTypeId, "blockquote"),
        Comment => (UIA_GroupControlTypeId, "comment"),
        Complementary => (UIA_GroupControlTypeId, "complementary"),
        ContentInfo | Footer => (UIA_GroupControlTypeId, "contentinfo"),
        Definition => (UIA_GroupControlTypeId, "definition"),
        Feed => (UIA_GroupControlTypeId, "feed"),
        Figure => (UIA_GroupControlTypeId, "figure"),
        Form => (UIA_GroupControlTypeId, "form"),
        GenericContainer => (UIA_GroupControlTypeId, "generic"),
        Log => (UIA_GroupControlTypeId, "log"),
        Main => (UIA_GroupControlTypeId, "main"),
        Math => (UIA_GroupControlTypeId, "math"),
        Navigation => (UIA_GroupControlTypeId, "navigation"),
        Note => (UIA_GroupControlTypeId, "note"),
        Paragraph => (UIA_GroupControlTypeId, "paragraph"),
        RadioGroup => (UIA_GroupControlTypeId, "radiogroup"),
        Region => (UIA_GroupControlTypeId, "region"),
        RowGroup => (UIA_GroupControlTypeId, "rowgroup"),
        Search => (UIA_GroupControlTypeId, "search"),
        // The parts of a book and the like, which are groups with a name.
        _ => (UIA_GroupControlTypeId, "group"),
    }
}

/// What selected and left a holder of selection, by its id.
struct Selected {
    holder: NodeId,
    added: Vec<NodeId>,
    removed: Vec<NodeId>,
}

struct Changes {
    events: Vec<(NodeId, Event)>,
    selected: Vec<Selected>,
}

/// What to tell when `new` takes the place of `old`.
pub(super) fn changes(old: &Tree, new: &Tree) -> Vec<(NodeId, Event)> {
    let mut changes = Changes {
        events: Vec::new(),
        selected: Vec::new(),
    };
    for at in new.all() {
        match old.find(at.id()) {
            None => changes.added(at),
            Some(was) => {
                let moved = was.above().map(At::id) != at.above().map(At::id);
                // Also what it has from its parents.
                let same = was.focused() == at.focused()
                    && was.shown() == at.shown()
                    && was.live() == at.live()
                    && was.language() == at.language()
                    && was.set_size() == at.set_size();
                if moved || !same || was.node() != at.node() {
                    changes.updated(was, at);
                }
            }
        }
    }
    let focus = new.focus().map(At::id);
    if let Some(focus) = focus
        && old.focus().map(At::id) != Some(focus)
    {
        changes.tell(focus, UIA_AutomationFocusChangedEventId);
    }
    for was in old.all() {
        if new.find(was.id()).is_none() {
            changes.removed(was);
        }
    }
    changes.tell_selection(new);
    changes.events
}

impl Changes {
    fn tell(&mut self, id: NodeId, event: UIA_EVENT_ID) {
        self.events.push((id, Event::Plain(event)));
    }

    fn added(&mut self, at: At) {
        if at.shown() != Shown::Yes {
            return;
        }
        if at.is_dialog() {
            self.tell(at.id(), UIA_Window_WindowOpenedEventId);
        }
        if at.live() != Live::Off && at.name().is_some() {
            self.tell(at.id(), UIA_LiveRegionChangedEventId);
        }
        if at.has(UIA_SelectionItemPatternId) && at.is_selected() {
            self.select(at, true);
        }
    }

    fn removed(&mut self, was: At) {
        if was.shown() != Shown::Yes {
            return;
        }
        if was.is_dialog() {
            self.tell(was.id(), UIA_Window_WindowClosedEventId);
        }
        if was.has(UIA_SelectionItemPatternId) && was.is_selected() {
            self.select(was, false);
        }
    }

    fn updated(&mut self, was: At, at: At) {
        match (was.shown() == Shown::Yes, at.shown() == Shown::Yes) {
            (_, false) => return self.removed(was),
            (false, true) => self.added(at),
            (true, true) => {
                let named = at.name();
                if named.is_some()
                    && at.live() != Live::Off
                    && (at.live() != was.live() || named != was.name())
                {
                    self.tell(at.id(), UIA_LiveRegionChangedEventId);
                }
                let selected = at.is_selected();
                if at.has(UIA_SelectionItemPatternId) && selected != was.is_selected() {
                    self.select(at, selected);
                }
            }
        }
        for (i, property) in TOLD.into_iter().enumerate() {
            let (before, now) = (was.value(property), at.value(property));
            let there = before != Value::None && now != Value::None;
            if before != now && (there || i < OF_PATTERNS) {
                self.events
                    .push((at.id(), Event::Changed(property, before, now)));
            }
        }
    }

    fn select(&mut self, at: At, selected: bool) {
        let holder = at.selection_holder().unwrap_or(at).id();
        let place = self.selected.iter().position(|s| s.holder == holder);
        let place = place.unwrap_or_else(|| {
            self.selected.push(Selected {
                holder,
                added: Vec::new(),
                removed: Vec::new(),
            });
            self.selected.len() - 1
        });
        let of = &mut self.selected[place];
        if selected {
            of.added.push(at.id());
        } else {
            of.removed.push(at.id());
        }
    }

    fn selection_changed(&mut self, id: NodeId, event: Option<UIA_EVENT_ID>, selected: bool) {
        if let Some(event) = event {
            self.tell(id, event);
        }
        let values = (Value::Bool(!selected), Value::Bool(selected));
        let event = Event::Changed(UIA_SelectionItemIsSelectedPropertyId, values.0, values.1);
        self.events.push((id, event));
    }

    fn tell_selection(&mut self, new: &Tree) {
        /// Past so many, only that the selection is another. The number is that of .NET.
        const MANY: usize = 20;
        for Selected {
            holder,
            added,
            removed,
        } in std::mem::take(&mut self.selected)
        {
            let Some(at) = new.find(holder) else { continue };
            let holds = at.holds_selection();
            let children = if holds { at.children() } else { Vec::new() };
            let mut selected = children
                .iter()
                .filter(|child| child.node().is_selected() == Some(true));
            let only = selected.next().filter(|_| selected.next().is_none());
            if let Some(only) = only {
                let event = UIA_SelectionItem_ElementSelectedEventId;
                self.selection_changed(only.id(), Some(event), true);
                for id in removed {
                    self.selection_changed(id, None, false);
                }
            } else if holds && added.len() + removed.len() > MANY {
                self.tell(holder, UIA_Selection_InvalidatedEventId);
            } else {
                let event = if holds && at.node().is_multiselectable() {
                    UIA_SelectionItem_ElementAddedToSelectionEventId
                } else {
                    UIA_SelectionItem_ElementSelectedEventId
                };
                for id in added {
                    self.selection_changed(id, Some(event), true);
                }
                for id in removed {
                    let event = UIA_SelectionItem_ElementRemovedFromSelectionEventId;
                    self.selection_changed(id, Some(event), false);
                }
            }
        }
    }
}
