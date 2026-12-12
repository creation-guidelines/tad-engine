//! tad - a transparent database of text files in git.
use anyhow::{bail, Context, Result};
use argenv_resolve::generate::{self, Program, Shell};
use argenv_resolve::*;
use std::path::{Path, PathBuf};
use tad::statements::{self, Kind};

mod contract;
use contract::{Command, Contract};

const ABOUT: &str =
    "An open, transparent, easily accessible database: text files in git, tables declared as data, every row checked";

fn declaration(path: &Path) -> Result<tad::Declaration> {
    Ok(toml::from_str(
        &std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?,
    )?)
}

fn usage() -> String {
    let mut s = format!(
        "tad {}: {ABOUT}\n\nusage: tad COMMAND [...]   (tad man for the whole)\n\n",
        env!("CARGO_PKG_VERSION")
    );
    for c in Command::ALL {
        s.push_str(&format!("  {:<12} {}\n", c.token(), c.summary()));
    }
    s
}

/// The value given after a flag, as `--flag V` or `--flag=V`, wherever it stands.
fn flag_value(args: &[String], flag: &str) -> Option<String> {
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

/// How rows are written when no --format is given: drawn as a box for a person at a terminal, as csv
/// for a program or an agent reading the output - a fifth of the bytes (backlog compact-query-output:
/// tad q about --subject audio-mic, 91 KB as box, 15.9 KB as csv).
fn rows_format(given: Option<&str>, at_a_terminal: bool) -> &str {
    given.unwrap_or(if at_a_terminal { "box" } else { "csv" })
}

/// What a statement gave: its rows on stdout, alone, for a parser to read; the tables it changed as one
/// `changed: TABLE, ...` line on stderr (decision 2026-12-09-changed-line-on-stderr - ikb reads it there).
fn print_outcome(outcome: &tad::sql::Outcome) {
    print!("{}", outcome.printed);
    if !outcome.changed.is_empty() {
        eprintln!("changed: {}", outcome.changed.join(", "));
    }
}

/// Whether a person reads tad's output: stdout is a terminal.
fn at_a_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal()
}

/// Splits a named statement's own parameters from tad's: each `--P V` (or `--P=V`) whose P the
/// statement declares is the statement's; everything else is read by tad's contract.
/// A flag's name and the value given it.
type Given = Vec<(String, String)>;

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

fn program<'a>(commands: &'a [generate::Command<'a>], date: &'a str) -> Program<'a> {
    Program {
        name: "tad",
        version: env!("CARGO_PKG_VERSION"),
        about: ABOUT,
        commands,
        exit_status: &[
            ("0", "done"),
            (
                "1",
                "the data does not check out, or a statement was refused - nothing was kept",
            ),
            ("2", "the invocation is wrong"),
        ],
        see_also: &["duckdb(1)", "git(1)"],
        date,
        asked: &[
            generate::Asked {
                command: "query",
                position: 0,
                ask: &["statements", "queries"],
            },
            generate::Asked {
                command: "record",
                position: 0,
                ask: &["statements", "records"],
            },
        ],
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("tad: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let Some(first) = args.first().cloned() else {
        print!("{}", usage());
        return Ok(());
    };
    match first.as_str() {
        "-h" | "--help" | "help" => {
            print!("{}", usage());
            return Ok(());
        }
        "-V" | "--version" => {
            println!("tad {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let Some(command) = Command::parse(&first) else {
        eprint!("tad: '{first}' is not a command\n\n{}", usage());
        std::process::exit(2);
    };
    args[0] = command.token().to_string();

    // what tad's contract does not read: a named statement's parameters, and a SQL statement that
    // begins with a comment (it looks like a flag)
    let tables_given = flag_value(&args, "tables");
    // with no --tables, the base is found from here: walking up, else tad.toml's base (empty: here)
    let base = if tables_given.is_none() && Contract::TABLES.subcommands.contains(&command) {
        let cwd = std::env::current_dir().context("reading the current folder")?;
        tad::base::find(&cwd)?.unwrap_or_default()
    } else {
        PathBuf::new()
    };
    let tables = tables_given
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| base.join("tables.toml"));
    let mut named: Option<(statements::Statement, Vec<(String, String)>)> = None;
    let mut sql_text: Option<String> = None;
    // and set's repeated --key and --set: argenv keeps the last of a repeated flag
    let mut repeated: Vec<(String, String)> = Vec::new();
    match command {
        Command::Query | Command::Record => {
            let kind = if command == Command::Query {
                Kind::Query
            } else {
                Kind::Record
            };
            if let Some(name) = args.get(1).filter(|n| !n.starts_with('-')) {
                let s = statements::load(&statements::root_of(&tables), kind, name)?;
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

    let resolved = Invocation {
        args: &args,
        env: &ProcessEnv,
    }
    .resolve(&Contract::records());
    let p = Contract::problems();
    assert!(p.is_empty(), "declaration errors: {p:#?}");
    handle_problems(
        &lint(&Contract::records(), &resolved),
        OnProblems::FailOnError,
    );
    let get = |input: &Input<String, Command>| {
        input
            .get_from_or_default(&resolved)
            .filter(|v| !v.is_empty())
    };
    let data = get(&Contract::DATA).map_or_else(|| base.join("data"), PathBuf::from);
    let format = get(&Contract::FORMAT);
    let tad_home = get(&Contract::TAD_HOME).map(PathBuf::from);
    let duckdb = get(&Contract::TAD_DUCKDB).map(PathBuf::from);
    let sql_formatter = get(&Contract::TAD_SQL_FORMATTER).map(PathBuf::from);
    let find_engine = || tad::sql::DuckDb::find_with(duckdb.as_deref(), tad_home.as_deref());
    let many = |key: &str| -> Vec<String> {
        repeated
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .collect()
    };

    match command {
        Command::Init => {
            let dir = PathBuf::from(get(&Contract::DIR).context("init needs a DIR (. for here)")?);
            let written = tad::init::init(&dir, env!("CARGO_PKG_VERSION"))?;
            println!(
                "a bare database in {}: {}",
                dir.display(),
                written.join(", ")
            );
            if let Some(line) = tad::base::declare_for_init(&dir)? {
                println!("{line}");
            }
            println!("next: declare its tables in tables.toml; after each change tad canon; commit it all");
        }
        Command::Declare => {
            let from = get(&Contract::FROM_SQL).context("declare needs --from-sql FILE")?;
            let sql = std::fs::read_to_string(&from).with_context(|| format!("reading {from}"))?;
            print!("{}", toml::to_string(&tad::from_sql(&sql)?)?);
        }
        Command::Check => {
            let d = match (tables_given, get(&Contract::FROM_SQL)) {
                (Some(_), Some(_)) => bail!("give --tables or --from-sql, not both"),
                (None, Some(s)) => tad::from_sql(
                    &std::fs::read_to_string(&s).with_context(|| format!("reading {s}"))?,
                )?,
                _ => declaration(&tables)?,
            };
            let (rows, problems) = tad::check(&data, &d)?;
            for p in &problems {
                println!("{p}");
            }
            if problems.is_empty() {
                println!("all is well: {} tables, {rows} rows", d.tables.len());
            } else {
                println!("{} problems in {rows} rows", problems.len());
                std::process::exit(1);
            }
        }
        Command::Canon => {
            let changed = tad::canon(&data, &declaration(&tables)?)?;
            println!(
                "{}",
                if changed.is_empty() {
                    "canonical already".to_string()
                } else {
                    format!("canonical now: {}", changed.join(", "))
                }
            );
        }
        Command::View => {
            let folder = get(&Contract::OUT).map(PathBuf::from);
            let engine = get(&Contract::VIEW_ENGINE);
            let listen = get(&Contract::LISTEN);
            let choice = tad::view::EngineChoice::parse(engine.as_deref())?;
            let source = || choice.source(tad_home.as_deref());
            let build_in = |out: &Path| -> Result<String> {
                let built = tad::view::build(
                    &tables,
                    &data,
                    &declaration(&tables)?,
                    out,
                    env!("CARGO_PKG_VERSION"),
                    &source()?,
                )?;
                Ok(built.said(out))
            };
            match get(&Contract::VIEW_ACTION).as_deref() {
                Some("build") => {
                    if listen.is_some() {
                        bail!("--listen is for view serve");
                    }
                    println!("{}", build_in(&folder.context("view build needs a DIR")?)?);
                }
                Some("serve") => {
                    let shown = match folder {
                        Some(dir) if engine.is_some() => bail!(
                            "--engine is for the folder serve builds: give no DIR for it, or build {} with view build --engine",
                            dir.display()
                        ),
                        Some(dir) => dir,
                        None => {
                            let scratch = tad::view::scratch_folder(&tables, tad_home.as_deref())?;
                            // what the build says is for the person, on stderr: stdout is the address alone
                            eprintln!("{}", build_in(&scratch)?);
                            scratch
                        }
                    };
                    let server = tad::view::serve::Server::bind(
                        &shown,
                        listen
                            .as_deref()
                            .unwrap_or(tad::view::serve::DEFAULT_LISTEN),
                    )?;
                    println!("{}", server.url()?);
                    if !server.is_loopback() {
                        eprintln!(
                            "warning: {} is not this machine's own address: whoever can reach it can read {}",
                            server.url()?,
                            shown.display()
                        );
                    }
                    eprintln!("serving {} (Ctrl+C stops)", shown.display());
                    server.run()?;
                }
                _ => bail!("view build DIR, or view serve [DIR]"),
            }
        }
        Command::Export => {
            let kind = tad::export::Kind::parse(
                &get(&Contract::EXPORT_KIND).context("export sqlite|duckdb FILE")?,
            )?;
            let file =
                PathBuf::from(get(&Contract::EXPORT_FILE).context("export needs a FILE to write")?);
            let engine;
            let target = match kind {
                tad::export::Kind::Duckdb => {
                    engine = find_engine()?;
                    tad::export::Target::Duckdb(&engine)
                }
                tad::export::Kind::Sqlite => tad::export::Target::Sqlite,
            };
            let done = tad::export::export(&data, &declaration(&tables)?, target, &file)?;
            println!("{}", done.said(&file));
        }
        Command::Engine => {
            let path = tad::sql::install_engine(tad_home.as_deref())?;
            println!(
                "DuckDB {} installed for tad at {}",
                tad::sql::DUCKDB_VERSION,
                path.display()
            );
        }
        Command::Sql => {
            let statement = match (
                sql_text.or_else(|| get(&Contract::STATEMENT)),
                get(&Contract::FILE),
            ) {
                (Some(s), None) => s,
                (None, Some(f)) => {
                    std::fs::read_to_string(&f).with_context(|| format!("reading {f}"))?
                }
                _ => bail!("give a SQL statement, or --file FILE"),
            };
            let engine = find_engine()?;
            let outcome = tad::sql::sql(
                &data,
                &declaration(&tables)?,
                &statement,
                &engine,
                rows_format(format.as_deref(), at_a_terminal()),
            )?;
            print_outcome(&outcome);
        }
        Command::Query | Command::Record => {
            let (s, params) = named.context(if command == Command::Query {
                "name the query: tad query NAME (tad statements lists them)"
            } else {
                "name the record: tad record NAME (tad statements lists them)"
            })?;
            let body = s.bind(&params)?;
            let engine = find_engine()?;
            let d = declaration(&tables)?;
            let format = rows_format(format.as_deref(), at_a_terminal());
            let outcome = if command == Command::Query {
                tad::sql::query(&data, &d, &body, &engine, format)
            } else {
                tad::sql::sql(&data, &d, &body, &engine, format)
            }
            .with_context(|| format!("{} {}", command.token(), s.name))?;
            print_outcome(&outcome);
        }
        Command::Fmt => {
            // never refuses: what it says goes to stderr, and the run ends well
            for said in tad::fmt::fmt(
                &statements::root_of(&tables),
                sql_formatter.as_deref(),
                duckdb.as_deref(),
                tad_home.as_deref(),
                env!("CARGO_PKG_VERSION"),
            ) {
                eprintln!("{said}");
            }
        }
        Command::Statements => {
            let root = statements::root_of(&tables);
            match get(&Contract::KIND) {
                Some(kind) => {
                    let kind = Kind::from_folder(&kind).context("queries or records")?;
                    for n in statements::names(&root, kind) {
                        println!("{n}");
                    }
                }
                None => {
                    for kind in Kind::ALL {
                        let names = statements::names(&root, kind);
                        if names.is_empty() {
                            continue;
                        }
                        println!("{}/", kind.folder());
                        for n in names {
                            match statements::load(&root, kind, &n) {
                                Ok(s) => println!("  {}", s.usage()),
                                Err(e) => println!("  {n}  - does not read: {e:#}"),
                            }
                        }
                    }
                }
            }
        }
        Command::Set => {
            let table = get(&Contract::TABLE).context("set needs a TABLE")?;
            let key = many("key");
            if key.is_empty() {
                bail!("set needs --key VALUE (repeat for a key of several fields)");
            }
            let mut changes = Vec::new();
            for s in many("set") {
                let Some((f, v)) = s.split_once('=') else {
                    bail!("'{s}' is not FIELD=VALUE")
                };
                changes.push((f.trim().to_string(), v.to_string()));
            }
            println!(
                "{}",
                tad::set(&data, &declaration(&tables)?, &table, &key, &changes)?
            );
        }
        Command::Completions => {
            let shell = get(&Contract::SHELL)
                .and_then(|s| Shell::parse(&s))
                .context("bash, zsh, fish or nushell")?;
            let commands = commands();
            print!(
                "{}",
                generate::completions(shell, &program(&commands, ""), &Contract::records())?
            );
        }
        Command::Man => {
            let date = get(&Contract::DATE).unwrap_or_else(tad::today);
            let commands = commands();
            print!(
                "{}",
                generate::man_page(&program(&commands, &date), &Contract::records())?
            );
        }
    }
    Ok(())
}

fn commands() -> Vec<generate::Command<'static>> {
    Command::ALL
        .iter()
        .map(|c| generate::Command {
            name: c.token(),
            summary: c.summary(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::rows_format;

    #[test]
    fn rows_are_a_box_at_a_terminal_csv_elsewhere_and_a_given_format_wins() {
        assert_eq!(rows_format(None, true), "box");
        assert_eq!(rows_format(None, false), "csv");
        assert_eq!(rows_format(Some("json"), true), "json");
        assert_eq!(rows_format(Some("json"), false), "json");
    }
}
