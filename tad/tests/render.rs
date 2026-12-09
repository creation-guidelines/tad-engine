//! render's exact output, guarded in tad itself (backlog render-output-guarded): two small bases in
//! `tests/render/` are rendered to md and rst and compared, byte for byte, with the pages beside them.
//! Those pages were captured from tad 0.13.0's own render (`tad render --docs pages --format md,rst`
//! run in each base), never typed. `found` has no presentation, so every page is the one tad finds on
//! its own: about, a plain table, a log, a support matrix, sources cited through a link table,
//! relations. `declared` names its site and pages: groups, order, shown fields, a list.
//!
//! When a change to render is meant, re-capture the pages the same way and read the diff.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const BASES: [&str; 2] = ["found", "declared"];

fn base(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/render")
        .join(name)
}

/// A fresh folder for one render's pages.
fn out(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tad-render-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Starts `tad render` in `base`, writing md and rst into `docs`.
fn start_render(base: &Path, docs: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_tad"))
        .args(["render", "--format", "md,rst", "--docs"])
        .arg(docs)
        .current_dir(base)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn finish(c: Child) {
    let o = c.wait_with_output().unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

/// Every file in `dir`, by name, with its text.
fn pages(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&p).unwrap())
        })
        .collect()
}

fn assert_same_pages(want: &Path, got: &Path) {
    let (want, got) = (pages(want), pages(got));
    assert_eq!(
        want.keys().collect::<Vec<_>>(),
        got.keys().collect::<Vec<_>>(),
        "the same pages"
    );
    for (name, text) in &want {
        assert_eq!(&got[name], text, "{name} differs from its captured page");
    }
}

#[test]
fn each_base_renders_its_captured_pages() {
    for name in BASES {
        let docs = out(name);
        finish(start_render(&base(name), &docs));
        assert_same_pages(&base(name).join("pages"), &docs);
        std::fs::remove_dir_all(&docs).unwrap();
    }
}

#[test]
fn renders_at_once_give_the_same_pages() {
    let runs: Vec<(&str, PathBuf, Child)> = BASES
        .iter()
        .flat_map(|name| ["a", "b"].map(|run| (*name, out(&format!("{name}-{run}")))))
        .map(|(name, docs)| {
            let c = start_render(&base(name), &docs);
            (name, docs, c)
        })
        .collect();
    let done: Vec<(&str, PathBuf)> = runs
        .into_iter()
        .map(|(name, docs, c)| {
            finish(c);
            (name, docs)
        })
        .collect();
    for (name, docs) in &done {
        assert_same_pages(&base(name).join("pages"), docs);
    }
    for (_, docs) in done {
        std::fs::remove_dir_all(docs).unwrap();
    }
}
