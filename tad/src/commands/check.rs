//! `tad check`: every row of every declared table, the rules across tables, and every named statement.
use super::declaration;
use crate::invocation::{Declared, Tools};
use crate::reply::Reply;
use anyhow::{Context, Result};
use tad::base::Base;
use tad::sql::DuckDb;
use tad::statements::check::{self, Checked, Verdict};
use tad::Declaration;

pub fn run(base: &Base, declared: Declared, tools: &Tools) -> Result<Reply> {
    let d = match declared {
        Declared::FromSql(s) => {
            tad::from_sql(&std::fs::read_to_string(&s).with_context(|| format!("reading {s}"))?)?
        }
        Declared::InTables => declaration(base.tables_file())?,
    };
    let (rows, mut problems) = tad::check(base.data_dir(), &d)?;
    let statements = statements(base, &d, tools).unwrap_or_else(|e| {
        problems.push(format!("the named statements were not checked: {e:#}"));
        Checked::default()
    });
    let mut said = Reply::default();
    for finding in &statements.findings {
        match finding.verdict {
            Verdict::Refused(_) => problems.push(finding.to_string()),
            Verdict::NotBound(_) => said = said.stderr(format!("{finding}\n")),
        }
    }
    for p in &problems {
        said = said.stdout(format!("{p}\n"));
    }
    let counted = |first: String| match statements.statements {
        0 => first,
        n => format!("{first} and {n} statements"),
    };
    Ok(if problems.is_empty() {
        said.stdout(match statements.statements {
            0 => format!("all is well: {} tables, {rows} rows\n", d.tables.len()),
            n => format!(
                "all is well: {} tables, {rows} rows, {n} statements\n",
                d.tables.len()
            ),
        })
    } else {
        said.stdout(format!(
            "{}\n",
            counted(format!("{} problems in {rows} rows", problems.len()))
        ))
        .exiting(1)
    })
}

/// The named statements checked; DuckDB is found, or installed, only where the base keeps one.
fn statements(base: &Base, d: &Declaration, tools: &Tools) -> Result<Checked> {
    let files = check::files(base)?;
    if files.is_empty() {
        return Ok(Checked::default());
    }
    let engine = DuckDb::pinned(tools.duckdb.as_deref(), tools.tad_home.as_deref())?;
    check::check(base, d, &files, &engine)
}
