You are building a user interface in Rust with sagui, a GUI library you may not know.

Your project is `<run>`. Read `TASK.md` there and build what it asks for in `src/lib.rs`
(more files under `src/` are fine). Keep `pub fn view() -> impl View`: the page is opened and
tested through it.

- The library, with its documentation (`README.md`, `crates/sagui/docs/`) and examples, is in `<sagui>`.
  Read what you need there. Change nothing in it.
- Run cargo as `python cargo.py <arguments>` inside your project, for example
  `python cargo.py check` or `python cargo.py test`. It is plain cargo that also keeps a log.
- You may add tests under `tests/`. No window can be opened; `crates/sagui/docs/headless-testing.md` says how
  to try and picture a page without one.
- Work only in these two folders. Do not use the web, other agents, or anything about sagui
  found elsewhere on this computer.
- Nobody answers questions. Decide, and stop when you believe a demanding user would be content
  with how the page works and looks at every size the task names.

End with at most five lines: what you built, and what you know is not right or not checked.
