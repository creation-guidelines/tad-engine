//! Starting a bare database: what every tad database stands on, and nothing of a domain - the
//! declaration with no table yet, the folder of the tables, tad pinned to the release that started it
//! (bin/install-tad.sh, its checksum checked) and the check CI runs. It took the place of
//! text-as-data-template's scaffold (decision 2026-11-17-tad-init).
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// The schema of tables.toml at tad's release `version`: raw GitHub at its tag, the URL a declaration's
/// first line names (the canon's practice schema-from-the-types).
pub fn declaration_schema_url(version: &str) -> String {
    schema_from_types::raw_url(
        env!("CARGO_PKG_REPOSITORY"),
        &format!("tad-v{version}"),
        &format!("schema/{}", crate::DECLARATION_SCHEMA_FILE),
    )
}

/// Where a file of a bare database goes: in the base's own folder, or at the repository's root - where
/// GitHub reads a workflow and the pin is looked for (backlog init-in-a-folder).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Base,
    Root,
}

/// What a bare database is made of: where each file goes and what it holds; its tables.toml names, on its
/// first line, the schema of the release that started it.
pub fn files(version: &str) -> Vec<(Place, &'static str, String, bool)> {
    let tables = schema_from_types::named(
        schema_from_types::Format::Toml,
        include_str!("init/tables.toml"),
        &declaration_schema_url(version),
    )
    .expect("a TOML file takes a schema line");
    vec![
        (Place::Base, "tables.toml", tables, false),
        (Place::Base, "data/.gitkeep", String::new(), false),
        (
            Place::Root,
            "bin/install-tad.sh",
            include_str!("init/install-tad.sh").replace("@VERSION@", version),
            true,
        ),
        (
            Place::Root,
            ".github/workflows/tad.yml",
            include_str!("init/tad.yml").to_string(),
            false,
        ),
    ]
}

/// The folder the root's files go in for a base started in `dir`: the repository's root when `dir` is a
/// folder of it that the root's tad.toml names, or will name (there is none yet) - tad then finds the base
/// from the root, and the workflow's steps run there; `dir` itself otherwise (a base at the root, outside
/// a repository, beside a tad.toml naming another base, or below a root that is a base itself). `dir` is
/// read where it truly leads, a `..` or a link followed, as `tad.toml` names it.
fn root_files_folder(dir: &Path) -> Result<PathBuf> {
    let real = crate::base::real_path(dir)?;
    let Some(root) = crate::base::repository_root(&real) else {
        return Ok(dir.to_path_buf());
    };
    let rel = real.strip_prefix(&root).unwrap_or(Path::new(""));
    if rel.as_os_str().is_empty() {
        return Ok(dir.to_path_buf());
    }
    Ok(match crate::base::declared(&root)? {
        Some(named) if named == rel => root,
        // where the root holds a tables.toml, tad finds that base from the root, never this one
        None if !root.join(crate::base::FILE).exists() && !root.join("tables.toml").exists() => {
            root
        }
        _ => dir.to_path_buf(),
    })
}

/// Starts a bare database in `dir`, refusing - and writing nothing - where any of its files is there
/// already. Returns the paths written, the pages rendered from the empty declaration among them, so that
/// the check CI runs holds from the first commit - none where the repository's tad.toml makes its pages on
/// demand. For a base in a folder of a repository, the pin and the workflow go at the repository's root.
pub fn init(dir: &Path, version: &str) -> Result<Vec<String>> {
    // where the repository makes its pages on demand, a new base keeps none either; read first, so that
    // a tad.toml that does not read leaves nothing written
    let pages = crate::base::pages(dir)?;
    let root = root_files_folder(dir)?;
    let at_root = root.as_path() != dir;
    let folder = |place: Place| if place == Place::Root { &root } else { dir };
    let files = files(version);
    let there: Vec<String> = files
        .iter()
        .filter(|(place, p, _, _)| folder(*place).join(p).exists())
        .map(|(place, p, _, _)| folder(*place).join(p).display().to_string())
        .collect();
    if !there.is_empty() {
        bail!(
            "{} holds a database already ({} there): nothing was written",
            dir.display(),
            there.join(", ")
        );
    }
    let mut written = Vec::new();
    for (place, path, body, executable) in &files {
        let to = folder(*place).join(path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("making {}", parent.display()))?;
        }
        std::fs::write(&to, body).with_context(|| format!("writing {}", to.display()))?;
        #[cfg(unix)]
        if *executable {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755))?;
        }
        written.push(if at_root && *place == Place::Root {
            format!("{path} (at the repository's root)")
        } else {
            path.to_string()
        });
    }
    if pages == crate::base::Pages::OnDemand {
        return Ok(written);
    }
    let declaration: crate::Declaration = toml::from_str(include_str!("init/tables.toml"))?;
    crate::render::render(
        &dir.join("data"),
        &declaration,
        &dir.join("docs"),
        &["md".to_string()],
    )?;
    written.push("docs/".to_string());
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tad-init-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_bare_database_checks_out_and_pins_the_release_that_made_it() {
        let d = scratch("bare");
        let written = init(&d, "9.8.7").unwrap();
        assert!(written.contains(&"tables.toml".to_string()));
        let text = std::fs::read_to_string(d.join("tables.toml")).unwrap();
        assert_eq!(
            text.lines().next(),
            Some("#:schema https://raw.githubusercontent.com/creation-guidelines/tad-engine/tad-v9.8.7/schema/tables.schema.json")
        );
        let declaration: crate::Declaration = toml::from_str(&text).unwrap();
        assert!(declaration.tables.is_empty());
        let (rows, problems) = crate::check(&d.join("data"), &declaration).unwrap();
        assert_eq!((rows, problems.len()), (0, 0));
        let pin = std::fs::read_to_string(d.join("bin/install-tad.sh")).unwrap();
        assert!(pin.contains("TAD_VERSION:-9.8.7}"));
        assert!(!pin.contains("@VERSION@"));
        let ci = std::fs::read_to_string(d.join(".github/workflows/tad.yml")).unwrap();
        assert!(ci.contains("./bin/install-tad.sh") && ci.contains("tad check"));
        assert!(d.join("docs").is_dir());
        // what was rendered is what render writes again: the check CI runs holds from the first commit
        let before = std::fs::read_dir(d.join("docs")).unwrap().count();
        crate::render::render(
            &d.join("data"),
            &declaration,
            &d.join("docs"),
            &["md".into()],
        )
        .unwrap();
        assert_eq!(before, std::fs::read_dir(d.join("docs")).unwrap().count());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_place_that_holds_a_database_is_left_as_it_is() {
        let d = scratch("there");
        std::fs::write(d.join("tables.toml"), "[tables]\n# mine\n").unwrap();
        let e = init(&d, "1.0.0").unwrap_err().to_string();
        assert!(e.contains("tables.toml there"), "{e}");
        assert_eq!(
            std::fs::read_to_string(d.join("tables.toml")).unwrap(),
            "[tables]\n# mine\n"
        );
        assert!(!d.join("data").exists() && !d.join("bin").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
