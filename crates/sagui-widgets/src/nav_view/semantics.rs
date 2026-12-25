//! What a screen reader finds in the pane.

use super::{NavigationViewWidget, TOGGLE_KEY};
use sagui_core::accesskit::{Action, Node, Role};
use sagui_core::geometry::Rect;
use sagui_core::tree::SemanticChild;

impl NavigationViewWidget {
    pub(super) fn pane_semantics(&self, bounds: Rect) -> Vec<SemanticChild> {
        let mut pane = Node::new(Role::Button);
        pane.set_label(self.toggle_name.clone());
        pane.set_expanded(self.current_pane_w() > self.look.collapsed);
        pane.add_action(Action::Click);
        pane.add_action(Action::Focus);
        let rect = self.toggle_rect(bounds);
        let mut pane = SemanticChild::new(TOGGLE_KEY, rect, pane);
        pane.current = self.active.is_none();
        let bar = self.uses_bar();
        let rows = if bar {
            self.bar_places().0
        } else if self.pane_is_there() {
            self.titles.len()
        } else {
            0
        };
        let toggles = rect != Rect::ZERO;
        let mut items: Vec<SemanticChild> = Vec::with_capacity(rows + 1);
        // Where the group of the section before is in the list.
        let mut group: Option<(usize, usize)> = None;
        for (i, title) in self.titles.iter().take(rows).enumerate() {
            let rect = self.visible_row(bounds, i);
            let section = self.sections[i].filter(|_| !bar);
            let key = section.map(|at| format!("\u{0}section{at}"));
            if let (Some(at), Some(key)) = (section, &key) {
                match group {
                    Some((known, index)) if known == at => {
                        let bounds = &mut items[index].bounds;
                        *bounds = bounds.union(rect);
                    }
                    _ => {
                        let mut node = Node::new(Role::Group);
                        node.set_label(self.section_titles[at].clone());
                        group = Some((at, items.len()));
                        items.push(SemanticChild::new(key.clone(), rect, node));
                    }
                }
            }
            let mut node = Node::new(Role::Link);
            node.set_label(title.clone());
            if !self.badges[i].is_empty() {
                node.set_description(self.badges[i].clone());
            }
            node.set_selected(self.cached_selected == Some(i));
            if self.enabled[i] {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            } else {
                node.set_disabled();
            }
            let mut item = SemanticChild::new(self.items[i].key.clone(), rect, node);
            item.current = self.active == Some(i);
            item.parent = key;
            items.push(item);
        }
        // In the bar, the place for more comes last.
        let pane = toggles.then_some(pane);
        let (first, last) = if bar { (None, pane) } else { (pane, None) };
        first.into_iter().chain(items).chain(last).collect()
    }
}
