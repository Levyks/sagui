//! Who may talk to an application, and what they get.
#![cfg(all(feature = "engine", debug_assertions))]
use sagui::core::tree::UiTree;
use sagui::prelude::*;
use sagui_inspect::client::{Client, apps};
use sagui_inspect::protocol::{
    Action, Card, Op, Reply, VERSION, WindowInfo, cards_dir, keep_cards_in,
};
use sagui_inspect::server::{Connector, Window};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc::channel;
use std::time::Duration;

/// Sends one line to a new connection and reads one. `None` if the application hangs up.
fn raw(card: &Card, line: &str) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", card.port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    // It may hang up before it has heard all of a long line.
    let line = format!("{line}\n");
    if let Err(e) = stream.write_all(line.as_bytes()) {
        use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset};
        assert!(
            matches!(e.kind(), BrokenPipe | ConnectionAborted | ConnectionReset),
            "{e}"
        );
        return None;
    }
    let mut out = String::new();
    match BufReader::new(stream).read_line(&mut out) {
        Ok(n) if n > 0 => Some(out),
        Ok(_) => None,
        // Closed with our line unread.
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ) =>
        {
            None
        }
        Err(e) => panic!("still open without an answer: {e}"),
    }
}

// One test, since an application has one card.
#[test]
fn only_an_inspector_with_the_token_is_served() {
    keep_cards_in(std::env::temp_dir().join("sagui-inspect-tests"));
    let clicks = signal(0);
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| {
        col![
            button("Save").on_click(move || clicks.update(|n| *n += 1)),
            text(move || format!("Saved {} times", clicks.get())),
        ]
        .build(tree)
    });
    tree.set_root(root);
    tree.layout(Size::new(400., 300.));
    let (wake, woken) = channel();
    let mut connector = Connector::start(move || {
        let _ = wake.send(());
    })
    .unwrap();
    let mine = || apps().into_iter().find(|c| c.pid == std::process::id());
    let card = mine().expect("the application can be found");
    assert_eq!(card.token.len(), 48);

    // Many that ask at the same time get a number each.
    let asked: Vec<_> = (0..12)
        .map(|_| std::thread::spawn(|| sagui_inspect::listen::free_number().unwrap()))
        .collect();
    let mut numbers: Vec<u32> = asked.into_iter().map(|t| t.join().unwrap()).collect();
    for number in &numbers {
        let _ = std::fs::remove_file(cards_dir().join(format!("{number}.json")));
    }
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), 12);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = cards_dir().join(format!("{}.json", card.pid));
        let mode = std::fs::metadata(file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "others can read the token");
    }
    let hello = |token: &str, version: u32| {
        format!(r#"{{"id":1,"op":"hello","token":"{token}","version":{version}}}"#)
    };
    // Nothing without the token, not even an error.
    assert_eq!(raw(&card, r#"{"id":1,"op":"tree"}"#), None);
    assert_eq!(raw(&card, &hello("", VERSION)), None);
    assert_eq!(raw(&card, &hello(&"0".repeat(48), VERSION)), None);
    assert_eq!(raw(&card, "GET / HTTP/1.1"), None);
    assert!(woken.try_recv().is_err(), "a stranger woke the application");
    // Another version is told what to do.
    let said = raw(&card, &hello(&card.token, VERSION + 1)).unwrap();
    assert!(said.contains("Install the sagui-inspector"), "{said}");

    // Strangers that say nothing get no thread each: the oldest have to go. The last ones
    // are gone soon as well.
    let started = std::time::Instant::now();
    let mut crowd: Vec<_> = (0..300)
        .map(|_| TcpStream::connect(("127.0.0.1", card.port)).unwrap())
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    let turned_away = crowd
        .iter()
        .filter(|s| {
            let mut s = *s;
            s.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
            match std::io::Read::read(&mut s, &mut [0]) {
                Ok(n) => n == 0,
                Err(e) => matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ),
            }
        })
        .count();
    assert!(turned_away >= 280, "{turned_away} of 300");
    // Also one that says a little all the time.
    let mut slow = crowd.pop().unwrap();
    while started.elapsed() < Duration::from_secs(6) && slow.write_all(b" ").is_ok() {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(started.elapsed() < Duration::from_secs(5), "still there");
    assert_eq!(raw(&card, &" ".repeat(100_000)), None);

    let inspector = std::thread::spawn(move || {
        // The places for strangers are all taken, again and again. We come in all the same.
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let siege = std::thread::spawn({
            let (stop, port) = (stop.clone(), card.port);
            move || {
                let mut held = std::collections::VecDeque::new();
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    held.extend(TcpStream::connect(("127.0.0.1", port)));
                    if held.len() > 40 {
                        held.pop_front();
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        std::thread::sleep(Duration::from_millis(300));
        for i in 0..20 {
            assert!(Client::connect(&card).is_ok(), "locked out at {i}");
        }
        // Who only looks is refused the rest by the application itself.
        let mut looker = Client::connect_to(&card, true).unwrap();
        assert!(looker.ask(None, Op::Status).is_ok());
        let act = Op::Act {
            target: Some("Save".into()),
            action: Action::Click,
        };
        for op in [
            act,
            Op::Resize {
                width: 300.0,
                height: 300.0,
            },
            Op::Theme {
                dark: Some(true),
                keep: true,
            },
            Op::Raise,
            Op::Pick { on: true },
        ] {
            let said = looker.ask(None, op).unwrap_err();
            assert!(said.contains("look only"), "{said}");
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        siege.join().unwrap();
        let mut client = Client::connect(&card).unwrap();
        let tree = client.ask(
            None,
            Op::Tree {
                under: None,
                full: false,
            },
        );
        let act = client.ask(
            None,
            Op::Act {
                target: Some("Save".into()),
                action: Action::Click,
            },
        );
        let changes = client.ask(None, Op::Changes);
        let lost = client.ask(Some(7), Op::Problems);
        let pick = client.ask(None, Op::Pick { on: true });
        let theme = |dark, keep| Op::Theme { dark, keep };
        client.ask(None, theme(Some(true), false)).unwrap();
        (tree, act, changes, lost, pick)
    });
    let mut picked = false;
    let own = tree.theme().dark;
    let mut dark = false;
    while !inspector.is_finished() || connector.picking() || tree.theme().dark != own {
        if woken.recv_timeout(Duration::from_secs(10)).is_err() {
            break;
        }
        let mut windows = [Window {
            key: 0,
            info: WindowInfo::default(),
            tree: &mut tree,
            picture: Box::new(|_, _| None),
        }];
        connector.answer(&mut windows);
        drop(windows);
        picked |= connector.picking();
        dark |= tree.theme().dark;
    }
    let after = tree.theme().dark;
    let (tree, act, changes, lost, pick) = inspector.join().unwrap();
    assert!(
        matches!(tree, Ok(Reply::Tree { ref items }) if items.iter().any(|i| i.name == "Save")),
        "{tree:?}"
    );
    assert!(act.is_ok(), "{act:?}");
    assert!(
        matches!(changes, Ok(Reply::Changes { ref changes }) if changes.iter().any(|c| c.contains("Saved 1 times"))),
        "{changes:?}"
    );
    assert!(lost.is_err(), "there is no window 7: {lost:?}");
    assert!(pick.is_ok());
    assert!(picked, "picking was on");
    assert!(!connector.picking(), "picking ends with the inspector");
    assert!(dark, "the theme was forced");
    assert_eq!(after, own, "the theme is as before");

    let file = cards_dir().join(format!("{}.json", std::process::id()));
    drop(connector);
    assert!(!file.exists(), "the card outlives the application");
}
