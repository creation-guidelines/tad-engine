//! Each command's procedure, one module named for it. `run` says which; the module says how, and
//! returns what is to be said and the exit code - printing and exiting are `main`'s.
use crate::invocation::Call;
use crate::reply::Reply;
use anyhow::{Context, Result};
use std::path::Path;
use std::process::ExitCode;

mod canon;
mod check;
mod completions;
mod declare;
mod engine;
mod export;
mod fmt;
mod init;
mod man;
mod query;
mod set;
mod sql;
mod statements;
mod view;

/// How a command ended: what it said, or what it said and the server it now runs.
pub enum Finished {
    Said(Reply),
    /// `view serve`: the address is said first, and the server runs until it is stopped.
    Serving(Reply, tad::view::serve::Server),
}

impl Finished {
    /// Says what the command said and ends with its exit code; a server, once the address is said, runs until
    /// it is stopped.
    pub fn end(self) -> ExitCode {
        match self {
            Finished::Said(said) => {
                said.say();
                said.code()
            }
            Finished::Serving(said, server) => {
                said.say();
                match server.run() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        let failed = Reply::default().failed(&e);
                        failed.say();
                        failed.code()
                    }
                }
            }
        }
    }

    /// What was said before the command ran comes first.
    pub fn after(self, earlier: Reply) -> Finished {
        match self {
            Finished::Said(said) => Finished::Said(said.after(earlier)),
            Finished::Serving(said, server) => Finished::Serving(said.after(earlier), server),
        }
    }
}

pub fn run(call: Call) -> Result<Finished> {
    let said = match call {
        Call::Init { dir } => init::run(&dir)?,
        Call::Declare { from_sql } => declare::run(&from_sql)?,
        Call::Check {
            base,
            declared,
            tools,
        } => check::run(&base, declared, &tools)?,
        Call::Canon { base } => canon::run(&base)?,
        Call::View(view) => return view::run(view),
        Call::Export {
            base,
            tools,
            kind,
            file,
        } => export::run(&base, &tools, kind, &file)?,
        Call::Engine { tad_home } => engine::run(tad_home.as_deref())?,
        Call::Sql {
            base,
            tools,
            statement,
            format,
        } => sql::run(&base, &tools, statement, &format)?,
        Call::Query(named) => query::query(named)?,
        Call::Record(named) => query::record(named)?,
        Call::Fmt {
            base,
            sql_formatter,
            tools,
        } => fmt::run(&base, sql_formatter.as_deref(), &tools),
        Call::Statements { base, kind } => statements::run(&base, kind)?,
        Call::Set {
            base,
            table,
            key,
            changes,
        } => set::run(&base, &table, &key, &changes)?,
        Call::Completions { shell } => completions::run(shell)?,
        Call::Man { date } => man::run(&date)?,
    };
    Ok(Finished::Said(said))
}

fn declaration(path: &Path) -> Result<tad::Declaration> {
    Ok(toml::from_str(
        &std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?,
    )?)
}

/// What a statement gave: its rows on stdout, alone, for a parser to read; the tables it changed as one
/// `changed: TABLE, ...` line on stderr (decision 2026-12-09-changed-line-on-stderr - ikb reads it there).
fn outcome(outcome: &tad::sql::Outcome) -> Reply {
    let said = Reply::default().stdout(outcome.printed.as_str());
    if outcome.changed.is_empty() {
        said
    } else {
        said.stderr(format!("changed: {}\n", outcome.changed.join(", ")))
    }
}
