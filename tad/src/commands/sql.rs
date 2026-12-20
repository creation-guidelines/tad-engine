//! `tad sql STATEMENT`: the data asked in SQL; a change is kept only if every rule still holds.
use super::{declaration, outcome};
use crate::invocation::{SqlText, Tools};
use crate::reply::Reply;
use anyhow::{Context, Result};
use tad::base::Base;

pub fn run(base: &Base, tools: &Tools, statement: SqlText, format: &str) -> Result<Reply> {
    let statement = match statement {
        SqlText::Given(s) => s,
        SqlText::InFile(f) => {
            std::fs::read_to_string(&f).with_context(|| format!("reading {f}"))?
        }
    };
    let engine = tools.engine()?;
    let said = tad::sql::sql(
        base.data_dir(),
        &declaration(base.tables_file())?,
        &statement,
        &engine,
        format,
    )?;
    Ok(outcome(&said))
}
