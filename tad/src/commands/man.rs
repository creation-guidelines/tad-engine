//! `tad man`: the man page, generated from the contract.
use crate::contract::{commands, program, Contract};
use crate::reply::Reply;
use anyhow::Result;
use argenv_resolve::generate;

pub fn run(date: &str) -> Result<Reply> {
    let commands = commands();
    Ok(Reply::default().stdout(generate::man_page(
        &program(&commands, date),
        &Contract::records(),
    )?))
}
