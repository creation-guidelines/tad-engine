//! The environment tad reads is declared in its argenv contract (backlog argenv-surface; contract.rs's
//! DOCS_FORMAT, TAD_DUCKDB and TAD_HOME, the last tested by engine.rs): each variable still reaches what it
//! sets, through the contract rather than a read by hand.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// tests/render/found: a base with tables and rows, read only.
fn base() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/render/found")
}

fn tad(env: &[(&str, &str)], args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tad"));
    for v in ["DOCS_FORMAT", "TAD_DUCKDB", "TAD_HOME"] {
        c.env_remove(v);
    }
    c.envs(env.iter().copied())
        .args(args)
        .current_dir(base())
        .output()
        .unwrap()
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn docs_format_chooses_the_pages_when_format_is_not_given() {
    let docs = std::env::temp_dir().join(format!("tad-env-docs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&docs);
    let o = tad(
        &[("DOCS_FORMAT", "rst")],
        &["render", "--docs", docs.to_str().unwrap()],
    );
    assert!(o.status.success(), "{}", said(&o));
    assert!(docs.join("index.rst").is_file(), "{}", said(&o));
    assert!(!docs.join("index.md").exists(), "{}", said(&o));
    std::fs::remove_dir_all(&docs).unwrap();
}

#[test]
fn format_beats_docs_format_on_render() {
    let docs = std::env::temp_dir().join(format!("tad-env-beats-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&docs);
    let o = tad(
        &[("DOCS_FORMAT", "rst")],
        &["render", "--format", "md", "--docs", docs.to_str().unwrap()],
    );
    assert!(o.status.success(), "{}", said(&o));
    assert!(docs.join("index.md").is_file(), "{}", said(&o));
    assert!(!docs.join("index.rst").exists(), "{}", said(&o));
    std::fs::remove_dir_all(&docs).unwrap();
}

/// The reason DOCS_FORMAT is an input apart from --format: sql's rows never read it. Needs tad's DuckDB
/// (`tad engine`, which land-check runs before the tests).
#[test]
fn sql_rows_do_not_read_docs_format() {
    let o = tad(
        &[("DOCS_FORMAT", "rst")],
        &["sql", "SELECT 1 AS one", "--format", "json"],
    );
    assert!(o.status.success(), "{}", said(&o));
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("\"one\""),
        "{}",
        said(&o)
    );
}

/// TAD_HOME reaches sql: an engine standing in tad's own place under it is the one run.
#[test]
fn tad_home_names_where_sql_finds_tads_own_engine() {
    let home = std::env::temp_dir().join(format!("tad-env-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let dir = home.join(format!("duckdb-{}", tad::sql::DUCKDB_VERSION));
    std::fs::create_dir_all(&dir).unwrap();
    let engine = dir.join("duckdb");
    std::fs::write(&engine, "#!/bin/sh\necho stand-in-engine-ran >&2\nexit 3\n").unwrap();
    Command::new("chmod")
        .arg("755")
        .arg(&engine)
        .status()
        .unwrap();
    let o = tad(
        &[("TAD_HOME", home.to_str().unwrap())],
        &["sql", "SELECT 1"],
    );
    assert!(!o.status.success(), "{}", said(&o));
    assert!(said(&o).contains("stand-in-engine-ran"), "{}", said(&o));
    std::fs::remove_dir_all(&home).unwrap();
}

/// An engine that ends before it has read the script: tad says what the engine said, not the broken
/// pipe it met writing to it. Seen in CI on 2026-12-11 (tad_home_names_where_sql_finds_tads_own_engine
/// failed with "tad: Broken pipe (os error 32)" when the stand-in ended first); the script here is far
/// past a pipe's buffer (64 KiB on Linux) and within one argument's limit (128 KiB), so the pipe breaks
/// every time, not by chance.
#[test]
fn an_engine_that_ends_before_reading_is_heard() {
    let dir = std::env::temp_dir().join(format!("tad-env-early-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let engine = dir.join("duckdb");
    std::fs::write(
        &engine,
        "#!/bin/sh\necho stand-in-engine-ended >&2\nexit 3\n",
    )
    .unwrap();
    Command::new("chmod")
        .arg("755")
        .arg(&engine)
        .status()
        .unwrap();
    let long = format!("SELECT '{}'", "x".repeat(100_000));
    let o = tad(&[("TAD_DUCKDB", engine.to_str().unwrap())], &["sql", &long]);
    assert!(!o.status.success(), "{}", said(&o));
    assert!(said(&o).contains("stand-in-engine-ended"), "{}", said(&o));
    assert!(!said(&o).contains("Broken pipe"), "{}", said(&o));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An engine that ends well (0) without reading the script answered nothing: tad says so rather than
/// printing no rows as if it had (review of an_engine_that_ends_before_reading_is_heard); and one that
/// ends badly saying nothing is named with how it ended, never an empty "tad: ".
#[test]
fn an_engine_that_ends_without_reading_or_saying_is_named() {
    let dir = std::env::temp_dir().join(format!("tad-env-silent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let long = format!("SELECT '{}'", "x".repeat(100_000));
    for (code, expected) in [
        ("0", "ended without reading the whole script"),
        ("3", "saying nothing"),
    ] {
        let engine = dir.join(format!("duckdb-{code}"));
        std::fs::write(&engine, format!("#!/bin/sh\nexit {code}\n")).unwrap();
        Command::new("chmod")
            .arg("755")
            .arg(&engine)
            .status()
            .unwrap();
        let o = tad(&[("TAD_DUCKDB", engine.to_str().unwrap())], &["sql", &long]);
        assert!(!o.status.success(), "{code}: {}", said(&o));
        assert!(said(&o).contains(expected), "{code}: {}", said(&o));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tad_duckdb_names_the_engine_sql_runs() {
    let missing = "/nonexistent/tad-env-duckdb";
    let o = tad(&[("TAD_DUCKDB", missing)], &["sql", "SELECT 1"]);
    assert!(!o.status.success(), "{}", said(&o));
    assert!(said(&o).contains(missing), "{}", said(&o));
}
