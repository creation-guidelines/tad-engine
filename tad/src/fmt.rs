//! `tad fmt`: the .sql files of a base laid out canonically (decision 2026-12-11-sql-laid-out-by-sql-formatter,
//! on the design of 2026-12-11-sql-formatted-by-sqruff-through-tad-fmt). Every .sql in the base's `queries/`
//! and `records/` is run through sql-formatter under the folder's style file ([`style`]), then through the
//! post-pass that lays out `||` chains ([`concat`]), and written back, whole, only where it changed and where
//! the new text still parses in DuckDB (the formatter's own output is not trusted: it joins adjacent strings
//! split across lines into a syntax error). It never refuses: a formatter that cannot be installed, a file it
//! cannot parse, one whose header comment would change or whose layout would not parse, a git that will not
//! add - each is said, the file left as it is, and the run ends well.
pub mod concat;
pub mod formatter;
pub mod style;

use crate::sql::{DuckDb, Parsed, SqlParser};
use crate::statements::Kind;
use anyhow::{bail, Context, Result};
use formatter::SqlFormatter;
use std::cell::OnceCell;
use std::fmt::Display;
use std::path::{Path, PathBuf};

/// One thing tad fmt says, a line on stderr.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    /// A folder had no style file: the default was written, and added to git where the base is in a work
    /// tree.
    StyleWritten { file: PathBuf, added: bool },
    /// A file was laid out anew.
    LaidOut(PathBuf),
    /// A file was left as it is, and why.
    Left { file: PathBuf, why: String },
    /// Something else could not be done: the run went on without it.
    Problem(String),
}

impl Display for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let shown = |p: &Path| p.strip_prefix(".").unwrap_or(p).display().to_string();
        match self {
            Said::StyleWritten { file, added: true } => {
                write!(f, "style: {} written and added to git", shown(file))
            }
            Said::StyleWritten { file, added: false } => {
                write!(f, "style: {} written", shown(file))
            }
            Said::LaidOut(file) => write!(f, "laid out: {}", shown(file)),
            Said::Left { file, why } => write!(f, "left as it is: {} - {why}", shown(file)),
            Said::Problem(what) => write!(f, "{what}"),
        }
    }
}

/// Lays out the .sql files of the base at `base` (the folder of its declaration), and says what it did.
/// `formatter` is the binary TAD_SQL_FORMATTER names, `duckdb` the one TAD_DUCKDB names, `tad_home` where tad
/// keeps what it installs, `version` tad's own (the style file names the schema of its release).
pub fn fmt(
    base: &Path,
    formatter: Option<&Path>,
    duckdb: Option<&Path>,
    tad_home: Option<&Path>,
    version: &str,
) -> Vec<Said> {
    let folders = folders_with_sql(base);
    if folders.is_empty() {
        return Vec::new();
    }
    let formatter = match SqlFormatter::find(formatter, tad_home) {
        Ok(f) => f,
        Err(e) => return vec![Said::Problem(format!("{e:#} - nothing laid out"))],
    };
    let parser = DuckDbWhenNeeded {
        named: duckdb,
        tad_home,
        engine: OnceCell::new(),
    };
    folders
        .iter()
        .flat_map(|folder| lay_out_folder(folder, &formatter, &parser, version))
        .collect()
}

/// The DuckDB that checks a new layout parses, found - or installed, as the formatter is - the first time a
/// file would change: a base laid out already (its CI's run) needs none.
struct DuckDbWhenNeeded<'a> {
    named: Option<&'a Path>,
    tad_home: Option<&'a Path>,
    engine: OnceCell<std::result::Result<DuckDb, String>>,
}

impl SqlParser for DuckDbWhenNeeded<'_> {
    fn parse(&self, script: &str) -> Result<Parsed> {
        // the one TAD_DUCKDB names, else tad's own, pinned - never another on the PATH: the check rests on how
        // the pinned DuckDB parses a -c script (all of it before any of it runs) and names its parser's errors
        let engine = self.engine.get_or_init(|| match self.named {
            Some(named) => Ok(DuckDb {
                binary: named.to_path_buf(),
            }),
            None => crate::sql::install_engine(self.tad_home)
                .map(|binary| DuckDb { binary })
                .map_err(|e| format!("{e:#}")),
        });
        match engine {
            Ok(duckdb) => duckdb.parse(script),
            Err(e) => bail!("no DuckDB to check it parses: {e}"),
        }
    }
}

/// The folders of the base that hold statements and have a .sql in them, with those files.
fn folders_with_sql(base: &Path) -> Vec<Folder> {
    Kind::ALL
        .iter()
        .map(|&kind| {
            let dir = base.join(kind.folder());
            Folder {
                kind,
                files: sql_files(&dir),
                dir,
            }
        })
        .filter(|folder| !folder.files.is_empty())
        .collect()
}

/// A folder of one kind of statement and its .sql files, in name order.
struct Folder {
    kind: Kind,
    dir: PathBuf,
    files: Vec<PathBuf>,
}

fn sql_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "sql"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// One folder: its style file (written first where it has none), then each of its files.
fn lay_out_folder(
    folder: &Folder,
    formatter: &SqlFormatter,
    parser: &dyn SqlParser,
    version: &str,
) -> Vec<Said> {
    let mut said = Vec::new();
    let style_file = folder.dir.join(style::STYLE_FILE);
    if !style_file.exists() {
        said.extend(write_default_style(&style_file, version));
    }
    let indent = match std::fs::read_to_string(&style_file)
        .map_err(anyhow::Error::from)
        .and_then(|text| style::indent_of(&text))
    {
        Ok(indent) => indent,
        Err(e) => {
            said.push(Said::Problem(format!(
                "{}: {e:#} - its .sql left as they are",
                style_file.display()
            )));
            return said;
        }
    };
    said.extend(folder.files.iter().filter_map(|file| {
        lay_out_file(file, folder.kind, &style_file, &indent, formatter, parser)
    }));
    said
}

/// Writes the default style file and adds it to git where the folder is in a work tree.
fn write_default_style(file: &Path, version: &str) -> Vec<Said> {
    let written = style::default_text(version).and_then(|text| {
        std::fs::write(file, text).with_context(|| format!("writing {}", file.display()))
    });
    if let Err(e) = written {
        return vec![Said::Problem(format!("{e:#}"))];
    }
    match add_to_git(file) {
        Ok(added) => vec![Said::StyleWritten {
            file: file.to_path_buf(),
            added,
        }],
        Err(e) => vec![
            Said::StyleWritten {
                file: file.to_path_buf(),
                added: false,
            },
            Said::Problem(format!("{e:#}")),
        ],
    }
}

/// Adds `file` to git's index when it is in a work tree: whether it was in one.
fn add_to_git(file: &Path) -> Result<bool> {
    let dir = file.parent().context("the style file's folder")?;
    let here = std::path::absolute(dir).with_context(|| format!("reading {}", dir.display()))?;
    if crate::base::repository_root(&here).is_none() {
        return Ok(false);
    }
    let name = file.file_name().context("the style file's name")?;
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .arg("add")
        .arg("--")
        .arg(name)
        .output()
        .context("git is needed to add the style file")?;
    if !out.status.success() {
        bail!(
            "git add {} failed: {}",
            file.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(true)
}

/// One file laid out, or said why not; `None` where it is laid out already.
fn lay_out_file(
    file: &Path,
    kind: Kind,
    style_file: &Path,
    indent: &str,
    formatter: &SqlFormatter,
    parser: &dyn SqlParser,
) -> Option<Said> {
    let left = |why: String| {
        Some(Said::Left {
            file: file.to_path_buf(),
            why,
        })
    };
    let old = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => return left(format!("it cannot be read: {e}")),
    };
    let formatted = match formatter.lay_out(style_file, file) {
        Ok(text) => text,
        Err(e) => return left(format!("the formatter cannot read it: {e:#}")),
    };
    let new = match concat::lay_out_concats(&formatted, indent) {
        Ok(text) => text,
        Err(why) => return left(why),
    };
    if let Some(why) = unsafe_to_write(&old, &new) {
        return left(why.to_string());
    }
    if new == old {
        return None;
    }
    if let Some(why) = would_not_parse(&old, &new, |text| as_run(kind, file, text), parser) {
        return left(why);
    }
    match write_whole(file, &new) {
        Ok(()) => Some(Said::LaidOut(file.to_path_buf())),
        Err(e) => left(format!("it cannot be written: {e:#}")),
    }
}

/// Why `new` must not take the place of `old`: its header comment (the `--` lines it begins with, which
/// tad reads as a statement's usage) would change, or nothing would be left of it.
fn unsafe_to_write(old: &str, new: &str) -> Option<&'static str> {
    if header(old) != header(new) {
        return Some("its header comment would change");
    }
    if new.trim().is_empty() && !old.trim().is_empty() {
        return Some("nothing would be left of it");
    }
    None
}

/// A statement's text as tad gives it to the engine: each `$NAME` written as a literal of its type (here a
/// stand-in), since `INTERVAL $n DAY` parses only once `$n` is a literal. A text whose header does not read
/// as a statement's is checked as it is.
fn as_run(kind: Kind, file: &Path, text: &str) -> String {
    let name = file
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    crate::statements::parse(kind, &name, text)
        .and_then(|s| s.with_stand_ins())
        .unwrap_or_else(|_| text.to_string())
}

/// Why `new` must not take the place of `old` as DuckDB's parser sees them: `new` does not parse, or
/// whether it does cannot be known. A file that did not parse either is said as such.
fn would_not_parse(
    old: &str,
    new: &str,
    as_run: impl Fn(&str) -> String,
    parser: &dyn SqlParser,
) -> Option<String> {
    let said = match parser.parse(&as_run(new)) {
        Ok(Parsed::Parses) => return None,
        Ok(Parsed::Fails(said)) => said,
        Err(e) => return Some(format!("its layout could not be checked to parse: {e:#}")),
    };
    Some(match parser.parse(&as_run(old)) {
        Ok(Parsed::Fails(was)) => format!("it does not parse in DuckDB as it is: {was}"),
        _ => format!("the formatter's layout would not parse in DuckDB: {said}"),
    })
}

/// The `--` lines a text begins with.
fn header(text: &str) -> Vec<&str> {
    text.lines()
        .take_while(|l| l.trim_start().starts_with("--"))
        .collect()
}

/// Writes `text` over `file` whole: to a file beside it, which takes the permissions of `file`, then
/// renamed into place - a reader sees the old file or the new, never half.
fn write_whole(file: &Path, text: &str) -> Result<()> {
    let name = file.file_name().context("a file's name")?.to_string_lossy();
    let beside = file.with_file_name(format!(".{name}.tad-fmt-{}", std::process::id()));
    std::fs::write(&beside, text)?;
    let placed = std::fs::metadata(file)
        .and_then(|m| std::fs::set_permissions(&beside, m.permissions()))
        .and_then(|()| std::fs::rename(&beside, file));
    if placed.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    Ok(placed?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_to_the_header_comment_is_never_written() {
        let old = "-- one\n-- two\nSELECT 1;\n";
        assert_eq!(unsafe_to_write(old, "-- one\n-- two\nSELECT\n  1;\n"), None);
        assert!(unsafe_to_write(old, "-- one\n-- 2\nSELECT 1;\n").is_some());
        assert!(unsafe_to_write(old, "-- one\nSELECT 1;\n").is_some());
        assert!(unsafe_to_write(old, "SELECT 1;\n").is_some());
    }

    #[test]
    fn nothing_left_of_a_file_is_never_written() {
        assert!(unsafe_to_write("SELECT 1;\n", "\n").is_some());
        assert_eq!(unsafe_to_write("\n", "\n"), None);
    }

    #[test]
    fn what_is_said_reads_as_one_line_each() {
        let said = [
            Said::StyleWritten {
                file: PathBuf::from("./queries/.sql-formatter.json"),
                added: true,
            },
            Said::LaidOut(PathBuf::from("queries/next.sql")),
            Said::Left {
                file: PathBuf::from("records/turn.sql"),
                why: "the formatter cannot read it: error".to_string(),
            },
        ];
        let lines: Vec<String> = said.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            lines,
            [
                "style: queries/.sql-formatter.json written and added to git",
                "laid out: queries/next.sql",
                "left as it is: records/turn.sql - the formatter cannot read it: error",
            ]
        );
    }
}
