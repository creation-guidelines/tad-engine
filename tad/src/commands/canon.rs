//! `tad canon`: every table in canonical form, only when the data checks out.
use super::declaration;
use crate::invocation::Places;
use crate::reply::Reply;
use anyhow::Result;

pub fn run(places: &Places) -> Result<Reply> {
    let changed = tad::canon(&places.data, &declaration(&places.tables)?)?;
    Ok(Reply::default().stdout(if changed.is_empty() {
        "canonical already\n".to_string()
    } else {
        format!("canonical now: {}\n", changed.join(", "))
    }))
}
