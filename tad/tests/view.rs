//! The web viewer (research tad-web-viewer, decision 2026-12-11-tad-view-in-the-browser): `tad view build
//! DIR` writes a plain static folder - the base's files as they are, the viewer, and a manifest tad made
//! from the declaration - that any static host serves and the reader's browser asks with DuckDB-Wasm.
mod common;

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
    // and it is the very script tad sql runs - load_script - named by the folder's relative paths, whole
    let declared: tad::Declaration =
        toml::from_str(&std::fs::read_to_string(at.join("tables.toml")).unwrap()).unwrap();
    assert_eq!(
        load,
        tad::sql::load_script(&at.join("data"), Path::new("data"), &declared)
    );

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

/// `tad view build .` in the base itself, or with --data elsewhere into a folder that is the base's: it
/// would write the page into the base and remove or overwrite its tables. It is refused and nothing moves.
#[test]
fn view_build_refuses_the_folder_the_base_is_in() {
    let at = temp("own");
    base(&at);
    std::fs::write(at.join("data/stray.json"), "kept\n").unwrap();
    let before = std::fs::read(at.join("data/items.json")).unwrap();

    let o = tad(&at, &["view", "build", "."]);
    assert!(
        !o.status.success() && said(&o).contains("base's own folder"),
        "{}",
        said(&o)
    );
    let o = tad(&at, &["view", "build", "data"]);
    assert!(
        !o.status.success() && said(&o).contains("data folder"),
        "{}",
        said(&o)
    );

    assert!(!at.join("index.html").exists() && !at.join("tad-view.json").exists());
    assert_eq!(
        std::fs::read(at.join("data/stray.json")).unwrap(),
        b"kept\n"
    );
    assert_eq!(std::fs::read(at.join("data/items.json")).unwrap(), before);
    std::fs::remove_dir_all(at).unwrap();
}

/// `tad view serve DIR`: the folder over HTTP on this machine, each file with the type a browser needs to
/// run it (a worker will not start from a wrong one, and a module is refused as text/plain), and nothing
/// outside the folder: a request is sent as written, `..` and its encodings, and a link out of the folder.
#[test]
fn view_serve_gives_the_folder_over_http_and_nothing_outside_it() {
    let at = temp("serve-base");
    let site = temp("serve-site");
    base(&at);
    let _ = std::fs::remove_dir_all(&site);
    let out = site.join("viewer");
    let o = tad(&at, &["view", "build", out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", said(&o));
    std::fs::write(out.join("engine.wasm"), b"\0asm\x01\0\0\0").unwrap();
    std::fs::write(site.join("secret.txt"), "not for the web\n").unwrap();
    std::fs::write(out.join(".env"), "SECRET=1\n").unwrap();
    std::fs::create_dir_all(out.join(".git")).unwrap();
    std::fs::write(out.join(".git/config"), "SECRET=2\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(site.join("secret.txt"), out.join("leak.txt")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(out.join("data/items.json"), out.join("inside.json")).unwrap();

    let served = common::Served::start(&at, &[out.to_str().unwrap()], &[]);
    assert!(
        served.url.starts_with("http://127.0.0.1:"),
        "{}",
        served.url
    );

    // each file, with its type and its bytes
    for (path, content_type, file) in [
        ("/", "text/html; charset=utf-8", "index.html"),
        ("/index.html", "text/html; charset=utf-8", "index.html"),
        ("/view.js", "text/javascript; charset=utf-8", "view.js"),
        ("/tad-view.json", "application/json", "tad-view.json"),
        ("/data/items.json", "application/json", "data/items.json"),
        ("/engine.wasm", "application/wasm", "engine.wasm"),
        // a link that stays inside the folder is a file of it
        ("/inside.json", "application/json", "data/items.json"),
        // a query and a fragment are not part of the name
        (
            "/data/items.json?x=1#y",
            "application/json",
            "data/items.json",
        ),
    ] {
        let r = served.get(path);
        assert_eq!(r.status, 200, "{path}");
        assert_eq!(r.header("content-type"), Some(content_type), "{path}");
        assert_eq!(r.body, std::fs::read(out.join(file)).unwrap(), "{path}");
    }
    // the page loads from a plain static host: no COOP/COEP is asked of this one either
    assert!(served
        .get("/")
        .headers
        .iter()
        .all(|(k, _)| !k.starts_with("cross-origin")));

    // HEAD says what GET would, without the body; a write is not served
    let head = served.ask("HEAD /tad-view.json HTTP/1.1");
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
    assert_eq!(
        head.header("content-length"),
        Some(
            std::fs::metadata(out.join("tad-view.json"))
                .unwrap()
                .len()
                .to_string()
                .as_str()
        )
    );
    assert_eq!(served.ask("POST /index.html HTTP/1.1").status, 405);

    // not there; and not outside the folder, however it is written
    assert_eq!(served.get("/nothing.json").status, 404);
    for path in [
        "/../secret.txt",
        "/data/../../secret.txt",
        "/%2e%2e/secret.txt",
        "/%2E%2E%2Fsecret.txt",
        "/data/%2e%2e/%2e%2e/secret.txt",
        "/..%2fsecret.txt",
        "/data\\..\\..\\secret.txt",
        "/leak.txt",
        "/%00",
    ] {
        let r = served.get(path);
        assert!(
            (400..500).contains(&r.status) && !r.text().contains("not for the web"),
            "{path}: {} {}",
            r.status,
            r.text()
        );
    }
    // a request that is not one
    assert_eq!(served.ask("GET index.html HTTP/1.1").status, 400);

    // what a folder keeps for itself is not for the web
    for path in ["/.env", "/.git/config", "/data/.hidden"] {
        let r = served.get(path);
        assert_eq!(r.status, 404, "{path}");
        assert!(!r.text().contains("SECRET"), "{path}");
    }
    // a refusal to a HEAD has no body either
    let refused = served.ask("HEAD /nothing.json HTTP/1.1");
    assert_eq!(refused.status, 404);
    assert!(refused.body.is_empty());

    // a Host that is not this machine's - a page of another site, its name rebound to 127.0.0.1 - is not
    // answered; this machine's own names are, and a request with none is not one
    let with_host = |host: &str| {
        served.send(&format!(
            "GET /tad-view.json HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        ))
    };
    let port = served.host().rsplit(':').next().unwrap().to_string();
    for refused in [
        "evil.example".to_string(),
        format!("evil.example:{port}"),
        format!("127.0.0.1:{}", port.parse::<u16>().unwrap() ^ 1),
    ] {
        let r = with_host(&refused);
        assert_eq!(r.status, 403, "{refused}");
        assert!(!r.text().contains("tables"), "{refused}");
    }
    for ok in [format!("localhost:{port}"), format!("127.0.0.1:{port}")] {
        assert_eq!(with_host(&ok).status, 200, "{ok}");
    }
    assert_eq!(
        served
            .send("GET /tad-view.json HTTP/1.1\r\nConnection: close\r\n\r\n")
            .status,
        400
    );

    drop(served);
    for d in [&at, &site] {
        std::fs::remove_dir_all(d).unwrap();
    }
}

/// With no DIR, `tad view serve` builds the base into a scratch folder and serves that: the page, its
/// manifest and the tables as they are in git.
#[test]
fn view_serve_with_no_folder_builds_the_base_and_serves_it() {
    let at = temp("serve-default");
    let scratch = temp("serve-default-tmp");
    base(&at);
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();

    // the scratch folder is the user's own, under TAD_HOME: the test's, not the machine's
    let served = common::Served::start(&at, &[], &[("TAD_HOME", &scratch)]);
    let manifest: serde_json::Value =
        serde_json::from_str(&served.get("/tad-view.json").text()).unwrap();
    assert_eq!(manifest["tables"][0]["name"], "items");
    assert_eq!(
        served.get("/data/items.json").body,
        std::fs::read(at.join("data/items.json")).unwrap()
    );
    assert_eq!(served.get("/").status, 200);
    drop(served);

    // and the address is the person's to choose: a port of their own
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let listen = format!("127.0.0.1:{port}");
    let served = common::Served::start(&at, &["--listen", &listen], &[("TAD_HOME", &scratch)]);
    assert_eq!(served.url, format!("http://{listen}/"));
    assert_eq!(served.get("/tad-view.json").status, 200);
    drop(served);

    // and where it is: one folder of the user's, theirs alone, named by a hash of the base's place
    use std::os::unix::fs::PermissionsExt;
    let folders: Vec<_> = std::fs::read_dir(scratch.join("view"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(folders.len(), 1, "{folders:?}");
    assert_eq!(
        std::fs::metadata(scratch.join("view"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );

    for d in [&at, &scratch] {
        std::fs::remove_dir_all(d).unwrap();
    }
}
