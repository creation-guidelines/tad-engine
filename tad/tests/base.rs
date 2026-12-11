//! tad, run anywhere inside a repository, finds its base by itself (decision
//! 2026-12-02-a-base-may-live-in-a-folder): a scratch repository whose base lives in `knowledge-base/`,
//! named by `tad.toml`, asked from its root and from a folder inside it.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TABLES: &str = r#"[tables.items]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "status", type = "string" }]
"#;

const QUERY: &str = "-- Every item.\nSELECT id, status FROM items ORDER BY id;\n";

/// A scratch repository: `.git`, the base in `knowledge-base/` with one table, one row and one named
/// query, a code folder `src/deep` beside it, and `tad.toml` at the root naming `base`.
fn repository(name: &str, base: &str) -> PathBuf {
    let r = std::env::temp_dir().join(format!("tad-base-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    let kb = r.join("knowledge-base");
    for d in [
        r.join(".git"),
        r.join("src/deep"),
        kb.join("data"),
        kb.join("queries"),
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(kb.join("tables.toml"), TABLES).unwrap();
    std::fs::write(
        kb.join("data/items.json"),
        "{\"id\":\"a\",\"status\":\"open\"}\n",
    )
    .unwrap();
    std::fs::write(kb.join("queries/items.sql"), QUERY).unwrap();
    std::fs::write(r.join("tad.toml"), format!("base = \"{base}\"\n")).unwrap();
    r
}

/// tad, run in `from`; `tad q` asks the real engine, as tad finds it (CI installs it with `tad engine`).
fn tad(from: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tad"))
        .args(args)
        .current_dir(from)
        .output()
        .unwrap()
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn the_base_in_a_folder_is_found_from_the_root_and_from_inside() {
    let r = repository("found", "knowledge-base");
    for from in [r.clone(), r.join("src/deep"), r.join("knowledge-base/data")] {
        let check = tad(&from, &["check"]);
        assert!(
            check.status.success(),
            "{}: {}",
            from.display(),
            said(&check)
        );
        assert!(
            said(&check).contains("all is well: 1 tables, 1 rows"),
            "{}: {}",
            from.display(),
            said(&check)
        );

        let q = tad(&from, &["q", "items", "--format", "csv"]);
        assert!(q.status.success(), "{}: {}", from.display(), said(&q));
        assert_eq!(
            String::from_utf8_lossy(&q.stdout).trim(),
            "id,status\na,open",
            "{}",
            from.display()
        );
    }
    std::fs::remove_dir_all(&r).unwrap();
}

/// A program or an agent reads tad's output through a pipe, not a terminal: rows come as csv when no
/// --format is given (backlog compact-query-output), and --format still wins.
#[test]
fn rows_read_through_a_pipe_are_csv_unless_a_format_is_given() {
    let r = repository("piped", "knowledge-base");
    let q = tad(&r, &["q", "items"]);
    assert!(q.status.success(), "{}", said(&q));
    assert_eq!(
        String::from_utf8_lossy(&q.stdout).trim(),
        "id,status\na,open"
    );

    let s = tad(&r, &["sql", "SELECT id FROM items"]);
    assert!(s.status.success(), "{}", said(&s));
    assert_eq!(String::from_utf8_lossy(&s.stdout).trim(), "id\na");

    let boxed = tad(&r, &["q", "items", "--format", "box"]);
    assert!(boxed.status.success(), "{}", said(&boxed));
    assert!(
        String::from_utf8_lossy(&boxed.stdout).contains('┌'),
        "{}",
        said(&boxed)
    );
    std::fs::remove_dir_all(&r).unwrap();
}

/// A statement that changes a table and returns rows: stdout holds the rows alone, the `changed:` line
/// goes to stderr (backlog changed-line-apart-from-rows; the review that found a csv parser reading it
/// as a row: `tad sql "UPDATE ...; SELECT * FROM items" | cat`).
#[test]
fn the_changed_line_goes_to_stderr_and_the_rows_stay_alone() {
    let r = repository("changed", "knowledge-base");
    let s = tad(
        &r,
        &[
            "sql",
            "UPDATE items SET status = 'done' WHERE id = 'a'; SELECT id, status FROM items",
        ],
    );
    assert!(s.status.success(), "{}", said(&s));
    assert_eq!(
        String::from_utf8_lossy(&s.stdout).trim(),
        "id,status\na,done"
    );
    assert_eq!(String::from_utf8_lossy(&s.stderr).trim(), "changed: items");
    std::fs::remove_dir_all(&r).unwrap();
}

#[test]
fn a_base_outside_the_repository_is_refused() {
    for base in ["../elsewhere", "/tmp"] {
        let r = repository("outside", base);
        let check = tad(&r.join("src"), &["check"]);
        assert!(!check.status.success(), "{base}: {}", said(&check));
        assert!(
            said(&check).contains("outside the repository"),
            "{base}: {}",
            said(&check)
        );
        std::fs::remove_dir_all(&r).unwrap();
    }
}

#[test]
fn init_names_a_folder_base_in_tad_toml_and_writes_nothing_for_a_root_base() {
    let r = std::env::temp_dir().join(format!("tad-base-init-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(r.join(".git")).unwrap();

    let at_root = tad(&r, &["init", "."]);
    assert!(at_root.status.success(), "{}", said(&at_root));
    assert!(!r.join("tad.toml").exists(), "{}", said(&at_root));

    let s = r.join("other");
    std::fs::create_dir_all(s.join(".git")).unwrap();
    let in_folder = tad(&s, &["init", "knowledge-base"]);
    assert!(in_folder.status.success(), "{}", said(&in_folder));
    let toml = std::fs::read_to_string(s.join("tad.toml")).unwrap();
    assert!(toml.contains("base = \"knowledge-base\""), "{toml}");
    let check = tad(&s, &["check"]);
    assert!(check.status.success(), "{}", said(&check));

    std::fs::remove_dir_all(&r).unwrap();
}

/// A base in a folder gets its pin and its workflow at the repository's root, where GitHub reads a
/// workflow (backlog init-in-a-folder); the workflow's steps then run at the root, tad finding the base.
/// Asked from a folder inside the repository, the root is still the repository's.
#[test]
fn init_in_a_folder_puts_the_pin_and_the_workflow_at_the_root() {
    let r = std::env::temp_dir().join(format!("tad-base-init-root-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(r.join(".git")).unwrap();
    std::fs::create_dir_all(r.join("src")).unwrap();

    let init = tad(&r.join("src"), &["init", "../knowledge-base"]);
    assert!(init.status.success(), "{}", said(&init));
    assert!(r.join("knowledge-base/tables.toml").is_file());
    assert!(r.join("bin/install-tad.sh").is_file(), "{}", said(&init));
    assert!(r.join(".github/workflows/tad.yml").is_file());
    assert!(!r.join("knowledge-base/bin").exists());
    assert!(!r.join("knowledge-base/.github").exists());
    assert!(
        said(&init).contains("at the repository's root"),
        "{}",
        said(&init)
    );

    // the workflow's steps, as it runs them: at the root, with no cd
    for step in [&["check"][..], &["canon"]] {
        let o = tad(&r, step);
        assert!(o.status.success(), "{step:?}: {}", said(&o));
    }

    // init again: the files at the root count as there, and nothing is written
    let again = tad(&r, &["init", "knowledge-base"]);
    assert!(!again.status.success(), "{}", said(&again));
    std::fs::remove_dir_all(&r).unwrap();
}

/// A tad.toml that does not read stops init before it writes anything (it was pages.rs's, kept when
/// the pages went: decision 2026-12-11-tad-drops-render).
#[test]
fn init_under_a_tad_toml_that_does_not_read_writes_nothing() {
    let r = repository("init-bad", "knowledge-base");
    std::fs::write(r.join("tad.toml"), "base = 3\n").unwrap();
    std::fs::remove_dir_all(r.join("knowledge-base")).unwrap();
    let init = tad(&r, &["init", "knowledge-base"]);
    assert!(!init.status.success(), "{}", said(&init));
    assert!(!r.join("knowledge-base").exists(), "{}", said(&init));
    assert!(!r.join("bin").exists(), "{}", said(&init));
    std::fs::remove_dir_all(&r).unwrap();
}

/// A DIR that leads out of the repository - by `..` or by a link - is not a folder of it: nothing is
/// written into the repository the command was run in (found in review: the root files went there).
#[test]
fn init_of_a_folder_outside_the_repository_writes_nothing_into_it() {
    let top = std::env::temp_dir().join(format!("tad-base-init-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let repo = top.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(top.join("linked")).unwrap();
    std::os::unix::fs::symlink(top.join("linked"), repo.join("kb")).unwrap();

    for dir in ["../outside", "kb"] {
        let init = tad(&repo, &["init", dir]);
        assert!(init.status.success(), "{dir}: {}", said(&init));
        assert!(!repo.join("bin").exists(), "{dir}: {}", said(&init));
        assert!(!repo.join(".github").exists(), "{dir}: {}", said(&init));
        assert!(!repo.join("tad.toml").exists(), "{dir}: {}", said(&init));
    }
    assert!(top.join("outside/.github/workflows/tad.yml").is_file());
    assert!(top.join("linked/bin/install-tad.sh").is_file());
    std::fs::remove_dir_all(&top).unwrap();
}

/// Below a root that is a base itself (a tables.toml there), tad finds the root's base from the root:
/// a workflow there would check that one, so the new base keeps its files in its folder.
#[test]
fn init_below_a_root_base_keeps_its_files_in_its_folder() {
    let r = std::env::temp_dir().join(format!("tad-base-init-under-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(r.join(".git")).unwrap();
    std::fs::write(r.join("tables.toml"), "").unwrap();
    let init = tad(&r, &["init", "kb"]);
    assert!(init.status.success(), "{}", said(&init));
    assert!(
        r.join("kb/.github/workflows/tad.yml").is_file(),
        "{}",
        said(&init)
    );
    assert!(!r.join("bin").exists());
    std::fs::remove_dir_all(&r).unwrap();
}

/// Beside a tad.toml that names another base, the workflow at the root would check that one: the new
/// base keeps its pin and workflow in its own folder, as before.
#[test]
fn init_beside_another_named_base_keeps_its_files_in_its_folder() {
    let r = repository("init-second", "knowledge-base");
    let init = tad(&r, &["init", "second"]);
    assert!(init.status.success(), "{}", said(&init));
    assert!(
        r.join("second/bin/install-tad.sh").is_file(),
        "{}",
        said(&init)
    );
    assert!(r.join("second/.github/workflows/tad.yml").is_file());
    assert!(!r.join("bin").exists() && !r.join(".github/workflows").exists());
    std::fs::remove_dir_all(&r).unwrap();
}
