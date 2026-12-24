//! Asking the data in SQL: the third way into a tad dataset, beside its files and text tools. The
//! declared tables are loaded into a SQL engine, the statement runs, and the tables come back through
//! tad's canonical form and checks - a query changes nothing; a change is kept only if every rule
//! still holds. The engine is whatever answers `SqlEngine`: today DuckDB's standalone binary,
//! which tad installs for itself: its pin is written here, the installing steps are `tools`'.
use crate::base::table_file;
use crate::rows::Rows;
use crate::tools::{download, home, installed, place, run_program, Scratch};
use crate::whole::write_whole;
use crate::{canonical_line, check, Declaration, Table};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// A SQL engine tad can hand a script to: it runs the script and returns what it printed.
pub trait SqlEngine {
    fn run(&self, script: &str, format: &str) -> Result<String>;
}

/// DuckDB's standalone binary: named in TAD_DUCKDB, or `duckdb` on the PATH.
pub struct DuckDb {
    pub binary: PathBuf,
}

/// The DuckDB tad installs for itself: a pinned release, checked by fingerprint before it is trusted.
pub const DUCKDB_VERSION: &str = "1.5.5";
/// The DuckDB-Wasm the web viewer (tad view) runs the same script in, pinned to an exact version on npm
/// (the last plain release, 1.32.0, is older than tad's DuckDB; this dev build carries DuckDB 1.5.4 -
/// research tad-web-viewer-free-sql-proof). The only place the pin is written.
pub const DUCKDB_WASM_VERSION: &str = "1.33.1-dev57.0";
/// The DuckDB that pinned DuckDB-Wasm carries (its `SELECT version()`, which tests/browser.rs holds the page
/// to): the extension repository is laid out by it. Pinned beside the Wasm's version - the one place both are
/// written - because the one is not derived from the other.
pub const DUCKDB_WASM_CARRIES: &str = "v1.5.4";
/// (this machine's architecture, DuckDB's name for it, the SHA-256 of its archive)
const DUCKDB_ARCHIVES: [(&str, &str, &str); 2] = [
    (
        "x86_64",
        "amd64",
        "08c0ca117111fcede14239d0093792352befdc174218c344d232c13279643d05",
    ),
    (
        "aarch64",
        "arm64",
        "02163197027a42149147364d31fa67cac82108517a4be43304a1cc226eaef07a",
    ),
];

/// Where tad's own DuckDB lives once installed, under `tad_home` (see [`home`]).
pub fn engine_path(tad_home: Option<&Path>) -> PathBuf {
    home(tad_home)
        .join(format!("duckdb-{DUCKDB_VERSION}"))
        .join("duckdb")
}

/// Installs DuckDB's pinned standalone binary for this machine into tad's own folder - nothing when a
/// whole install is there already. Downloaded and unpacked in a folder of the run's own, checked against
/// the fingerprint recorded here, and only then renamed into place: runs at once each finish whole,
/// and a running DuckDB keeps the file it started from.
pub fn install_engine(tad_home: Option<&Path>) -> Result<PathBuf> {
    let (_, arch, fingerprint) = DUCKDB_ARCHIVES
        .iter()
        .find(|(machine, ..)| *machine == std::env::consts::ARCH)
        .with_context(|| format!("no pinned DuckDB for {}", std::env::consts::ARCH))?;
    let path = engine_path(tad_home);
    if installed(&path) {
        return Ok(path);
    }
    let dir = path.parent().context("tad's folder")?.to_path_buf();
    std::fs::create_dir_all(&dir)?;
    let scratch = Scratch::new(&dir)?;
    let archive = scratch.join("duckdb.zip");
    let url = format!("https://github.com/duckdb/duckdb/releases/download/v{DUCKDB_VERSION}/duckdb_cli-linux-{arch}.zip");
    download("DuckDB", &url, &archive, fingerprint)?;
    run_program(
        "DuckDB",
        "unzip",
        &[
            "-q",
            "-o",
            &archive.to_string_lossy(),
            "-d",
            &scratch.path().to_string_lossy(),
        ],
    )?;
    let unpacked = scratch.join("duckdb");
    if !unpacked.is_file() {
        bail!("the archive held no duckdb");
    }
    place(&scratch, &unpacked, &path)?;
    Ok(path)
}

impl DuckDb {
    /// The engine to use, for a library caller with no contract of its own (ocoeco): TAD_DUCKDB and
    /// TAD_HOME read from the environment, then as [`DuckDb::find_with`]. tad's command line declares
    /// both in its contract and calls `find_with` with what the contract resolved.
    pub fn find() -> Result<DuckDb> {
        let var = |name| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        DuckDb::find_with(var("TAD_DUCKDB").as_deref(), var("TAD_HOME").as_deref())
    }

    /// The engine to use: `duckdb` (TAD_DUCKDB), else tad's own under `tad_home`, else `duckdb` on the
    /// PATH - the platform's lookup.
    pub fn find_with(duckdb: Option<&Path>, tad_home: Option<&Path>) -> Result<DuckDb> {
        if let Some(p) = duckdb {
            return Ok(DuckDb {
                binary: p.to_path_buf(),
            });
        }
        let own = engine_path(tad_home);
        if own.is_file() {
            return Ok(DuckDb { binary: own });
        }
        std::env::var_os("PATH")
            .and_then(|paths| std::env::split_paths(&paths).map(|d| d.join("duckdb")).find(|p| p.is_file()))
            .map(|binary| DuckDb { binary })
            .with_context(|| format!("tad sql needs DuckDB: run `tad engine` to install its pinned binary (v{DUCKDB_VERSION}), or name one in TAD_DUCKDB"))
    }
}

impl SqlEngine for DuckDb {
    fn run(&self, script: &str, format: &str) -> Result<String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new(&self.binary)
            .arg("-bail")
            .arg(format!("-{format}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {}", self.binary.display()))?;
        let written = child
            .stdin
            .take()
            .context("the engine takes no script")?
            .write_all(script.as_bytes());
        // an engine that stopped before reading the whole script closed its stdin: what it said, and how
        // it ended, is the answer - not the broken pipe tad met writing to it
        let stopped_reading = match written {
            Ok(()) => false,
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => true,
            Err(e) => return Err(e).context("writing the script to the engine"),
        };
        let out = child.wait_with_output()?;
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            if said.trim().is_empty() {
                bail!(
                    "{} ended ({}) saying nothing",
                    self.binary.display(),
                    out.status
                );
            }
            bail!("{}", said.trim());
        }
        if stopped_reading {
            bail!(
                "{} ended without reading the whole script",
                self.binary.display()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// Whether a script parses, as an engine's parser says.
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Parses,
    /// It does not: what the parser said.
    Fails(String),
}

/// What reads a script without running any of it, and says whether it parses.
pub trait SqlParser {
    fn parse(&self, script: &str) -> Result<Parsed>;
}

/// What the first statement of a parse check fails with, on purpose.
const PARSED_MARK: &str = "tad: the script parses, and none of it was run";

/// The largest script passed on DuckDB's command line, under Linux's 128 KiB for one argument, with room
/// for a parse check's mark.
const ARGUMENT_LIMIT: usize = 120 * 1024;

/// Why DuckDB stopped a script, as its errors in JSON say it.
#[derive(Debug, Deserialize)]
pub struct EngineError {
    /// DuckDB's exception type: `Parser`, `Binder`, `Catalog`, `IO`, `Invalid Input`, ...
    #[serde(rename = "exception_type")]
    pub kind: String,
    #[serde(rename = "exception_message")]
    pub message: String,
    position: Option<String>,
}

impl EngineError {
    /// What DuckDB says of where it stopped: from the parser characters from the script's start, from the
    /// rest bytes.
    fn position(&self) -> Option<usize> {
        self.position.as_deref().and_then(|p| p.parse().ok())
    }

    /// Where in `script` it stopped, in characters from its start, where DuckDB says.
    pub fn position_in(&self, script: &str) -> Option<usize> {
        let at = self.position()?;
        if self.kind == "Parser" {
            Some(at)
        } else {
            Some(script.get(..at)?.chars().count())
        }
    }

    /// Whether it says a name or a type is not there or does not fit: what binding a statement finds wrong
    /// with it. Not so where the name is of an extension that was not loaded.
    pub fn is_of_a_name_or_type(&self) -> bool {
        matches!(self.kind.as_str(), "Binder" | "Catalog")
            && !self.message.contains("but it exists in the ")
    }

    /// The type and the message's first line, cut short (it quotes the token it stopped at, which may be a
    /// long string): `Binder Error: Referenced column "x" not found in FROM clause!`.
    pub fn reason(&self) -> String {
        let first: String = self
            .message
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect();
        format!("{} Error: {first}", self.kind)
    }
}

impl DuckDb {
    /// The DuckDB a check of syntax and binding asks: the one TAD_DUCKDB names, else tad's own, pinned,
    /// installed when it is not there - never another on the PATH: the checks rest on how the pinned DuckDB
    /// parses a -c script (all of it before any of it runs) and names its errors.
    pub fn pinned(named: Option<&Path>, tad_home: Option<&Path>) -> Result<DuckDb> {
        let binary = match named {
            Some(named) => named.to_path_buf(),
            None => install_engine(tad_home)?,
        };
        Ok(DuckDb { binary })
    }

    /// Runs a script given whole on the command line, in an empty database in memory, with no init file:
    /// DuckDB parses all of it before it runs any of it (a dot-command is a parse error there, never run).
    /// `None` where it ran to its end, else why it stopped.
    pub fn attempt(&self, script: &str) -> Result<Option<EngineError>> {
        // a -c script is one argument, and Linux takes at most 128 KiB in one (MAX_ARG_STRLEN); stdin is no
        // way round it, as the CLI runs dot-commands it reads there
        if script.len() > ARGUMENT_LIMIT {
            bail!(
                "it is {} KiB, and DuckDB takes at most {} KiB on its command line",
                script.len() / 1024,
                ARGUMENT_LIMIT / 1024
            );
        }
        if script.contains('\0') {
            bail!("it holds a NUL byte, which no command line can carry");
        }
        let out = std::process::Command::new(&self.binary)
            .args(["-bail", "-init", "/dev/null", ":memory:"])
            .args(["-cmd", "SET errors_as_json=true", "-c", script])
            .output()
            .with_context(|| format!("starting {}", self.binary.display()))?;
        if out.status.success() {
            return Ok(None);
        }
        let said = String::from_utf8_lossy(&out.stderr);
        let error = said.find('{').and_then(|at| {
            serde_json::Deserializer::from_str(&said[at..])
                .into_iter::<EngineError>()
                .next()?
                .ok()
        });
        match error {
            Some(error) => Ok(Some(error)),
            None => bail!(
                "{} did not say why it stopped ({}): {}",
                self.binary.display(),
                out.status,
                said.trim()
            ),
        }
    }
}

impl DuckDb {
    /// The parser's error in `script`, if it has one, its position counted in `script`. DuckDB parses the
    /// whole of a `-c` script before it runs any of it: a script that does not parse fails on its parser's
    /// error, and one that does stops at its first statement, put there to fail - so nothing of the script
    /// runs (no COPY writes, no ATTACH opens).
    pub fn syntax_error(&self, script: &str) -> Result<Option<EngineError>> {
        let mark = format!("SELECT error('{PARSED_MARK}');\n");
        match self.attempt(&format!("{mark}{script}"))? {
            Some(mut e) if e.kind == "Parser" => {
                e.position = e
                    .position()
                    .and_then(|p| p.checked_sub(mark.chars().count()))
                    .map(|p| p.to_string());
                Ok(Some(e))
            }
            Some(e) if e.message == PARSED_MARK => Ok(None),
            said => bail!(
                "{} did not say whether it parses: {}",
                self.binary.display(),
                said.map_or_else(|| "it ran to its end".to_string(), |e| e.reason())
            ),
        }
    }
}

impl SqlParser for DuckDb {
    fn parse(&self, script: &str) -> Result<Parsed> {
        Ok(match self.syntax_error(script)? {
            Some(e) => Parsed::Fails(e.reason()),
            None => Parsed::Parses,
        })
    }
}

/// The DuckDB type a declared type is loaded as: the one owner of the mapping, for tables and for a named
/// statement's parameters.
pub fn duckdb_type(declared: &str) -> &'static str {
    match declared {
        "integer" => "BIGINT",
        "number" => "DOUBLE",
        "boolean" => "BOOLEAN",
        "date" => "DATE",
        "list" => "VARCHAR[]",
        _ => "VARCHAR",
    }
}

fn name(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn text(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The script that makes every declared table in the engine and fills it from its file. The files are read
/// from `dir`; the script names them `named_by/TABLE.json` - `dir` itself for the engine on this machine, a
/// path relative to a folder for one that reads them elsewhere (tad view).
pub fn load_script(dir: &Path, named_by: &Path, d: &Declaration) -> String {
    load_script_keyed(dir, named_by, d, false)
}

/// The script that makes every declared table in the engine, empty: what a statement is bound against
/// (tad check).
pub(crate) fn schema_script(d: &Declaration) -> String {
    d.tables
        .iter()
        .map(|(table, t)| create_table(table, t, false))
        .collect()
}

fn create_table(table: &str, t: &Table, keyed: bool) -> String {
    let mut columns: Vec<String> = t
        .fields
        .iter()
        .map(|f| format!("{} {}", name(&f.name), duckdb_type(&f.ty)))
        .collect();
    if keyed && !t.key.is_empty() {
        let key: Vec<String> = t.key.iter().map(|k| name(k)).collect();
        columns.push(format!("PRIMARY KEY ({})", key.join(", ")));
    }
    format!("CREATE TABLE {} ({});\n", name(table), columns.join(", "))
}

/// As [`load_script`]; with `keyed`, each table with a declared key carries it as its PRIMARY KEY, which
/// DuckDB enforces as the rows go in (tad export).
pub(crate) fn load_script_keyed(
    dir: &Path,
    named_by: &Path,
    d: &Declaration,
    keyed: bool,
) -> String {
    let mut s = String::new();
    for (table, t) in &d.tables {
        s.push_str(&create_table(table, t, keyed));
        let file = table_file(dir, table);
        if crate::rows::has_content(&file) {
            let spec: Vec<String> = t
                .fields
                .iter()
                .map(|f| format!("{}: {}", text(&f.name), text(duckdb_type(&f.ty))))
                .collect();
            s.push_str(&format!(
                "INSERT INTO {} SELECT * FROM read_json({}, format = 'newline_delimited', columns = {{{}}});\n",
                name(table),
                text(&table_file(named_by, table).to_string_lossy()),
                spec.join(", ")
            ));
        }
    }
    s
}

/// A whole number the engine gave back as a decimal (5.0) is written as it was (5).
fn settle_numbers(t: &Table, row: &mut Map<String, Value>) {
    for f in t.fields.iter().filter(|f| f.ty == "number") {
        if let Some(n) = row.get(&f.name).and_then(Value::as_f64) {
            if n.fract() == 0.0
                && n.abs() < 9.0e15
                && row.get(&f.name).is_some_and(|v| !v.is_i64() && !v.is_u64())
            {
                row.insert(f.name.clone(), Value::from(n as i64));
            }
        }
    }
}

fn canonical_text(t: &Table, rows: Vec<Map<String, Value>>, settle: bool) -> String {
    let mut out = String::new();
    for mut row in rows {
        if settle {
            settle_numbers(t, &mut row);
        }
        out.push_str(&canonical_line(t, &row));
        out.push('\n');
    }
    out
}

/// What a statement did: what the engine printed, and the tables it changed.
#[derive(Debug)]
pub struct Outcome {
    pub printed: String,
    pub changed: Vec<String>,
}

/// Runs one SQL statement over the declared tables in `dir`. A query changes nothing. A change comes
/// back in canonical form and is kept only if every row and rule still checks out; otherwise every
/// file is put back and the problems are named. A table that may carry fields the declaration does
/// not name cannot be changed this way: the engine would silently drop them.
pub fn sql(
    dir: &Path,
    d: &Declaration,
    statement: &str,
    engine: &dyn SqlEngine,
    format: &str,
) -> Result<Outcome> {
    run(dir, d, statement, engine, format, true)
}

/// Runs a query: as [`sql`], but a statement that would change any table changes nothing and is refused
/// - what writes is a record.
pub fn query(
    dir: &Path,
    d: &Declaration,
    statement: &str,
    engine: &dyn SqlEngine,
    format: &str,
) -> Result<Outcome> {
    run(dir, d, statement, engine, format, false)
}

fn run(
    dir: &Path,
    d: &Declaration,
    statement: &str,
    engine: &dyn SqlEngine,
    format: &str,
    may_change: bool,
) -> Result<Outcome> {
    let statement = statement.trim().trim_end_matches(';');
    if statement.is_empty() {
        bail!("give a SQL statement");
    }
    let scratch = CallFolder::new()?;
    let mut script = load_script(dir, dir, d);
    script.push_str(statement);
    // on a line of its own: a statement that ends in a comment would take the ';' into it
    script.push_str("\n;\n");
    for table in d.tables.keys() {
        script.push_str(&format!(
            "COPY {} TO {} (FORMAT json);\n",
            name(table),
            text(&table_file(scratch.path(), table).to_string_lossy())
        ));
    }
    let printed = engine.run(&script, format)?;
    keep(dir, d, scratch.path(), printed, may_change)
}

/// A folder of one call's own, where the engine copies the tables back to: two calls never share one, and
/// it is removed whenever the call ends - done, refused, failed or panicked.
struct CallFolder(PathBuf);

impl CallFolder {
    fn new() -> Result<CallFolder> {
        static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("tad-sql-{}-{call}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).with_context(|| format!("making {}", dir.display()))?;
        Ok(CallFolder(dir))
    }

    /// The folder itself.
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for CallFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn keep(
    dir: &Path,
    d: &Declaration,
    scratch: &Path,
    printed: String,
    may_change: bool,
) -> Result<Outcome> {
    let mut changes: Vec<(String, PathBuf, String, String)> = Vec::new();
    for (table, t) in &d.tables {
        let file = table_file(dir, table);
        // a table with no file is one with no rows, as one the engine gave back nothing of
        let before = Rows::read_or_empty(&file)?;
        let old = before.text().to_string();
        let back = Rows::read_or_empty(&table_file(scratch, table))?;
        let new = canonical_text(
            t,
            back.strict()
                .with_context(|| format!("{table}: what the engine gave back"))?,
            true,
        );
        let was = canonical_text(
            t,
            before
                .strict()
                .with_context(|| format!("{table}: its file"))?,
            false,
        );
        if new == was {
            continue;
        }
        if t.extra_fields {
            bail!("nothing changed - {table} may carry fields the declaration does not name, which SQL would drop: change it with tad set");
        }
        changes.push((table.clone(), file, old, new));
    }
    if !may_change && !changes.is_empty() {
        let names: Vec<&str> = changes.iter().map(|(t, ..)| t.as_str()).collect();
        bail!(
            "nothing changed - a query reads, and this one would change {}: what writes is a record ({}/)",
            names.join(", "),
            crate::base::RECORDS_DIR
        );
    }
    for (_, file, _, new) in &changes {
        write_whole(file, new).with_context(|| format!("writing {}", file.display()))?;
    }
    if !changes.is_empty() {
        let (_, problems) = check(dir, d)?;
        if !problems.is_empty() {
            for (_, file, old, _) in &changes {
                write_whole(file, old)?;
            }
            bail!(
                "nothing changed - this would break {} rule(s):\n{}",
                problems.len(),
                problems.join("\n")
            );
        }
    }
    Ok(Outcome {
        printed,
        changed: changes.into_iter().map(|(t, ..)| t).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A stand-in engine: it writes what each table "comes back as" where the script says to copy it.
    struct StandIn(HashMap<&'static str, &'static str>);

    impl SqlEngine for StandIn {
        fn run(&self, script: &str, _format: &str) -> Result<String> {
            for l in script.lines().filter(|l| l.starts_with("COPY ")) {
                let table = l.split('"').nth(1).context("a table")?;
                let path = l.split('\'').nth(1).context("a path")?;
                std::fs::write(path, self.0.get(table).copied().unwrap_or(""))?;
            }
            Ok("printed\n".into())
        }
    }

    fn data() -> (PathBuf, Declaration) {
        let d: Declaration = toml::from_str(
            r#"
[tables.items]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "status", type = "string", enum = ["open", "done"] }, { name = "size", type = "number" }, { name = "when", type = "date" }]
[tables.notes]
key = ["id"]
extra_fields = true
fields = [{ name = "id", type = "string", required = true }, { name = "text", type = "string" }]
"#,
        )
        .unwrap();
        let dir =
            std::env::temp_dir().join(format!("tad-sql-test-{}-{}", std::process::id(), unique()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("items.json"),
            "{\"id\":\"a\",\"status\":\"open\",\"size\":5,\"when\":\"2026-11-12\"}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("notes.json"),
            "{\"text\": \"kept as written\", \"id\": \"n\", \"mine\": 1}\n",
        )
        .unwrap();
        (dir, d)
    }

    /// A number no other call in this process gets: a test's folder of its own. The clock's nanoseconds
    /// were not - tests run in parallel read the same one, shared a folder, and wrote over each other's
    /// rows (6 failures in 200 runs, 2026-12-11).
    fn unique() -> u64 {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    #[test]
    fn the_script_makes_and_fills_the_declared_tables() {
        let (dir, d) = data();
        let s = load_script(&dir, &dir, &d);
        assert!(s.contains("CREATE TABLE \"items\" (\"id\" VARCHAR, \"status\" VARCHAR, \"size\" DOUBLE, \"when\" DATE);"), "{s}");
        assert!(s.contains("columns = {'id': 'VARCHAR', 'status': 'VARCHAR', 'size': 'DOUBLE', 'when': 'DATE'}"), "{s}");
    }

    #[test]
    fn the_script_can_name_its_files_otherwise_than_it_reads_them() {
        let (dir, d) = data();
        let s = load_script(&dir, Path::new("data"), &d);
        assert!(s.contains("read_json('data/items.json', format"), "{s}");
        assert!(!s.contains(&*dir.to_string_lossy()), "{s}");
    }

    #[test]
    fn a_query_changes_nothing_even_where_a_file_is_not_canonical() {
        let (dir, d) = data();
        let same = StandIn(
            [
                (
                    "items",
                    "{\"id\":\"a\",\"status\":\"open\",\"size\":5.0,\"when\":\"2026-11-12\"}\n",
                ),
                ("notes", "{\"id\":\"n\",\"text\":\"kept as written\"}\n"),
            ]
            .into(),
        );
        let before = std::fs::read_to_string(dir.join("notes.json")).unwrap();
        let o = sql(&dir, &d, "SELECT 1", &same, "csv").unwrap();
        assert!(o.changed.is_empty() && o.printed == "printed\n");
        assert_eq!(
            std::fs::read_to_string(dir.join("notes.json")).unwrap(),
            before,
            "a file with fields of its own is left exactly as it was"
        );
        assert!(
            std::fs::read_to_string(dir.join("items.json"))
                .unwrap()
                .contains("\"size\":5,"),
            "5.0 back from the engine is still 5"
        );
    }

    #[test]
    fn a_change_is_kept_only_if_every_rule_still_holds() {
        let (dir, d) = data();
        let good = StandIn(
            [
                (
                    "items",
                    "{\"id\":\"a\",\"status\":\"done\",\"size\":5.0,\"when\":\"2026-11-12\"}\n",
                ),
                ("notes", "{\"id\":\"n\",\"text\":\"kept as written\"}\n"),
            ]
            .into(),
        );
        assert_eq!(
            sql(&dir, &d, "UPDATE items SET status = 'done'", &good, "csv")
                .unwrap()
                .changed,
            vec!["items"]
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("items.json")).unwrap(),
            "{\"id\":\"a\",\"status\":\"done\",\"size\":5,\"when\":\"2026-11-12\"}\n"
        );
        let bad = StandIn(
            [
                (
                    "items",
                    "{\"id\":\"a\",\"status\":\"maybe\",\"size\":5.0,\"when\":\"2026-11-12\"}\n",
                ),
                ("notes", "{\"id\":\"n\",\"text\":\"kept as written\"}\n"),
            ]
            .into(),
        );
        let e = sql(&dir, &d, "UPDATE items SET status = 'maybe'", &bad, "csv")
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("nothing changed") && e.contains("'maybe' is not one of"),
            "{e}"
        );
        assert!(
            std::fs::read_to_string(dir.join("items.json"))
                .unwrap()
                .contains("\"done\""),
            "a refused change leaves the file as it was"
        );
    }

    #[test]
    fn a_query_that_would_change_a_table_changes_nothing() {
        let (dir, d) = data();
        let writes = StandIn(
            [
                (
                    "items",
                    "{\"id\":\"a\",\"status\":\"done\",\"size\":5.0,\"when\":\"2026-11-12\"}\n",
                ),
                ("notes", "{\"id\":\"n\",\"text\":\"kept as written\"}\n"),
            ]
            .into(),
        );
        let e = query(&dir, &d, "UPDATE items SET status = 'done'", &writes, "csv")
            .unwrap_err()
            .to_string();
        assert!(e.contains("a query reads") && e.contains("items"), "{e}");
        assert!(
            std::fs::read_to_string(dir.join("items.json"))
                .unwrap()
                .contains("\"open\""),
            "nothing was written"
        );
    }

    #[test]
    fn a_table_with_fields_of_its_own_cannot_be_changed_through_sql() {
        let (dir, d) = data();
        let lossy = StandIn(
            [
                (
                    "items",
                    "{\"id\":\"a\",\"status\":\"open\",\"size\":5.0,\"when\":\"2026-11-12\"}\n",
                ),
                ("notes", "{\"id\":\"n\",\"text\":\"changed\"}\n"),
            ]
            .into(),
        );
        let e = sql(&dir, &d, "UPDATE notes SET text = 'changed'", &lossy, "csv")
            .unwrap_err()
            .to_string();
        assert!(e.contains("SQL would drop") && e.contains("tad set"), "{e}");
        assert!(
            std::fs::read_to_string(dir.join("notes.json"))
                .unwrap()
                .contains("\"mine\": 1"),
            "nothing was written"
        );
    }

    /// A table's file that is not text was read as empty, so that any change the engine gave back was "new"
    /// and was written over it (2026-12-20): it is an error now, and the file is left as it was.
    #[test]
    fn a_table_file_that_cannot_be_read_is_an_error_and_never_written_over() {
        let (dir, d) = data();
        let not_text: &[u8] = b"{\"id\":\"a\",\"status\":\"open\"}\n\xff\xfe\n";
        std::fs::write(dir.join("items.json"), not_text).unwrap();
        let engine = StandIn(
            [
                (
                    "items",
                    "{\"id\":\"b\",\"status\":\"open\",\"size\":1,\"when\":\"2026-11-12\"}\n",
                ),
                ("notes", "{\"id\":\"n\",\"text\":\"kept as written\"}\n"),
            ]
            .into(),
        );
        let e = format!(
            "{:#}",
            sql(&dir, &d, "INSERT INTO items VALUES (1)", &engine, "csv").unwrap_err()
        );
        assert!(e.contains("items.json") && e.contains("valid UTF-8"), "{e}");
        assert_eq!(std::fs::read(dir.join("items.json")).unwrap(), not_text);
    }

    /// An engine's copy or a table's file with a line that is no row is named by its number.
    #[test]
    fn a_line_that_is_no_row_is_named_by_its_number() {
        let (dir, d) = data();
        let back = StandIn(
            [
                ("items", "{\"id\":\"a\"}\nnot json\n"),
                ("notes", "{\"id\":\"n\",\"text\":\"kept as written\"}\n"),
            ]
            .into(),
        );
        let e = format!("{:#}", sql(&dir, &d, "SELECT 1", &back, "csv").unwrap_err());
        assert_eq!(
            e,
            "items: what the engine gave back: line 2: not a JSON object"
        );
        std::fs::write(dir.join("items.json"), "{\"id\":\"a\"}\n[1]\n").unwrap();
        let same = StandIn([("items", "{\"id\":\"a\"}\n")].into());
        let e = format!("{:#}", sql(&dir, &d, "SELECT 1", &same, "csv").unwrap_err());
        assert_eq!(e, "items: its file: line 2: not a JSON object");
    }

    #[test]
    fn the_pinned_engine_is_named_by_fingerprint() {
        assert!(DUCKDB_ARCHIVES
            .iter()
            .all(|(_, _, f)| f.len() == 64 && f.chars().all(|c| c.is_ascii_hexdigit())));
        assert!(engine_path(None).ends_with(format!("duckdb-{DUCKDB_VERSION}/duckdb")));
        assert_eq!(
            engine_path(Some(Path::new("/h"))),
            Path::new("/h")
                .join(format!("duckdb-{DUCKDB_VERSION}"))
                .join("duckdb")
        );
    }

    /// What a run leaves behind, whichever way it ends: the folder of its own, where the engine is told to
    /// copy the tables, is gone. The engine here notes that folder, then ends as it is told to.
    struct Ends {
        how: Ending,
        folder: std::cell::RefCell<Option<PathBuf>>,
    }

    enum Ending {
        Fails,
        Panics,
        /// Gives every table back empty: the rows that were there are changes, which a query refuses.
        GivesBackNothing,
        /// Gives every table back as the file in this folder has it: nothing changes, and the run is done.
        GivesBackAsItWas(PathBuf),
    }

    impl SqlEngine for Ends {
        fn run(&self, script: &str, _format: &str) -> Result<String> {
            let copies: Vec<&str> = script.lines().filter(|l| l.starts_with("COPY ")).collect();
            let first = copies.first().context("a copy")?;
            let path = Path::new(first.split('\'').nth(1).context("a path")?);
            let folder = path.parent().context("a folder")?;
            assert!(folder.is_dir(), "the run's folder is there while it runs");
            *self.folder.borrow_mut() = Some(folder.to_path_buf());
            match &self.how {
                Ending::Fails => bail!("the engine said no"),
                Ending::Panics => panic!("the engine fell over"),
                Ending::GivesBackNothing => Ok(String::new()),
                Ending::GivesBackAsItWas(from) => {
                    for copy in copies {
                        let table = copy.split('"').nth(1).context("a table")?;
                        let to = copy.split('\'').nth(1).context("a path")?;
                        std::fs::copy(table_file(from, table), to)?;
                    }
                    Ok("printed\n".into())
                }
            }
        }
    }

    #[test]
    fn a_run_that_completes_leaves_no_folder_behind() {
        let (dir, d) = data();
        let engine = Ends {
            how: Ending::GivesBackAsItWas(dir.clone()),
            folder: Default::default(),
        };
        let o = query(&dir, &d, "SELECT 1", &engine, "csv").unwrap();
        assert_eq!(o.printed, "printed\n");
        let folder = engine.folder.take().expect("the engine ran");
        assert!(!folder.exists(), "{} was left behind", folder.display());
    }

    #[test]
    fn a_run_that_fails_leaves_no_folder_behind() {
        let (dir, d) = data();
        for how in [Ending::Fails, Ending::GivesBackNothing] {
            let engine = Ends {
                how,
                folder: Default::default(),
            };
            assert!(query(&dir, &d, "SELECT 1", &engine, "csv").is_err());
            let folder = engine.folder.take().expect("the engine ran");
            assert!(!folder.exists(), "{} was left behind", folder.display());
        }
    }

    #[test]
    fn a_run_that_panics_leaves_no_folder_behind() {
        let (dir, d) = data();
        let engine = Ends {
            how: Ending::Panics,
            folder: Default::default(),
        };
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = query(&dir, &d, "SELECT 1", &engine, "csv");
        }));
        assert!(ended.is_err(), "the engine panicked");
        let folder = engine.folder.take().expect("the engine ran");
        assert!(!folder.exists(), "{} was left behind", folder.display());
    }

    /// The parse check on the pinned DuckDB (land-check installs it): what parses, what does not, and that
    /// nothing of a script runs - checked by files a statement or a dot-command would write. Cases from the
    /// review of the branch (2026-12-12), each run by hand first on DuckDB 1.5.5.
    #[test]
    fn the_parse_check_runs_nothing_and_tells_what_parses() {
        let Ok(duckdb) = DuckDb::find() else {
            eprintln!("skipped: no DuckDB (run tad engine)");
            return;
        };
        let d = std::env::temp_dir().join(format!("tad-parse-{}", unique()));
        std::fs::create_dir_all(&d).unwrap();
        let copied = d.join("copied.csv");
        let shell = d.join("shell");
        let parses = |s: &str| duckdb.parse(s).unwrap() == Parsed::Parses;

        assert!(parses(&format!(
            "COPY (SELECT 1) TO '{}';\nATTACH '{}' AS x;",
            copied.display(),
            d.join("attached.duckdb").display()
        )));
        assert!(!copied.exists() && !d.join("attached.duckdb").exists());
        assert!(!parses(&format!(
            ".shell touch {}\nSELECT 1;",
            shell.display()
        )));
        assert!(!shell.exists());

        assert!(parses(&format!("SELECT '{PARSED_MARK}';")));
        assert!(parses("SELECT 1; -- a comment with no newline"));
        assert!(parses("SELECT 'x'\n  'y';"));
        for broken in [
            "SELECT 'x' 'y';",
            "SELECT 'open",
            "SELECT 1 /* open",
            "SELECT $$ x",
        ] {
            assert!(
                matches!(duckdb.parse(broken).unwrap(), Parsed::Fails(said) if said.starts_with("Parser Error")),
                "{broken}"
            );
        }
        // not a parser's error, so not known: never taken for parsing
        assert!(duckdb.parse("SELECT $1, $a;").is_err());
        assert!(duckdb.parse(&"-".repeat(ARGUMENT_LIMIT + 1)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
