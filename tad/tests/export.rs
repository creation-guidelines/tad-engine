//! `tad export` on tad's own base (oco/): the file each kind writes, opened again by the engine it is for -
//! SQLite through rusqlite, DuckDB through the pinned binary land-check installs - holds every row the base
//! holds, each table's primary key, and (SQLite alone) a foreign key for each declared reference.
use std::path::{Path, PathBuf};
use std::process::Command;

fn oco() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../oco")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tad-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs `tad ARGS` in oco/ and gives what it printed, asserting it ended well.
fn tad(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_tad"))
        .args(args)
        .current_dir(oco())
        .output()
        .unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "tad {args:?}: {said}");
    said
}

/// The rows `tad check` counts in oco/: "all is well: N tables, M rows".
fn rows_checked() -> i64 {
    let said = tad(&["check"]);
    said.split(", ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("tad check said {said:?}"))
}

fn declaration() -> tad::Declaration {
    toml::from_str(&std::fs::read_to_string(oco().join("tables.toml")).unwrap()).unwrap()
}

#[test]
fn the_sqlite_file_holds_every_row_and_every_declared_key() {
    let dir = scratch("sqlite");
    let file = dir.join("oco.sqlite");
    tad(&["export", "sqlite", file.to_str().unwrap()]);
    let d = declaration();
    let db = rusqlite::Connection::open(&file).unwrap();
    let count = |sql: &str| -> i64 { db.query_row(sql, [], |r| r.get(0)).unwrap() };
    let rows: i64 = d
        .tables
        .keys()
        .map(|t| count(&format!("SELECT count(*) FROM \"{t}\"")))
        .sum();
    assert_eq!(rows, rows_checked());
    let keyed = d.tables.values().filter(|t| !t.key.is_empty()).count() as i64;
    assert_eq!(
        count("SELECT count(*) FROM sqlite_master m, pragma_index_list(m.name) i WHERE m.type = 'table' AND i.origin = 'pk'"),
        keyed
    );
    let (foreign, _) = tad::export::foreign_keys(&d);
    assert!(!foreign.is_empty(), "oco/ declares references");
    assert_eq!(
        count("SELECT count(*) FROM sqlite_master m, pragma_foreign_key_list(m.name) WHERE m.type = 'table'"),
        foreign.len() as i64
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_duckdb_file_holds_every_row_and_the_primary_keys_alone() {
    let duckdb = tad::sql::DuckDb::find().expect("the pinned DuckDB: run tad engine");
    let dir = scratch("duckdb");
    let file = dir.join("oco.duckdb");
    tad(&["export", "duckdb", file.to_str().unwrap()]);
    let d = declaration();
    let ask = |sql: &str| -> i64 {
        let out = Command::new(&duckdb.binary)
            .args(["-csv", "-noheader", "-readonly"])
            .arg(&file)
            .arg(sql)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
    };
    let union: Vec<String> = d
        .tables
        .keys()
        .map(|t| format!("SELECT count(*) n FROM \"{t}\""))
        .collect();
    assert_eq!(
        ask(&format!(
            "SELECT sum(n) FROM ({})",
            union.join(" UNION ALL ")
        )),
        rows_checked()
    );
    let keyed = d.tables.values().filter(|t| !t.key.is_empty()).count() as i64;
    assert_eq!(
        ask("SELECT count(*) FROM duckdb_constraints() WHERE constraint_type = 'PRIMARY KEY'"),
        keyed
    );
    assert_eq!(
        ask("SELECT count(*) FROM duckdb_constraints() WHERE constraint_type = 'FOREIGN KEY'"),
        0
    );

    // a reader that wrote to the last export and never checkpointed left its write-ahead log beside it
    // (review of the branch, finding 1): the next export must not have DuckDB replay it into the new file
    let stale = Command::new(&duckdb.binary)
        .arg(&file)
        .arg("PRAGMA disable_checkpoint_on_shutdown; CREATE TABLE stale (x INTEGER); INSERT INTO stale VALUES (1);")
        .output()
        .unwrap();
    assert!(
        stale.status.success(),
        "{}",
        String::from_utf8_lossy(&stale.stderr)
    );
    let wal = dir.join("oco.duckdb.wal");
    assert!(wal.exists(), "the reader left no write-ahead log to replay");
    tad(&["export", "duckdb", file.to_str().unwrap()]);
    assert!(!wal.exists());
    assert_eq!(
        ask("SELECT count(*) FROM duckdb_tables() WHERE table_name = 'stale'"),
        0
    );
    let _ = std::fs::remove_dir_all(&dir);
}
