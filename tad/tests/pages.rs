//! A base whose table pages are made on demand (decision 2026-12-08-pages-on-demand-by-key, asked by
//! grenudi/ideal-knowledge-base's upstream item render-off-by-key): `pages = "on-demand"` in the root
//! `tad.toml` makes `tad render` write nothing, while `tad render --docs DIR` still renders into DIR and
//! check and canon do as they always did.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TABLES: &str = r#"[tables.items]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "status", type = "string" }]
"#;

/// A scratch repository: `.git`, a base in `knowledge-base/` with one table and one row, and `tad.toml`
/// at the root holding `toml`.
fn repository(name: &str, toml: &str) -> PathBuf {
    let r = std::env::temp_dir().join(format!("tad-pages-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    let kb = r.join("knowledge-base");
    for d in [r.join(".git"), kb.join("data")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(kb.join("tables.toml"), TABLES).unwrap();
    std::fs::write(
        kb.join("data/items.json"),
        "{\"id\":\"a\",\"status\":\"open\"}\n",
    )
    .unwrap();
    std::fs::write(r.join("tad.toml"), toml).unwrap();
    r
}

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
fn on_demand_render_writes_nothing_and_with_docs_renders_there() {
    let r = repository(
        "on-demand",
        "base = \"knowledge-base\"\npages = \"on-demand\"\n",
    );
    for from in [r.clone(), r.join("knowledge-base/data")] {
        let render = tad(&from, &["render"]);
        assert!(render.status.success(), "{}", said(&render));
        assert!(said(&render).contains("on demand"), "{}", said(&render));
        assert!(!r.join("knowledge-base/docs").exists(), "{}", said(&render));
    }

    let pages = r.join("pages");
    let render = tad(&r, &["render", "--docs", pages.to_str().unwrap()]);
    assert!(render.status.success(), "{}", said(&render));
    assert!(pages.join("items.md").is_file(), "{}", said(&render));
    assert!(!r.join("knowledge-base/docs").exists());

    for args in [&["check"][..], &["canon"]] {
        let o = tad(&r, args);
        assert!(o.status.success(), "{args:?}: {}", said(&o));
    }
    std::fs::remove_dir_all(&r).unwrap();
}

#[test]
fn kept_pages_and_no_key_render_into_docs_as_before() {
    for toml in [
        "base = \"knowledge-base\"\n",
        "base = \"knowledge-base\"\npages = \"kept\"\n",
    ] {
        let r = repository("kept", toml);
        let render = tad(&r, &["render"]);
        assert!(render.status.success(), "{toml}: {}", said(&render));
        assert!(
            r.join("knowledge-base/docs/items.md").is_file(),
            "{toml}: {}",
            said(&render)
        );
        std::fs::remove_dir_all(&r).unwrap();
    }
}

#[test]
fn a_base_at_the_root_reads_the_key_too() {
    let r = repository("root", "pages = \"on-demand\"\n");
    let kb = r.join("knowledge-base");
    for f in ["tables.toml", "data"] {
        std::fs::rename(kb.join(f), r.join(f)).unwrap();
    }
    let render = tad(&r, &["render"]);
    assert!(render.status.success(), "{}", said(&render));
    assert!(!r.join("docs").exists(), "{}", said(&render));
    std::fs::remove_dir_all(&r).unwrap();
}

#[test]
fn a_value_it_does_not_know_is_refused() {
    let r = repository("unknown", "base = \"knowledge-base\"\npages = \"off\"\n");
    let render = tad(&r, &["render"]);
    assert!(!render.status.success(), "{}", said(&render));
    assert!(
        said(&render).contains("tad.toml") && said(&render).contains("off"),
        "{}",
        said(&render)
    );
    assert!(!r.join("knowledge-base/docs").exists());
    std::fs::remove_dir_all(&r).unwrap();
}

#[test]
fn init_under_an_on_demand_key_renders_no_pages() {
    let r = repository("init", "pages = \"on-demand\"\n");
    std::fs::remove_dir_all(r.join("knowledge-base")).unwrap();
    let init = tad(&r, &["init", "knowledge-base"]);
    assert!(init.status.success(), "{}", said(&init));
    assert!(r.join("knowledge-base/tables.toml").is_file());
    assert!(!r.join("knowledge-base/docs").exists(), "{}", said(&init));
    std::fs::remove_dir_all(&r).unwrap();
}

#[test]
fn init_under_a_key_that_does_not_read_writes_nothing() {
    let r = repository("init-bad", "pages = \"off\"\n");
    std::fs::remove_dir_all(r.join("knowledge-base")).unwrap();
    let init = tad(&r, &["init", "knowledge-base"]);
    assert!(!init.status.success(), "{}", said(&init));
    assert!(!r.join("knowledge-base").exists(), "{}", said(&init));
    std::fs::remove_dir_all(&r).unwrap();
}

#[test]
fn with_tables_given_tad_toml_is_not_read_and_the_pages_are_kept() {
    // decision 2026-12-02-a-base-may-live-in-a-folder: --tables given looks for nothing
    let r = repository("tables-given", "pages = \"on-demand\"\n");
    let render = tad(
        &r,
        &[
            "render",
            "--tables",
            "knowledge-base/tables.toml",
            "--data",
            "knowledge-base/data",
        ],
    );
    assert!(render.status.success(), "{}", said(&render));
    assert!(r.join("docs/items.md").is_file(), "{}", said(&render));
    std::fs::remove_dir_all(&r).unwrap();
}

#[test]
fn a_path_through_dotdot_finds_the_repository_it_truly_leads_to() {
    // an on-demand repository beside a plain folder: init ../plain from inside the repository reads no
    // key, since plain is in no repository
    let r = repository("dotdot", "pages = \"on-demand\"\n");
    let outside = r.with_file_name(format!("tad-pages-dotdot-plain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    let to = format!("../{}/kb", outside.file_name().unwrap().to_str().unwrap());
    let init = tad(&r, &["init", &to]);
    assert!(init.status.success(), "{}", said(&init));
    assert!(outside.join("kb/docs").is_dir(), "{}", said(&init));
    std::fs::remove_dir_all(&r).unwrap();
    std::fs::remove_dir_all(&outside).unwrap();
}
