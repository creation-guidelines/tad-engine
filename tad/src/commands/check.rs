//! `tad check`: every row of every declared table, and the rules across tables.
use super::declaration;
use crate::invocation::{Declared, Places};
use crate::reply::Reply;
use anyhow::{Context, Result};

pub fn run(places: &Places, declared: Declared) -> Result<Reply> {
    let d = match declared {
        Declared::FromSql(s) => {
            tad::from_sql(&std::fs::read_to_string(&s).with_context(|| format!("reading {s}"))?)?
        }
        Declared::InTables => declaration(&places.tables)?,
    };
    let (rows, problems) = tad::check(&places.data, &d)?;
    let mut said = Reply::default();
    for p in &problems {
        said = said.stdout(format!("{p}\n"));
    }
    Ok(if problems.is_empty() {
        said.stdout(format!(
            "all is well: {} tables, {rows} rows\n",
            d.tables.len()
        ))
    } else {
        said.stdout(format!("{} problems in {rows} rows\n", problems.len()))
            .exiting(1)
    })
}
