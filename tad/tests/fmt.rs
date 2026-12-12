//! `tad fmt` (decision 2026-12-11-sql-laid-out-by-sql-formatter) from the command line: a base in a scratch
//! repository, its .sql laid out, its style file written and added, and every refusal a thing said, never
//! an exit. Most cases run a stand-in formatter (a program that only answers), so that they need no binary;
//! the cases that run the real sql-formatter - TAD_SQL_FORMATTER, or tad's own once installed (tad fmt
//! installs it on first use; land-check runs it on oco/ before the tests) - say so and skip where there is
//! none.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BACKLOG_BLOCKED: [&str; 3] = [
    include_str!("fmt/backlog-blocked.original.sql"),
    include_str!("fmt/backlog-blocked.formatted.sql"),
    include_str!("fmt/backlog-blocked.laid-out.sql"),
];
const ANSWER: [&str; 3] = [
    include_str!("fmt/answer.original.sql"),
    include_str!("fmt/answer.formatted.sql"),
    include_str!("fmt/answer.laid-out.sql"),
];

/// A scratch repository holding a base: a git work tree (`git init`), `tables.toml`, queries/ and records/.
struct Scratch {
    root: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A command that sees nothing of the caller's git setting.
fn isolated(program: &str) -> Command {
    let mut c = Command::new(program);
    c.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    for v in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "TAD_SQL_FORMATTER",
    ] {
        c.env_remove(v);
    }
    c
}

/// A base in a repository of its own; `git` says whether the repository is a real git work tree (else
/// `.git` is an empty folder, which git refuses to work in).
fn scratch(name: &str, git: bool) -> Scratch {
    let root = std::env::temp_dir().join(format!("tad-fmt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["queries", "records"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join("tables.toml"), "").unwrap();
    if git {
        let o = isolated("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", said(&o));
    } else {
        std::fs::create_dir(root.join(".git")).unwrap();
    }
    Scratch { root }
}

impl Scratch {
    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.root.join(file), text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.root.join(file)).unwrap()
    }

    /// tad fmt, run in the base, with the formatter `named` (a path) or none.
    fn fmt(&self, formatter: Option<&Path>) -> Output {
        let mut c = isolated(env!("CARGO_BIN_EXE_tad"));
        c.arg("fmt").current_dir(&self.root);
        if let Some(f) = formatter {
            c.env("TAD_SQL_FORMATTER", f);
        }
        c.output().unwrap()
    }

    /// What git has staged, a line a path.
    fn staged(&self) -> String {
        let o = isolated("git")
            .args(["diff", "--cached", "--name-status"])
            .current_dir(&self.root)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A formatter that only answers: `script` is its whole body, run as `PROGRAM -c STYLE FILE`.
fn stand_in(scratch: &Scratch, script: &str) -> PathBuf {
    let path = scratch.root.join("stand-in-formatter");
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    Command::new("chmod")
        .arg("755")
        .arg(&path)
        .status()
        .unwrap();
    path
}

/// The stand-in that lays nothing out: it writes the file as it is.
fn as_it_is(scratch: &Scratch) -> PathBuf {
    stand_in(scratch, "cat \"$3\"")
}

#[test]
fn the_post_pass_and_the_write_back_lay_out_the_formatters_output_and_a_second_run_changes_nothing()
{
    let s = scratch("pipeline", true);
    s.write("records/backlog-blocked.sql", BACKLOG_BLOCKED[1]);
    s.write("queries/answer.sql", ANSWER[1]);
    let formatter = as_it_is(&s);

    let first = s.fmt(Some(&formatter));
    assert!(first.status.success(), "{}", said(&first));
    assert_eq!(s.read("records/backlog-blocked.sql"), BACKLOG_BLOCKED[2]);
    assert_eq!(s.read("queries/answer.sql"), ANSWER[2]);
    let lines = stderr(&first);
    assert!(
        lines.contains("laid out: records/backlog-blocked.sql"),
        "{lines}"
    );
    assert!(lines.contains("laid out: queries/answer.sql"), "{lines}");

    let second = s.fmt(Some(&formatter));
    assert!(second.status.success(), "{}", said(&second));
    assert_eq!(
        said(&second),
        "",
        "a second run says nothing and changes nothing"
    );
    assert_eq!(s.read("queries/answer.sql"), ANSWER[2]);
}

#[test]
fn a_folder_with_no_style_file_gets_the_default_added_to_git_and_one_there_is_read_as_it_is() {
    let s = scratch("style", true);
    s.write("queries/a.sql", "SELECT 1;\n");
    s.write("records/b.sql", "SELECT 2;\n");
    let own = "{\"tabWidth\": 4}\n";
    s.write("records/.sql-formatter.json", own);
    let formatter = as_it_is(&s);

    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    let written = s.read("queries/.sql-formatter.json");
    assert!(
        written.starts_with("{\n  \"$schema\": \"https://raw.githubusercontent.com/creation-guidelines/tad-engine/tad-v"),
        "{written}"
    );
    assert!(written.contains("\"language\": \"duckdb\""), "{written}");
    assert!(stderr(&o).contains("style: queries/.sql-formatter.json written and added to git"));
    assert_eq!(s.staged(), "A\tqueries/.sql-formatter.json");
    assert_eq!(s.read("records/.sql-formatter.json"), own);
}

#[test]
fn a_style_file_outside_a_work_tree_is_written_and_a_git_that_will_not_add_it_is_said_not_failed() {
    let s = scratch("nogit", false);
    s.write("queries/a.sql", "SELECT 1;\n");
    let formatter = as_it_is(&s);
    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    assert!(s.root.join("queries/.sql-formatter.json").is_file());
    let lines = stderr(&o);
    assert!(
        lines.contains("style: queries/.sql-formatter.json written"),
        "{lines}"
    );
    assert!(lines.contains("git add"), "git's refusal is said: {lines}");
}

#[test]
fn a_file_the_formatter_cannot_read_is_left_as_it_is_and_said() {
    let s = scratch("unparsable", true);
    s.write("queries/a.sql", "SELECT (\n");
    let formatter = stand_in(&s, "echo 'error: Parse error at line 2' >&2; exit 1");
    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), "SELECT (\n");
    assert!(
        stderr(&o).contains("left as it is: queries/a.sql - the formatter cannot read it: error: Parse error at line 2"),
        "{}",
        said(&o)
    );
}

#[test]
fn a_file_whose_header_comment_would_change_is_left_as_it_is_and_said() {
    let s = scratch("header", true);
    let text = "-- what it asks\nSELECT 1;\n";
    s.write("queries/a.sql", text);
    let formatter = stand_in(&s, "echo '-- another header'; tail -n +2 \"$3\"");
    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), text);
    assert!(
        stderr(&o).contains("left as it is: queries/a.sql - its header comment would change"),
        "{}",
        said(&o)
    );
}

/// The pinned sql-formatter's own output, captured (2026-12-12, sql-formatter 15.10.0 under oco/'s style):
/// adjacent strings split across lines, which SQL joins, it puts on one line - a syntax error in DuckDB
/// (backlog tad-fmt-parse-guard). These tests ask the pinned DuckDB, which land-check installs.
const ADJACENT_STRINGS: [&str; 2] = [
    include_str!("fmt/adjacent-strings.original.sql"),
    include_str!("fmt/adjacent-strings.formatted.sql"),
];

#[test]
fn a_layout_that_would_not_parse_is_never_written_and_said() {
    let s = scratch("adjacent", true);
    s.write("queries/a.sql", ADJACENT_STRINGS[0]);
    std::fs::write(s.root.join("formatted.sql"), ADJACENT_STRINGS[1]).unwrap();
    let formatter = stand_in(
        &s,
        &format!("cat '{}'", s.root.join("formatted.sql").display()),
    );
    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), ADJACENT_STRINGS[0]);
    assert!(
        stderr(&o).contains("left as it is: queries/a.sql - the formatter's layout would not parse in DuckDB: Parser Error: syntax error at or near \"'y'\""),
        "{}",
        said(&o)
    );
}

#[test]
fn a_file_that_does_not_parse_as_it_is_is_said_so_and_left() {
    let s = scratch("broken", true);
    s.write("queries/a.sql", "SELECT 'x' 'y';\n");
    let formatter = stand_in(&s, "echo \"SELECT  'x' 'y';\"");
    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), "SELECT 'x' 'y';\n");
    assert!(
        stderr(&o).contains(
            "left as it is: queries/a.sql - it does not parse in DuckDB as it is: Parser Error"
        ),
        "{}",
        said(&o)
    );
}

#[test]
fn a_layout_whose_parse_cannot_be_checked_is_never_written() {
    let s = scratch("no-parser", true);
    s.write("queries/a.sql", "select 1;\n");
    let formatter = stand_in(&s, "echo 'SELECT 1;'");
    let o = isolated(env!("CARGO_BIN_EXE_tad"))
        .arg("fmt")
        .current_dir(&s.root)
        .env("TAD_SQL_FORMATTER", &formatter)
        .env("TAD_DUCKDB", "/bin/false")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), "select 1;\n");
    assert!(
        stderr(&o)
            .contains("left as it is: queries/a.sql - its layout could not be checked to parse"),
        "{}",
        said(&o)
    );
}

/// A parameter parses only once tad has written it as a literal (review of the branch, finding 1): the
/// check reads the statement as tad runs it, so the file is laid out, not refused.
#[test]
fn a_parameter_that_parses_only_as_a_literal_is_laid_out() {
    let s = scratch("param", true);
    let text = "-- q\n-- --days integer\nselect now() - INTERVAL $days DAY;\n";
    s.write("queries/a.sql", text);
    let formatter = stand_in(&s, "cat \"$3\"; echo");
    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), format!("{text}\n"));
    assert!(
        stderr(&o).contains("laid out: queries/a.sql"),
        "{}",
        said(&o)
    );
}

/// A base laid out already needs no DuckDB: nothing would change, so nothing is checked.
#[test]
fn a_base_laid_out_already_asks_no_duckdb() {
    let s = scratch("laid-out", true);
    s.write("queries/a.sql", "SELECT 1;\n");
    let formatter = as_it_is(&s);
    let o = isolated(env!("CARGO_BIN_EXE_tad"))
        .arg("fmt")
        .current_dir(&s.root)
        .env("TAD_SQL_FORMATTER", &formatter)
        .env("TAD_DUCKDB", "/nonexistent/duckdb")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", said(&o));
    let lines = stderr(&o);
    assert!(lines.lines().all(|l| l.starts_with("style: ")), "{lines}");
}

#[test]
fn the_real_formatter_never_writes_the_adjacent_strings_it_would_break() {
    let Some(formatter) = real_formatter() else {
        return;
    };
    let s = scratch("real-adjacent", true);
    s.write("queries/a.sql", ADJACENT_STRINGS[0]);
    let o = s.fmt(formatter.as_deref());
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), ADJACENT_STRINGS[0]);
    assert!(
        stderr(&o).contains("the formatter's layout would not parse in DuckDB"),
        "{}",
        said(&o)
    );
}

/// The review's blockers, through tad fmt: no string's value changes, whatever the formatter wrote.
#[test]
fn strings_with_parens_dollars_escapes_and_trailing_spaces_come_through_tad_fmt_as_they_were() {
    let s = scratch("strings", true);
    let kept = [
        "SELECT $$a || b\n  || c$$;\n",
        "SELECT $$it's$$;\nSELECT E'a\\' || b';\n",
        "SELECT x || 'foo  \nbar';\n",
        "/* x /* y */ || z */ SELECT 1;\n",
    ];
    for (n, text) in kept.iter().enumerate() {
        s.write(&format!("queries/kept{n}.sql"), text);
    }
    s.write("queries/paren.sql", "SELECT f('a' || ')' );\n");
    let formatter = as_it_is(&s);
    let o = s.fmt(Some(&formatter));
    assert!(o.status.success(), "{}", said(&o));
    for (n, text) in kept.iter().enumerate() {
        assert_eq!(&s.read(&format!("queries/kept{n}.sql")), text);
    }
    assert_eq!(
        s.read("queries/paren.sql"),
        "SELECT f(\n  'a'\n  || ')'\n);\n"
    );
    assert!(!stderr(&o).contains("left as it is"), "{}", said(&o));
}

#[test]
fn a_formatter_that_is_not_there_is_said_once_and_nothing_is_laid_out() {
    let s = scratch("absent", true);
    s.write("queries/a.sql", "select 1;\n");
    let o = s.fmt(Some(Path::new("/nonexistent/sql-formatter")));
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), "select 1;\n");
    let lines = stderr(&o);
    assert!(
        lines.contains("TAD_SQL_FORMATTER names /nonexistent/sql-formatter, which is not a file"),
        "{lines}"
    );
    assert_eq!(lines.lines().count(), 1, "{lines}");
}

#[test]
fn a_base_with_no_sql_says_nothing_and_needs_no_formatter() {
    let s = scratch("empty", true);
    s.write("queries/notes.txt", "not sql\n");
    let o = s.fmt(None);
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(said(&o), "");
}

/// The real sql-formatter, if there is one: TAD_SQL_FORMATTER in the environment, else tad's own where
/// `tad fmt` has installed it. Says why when there is none.
fn real_formatter() -> Option<Option<PathBuf>> {
    let named = std::env::var_os("TAD_SQL_FORMATTER")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    if named.is_some() {
        return Some(named);
    }
    if tad::fmt::formatter::SqlFormatter::at_hand(None, None).is_some() {
        return Some(None);
    }
    eprintln!("skipped: no sql-formatter (TAD_SQL_FORMATTER is not set and tad fmt has not installed its own)");
    None
}

#[test]
fn the_real_formatter_lays_out_the_two_records_as_chosen_and_a_second_run_changes_nothing() {
    let Some(formatter) = real_formatter() else {
        return;
    };
    let s = scratch("real", true);
    s.write("records/backlog-blocked.sql", BACKLOG_BLOCKED[0]);
    s.write("queries/answer.sql", ANSWER[0]);

    let first = s.fmt(formatter.as_deref());
    assert!(first.status.success(), "{}", said(&first));
    assert_eq!(s.read("records/backlog-blocked.sql"), BACKLOG_BLOCKED[2]);
    assert_eq!(s.read("queries/answer.sql"), ANSWER[2]);

    let second = s.fmt(formatter.as_deref());
    assert_eq!(
        said(&second),
        "",
        "a second run says nothing and changes nothing"
    );
    assert_eq!(s.read("queries/answer.sql"), ANSWER[2]);
}

#[test]
fn the_real_formatter_leaves_a_file_it_cannot_parse_as_it_is() {
    let Some(formatter) = real_formatter() else {
        return;
    };
    let s = scratch("real-unparsable", true);
    s.write("queries/a.sql", "-- header\nSELECT (\n");
    let o = s.fmt(formatter.as_deref());
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(s.read("queries/a.sql"), "-- header\nSELECT (\n");
    assert!(
        stderr(&o).contains("left as it is: queries/a.sql - the formatter cannot read it"),
        "{}",
        said(&o)
    );
}
