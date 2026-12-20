//! `tad export sqlite|duckdb FILE`: the base as one database file.
use super::declaration;
use crate::invocation::Tools;
use crate::reply::Reply;
use anyhow::Result;
use std::path::Path;
use tad::base::Base;

pub fn run(base: &Base, tools: &Tools, kind: tad::export::Kind, file: &Path) -> Result<Reply> {
    let engine;
    let target = match kind {
        tad::export::Kind::Duckdb => {
            engine = tools.engine()?;
            tad::export::Target::Duckdb(&engine)
        }
        tad::export::Kind::Sqlite => tad::export::Target::Sqlite,
    };
    let done = tad::export::export(
        base.data_dir(),
        &declaration(base.tables_file())?,
        target,
        file,
    )?;
    Ok(Reply::default().stdout(format!("{}\n", done.said(file))))
}
