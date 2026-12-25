use super::*;

#[test]
fn what_is_sent_is_read_back() {
    let args = ["--open", "a b", "", "ä.txt"].map(OsString::from);
    let second = decode(&encode("/tmp/x".into(), args.clone().into_iter())).unwrap();
    assert_eq!(second.args, args);
    assert_eq!(second.cwd, PathBuf::from("/tmp/x"));
}

#[test]
fn a_broken_message_is_refused() {
    let good = encode("here".into(), ["one".into()].into_iter());
    for length in 0..good.len() {
        assert!(decode(&good[..length]).is_none(), "cut at {length}");
    }
    let mut longer = good.clone();
    longer.push(0);
    assert!(decode(&longer).is_none());
    assert!(decode(&[0; 4]).is_none(), "not even a folder");
    assert!(decode(&[0xff; 64]).is_none());
    let many = encode("here".into(), (0..STRINGS).map(|_| OsString::new()));
    assert!(decode(&many).is_none());
    let large = "x".repeat(LARGEST);
    assert!(decode(&encode(large.into(), std::iter::empty())).is_none());
}

/// What this test binary does when the next test starts it again: a second start,
/// which hands over and ends here.
#[test]
fn second_start() {
    if let Ok(app_id) = std::env::var("SAGUI_TEST_SECOND") {
        assert!(!claim(&app_id), "the second start did not hand over");
        std::process::exit(0);
    }
}

#[test]
fn a_second_process_hands_over_and_ends() {
    use std::{cell::RefCell, rc::Rc};
    let app_id = format!("dev.sagui.test{}", std::process::id());
    assert!(claim(&app_id));
    if cfg!(unix) && std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        // As on a build server: nothing to try.
        return;
    }
    let child = || {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["instance::tests::second_start", "--exact", "--quiet"])
            .env("SAGUI_TEST_SECOND", &app_id)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap()
    };
    // Before the application runs, as during a long setup.
    assert!(child().success());

    let seen: Rc<RefCell<Vec<SecondStart>>> = Rc::default();
    let into = seen.clone();
    RUNNING.with_borrow_mut(|running| {
        running.handler = Some(Box::new(move |second| into.borrow_mut().push(second)));
    });
    let (sender, tasks) = std::sync::mpsc::channel();
    let dispatcher = UiDispatcher::new(move |task| {
        let _ = sender.send(task);
    });
    start(Some(&app_id), &dispatcher);
    assert!(child().success());
    for _ in 0..2 {
        tasks
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("nothing arrived")();
    }
    let seen = seen.borrow();
    assert_eq!(seen[0].args[0], "instance::tests::second_start");
    assert_eq!(seen[1].cwd, std::env::current_dir().unwrap());
}
