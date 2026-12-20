//! What argenv cannot read yet, read by hand - the one place, named, so that each line here is a gap to
//! raise for argenv, not a habit of tad's (backlog argenv-surface). The gaps:
//!
//! 1. Top-level help and version: argenv generates the man page and the completions from the contract but
//!    no `--help`, `-h`, `help`, `-V` or `--version`; tad writes them from `Command::ALL`.
//! 2. Subcommand aliases: `q` and `r` for `query` and `record`; argenv takes the first word as the
//!    subcommand's exact token.
//! 3. A flag whose value must be known before the rest is read: `--tables` finds the named statement,
//!    whose own parameters the contract cannot declare.
//! 4. Parameters declared by data: a named statement's `--P V` (or `--P=V`) are declared in its SQL
//!    header, and argenv refuses a flag the contract does not name.
//! 5. A repeated flag: `set`'s `--key` and `--set` may be given several times; argenv keeps the last.
//! 6. A positional that begins with `--`: a SQL statement that begins with a comment (`-- note`) looks
//!    like a flag to argenv, which has no way to say "this position is text".
//! 7. What argenv found wrong, as data: `handle_problems` prints the findings and `process::exit(1)`s
//!    itself; argenv has no pure form that returns the text and the verdict, so `Told` writes both from
//!    `lint`'s findings. `Told` ignores `LintPolicy`: it takes each finding's default (strict) severity,
//!    as `handle_problems` did.
use crate::contract::{usage, Command};
use crate::reply::Reply;
use anyhow::{Context, Result};
use argenv_resolve::{Finding, Severity};
use std::path::Path;
use tad::statements::{self, Kind};

/// What the first word asks for: tad's own answer, or a command and the arguments with its token in front.
pub enum Top {
    Said(Reply),
    Command(Command, Vec<String>),
}

/// A flag's name and the value given it.
pub type Given = Vec<(String, String)>;

/// A named statement and the parameters given it.
pub type Named = (statements::Statement, Given);

/// What argenv is left to read, and what it could not.
pub struct ByHand {
    /// What argenv reads.
    pub args: Vec<String>,
    /// For `query` and `record`: the statement named, with its parameters.
    pub named: Option<Named>,
    /// For `sql`: a statement that begins with a comment, lifted out of the arguments.
    pub sql_text: Option<String>,
    /// For `set`: its repeated `--key` and `--set`, in order.
    pub repeated: Given,
}

/// Gaps 1 and 2: the first word.
pub fn top_level(mut args: Vec<String>) -> Top {
    let Some(first) = args.first().cloned() else {
        return Top::Said(Reply::default().stdout(usage()));
    };
    match first.as_str() {
        "-h" | "--help" | "help" => return Top::Said(Reply::default().stdout(usage())),
        "-V" | "--version" => {
            return Top::Said(
                Reply::default().stdout(format!("tad {}\n", env!("CARGO_PKG_VERSION"))),
            )
        }
        _ => {}
    }
    let Some(command) = command(&first) else {
        return Top::Said(
            Reply::default()
                .stderr(format!("tad: '{first}' is not a command\n\n{}", usage()))
                .exiting(2),
        );
    };
    args[0] = command.token().to_string();
    Top::Command(command, args)
}

/// Gap 2: the command a word names; `q` and `r` are short for query and record.
fn command(token: &str) -> Option<Command> {
    match token {
        "q" => Some(Command::Query),
        "r" => Some(Command::Record),
        _ => Command::ALL.iter().copied().find(|c| c.token() == token),
    }
}

/// Gap 3: the value given after a flag, as `--flag V` or `--flag=V`, wherever it stands.
pub fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let long = format!("--{flag}");
    let eq = format!("--{flag}=");
    args.iter().enumerate().find_map(|(i, a)| {
        if a == &long {
            args.get(i + 1).cloned()
        } else {
            a.strip_prefix(&eq).map(str::to_string)
        }
    })
}

/// Gaps 4 to 6: what argenv does not read for this command, taken out of its arguments; `tables` is where a
/// named statement is looked for.
pub fn read(command: Command, mut args: Vec<String>, tables: &Path) -> Result<ByHand> {
    let mut named = None;
    let mut sql_text = None;
    let mut repeated = Vec::new();
    match command {
        Command::Query | Command::Record => {
            let kind = if command == Command::Query {
                Kind::Query
            } else {
                Kind::Record
            };
            if let Some(name) = args.get(1).filter(|n| !n.starts_with('-')) {
                let s = statements::load(&statements::root_of(tables), kind, name)?;
                let names: Vec<&str> = s.params.iter().map(|p| p.name.as_str()).collect();
                let (rest, params) = split_params(&args, &names)?;
                args = rest;
                named = Some((s, params));
            }
        }
        Command::Set => {
            let (rest, taken) = split_params(&args, &["key", "set"])?;
            args = rest;
            repeated = taken;
        }
        Command::Sql
            if args
                .get(1)
                .is_some_and(|s| s.starts_with("--") && s.contains(char::is_whitespace)) =>
        {
            sql_text = Some(args.remove(1));
        }
        _ => {}
    }
    Ok(ByHand {
        args,
        named,
        sql_text,
        repeated,
    })
}

/// Splits the parameters of a statement (or `set`'s repeated flags) from tad's: each `--P V` (or `--P=V`)
/// whose P is in `names` is taken; everything else is read by tad's contract.
fn split_params(args: &[String], names: &[&str]) -> Result<(Vec<String>, Given)> {
    let mut rest = Vec::new();
    let mut params = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let named = a.strip_prefix("--").and_then(|n| {
            let (n, v) = match n.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (n, None),
            };
            names.contains(&n).then(|| (n.to_string(), v))
        });
        match named {
            Some((n, Some(v))) => params.push((n, v)),
            Some((n, None)) => {
                let v = args
                    .get(i + 1)
                    .with_context(|| format!("--{n} needs a value"))?;
                params.push((n, v.clone()));
                i += 1;
            }
            None => rest.push(a.clone()),
        }
        i += 1;
    }
    Ok((rest, params))
}

/// Gap 7: what argenv found wrong with the invocation, as it says it: each finding on stderr; an error
/// refuses the run.
pub struct Told {
    pub said: Reply,
    pub refused: bool,
}

impl Told {
    pub fn of(findings: &[Finding]) -> Told {
        let mut said = Reply::default();
        for f in findings {
            let label = match f.severity() {
                Severity::Error => "error",
                Severity::Warning => "warning",
            };
            said = said.stderr(format!("{label}: {f}\n"));
        }
        Told {
            said,
            refused: findings.iter().any(|f| f.severity() == Severity::Error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deprecated() -> Finding {
        Finding::Deprecated {
            key: "old".into(),
            guidance: "use new".into(),
        }
    }

    fn unknown() -> Finding {
        Finding::UnknownArg {
            arg: "--nope".into(),
            did_you_mean: None,
        }
    }

    #[test]
    fn a_warning_is_said_and_does_not_refuse_the_run() {
        let told = Told::of(&[deprecated()]);
        assert!(!told.refused);
        // the warning comes before what the command then says (no input is deprecated today: this path
        // is dead until one is)
        let ran = Reply::default().stdout("rows\n");
        assert_eq!(
            ran.after(told.said),
            Reply::default()
                .stderr("warning: old is deprecated: use new\n")
                .stdout("rows\n")
        );
    }

    #[test]
    fn an_error_is_said_and_refuses_the_run() {
        let told = Told::of(&[deprecated(), unknown()]);
        assert!(told.refused);
        assert_eq!(
            told.said,
            Reply::default()
                .stderr("warning: old is deprecated: use new\n")
                .stderr("error: --nope is not a declared flag\n")
        );
    }

    #[test]
    fn no_findings_say_nothing() {
        let told = Told::of(&[]);
        assert!(!told.refused);
        assert_eq!(told.said, Reply::default());
    }
}
