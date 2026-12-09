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
