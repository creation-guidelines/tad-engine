//! tad - a transparent database of text files in git.
//!
//! The run is: read what was typed into one typed invocation (`invocation`, with `by_hand` for what argenv
//! cannot read yet), run the one command it names (`commands`), say what it returned and end with its
//! exit code (`Finished::end`).
mod by_hand;
mod commands;
mod contract;
mod invocation;
mod reply;

use commands::Finished;
use invocation::Parsed;
use reply::Reply;
use std::process::ExitCode;

fn main() -> ExitCode {
    run(std::env::args().skip(1).collect()).end()
}

fn run(args: Vec<String>) -> Finished {
    let (call, warned) = match invocation::parse(args) {
        Parsed::Said(said) => return Finished::Said(said),
        Parsed::Call(call, warned) => (call, warned),
    };
    commands::run(*call)
        .unwrap_or_else(|e| Finished::Said(Reply::default().failed(&e)))
        .after(warned)
}
