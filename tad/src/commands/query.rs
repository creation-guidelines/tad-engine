//! `tad query NAME` and `tad record NAME`: a named statement of queries/ or records/, with the parameters
//! its header declares. A query changes nothing; a record's change is kept only if every rule holds.
use super::{declaration, outcome};
use crate::invocation::NamedCall;
use crate::reply::Reply;
use anyhow::{Context, Result};

pub fn query(named: NamedCall) -> Result<Reply> {
    ask(named, "query", tad::sql::query)
}

pub fn record(named: NamedCall) -> Result<Reply> {
    ask(named, "record", tad::sql::sql)
}

fn ask(
    named: NamedCall,
    verb: &str,
    run: fn(
        &std::path::Path,
        &tad::Declaration,
        &str,
        &dyn tad::sql::SqlEngine,
        &str,
    ) -> Result<tad::sql::Outcome>,
) -> Result<Reply> {
    let body = named.statement.bind(&named.params)?;
    let engine = named.tools.engine()?;
    let d = declaration(named.base.tables_file())?;
    let said = run(named.base.data_dir(), &d, &body, &engine, &named.format)
        .with_context(|| format!("{verb} {}", named.statement.name))?;
    Ok(outcome(&said))
}
