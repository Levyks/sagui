//! Two groups of tabs side by side, as in a code editor.
//!
//! Drag a tab to the other group, or drop it on "Split" beside a page to open a
//! second group. With the keyboard, Ctrl+Alt+PageDown and PageUp (Cmd+Option on
//! macOS) move the selected tab between the groups.

use sagui::core::reactive::batch;
use sagui::prelude::*;

/// A group of tabs. Its id stays with it when the group before it goes away, which
/// its position would not.
#[derive(Clone, Copy)]
struct Group {
    id: u32,
    files: RwSignal<Vec<u32>>,
    selected: RwSignal<Option<u32>>,
}

impl Group {
    fn new(id: u32, files: Vec<u32>) -> Self {
        let selected = signal(files.first().copied());
        Self {
            id,
            files: signal(files),
            selected,
        }
    }
}

#[derive(Clone, Copy)]
struct Editor {
    groups: RwSignal<Vec<Group>>,
    ratio: RwSignal<f64>,
    next_id: RwSignal<u32>,
}

impl Editor {
    fn new() -> Self {
        Self {
            groups: signal(vec![Group::new(0, vec![1, 2, 3])]),
            ratio: signal(0.5),
            next_id: signal(1),
        }
    }

    fn group(self, id: u32) -> Option<Group> {
        self.groups.get_untracked().into_iter().find(|g| g.id == id)
    }

    /// A group without tabs is closed.
    fn drop_empty(self) {
        self.groups
            .update(|groups| groups.retain(|g| !g.files.get_untracked().is_empty()));
    }

    /// Takes the tab from one group and puts it where the user pointed in the other.
    fn move_tab(self, m: TabMove<u32, u32>) {
        let (Some(from), Some(to)) = (self.group(m.from), self.group(m.to)) else {
            return;
        };
        let (mut left, mut right) = (from.files.get_untracked(), to.files.get_untracked());
        let Some(file) = m.take_from(&mut left, |file| *file) else {
            return;
        };
        if m.insert_into(&mut right, file, |file| *file).is_some() {
            return;
        }
        batch(|| {
            from.files.set(left);
            to.files.set(right);
            self.drop_empty();
        });
    }

    /// A tab dropped beside a page: opens a second group with it.
    fn split(self, file: u32, from: u32) {
        let Some(source) = self.group(from) else {
            return;
        };
        let two = self.groups.get_untracked().len() > 1;
        if two || source.files.get_untracked().len() < 2 {
            return;
        }
        let id = self.next_id.get_untracked();
        batch(|| {
            self.next_id.set(id + 1);
            source.files.update(|files| files.retain(|&f| f != file));
            self.groups
                .update(|groups| groups.push(Group::new(id, vec![file])));
        });
    }
}

fn pane(editor: Editor, group: Group, link: &TabLink<u32, u32>) -> impl View + use<> {
    keyed_tabs(
        group.files,
        group.selected,
        |file| *file,
        |file| format!("file{file}.rs"),
        move |file| {
            row![
                label(format!("Contents of file{file}.rs")).flex(1.0),
                card(label("Split"))
                    .padding(Insets::uniform(12.0))
                    .test_id(format!("split {file}"))
                    .on_drop(move |tab: TabDrag<u32, u32>, _| editor.split(tab.key, tab.from)),
            ]
            .padding(Insets::uniform(12.0))
        },
    )
    .closable(true)
    .on_close(move |index| {
        group.files.update(|files| {
            files.remove(index);
        });
        editor.drop_empty();
    })
    .on_reorder(move |moved: Reorder<u32>| {
        group.files.update(|files| {
            moved.apply(files, |file| *file);
        })
    })
    .linked(link, group.id)
}

fn view(editor: Editor) -> impl View {
    let link = tab_link(move |m| editor.move_tab(m));
    let groups = editor.groups;
    dyn_view(
        move || groups.with(|g| g.iter().map(|g| g.id).collect::<Vec<_>>()),
        move |_| match groups.get_untracked().as_slice() {
            [] => label("No open files").boxed(),
            [only] => pane(editor, *only, &link).boxed(),
            [first, second, ..] => hsplitter(
                editor.ratio,
                pane(editor, *first, &link),
                pane(editor, *second, &link),
            )
            .boxed(),
        },
    )
}

fn main() {
    App::new()
        .title("Split tabs")
        .size(800.0, 400.0)
        .run(|| view(Editor::new()));
}

#[cfg(all(test, feature = "headless"))]
mod tests {
    use super::*;
    use sagui::core::accesskit::Role;
    use sagui::headless::TestHarness;

    fn app() -> (TestHarness, Editor) {
        let editor = Editor::new();
        let ui = TestHarness::new(view(editor)).with_size(800.0, 400.0);
        (ui, editor)
    }

    fn files(editor: Editor) -> Vec<Vec<u32>> {
        let groups = editor.groups.get();
        groups.iter().map(|g| g.files.get()).collect()
    }

    fn tab(ui: &mut TestHarness, file: u32) -> Point {
        let name = format!("file{file}.rs");
        ui.by_role(Role::Tab).name(&name).center()
    }

    /// Ctrl+Alt with PageUp or PageDown.
    fn press(ui: &mut TestHarness, key: Key) {
        ui.press_key(key, Modifiers::CTRL | Modifiers::ALT);
        ui.pump_frame();
        ui.pump_frame();
    }

    #[test]
    fn a_tab_dropped_beside_its_own_page_splits_and_the_empty_group_closes() {
        let (mut ui, editor) = app();
        let from = tab(&mut ui, 1);
        let split = ui.by_test_id("split 1").center();
        ui.drag(from, split);
        ui.pump_frame();
        assert_eq!(files(editor), [vec![2, 3], vec![1]]);
        // The only tab of the second group goes back: the group closes.
        let from = tab(&mut ui, 1);
        let to = tab(&mut ui, 2);
        ui.drag(from, to);
        ui.pump_frame();
        ui.pump_frame();
        assert_eq!(files(editor), [vec![2, 1, 3]]);
        assert_eq!(editor.group(0).unwrap().selected.get(), Some(1));
    }

    #[test]
    fn focus_follows_a_tab_while_the_groups_come_and_go() {
        let (mut ui, editor) = app();
        let from = tab(&mut ui, 1);
        let split = ui.by_test_id("split 1").center();
        ui.drag(from, split);
        ui.pump_frame();
        let one = tab(&mut ui, 1);
        ui.click_at(one);
        // To the first group, which leaves the second empty.
        press(&mut ui, Key::PageUp);
        assert_eq!(files(editor), [vec![2, 3, 1]]);
        ui.expect_text("Contents of file1.rs");
        let tree = ui.accessibility_tree();
        let focused = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        assert_eq!(focused.and_then(|(_, n)| n.label()), Some("file1.rs"));
    }
}
