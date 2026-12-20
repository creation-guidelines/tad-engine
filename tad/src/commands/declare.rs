//! `tad declare --from-sql FILE`: a schema written in SQL, translated into a declaration.
use crate::reply::Reply;
use anyhow::{Context, Result};

pub fn run(from_sql: &str) -> Result<Reply> {
    let sql = std::fs::read_to_string(from_sql).with_context(|| format!("reading {from_sql}"))?;
    Ok(Reply::default().stdout(toml::to_string(&tad::from_sql(&sql)?)?))
}
