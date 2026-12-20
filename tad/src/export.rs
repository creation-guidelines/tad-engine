//! tad export: the base as one database file, with its keys, for any tool that opens SQLite or DuckDB
//! (decision 2026-12-12-dbgate-outside-tad-export-inside). Only what tables.toml declares becomes a key;
//! nothing is guessed.
//!
//! - SQLite carries every key: each table's PRIMARY KEY, and a FOREIGN KEY for each declared reference
//!   and each table it points at. The keys are declared, not enforced: SQLite enforces nothing unless a
//!   reader turns foreign keys on, and tad writes the rows with them off. A reference into a table keyed
//!   by several fields points at its `id` (tad names such a row by its id), which is unique only together
//!   with the rest of the key - SQLite would refuse such a key were it enforced.
//! - DuckDB carries the PRIMARY KEYs alone: it enforces every foreign key, and refuses one into several
//!   tables or into an id that is not unique on its own.
//! - A list is never a key, nor a field that holds several ids in one text (a comma-separated list): SQL
//!   relates one value to one row.
use crate::base::table_file;
use crate::rows::parse_rows;
use crate::sql::{load_script_keyed, SqlEngine};
use crate::{name_field, Declaration, Table};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The kinds of database file tad writes, as the command line names them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Sqlite,
    Duckdb,
}

impl Kind {
    /// The kind a word names: sqlite or duckdb.
    pub fn parse(word: &str) -> Result<Kind> {
        match word {
            "sqlite" => Ok(Kind::Sqlite),
            "duckdb" => Ok(Kind::Duckdb),
            _ => bail!("'{word}' is not a kind of file tad writes: sqlite or duckdb"),
        }
    }
}

/// What writes the file: tad itself for SQLite, the given engine for DuckDB.
#[derive(Clone, Copy)]
pub enum Target<'a> {
    Sqlite,
    Duckdb(&'a dyn SqlEngine),
}

impl Target<'_> {
    pub fn kind(&self) -> Kind {
        match self {
            Target::Sqlite => Kind::Sqlite,
            Target::Duckdb(_) => Kind::Duckdb,
        }
    }
}

/// What the column a foreign key points at is in its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointed {
    /// The whole of the table's key: unique on its own.
    WholeKey,
    /// The `id` of a key of several fields: unique only with the rest of the key.
    PartOfKey,
    /// The `id` of a table that declares no key: unique only as far as the data has it.
    Unkeyed,
}

/// A FOREIGN KEY one declared reference gives: `table.field` points at `to.column`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKey {
    pub table: String,
    pub field: String,
    pub to: String,
    pub column: String,
    pub pointed: Pointed,
}

/// The foreign keys the declared references give, and what no key could be made of, each said in a line.
pub fn foreign_keys(d: &Declaration) -> (Vec<ForeignKey>, Vec<String>) {
    let mut keys = Vec::new();
    let mut left_out = Vec::new();
    for r in &d.rules.references {
        let Some((table, field)) = r.field.split_once('.') else {
            left_out.push(format!("{}: not TABLE.FIELD", r.field));
            continue;
        };
        let ty = d
            .tables
            .get(table)
            .and_then(|t| t.fields.iter().find(|f| f.name == field))
            .map(|f| f.ty.as_str());
        match ty {
            None => {
                left_out.push(format!("{}: no such field", r.field));
                continue;
            }
            Some("list") => {
                left_out.push(format!("{}: a list is never a key", r.field));
                continue;
            }
            Some(_) => {}
        }
        for to in &r.to {
            let Some(target) = d.tables.get(to) else {
                left_out.push(format!("{} -> {to}: no such table", r.field));
                continue;
            };
            let column = name_field(&d.tables, to);
            if !target.fields.iter().any(|f| f.name == column) {
                left_out.push(format!(
                    "{} -> {to}: its key ({}) has no single field naming a row",
                    r.field,
                    target.key.join(", ")
                ));
                continue;
            }
            keys.push(ForeignKey {
                table: table.to_string(),
                field: field.to_string(),
                to: to.clone(),
                column: column.to_string(),
                pointed: match target.key.len() {
                    0 => Pointed::Unkeyed,
                    1 => Pointed::WholeKey,
                    _ => Pointed::PartOfKey,
                },
            });
        }
    }
    (keys, left_out)
}

/// What an export wrote.
#[derive(Debug)]
pub struct Exported {
    pub kind: Kind,
    pub tables: usize,
    pub rows: usize,
    pub primary_keys: usize,
    /// The foreign keys the file carries (none in a DuckDB file).
    pub foreign_keys: Vec<ForeignKey>,
    /// What no key could be made of, each said in a line.
    pub left_out: Vec<String>,
    /// The tables whose rows may carry fields the declaration does not name: only the declared ones are in
    /// the file.
    pub undeclared_fields_left: Vec<String>,
}

impl Exported {
    /// What tad says of it: one line, then a line for each reference left without a key and each table
    /// whose undeclared fields are not in the file.
    pub fn said(&self, file: &Path) -> String {
        let mut s = format!(
            "{}: {} tables, {} rows, {} primary keys, ",
            file.display(),
            self.tables,
            self.rows,
            self.primary_keys
        );
        match self.kind {
            Kind::Sqlite => {
                let count = |p| self.foreign_keys.iter().filter(|k| k.pointed == p).count();
                s.push_str(&format!(
                    "{} foreign keys, declared and not enforced",
                    self.foreign_keys.len()
                ));
                let mut not_unique = Vec::new();
                match count(Pointed::PartOfKey) {
                    0 => {}
                    n => not_unique.push(format!(
                        "{n} into an id unique only with the rest of its key"
                    )),
                }
                match count(Pointed::Unkeyed) {
                    0 => {}
                    n => not_unique.push(format!("{n} into a table with no key")),
                }
                if !not_unique.is_empty() {
                    s.push_str(&format!(" ({})", not_unique.join(", ")));
                }
            }
            Kind::Duckdb => s.push_str(
                "no foreign keys (DuckDB would enforce them; tad export sqlite carries them)",
            ),
        }
        for l in &self.left_out {
            s.push_str(&format!("\nno key: {l}"));
        }
        for t in &self.undeclared_fields_left {
            s.push_str(&format!(
                "\nnot in the file: {t}'s fields the declaration does not name"
            ));
        }
        s
    }
}

/// Writes the base's tables in `dir`, as `d` declares them, into `file` - replacing it only once the new
/// file is whole; on any failure the file that was there is left as it was, and nothing of the run's own.
pub fn export(dir: &Path, d: &Declaration, target: Target, file: &Path) -> Result<Exported> {
    let (foreign, left_out) = foreign_keys(d);
    let rows = rows_in(dir, d)?;
    let partial = partial_path(file)?;
    let written = match target {
        Target::Sqlite => write_sqlite(dir, d, &foreign, &partial),
        Target::Duckdb(engine) => write_duckdb(dir, d, engine, &partial),
    }
    .with_context(|| format!("nothing written to {}", file.display()))
    .and_then(|()| replace(&partial, file, target.kind()));
    if written.is_err() {
        for f in beside(&partial) {
            let _ = std::fs::remove_file(f);
        }
    }
    written?;
    Ok(Exported {
        kind: target.kind(),
        tables: d.tables.len(),
        rows,
        primary_keys: d.tables.values().filter(|t| !t.key.is_empty()).count(),
        foreign_keys: match target {
            Target::Sqlite => foreign,
            Target::Duckdb(_) => Vec::new(),
        },
        left_out,
        undeclared_fields_left: d
            .tables
            .iter()
            .filter(|(_, t)| t.extra_fields)
            .map(|(name, _)| name.clone())
            .collect(),
    })
}

/// Puts the whole new file in place of `file`. A journal or write-ahead log left beside the old file goes
/// first: the engine would replay it into the new one, putting back rows the base does not hold.
fn replace(partial: &Path, file: &Path, kind: Kind) -> Result<()> {
    for stale in sidecars(file, kind) {
        match std::fs::remove_file(&stale) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| {
                    format!(
                        "nothing written to {}: removing its stale {}",
                        file.display(),
                        stale.display()
                    )
                })
            }
            _ => {}
        }
    }
    std::fs::rename(partial, file).with_context(|| {
        format!(
            "nothing written to {}: moving {} there",
            file.display(),
            partial.display()
        )
    })
}

fn rows_in(dir: &Path, d: &Declaration) -> Result<usize> {
    let mut n = 0;
    for table in d.tables.keys() {
        n += parse_rows(&table_file(dir, table))?.len();
    }
    Ok(n)
}

/// The file written first, beside `file` and named for this run, so that a failed export leaves what was
/// there as it was and two exports at once never write the same file.
fn partial_path(file: &Path) -> Result<PathBuf> {
    let name = file
        .file_name()
        .with_context(|| format!("{} names no file", file.display()))?;
    let mut partial = name.to_os_string();
    partial.push(format!(".partial-{}", std::process::id()));
    Ok(file.with_file_name(partial))
}

fn with_suffix(file: &Path, suffix: &str) -> PathBuf {
    let mut s = file.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// The files an engine keeps beside a database file: DuckDB's write-ahead log, SQLite's journal and log.
fn sidecars(file: &Path, kind: Kind) -> Vec<PathBuf> {
    match kind {
        Kind::Duckdb => vec![with_suffix(file, ".wal")],
        Kind::Sqlite => vec![
            with_suffix(file, "-journal"),
            with_suffix(file, "-wal"),
            with_suffix(file, "-shm"),
        ],
    }
}

/// A partial file and whatever either engine may have left beside it.
fn beside(partial: &Path) -> Vec<PathBuf> {
    let mut all = vec![partial.to_path_buf()];
    all.extend(sidecars(partial, Kind::Duckdb));
    all.extend(sidecars(partial, Kind::Sqlite));
    all
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// The SQLite type a declared type is stored as: dates as ISO text, booleans as 0 or 1, a list as its JSON.
fn sqlite_type(declared: &str) -> &'static str {
    match declared {
        "integer" | "boolean" => "INTEGER",
        "number" => "REAL",
        _ => "TEXT",
    }
}

/// The CREATE TABLE of `table` in SQLite, with its primary key and the foreign keys out of it.
fn sqlite_table(table: &str, t: &Table, foreign: &[ForeignKey]) -> String {
    let mut lines: Vec<String> = t
        .fields
        .iter()
        .map(|f| format!("  {} {}", quoted(&f.name), sqlite_type(&f.ty)))
        .collect();
    if !t.key.is_empty() {
        let key: Vec<String> = t.key.iter().map(|k| quoted(k)).collect();
        lines.push(format!("  PRIMARY KEY ({})", key.join(", ")));
    }
    for k in foreign.iter().filter(|k| k.table == table) {
        lines.push(format!(
            "  FOREIGN KEY ({}) REFERENCES {} ({})",
            quoted(&k.field),
            quoted(&k.to),
            quoted(&k.column)
        ));
    }
    format!("CREATE TABLE {} (\n{}\n)", quoted(table), lines.join(",\n"))
}

fn sqlite_value(v: Option<&Value>) -> rusqlite::types::Value {
    use rusqlite::types::Value as V;
    match v {
        None | Some(Value::Null) => V::Null,
        Some(Value::Bool(b)) => V::Integer(i64::from(*b)),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(i) => V::Integer(i),
            None => V::Real(n.as_f64().unwrap_or(f64::NAN)),
        },
        Some(Value::String(s)) => V::Text(s.clone()),
        Some(other) => V::Text(other.to_string()),
    }
}

fn write_sqlite(dir: &Path, d: &Declaration, foreign: &[ForeignKey], file: &Path) -> Result<()> {
    let mut db =
        rusqlite::Connection::open(file).with_context(|| format!("opening {}", file.display()))?;
    // the keys are declared for a reader to see, and not enforced while the rows go in: some point at an
    // id unique only with the rest of its key, which SQLite refuses while foreign keys are on
    db.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let tx = db.transaction()?;
    for (table, t) in &d.tables {
        tx.execute_batch(&sqlite_table(table, t, foreign))
            .with_context(|| format!("making {table}"))?;
        let columns: Vec<String> = t.fields.iter().map(|f| quoted(&f.name)).collect();
        let marks = vec!["?"; t.fields.len()].join(", ");
        let mut insert = tx.prepare(&format!(
            "INSERT INTO {} ({}) VALUES ({marks})",
            quoted(table),
            columns.join(", ")
        ))?;
        let file = table_file(dir, table);
        for (i, row) in parse_rows(&file)?.iter().enumerate() {
            let values = t.fields.iter().map(|f| sqlite_value(row.get(&f.name)));
            insert
                .execute(rusqlite::params_from_iter(values))
                .with_context(|| format!("{table}, row {}", i + 1))?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn write_duckdb(dir: &Path, d: &Declaration, engine: &dyn SqlEngine, file: &Path) -> Result<()> {
    // an absolute path, so that ATTACH never reads a relative name as something else (md:, a URL)
    let path = std::path::absolute(file)
        .with_context(|| format!("finding {}", file.display()))?
        .to_str()
        .with_context(|| format!("{} is not UTF-8, which DuckDB needs", file.display()))?
        .replace('\'', "''");
    let mut script = format!("ATTACH '{path}' AS export;\nUSE export;\n");
    script.push_str(&load_script_keyed(dir, dir, d, true));
    script.push_str("CHECKPOINT;\n");
    engine.run(&script, "csv")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration() -> Declaration {
        toml::from_str(
            r#"
[tables.projects]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }]

[tables.items]
key = ["project", "id"]
fields = [
  { name = "project", type = "string", required = true },
  { name = "id", type = "string", required = true },
  { name = "tags", type = "list" },
]

[tables.pairs]
key = ["a", "b"]
fields = [{ name = "a", type = "string" }, { name = "b", type = "string" }]

[tables.notes]
key = ["id"]
extra_fields = true
fields = [
  { name = "id", type = "string", required = true },
  { name = "about", type = "string" },
  { name = "done", type = "boolean" },
  { name = "weight", type = "number" },
]

[tables.loose]
fields = [{ name = "id", type = "string" }]

[[rules.references]]
field = "items.project"
to = ["projects"]

[[rules.references]]
field = "notes.about"
to = ["projects", "items", "pairs", "loose"]

[[rules.references]]
field = "items.tags"
to = ["notes"]
"#,
        )
        .unwrap()
    }

    #[test]
    fn each_declared_reference_gives_a_key_into_each_table_it_names() {
        let (keys, left_out) = foreign_keys(&declaration());
        let said: Vec<String> = keys
            .iter()
            .map(|k| {
                format!(
                    "{}.{} -> {}.{} {:?}",
                    k.table, k.field, k.to, k.column, k.pointed
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                "items.project -> projects.id WholeKey",
                "notes.about -> projects.id WholeKey",
                "notes.about -> items.id PartOfKey",
                "notes.about -> loose.id Unkeyed",
            ]
        );
        assert_eq!(
            left_out,
            [
                "notes.about -> pairs: its key (a, b) has no single field naming a row",
                "items.tags: a list is never a key",
            ]
        );
    }

    #[test]
    fn the_sqlite_table_carries_its_keys() {
        let d = declaration();
        let (keys, _) = foreign_keys(&d);
        assert_eq!(
            sqlite_table("notes", &d.tables["notes"], &keys),
            "CREATE TABLE \"notes\" (\n  \"id\" TEXT,\n  \"about\" TEXT,\n  \"done\" INTEGER,\n  \"weight\" REAL,\n  PRIMARY KEY (\"id\"),\n  FOREIGN KEY (\"about\") REFERENCES \"projects\" (\"id\"),\n  FOREIGN KEY (\"about\") REFERENCES \"items\" (\"id\"),\n  FOREIGN KEY (\"about\") REFERENCES \"loose\" (\"id\")\n)"
        );
    }

    fn base() -> PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tad-export-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("projects.json"), "{\"id\":\"p\"}\n").unwrap();
        std::fs::write(
            dir.join("items.json"),
            "{\"project\":\"p\",\"id\":\"i\",\"tags\":[\"n\",\"m\"]}\n{\"project\":\"q\",\"id\":\"i\",\"tags\":null}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("notes.json"),
            "{\"id\":\"n\",\"about\":\"i\",\"done\":true,\"weight\":1.5,\"other\":\"x\"}\n",
        )
        .unwrap();
        dir
    }

    /// The files in `dir`, by name.
    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_sqlite_file_holds_every_row_and_shows_its_foreign_keys() {
        let dir = base();
        let file = dir.join("base.sqlite");
        let done = export(&dir, &declaration(), Target::Sqlite, &file).unwrap();
        assert_eq!((done.tables, done.rows, done.primary_keys), (5, 4, 4));
        assert_eq!(
            done.said(Path::new("base.sqlite")),
            "base.sqlite: 5 tables, 4 rows, 4 primary keys, 4 foreign keys, declared and not enforced (1 into an id unique only with the rest of its key, 1 into a table with no key)\n\
             no key: notes.about -> pairs: its key (a, b) has no single field naming a row\n\
             no key: items.tags: a list is never a key\n\
             not in the file: notes's fields the declaration does not name"
        );
        assert_eq!(
            files(&dir),
            ["base.sqlite", "items.json", "notes.json", "projects.json"]
        );
        let db = rusqlite::Connection::open(&file).unwrap();
        let count = |sql: &str| -> i64 { db.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(count("SELECT count(*) FROM items"), 2);
        assert_eq!(
            count("SELECT count(*) FROM pragma_foreign_key_list('notes')"),
            3
        );
        let (tags, done, weight): (String, i64, f64) = db
            .query_row(
                "SELECT i.tags, n.done, n.weight FROM items i JOIN notes n ON n.about = i.id WHERE i.project = 'p'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((tags.as_str(), done, weight), ("[\"n\",\"m\"]", 1, 1.5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_file_replaces_the_old_and_a_stale_journal_beside_it() {
        let dir = base();
        let file = dir.join("base.sqlite");
        std::fs::write(&file, "what was there").unwrap();
        std::fs::write(dir.join("base.sqlite-journal"), "a stale journal").unwrap();
        export(&dir, &declaration(), Target::Sqlite, &file).unwrap();
        assert!(!dir.join("base.sqlite-journal").exists());
        let db = rusqlite::Connection::open(&file).unwrap();
        let n: i64 = db
            .query_row("SELECT count(*) FROM projects", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_export_leaves_the_file_that_was_there() {
        let dir = base();
        std::fs::write(
            dir.join("projects.json"),
            "{\"id\":\"p\"}\n{\"id\":\"p\"}\n",
        )
        .unwrap();
        let file = dir.join("base.sqlite");
        std::fs::write(&file, "what was there").unwrap();
        let e = export(&dir, &declaration(), Target::Sqlite, &file).unwrap_err();
        assert!(format!("{e:#}").contains("nothing written to"), "{e:#}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "what was there");
        assert_eq!(
            files(&dir),
            ["base.sqlite", "items.json", "notes.json", "projects.json"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cannot_be_put_in_place_leaves_nothing_of_the_run() {
        let dir = base();
        let file = dir.join("base.sqlite");
        std::fs::create_dir(&file).unwrap();
        std::fs::write(file.join("inside"), "").unwrap();
        let e = export(&dir, &declaration(), Target::Sqlite, &file).unwrap_err();
        assert!(format!("{e:#}").contains("nothing written to"), "{e:#}");
        assert_eq!(
            files(&dir),
            ["base.sqlite", "items.json", "notes.json", "projects.json"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_duckdb_script_fills_a_file_of_its_own_with_primary_keys_alone() {
        struct Seen(std::cell::RefCell<String>);
        impl SqlEngine for Seen {
            fn run(&self, script: &str, _format: &str) -> Result<String> {
                *self.0.borrow_mut() = script.to_string();
                let file = script.split('\'').nth(1).unwrap();
                std::fs::write(file, "a duckdb file").unwrap();
                Ok(String::new())
            }
        }
        let dir = base();
        let file = dir.join("base.duckdb");
        std::fs::write(dir.join("base.duckdb.wal"), "a stale log").unwrap();
        let seen = Seen(Default::default());
        let done = export(&dir, &declaration(), Target::Duckdb(&seen), &file).unwrap();
        let script = seen.0.borrow();
        assert!(script.starts_with(&format!(
            "ATTACH '{}.partial-{}' AS export;\nUSE export;\n",
            file.display(),
            std::process::id()
        )));
        assert!(script.contains("PRIMARY KEY (\"project\", \"id\")"));
        assert!(!script.contains("FOREIGN KEY"));
        assert!(done.foreign_keys.is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a duckdb file");
        assert!(!dir.join("base.duckdb.wal").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
