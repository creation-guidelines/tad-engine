//! What was typed, as one typed value: the base found, the arguments read against the contract, and for
//! each command exactly the inputs it takes (parse, don't validate). `parse` is the only reader of
//! arguments and environment; what argenv cannot read is read in `by_hand`.
use crate::by_hand::{self, ByHand, Given, Told, Top};
use crate::reply::Reply;
use anyhow::{bail, Context, Result};
use argenv_resolve::generate::Shell;
use argenv_resolve::*;
use std::path::PathBuf;
use tad::base::Base;
use tad::contract::{Command, Contract};
use tad::statements::{self, Kind};
use tad::view::EngineChoice;

/// What reading the arguments came to: tad's own answer to give, or the command to run.
pub enum Parsed {
    Said(Reply),
    /// The command, and what reading it warned about (said before the command's own words).
    Call(Box<Call>, Reply),
}

/// One command and what it takes.
pub enum Call {
    Init {
        dir: PathBuf,
    },
    Declare {
        from_sql: String,
    },
    Check {
        base: Base,
        declared: Declared,
        tools: Tools,
    },
    Canon {
        base: Base,
    },
    Set {
        base: Base,
        table: String,
        key: Vec<String>,
        changes: Vec<(String, String)>,
    },
    Sql {
        base: Base,
        tools: Tools,
        statement: SqlText,
        format: String,
    },
    Query(NamedCall),
    Record(NamedCall),
    Fmt {
        base: Base,
        sql_formatter: Option<PathBuf>,
        tools: Tools,
    },
    Statements {
        base: Base,
        kind: Option<Kind>,
    },
    View(View),
    Export {
        base: Base,
        tools: Tools,
        kind: tad::export::Kind,
        file: PathBuf,
    },
    Engine {
        tad_home: Option<PathBuf>,
    },
    Completions {
        shell: Shell,
    },
    Man {
        date: String,
    },
}

/// Where tad finds the tools it runs.
pub struct Tools {
    pub tad_home: Option<PathBuf>,
    pub duckdb: Option<PathBuf>,
}

impl Tools {
    pub fn engine(&self) -> Result<tad::sql::DuckDb> {
        tad::sql::DuckDb::find_with(self.duckdb.as_deref(), self.tad_home.as_deref())
    }
}

/// Which declaration `check` holds the rows to.
pub enum Declared {
    /// The one in `tables.toml`, or the file `--tables` names.
    InTables,
    /// A schema in SQL, translated.
    FromSql(String),
}

/// The statement `sql` runs.
pub enum SqlText {
    Given(String),
    InFile(String),
}

/// A named query or record, with the parameters given it.
pub struct NamedCall {
    pub statement: statements::Statement,
    pub params: Given,
    pub base: Base,
    pub tools: Tools,
    pub format: String,
}

/// `tad view`: build a static folder, or show one.
pub enum View {
    Build {
        base: Base,
        tad_home: Option<PathBuf>,
        engine: EngineChoice,
        out: PathBuf,
    },
    Serve {
        base: Base,
        tad_home: Option<PathBuf>,
        engine: EngineChoice,
        /// The folder to show as it is; none: the base, built into a scratch folder.
        folder: Option<PathBuf>,
        listen: Option<String>,
    },
}

/// Reads the arguments (without the program's name) and the environment.
pub fn parse(args: Vec<String>) -> Parsed {
    let (command, args) = match by_hand::top_level(args) {
        Top::Said(reply) => return Parsed::Said(reply),
        Top::Command(command, args) => (command, args),
    };
    read(command, args).unwrap_or_else(|e| Parsed::Said(Reply::default().failed(&e)))
}

fn read(command: Command, args: Vec<String>) -> Result<Parsed> {
    let tables_given = by_hand::flag_value(&args, "tables");
    // with no --tables, the base is found from here: walking up, else tad.toml's base (empty: here)
    let folder = if tables_given.is_none() && Contract::TABLES.subcommands.contains(&command) {
        let cwd = std::env::current_dir().context("reading the current folder")?;
        tad::base::find(&cwd)?.unwrap_or_default()
    } else {
        PathBuf::new()
    };
    // the one place the layout is built from what was typed; every command is handed this
    let base = match &tables_given {
        Some(file) => Base::in_folder(&folder).with_tables_file(PathBuf::from(file)),
        None => Base::in_folder(&folder),
    };
    let by_hand = by_hand::read(command, args, &base)?;

    let resolved = Invocation {
        args: &by_hand.args,
        env: &ProcessEnv,
    }
    .resolve(&Contract::records());
    let told = Told::of(&lint(&Contract::records(), &resolved));
    if told.refused {
        return Ok(Parsed::Said(told.said.exiting(1)));
    }
    let given = Reading {
        resolved: &resolved,
        base,
        tables_given: tables_given.is_some(),
    };
    Ok(match given.call(command, by_hand) {
        Ok(call) => Parsed::Call(Box::new(call), told.said),
        Err(e) => Parsed::Said(Reply::default().failed(&e).after(told.said)),
    })
}

/// The resolved inputs, and the base derived from them (its tables folder, until `--data` names another).
struct Reading<'a> {
    resolved: &'a Resolution,
    base: Base,
    tables_given: bool,
}

impl Reading<'_> {
    fn call(&self, command: Command, by_hand: ByHand) -> Result<Call> {
        Ok(match command {
            Command::Init => Call::Init {
                dir: PathBuf::from(
                    self.get(&Contract::DIR)
                        .context("init needs a DIR (. for here)")?,
                ),
            },
            Command::Declare => Call::Declare {
                from_sql: self
                    .get(&Contract::FROM_SQL)
                    .context("declare needs --from-sql FILE")?,
            },
            Command::Check => Call::Check {
                declared: match (self.tables_given, self.get(&Contract::FROM_SQL)) {
                    (true, Some(_)) => bail!("give --tables or --from-sql, not both"),
                    (false, Some(s)) => Declared::FromSql(s),
                    _ => Declared::InTables,
                },
                base: self.base(),
                tools: self.tools(),
            },
            Command::Canon => Call::Canon { base: self.base() },
            Command::View => Call::View(self.view()?),
            Command::Export => self.export()?,
            Command::Engine => Call::Engine {
                tad_home: self.path(&Contract::TAD_HOME),
            },
            Command::Sql => Call::Sql {
                statement: match (
                    by_hand.sql_text.or_else(|| self.get(&Contract::STATEMENT)),
                    self.get(&Contract::FILE),
                ) {
                    (Some(s), None) => SqlText::Given(s),
                    (None, Some(f)) => SqlText::InFile(f),
                    _ => bail!("give a SQL statement, or --file FILE"),
                },
                base: self.base(),
                tools: self.tools(),
                format: self.rows_format(),
            },
            Command::Query => Call::Query(self.named(command, by_hand)?),
            Command::Record => Call::Record(self.named(command, by_hand)?),
            Command::Fmt => Call::Fmt {
                base: self.base.clone(),
                sql_formatter: self.path(&Contract::TAD_SQL_FORMATTER),
                tools: self.tools(),
            },
            Command::Statements => Call::Statements {
                base: self.base.clone(),
                kind: self
                    .get(&Contract::KIND)
                    .map(|kind| Kind::from_folder(&kind).context("queries or records"))
                    .transpose()?,
            },
            Command::Set => self.set(by_hand.repeated)?,
            Command::Completions => Call::Completions {
                shell: self
                    .get(&Contract::SHELL)
                    .and_then(|s| Shell::parse(&s))
                    .context("bash, zsh, fish or nushell")?,
            },
            Command::Man => Call::Man {
                date: self.get(&Contract::DATE).unwrap_or_else(tad::today),
            },
        })
    }

    fn view(&self) -> Result<View> {
        let out = self.path(&Contract::OUT);
        let engine = self.get(&Contract::VIEW_ENGINE);
        let listen = self.get(&Contract::LISTEN);
        let choice = EngineChoice::parse(engine.as_deref())?;
        let (base, tad_home) = (self.base(), self.path(&Contract::TAD_HOME));
        match self.get(&Contract::VIEW_ACTION).as_deref() {
            Some("build") => {
                if listen.is_some() {
                    bail!("--listen is for view serve");
                }
                Ok(View::Build {
                    out: out.context("view build needs a DIR")?,
                    base,
                    tad_home,
                    engine: choice,
                })
            }
            Some("serve") => {
                if let (Some(dir), Some(_)) = (&out, &engine) {
                    bail!(
                        "--engine is for the folder serve builds: give no DIR for it, or build {} with view build --engine",
                        dir.display()
                    );
                }
                Ok(View::Serve {
                    base,
                    tad_home,
                    engine: choice,
                    folder: out,
                    listen,
                })
            }
            _ => bail!("view build DIR, or view serve [DIR]"),
        }
    }

    fn export(&self) -> Result<Call> {
        let kind = tad::export::Kind::parse(
            &self
                .get(&Contract::EXPORT_KIND)
                .context("export sqlite|duckdb FILE")?,
        )?;
        let file = self
            .path(&Contract::EXPORT_FILE)
            .context("export needs a FILE to write")?;
        Ok(Call::Export {
            base: self.base(),
            tools: self.tools(),
            kind,
            file,
        })
    }

    fn named(&self, command: Command, by_hand: ByHand) -> Result<NamedCall> {
        let (statement, params) = by_hand.named.context(if command == Command::Query {
            "name the query: tad query NAME (tad statements lists them)"
        } else {
            "name the record: tad record NAME (tad statements lists them)"
        })?;
        Ok(NamedCall {
            statement,
            params,
            base: self.base(),
            tools: self.tools(),
            format: self.rows_format(),
        })
    }

    fn set(&self, repeated: Given) -> Result<Call> {
        let table = self.get(&Contract::TABLE).context("set needs a TABLE")?;
        let many = |key: &str| -> Vec<String> {
            repeated
                .iter()
                .filter(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .collect()
        };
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
        Ok(Call::Set {
            base: self.base(),
            table,
            key,
            changes,
        })
    }

    /// The base, with its tables where `--data` says, else where the base keeps them.
    fn base(&self) -> Base {
        match self.path(&Contract::DATA) {
            Some(dir) => self.base.clone().with_data_dir(dir),
            None => self.base.clone(),
        }
    }

    fn tools(&self) -> Tools {
        Tools {
            tad_home: self.path(&Contract::TAD_HOME),
            duckdb: self.path(&Contract::TAD_DUCKDB),
        }
    }

    /// How rows are written: as `--format` says, else by who reads them.
    fn rows_format(&self) -> String {
        rows_format(self.get(&Contract::FORMAT).as_deref(), at_a_terminal()).to_string()
    }

    fn path(&self, input: &Input<String, Command>) -> Option<PathBuf> {
        self.get(input).map(PathBuf::from)
    }

    fn get(&self, input: &Input<String, Command>) -> Option<String> {
        input
            .get_from_or_default(self.resolved)
            .filter(|v| !v.is_empty())
    }
}

/// How rows are written when no --format is given: drawn as a box for a person at a terminal, as csv
/// for a program or an agent reading the output - a fifth of the bytes (backlog compact-query-output:
/// tad q about --subject audio-mic, 91 KB as box, 15.9 KB as csv).
fn rows_format(given: Option<&str>, at_a_terminal: bool) -> &str {
    given.unwrap_or(if at_a_terminal { "box" } else { "csv" })
}

/// Whether a person reads tad's output: stdout is a terminal.
fn at_a_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal()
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
