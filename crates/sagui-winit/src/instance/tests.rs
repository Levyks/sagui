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
        claim(&app_id);
        panic!("the second start did not hand over");
    }
}

/// Runs what arrives at the listener, as the event loop would.
fn pump(tasks: &std::sync::mpsc::Receiver<Box<dyn FnOnce() + Send>>) {
    #[cfg(windows)]
    // SAFETY: the message is ours and the pointers live through the calls.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PM_REMOVE, PeekMessageW,
        };
        let mut message = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&message);
        }
    }
    while let Ok(task) = tasks.try_recv() {
        task();
    }
    std::thread::sleep(std::time::Duration::from_millis(10));
}

#[test]
fn a_second_process_hands_over_and_ends() {
    use std::{cell::RefCell, rc::Rc};
    let app_id = format!("dev.sagui.test{}", std::process::id());
    let message = encode(OsString::new(), std::iter::empty());
    let system::Start::First(claim) = system::claim(&app_id, &message) else {
        // No runtime folder, as on a build server: nothing to try.
        assert!(cfg!(unix) && std::env::var_os("XDG_RUNTIME_DIR").is_none());
        return;
    };
    let seen: Rc<RefCell<Vec<SecondStart>>> = Rc::default();
    let into = seen.clone();
    let (sender, tasks) = std::sync::mpsc::channel();
    Claimed {
        claim,
        handler: Box::new(move |second| into.borrow_mut().push(second)),
        serve: system::serve,
    }
    .serve(UiDispatcher::new(move |task| {
        let _ = sender.send(task);
    }));
    let mut children: Vec<_> = (0..2)
        .map(|_| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["instance::tests::second_start", "--exact", "--quiet"])
                .env("SAGUI_TEST_SECOND", &app_id)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    let started = web_time::Instant::now();
    while seen.borrow().len() < 2 {
        pump(&tasks);
        assert!(started.elapsed().as_secs() < 20, "nothing arrived");
    }
    for child in &mut children {
        while child.try_wait().unwrap().is_none() {
            pump(&tasks);
        }
        assert!(child.wait().unwrap().success());
    }
    let seen = seen.borrow();
    assert_eq!(seen[0].args[0], "instance::tests::second_start");
    assert_eq!(seen[0].cwd, std::env::current_dir().unwrap());
}
