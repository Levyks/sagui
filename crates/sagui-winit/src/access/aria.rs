//! What a node says of itself, in the words of HTML and ARIA.

use accesskit::{
    Action, AriaCurrent, HasPopup, Invalid, Live, Node, NodeId, Orientation, Role, SortDirection,
    Toggled,
};

/// The element that stands for a node. Most are a `div` with a role. What assistive
/// technology changes the value of has to be a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Plain,
    Line,
    Password,
    Lines,
    Range,
}

pub(super) fn kind(node: &Node) -> Kind {
    use Role::*;
    match node.role() {
        TextInput | SearchInput | DateInput | DateTimeInput | WeekInput | MonthInput
        | TimeInput | EmailInput | NumberInput | PhoneNumberInput | UrlInput | EditableComboBox
        | SpinButton => Kind::Line,
        PasswordInput => Kind::Password,
        MultilineTextInput => Kind::Lines,
        Slider if node.numeric_value().is_some() => Kind::Range,
        _ => Kind::Plain,
    }
}

impl Kind {
    pub fn is_text(self) -> bool {
        matches!(self, Self::Line | Self::Password | Self::Lines)
    }
}

/// The role to name, empty where the element has it already or there is none.
fn role(role: Role) -> &'static str {
    use Role::*;
    match role {
        Alert => "alert",
        AlertDialog => "alertdialog",
        Article => "article",
        Button | DefaultButton | ColorWell | DisclosureTriangle => "button",
        Cell => "cell",
        CheckBox => "checkbox",
        Code => "code",
        ColumnHeader => "columnheader",
        ComboBox | EditableComboBox => "combobox",
        Dialog => "dialog",
        Document | Terminal => "document",
        Form => "form",
        Grid | ListGrid => "grid",
        GridCell => "gridcell",
        Heading => "heading",
        Image | Canvas => "img",
        Link => "link",
        List | DescriptionList => "list",
        ListBox | MenuListPopup => "listbox",
        ListBoxOption | MenuListOption => "option",
        ListItem => "listitem",
        Log => "log",
        Main => "main",
        Menu => "menu",
        MenuBar => "menubar",
        MenuItem => "menuitem",
        MenuItemCheckBox => "menuitemcheckbox",
        MenuItemRadio => "menuitemradio",
        Meter => "meter",
        Navigation => "navigation",
        ProgressIndicator => "progressbar",
        RadioButton => "radio",
        RadioGroup => "radiogroup",
        Region | Window => "region",
        Row => "row",
        RowGroup => "rowgroup",
        RowHeader => "rowheader",
        ScrollBar => "scrollbar",
        Search => "search",
        SearchInput => "searchbox",
        SpinButton => "spinbutton",
        Splitter => "separator",
        Status => "status",
        Switch => "switch",
        Tab => "tab",
        TabList => "tablist",
        TabPanel => "tabpanel",
        Table => "table",
        Timer => "timer",
        Toolbar => "toolbar",
        Tooltip => "tooltip",
        Tree => "tree",
        TreeGrid => "treegrid",
        TreeItem => "treeitem",
        // The name of these is their text.
        Label | Paragraph | Caption | Emphasis | Strong | Mark | Abbr | Time => "",
        // Fields that say it by their type.
        TextInput | DateInput | DateTimeInput | WeekInput | MonthInput | TimeInput | EmailInput
        | NumberInput | PhoneNumberInput | UrlInput | PasswordInput | MultilineTextInput
        | Slider => "",
        GenericContainer | TextRun | Unknown => "",
        _ => "group",
    }
}

/// Whether the text in an element of this role is its name.
fn is_named_by_text(role: Role) -> bool {
    use Role::*;
    matches!(
        role,
        Button
            | DefaultButton
            | Cell
            | CheckBox
            | Code
            | ColumnHeader
            | DisclosureTriangle
            | GridCell
            | Heading
            | Label
            | Link
            | ListBoxOption
            | ListItem
            | MenuItem
            | MenuItemCheckBox
            | MenuItemRadio
            | MenuListOption
            | Paragraph
            | Caption
            | Emphasis
            | Strong
            | Mark
            | Abbr
            | Time
            | RadioButton
            | Row
            | RowHeader
            | Status
            | Alert
            | Switch
            | Tab
            | Tooltip
            | TreeItem
            | GenericContainer
            | TextRun
            | Unknown
    )
}

fn holds_text(node: &Node) -> bool {
    node.children().is_empty() && is_named_by_text(node.role())
}

/// The text in the element, for who reads letter by letter.
pub(super) fn text(node: &Node) -> Option<&str> {
    if holds_text(node) {
        node.label().or(node.value())
    } else if node.role() == Role::ComboBox {
        node.value()
    } else {
        None
    }
}

/// What a field holds.
pub(super) fn value(node: &Node) -> Option<String> {
    let number = || node.numeric_value().map(|number| number.to_string());
    match kind(node) {
        Kind::Plain => None,
        Kind::Range => number(),
        // One character for each.
        Kind::Password => {
            let value = node.value().unwrap_or_default();
            Some("\u{2022}".repeat(value.chars().count()))
        }
        Kind::Line | Kind::Lines => node
            .value()
            .map(str::to_owned)
            .or_else(number)
            .or(Some(String::new())),
    }
}

pub(super) type Attributes = Vec<(&'static str, String)>;

/// The attributes of an element. `size` is that of the set it is in, and `id` gives the
/// elements it refers to their names.
pub(super) fn attributes(
    node: &Node,
    size: Option<usize>,
    id: impl Fn(NodeId) -> String,
) -> Attributes {
    let mut all = Attributes::new();
    let mut set = |name, value: Option<&str>| {
        if let Some(value) = value {
            all.push((name, value.to_owned()));
        }
    };
    let yes = |is: bool| is.then_some("true");
    let truth = |is: bool| if is { "true" } else { "false" };
    let kind = kind(node);

    set("role", Some(role(node.role())).filter(|r| !r.is_empty()));
    if !holds_text(node) {
        set("aria-label", node.label());
    }
    // What has no other place, such as the selection of a view of bytes.
    let rest = || node.value().filter(|_| kind == Kind::Plain);
    let rest = || rest().filter(|_| node.numeric_value().is_none() && text(node).is_none());
    set("aria-description", node.description().or_else(rest));
    set("aria-roledescription", node.role_description());
    // In a field this names it if nothing else does, and there only the field itself can
    // keep assistive technology from writing.
    let (placeholder, read_only) = if kind.is_text() {
        ("placeholder", "readonly")
    } else {
        ("aria-placeholder", "aria-readonly")
    };
    set(placeholder, node.placeholder());
    set(read_only, yes(node.is_read_only()));
    set("aria-keyshortcuts", node.keyboard_shortcut());
    set("lang", node.language());
    set("aria-hidden", yes(node.is_hidden()));
    set("aria-disabled", yes(node.is_disabled()));
    set("aria-required", yes(node.is_required()));
    set("aria-busy", yes(node.is_busy()));
    set("aria-modal", yes(node.is_modal()));
    set("aria-multiselectable", yes(node.is_multiselectable()));
    set(
        "aria-invalid",
        node.invalid().map(|invalid| match invalid {
            Invalid::True => "true",
            Invalid::Grammar => "grammar",
            Invalid::Spelling => "spelling",
        }),
    );
    let checks = matches!(
        node.role(),
        Role::CheckBox
            | Role::Switch
            | Role::RadioButton
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::ListBoxOption
            | Role::TreeItem
    );
    set(
        if checks {
            "aria-checked"
        } else {
            "aria-pressed"
        },
        node.toggled().map(|toggled| match toggled {
            Toggled::True => "true",
            Toggled::False => "false",
            Toggled::Mixed => "mixed",
        }),
    );
    set("aria-selected", node.is_selected().map(truth));
    set("aria-expanded", node.is_expanded().map(truth));
    set(
        "aria-orientation",
        node.orientation().map(|orientation| match orientation {
            Orientation::Horizontal => "horizontal",
            Orientation::Vertical => "vertical",
        }),
    );
    set(
        "aria-haspopup",
        node.has_popup().map(|popup| match popup {
            HasPopup::Menu => "menu",
            HasPopup::Listbox => "listbox",
            HasPopup::Tree => "tree",
            HasPopup::Grid => "grid",
            HasPopup::Dialog => "dialog",
        }),
    );
    set(
        "aria-current",
        node.aria_current().map(|current| match current {
            AriaCurrent::False => "false",
            AriaCurrent::True => "true",
            AriaCurrent::Page => "page",
            AriaCurrent::Step => "step",
            AriaCurrent::Location => "location",
            AriaCurrent::Date => "date",
            AriaCurrent::Time => "time",
        }),
    );
    set(
        "aria-sort",
        node.sort_direction().map(|direction| match direction {
            SortDirection::Ascending => "ascending",
            SortDirection::Descending => "descending",
            SortDirection::Other => "other",
        }),
    );
    // It is said by an element of its own, see `live`.
    set("aria-live", node.live().map(|_| "off"));
    // For the focus from assistive technology and from here, not for Tab.
    let focusable = kind != Kind::Plain || node.supports_action(Action::Focus);
    set("tabindex", focusable.then_some("-1"));

    let numbers = [
        // The widgets of sagui count the first two from one.
        ("aria-level", node.level().map(|level| level + 1)),
        (
            "aria-posinset",
            node.position_in_set().map(|place| place + 1),
        ),
        ("aria-setsize", size),
        ("aria-rowcount", node.row_count()),
        ("aria-colcount", node.column_count()),
        ("aria-rowindex", node.row_index().map(|index| index + 1)),
        ("aria-colindex", node.column_index().map(|index| index + 1)),
    ];
    for (name, number) in numbers {
        set(name, number.map(|number| number.to_string()).as_deref());
    }
    if let Some(number) = node.numeric_value() {
        let names = match kind {
            Kind::Range => ["", "min", "max", "step"],
            _ => ["aria-valuenow", "aria-valuemin", "aria-valuemax", ""],
        };
        let numbers = [
            Some(number),
            node.min_numeric_value(),
            node.max_numeric_value(),
            node.numeric_value_step(),
        ];
        for (name, number) in names.into_iter().zip(numbers) {
            if !name.is_empty() {
                set(name, number.map(|number| number.to_string()).as_deref());
            }
        }
        if kind == Kind::Range && node.numeric_value_step().is_none() {
            set("step", Some("any"));
        }
        set("aria-valuetext", node.value().filter(|_| !kind.is_text()));
    }
    let mut refer = |name, to: &[NodeId]| {
        if !to.is_empty() {
            let ids: Vec<_> = to.iter().map(|to| id(*to)).collect();
            set(name, Some(&ids.join(" ")));
        }
    };
    refer("aria-labelledby", node.labelled_by());
    refer("aria-describedby", node.described_by());
    refer("aria-controls", node.controls());
    refer("aria-activedescendant", node.active_descendant().as_slice());
    all
}

/// What to set, or with `None` to remove, for `old` to become `new`.
pub(super) fn changes<'a>(
    old: &'a Attributes,
    new: &'a Attributes,
) -> impl Iterator<Item = (&'static str, Option<&'a str>)> {
    let gone = old
        .iter()
        .filter(|(name, _)| new.iter().all(|(other, _)| other != name))
        .map(|(name, _)| (*name, None));
    let set = new
        .iter()
        .filter(|entry| !old.contains(entry))
        .map(|(name, value)| (*name, Some(value.as_str())));
    gone.chain(set)
}

/// What a press by assistive technology does.
pub(super) fn press(node: &Node) -> Option<Action> {
    let turn = match node.is_expanded() {
        Some(true) => Action::Collapse,
        _ => Action::Expand,
    };
    [Action::Click, turn, Action::Focus]
        .into_iter()
        .find(|action| node.supports_action(*action))
}

/// What is said when it changes, and whether at once.
pub(super) fn live(node: &Node) -> Option<(String, bool)> {
    let now = match node.live()? {
        Live::Off => return None,
        Live::Polite => false,
        Live::Assertive => true,
    };
    // A button says that it is done in its description, and is not named again.
    let whole = matches!(kind(node), Kind::Plain) && !node.supports_action(Action::Click);
    let name = [node.label(), node.value()].map(|text| text.filter(|_| whole));
    let parts: Vec<_> = name
        .into_iter()
        .chain([node.description()])
        .flatten()
        .collect();
    Some((parts.join(", "), now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(node: &Node) -> Vec<(&'static str, String)> {
        attributes(node, None, |id| format!("n{}", id.0))
    }

    fn get(node: &Node, name: &str) -> Option<String> {
        let found = all(node).into_iter().find(|(other, _)| *other == name);
        found.map(|(_, value)| value)
    }

    #[test]
    fn a_name_is_text_where_a_reader_takes_it_from_there() {
        let mut button = Node::new(Role::Button);
        button.set_label("Save");
        assert_eq!(text(&button), Some("Save"));
        assert_eq!(get(&button, "aria-label"), None);
        // With elements in it the text would be read besides them.
        button.push_child(NodeId(7));
        assert_eq!(text(&button), None);
        assert_eq!(get(&button, "aria-label").as_deref(), Some("Save"));

        let mut dialog = Node::new(Role::Dialog);
        dialog.set_label("Options");
        assert_eq!(text(&dialog), None);
        assert_eq!(get(&dialog, "aria-label").as_deref(), Some("Options"));
    }

    #[test]
    fn states_are_those_of_the_role() {
        let mut node = Node::new(Role::CheckBox);
        node.set_toggled(Toggled::Mixed);
        assert_eq!(get(&node, "aria-checked").as_deref(), Some("mixed"));
        let mut node = Node::new(Role::Button);
        node.set_toggled(Toggled::True);
        node.set_controls([NodeId(1), NodeId(2)]);
        assert_eq!(get(&node, "aria-pressed").as_deref(), Some("true"));
        assert_eq!(get(&node, "aria-controls").as_deref(), Some("n1 n2"));
        assert_eq!(get(&node, "aria-disabled"), None);
    }

    #[test]
    fn a_field_holds_its_value_and_a_password_only_its_length() {
        let mut node = Node::new(Role::TextInput);
        assert_eq!(value(&node).as_deref(), Some(""));
        node.set_value("Ada");
        assert_eq!(value(&node).as_deref(), Some("Ada"));
        assert!(!all(&node).iter().any(|(_, value)| value == "Ada"));
        let mut node = Node::new(Role::PasswordInput);
        node.set_value("s3c");
        assert_eq!(value(&node).as_deref(), Some("\u{2022}\u{2022}\u{2022}"));
        assert!(!all(&node).iter().any(|(_, value)| value.contains("s3c")));

        let mut node = Node::new(Role::Slider);
        node.set_numeric_value(2.5);
        node.set_max_numeric_value(10.0);
        assert_eq!(kind(&node), Kind::Range);
        assert_eq!(value(&node).as_deref(), Some("2.5"));
        assert_eq!(get(&node, "max").as_deref(), Some("10"));
        assert_eq!(get(&node, "step").as_deref(), Some("any"));
    }

    #[test]
    fn what_speaks_up_says_all_of_it_and_a_button_only_what_is_new() {
        let mut node = Node::new(Role::Alert);
        node.set_label("No connection");
        assert_eq!(live(&node), None);
        node.set_live(Live::Assertive);
        node.set_description("Try again");
        let said = "No connection, Try again".to_owned();
        assert_eq!(live(&node), Some((said, true)));
        let mut node = Node::new(Role::Button);
        node.add_action(Action::Click);
        node.set_label("Copy");
        node.set_description("Copied");
        node.set_live(Live::Polite);
        assert_eq!(live(&node), Some(("Copied".to_owned(), false)));
    }

    #[test]
    fn only_what_differs_is_written() {
        let old = vec![("role", "button".to_owned()), ("aria-busy", "true".into())];
        let new = vec![("role", "button".to_owned()), ("lang", "de".into())];
        let changes: Vec<_> = changes(&old, &new).collect();
        assert_eq!(changes, [("aria-busy", None), ("lang", Some("de"))]);
    }

    #[test]
    fn a_press_opens_what_only_opens() {
        let mut node = Node::new(Role::TreeItem);
        assert_eq!(press(&node), None);
        node.add_action(Action::Focus);
        assert_eq!(press(&node), Some(Action::Focus));
        node.add_action(Action::Collapse);
        node.set_expanded(true);
        assert_eq!(press(&node), Some(Action::Collapse));
        node.add_action(Action::Click);
        assert_eq!(press(&node), Some(Action::Click));
    }
}
