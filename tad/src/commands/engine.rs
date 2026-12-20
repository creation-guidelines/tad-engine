//! `tad engine`: DuckDB's pinned binary, installed for tad.
use crate::reply::Reply;
use anyhow::Result;
use std::path::Path;

pub fn run(tad_home: Option<&Path>) -> Result<Reply> {
    let path = tad::sql::install_engine(tad_home)?;
    Ok(Reply::default().stdout(format!(
        "DuckDB {} installed for tad at {}\n",
        tad::sql::DUCKDB_VERSION,
        path.display()
    )))
}
