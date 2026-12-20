//! The web viewer (research tad-web-viewer, decision 2026-12-11-tad-view-in-the-browser): `tad view build
//! DIR` writes a plain static folder that any static host serves and the reader's browser asks with
//! DuckDB-Wasm - the base's tables as they are in git (`data/TABLE.json`, byte for byte), a manifest tad
//! makes here from the declaration (`tad-view.json`), and the viewer itself (`index.html`, `view.js`),
//! kept in the binary. The page re-derives nothing: the script that fills the tables, the types, the
//! links between tables, the named queries and how each parameter is given are all said by the manifest.
use crate::base::{self, Base};
use crate::rows::Rows;
use crate::sql::{duckdb_type, load_script, DUCKDB_WASM_VERSION};
use crate::statements::{self, Kind, Param, Statement, Type};
use crate::whole::write_whole;
use crate::{name_field, Declaration, Reference};
use anyhow::{bail, Context, Result};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

pub mod engine;
pub mod serve;

/// Where the built folder keeps the tables' files, and what the load script and the manifest name them by.
/// This is the layout of the built folder, which the page reads - not the base's (`base::DATA_DIR`): the two
/// are the same word today and are meant to move apart, so neither stands for the other. Only the name of
/// each table's file is the base's own (`base::table_file_name`): the files are copied as they are.
const BUILT_DATA_FOLDER: &str = "data";
/// The manifest's name in the folder, and its schema's under schema/ at the repository's root.
const MANIFEST_FILE: &str = "tad-view.json";
pub const MANIFEST_SCHEMA_FILE: &str = "tad-view.schema.json";

const INDEX_HTML: &str = include_str!("view/index.html");
const VIEW_JS: &str = include_str!("view/view.js");

/// The gate of free SQL (decision 2026-12-11-tad-view-read-only-sql): the engine's own parser, asked
/// whether the text is one statement it can serialize - which it does for what only reads, and answers
/// "not implemented" for every write, EXPLAIN ANALYZE and the like. Nothing is read from the text by hand.
const READ_ONLY_SQL: &str = "SELECT coalesce(json_extract_string(j, '$.error') = 'false' AND json_array_length(json_extract(j, '$.statements')) = 1, false) AS ok, \
CASE WHEN json_extract_string(j, '$.error') = 'false' THEN CASE WHEN json_array_length(json_extract(j, '$.statements')) = 1 THEN NULL ELSE 'give one statement' END \
ELSE coalesce(json_extract_string(j, '$.error_message'), 'the statement is not one that only reads') END AS why \
FROM (SELECT json_serialize_sql(CAST(? AS VARCHAR)) AS j)";

/// A table's file in the built folder, relative to it.
fn built_table_file(table: &str) -> String {
    format!("{BUILT_DATA_FOLDER}/{}", base::table_file_name(table))
}

/// The schema of the manifest at tad's release `version`: raw GitHub at its tag, the first line of the file
/// (the canon's practice schema-from-the-types).
pub fn manifest_schema_url(version: &str) -> String {
    schema_from_types::raw_url(
        env!("CARGO_PKG_REPOSITORY"),
        &format!("tad-v{version}"),
        &format!("schema/{MANIFEST_SCHEMA_FILE}"),
    )
}

/// What the viewer page reads: everything about the base it shows, made from the declaration.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Manifest {
    /// The base's title (the declaration's [site] title), when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub engine: Engine,
    /// The SQL that makes every table in the engine and fills it from `data/TABLE.json`: the script
    /// `tad sql` runs, with paths relative to the folder.
    pub load: String,
    /// The gate free SQL passes: a query with one `?`, the statement as text, giving one row `ok, why` -
    /// whether the engine reads it as exactly one statement that only reads (a SELECT, WITH, FROM, VALUES,
    /// DESCRIBE or SHOW), and where it does not, why. The page runs nothing that is not `ok`.
    pub read_only: String,
    /// The tables, the about table first where there is one, then by name.
    pub tables: Vec<TableView>,
    /// The declared links between tables: `field` is `table.field`, and names a row of one of `to`.
    pub references: Vec<Reference>,
    /// The named queries (queries/NAME.sql), by name.
    pub queries: BTreeMap<String, QueryView>,
}

/// The engine the page loads: DuckDB-Wasm at an exact version.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Engine {
    pub package: String,
    pub version: String,
    /// The ES module to import: its address as the CDN serves the package bundled, or, where the folder
    /// holds the engine (`local`), its path in the folder.
    pub module: String,
    /// Where the folder holds the engine's files (`tad view build --engine local`), paths relative to it.
    /// Absent, the page takes the bundles from the CDN, and the json extension from DuckDB's repository.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<engine::Local>,
}

/// Where the page's engine comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineSource {
    /// jsDelivr's DuckDB-Wasm, and the json extension from extensions.duckdb.org: nothing is kept in the
    /// folder (about 7 MB for a reader the first time).
    Cdn,
    /// The engine installed at this folder (see [`engine::install`]), copied into the one built.
    Local(PathBuf),
}

/// What `--engine` names: parsed once, at the edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EngineChoice {
    #[default]
    Cdn,
    Local,
}

impl EngineChoice {
    /// The choice the person made (`cdn`, `local`, or none: the CDN).
    pub fn parse(given: Option<&str>) -> Result<EngineChoice> {
        match given {
            None | Some("" | "cdn") => Ok(EngineChoice::Cdn),
            Some("local") => Ok(EngineChoice::Local),
            Some(other) => bail!("--engine is cdn or local, not {other}"),
        }
    }

    /// The source it names: `local` installs the engine in tad's own folder where it is not there yet.
    pub fn source(self, tad_home: Option<&Path>) -> Result<EngineSource> {
        match self {
            EngineChoice::Cdn => Ok(EngineSource::Cdn),
            EngineChoice::Local => Ok(EngineSource::Local(engine::install(tad_home)?)),
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TableView {
    pub name: String,
    /// The declared key: the fields whose values name a row.
    pub key: Vec<String>,
    /// The field a reference names a row by: the key when it is one field, else `id`.
    pub name_field: String,
    /// Its file in the folder, as the load script names it.
    pub file: String,
    /// How many rows its file holds.
    pub rows: usize,
    pub fields: Vec<FieldView>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FieldView {
    pub name: String,
    /// The declared type: string, integer, number, boolean, date or list.
    #[serde(rename = "type")]
    pub ty: String,
    /// The DuckDB type it is loaded as.
    pub sql_type: String,
    pub required: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct QueryView {
    /// What it does: the first paragraph of its header.
    pub about: String,
    pub params: Vec<ParamView>,
    /// The statement with each `$NAME` written as `getvariable('NAME')`.
    pub sql: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ParamView {
    /// As the header names it.
    pub name: String,
    /// The engine variable the statement reads it from (`run-at` is `run_at`).
    pub variable: String,
    /// Its DuckDB type.
    #[serde(rename = "type")]
    pub ty: String,
    pub required: bool,
    pub about: String,
    /// The default as the header writes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// How the text the reader gave becomes the variable's value: an expression with one `?`, run as
    /// `SET VARIABLE variable = <this>` prepared, so no literal is written by the page.
    pub from_text: String,
    /// What the variable is when the reader gave nothing: an expression; absent where a value is required.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when_empty: Option<String>,
}

/// An expression with one `?` that turns the text a person typed into a value of the parameter's type.
fn from_text(ty: Type) -> &'static str {
    match ty {
        Type::String => "CAST(? AS VARCHAR)",
        Type::Integer => "CAST(? AS BIGINT)",
        Type::Number => "CAST(? AS DOUBLE)",
        Type::Date => "CAST(? AS DATE)",
        Type::Boolean => "(SELECT CASE v WHEN 'true' THEN TRUE WHEN 'yes' THEN TRUE WHEN '1' THEN TRUE WHEN 'false' THEN FALSE WHEN 'no' THEN FALSE WHEN '0' THEN FALSE ELSE error('is not true or false') END FROM (SELECT lower(trim(?)) AS v))",
        Type::List => "[trim(x) for x in string_split(?, ',') if trim(x) <> '']::VARCHAR[]",
    }
}

/// What a parameter is when nothing is given, as a statement run by `tad query` would take it.
fn when_empty(p: &Param) -> Result<Option<String>> {
    Ok(match (&p.default, p.required) {
        (Some(d), _) if p.ty == Type::Date && d == "today" => Some("current_date".to_string()),
        (Some(d), _) => Some(statements::literal(p.ty, d)?),
        (None, false) => Some("NULL".to_string()),
        (None, true) => None,
    })
}

fn param_view(p: &Param) -> Result<ParamView> {
    Ok(ParamView {
        name: p.name.clone(),
        variable: p.key(),
        ty: duckdb_type(p.ty.name()).to_string(),
        required: p.required,
        about: p.summary.clone(),
        default: p.default.clone(),
        from_text: from_text(p.ty).to_string(),
        when_empty: when_empty(p).with_context(|| format!("--{}", p.name))?,
    })
}

fn query_view(s: &Statement) -> Result<QueryView> {
    Ok(QueryView {
        about: s.about.clone(),
        params: s.params.iter().map(param_view).collect::<Result<_>>()?,
        sql: s.with_variables()?,
    })
}

/// The rows a table's file holds: its non-blank lines, as the engine reads them; none where there is no
/// file, or none that can be read.
fn rows_in(file: &Path) -> usize {
    Rows::readable(file).map_or(0, |rows| rows.len())
}

/// The manifest of `base`, declared by `d`.
pub fn manifest(base: &Base, d: &Declaration, engine: &EngineSource) -> Result<Manifest> {
    let mut views: Vec<TableView> = d
        .tables
        .iter()
        .map(|(name, t)| TableView {
            name: name.clone(),
            key: t.key.clone(),
            name_field: name_field(&d.tables, name).to_string(),
            file: built_table_file(name),
            rows: rows_in(&base.table_file(name)),
            fields: t
                .fields
                .iter()
                .map(|f| FieldView {
                    name: f.name.clone(),
                    ty: f.ty.clone(),
                    sql_type: duckdb_type(&f.ty).to_string(),
                    required: f.required,
                })
                .collect(),
        })
        .collect();
    // stable: the about table, where there is one, ahead of the rest, which stay by name
    views.sort_by_key(|t| t.name != "about");
    let mut queries = BTreeMap::new();
    for name in statements::names_in(base, Kind::Query) {
        let s = statements::load_in(base, Kind::Query, &name)?;
        queries.insert(
            name.clone(),
            query_view(&s).with_context(|| format!("query {name}"))?,
        );
    }
    Ok(Manifest {
        title: d.site.as_ref().and_then(|s| s.title.clone()),
        engine: Engine {
            package: "@duckdb/duckdb-wasm".into(),
            version: DUCKDB_WASM_VERSION.into(),
            module: match engine {
                EngineSource::Cdn => format!(
                    "https://cdn.jsdelivr.net/npm/@duckdb/duckdb-wasm@{DUCKDB_WASM_VERSION}/+esm"
                ),
                EngineSource::Local(_) => engine::module(),
            },
            local: matches!(engine, EngineSource::Local(_)).then(engine::local),
        },
        load: load_script(base.data_dir(), Path::new(BUILT_DATA_FOLDER), d),
        read_only: READ_ONLY_SQL.to_string(),
        tables: views,
        references: d.rules.references.clone(),
        queries,
    })
}

/// The manifest as it is written: pretty JSON naming its schema on its first line, ending in a newline.
fn manifest_text(m: &Manifest, version: &str) -> Result<String> {
    let json = serde_json::to_string_pretty(m)? + "\n";
    schema_from_types::named(
        schema_from_types::Format::Json,
        &json,
        &manifest_schema_url(version),
    )
    .context("naming the manifest's schema")
}

/// Writes a file only where it differs from what is there; whether it did.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool> {
    if std::fs::read(path).is_ok_and(|now| now == bytes) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    }
    write_whole(path, bytes).with_context(|| format!("writing {}", path.display()))?;
    Ok(true)
}

/// What a build did to the folder.
#[derive(Debug, Default)]
pub struct Built {
    pub tables: usize,
    pub queries: usize,
    /// The files it wrote (a file already as it should be is not written again) and the stale ones it removed.
    pub written: Vec<String>,
    pub removed: Vec<String>,
}

impl Built {
    /// One line for the person who ran the build.
    pub fn said(&self, out: &Path) -> String {
        let did = if self.written.is_empty() && self.removed.is_empty() {
            "nothing changed".to_string()
        } else {
            let mut s = format!("{} files written", self.written.len());
            if !self.removed.is_empty() {
                s.push_str(&format!(", removed {}", self.removed.join(", ")));
            }
            s
        };
        format!(
            "{}: {} tables, {} queries; {did}",
            out.display(),
            self.tables,
            self.queries
        )
    }
}

/// A path as the file system has it: the longest part that exists resolved (links and `..` included), what
/// does not exist yet following as written.
fn resolved(path: &Path) -> Result<PathBuf> {
    let mut at =
        std::path::absolute(path).with_context(|| format!("resolving {}", path.display()))?;
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = at.canonicalize() {
            return Ok(rest.iter().rev().fold(real, |p, part| p.join(part)));
        }
        let part = at
            .file_name()
            .map(ToOwned::to_owned)
            .with_context(|| format!("{} cannot be resolved", path.display()))?;
        rest.push(part);
        at.pop();
    }
}

/// Refuses a folder the build would write over the base's own: the build copies the tables into
/// `out/data` and writes the page beside it, so `out` may be neither the base's folder, nor its data
/// folder or inside it, nor have `data` be that folder.
fn refuse_the_bases_own_folders(base: &Base, out: &Path) -> Result<()> {
    let root = resolved(&base.root())?;
    let data = resolved(base.data_dir())?;
    let target = resolved(out)?;
    if target == root {
        bail!(
            "{} is the base's own folder: build the viewer in a folder of its own (for one beside the data: tad view build _site)",
            out.display()
        );
    }
    if target.starts_with(&data) {
        bail!(
            "{} is the base's data folder or inside it: build the viewer in a folder of its own",
            out.display()
        );
    }
    if resolved(&out.join(BUILT_DATA_FOLDER))? == data {
        bail!(
            "{}/{BUILT_DATA_FOLDER} is the base's data folder: the tables would be copied over themselves",
            out.display()
        );
    }
    Ok(())
}

/// The table files an earlier build left in `out`: those its manifest lists, each of the form data/NAME.
fn left_by_the_last_build(out: &Path) -> Vec<String> {
    let listed = std::fs::read(out.join(MANIFEST_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|m| m.get("tables").cloned());
    let Some(serde_json::Value::Array(tables)) = listed else {
        return Vec::new();
    };
    tables
        .iter()
        .filter_map(|t| t.get("file")?.as_str().map(str::to_string))
        .filter(|f| {
            let mut parts = Path::new(f).components();
            parts.next() == Some(Component::Normal(BUILT_DATA_FOLDER.as_ref()))
                && matches!(parts.next(), Some(Component::Normal(_)))
                && parts.next().is_none()
        })
        .collect()
}

/// Whether an earlier build left its own copy of the engine in `out`: its manifest says the folder holds it.
fn engine_left_by_the_last_build(out: &Path) -> bool {
    std::fs::read(out.join(MANIFEST_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|m| m["engine"].get("local").is_some())
}

/// Removes from `relative` (a folder of `out`, and the folders in it) every file not in `keep`, and the
/// folders that leave empty - links are removed as files, never followed; the files removed.
fn clear(out: &Path, relative: &str, keep: &[String], removed: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(out.join(relative)) else {
        return;
    };
    for entry in entries.flatten() {
        let here = format!("{relative}/{}", entry.file_name().to_string_lossy());
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            clear(out, &here, keep, removed);
        } else if !keep.contains(&here) && std::fs::remove_file(out.join(&here)).is_ok() {
            removed.push(here);
        }
    }
    let _ = std::fs::remove_dir(out.join(relative)); // only where it is empty
}

/// Where the last build kept the engine (its manifest says so), the engine's folder is the build's own:
/// whatever is in it and is not a file of the engine now - the files of an older pin, or all of them where
/// the engine is no longer kept - is removed. Under `engine/` only; a link in its place is left alone.
fn clear_engine_folder(out: &Path, keep: &[String]) -> Vec<String> {
    let mut removed = Vec::new();
    let is_a_folder = std::fs::symlink_metadata(out.join(engine::FOLDER)).is_ok_and(|m| m.is_dir());
    if is_a_folder {
        clear(out, engine::FOLDER, keep, &mut removed);
    }
    removed
}

/// Makes `out` the viewer of the base: its tables' files as they are, the manifest, the page - and with
/// `engine` local, the engine's own files, each held to its pin before anything is written. Run again with
/// nothing changed it writes nothing. Files of other kinds in `out` are left alone; a table file the last
/// build left there and the declaration no longer names is removed - only those its manifest listed. So is
/// whatever is left in `engine/` that this build does not keep, where the last one kept the engine there (an
/// older pin's files; all of it, for a build that takes the CDN). A folder that is the base's own is refused
/// before anything is written.
pub fn build(
    base: &Base,
    d: &Declaration,
    out: &Path,
    version: &str,
    engine: &EngineSource,
) -> Result<Built> {
    refuse_the_bases_own_folders(base, out)?;
    let m = manifest(base, d, engine)?;
    let before = left_by_the_last_build(out);
    let had_engine = engine_left_by_the_last_build(out);
    // everything to write is read, and the engine's files verified, before the first file is written: a
    // build that fails leaves the folder as it was
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut kept = Vec::new();
    for t in d.tables.keys() {
        let file = base.table_file(t);
        if file.is_file() {
            let relative = built_table_file(t);
            files.push((
                relative.clone(),
                std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?,
            ));
            kept.push(relative);
        }
    }
    files.push((
        MANIFEST_FILE.to_string(),
        manifest_text(&m, version)?.into_bytes(),
    ));
    files.push(("index.html".to_string(), INDEX_HTML.as_bytes().to_vec()));
    files.push(("view.js".to_string(), VIEW_JS.as_bytes().to_vec()));
    let mut engine_kept = Vec::new();
    if let EngineSource::Local(installed) = engine {
        for (relative, bytes) in engine::files(installed)? {
            engine_kept.push(relative.clone());
            files.push((relative, bytes));
        }
    }
    let mut built = Built {
        tables: m.tables.len(),
        queries: m.queries.len(),
        ..Built::default()
    };
    for (relative, bytes) in files {
        if write_if_changed(&out.join(&relative), &bytes)? {
            built.written.push(relative);
        }
    }
    for relative in before.into_iter().filter(|f| !kept.contains(f)) {
        if std::fs::remove_file(out.join(&relative)).is_ok() {
            built.removed.push(relative);
        }
    }
    if had_engine {
        built.removed.extend(clear_engine_folder(out, &engine_kept));
    }
    built.removed.sort();
    Ok(built)
}

/// Where `tad view serve` builds the base when it is given no folder: one folder for each base, named by
/// the SHA-256 of where the base is, in a folder of tad's own under the user's TAD_HOME, which only the user
/// can enter - never in a place others write, where they could read the data or swap the page. Built again in
/// place by each run (which writes only what changed), so that runs leave one folder behind, not one each.
pub fn scratch_folder(base: &Base, tad_home: Option<&Path>) -> Result<PathBuf> {
    use sha2::{Digest, Sha256};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let root = resolved(&base.root())?;
    let key = crate::tools::hex(Sha256::digest(root.as_os_str().as_bytes()).as_slice());
    let own = crate::tools::home(tad_home);
    std::fs::create_dir_all(&own).with_context(|| format!("making {}", own.display()))?;
    let folder = own.join("view");
    match std::fs::DirBuilder::new().mode(0o700).create(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e).with_context(|| format!("making {}", folder.display())),
    }
    // the folder is the user's own - a folder, not a link, owned by whoever runs this - and theirs alone
    let seen = std::fs::symlink_metadata(&folder)?;
    let me = std::fs::metadata("/proc/self")?.uid();
    if !seen.is_dir() || seen.uid() != me {
        bail!(
            "{} is not a folder of yours: tad view serve will not build in it",
            folder.display()
        );
    }
    if seen.permissions().mode() & 0o077 != 0 {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(folder.join(&key[..16]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(toml: &str) -> Declaration {
        toml::from_str(toml).unwrap()
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tad-view-unit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        dir
    }

    const TABLES: &str = r#"[site]
title = "A base"

[tables.zebras]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }]

[tables.about]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }]

[tables.items]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }]
"#;

    #[test]
    fn the_about_table_comes_first_then_the_rest_by_name_each_with_its_rows() {
        let dir = folder("order");
        std::fs::write(
            dir.join("data/items.json"),
            "{\"id\":\"a\"}\n{\"id\":\"b\"}\n",
        )
        .unwrap();
        let m = manifest(
            &Base::in_folder(&dir),
            &declared(TABLES),
            &EngineSource::Cdn,
        )
        .unwrap();
        let order: Vec<(&str, usize)> =
            m.tables.iter().map(|t| (t.name.as_str(), t.rows)).collect();
        assert_eq!(order, [("about", 0), ("items", 2), ("zebras", 0)]);
        assert_eq!(m.title.as_deref(), Some("A base"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_parameter_says_how_it_is_given_and_what_it_is_when_it_is_not() {
        let q = |h: &str| {
            let s = statements::parse(Kind::Query, "q", &format!("-- q\n{h}\nSELECT 1")).unwrap();
            query_view(&s).unwrap()
        };
        let p = &q("-- --n integer = 3 how many").params[0];
        assert_eq!(p.ty, "BIGINT");
        assert_eq!(p.when_empty.as_deref(), Some("3"));
        let p = &q("-- --d date = today").params[0];
        assert_eq!(p.when_empty.as_deref(), Some("current_date"));
        let p = &q("-- --who string").params[0];
        assert!(p.required && p.when_empty.is_none());
        let p = &q("-- --tags list?").params[0];
        assert_eq!(p.when_empty.as_deref(), Some("NULL"));
        assert_eq!(p.ty, "VARCHAR[]");
    }

    #[test]
    fn a_build_run_again_writes_nothing_and_drops_the_table_files_no_longer_declared() {
        let dir = folder("again");
        let out = dir.join("out");
        std::fs::write(dir.join("data/items.json"), "{\"id\":\"a\"}\n").unwrap();
        let d = declared(TABLES);
        let first = build(
            &Base::in_folder(&dir),
            &d,
            &out,
            "0.0.0",
            &EngineSource::Cdn,
        )
        .unwrap();
        assert_eq!(
            first.written,
            ["data/items.json", "tad-view.json", "index.html", "view.js"]
        );
        let second = build(
            &Base::in_folder(&dir),
            &d,
            &out,
            "0.0.0",
            &EngineSource::Cdn,
        )
        .unwrap();
        assert!(
            second.written.is_empty() && second.removed.is_empty(),
            "{second:?}"
        );
        // a table the last build copied and the declaration no longer names is removed; a file the last
        // build did not list - another json, a readme - is not the build's to remove
        std::fs::write(dir.join("data/zebras.json"), "{\"id\":\"z\"}\n").unwrap();
        build(
            &Base::in_folder(&dir),
            &d,
            &out,
            "0.0.0",
            &EngineSource::Cdn,
        )
        .unwrap();
        assert!(out.join("data/zebras.json").is_file());
        std::fs::write(out.join("data/other.json"), "mine").unwrap();
        std::fs::write(out.join("data/README.md"), "kept").unwrap();
        let fewer = declared(&TABLES.replace("[tables.zebras]", "[tables.zebras-no-more]"));
        let third = build(
            &Base::in_folder(&dir),
            &fewer,
            &out,
            "0.0.0",
            &EngineSource::Cdn,
        )
        .unwrap();
        assert_eq!(third.removed, ["data/zebras.json"]);
        assert!(out.join("data/other.json").is_file() && out.join("data/README.md").is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `--engine local` puts the engine's own files in the folder and the manifest says where; run again it
    /// writes nothing; a build that takes the CDN again removes them and the folders they leave empty - and
    /// nothing else of the folder.
    #[test]
    fn a_build_with_the_engine_local_keeps_its_files_in_the_folder_and_removes_them_when_it_does_not(
    ) {
        let dir = folder("local");
        let out = dir.join("out");
        std::fs::write(dir.join("data/items.json"), "{\"id\":\"a\"}\n").unwrap();
        // the pinned engine itself, as tad view build --engine local installs it (downloaded once, as the
        // tests that ask tad q need tad engine)
        let home = std::env::var_os("TAD_HOME").map(PathBuf::from);
        let local = EngineChoice::Local.source(home.as_deref()).unwrap();
        let d = declared(TABLES);
        let base = Base::in_folder(&dir);
        let first = build(&base, &d, &out, "0.0.0", &local).unwrap();
        assert!(
            first.written.contains(&"engine/duckdb.js".to_string()),
            "{first:?}"
        );
        let module = std::fs::read_to_string(out.join("engine/duckdb.js")).unwrap();
        assert!(
            module.contains("\"./apache-arrow.js\"") && !module.contains("\"/npm/"),
            "its imports are the files beside it"
        );
        let m: serde_json::Value =
            serde_json::from_slice(&std::fs::read(out.join("tad-view.json")).unwrap()).unwrap();
        assert_eq!(m["engine"]["module"], "engine/duckdb.js");
        assert_eq!(m["engine"]["local"]["eh"]["wasm"], "engine/duckdb-eh.wasm");
        assert_eq!(m["engine"]["local"]["extensions"], "engine/extensions");
        let again = build(&base, &d, &out, "0.0.0", &local).unwrap();
        assert!(
            again.written.is_empty() && again.removed.is_empty(),
            "{again:?}"
        );

        // an older pin's files are not this build's: where the last build kept the engine in engine/, what
        // is there and is not the engine now goes - under engine/ only
        std::fs::create_dir_all(out.join("engine/extensions/v1.0.0/wasm_eh")).unwrap();
        std::fs::write(
            out.join("engine/extensions/v1.0.0/wasm_eh/json.duckdb_extension.wasm"),
            "old",
        )
        .unwrap();
        std::fs::write(out.join("engine/duckdb-old.wasm"), "old").unwrap();
        std::fs::write(out.join("elsewhere.txt"), "kept").unwrap();
        let newer = build(&base, &d, &out, "0.0.0", &local).unwrap();
        assert_eq!(
            newer.removed,
            [
                "engine/duckdb-old.wasm",
                "engine/extensions/v1.0.0/wasm_eh/json.duckdb_extension.wasm"
            ],
            "{newer:?}"
        );
        assert!(!out.join("engine/extensions/v1.0.0").exists());
        assert!(newer.written.is_empty(), "{newer:?}");
        assert!(out.join("elsewhere.txt").is_file());

        let cdn = build(&base, &d, &out, "0.0.0", &EngineSource::Cdn).unwrap();
        assert_eq!(cdn.removed.len(), engine::paths().len(), "{cdn:?}");
        assert!(!out.join("engine").exists(), "an empty folder is left");
        assert!(out.join("elsewhere.txt").is_file() && out.join("data/items.json").is_file());
        let m: serde_json::Value =
            serde_json::from_slice(&std::fs::read(out.join("tad-view.json")).unwrap()).unwrap();
        assert!(m["engine"]["module"]
            .as_str()
            .unwrap()
            .starts_with("https://cdn.jsdelivr.net/"));
        assert!(m["engine"].get("local").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A build whose engine is not the one pinned fails before it writes anything: no half folder.
    #[test]
    fn a_build_whose_engine_is_not_the_one_pinned_writes_nothing() {
        let dir = folder("bad-engine");
        std::fs::write(dir.join("data/items.json"), "{\"id\":\"a\"}\n").unwrap();
        let installed = dir.join("installed");
        for relative in engine::paths() {
            let file = installed.join(relative.strip_prefix("engine/").unwrap());
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "not the engine").unwrap();
        }
        let out = dir.join("out");
        let e = build(
            &Base::in_folder(&dir),
            &declared(TABLES),
            &out,
            "0.0.0",
            &EngineSource::Local(installed),
        )
        .unwrap_err();
        assert!(format!("{e}").contains("not the file pinned"), "{e}");
        assert!(!out.exists(), "a folder was begun");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The folder serve builds in is the user's: under their TAD_HOME, theirs alone (0700, tightened where
    /// it was not), a folder and not a link, named by a hash of where the base is that does not change.
    #[test]
    fn the_scratch_folder_is_the_users_own_and_named_by_where_the_base_is() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("scratch");
        let home = dir.join("home");
        let one = Base::in_folder(&dir);
        let other = Base::in_folder(&dir).with_tables_file(dir.join("data/tables.toml"));
        let at = scratch_folder(&one, Some(&home)).unwrap();
        assert_eq!(at.parent().unwrap(), home.join("view"));
        let name = at.file_name().unwrap().to_str().unwrap();
        assert!(
            name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit()),
            "{name}"
        );
        assert_eq!(scratch_folder(&one, Some(&home)).unwrap(), at);
        assert_ne!(scratch_folder(&other, Some(&home)).unwrap(), at);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&home.join("view")), 0o700);
        std::fs::set_permissions(home.join("view"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        scratch_folder(&one, Some(&home)).unwrap();
        assert_eq!(mode(&home.join("view")), 0o700);
        // a link where the folder should be is not one
        std::fs::remove_dir(home.join("view")).unwrap();
        std::os::unix::fs::symlink(&dir, home.join("view")).unwrap();
        let e = scratch_folder(&one, Some(&home)).unwrap_err();
        assert!(format!("{e}").contains("not a folder of yours"), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Where a build would write over the base - the base's folder, its data folder or inside it, or a
    /// folder whose data is the base's - it is refused, before a file is written or removed.
    #[test]
    fn a_build_never_writes_over_the_bases_own_folders() {
        let dir = folder("own");
        let data = dir.join("data");
        std::fs::write(data.join("items.json"), "{\"id\":\"a\"}\n").unwrap();
        std::fs::write(data.join("stray.json"), "{\"id\":\"s\"}\n").unwrap();
        let d = declared(TABLES);
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("inner")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&data, elsewhere.join("data")).unwrap();
        for (what, out, data_given) in [
            ("the base itself", dir.clone(), data.clone()),
            (
                "the base, written with a dot",
                dir.join("data/.."),
                data.clone(),
            ),
            ("the data folder", data.clone(), data.clone()),
            ("inside the data folder", data.join("viewer"), data.clone()),
            (
                "data elsewhere, out the base",
                dir.clone(),
                elsewhere.join("inner"),
            ),
            #[cfg(unix)]
            (
                "a folder whose data is a link to the data",
                elsewhere.clone(),
                data.clone(),
            ),
        ] {
            let base = Base::in_folder(&dir).with_data_dir(data_given);
            let e = build(&base, &d, &out, "0.0.0", &EngineSource::Cdn).unwrap_err();
            assert!(format!("{e}").contains("base"), "{what}: {e}");
        }
        // nothing was written, nothing removed
        assert!(!dir.join("index.html").exists() && !dir.join("tad-view.json").exists());
        assert!(!data.join("viewer").exists());
        assert!(data.join("stray.json").is_file() && data.join("items.json").is_file());
        assert_eq!(
            std::fs::read(data.join("items.json")).unwrap(),
            b"{\"id\":\"a\"}\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The gate of free SQL, asked of the engine tad installs (`tad engine`) as the page asks it of
    /// DuckDB-Wasm: one statement that only reads passes; every write, EXPLAIN ANALYZE, a second statement
    /// behind a string that looks like a comment, and a syntax error do not.
    #[test]
    fn free_sql_passes_the_gate_only_where_the_engine_reads_one_statement_that_only_reads() {
        let engine = crate::sql::DuckDb::find().expect("the pinned DuckDB: run tad engine");
        let verdict = |sql: &str| -> (bool, String) {
            let literal = format!("'{}'", sql.replace('\'', "''"));
            let script = format!(
                "CREATE TABLE t (i INTEGER);\n{};\n",
                READ_ONLY_SQL.replacen('?', &literal, 1)
            );
            let out = crate::sql::SqlEngine::run(&engine, &script, "json").unwrap();
            let rows: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
            (
                rows[0]["ok"].as_bool().unwrap(),
                rows[0]["why"].as_str().unwrap_or_default().to_string(),
            )
        };
        for ok in [
            "SELECT 1",
            "SELECT 1;",
            "SELECT 1 -- a comment",
            "WITH a AS (SELECT 1 AS x) SELECT * FROM a",
            "FROM t",
            "VALUES (1)",
            "SELECT * FROM (SUMMARIZE t)",
            "DESCRIBE t",
            "SHOW TABLES",
        ] {
            assert_eq!(verdict(ok), (true, String::new()), "{ok}");
        }
        for refused in [
            "EXPLAIN ANALYZE INSERT INTO t VALUES (1)",
            "EXPLAIN ANALYZE COPY t TO 'x.csv'",
            "EXPLAIN SELECT '--'; DROP TABLE t",
            "SELECT '--'; DROP TABLE t",
            "SELECT 1; SELECT 2",
            "INSERT INTO t VALUES (1)",
            "WITH a AS (SELECT 1) INSERT INTO t SELECT * FROM a",
            "DROP TABLE t",
            "COPY t TO 'x.csv'",
            "CREATE TABLE u (i INTEGER)",
            "ATTACH 'x.db'",
            "PRAGMA version",
            "SELEC 1",
            "",
        ] {
            let (ok, why) = verdict(refused);
            assert!(!ok && !why.is_empty(), "{refused}: {why}");
        }
    }

    /// The canon's practice schema-from-the-types: the committed schema is what the manifest's types
    /// generate (`UPDATE_SCHEMAS=1 cargo test` renews it).
    #[test]
    fn the_schema_of_the_manifest_is_fresh() {
        schema_from_types::hold::<Manifest>(&format!("../schema/{MANIFEST_SCHEMA_FILE}"));
    }
}
