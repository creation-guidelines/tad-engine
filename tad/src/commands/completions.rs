//! `tad completions SHELL`: the shell's completions, generated from the contract.
use crate::reply::Reply;
use anyhow::Result;
use argenv_resolve::generate::{self, Shell};
use tad::contract::{commands, program, Contract};

pub fn run(shell: Shell) -> Result<Reply> {
    let commands = commands();
    Ok(Reply::default().stdout(generate::completions(
        shell,
        &program(&commands, ""),
        &Contract::records(),
    )?))
}
