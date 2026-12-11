//! The formatter tad fmt runs: sql-formatter, compiled by deno into one binary per platform and published
//! as an asset of this repository's release `sql-formatter-vVERSION` (workflow sql-formatter.yml). It is
//! installed the way tad's DuckDB is - into tad's own folder, downloaded and checked by fingerprint,
//! renamed into place whole - but on first use by `tad fmt`, not by `tad engine`. Its code is never in tad:
//! a pinned, fingerprinted subprocess (decision 2026-12-11-sql-laid-out-by-sql-formatter).
use crate::sql::{download, home, installed, place, Scratch};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The sql-formatter tad installs for itself.
pub const SQL_FORMATTER_VERSION: &str = "15.10.0";
/// (this machine's architecture, the release asset's platform, the SHA-256 of the asset - from the
/// release's SHA256SUMS)
const SQL_FORMATTER_ASSETS: [(&str, &str, &str); 2] = [
    (
        "x86_64",
        "x86_64-unknown-linux-gnu",
        "0008cc6c381b68131dddcf4e80f4135252489eeeb51f2e21dca347336f9ce8c7",
    ),
    (
        "aarch64",
        "aarch64-unknown-linux-gnu",
        "c1363140661b5731e875f86001a491eb83c9b6bc3f839372c7ac7a0db4f6de07",
    ),
];

/// Where tad's own sql-formatter lives once installed, under `tad_home` (see [`crate::sql`]'s home).
pub fn formatter_path(tad_home: Option<&Path>) -> PathBuf {
    home(tad_home)
        .join(format!("sql-formatter-{SQL_FORMATTER_VERSION}"))
        .join("sql-formatter")
}

/// Installs the pinned sql-formatter for this machine into tad's own folder - nothing when a whole install
/// is there already: downloaded into a folder of the run's own, checked against the fingerprint pinned
/// here, and only then renamed into place.
pub fn install_formatter(tad_home: Option<&Path>) -> Result<PathBuf> {
    let (_, platform, fingerprint) = SQL_FORMATTER_ASSETS
        .iter()
        .find(|(machine, ..)| *machine == std::env::consts::ARCH)
        .with_context(|| format!("no pinned sql-formatter for {}", std::env::consts::ARCH))?;
    let path = formatter_path(tad_home);
    if installed(&path) {
        return Ok(path);
    }
    let dir = path.parent().context("tad's folder")?.to_path_buf();
    std::fs::create_dir_all(&dir)?;
    let scratch = Scratch::new(&dir)?;
    let downloaded = scratch.join("sql-formatter");
    let url = format!(
        "{}/releases/download/sql-formatter-v{SQL_FORMATTER_VERSION}/sql-formatter-{SQL_FORMATTER_VERSION}-{platform}",
        env!("CARGO_PKG_REPOSITORY")
    );
    download("sql-formatter", &url, &downloaded, fingerprint)?;
    place(&scratch, &downloaded, &path)?;
    Ok(path)
}

/// A sql-formatter binary tad runs.
pub struct SqlFormatter {
    binary: PathBuf,
}

impl SqlFormatter {
    /// The binary named (TAD_SQL_FORMATTER), else tad's own where it is installed; `None` when neither is
    /// there. Installs nothing.
    pub fn at_hand(named: Option<&Path>, tad_home: Option<&Path>) -> Option<SqlFormatter> {
        let own = formatter_path(tad_home);
        named
            .map(Path::to_path_buf)
            .or_else(|| installed(&own).then_some(own))
            .map(|binary| SqlFormatter { binary })
    }

    /// The binary named (TAD_SQL_FORMATTER), else tad's own, installed now when it is not there yet.
    pub fn find(named: Option<&Path>, tad_home: Option<&Path>) -> Result<SqlFormatter> {
        if let Some(named) = named.filter(|n| !n.is_file()) {
            bail!(
                "TAD_SQL_FORMATTER names {}, which is not a file",
                named.display()
            );
        }
        if let Some(found) = SqlFormatter::at_hand(named, tad_home) {
            return Ok(found);
        }
        install_formatter(tad_home)
            .map(|binary| SqlFormatter { binary })
            .context("tad fmt needs sql-formatter and could not install it (name a binary in TAD_SQL_FORMATTER)")
    }

    /// `file` as the formatter lays it out under the style file `style`.
    pub fn lay_out(&self, style: &Path, file: &Path) -> Result<String> {
        let out = Command::new(&self.binary)
            .arg("-c")
            .arg(style)
            .arg(file)
            .output()
            .with_context(|| format!("starting {}", self.binary.display()))?;
        if !out.status.success() {
            bail!("{}", first_said(&String::from_utf8_lossy(&out.stderr)));
        }
        String::from_utf8(out.stdout).context("the formatter wrote what is not UTF-8")
    }
}

/// What the formatter said, as one line: its first line with a text, its colour codes taken out (it
/// prints the whole grammar it expected after that, which is no help to the reader).
fn first_said(stderr: &str) -> String {
    let mut plain = String::new();
    let mut chars = stderr.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for skipped in chars.by_ref() {
                if skipped.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(c);
        }
    }
    plain
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("the formatter failed and said nothing")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_own_place_is_under_tads_home_by_version() {
        assert_eq!(
            formatter_path(Some(Path::new("/h"))),
            Path::new("/h").join(format!(
                "sql-formatter-{SQL_FORMATTER_VERSION}/sql-formatter"
            ))
        );
    }

    #[test]
    fn what_it_said_is_its_first_line_without_colour() {
        let said = "\u{1b}[0m\u{1b}[1m\u{1b}[31merror\u{1b}[0m: Parse error at line 2\nUnexpected EOF\n  A \")\"\n";
        assert_eq!(first_said(said), "error: Parse error at line 2");
        assert_eq!(first_said(""), "the formatter failed and said nothing");
    }

    #[test]
    fn a_named_binary_is_used_and_nothing_is_there_without_one() {
        let nowhere = Path::new("/nonexistent-tad-home");
        assert!(SqlFormatter::at_hand(None, Some(nowhere)).is_none());
        let named = SqlFormatter::at_hand(Some(Path::new("/x/sql-formatter")), Some(nowhere));
        assert_eq!(named.unwrap().binary, Path::new("/x/sql-formatter"));
    }
}
