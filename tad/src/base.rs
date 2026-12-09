//! Finding the base: tad, run anywhere inside a repository, finds the folder its database lives in by
//! itself, so that no start line or CI step has to cd (decision 2026-12-02-a-base-may-live-in-a-folder).
//!
//! 1. From the current folder up to the repository's root, the nearest folder holding `tables.toml`.
//! 2. Else the folder `tad.toml` at the repository's root names: `base = "FOLDER"` (default: the root).
//!
//! The key is tad's own, in tad's own file: tad is a general tool and couples to no layer built on it.
//! The folder's name is free; it must be inside the repository, else tad refuses.
//!
//! The same file says where the base's table pages live: `pages = "on-demand"` keeps none in the base
//! (decision 2026-12-08-pages-on-demand-by-key); the default, `"kept"`, renders them into its `docs/`.
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

/// tad's file at a repository's root.
pub const FILE: &str = "tad.toml";

/// The name of its schema under schema/ at the repository's root, generated from [`TadToml`].
pub const TAD_TOML_SCHEMA_FILE: &str = "tad.schema.json";

/// tad's file at a repository's root, `tad.toml`; its schema is committed as schema/tad.schema.json.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
struct TadToml {
    /// The folder the base lives in, relative to the repository's root (default: the root).
    base: Option<String>,
    /// Whether the table pages are kept in the base or made on demand (default: kept).
    #[serde(default)]
    pages: Pages,
}

/// Where a base's table pages live (decision 2026-12-08-pages-on-demand-by-key): `tad.toml`'s
/// `pages = "kept" | "on-demand"`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Pages {
    /// Rendered into the base's `docs/` and committed with the data; CI holds them to the data.
    #[default]
    Kept,
    /// Not kept: `tad render` writes nothing, `tad render --docs DIR` makes them in DIR when asked.
    OnDemand,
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

/// Where the pages of a base in `dir` live, as `tad.toml` at its repository's root says (kept, where
/// there is no repository or no `tad.toml`). `dir` need not exist yet: the repository is looked for from
/// the nearest folder of it that does, its real path, so that a `..` or a link leads where it truly goes.
pub fn pages(dir: &Path) -> Result<Pages> {
    let Some(root) = repository_root(&real_path(dir)?) else {
        return Ok(Pages::Kept);
    };
    Ok(read(&root)?.map(|t| t.pages).unwrap_or_default())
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
        if dir.join("tables.toml").is_file() {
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
    if !root.join(&base).join("tables.toml").is_file() {
        bail!(
            "{} at {} names base = \"{}\", but there is no tables.toml in {}",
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
