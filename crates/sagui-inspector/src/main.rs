//! `sagui-inspect`: developer tools for running sagui applications.

mod cli;
mod mcp;
mod session;
mod watch;
mod web;
mod window;

fn main() -> std::process::ExitCode {
    cli::run(std::env::args().skip(1).collect())
}
