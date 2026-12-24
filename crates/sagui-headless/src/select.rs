//! Driving a `select` by the caption a user sees.

use crate::TestHarness;
use sagui_core::{
    accesskit::{Action, ActionRequest, Role, TreeId},
    event::{Key, Modifiers},
    tree::SemanticNode,
};
use std::time::Duration;

/// One `select`, found by its caption or accessible name. From
/// [`TestHarness::select`].
pub struct SelectDriver<'a> {
    ui: &'a mut TestHarness,
    name: String,
}

impl TestHarness {
    /// Drives the combo box named `name`.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_headless::TestApp;
    /// use sagui_widgets::select_of;
    /// let country = signal(None::<&'static str>);
    /// let mut ui = TestApp::builder().mount(|| {
    ///     select_of(signal(vec!["Brazil", "Chile"]))
    ///         .field_label("Country")
    ///         .search()
    ///         .selected(country)
    /// });
    /// ui.select("Country").search("bra").choose("Brazil");
    /// ui.select("Country").expect_value("Brazil");
    /// assert_eq!(country.get(), Some("Brazil"));
    /// ```
    pub fn select(&mut self, name: &str) -> SelectDriver<'_> {
        SelectDriver {
            ui: self,
            name: name.to_owned(),
        }
    }
}

impl SelectDriver<'_> {
    #[track_caller]
    fn node(&mut self) -> SemanticNode {
        self.ui.by_role(Role::ComboBox).name(&self.name).resolve()
    }

    fn is_open(&mut self) -> bool {
        self.node().node.is_expanded() == Some(true)
    }

    fn act(&mut self, action: Action) {
        let target_node = self.node().id;
        self.ui.perform_accessibility_action(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data: None,
        });
    }

    /// Focuses it and opens the dropdown, unless it is open.
    #[track_caller]
    pub fn open(&mut self) -> &mut Self {
        if !self.is_open() {
            self.act(Action::Focus);
            self.act(Action::Expand);
            assert!(self.is_open(), "{:?} did not open", self.name);
        }
        self
    }

    /// Closes the dropdown, if it is open.
    #[track_caller]
    pub fn close(&mut self) -> &mut Self {
        if self.is_open() {
            self.act(Action::Collapse);
        }
        self
    }

    /// Replaces the search text, then lets half a second pass so that a remote
    /// source is asked. It must have `.search()`.
    #[track_caller]
    pub fn search(&mut self, text: &str) -> &mut Self {
        self.open();
        self.ui.press_key(Key::Char('a'), Modifiers::CTRL);
        if text.is_empty() {
            self.ui.press_key(Key::Backspace, Modifiers::empty());
        } else {
            self.ui.type_text(text);
        }
        self.ui.advance_time(Duration::from_millis(500));
        self.ui.run_tasks();
        self
    }

    /// Clicks the option with this name, scrolling to it first.
    #[track_caller]
    pub fn choose(&mut self, option: &str) -> &mut Self {
        self.open();
        let mut found = self.ui.by_role(Role::ListBoxOption).name(option);
        found.scroll_into_view();
        found.click();
        self
    }

    /// Removes a chosen item with the button of its chip.
    #[track_caller]
    pub fn remove(&mut self, item: &str) -> &mut Self {
        let owner = self.node().id;
        let button = self
            .ui
            .semantics()
            .into_iter()
            .find(|n| {
                n.parent == owner
                    && n.node.role() == Role::Button
                    && n.node.description() == Some(item)
            })
            .unwrap_or_else(|| panic!("{:?} shows no chip for {item:?}", self.name));
        self.ui.click_at(button.bounds.center());
        self
    }

    /// The text the closed field stands for.
    #[track_caller]
    pub fn expect_value(&mut self, value: &str) -> &mut Self {
        assert_eq!(self.node().node.value(), Some(value), "{:?}", self.name);
        self
    }

    /// The chosen items of a multiple select, in order.
    #[track_caller]
    pub fn expect_values(&mut self, values: &[&str]) -> &mut Self {
        let shown = self.node().node.value().unwrap_or("").to_owned();
        assert_eq!(shown, values.join(", "), "{:?}", self.name);
        self
    }
}
