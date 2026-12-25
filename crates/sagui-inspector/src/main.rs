//! `sagui-inspect`: developer tools for running sagui applications.

mod android;
mod cli;
mod mcp;
mod session;
mod watch;
mod web;
mod window;

fn main() -> std::process::ExitCode {
    let code = cli::run(std::env::args().skip(1).collect());
    sagui_inspect::adb::close_all();
    code
}
