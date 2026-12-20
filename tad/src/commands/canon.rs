//! `tad canon`: every table in canonical form, only when the data checks out.
use super::declaration;
use crate::reply::Reply;
use anyhow::Result;
use tad::base::Base;

pub fn run(base: &Base) -> Result<Reply> {
    let changed = tad::canon(base.data_dir(), &declaration(base.tables_file())?)?;
    Ok(Reply::default().stdout(if changed.is_empty() {
        "canonical already\n".to_string()
    } else {
        format!("canonical now: {}\n", changed.join(", "))
    }))
}
