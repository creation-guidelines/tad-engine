//! `tad fmt`: the base's .sql files laid out canonically.
use crate::invocation::Tools;
use crate::reply::Reply;
use std::path::Path;
use tad::base::Base;

/// Never refuses: what it says goes to stderr, and the run ends well.
pub fn run(base: &Base, sql_formatter: Option<&Path>, tools: &Tools) -> Reply {
    tad::fmt::fmt(
        base,
        sql_formatter,
        tools.duckdb.as_deref(),
        tools.tad_home.as_deref(),
        env!("CARGO_PKG_VERSION"),
    )
    .iter()
    .fold(Reply::default(), |said, line| {
        said.stderr(format!("{line}\n"))
    })
}
