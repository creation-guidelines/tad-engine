//! A file written whole: the one way tad writes what a person keeps in a file of its own - a table's rows, a
//! statement's text, the copy of a table in a built folder. (The tools tad installs and the database file
//! `tad export` writes are placed by their own steps, which check what they place first.)
//!
//! What it gives: a reader, or a run killed mid-write, finds the old file or the new, never half of one. What
//! it does not, said where a caller would otherwise assume it:
//! - The new text is a file of its own, put in place of the old: other hard links to the old file keep the old
//!   text, and only the permission bits are carried over - not the owner, ACLs or extended attributes.
//! - The file is not written in place, so a folder the run may not write into refuses it even where the file
//!   itself could be written. The reverse is held: a file the run may not write (mode 0444 or 000) is refused,
//!   as it was when it was written in place (see [`write_whole`]).
//! - Nothing is synced: a kill leaves the old file or the new, a power cut may leave neither.
use anyhow::{bail, Context, Result};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes `bytes` over `file` whole: to a file of the run's own beside it (in the same folder, so that the
/// rename stays on one filesystem), which takes the permissions of `file` where there is one, then renamed
/// into place.
///
/// - A `file` the run may not write to - mode 0444 or 000, a folder - is refused before anything is made,
///   as `fs::write` refused it: the file is opened for writing, without truncating it, and closed.
/// - A `file` that is a link (a dangling one too) is written where it leads, the link left as it is.
/// - The file beside is made new (never over another) and removed on every failure after that; those a
///   killed run left behind, `.NAME.tad-PID-N` whose process is gone, are removed at the next write of
///   `NAME` - the one place that knows them.
pub(crate) fn write_whole(file: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
    let file = resolved(file)?;
    match OpenOptions::new().write(true).open(&file) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let name = file.file_name().context("a file's name")?.to_string_lossy();
    sweep_left_by_the_dead(&file, &name);
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let beside = file.with_file_name(format!(
        ".{name}{INFIX}{}-{}",
        std::process::id(),
        WRITES.fetch_add(1, Ordering::Relaxed)
    ));
    put(&beside, bytes.as_ref(), &file)
}

/// What follows `.NAME` in the name of a file beside: the run's own are `.NAME.tad-PID-N`.
const INFIX: &str = ".tad-";

/// Makes `beside` new with `bytes`, gives it the permissions of `file`, and renames it over `file`. Where
/// any of that fails after `beside` was made, it is removed; one that was there already is not ours, and is
/// left.
fn put(beside: &Path, bytes: &[u8], file: &Path) -> Result<()> {
    let mut made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(beside)?;
    let placed = made
        .write_all(bytes)
        .and_then(|()| keep_permissions(file, beside))
        .and_then(|()| std::fs::rename(beside, file));
    drop(made);
    if placed.is_err() {
        let _ = std::fs::remove_file(beside);
    }
    Ok(placed?)
}

/// Where `file` leads: a link followed to what it names, one that names nothing yet too.
fn resolved(file: &Path) -> Result<PathBuf> {
    let mut at = file.to_path_buf();
    for _ in 0..40 {
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => {
                let to = std::fs::read_link(&at)?;
                at = at.parent().unwrap_or(Path::new("")).join(to);
            }
            _ => return Ok(at),
        }
    }
    bail!("too many links to follow from {}", file.display())
}

/// `beside` takes the permissions of `file`; a `file` that is not there yet leaves it as it is made.
fn keep_permissions(file: &Path, beside: &Path) -> std::io::Result<()> {
    match std::fs::metadata(file) {
        Ok(m) => std::fs::set_permissions(beside, m.permissions()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Removes the files beside `file` that a run left when it was killed: `.NAME.tad-PID-N` (or fmt's earlier
/// `.NAME.tad-fmt-PID`) of a process that is gone. Best effort, and only where /proc says which processes
/// are alive; a name that is not one of these, and the files of the live, are left.
fn sweep_left_by_the_dead(file: &Path, name: &str) {
    if !Path::new("/proc/self").exists() {
        return;
    }
    let prefix = format!(".{name}{INFIX}");
    let Ok(folder) = std::fs::read_dir(file.parent().unwrap_or(Path::new("."))) else {
        return;
    };
    for entry in folder.flatten() {
        let found = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = found.strip_prefix(&prefix) else {
            continue;
        };
        let pid = rest.strip_prefix("fmt-").unwrap_or(rest);
        let pid: String = pid.chars().take_while(char::is_ascii_digit).collect();
        if pid.is_empty() || pid == std::process::id().to_string() {
            continue;
        }
        if !Path::new("/proc").join(&pid).exists() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tad-whole-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A pid no process has (above the kernel's largest).
    const GONE: &str = "2147483000";

    #[test]
    fn a_file_is_replaced_whole_keeping_its_permissions_and_leaving_nothing_beside_it() {
        let dir = folder("replace");
        let file = dir.join("items.json");
        std::fs::write(&file, "old\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        let before = std::fs::metadata(&file).unwrap().ino();
        write_whole(&file, "new\n").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new\n");
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_ne!(
            std::fs::metadata(&file).unwrap().ino(),
            before,
            "the new text is a file of its own, put in place"
        );
        assert_eq!(names(&dir), ["items.json"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_is_not_there_yet_is_made() {
        let dir = folder("made");
        let file = dir.join("items.json");
        write_whole(&file, b"{\"id\":\"a\"}\n").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"id\":\"a\"}\n");
        assert_eq!(names(&dir), ["items.json"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_link_is_written_where_it_leads_and_stays_a_link() {
        let dir = folder("link");
        std::fs::create_dir_all(dir.join("shared")).unwrap();
        let target = dir.join("shared/items.json");
        let link = dir.join("items.json");
        std::fs::write(&target, "old\n").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        write_whole(&link, "new\n").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new\n");
        assert_eq!(names(&dir.join("shared")), ["items.json"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// As `fs::write` did: it made the file the link names, and left the link.
    #[test]
    fn a_link_that_names_nothing_yet_makes_what_it_names_and_stays_a_link() {
        let dir = folder("dangling");
        std::fs::create_dir_all(dir.join("shared")).unwrap();
        let link = dir.join("items.json");
        std::os::unix::fs::symlink("shared/made.json", &link).unwrap();
        write_whole(&link, "new\n").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(
            std::fs::read_to_string(dir.join("shared/made.json")).unwrap(),
            "new\n"
        );
        assert_eq!(names(&dir.join("shared")), ["made.json"]);
        // a chain of links, and a loop
        std::os::unix::fs::symlink("items.json", dir.join("again.json")).unwrap();
        write_whole(&dir.join("again.json"), "chain\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("shared/made.json")).unwrap(),
            "chain\n"
        );
        std::os::unix::fs::symlink("loop-b", dir.join("loop-a")).unwrap();
        std::os::unix::fs::symlink("loop-a", dir.join("loop-b")).unwrap();
        assert!(write_whole(&dir.join("loop-a"), "x").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Mode 0444 and 000 refuse a write in place, and root's does not: a test of them that root cannot run
    /// says so on stderr.
    fn refused_as_a_file_the_run_may_not_write(mode: u32, dir: &Path) {
        let file = dir.join("items.json");
        std::fs::write(&file, "old\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        if OpenOptions::new().write(true).open(&file).is_ok() {
            eprintln!("SKIPPED: this process writes a file of mode {mode:o} (it runs as root)");
            return;
        }
        let e = write_whole(&file, "new\n").unwrap_err();
        assert_eq!(
            e.downcast_ref::<std::io::Error>().map(|e| e.kind()),
            Some(std::io::ErrorKind::PermissionDenied),
            "{e:#}"
        );
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old\n");
        assert_eq!(names(dir), ["items.json"], "nothing was made beside it");
    }

    #[test]
    fn a_read_only_file_is_refused_and_left_as_it_was() {
        let dir = folder("read-only");
        refused_as_a_file_the_run_may_not_write(0o444, &dir);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_with_no_permissions_is_refused_and_left_as_it_was() {
        let dir = folder("no-rights");
        refused_as_a_file_the_run_may_not_write(0o000, &dir);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_where_the_file_should_be_is_refused_and_left() {
        let dir = folder("folder");
        let file = dir.join("items.json");
        std::fs::create_dir_all(file.join("inside")).unwrap();
        assert!(write_whole(&file, "new\n").is_err());
        assert_eq!(names(&dir), ["items.json"]);
        assert!(file.join("inside").is_dir());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A write that fails once its file beside is made removes it - here the rename is refused, a folder
    /// being in the file's place - and one that was there already is not made over, nor removed.
    #[test]
    fn the_file_beside_is_made_new_and_removed_on_every_failure_after_it_was_made() {
        let dir = folder("beside");
        let file = dir.join("items.json");
        std::fs::create_dir_all(&file).unwrap();
        let beside = dir.join(".items.json.tad-1-0");
        assert!(put(&beside, b"new\n", &file).is_err());
        assert_eq!(
            names(&dir),
            ["items.json"],
            "the rename failed, and no file was left"
        );
        std::fs::write(&beside, "someone else's").unwrap();
        let e = put(&beside, b"new\n", &file).unwrap_err();
        assert_eq!(
            e.downcast_ref::<std::io::Error>().map(|e| e.kind()),
            Some(std::io::ErrorKind::AlreadyExists),
            "{e:#}"
        );
        assert_eq!(std::fs::read_to_string(&beside).unwrap(), "someone else's");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_a_killed_run_left_beside_a_file_is_removed_at_the_next_write_of_that_file() {
        if !Path::new("/proc/self").exists() {
            eprintln!("SKIPPED: no /proc to say which processes are gone");
            return;
        }
        let dir = folder("sweep");
        let file = dir.join("items.json");
        let parent = std::os::unix::process::parent_id();
        let own = std::process::id();
        let left = [
            format!(".items.json.tad-{GONE}-0"),
            format!(".items.json.tad-{GONE}-7"),
            format!(".items.json.tad-fmt-{GONE}"),
        ];
        let kept = [
            format!(".items.json.tad-{parent}-0"),
            format!(".items.json.tad-{own}-999999"),
            format!(".other.json.tad-{GONE}-0"),
            ".items.json.tad-fmt".to_string(),
            "items.json.tad-1-0".to_string(),
        ];
        for name in left.iter().chain(&kept) {
            std::fs::write(dir.join(name), "left").unwrap();
        }
        write_whole(&file, "new\n").unwrap();
        let mut expected: Vec<String> = kept.to_vec();
        expected.push("items.json".to_string());
        expected.sort();
        assert_eq!(names(&dir), expected);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
