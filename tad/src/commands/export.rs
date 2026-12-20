//! `tad export sqlite|duckdb FILE`: the base as one database file.
use super::declaration;
use crate::invocation::{Places, Tools};
use crate::reply::Reply;
use anyhow::Result;
use std::path::Path;

pub fn run(places: &Places, tools: &Tools, kind: tad::export::Kind, file: &Path) -> Result<Reply> {
    let engine;
    let target = match kind {
        tad::export::Kind::Duckdb => {
            engine = tools.engine()?;
            tad::export::Target::Duckdb(&engine)
        }
        tad::export::Kind::Sqlite => tad::export::Target::Sqlite,
    };
    let done = tad::export::export(&places.data, &declaration(&places.tables)?, target, file)?;
    Ok(Reply::default().stdout(format!("{}\n", done.said(file))))
}
