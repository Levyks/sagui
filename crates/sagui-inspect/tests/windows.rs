//! What an inspector gets from the windows of an application, without a connection.
#![cfg(all(feature = "engine", debug_assertions))]
use sagui::core::tree::UiTree;
use sagui::prelude::*;
use sagui_inspect::job::Job;
use sagui_inspect::problems::Pixels;
use sagui_inspect::protocol::{Action, Item, Op, Reply, Request, Status, WindowInfo};
use sagui_inspect::server::{Connector, Window};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};

struct Page {
    key: u64,
    tree: UiTree,
}

fn page<V: View + 'static>(key: u64, f: impl FnOnce() -> V + 'static) -> Page {
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| f().build(tree));
    tree.set_root(root);
    tree.layout(Size::new(300., 200.));
    Page { key, tree }
}

struct App {
    connector: Connector,
    jobs: Sender<Job>,
    pages: Vec<Page>,
    /// The texts in the last picture.
    drawn: Rc<RefCell<Vec<String>>>,
}

impl App {
    fn new(pages: Vec<Page>) -> Self {
        let (jobs, receive) = channel();
        Self {
            connector: Connector::over(receive, "test".into()),
            jobs,
            pages,
            drawn: Rc::default(),
        }
    }

    fn ask(&mut self, window: Option<usize>, op: Op) -> Result<Reply, String> {
        let (send, answer) = channel();
        let _ = self.jobs.send(Job {
            request: Request { id: 1, window, op },
            answer: Box::new(move |reply| {
                let _ = send.send(reply);
            }),
        });
        let mut windows: Vec<Window<'_>> = self
            .pages
            .iter_mut()
            .map(|page| {
                let drawn = self.drawn.clone();
                Window {
                    key: page.key,
                    info: WindowInfo::default(),
                    tree: &mut page.tree,
                    picture: Box::new(move |tree, _| {
                        *drawn.borrow_mut() = tree
                            .text_runs()
                            .iter()
                            .filter(|run| {
                                let seen = run.visible_bounds();
                                seen.width() > 0.0 && seen.height() > 0.0
                            })
                            .map(|run| run.text.clone())
                            .collect();
                        Some((
                            Pixels {
                                width: 300,
                                height: 200,
                                scale: 1.0,
                                rgba: vec![255; 300 * 200 * 4],
                            },
                            None,
                        ))
                    }),
                }
            })
            .collect();
        self.connector.answer(&mut windows);
        match answer.try_recv().expect("an answer") {
            Reply::Error { message } => Err(message),
            reply => Ok(reply),
        }
    }

    fn tree(&mut self, window: usize) -> Vec<Item> {
        let op = Op::Tree {
            under: None,
            full: false,
        };
        match self.ask(Some(window), op) {
            Ok(Reply::Tree { items }) => items,
            other => panic!("{other:?}"),
        }
    }

    fn click(&mut self, window: Option<usize>, target: &str) -> Result<Reply, String> {
        let op = Op::Act {
            target: Some(target.into()),
            action: Action::Click,
        };
        self.ask(window, op)
    }

    fn status(&mut self) -> Status {
        match self.ask(None, Op::Status) {
            Ok(Reply::Status(status)) => status,
            other => panic!("{other:?}"),
        }
    }

    fn shot(&mut self, target: Option<&str>) -> Vec<String> {
        let op = Op::Shot {
            target: target.map(str::to_owned),
            mark: true,
        };
        assert!(matches!(self.ask(None, op), Ok(Reply::Picture(_))));
        self.drawn.borrow().clone()
    }
}

#[test]
fn an_id_means_one_widget_of_one_window() {
    let (kept, deleted) = (signal(0), signal(0));
    let mut app = App::new(vec![
        page(70, move || {
            col![button("Keep").on_click(move || kept.set(1))]
        }),
        page(71, move || {
            col![button("Delete everything").on_click(move || deleted.set(1))]
        }),
    ]);
    let id = |items: Vec<Item>, name: &str| items.into_iter().find(|i| i.name == name).unwrap().id;
    let keep = id(app.tree(0), "Keep");
    let delete = id(app.tree(1), "Delete everything");
    assert_ne!(keep, delete);
    // Not in another window, also when it has a widget with the same place in its tree.
    let refused = app.click(Some(1), &keep).unwrap_err();
    assert!(refused.contains("another window"), "{refused}");
    assert!(app.click(Some(0), &delete).is_err());
    assert_eq!((kept.get(), deleted.get()), (0, 0));
    // An id is enough to know the window.
    app.click(None, &delete).unwrap();
    assert_eq!((kept.get(), deleted.get()), (0, 1));

    let select = Op::Select {
        target: Some(delete.clone()),
    };
    app.ask(None, select).unwrap();
    let status = app.status();
    assert_eq!(status.selected.as_ref(), Some(&delete));
    assert_eq!(status.selected_window, 1);
    // Windows move up when one closes. What was selected stays what it was.
    app.pages.remove(0);
    let status = app.status();
    assert_eq!(status.selected.as_ref(), Some(&delete));
    assert_eq!(status.selected_window, 0);
    // What changed is asked about the window that was acted in, not the one in front.
    let changes = app.ask(None, Op::Changes);
    let Ok(Reply::Changes { changes }) = changes else {
        panic!("{changes:?}")
    };
    // The button has the focus since it was pressed.
    assert!(
        changes.iter().all(|c| c.contains("Delete everything")),
        "{changes:?}"
    );
    // A new window does not get the number of the closed one.
    app.pages.push(page(72, || col![button("New")]));
    assert!(app.click(None, &keep).unwrap_err().contains("closed"));
    let new = id(app.tree(1), "New");
    assert!(new != keep && new != delete);
    app.pages.remove(0);
    assert_eq!(app.status().selected, None);
    assert!(app.ask(None, Op::Changes).unwrap_err().contains("closed"));
}

#[test]
fn a_password_is_in_no_picture_also_when_it_is_shown() {
    let mut app = App::new(vec![page(1, || {
        col![
            password_box(signal(String::from("hunter2"))).label("Password"),
            text("Below"),
        ]
    })]);
    let masked = app.shot(None);
    assert!(masked.iter().any(|t| t == "Below"));
    let show = app
        .tree(0)
        .into_iter()
        .find(|i| i.kind == "button")
        .expect("a button that shows the password");
    app.click(None, &show.id).unwrap();
    let on_screen = |app: &App| {
        let runs = app.pages[0].tree.text_runs();
        runs.iter().any(|run| run.text.contains("hunter2"))
    };
    assert!(on_screen(&app), "the user sees it now");
    let picture = app.shot(None);
    assert!(!picture.iter().any(|t| t.contains("hunter")), "{picture:?}");
    let told = [
        app.ask(None, Op::Problems),
        app.ask(None, Op::Changes),
        app.ask(
            None,
            Op::Show {
                target: "Password".into(),
            },
        ),
        Ok(Reply::Tree { items: app.tree(0) }),
    ];
    for reply in told {
        let told = format!("{reply:?}");
        assert!(!told.contains("hunter"), "{told}");
    }
    assert!(on_screen(&app), "the user still sees it");
}

#[test]
fn a_picture_of_a_widget_leaves_the_window_where_it_was() {
    let list = |n: i32| {
        scroll_viewer(for_each((0..n).collect::<Vec<i32>>(), move |_, i| {
            button(format!("{n} Row {i}"))
        }))
        .height(120)
    };
    // One scroll view inside another.
    let mut app = App::new(vec![page(1, move || {
        scroll_viewer(col![list(30), list(40), list(50)])
    })]);
    let places = |app: &mut App| -> Vec<_> {
        let items = app.tree(0).into_iter();
        items.map(|i| (i.name, i.bounds)).collect()
    };
    let before = places(&mut app);
    let picture = app.shot(Some("50 Row 44"));
    assert!(picture.iter().any(|t| t == "50 Row 44"), "{picture:?}");
    assert_eq!(places(&mut app), before);
}

#[test]
fn the_outline_costs_nothing_for_each_frame() {
    let mut app = App::new(vec![page(1, || {
        scroll_viewer(for_each((0..3000).collect::<Vec<i32>>(), |_, i| {
            button(format!("Row {i}"))
        }))
    })]);
    let highlight = Op::Highlight {
        target: Some("Row 1".into()),
    };
    app.ask(None, highlight).unwrap();
    let page = &app.pages[0];
    let start = std::time::Instant::now();
    let first = app.connector.marks(1, &page.tree).len();
    let once = start.elapsed();
    let start = std::time::Instant::now();
    for _ in 0..20 {
        assert_eq!(app.connector.marks(1, &page.tree).len(), first);
    }
    assert!(first > 0);
    assert!(start.elapsed() < once, "{:?} {once:?}", start.elapsed());
}
