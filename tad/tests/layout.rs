//! Where a base keeps its files, pinned from outside (remark tad-base-layout-typed-many-times): the layout
//! is a convention ikb and every consumer rely on, so what `tad init` writes and which files `check`, `canon`,
//! `set`, `export`, `view build` and `statements` read and write are listed here by name, byte for byte. A
//! refactor that gives the layout one owner moves none of them.
use std::path::{Path, PathBuf};
use std::process::Command;

const TABLES: &str = r#"[tables.items]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "status", type = "string" }]
"#;

/// A scratch folder, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("tad-layout-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Scratch(root)
    }

    fn write(&self, file: &str, text: &str) {
        let to = self.0.join(file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap()
    }

    /// Every file below the folder, as a path relative to it, in order.
    fn files(&self) -> Vec<String> {
        fn walk(dir: &Path, from: &Path, into: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    walk(&path, from, into);
                } else {
                    into.push(path.strip_prefix(from).unwrap().display().to_string());
                }
            }
        }
        let mut into = Vec::new();
        walk(&self.0, &self.0, &mut into);
        into.sort();
        into
    }

    /// Runs tad in the folder; what it said on stdout, and its exit code.
    fn tad(&self, args: &[&str]) -> (String, i32) {
        let o = Command::new(env!("CARGO_BIN_EXE_tad"))
            .args(args)
            .env_remove("TAD_HOME")
            .env_remove("TAD_DUCKDB")
            .current_dir(&self.0)
            .output()
            .unwrap();
        (
            String::from_utf8(o.stdout).unwrap(),
            o.status.code().unwrap(),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A base: the declaration, one table out of canonical form, one query, one record.
fn base(name: &str) -> Scratch {
    let s = Scratch::new(name);
    s.write("tables.toml", TABLES);
    s.write("data/items.json", "{\"status\":\"open\",\"id\":\"a\"}\n");
    s.write("queries/all.sql", "-- Every item.\nSELECT id FROM items;\n");
    s.write(
        "records/close.sql",
        "-- Close them.\nUPDATE items SET status = 'closed';\n",
    );
    s
}

#[test]
fn a_bare_init_writes_exactly_these_files() {
    let s = Scratch::new("init");
    let (said, code) = s.tad(&["init", "."]);
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        s.files(),
        [
            ".github/workflows/tad.yml",
            "bin/install-tad.sh",
            "data/.gitkeep",
            "tables.toml"
        ]
    );
    assert!(said.starts_with(
        "a bare database in .: tables.toml, data/.gitkeep, bin/install-tad.sh, .github/workflows/tad.yml\n"
    ));
}

#[test]
fn check_canon_and_set_read_and_write_data_table_json_and_nothing_else() {
    let s = base("rows");
    let before = s.files();
    assert_eq!(
        s.tad(&["check"]).0,
        "all is well: 1 tables, 1 rows, 2 statements\n"
    );
    assert_eq!(s.tad(&["canon"]).0, "canonical now: items\n");
    assert_eq!(
        s.read("data/items.json"),
        "{\"id\":\"a\",\"status\":\"open\"}\n"
    );
    assert_eq!(
        s.tad(&["set", "items", "--key", "b", "--set", "status=new"])
            .0,
        "added items/b\n"
    );
    assert_eq!(
        s.read("data/items.json"),
        "{\"id\":\"a\",\"status\":\"open\"}\n{\"id\":\"b\",\"status\":\"new\"}\n"
    );
    assert_eq!(s.files(), before, "no file was added or taken away");
    // the table is where `data/items.json` is: moved, the base has no rows; --data names another folder
    std::fs::create_dir(s.0.join("elsewhere")).unwrap();
    std::fs::rename(
        s.0.join("data/items.json"),
        s.0.join("elsewhere/items.json"),
    )
    .unwrap();
    assert_eq!(
        s.tad(&["check"]).0,
        "all is well: 1 tables, 0 rows, 2 statements\n"
    );
    assert_eq!(
        s.tad(&["check", "--data", "elsewhere"]).0,
        "all is well: 1 tables, 2 rows, 2 statements\n"
    );
}

#[test]
fn export_reads_data_table_json() {
    let s = base("export");
    let said = s.tad(&["export", "sqlite", "base.db"]).0;
    assert!(said.starts_with("base.db: 1 tables, 1 rows"), "{said}");
    assert_eq!(
        s.files(),
        [
            "base.db",
            "data/items.json",
            "queries/all.sql",
            "records/close.sql",
            "tables.toml"
        ]
    );
}

#[test]
fn statements_are_kept_in_queries_and_records() {
    let s = base("statements");
    assert_eq!(
        s.tad(&["statements"]).0,
        "queries/\n  all  - Every item.\nrecords/\n  close  - Close them.\n"
    );
    assert_eq!(s.tad(&["statements", "queries"]).0, "all\n");
    assert_eq!(s.tad(&["statements", "records"]).0, "close\n");
}

#[test]
fn view_build_writes_the_built_folders_own_layout_from_the_bases() {
    let s = base("view");
    let (said, code) = s.tad(&["view", "build", "site"]);
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        s.files()
            .into_iter()
            .filter(|f| f.starts_with("site/"))
            .collect::<Vec<_>>(),
        [
            "site/data/items.json",
            "site/index.html",
            "site/tad-view.json",
            "site/view.js"
        ]
    );
    assert_eq!(
        s.read("site/data/items.json"),
        s.read("data/items.json"),
        "the table's file as it is, byte for byte"
    );
    let manifest: serde_json::Value = serde_json::from_str(&s.read("site/tad-view.json")).unwrap();
    assert_eq!(manifest["tables"][0]["file"], "data/items.json");
    assert_eq!(manifest["queries"]["all"]["about"], "Every item.");
    assert!(manifest["load"]
        .as_str()
        .unwrap()
        .contains("read_json('data/items.json'"));
}
