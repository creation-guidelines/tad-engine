//! `tad set TABLE --key K --set FIELD=VALUE`: one row added or updated, checked.
use super::declaration;
use crate::invocation::Places;
use crate::reply::Reply;
use anyhow::Result;

pub fn run(
    places: &Places,
    table: &str,
    key: &[String],
    changes: &[(String, String)],
) -> Result<Reply> {
    let said = tad::set(
        &places.data,
        &declaration(&places.tables)?,
        table,
        key,
        changes,
    )?;
    Ok(Reply::default().stdout(format!("{said}\n")))
}
