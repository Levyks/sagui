//! Cards dragged between two columns, and files dropped from the file manager.
//!
//! Drag a card onto the other column, or press its button: every drag has another
//! way to do the same. Escape cancels a drag.

use sagui::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Task(u32);

const NAMES: [&str; 4] = [
    "Write the report",
    "Call the supplier",
    "Fix the door",
    "Order paper",
];

#[derive(Clone, Copy)]
struct Board {
    /// The tasks of the open column and of the done one.
    columns: [RwSignal<Vec<u32>>; 2],
    files: RwSignal<Vec<String>>,
}

impl Board {
    fn new() -> Self {
        Self {
            columns: [signal(vec![0, 1, 2, 3]), signal(Vec::new())],
            files: signal(Vec::new()),
        }
    }

    fn move_to(self, task: Task, column: usize) {
        self.columns[1 - column].update(|c| c.retain(|&t| t != task.0));
        self.columns[column].update(|c| c.push(task.0));
    }
}

fn task_card(board: Board, task: u32, column: usize, action: &'static str) -> impl View {
    let name = NAMES[task as usize];
    card(
        row![
            label(name).flex(1.0),
            button(action)
                .accessible_label(format!("{action}: {name}"))
                .on_click_with(move |cx| {
                    board.move_to(Task(task), 1 - column);
                    cx.announce(format!("{name} moved"));
                }),
        ]
        .gap(8)
        .align(Alignment::Center),
    )
    .padding(Insets::uniform(8.0))
    .accessible_label(name)
    .test_id(name)
    .draggable(move || Task(task))
}

fn column(board: Board, index: usize, title: &'static str, action: &'static str) -> impl View {
    let tasks = board.columns[index];
    col![
        label(title),
        for_each_keyed(
            move || tasks.get(),
            |task| *task,
            move |_, task| task_card(board, task.get_untracked(), index, action),
        ),
    ]
    .gap(8)
    // Room for the outline a drop draws around the column.
    .padding(Insets::uniform(8.0))
    .test_id(title)
    // A column only takes tasks it does not have yet.
    .accept_drop(move |task: &Task| !tasks.get_untracked().contains(&task.0))
    .on_drop(move |task: Task, _| board.move_to(task, index))
    .min_size(220.0, 260.0)
    .flex(1.0)
}

fn view(board: Board) -> impl View {
    let files = board.files;
    // Dropped or chosen, the files are of one type.
    let add = move |added: Vec<system::PickedFile>| {
        files.set(added.iter().map(|file| file.name().to_owned()).collect());
    };
    let choose = move || {
        let picker = system::FilePicker::new().kinds([".txt", ".md"]).multiple();
        let _ = system::pick_files(picker, add);
    };
    col![
        row![
            column(board, 0, "Open", "Done"),
            column(board, 1, "Finished", "Reopen"),
        ]
        .gap(16),
        drop_zone(
            card(
                row![
                    label(move || match files.with(|f| f.join(", ")) {
                        text if text.is_empty() => "Drop text files here".to_owned(),
                        text => text,
                    })
                    .flex(1),
                    button("Choose files").on_click(choose),
                ]
                .align(Alignment::Center),
            )
            .padding(Insets::uniform(16.0)),
        )
        .accept_extensions(["txt", "md"])
        .on_files(move |dropped, _| add(dropped))
        .test_id("files"),
    ]
    .gap(16)
    .padding(Insets::uniform(16.0))
}

fn main() {
    App::new()
        .title("Drag and drop")
        .size(560.0, 420.0)
        .run(|| view(Board::new()));
}

#[cfg(all(test, feature = "headless"))]
mod tests {
    use super::*;
    use sagui::headless::TestHarness;

    fn app() -> (TestHarness, Board) {
        let board = Board::new();
        let ui = TestHarness::new(view(board)).with_size(560.0, 420.0);
        (ui, board)
    }

    #[test]
    fn a_card_is_dragged_to_the_other_column_and_back() {
        let (mut ui, board) = app();
        let to = ui.by_test_id("Finished").center();
        ui.by_test_id("Fix the door").drag_to(to);
        assert_eq!(board.columns[0].get(), [0, 1, 3]);
        assert_eq!(board.columns[1].get(), [2]);
        let to = ui.by_test_id("Open").center();
        ui.by_test_id("Fix the door").drag_to(to);
        assert_eq!(board.columns[0].get(), [0, 1, 3, 2]);
        assert!(board.columns[1].get().is_empty());
    }

    #[test]
    fn a_card_moves_by_keyboard_too_and_says_so() {
        let (mut ui, board) = app();
        ui.button("Done: Order paper")
            .perform(sagui::core::accesskit::Action::Click);
        assert_eq!(board.columns[1].get(), [3]);
        ui.expect_text("Order paper moved");
    }

    #[test]
    fn only_text_files_are_taken_by_the_file_area() {
        let (mut ui, board) = app();
        let at = ui.by_test_id("files").center();
        ui.drop_files(at, ["/a/photo.png", "/a/notes.md", "/a/todo.TXT"]);
        assert_eq!(board.files.get(), ["notes.md", "todo.TXT"]);
        let chosen = system::PickedFile::from_bytes("plan.txt", "", *b"");
        ui.system().pick(vec![chosen]);
        ui.button("Choose files").click();
        ui.run_tasks();
        assert_eq!(board.files.get(), ["plan.txt"]);
    }
}
