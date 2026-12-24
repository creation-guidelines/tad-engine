//! tad's command line, declared once with argenv: every command and every input it accepts. Parsing,
//! the help, the shell completions and the man page all come from these declarations, so none of them
//! can disagree with what tad accepts. A named statement's own parameters are not declared here: each
//! statement declares them in its header, and tad reads them against it (see statements.rs).
use crate::base::{QUERIES_DIR, RECORDS_DIR};
use argenv_resolve::generate::{self, Program};
use argenv_resolve::*;

/// The word `tad help` answers to. argenv declares no help of its own, so the contract cannot list it (see
/// by_hand.rs, gap 1): it is named here once, for the words a statement's parameter may not take.
pub const HELP: &str = "help";

/// The long flags `command` accepts, read from the declarations below: the input of every one that is scoped
/// to the command, or to none, and has a `--flag` form.
pub fn flags_of(command: Command) -> Vec<String> {
    Contract::records()
        .into_iter()
        .filter(|r| r.subcommands.is_empty() || r.subcommands.iter().any(|s| s == command.token()))
        .filter_map(|r| r.arg?.long)
        .collect()
}

pub const ABOUT: &str =
    "An open, transparent, easily accessible database: text files in git, tables declared as data, every row checked";

/// What `tad`, `tad help` and `tad --help` say: the commands and their one-line summaries.
pub fn usage() -> String {
    let mut s = format!(
        "tad {}: {ABOUT}\n\nusage: tad COMMAND [...]   (tad man for the whole)\n\n",
        env!("CARGO_PKG_VERSION")
    );
    for c in Command::ALL {
        s.push_str(&format!("  {:<12} {}\n", c.token(), c.summary()));
    }
    s
}

/// The commands as the man page and the completions list them.
pub fn commands() -> Vec<generate::Command<'static>> {
    Command::ALL
        .iter()
        .map(|c| generate::Command {
            name: c.token(),
            summary: c.summary(),
        })
        .collect()
}

/// The program as the man page and the completions describe it.
pub fn program<'a>(commands: &'a [generate::Command<'a>], date: &'a str) -> Program<'a> {
    Program {
        name: "tad",
        version: env!("CARGO_PKG_VERSION"),
        about: ABOUT,
        commands,
        exit_status: &[
            ("0", "done"),
            (
                "1",
                "the data does not check out, a named statement does not parse or bind (check), or a statement was refused - nothing was kept",
            ),
            ("2", "the invocation is wrong"),
        ],
        see_also: &["duckdb(1)", "git(1)"],
        date,
        asked: &[
            generate::Asked {
                command: "query",
                position: 0,
                ask: &["statements", QUERIES_DIR],
            },
            generate::Asked {
                command: "record",
                position: 0,
                ask: &["statements", RECORDS_DIR],
            },
        ],
    }
}

/// Every command.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Check,
    Canon,
    Set,
    Sql,
    Query,
    Record,
    Fmt,
    Init,
    Statements,
    View,
    Export,
    Engine,
    Declare,
    Completions,
    Man,
}

impl Command {
    pub const ALL: &'static [Command] = &[
        Command::Init,
        Command::Check,
        Command::Canon,
        Command::Set,
        Command::Sql,
        Command::Query,
        Command::Record,
        Command::Fmt,
        Command::Statements,
        Command::View,
        Command::Export,
        Command::Engine,
        Command::Declare,
        Command::Completions,
        Command::Man,
    ];

    /// How it is typed.
    pub const fn token(self) -> &'static str {
        match self {
            Command::Init => "init",
            Command::Check => "check",
            Command::Canon => "canon",
            Command::Set => "set",
            Command::Sql => "sql",
            Command::Query => "query",
            Command::Record => "record",
            Command::Fmt => "fmt",
            Command::Statements => "statements",
            Command::View => "view",
            Command::Export => "export",
            Command::Engine => "engine",
            Command::Declare => "declare",
            Command::Completions => "completions",
            Command::Man => "man",
        }
    }

    /// One line for the help and the man page.
    pub const fn summary(self) -> &'static str {
        match self {
            Command::Init => "Start a bare database in DIR: the declaration, data/, tad pinned to this release, and the check CI runs (nothing is written where one is there)",
            Command::Check => "Check every row of every declared table, the rules across tables, and every named statement (queries/ and records/): each parsed and bound by DuckDB against the declared tables, none of it run",
            Command::Canon => "Rewrite every table in canonical form, only when the data checks out",
            Command::Set => "Add or update one row, checked: set TABLE --key K --set FIELD=VALUE ... (a change that would break a rule is not kept)",
            Command::Sql => "Ask the data in SQL (DuckDB): a query changes nothing; a change is kept only if every rule still holds",
            Command::Query => "Run a named query, queries/NAME.sql: query NAME --PARAM VALUE ... (short: q); it reads and changes nothing",
            Command::Record => "Run a named record, records/NAME.sql: record NAME --PARAM VALUE ... (short: r); what it writes is kept only if every rule holds",
            Command::Fmt => "Lay out the base's .sql files (queries/ and records/) canonically with a pinned sql-formatter, under the style file .sql-formatter.json in each folder (written where there is none); a file is written only where its new layout still parses in DuckDB (the formatter's own output is checked); it never refuses: what it cannot lay out it says and leaves as it is (tad check is what refuses a statement that does not parse)",
            Command::Statements => "The named statements this place keeps, with their parameters; statements queries|records prints their names alone",
            Command::View => "View the base on the web: view build DIR writes a static folder - its tables as they are, a manifest, a page - that any static host serves and the reader's browser asks with DuckDB-Wasm (tables, rows, links, named queries, free SQL; read-only), the engine from a CDN or, with --engine local, in the folder; view serve [DIR] shows a folder on this machine (default: the base, built)",
            Command::Export => "Write the base as one database file any tool opens, with the keys tables.toml declares: export sqlite FILE carries each table's PRIMARY KEY and a FOREIGN KEY for each declared reference and each table it names - declared, not enforced (the rows go in with foreign keys off; a reference into a table keyed by several fields points at its id, unique only with the rest of the key); export duckdb FILE carries the PRIMARY KEYs alone, since DuckDB enforces foreign keys and refuses such ones. A list, or a text holding several ids, is never a key. FILE is replaced only once the new one is whole",
            Command::Engine => "Install the SQL engine tad uses: DuckDB's pinned binary, checked by fingerprint",
            Command::Declare => "Translate a schema written in SQL into a declaration (TOML), refusing what it does not know",
            Command::Completions => "Print shell completions: bash, zsh, fish or nushell",
            Command::Man => "Print the man page",
        }
    }
}

impl serde::Serialize for Command {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.token())
    }
}

contract! {
    /// The declaration.
    TABLES: String, Command = Input {
        key:         "tables",
        ty:          Type::Path,
        default:     Some(String::new()),
        subcommands: &[Command::Check, Command::Canon, Command::Set, Command::Sql, Command::Query, Command::Record, Command::Fmt, Command::Statements, Command::View, Command::Export],
        arg:         Some(Arg { value_name: "FILE", ..Arg::long("tables") }),
        summary:     "The declaration (default: tables.toml in the base - the nearest folder up holding one, else the folder tad.toml at the repository root names as base); named statements are kept beside it",
        ..Input::EMPTY
    };

    /// The folder of the tables.
    DATA: String, Command = Input {
        key:         "data",
        ty:          Type::Path,
        default:     Some(String::new()),
        subcommands: &[Command::Check, Command::Canon, Command::Set, Command::Sql, Command::Query, Command::Record, Command::View, Command::Export],
        arg:         Some(Arg { value_name: "DIR", ..Arg::long("data") }),
        summary:     "The folder holding one TABLE.json file per table (default: data in the base)",
        ..Input::EMPTY
    };

    /// How the output is written.
    FORMAT: String, Command = Input {
        key:         "format",
        ty:          Type::String,
        subcommands: &[Command::Sql, Command::Query, Command::Record],
        arg:         Some(Arg { value_name: "FORMAT", ..Arg::long("format") }),
        summary:     "How rows are written: box, csv, json, markdown, table or line (default box at a terminal, else csv)",
        ..Input::EMPTY
    };

    /// A schema in SQL.
    FROM_SQL: String, Command = Input {
        key:         "from_sql",
        ty:          Type::Path,
        subcommands: &[Command::Declare, Command::Check],
        arg:         Some(Arg { value_name: "FILE", ..Arg::long("from-sql") }),
        summary:     "A schema written in SQL, as DuckDB writes it, translated into a declaration",
        ..Input::EMPTY
    };

    /// Where tad keeps what it installs for itself.
    TAD_HOME: String, Command = Input {
        key:         "tad_home",
        ty:          Type::Path,
        subcommands: &[Command::Check, Command::Engine, Command::Sql, Command::Query, Command::Record, Command::Fmt, Command::View, Command::Export],
        env:         Some(Env::new("TAD_HOME")),
        summary:     "Where tad keeps what it installs for itself, its DuckDB, its sql-formatter and the viewer's engine (default: $XDG_DATA_HOME/tad, else ~/.local/share/tad)",
        ..Input::EMPTY
    };

    /// The sql-formatter to use.
    TAD_SQL_FORMATTER: String, Command = Input {
        key:         "tad_sql_formatter",
        ty:          Type::Path,
        subcommands: &[Command::Fmt],
        env:         Some(Env::new("TAD_SQL_FORMATTER")),
        summary:     "The sql-formatter binary tad fmt runs (default: tad's own, installed on first use from this repository's release, checked by fingerprint)",
        ..Input::EMPTY
    };

    /// The DuckDB to use.
    TAD_DUCKDB: String, Command = Input {
        key:         "tad_duckdb",
        ty:          Type::Path,
        subcommands: &[Command::Check, Command::Sql, Command::Query, Command::Record, Command::Export, Command::Fmt],
        env:         Some(Env::new("TAD_DUCKDB")),
        summary:     "The DuckDB binary tad runs (default: tad's own, installed by tad engine, else duckdb on the PATH; tad check and tad fmt, which ask it whether statements parse and bind, take no other on the PATH and install tad's own when it is needed)",
        ..Input::EMPTY
    };

    /// The SQL statement.
    STATEMENT: String, Command = Input {
        key:         "statement",
        ty:          Type::String,
        subcommands: &[Command::Sql],
        arg:         Some(Arg { value_name: "SQL", ..Arg::positional(0) }),
        summary:     "The SQL statement (it may begin with a comment), or give --file",
        ..Input::EMPTY
    };

    /// A file holding the SQL statement.
    FILE: String, Command = Input {
        key:         "file",
        ty:          Type::Path,
        subcommands: &[Command::Sql],
        arg:         Some(Arg { value_name: "FILE", ..Arg::long("file") }),
        summary:     "Read the statement from a file instead",
        ..Input::EMPTY
    };

    /// The table a row is set in.
    TABLE: String, Command = Input {
        key:         "table",
        ty:          Type::String,
        required:    true,
        subcommands: &[Command::Set],
        arg:         Some(Arg { value_name: "TABLE", ..Arg::positional(0) }),
        summary:     "The table",
        ..Input::EMPTY
    };

    /// The row's key.
    KEY: String, Command = Input {
        key:         "key",
        ty:          Type::String,
        subcommands: &[Command::Set],
        arg:         Some(Arg { value_name: "VALUE", ..Arg::long("key") }),
        summary:     "The row's key value(s), in the key's order (repeat for a key of several fields)",
        ..Input::EMPTY
    };

    /// A field's new value.
    SET: String, Command = Input {
        key:         "set",
        ty:          Type::String,
        subcommands: &[Command::Set],
        arg:         Some(Arg { value_name: "FIELD=VALUE", ..Arg::long("set") }),
        summary:     "FIELD=VALUE (repeatable; an empty value is null; a list is comma-separated)",
        ..Input::EMPTY
    };

    /// The named statement.
    NAME: String, Command = Input {
        key:         "name",
        ty:          Type::String,
        required:    true,
        subcommands: &[Command::Query, Command::Record],
        arg:         Some(Arg { value_name: "NAME", ..Arg::positional(0) }),
        summary:     "The statement's name: queries/NAME.sql or records/NAME.sql beside the declaration; its parameters follow it as --PARAM VALUE",
        ..Input::EMPTY
    };

    /// Which statements to name.
    KIND: String, Command = Input {
        key:         "kind",
        ty:          Type::Enum,
        allowed:     &[QUERIES_DIR, RECORDS_DIR],
        subcommands: &[Command::Statements],
        arg:         Some(Arg { value_name: "KIND", ..Arg::positional(0) }),
        summary:     "queries or records: their names alone, one a line (what completion asks)",
        ..Input::EMPTY
    };

    /// Which shell.
    SHELL: String, Command = Input {
        key:         "shell",
        ty:          Type::Enum,
        required:    true,
        allowed:     &["bash", "zsh", "fish", "nushell"],
        subcommands: &[Command::Completions],
        arg:         Some(Arg { value_name: "SHELL", ..Arg::positional(0) }),
        summary:     "The shell to print completions for; statement names are asked of tad as they are completed",
        ..Input::EMPTY
    };

    /// Where a database is started.
    DIR: String, Command = Input {
        key:         "dir",
        ty:          Type::Path,
        required:    true,
        subcommands: &[Command::Init],
        arg:         Some(Arg { value_name: "DIR", ..Arg::positional(0) }),
        summary:     "The folder the database is started in (. for here); it is made if it is not there",
        ..Input::EMPTY
    };

    /// What to do with the base on the web.
    VIEW_ACTION: String, Command = Input {
        key:         "action",
        ty:          Type::Enum,
        required:    true,
        allowed:     &["build", "serve"],
        subcommands: &[Command::View],
        arg:         Some(Arg { value_name: "ACTION", ..Arg::positional(0) }),
        summary:     "build: write the static folder the browser asks; serve: show a folder on this machine, for a look before it is published",
        ..Input::EMPTY
    };

    /// The viewer's folder.
    OUT: String, Command = Input {
        key:         "out",
        ty:          Type::Path,
        subcommands: &[Command::View],
        arg:         Some(Arg { value_name: "DIR", ..Arg::positional(1) }),
        summary:     "build: the folder the viewer is built in (needed; made if it is not there; run again it writes only what changed, and leaves other files alone). serve: the folder to show, as it is (default: the base built into a scratch folder of the system's temporary folder)",
        ..Input::EMPTY
    };

    /// Where the viewer's engine comes from.
    VIEW_ENGINE: String, Command = Input {
        key:         "engine",
        ty:          Type::Enum,
        allowed:     &["cdn", "local"],
        subcommands: &[Command::View],
        arg:         Some(Arg { value_name: "SOURCE", ..Arg::long("engine") }),
        summary:     "Where the page gets DuckDB-Wasm and its json extension: cdn (the default; jsDelivr and extensions.duckdb.org, about 7 MB for a reader the first time) or local (the pinned engine, checked by SHA-256, kept in the folder - about 80 MB on disk, nothing leaves the host). For build, and for serve with no DIR",
        ..Input::EMPTY
    };

    /// The address serve listens on.
    LISTEN: String, Command = Input {
        key:         "listen",
        ty:          Type::String,
        subcommands: &[Command::View],
        arg:         Some(Arg { value_name: "ADDR", ..Arg::long("listen") }),
        summary:     "serve: the address to listen on, HOST:PORT or a port on this machine alone (default 127.0.0.1:0: this machine only, a free port, printed)",
        ..Input::EMPTY
    };

    /// The kind of database file written.
    EXPORT_KIND: String, Command = Input {
        key:         "export_kind",
        ty:          Type::Enum,
        required:    true,
        allowed:     &["sqlite", "duckdb"],
        subcommands: &[Command::Export],
        arg:         Some(Arg { value_name: "KIND", ..Arg::positional(0) }),
        summary:     "sqlite: every key, the foreign keys declared and not enforced (what a viewer draws relations from); duckdb: the primary keys alone",
        ..Input::EMPTY
    };

    /// The database file written.
    EXPORT_FILE: String, Command = Input {
        key:         "export_file",
        ty:          Type::Path,
        required:    true,
        subcommands: &[Command::Export],
        arg:         Some(Arg { value_name: "FILE", ..Arg::positional(1) }),
        summary:     "The database file to write; one there is replaced once the new one is whole (a failed export leaves it as it was)",
        ..Input::EMPTY
    };

    /// The man page's date.
    DATE: String, Command = Input {
        key:         "date",
        ty:          Type::String,
        subcommands: &[Command::Man],
        arg:         Some(Arg { value_name: "YYYY-MM-DD", ..Arg::long("date") }),
        summary:     "The man page's date, so that it is reproducible (default: today)",
        ..Input::EMPTY
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contract is declared once and must hold together: a check for this test, not for each run.
    #[test]
    fn the_contract_declares_no_problems() {
        let problems = Contract::problems();
        assert!(problems.is_empty(), "declaration errors: {problems:#?}");
    }
}
