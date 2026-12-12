//! The built viewer, opened in a real browser (backlog tad-view-in-a-browser): `tad view build`, served by
//! `tad view serve`, opened in headless Firefox - the only browser that matters (the author, 2026-12-11) -
//! driven over WebDriver by geckodriver, with plain HTTP and serde_json: no client library, no Python, no
//! Node. What the page shows is held to what tad itself says: each table's row count to `tad sql`, each
//! named query without required parameters, every row of it, to `tad q`. For tad's own base (oco/) and for
//! both engines: the CDN's, and the folder's own (`--engine local`), where it is also shown that not one
//! request leaves this machine - Firefox is pointed at a proxy that records and refuses everything but
//! 127.0.0.1, and the same proxy is shown to catch the CDN's request when the page is asked for it.
//!
//! Where Firefox or geckodriver is not on the machine, the test says "not known yet" and passes: it claims
//! nothing it did not check. TAD_REQUIRE_FIREFOX=1 (set in CI) makes that a failure instead.
//! geckodriver is TAD_GECKODRIVER, else GECKOWEBDRIVER's folder (GitHub's runners), else the PATH.
mod common;

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---- the tools ---------------------------------------------------------------------------------------

fn on_path(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
}

/// geckodriver: named in TAD_GECKODRIVER, else in GECKOWEBDRIVER's folder, else on the PATH.
fn geckodriver() -> Option<PathBuf> {
    std::env::var_os("TAD_GECKODRIVER")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("GECKOWEBDRIVER")
                .map(|d| PathBuf::from(d).join("geckodriver"))
                .filter(|p| p.is_file())
        })
        .or_else(|| on_path("geckodriver"))
}

/// The tools the test drives, or why they are not there.
fn browser_tools() -> Result<PathBuf, String> {
    match (geckodriver(), on_path("firefox")) {
        (Some(driver), Some(_)) => Ok(driver),
        (None, _) => Err("no geckodriver (TAD_GECKODRIVER, GECKOWEBDRIVER or the PATH)".into()),
        (_, None) => Err("no firefox on the PATH".into()),
    }
}

/// Whether the machine reaches `host` on 443: three tries, a few seconds apart, so that one slow connect is
/// not read as no network.
fn reaches(host: &str) -> bool {
    (0..3).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(2));
        }
        (host, 443).to_socket_addrs().ok().is_some_and(|mut addrs| {
            addrs.any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(5)).is_ok())
        })
    })
}

/// Whether the machine reaches what the engines are fetched from: jsDelivr, and DuckDB's extension host.
fn online() -> bool {
    reaches("cdn.jsdelivr.net") && reaches("extensions.duckdb.org")
}

/// Whether the browser check is required: TAD_REQUIRE_FIREFOX is `1`. Then a check that cannot run is a
/// failure, not a "not known yet" (land-check sets it where geckodriver is; CI sets it).
fn required() -> bool {
    std::env::var("TAD_REQUIRE_FIREFOX").is_ok_and(|v| v == "1")
}

/// What was not checked, said where it cannot be missed: a banner on stderr, which land-check shows (it runs
/// this test with its output), naming each check left out and why.
fn say_not_known(left_out: &[String]) {
    if left_out.is_empty() {
        return;
    }
    eprintln!("\n=== NOT KNOWN YET: the viewer was NOT fully checked in a browser ===");
    for what in left_out {
        eprintln!("  not known yet: {what}");
    }
    eprintln!("===\n");
}

fn tad_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_tad"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "tad {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

// ---- WebDriver, as plain HTTP ------------------------------------------------------------------------

/// geckodriver, stopped when it goes out of scope.
struct Driver {
    child: Child,
    port: u16,
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

impl Driver {
    fn start(binary: &Path) -> Driver {
        let port = free_port();
        let child = Command::new(binary)
            .args(["--port", &port.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let driver = Driver { child, port };
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until {
            if let Ok((200, _)) = request(port, "GET", "/status", None) {
                return driver;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("geckodriver did not answer on port {port}");
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The body of a chunked answer.
fn dechunk(mut raw: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    while let Some(eol) = raw.windows(2).position(|w| w == b"\r\n") {
        let size =
            usize::from_str_radix(String::from_utf8_lossy(&raw[..eol]).trim(), 16).unwrap_or(0);
        if size == 0 || raw.len() < eol + 2 + size {
            break;
        }
        body.extend_from_slice(&raw[eol + 2..eol + 2 + size]);
        raw = &raw[(eol + 2 + size + 2).min(raw.len())..];
    }
    body
}

/// One WebDriver request: the status and the JSON body's `value`.
fn request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<(u16, Value), String> {
    let text = body.map(Value::to_string).unwrap_or_default();
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
    .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("no head in the answer")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or("no status")?;
    let rest = &raw[split + 4..];
    let bytes = if head.contains("transfer-encoding: chunked") {
        dechunk(rest)
    } else {
        rest.to_vec()
    };
    let json: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("{e}: {}", String::from_utf8_lossy(&bytes)))?;
    Ok((status, json["value"].clone()))
}

/// Firefox's own errands - remote settings, update, telemetry, safe browsing, connectivity checks - are
/// switched off, so that what a proxy sees of it is the page's.
fn quiet() -> Value {
    json!({
        "services.settings.server": "http://127.0.0.1:1/v1",
        "security.remote_settings.crlite_filters.enabled": false,
        "security.remote_settings.intermediates.enabled": false,
        "app.normandy.enabled": false,
        "app.update.enabled": false,
        "app.update.auto": false,
        "extensions.update.enabled": false,
        "extensions.blocklist.enabled": false,
        "browser.safebrowsing.malware.enabled": false,
        "browser.safebrowsing.phishing.enabled": false,
        "browser.safebrowsing.downloads.enabled": false,
        "browser.safebrowsing.provider.google.updateURL": "",
        "browser.safebrowsing.provider.google4.updateURL": "",
        "network.connectivity-service.enabled": false,
        "network.captive-portal-service.enabled": false,
        "network.prefetch-next": false,
        "network.dns.disablePrefetch": true,
        "network.http.speculative-parallel-limit": 0,
        "datareporting.healthreport.uploadEnabled": false,
        "datareporting.policy.dataSubmissionEnabled": false,
        "toolkit.telemetry.enabled": false,
        "browser.region.update.enabled": false,
        "browser.search.update": false,
    })
}

/// A browser session, closed (and Firefox with it) when it goes out of scope.
struct Session {
    port: u16,
    id: String,
}

impl Session {
    /// Headless Firefox; `proxy` (host:port), where given, is the only way out of this machine.
    fn open(driver: &Driver, proxy: Option<&str>) -> Session {
        let mut always = json!({
            "browserName": "firefox",
            "moz:firefoxOptions": { "args": ["-headless"], "prefs": quiet() },
        });
        if let Some(p) = proxy {
            always["proxy"] = json!({
                "proxyType": "manual", "httpProxy": p, "sslProxy": p,
                "noProxy": ["127.0.0.1", "localhost"],
            });
        }
        let (status, value) = request(
            driver.port,
            "POST",
            "/session",
            Some(&json!({ "capabilities": { "alwaysMatch": always } })),
        )
        .unwrap();
        assert_eq!(status, 200, "no session: {value}");
        Session {
            port: driver.port,
            id: value["sessionId"].as_str().unwrap().to_string(),
        }
    }

    fn at(&self, path: &str) -> String {
        format!("/session/{}/{path}", self.id)
    }

    fn go(&self, url: &str) {
        let (status, value) = request(
            self.port,
            "POST",
            &self.at("url"),
            Some(&json!({ "url": url })),
        )
        .unwrap();
        assert_eq!(status, 200, "{url}: {value}");
    }

    /// Runs a script in the page; what it returns.
    fn run(&self, script: &str) -> Value {
        let (status, value) = request(
            self.port,
            "POST",
            &self.at("execute/sync"),
            Some(&json!({ "script": script, "args": [] })),
        )
        .unwrap();
        assert_eq!(status, 200, "script failed: {value}");
        value
    }

    /// Runs a script until it returns something other than null, and gives that; `what` when it never does.
    fn until(&self, what: &str, script: &str, within: Duration) -> Value {
        let until = Instant::now() + within;
        loop {
            let v = self.run(script);
            if !v.is_null() {
                return v;
            }
            assert!(
                Instant::now() < until,
                "gave up waiting for {what}; the page says: {}",
                self.run("return document.body.innerText.slice(0, 600)")
            );
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = request(self.port, "DELETE", &format!("/session/{}", self.id), None);
    }
}

// ---- the tripwire: a proxy that records what is asked of it and refuses it ----------------------------

/// Every request the browser sends out of this machine arrives here and gets nothing: Firefox's proxy is set
/// to this and told to go direct only to 127.0.0.1. What it was asked is recorded as each request's first
/// line - `CONNECT host:443 ...` for https, `GET http://host/... ` for http.
struct Tripwire {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Tripwire {
    fn set() -> Tripwire {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let record = Arc::clone(&record);
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let mut first = String::new();
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = BufReader::new(&stream).read_line(&mut first);
                    // a connection that said nothing (a browser's spare, opened ahead) asked for nothing
                    if !first.trim().is_empty() {
                        record.lock().unwrap().push(first.trim().to_string());
                    }
                    let _ = stream.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                });
            }
        });
        Tripwire { port, seen }
    }

    fn address(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// Every request recorded, as the host it was for: `CONNECT h:443 ...` and `GET http://h/...` both give `h`.
    fn hosts(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|line| {
                let target = line.split_whitespace().nth(1).unwrap_or_default();
                let target = target.split_once("://").map_or(target, |(_, rest)| rest);
                let host = target.split(['/', ':']).next().unwrap_or_default();
                host.to_string()
            })
            .collect()
    }

    /// The hosts asked of it that are not Firefox's own errands to its maker (remote settings, certificate
    /// chains, updates, which no pref switches off in headless Marionette): the page's, or a script's.
    fn hosts_but_the_browsers_own(&self) -> Vec<String> {
        const OWN: [&str; 4] = ["mozilla.com", "mozilla.net", "mozilla.org", "firefox.com"];
        self.hosts()
            .into_iter()
            .filter(|h| !OWN.iter().any(|o| h == o || h.ends_with(&format!(".{o}"))))
            .collect()
    }
}

// ---- what tad says, and what the page shows ----------------------------------------------------------

/// A cell as the page writes it: null as such, a list as its items joined, anything else as text.
type Cell = Option<String>;

fn as_cell(v: &Value) -> Cell {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => i.to_string(),
            // JavaScript writes 2.0 as 2
            (None, Some(f)) if f.fract() == 0.0 && f.abs() < 1e15 => (f as i64).to_string(),
            (None, Some(f)) => f.to_string(),
            _ => n.to_string(),
        }),
        Value::Array(items) => Some(
            items
                .iter()
                .map(|i| as_cell(i).unwrap_or_else(|| "null".into()))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Value::Object(_) => Some(v.to_string()),
    }
}

/// The rows `tad` printed as JSON, as the page's columns would show them; `columns` names their order.
fn rows_of(json: &str, columns: &[String]) -> Vec<Vec<Cell>> {
    if json.trim().is_empty() {
        return Vec::new();
    }
    let rows: Vec<serde_json::Map<String, Value>> = serde_json::from_str(json).unwrap();
    rows.iter()
        .map(|row| columns.iter().map(|c| as_cell(&row[c])).collect())
        .collect()
}

/// What the page's index says: each table with the row count it counted.
fn page_counts(s: &Session) -> BTreeMap<String, u64> {
    let v = s.run(
        "return [...document.querySelector('#app table').rows].slice(1).map(r => [r.cells[0].textContent, Number(r.cells[1].textContent)])",
    );
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| (r[0].as_str().unwrap().to_string(), r[1].as_u64().unwrap()))
        .collect()
}

/// A named query's result as the page shows it: its columns, its rows, and the count it states.
struct Shown {
    columns: Vec<String>,
    rows: Vec<Vec<Cell>>,
    count: u64,
}

const READ_RESULT: &str = r#"
const t = document.querySelector('#app div.scroll table');
if (!t) return null;
const count = [...document.querySelectorAll('#app p.dim')].map(p => p.textContent).map(x => /^(\d+) rows?/.exec(x)).find(Boolean);
return {
  columns: [...t.rows[0].cells].map(c => c.textContent),
  rows: [...t.rows].slice(1).map(r => [...r.cells].map(c => c.classList.contains('null') ? null : (c.querySelector('span[title]')?.title ?? c.textContent))),
  count: count ? Number(count[1]) : -1,
};"#;

fn shown(s: &Session, query: &str) -> Shown {
    let script = format!(
        "if (document.querySelector('#app h2')?.textContent !== {name} || document.querySelector('#app .bad')) {{ const bad = document.querySelector('#app .bad'); if (bad) return {{ error: bad.textContent }}; return null; }} {READ_RESULT}",
        name = json!(query)
    );
    let v = s.until(
        &format!("the result of {query}"),
        &script,
        Duration::from_secs(60),
    );
    assert!(v.get("error").is_none(), "{query}: {}", v["error"]);
    Shown {
        columns: serde_json::from_value(v["columns"].clone()).unwrap(),
        rows: serde_json::from_value(v["rows"].clone()).unwrap(),
        count: v["count"].as_u64().unwrap(),
    }
}

/// What a check found, for the line the test prints.
#[derive(Default, Debug)]
struct Checked {
    tables: usize,
    table_rows: u64,
    queries: usize,
    query_rows: usize,
}

/// A folder of this run's own in the temporary folder, removed when it goes out of scope - a failed check too.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("tad-browser-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Builds `base`'s viewer with `engine`, serves it, opens it in Firefox through `proxy` (host:port) where
/// given, and holds what the page shows to what tad says. Returns what it checked, and the page's resources'
/// addresses (for the caller to hold to the host).
fn check_viewer(
    driver: &Driver,
    base: &Path,
    engine: &str,
    proxy: Option<&str>,
) -> (Checked, Vec<String>) {
    let folder = Folder::new(engine);
    let out = folder.0.clone();
    tad_in(
        base,
        &["view", "build", out.to_str().unwrap(), "--engine", engine],
    );
    let served = common::Served::start(base, &[out.to_str().unwrap()], &[]);
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(out.join("tad-view.json")).unwrap()).unwrap();

    // what tad says: every table's count in one statement, each query that needs nothing given
    let tables: Vec<&str> = manifest["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    let counts_sql = tables
        .iter()
        .map(|t| format!("SELECT '{t}' AS t, count(*) AS n FROM \"{t}\""))
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let said: Vec<Value> =
        serde_json::from_str(&tad_in(base, &["sql", &counts_sql, "--format", "json"])).unwrap();
    let said_counts: BTreeMap<String, u64> = said
        .iter()
        .map(|r| {
            (
                r["t"].as_str().unwrap().to_string(),
                r["n"].as_u64().unwrap(),
            )
        })
        .collect();
    let askable: Vec<&str> = manifest["queries"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, q)| {
            q["params"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["required"] == false)
        })
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(
        !askable.is_empty(),
        "no named query to ask in {}",
        base.display()
    );

    let session = Session::open(driver, proxy);
    session.go(&served.url);
    let ready = session.until(
        "the engine to start",
        "const bad = document.querySelector('#app .bad'); if (bad) return { error: bad.textContent }; return /DuckDB-Wasm \\S+, v\\d/.test(document.getElementById('foot').textContent) && document.querySelector('#app table') ? { ok: true } : null;",
        Duration::from_secs(240),
    );
    assert!(
        ready.get("error").is_none(),
        "the page failed: {}",
        ready["error"]
    );

    // the engine is the one the pin says, and the folder's own where it is asked
    let foot = session
        .run("return document.getElementById('foot').textContent")
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        foot.contains(&format!(
            "v{}",
            tad::sql::DUCKDB_WASM_CARRIES.trim_start_matches('v')
        )),
        "{foot}"
    );

    let mut checked = Checked::default();
    let counts = page_counts(&session);
    assert_eq!(
        counts, said_counts,
        "row counts: the page (left), tad sql (right)"
    );
    for t in manifest["tables"].as_array().unwrap() {
        assert_eq!(
            t["rows"].as_u64().unwrap(),
            counts[t["name"].as_str().unwrap()],
            "{}: the manifest's count against the page's",
            t["name"]
        );
    }
    checked.tables = counts.len();
    checked.table_rows = counts.values().sum();

    for query in askable {
        session.go(&format!("{}#q={query}", served.url));
        let page = shown(&session, query);
        let expect = rows_of(
            &tad_in(base, &["q", query, "--format", "json"]),
            &page.columns,
        );
        assert_eq!(page.count as usize, expect.len(), "{query}: rows");
        let shown_rows = expect.len().min(1000); // the page shows the first 1000 of a longer result
        assert_eq!(
            page.rows,
            expect[..shown_rows],
            "{query}: the rows (left the page, right tad q)"
        );
        checked.queries += 1;
        checked.query_rows += expect.len();
    }

    // json is loaded: the engine reads the tables' files with it. Where it came from the engine does not
    // say (a wasm build keeps no record of it); behind the tripwire, where nothing leaves this machine,
    // it can only have come from the folder.
    session.go(&format!(
        "{}#sql=SELECT loaded FROM duckdb_extensions() WHERE extension_name = 'json'",
        served.url
    ));
    // wait for this query's own result: until the page replaces it, the previous query's table is shown
    let loaded = session.until(
        "the extension's state",
        &format!(
            "const shown = document.querySelector('#app div.scroll table'); \
             if (!shown || shown.rows[0].cells[0].textContent !== 'loaded') return null; {READ_RESULT}"
        ),
        Duration::from_secs(60),
    );
    assert_eq!(loaded["rows"][0][0], "true", "json: {loaded}");

    // every resource the page itself loaded
    let resources: Vec<String> = serde_json::from_value(
        session.run("return performance.getEntriesByType('resource').map(e => e.name)"),
    )
    .unwrap();
    (checked, resources)
}

// ---- the checks --------------------------------------------------------------------------------------

/// tad's own base: the folder of this repository holding oco/.
fn oco() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../oco")
}

#[test]
fn the_viewer_in_firefox_shows_what_tad_sql_and_tad_q_say_with_each_engine() {
    let driver = match browser_tools() {
        Ok(driver) => driver,
        Err(why) => {
            assert!(
                !required(),
                "TAD_REQUIRE_FIREFOX=1, and there is {why}: the viewer cannot be opened in a browser"
            );
            say_not_known(&[format!(
                "no Firefox/geckodriver ({why}): the viewer was not opened in a browser at all"
            )]);
            return;
        }
    };
    let driver = Driver::start(&driver);
    let base = oco();
    let mut left_out: Vec<String> = Vec::new();
    let reachable = online();
    // required, every engine is checked: with no network neither can be (the CDN's needs it, and the
    // folder's own needs the engine downloaded once - installed or not, a run that cannot fetch what a
    // fresh machine would is not the check)
    assert!(
        reachable || !required(),
        "TAD_REQUIRE_FIREFOX=1, and cdn.jsdelivr.net or extensions.duckdb.org cannot be reached: the engines cannot be checked"
    );

    // the instrument first: the page asked for the CDN's engine, behind a tripwire, reaches for the CDN
    // and gets nothing - the tripwire sees it, so that it seeing nothing later means something
    let control = Tripwire::set();
    {
        let folder = Folder::new("control");
        let out = folder.0.clone();
        tad_in(&base, &["view", "build", out.to_str().unwrap()]);
        let served = common::Served::start(&base, &[out.to_str().unwrap()], &[]);
        let session = Session::open(&driver, Some(&control.address()));
        session.go(&served.url);
        let until = Instant::now() + Duration::from_secs(60);
        while !control.hosts().iter().any(|h| h == "cdn.jsdelivr.net") {
            assert!(
                Instant::now() < until,
                "the tripwire saw {:?}, not the CDN",
                control.hosts()
            );
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    eprintln!(
        "tripwire control: asked for the CDN's engine, it saw {:?} (besides the browser's own errands)",
        control.hosts_but_the_browsers_own()
    );

    // the folder's own engine, behind a tripwire: it works, and nothing left 127.0.0.1
    let home = std::env::var_os("TAD_HOME").map(PathBuf::from);
    if reachable
        || tad::view::engine::installed_at(home.as_deref())
            .join("duckdb.js")
            .is_file()
    {
        let tripwire = Tripwire::set();
        let (checked, resources) = check_viewer(&driver, &base, "local", Some(&tripwire.address()));
        let own: Vec<&String> = resources
            .iter()
            .filter(|r| !r.starts_with("http://127.0.0.1:"))
            .collect();
        assert!(own.is_empty(), "the page loaded from elsewhere: {own:?}");
        assert!(
            resources.iter().any(|r| r.ends_with("/engine/duckdb.js")),
            "{resources:?}"
        );
        assert_eq!(
            tripwire.hosts_but_the_browsers_own(),
            Vec::<String>::new(),
            "a request left this machine"
        );
        eprintln!(
            "--engine local, no request left 127.0.0.1 ({} resources of the page; the browser's own errands to mozilla, {} of them, went to the tripwire): {checked:?}",
            resources.len(),
            tripwire.hosts().len()
        );
    } else {
        left_out.push(
            "--engine local: it needs the engine downloaded once, and it is not, and there is no network".into(),
        );
    }

    // the CDN's engine, directly: it needs the network
    if reachable {
        let (checked, _) = check_viewer(&driver, &base, "cdn", None);
        eprintln!("--engine cdn: {checked:?}");
    } else {
        left_out.push("--engine cdn: it needs the network (jsDelivr, extensions.duckdb.org), and there is none".into());
    }
    say_not_known(&left_out);
}
