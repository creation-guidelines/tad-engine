//! What each command of tad says and the exit code it ends with, pinned on a scratch base (remark
//! tad-main-run-is-every-command-inline): stdout, stderr and the code, byte for byte. ikb reads the
//! `changed:` line on stderr, and scripts read the codes, so a change of the procedure behind the commands
//! does not move any of them. `q`, `r`, `sql` and `fmt`-free commands ask the real engine, as tad finds it
//! (CI installs it with `tad engine`).
use std::path::{Path, PathBuf};
use std::process::Command;

const TABLES: &str = r#"[tables.items]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "status", type = "string", enum = ["open", "closed", "new"] }, { name = "note", type = "string" }]
"#;

const ROWS: &str =
    "{\"id\":\"a\",\"status\":\"open\"}\n{\"id\":\"b\",\"status\":\"closed\",\"note\":\"x\"}\n";

/// A scratch base with `tad.toml`, one table, two rows, two named queries and two named records.
struct Base(PathBuf);

impl Base {
    fn new(name: &str) -> Base {
        let root = std::env::temp_dir().join(format!("tad-commands-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["data", "queries", "records", "sub/deep", ".git"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
        write("tables.toml", TABLES);
        write("data/items.json", ROWS);
        write(
            "queries/by-status.sql",
            "-- Items by status.\n-- --status string = open  which status\nSELECT id, status FROM items WHERE status = $status ORDER BY id;\n",
        );
        write(
            "queries/all.sql",
            "-- Every item.\nSELECT id, status FROM items ORDER BY id;\n",
        );
        write(
            "records/close.sql",
            "-- Close an item.\n-- --id string  the item\nUPDATE items SET status = 'closed' WHERE id = $id;\n",
        );
        write(
            "records/break.sql",
            "-- Break a rule.\nUPDATE items SET status = 'bogus' WHERE id = 'a';\n",
        );
        write(
            "schema.sql",
            "CREATE TABLE items (id VARCHAR PRIMARY KEY, status VARCHAR);\n",
        );
        write("tad.toml", "base = \".\"\n");
        Base(root)
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }

    fn run(&self, args: &[&str]) -> Said {
        self.run_in(Path::new("."), args)
    }

    fn run_in(&self, folder: &Path, args: &[&str]) -> Said {
        let o = Command::new(env!("CARGO_BIN_EXE_tad"))
            .args(args)
            .env_remove("TAD_HOME")
            .env_remove("TAD_DUCKDB")
            .current_dir(self.0.join(folder))
            .output()
            .unwrap();
        Said {
            out: String::from_utf8(o.stdout).unwrap(),
            err: String::from_utf8(o.stderr).unwrap(),
            code: o.status.code().unwrap(),
        }
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a run said: stdout, stderr, the exit code.
#[derive(Debug)]
struct Said {
    out: String,
    err: String,
    code: i32,
}

impl Said {
    fn is(&self, out: &str, err: &str, code: i32) {
        assert_eq!(
            (self.out.as_str(), self.err.as_str(), self.code),
            (out, err, code),
            "stdout, stderr, exit code"
        );
    }
}

#[test]
fn check_says_all_is_well_or_each_problem_and_ends_with_one() {
    let b = Base::new("check");
    b.run(&["check"])
        .is("all is well: 1 tables, 2 rows, 4 statements\n", "", 0);
    b.run(&["check", "--tables=tables.toml"]).is(
        "all is well: 1 tables, 2 rows, 4 statements\n",
        "",
        0,
    );
    b.run_in(Path::new("sub/deep"), &["check"]).is(
        "all is well: 1 tables, 2 rows, 4 statements\n",
        "",
        0,
    );
    b.run(&["check", "--from-sql", "schema.sql"]).is(
        "items, line 2: the field note is not declared\n1 problems in 2 rows and 4 statements\n",
        "",
        1,
    );
    b.run(&[
        "check",
        "--tables",
        "tables.toml",
        "--from-sql",
        "schema.sql",
    ])
    .is("", "tad: give --tables or --from-sql, not both\n", 1);
    std::fs::write(
        b.path("data/items.json"),
        "{\"id\":\"a\",\"status\":\"open\"}\n{\"status\":\"closed\"}\n{\"id\":\"c\",\"status\":\"nope\"}\n",
    )
    .unwrap();
    b.run(&["check"]).is(
        "items, line 2: id is required\nitems, line 3: status 'nope' is not one of: open, closed, new\n2 problems in 3 rows and 4 statements\n",
        "",
        1,
    );
    b.run(&["canon"]).is(
        "",
        "tad: 2 problems - canon writes nothing until they are fixed:\nitems, line 2: id is required\nitems, line 3: status 'nope' is not one of: open, closed, new\n",
        1,
    );
}

#[test]
fn canon_says_which_tables_it_rewrote_and_then_that_it_is_canonical() {
    let b = Base::new("canon");
    b.run(&["canon"]).is("canonical now: items\n", "", 0);
    b.run(&["canon"]).is("canonical already\n", "", 0);
}

#[test]
fn set_updates_adds_or_refuses_a_change_that_would_break_a_rule() {
    let b = Base::new("set");
    b.run(&["set", "items", "--key", "a", "--set", "status=closed"])
        .is("updated items/a\n", "", 0);
    b.run(&[
        "set",
        "items",
        "--key=z",
        "--set=status=new",
        "--set",
        "note=n",
    ])
    .is("added items/z\n", "", 0);
    b.run(&["set", "items", "--key", "a", "--set", "status=bogus"])
        .is(
            "",
            "tad: nothing changed - this would break 1 rule(s):\nitems, line 1: status 'bogus' is not one of: open, closed, new\n",
            1,
        );
    b.run(&["set", "items", "--set", "status=x"]).is(
        "",
        "tad: set needs --key VALUE (repeat for a key of several fields)\n",
        1,
    );
    b.run(&["set", "items", "--key", "a", "--set", "status"])
        .is("", "tad: 'status' is not FIELD=VALUE\n", 1);
    b.run(&["set", "items", "--key"])
        .is("", "tad: --key needs a value\n", 1);
    b.run(&["set"])
        .is("", "error: table is required but was not supplied\n", 1);
}

#[test]
fn a_query_takes_its_own_parameters_and_tads_own_flags_and_changes_nothing() {
    let b = Base::new("query");
    b.run(&["q", "by-status"]).is("id,status\na,open\n", "", 0);
    b.run(&["q", "by-status", "--status", "closed"])
        .is("id,status\nb,closed\n", "", 0);
    b.run(&["query", "by-status", "--status=closed"])
        .is("id,status\nb,closed\n", "", 0);
    b.run(&["q", "all", "--format", "json"]).is(
        "[{\"id\":\"a\",\"status\":\"open\"},\n{\"id\":\"b\",\"status\":\"closed\"}]\n",
        "",
        0,
    );
    b.run(&[
        "q",
        "by-status",
        "--tables",
        "tables.toml",
        "--status",
        "closed",
    ])
    .is("id,status\nb,closed\n", "", 0);
    b.run(&["q", "by-status", "--status", "open", "--status", "closed"])
        .is("", "tad: --status is given twice\n", 1);
    b.run(&["q", "nothing"]).is(
        "",
        "tad: no query named nothing in ./queries/ - there are: all, by-status\n",
        1,
    );
    b.run(&["q"])
        .is("", "error: name is required but was not supplied\n", 1);
    // a flag where the name should stand: argenv finds a name further on, tad's own reading finds none
    b.run(&["q", "--format", "json", "all"]).is(
        "",
        "tad: name the query: tad query NAME (tad statements lists them)\n",
        1,
    );
}

#[test]
fn a_record_says_the_tables_it_changed_on_stderr_where_ikb_reads_them() {
    let b = Base::new("record");
    b.run(&["r", "close", "--id", "a"])
        .is("", "changed: items\n", 0);
    b.run(&["record", "close", "--id=a"]).is("", "", 0); // already closed: nothing changed, nothing said
    b.run(&["r", "close"])
        .is("", "tad: close needs --id (string: the item)\n", 1);
    b.run(&["r", "break"]).is(
        "",
        "tad: record break: nothing changed - this would break 1 rule(s):\nitems, line 1: status 'bogus' is not one of: open, closed, new\n",
        1,
    );
    b.run(&["r"])
        .is("", "error: name is required but was not supplied\n", 1);
}

#[test]
fn sql_takes_a_statement_that_begins_with_a_comment_and_says_the_tables_it_changed() {
    let b = Base::new("sql");
    b.run(&["sql", "SELECT 1 AS one"]).is("one\n1\n", "", 0);
    b.run(&["sql", "-- hello world\nSELECT 1 AS one"])
        .is("one\n1\n", "", 0);
    b.run(&[
        "sql",
        "-- a comment here\nSELECT id FROM items ORDER BY id",
        "--format",
        "json",
    ])
    .is("[{\"id\":\"a\"},\n{\"id\":\"b\"}]\n", "", 0);
    std::fs::write(b.path("q.sql"), "SELECT count(*) AS n FROM items;\n").unwrap();
    b.run(&["sql", "--file", "q.sql"]).is("n\n2\n", "", 0);
    b.run(&["sql"])
        .is("", "tad: give a SQL statement, or --file FILE\n", 1);
    b.run(&["sql", "SELECT 1", "--file", "q.sql"]).is(
        "",
        "tad: give a SQL statement, or --file FILE\n",
        1,
    );
    b.run(&["sql", "UPDATE items SET status='closed' WHERE id='a'"])
        .is("", "changed: items\n", 0);
    b.run(&["sql", "UPDATE items SET status='bogus' WHERE id='a'"])
        .is(
            "",
            "tad: nothing changed - this would break 1 rule(s):\nitems, line 1: status 'bogus' is not one of: open, closed, new\n",
            1,
        );
}

#[test]
fn statements_lists_each_with_its_parameters_or_their_names_alone() {
    let b = Base::new("statements");
    b.run(&["statements"]).is(
        "queries/\n  all  - Every item.\n  by-status [--status string]  - Items by status.\nrecords/\n  break  - Break a rule.\n  close --id string  - Close an item.\n",
        "",
        0,
    );
    b.run(&["statements", "queries"])
        .is("all\nby-status\n", "", 0);
    b.run(&["statements", "records"])
        .is("break\nclose\n", "", 0);
    b.run(&["statements", "bogus"]).is(
        "",
        "error: kind (from argument) is `bogus`, which is invalid: accepted: queries, records\n",
        1,
    );
}

#[test]
fn declare_translates_a_schema_in_sql_and_view_and_export_say_what_they_wrote() {
    let b = Base::new("write");
    let declared = b.run(&["declare", "--from-sql", "schema.sql"]);
    assert_eq!(declared.code, 0);
    assert!(declared.out.starts_with("[tables.items]\nkey = [\"id\"]\n"));
    assert_eq!(declared.err, "");
    b.run(&["declare"])
        .is("", "tad: declare needs --from-sql FILE\n", 1);
    b.run(&["view", "build", "site"])
        .is("site: 1 tables, 2 queries; 4 files written\n", "", 0);
    b.run(&["view", "build"])
        .is("", "tad: view build needs a DIR\n", 1);
    b.run(&["view", "build", "site", "--listen", "5"]).is(
        "",
        "tad: --listen is for view serve\n",
        1,
    );
    b.run(&["view", "serve", "site", "--engine", "local"]).is(
        "",
        "tad: --engine is for the folder serve builds: give no DIR for it, or build site with view build --engine\n",
        1,
    );
    b.run(&["view"])
        .is("", "error: action is required but was not supplied\n", 1);
    b.run(&["export", "sqlite", "out.db"]).is(
        "out.db: 1 tables, 2 rows, 1 primary keys, 0 foreign keys, declared and not enforced\n",
        "",
        0,
    );
    assert!(b.path("out.db").is_file());
    b.run(&["export", "sqlite"]).is(
        "",
        "error: export_file is required but was not supplied\n",
        1,
    );
}

#[test]
fn init_starts_a_bare_database_and_refuses_one_that_is_there() {
    let b = Base::new("init");
    b.run(&["init", "newbase"]).is(
        "a bare database in newbase: tables.toml, data/.gitkeep, bin/install-tad.sh, .github/workflows/tad.yml\ntad.toml at the root is left as it is; tad finds this base when run inside newbase\nnext: declare its tables in tables.toml; after each change tad canon; commit it all\n",
        "",
        0,
    );
    b.run(&["init", "newbase/"]).is(
        "",
        "tad: newbase/ holds a database already (newbase/tables.toml, newbase/data/.gitkeep, newbase/bin/install-tad.sh, newbase/.github/workflows/tad.yml there): nothing was written\n",
        1,
    );
    b.run(&["init"])
        .is("", "error: dir is required but was not supplied\n", 1);
}

/// Needs tad's own sql-formatter and DuckDB, as the fmt tests do (land-check installs them first).
#[test]
fn fmt_says_what_it_laid_out_on_stderr_and_never_refuses() {
    let b = Base::new("fmt");
    let said = b.run(&["fmt"]);
    assert_eq!((said.out.as_str(), said.code), ("", 0));
    for line in [
        "style: queries/.sql-formatter.json written\n",
        "laid out: queries/all.sql\n",
        "laid out: queries/by-status.sql\n",
        "style: records/.sql-formatter.json written\n",
        "laid out: records/break.sql\n",
        "laid out: records/close.sql\n",
    ] {
        assert!(said.err.contains(line), "{line:?} not in {:?}", said.err);
    }
    // laid out already: it says nothing of the files and ends well
    let again = b.run(&["fmt"]);
    assert_eq!((again.out.as_str(), again.code), ("", 0));
    assert!(!again.err.contains("laid out:"), "{}", again.err);
}

/// Installs nothing where the pinned engine is whole (land-check runs `tad engine` first).
#[test]
fn engine_says_where_the_pinned_duckdb_is() {
    let b = Base::new("engine");
    let path = tad::sql::install_engine(None).unwrap();
    b.run(&["engine"]).is(
        &format!(
            "DuckDB {} installed for tad at {}\n",
            tad::sql::DUCKDB_VERSION,
            path.display()
        ),
        "",
        0,
    );
}

#[test]
fn the_help_the_version_and_a_word_that_is_no_command_are_said_by_tad_itself() {
    let b = Base::new("help");
    let usage = b.run(&[]);
    assert_eq!(usage.code, 0);
    assert!(usage.out.starts_with(&format!(
        "tad {}: An open, transparent",
        env!("CARGO_PKG_VERSION")
    )));
    assert_eq!(usage.err, "");
    for flag in ["--help", "-h", "help"] {
        let said = b.run(&[flag]);
        assert_eq!((said.out.as_str(), said.code), (usage.out.as_str(), 0));
    }
    for flag in ["-V", "--version"] {
        b.run(&[flag])
            .is(&format!("tad {}\n", env!("CARGO_PKG_VERSION")), "", 0);
    }
    let unknown = b.run(&["frob"]);
    unknown.is(
        "",
        &format!("tad: 'frob' is not a command\n\n{}", usage.out),
        2,
    );
    let flag_first = b.run(&["--tables", "tables.toml", "check"]);
    flag_first.is(
        "",
        &format!("tad: '--tables' is not a command\n\n{}", usage.out),
        2,
    );
    b.run(&["check", "--help"])
        .is("", "error: --help is not a declared flag\n", 1);
}

#[test]
fn man_and_completions_come_from_the_contract() {
    let b = Base::new("generated");
    let man = b.run(&["man", "--date", "2026-01-01"]);
    assert_eq!((man.code, man.err.as_str()), (0, ""));
    assert!(man.out.contains("2026-01-01"), "{}", man.out);
    for shell in ["bash", "zsh", "fish", "nushell"] {
        let c = b.run(&["completions", shell]);
        assert_eq!((c.code, c.err.as_str()), (0, ""), "{shell}");
        assert!(c.out.contains("statements"), "{shell}");
    }
    b.run(&["completions", "powershell"]).is(
        "",
        "error: shell (from argument) is `powershell`, which is invalid: accepted: bash, zsh, fish, nushell\n",
        1,
    );
    b.run(&["man", "--nope"])
        .is("", "error: --nope is not a declared flag\n", 1);
}
