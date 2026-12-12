//! Asking the data in SQL: the third way into a tad dataset, beside its files and text tools. The
//! declared tables are loaded into a SQL engine, the statement runs, and the tables come back through
//! tad's canonical form and checks - a query changes nothing; a change is kept only if every rule
//! still holds. The engine is whatever answers `SqlEngine`: today DuckDB's standalone binary.
use crate::{canonical_line, check, Declaration, Table};
use anyhow::{bail, Context, Result};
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

/// Where tad keeps what it installs for itself: `tad_home` (the contract's TAD_HOME), else the user's data
/// folder - the platform's XDG_DATA_HOME and HOME, which no contract declares as its own.
pub(crate) fn home(tad_home: Option<&Path>) -> PathBuf {
    if let Some(h) = tad_home {
        return h.to_path_buf();
    }
    if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()) {
        return PathBuf::from(x).join("tad");
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share/tad")
}

/// Where tad's own DuckDB lives once installed, under `tad_home` (see [`home`]).
pub fn engine_path(tad_home: Option<&Path>) -> PathBuf {
    home(tad_home)
        .join(format!("duckdb-{DUCKDB_VERSION}"))
        .join("duckdb")
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn sha256_of(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(hex(Sha256::digest(
        std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
    )
    .as_slice()))
}

/// The file beside the installed binary that holds the binary's own SHA-256, written when it was
/// installed: what tells a whole install from a partial one.
fn binary_fingerprint_path(binary: &Path) -> PathBuf {
    binary.with_extension("sha256")
}

/// Whether `binary` is a whole install: it is there, and its SHA-256 is the one written beside it
/// when it was installed.
pub(crate) fn installed(binary: &Path) -> bool {
    let Ok(written) = std::fs::read_to_string(binary_fingerprint_path(binary)) else {
        return false;
    };
    sha256_of(binary).is_ok_and(|got| got == written.trim())
}

/// A folder of one run's own beside tad's DuckDB, removed when the run is done with it - so that
/// runs installing at once never write the same file (backlog engine-install-race).
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(beside: &Path) -> Result<Scratch> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = beside.join(format!(".install-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).with_context(|| format!("making {}", dir.display()))?;
        Ok(Scratch(dir))
    }

    /// A path of `name` in the folder.
    pub(crate) fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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
    let archive = scratch.0.join("duckdb.zip");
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
            &scratch.0.to_string_lossy(),
        ],
    )?;
    let unpacked = scratch.0.join("duckdb");
    if !unpacked.is_file() {
        bail!("the archive held no duckdb");
    }
    place(&scratch, &unpacked, &path)?;
    Ok(path)
}

/// Runs a program that installing `what` needs, and fails when it cannot be started or fails.
fn run_program(what: &str, program: &str, args: &[&str]) -> Result<()> {
    let ok = std::process::Command::new(program)
        .args(args)
        .status()
        .with_context(|| format!("{program} is needed to install {what}"))?
        .success();
    if !ok {
        bail!("{program} failed");
    }
    Ok(())
}

/// Downloads `url` to `to` with curl and checks its SHA-256 against the pinned `fingerprint`: what is
/// downloaded and does not match is never used (shared by every binary tad installs for itself).
pub(crate) fn download(what: &str, url: &str, to: &Path, fingerprint: &str) -> Result<()> {
    // a stalled network fails (after 30 s to connect, 10 minutes in all) rather than hangs
    run_program(
        what,
        "curl",
        &[
            "-fsSL",
            "--connect-timeout",
            "30",
            "--max-time",
            "600",
            "-o",
            &to.to_string_lossy(),
            url,
        ],
    )?;
    if sha256_of(to)? != fingerprint {
        bail!("{what}'s download does not match its pinned fingerprint - nothing installed");
    }
    Ok(())
}

/// Makes `unpacked` (in the run's `scratch`) executable and renames it into place at `path`, with its
/// fingerprint beside it - the binary first, the fingerprint after: a run that reads between the two sees
/// no whole install and installs again, never trusts a half one.
pub(crate) fn place(scratch: &Scratch, unpacked: &Path, path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(unpacked, std::fs::Permissions::from_mode(0o755))?;
    }
    let written = scratch.0.join("fingerprint.sha256");
    std::fs::write(&written, sha256_of(unpacked)?)?;
    std::fs::rename(unpacked, path).with_context(|| format!("placing {}", path.display()))?;
    std::fs::rename(&written, binary_fingerprint_path(path))?;
    Ok(())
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

/// The largest script the parse check passes on DuckDB's command line, under Linux's 128 KiB for one
/// argument, with room for the mark.
const PARSE_LIMIT: usize = 120 * 1024;

impl SqlParser for DuckDb {
    /// DuckDB parses the whole of a `-c` script before it runs any of it: a script that does not parse fails
    /// on its parser's error, and one that does stops at its first statement, put there to fail - so nothing
    /// of the script runs (no COPY writes, no ATTACH opens). An empty in-memory database, and no init file.
    fn parse(&self, script: &str) -> Result<Parsed> {
        // a -c script is one argument, and Linux takes at most 128 KiB in one (MAX_ARG_STRLEN); stdin is no
        // way round it, as the CLI runs dot-commands it reads there
        if script.len() > PARSE_LIMIT {
            bail!(
                "it is {} KiB, and DuckDB's parse check takes at most {} KiB on its command line",
                script.len() / 1024,
                PARSE_LIMIT / 1024
            );
        }
        if script.contains('\0') {
            bail!("it holds a NUL byte, which no command line can carry");
        }
        let out = std::process::Command::new(&self.binary)
            .args(["-bail", "-init", "/dev/null", ":memory:", "-c"])
            .arg(format!("SELECT error('{PARSED_MARK}');\n{script}"))
            .output()
            .with_context(|| format!("starting {}", self.binary.display()))?;
        let said = String::from_utf8_lossy(&out.stderr);
        // the parser's error first: its context may quote the line that holds the mark
        if let Some(at) = said.find("Parser Error") {
            // its first line, cut short: it quotes the token it stopped at, which may be a long string
            let first: String = said[at..]
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(200)
                .collect();
            return Ok(Parsed::Fails(first));
        }
        if said.contains(PARSED_MARK) {
            return Ok(Parsed::Parses);
        }
        bail!(
            "{} did not say whether it parses ({}): {}",
            self.binary.display(),
            out.status,
            said.trim()
        )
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
        let mut columns: Vec<String> = t
            .fields
            .iter()
            .map(|f| format!("{} {}", name(&f.name), duckdb_type(&f.ty)))
            .collect();
        if keyed && !t.key.is_empty() {
            let key: Vec<String> = t.key.iter().map(|k| name(k)).collect();
            columns.push(format!("PRIMARY KEY ({})", key.join(", ")));
        }
        s.push_str(&format!(
            "CREATE TABLE {} ({});\n",
            name(table),
            columns.join(", ")
        ));
        let file = dir.join(format!("{table}.json"));
        if std::fs::metadata(&file)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
        {
            let spec: Vec<String> = t
                .fields
                .iter()
                .map(|f| format!("{}: {}", text(&f.name), text(duckdb_type(&f.ty))))
                .collect();
            s.push_str(&format!(
                "INSERT INTO {} SELECT * FROM read_json({}, format = 'newline_delimited', columns = {{{}}});\n",
                name(table),
                text(&named_by.join(format!("{table}.json")).to_string_lossy()),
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

fn canonical_text(t: &Table, text: &str, settle: bool) -> Result<String> {
    let mut out = String::new();
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        let Value::Object(mut row) =
            serde_json::from_str::<Value>(l).context("a line is not a JSON object")?
        else {
            bail!("a line is not a JSON object");
        };
        if settle {
            settle_numbers(t, &mut row);
        }
        out.push_str(&canonical_line(t, &row));
        out.push('\n');
    }
    Ok(out)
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
    // a scratch folder of this call's own: two calls never share one
    static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let scratch = std::env::temp_dir().join(format!("tad-sql-{}-{call}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch)?;
    let mut script = load_script(dir, dir, d);
    script.push_str(statement);
    script.push_str(";\n");
    for table in d.tables.keys() {
        script.push_str(&format!(
            "COPY {} TO {} (FORMAT json);\n",
            name(table),
            text(&scratch.join(format!("{table}.json")).to_string_lossy())
        ));
    }
    let printed = engine.run(&script, format);
    let result = printed.and_then(|printed| keep(dir, d, &scratch, printed, may_change));
    let _ = std::fs::remove_dir_all(&scratch);
    result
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
        let file = dir.join(format!("{table}.json"));
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let back =
            std::fs::read_to_string(scratch.join(format!("{table}.json"))).unwrap_or_default();
        let new = canonical_text(t, &back, true)
            .with_context(|| format!("{table}: what the engine gave back"))?;
        let was = canonical_text(t, &old, false).with_context(|| format!("{table}: its file"))?;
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
            "nothing changed - a query reads, and this one would change {}: what writes is a record (records/)",
            names.join(", ")
        );
    }
    for (_, file, _, new) in &changes {
        std::fs::write(file, new).with_context(|| format!("writing {}", file.display()))?;
    }
    if !changes.is_empty() {
        let (_, problems) = check(dir, d)?;
        if !problems.is_empty() {
            for (_, file, old, _) in &changes {
                std::fs::write(file, old)?;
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

    #[test]
    fn the_pinned_engine_is_named_by_fingerprint() {
        assert!(DUCKDB_ARCHIVES
            .iter()
            .all(|(_, _, f)| f.len() == 64 && f.chars().all(|c| c.is_ascii_hexdigit())));
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
        assert!(engine_path(None).ends_with(format!("duckdb-{DUCKDB_VERSION}/duckdb")));
        assert_eq!(
            engine_path(Some(Path::new("/h"))),
            Path::new("/h")
                .join(format!("duckdb-{DUCKDB_VERSION}"))
                .join("duckdb")
        );
    }

    /// A whole install is a binary whose SHA-256 is the one written beside it; one cut short, or with no
    /// fingerprint written, is not, and is installed again (backlog engine-install-race).
    #[test]
    fn only_a_binary_with_its_fingerprint_beside_it_is_installed() {
        let d = std::env::temp_dir().join(format!("tad-installed-{}", unique()));
        std::fs::create_dir_all(&d).unwrap();
        let binary = d.join("duckdb");
        assert!(!installed(&binary));
        std::fs::write(&binary, b"a whole binary").unwrap();
        assert!(!installed(&binary));
        std::fs::write(
            binary_fingerprint_path(&binary),
            sha256_of(&binary).unwrap(),
        )
        .unwrap();
        assert!(installed(&binary));
        std::fs::write(&binary, b"a whole bin").unwrap();
        assert!(!installed(&binary));
        std::fs::remove_dir_all(&d).unwrap();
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
        assert!(duckdb.parse(&"-".repeat(PARSE_LIMIT + 1)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
