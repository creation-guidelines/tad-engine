//! The web viewer (research tad-web-viewer, decision 2026-12-11-tad-view-in-the-browser): `tad view build
//! DIR` writes a plain static folder - the base's files as they are, the viewer, and a manifest tad made
//! from the declaration - that any static host serves and the reader's browser asks with DuckDB-Wasm.
//! Waits on backlog tad-view-build; un-ignore it in that change.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A base with a reference across tables and a named query with a parameter.
fn base(at: &Path) {
    let _ = std::fs::remove_dir_all(at);
    std::fs::create_dir_all(at.join("data")).unwrap();
    std::fs::create_dir_all(at.join("queries")).unwrap();
    std::fs::write(
        at.join("tables.toml"),
        r#"[tables.items]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "status", type = "string", enum = ["open", "done"] }, { name = "source", type = "string" }, { name = "when", type = "date" }]

[tables.sources]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "title", type = "string", required = true }, { name = "url", type = "string", required = true }]

[[rules.references]]
field = "items.source"
to = ["sources"]
"#,
    )
    .unwrap();
    std::fs::write(
        at.join("data/items.json"),
        "{\"id\":\"a\",\"status\":\"open\",\"source\":\"s\",\"when\":\"2026-12-11\"}\n",
    )
    .unwrap();
    std::fs::write(
        at.join("data/sources.json"),
        "{\"id\":\"s\",\"title\":\"A source\",\"url\":\"https://example.org\"}\n",
    )
    .unwrap();
    std::fs::write(
        at.join("queries/by-status.sql"),
        "-- The items of one status.\n-- --status  string\nSELECT id FROM items WHERE status = $status;\n",
    )
    .unwrap();
}

fn tad(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tad"))
        .args(args)
        .current_dir(dir)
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

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("tad-view-{name}-{}", std::process::id()))
}

#[test]
#[ignore = "waits on backlog tad-view-build"]
fn view_build_writes_a_static_folder_the_browser_asks_as_tad_sql_does() {
    let at = temp("base");
    let out = temp("out");
    base(&at);
    let _ = std::fs::remove_dir_all(&out);

    let o = tad(&at, &["view", "build", out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", said(&o));

    // The data as it is in git, byte for byte: no export, no database file.
    for t in ["items", "sources"] {
        let file = format!("data/{t}.json");
        assert_eq!(
            std::fs::read(at.join(&file)).unwrap(),
            std::fs::read(out.join(&file)).unwrap(),
            "{file}"
        );
    }
    assert!(out.join("index.html").is_file());

    // The manifest is tad's model, made in Rust: the browser re-derives nothing.
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("tad-view.json")).unwrap()).unwrap();
    let load = manifest["load"].as_str().unwrap();
    assert!(
        load.contains("CREATE TABLE \"items\" (\"id\" VARCHAR, \"status\" VARCHAR, \"source\" VARCHAR, \"when\" DATE);"),
        "{load}"
    );
    // The same read_json tad sql runs, with a path relative to the folder, never one of this machine.
    assert!(
        load.contains("read_json('data/items.json', format = 'newline_delimited'"),
        "{load}"
    );
    assert!(!load.contains(at.to_str().unwrap()), "{load}");

    // Links follow the declared references.
    assert_eq!(manifest["references"][0]["field"], "items.source");
    assert_eq!(manifest["references"][0]["to"][0], "sources");

    // A named query with its parameter typed, its $NAME a variable the browser sets: no literal is spliced.
    let q = &manifest["queries"]["by-status"];
    assert_eq!(q["about"], "The items of one status.");
    assert_eq!(q["params"][0]["name"], "status");
    assert_eq!(q["params"][0]["type"], "VARCHAR");
    assert!(
        q["sql"].as_str().unwrap().contains("getvariable('status')"),
        "{q}"
    );

    // Built twice, the same folder: a CI or a hook can require it.
    let again = temp("again");
    let _ = std::fs::remove_dir_all(&again);
    let o = tad(&at, &["view", "build", again.to_str().unwrap()]);
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(
        std::fs::read(out.join("tad-view.json")).unwrap(),
        std::fs::read(again.join("tad-view.json")).unwrap()
    );

    for d in [&at, &out, &again] {
        std::fs::remove_dir_all(d).unwrap();
    }
}
