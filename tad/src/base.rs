//! Finding the base: tad, run anywhere inside a repository, finds the folder its database lives in by
//! itself, so that no start line or CI step has to cd (decision 2026-12-02-a-base-may-live-in-a-folder).
//!
//! 1. From the current folder up to the repository's root, the nearest folder holding `tables.toml`.
//! 2. Else the folder `tad.toml` at the repository's root names: `base = "FOLDER"` (default: the root).
//!
//! The key is tad's own, in tad's own file: tad is a general tool and couples to no layer built on it.
//! The folder's name is free; it must be inside the repository, else tad refuses.
//!
//! Where a base keeps its files is said here once, by [`Base`] and the names above it: the declaration
//! (`tables.toml`), the folder of the tables (`data/`, one `TABLE.json` each) and the folders of the named
//! statements (`queries/`, `records/`). It is the convention ikb and every consumer rely on; nothing else in
//! tad types any of these names (practice 47, one fact one owner).
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

/// tad's file at a repository's root.
pub const FILE: &str = "tad.toml";

/// A base's declaration, in the base's own folder.
pub const TABLES_FILE: &str = "tables.toml";

/// The folder of a base's tables, below the base's own folder.
pub const DATA_DIR: &str = "data";

/// The folder of a base's named queries, below the base's own folder.
pub const QUERIES_DIR: &str = "queries";

/// The folder of a base's named records, below the base's own folder.
pub const RECORDS_DIR: &str = "records";

/// Which kind of named statement: it says the folder it is kept in and whether it may change the data. It is
/// the layout's own (a folder of the base), so it is defined here, below the statements that read it, and
/// re-exported as `statements::Kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Query,
    Record,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Query, Kind::Record];

    /// The folder a place keeps them in.
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Query => QUERIES_DIR,
            Kind::Record => RECORDS_DIR,
        }
    }

    pub fn from_folder(folder: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.folder() == folder)
    }
}

/// What a table's file is called in a folder of tables: `items` is `items.json`, one JSON object a line.
pub fn table_file_name(table: &str) -> String {
    format!("{table}.json")
}

/// A table's file in `data_dir`, the folder holding the tables of a base.
pub fn table_file(data_dir: &Path, table: &str) -> PathBuf {
    data_dir.join(table_file_name(table))
}

/// Where a base keeps what tad reads and writes: its declaration, its tables, its named statements.
/// Built once from what was typed (the folder found, `--tables`, `--data`) and handed down; no module
/// forms one of these paths itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    tables_file: PathBuf,
    data_dir: PathBuf,
}

impl Base {
    /// The base in `folder` (empty: the current one): `tables.toml` and `data/` in it.
    pub fn in_folder(folder: &Path) -> Base {
        Base {
            tables_file: folder.join(TABLES_FILE),
            data_dir: folder.join(DATA_DIR),
        }
    }

    /// The same base with its declaration in `file` (`--tables`); its tables stay where they were.
    pub fn with_tables_file(self, file: PathBuf) -> Base {
        Base {
            tables_file: file,
            ..self
        }
    }

    /// The same base with its tables in `dir` (`--data`).
    pub fn with_data_dir(self, dir: PathBuf) -> Base {
        Base {
            data_dir: dir,
            ..self
        }
    }

    /// The declaration.
    pub fn tables_file(&self) -> &Path {
        &self.tables_file
    }

    /// The folder holding the tables.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// A table's file.
    pub fn table_file(&self, table: &str) -> PathBuf {
        table_file(&self.data_dir, table)
    }

    /// The base's own folder: that of its declaration, which the named statements are kept beside.
    pub fn root(&self) -> PathBuf {
        match self.tables_file.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        }
    }

    /// The folder of the named statements of a kind.
    pub fn statements_dir(&self, kind: Kind) -> PathBuf {
        self.root().join(kind.folder())
    }
}

/// The name of its schema under schema/ at the repository's root, generated from [`TadToml`].
pub const TAD_TOML_SCHEMA_FILE: &str = "tad.schema.json";

/// tad's file at a repository's root, `tad.toml`; its schema is committed as schema/tad.schema.json.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
struct TadToml {
    /// The folder the base lives in, relative to the repository's root (default: the root).
    base: Option<String>,
}

/// `tad.toml` at `root`, or `None` where there is none.
fn read(root: &Path) -> Result<Option<TadToml>> {
    let file = root.join(FILE);
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    toml::from_str(&text)
        .map(Some)
        .with_context(|| format!("reading {}", file.display()))
}

/// Where `dir` truly is, though it need not exist yet: the real path of the nearest folder of it that
/// does (a `..` or a link followed where it leads), and the rest of `dir` below it as given.
pub fn real_path(dir: &Path) -> Result<PathBuf> {
    let dir = std::path::absolute(dir).with_context(|| format!("reading {}", dir.display()))?;
    let (there, real) = dir
        .ancestors()
        .find_map(|d| d.canonicalize().ok().map(|r| (d, r)))
        .with_context(|| format!("reading {}", dir.display()))?;
    Ok(real.join(dir.strip_prefix(there).unwrap_or(Path::new(""))))
}

/// The repository `dir` is in: the nearest folder up from it holding `.git` (a folder, or a worktree's
/// file).
pub fn repository_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

/// The base for a tad started in `cwd` (absolute), as a path relative to `cwd` (empty for `cwd` itself,
/// so that paths read as they always did). `None` where nothing names one: tad reads `cwd` as before.
pub fn find(cwd: &Path) -> Result<Option<PathBuf>> {
    let root = repository_root(cwd);
    let mut up = PathBuf::new();
    for dir in cwd.ancestors() {
        if dir.join(TABLES_FILE).is_file() {
            return Ok(Some(up));
        }
        if root.as_deref().is_none_or(|r| r == dir) {
            break;
        }
        up.push("..");
    }
    let Some(root) = root else { return Ok(None) };
    let Some(base) = declared(&root)? else {
        return Ok(None);
    };
    // up now leads from cwd to the root
    let folder = up.join(&base);
    if !root.join(&base).join(TABLES_FILE).is_file() {
        bail!(
            "{} at {} names base = \"{}\", but there is no {TABLES_FILE} in {}",
            FILE,
            root.display(),
            base.display(),
            root.join(&base).display()
        );
    }
    Ok(Some(folder))
}

/// The base `tad.toml` at `root` names, checked to be inside the repository; `None` with no `tad.toml`,
/// or with one that names the root (whose `tables.toml` the walk up has already looked for).
pub fn declared(root: &Path) -> Result<Option<PathBuf>> {
    let Some(base) = read(root)?.and_then(|t| t.base) else {
        return Ok(None);
    };
    let folder = inside(root, &base)?;
    Ok((!folder.as_os_str().is_empty()).then_some(folder))
}

/// `base` as a plain relative path inside the repository at `root` - refused when it is absolute or
/// leads out of it, a link that points out included.
fn inside(root: &Path, base: &str) -> Result<PathBuf> {
    let refuse = || {
        anyhow::anyhow!(
            "{} at {} names base = \"{base}\", which is outside the repository: the base must be a folder inside it",
            FILE,
            root.display()
        )
    };
    let mut folder = PathBuf::new();
    for c in Path::new(base).components() {
        match c {
            Component::Normal(n) => folder.push(n),
            Component::CurDir => {}
            Component::ParentDir => {
                if !folder.pop() {
                    return Err(refuse());
                }
            }
            Component::RootDir | Component::Prefix(_) => return Err(refuse()),
        }
    }
    let (Ok(real_root), Ok(real)) = (root.canonicalize(), root.join(&folder).canonicalize()) else {
        return Ok(folder);
    };
    if !real.starts_with(&real_root) {
        return Err(refuse());
    }
    Ok(folder)
}

/// What `tad init DIR` writes at the repository's root for a base in a folder: `tad.toml` naming it,
/// where there is no `tad.toml` yet. Nothing for a base at the root, or outside a repository. Returns a
/// line saying what was written, or why nothing was.
pub fn declare_for_init(dir: &Path) -> Result<Option<String>> {
    let dir = dir
        .canonicalize()
        .with_context(|| format!("reading {}", dir.display()))?;
    let Some(root) = repository_root(&dir) else {
        return Ok(None);
    };
    let Ok(rel) = dir.strip_prefix(&root) else {
        return Ok(None);
    };
    if rel.as_os_str().is_empty() {
        return Ok(None);
    }
    let rel = rel.to_string_lossy().to_string();
    match declared(&root) {
        Ok(Some(named)) if named == Path::new(&rel) => Ok(None),
        Ok(None) if !root.join(FILE).exists() => {
            std::fs::write(
                root.join(FILE),
                format!(
                    "# tad finds its base here from anywhere in the repository\nbase = \"{rel}\"\n"
                ),
            )
            .with_context(|| format!("writing {}", root.join(FILE).display()))?;
            Ok(Some(format!(
                "{FILE} at the repository's root names base = \"{rel}\": tad finds it from anywhere in the repository"
            )))
        }
        _ => Ok(Some(format!(
            "{FILE} at the root is left as it is; tad finds this base when run inside {rel}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canon's practice schema-from-the-types: the committed schema is what the type generates
    /// (`UPDATE_SCHEMAS=1 cargo test` renews it).
    #[test]
    fn the_schema_of_tad_toml_is_fresh() {
        schema_from_types::hold::<TadToml>(&format!("../schema/{}", TAD_TOML_SCHEMA_FILE));
    }

    #[test]
    fn a_base_keeps_its_files_where_the_convention_says() {
        let here = Base::in_folder(Path::new(""));
        assert_eq!(here.tables_file(), Path::new("tables.toml"));
        assert_eq!(here.data_dir(), Path::new("data"));
        assert_eq!(here.table_file("items"), PathBuf::from("data/items.json"));
        assert_eq!(here.root(), PathBuf::from("."));
        assert_eq!(here.statements_dir(Kind::Query), PathBuf::from("./queries"));
        assert_eq!(
            here.statements_dir(Kind::Record),
            PathBuf::from("./records")
        );
        let up = Base::in_folder(Path::new("../kb"));
        assert_eq!(up.tables_file(), Path::new("../kb/tables.toml"));
        assert_eq!(
            up.table_file("notes"),
            PathBuf::from("../kb/data/notes.json")
        );
        assert_eq!(up.root(), PathBuf::from("../kb"));
    }

    #[test]
    fn a_declaration_or_a_data_folder_named_moves_only_what_it_names() {
        let base = Base::in_folder(Path::new("")).with_tables_file(PathBuf::from("a/t.toml"));
        assert_eq!(base.root(), PathBuf::from("a"));
        assert_eq!(base.data_dir(), Path::new("data"));
        let base = base.with_data_dir(PathBuf::from("rows"));
        assert_eq!(base.table_file("items"), PathBuf::from("rows/items.json"));
        assert_eq!(base.statements_dir(Kind::Query), PathBuf::from("a/queries"));
    }

    #[test]
    fn a_base_named_out_of_the_repository_is_refused() {
        let r = std::env::temp_dir().join(format!("tad-base-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join("kb")).unwrap();
        for base in ["../elsewhere", "/etc", "kb/../.."] {
            let e = inside(&r, base).unwrap_err().to_string();
            assert!(e.contains("outside the repository"), "{base}: {e}");
        }
        assert_eq!(inside(&r, "./kb/").unwrap(), PathBuf::from("kb"));
        assert_eq!(inside(&r, ".").unwrap(), PathBuf::new());
        std::fs::remove_dir_all(&r).unwrap();
    }
}
