//! `tad set TABLE --key K --set FIELD=VALUE`: one row added or updated, checked.
use super::declaration;
use crate::reply::Reply;
use anyhow::Result;
use tad::base::Base;

pub fn run(
    base: &Base,
    table: &str,
    key: &[String],
    changes: &[(String, String)],
) -> Result<Reply> {
    let said = tad::set(
        base.data_dir(),
        &declaration(base.tables_file())?,
        table,
        key,
        changes,
    )?;
    Ok(Reply::default().stdout(format!("{said}\n")))
}
