//! `tad view serve`: a folder shown on this machine, for a look before it is published. A browser will not
//! start a worker or fetch a file from `file://`, so the viewer needs a server; this is the smallest one -
//! std only, nothing to install - that answers a GET or a HEAD with a file of the folder and its type,
//! and refuses everything else. It sets no COOP/COEP: the viewer runs single-threaded, on any static host.
//!
//! It is for a look, on this machine, and is held to that: the head of a request is read within one overall
//! time, at most [`MAX_CONNECTIONS`] are answered at once, a `Host` that is not this machine's is refused (a
//! page of another site, rebound by DNS to 127.0.0.1, is not let read the folder), a name with a dot in front
//! is not a file of the folder, and a listening address that is not this machine's is said on stderr.
use anyhow::{bail, Context, Result};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where the server listens when no address is given: this machine only, a port nobody else holds.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:0";
/// The longest head of a request (its line and headers) the server reads.
const MAX_HEAD: usize = 16 * 1024;
/// The time a request's whole head may take to arrive: a client sending a byte at a time gets no longer.
const HEAD_WITHIN: Duration = Duration::from_secs(10);
/// How many connections are answered at once; another is told it is too busy.
const MAX_CONNECTIONS: usize = 64;

/// The address to listen on: `HOST:PORT`, or a bare port on this machine alone.
pub fn parse_listen(given: &str) -> Result<SocketAddr> {
    let text = if !given.is_empty() && given.bytes().all(|b| b.is_ascii_digit()) {
        format!("127.0.0.1:{given}")
    } else {
        given.to_string()
    };
    text.to_socket_addrs()
        .with_context(|| format!("--listen {given}: not HOST:PORT (or a port)"))?
        .next()
        .with_context(|| format!("--listen {given}: names no address"))
}

/// Why a request is not answered with a file.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not a request this server reads (400).
    Malformed,
    /// A name that reaches outside the folder, by `..` or by a link, or a Host that is not this machine's (403).
    Outside,
    /// Nothing there, or a name the server does not give (404).
    Missing,
    /// A method that is not GET or HEAD (405).
    Method,
}

impl Refused {
    fn status(&self) -> (u16, &'static str) {
        match self {
            Refused::Malformed => (400, "Bad Request"),
            Refused::Outside => (403, "Forbidden"),
            Refused::Missing => (404, "Not Found"),
            Refused::Method => (405, "Method Not Allowed"),
        }
    }
}

/// The `Host` headers that are answered: this machine's own names and addresses, and the address listened
/// on. Where that is every address (0.0.0.0), any address literal is too - a name is what a DNS rebinding
/// needs, an address is not - but never a name.
#[derive(Debug, Clone)]
pub struct Hosts {
    names: Vec<String>,
    any_address: bool,
    port: u16,
}

impl Hosts {
    /// For a server listening at `at`, which was asked for as `given` (`HOST:PORT` or a port).
    fn new(given: &str, at: SocketAddr) -> Hosts {
        let mut names = Vec::new();
        if let Some((host, _)) = given.rsplit_once(':') {
            names.push(host.trim_matches(['[', ']']).to_ascii_lowercase());
        }
        if !at.ip().is_unspecified() {
            names.push(at.ip().to_string());
        }
        Hosts {
            names,
            any_address: at.ip().is_unspecified(),
            port: at.port(),
        }
    }

    /// Whether a `Host` header's value is one this server answers: a host, with this server's port or none.
    fn permit(&self, value: &str) -> bool {
        let value = value.trim().to_ascii_lowercase();
        let (host, port) = match value.strip_prefix('[') {
            Some(rest) => match rest.split_once(']') {
                Some((host, after)) => (host, after.strip_prefix(':')),
                None => return false,
            },
            None => match value.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (value.as_str(), None),
            },
        };
        if port.is_some_and(|p| p.parse::<u16>().ok() != Some(self.port)) {
            return false;
        }
        let address: Option<IpAddr> = host.parse().ok();
        host == "localhost"
            || host.ends_with(".localhost")
            || address.is_some_and(|a| a.is_loopback() || self.any_address)
            || self.names.iter().any(|n| n == host)
    }
}

/// What a request asks: the file it wants, and whether the body is wanted (not for HEAD).
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    file: PathBuf,
    body: bool,
}

/// The text of a percent-encoded path, or `None` where it is not valid.
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let pair = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(pair, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The file of `root` (a folder, resolved) that the request target names: a path from the root, its
/// query and fragment left out, each part a plain name - never `..`, never a backslash or a NUL, never one
/// with a dot in front (`.env`, `.git`: what a folder keeps for itself is not for the web) - and, once the
/// file system has resolved it, a file inside `root` (a link out of the folder is outside). A folder names
/// its index.html.
pub fn locate(root: &Path, target: &str) -> Result<PathBuf, Refused> {
    let path = target.split(['?', '#']).next().unwrap_or_default();
    if !path.starts_with('/') {
        return Err(Refused::Malformed);
    }
    let decoded = percent_decode(path).ok_or(Refused::Malformed)?;
    if decoded.contains(['\0', '\\']) {
        return Err(Refused::Malformed);
    }
    let mut at = root.to_path_buf();
    for part in decoded.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            return Err(Refused::Outside);
        }
        if part.starts_with('.') {
            return Err(Refused::Missing);
        }
        at.push(part);
    }
    let mut resolved = at.canonicalize().map_err(|_| Refused::Missing)?;
    if resolved.is_dir() {
        resolved = resolved
            .join("index.html")
            .canonicalize()
            .map_err(|_| Refused::Missing)?;
    }
    if !resolved.starts_with(root) {
        return Err(Refused::Outside);
    }
    if !resolved.is_file() {
        return Err(Refused::Missing);
    }
    Ok(resolved)
}

/// The type a file is sent as, by its extension: what a browser needs to run it (a module script as
/// JavaScript, a worker's, a wasm as application/wasm).
pub fn content_type(file: &Path) -> &'static str {
    match file
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css; charset=utf-8",
        Some("txt" | "md" | "sql" | "toml") => "text/plain; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// The value of the header `name` in a request head.
fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|l| {
        let (key, value) = l.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then_some(value.trim())
    })
}

/// Reads the head of a request and says what it asks: a GET or a HEAD, in HTTP/1, with a Host this server
/// answers, for a file of `root`.
fn ask(root: &Path, hosts: &Hosts, head: &str) -> Result<Asked, Refused> {
    let line = head.lines().next().ok_or(Refused::Malformed)?;
    let mut words = line.split(' ');
    let (method, target, version) = (words.next(), words.next(), words.next());
    let (Some(method), Some(target), Some(version), None) = (method, target, version, words.next())
    else {
        return Err(Refused::Malformed);
    };
    if !version.starts_with("HTTP/1.") {
        return Err(Refused::Malformed);
    }
    let body = match method {
        "GET" => true,
        "HEAD" => false,
        _ => return Err(Refused::Method),
    };
    if !hosts.permit(header(head, "host").ok_or(Refused::Malformed)?) {
        return Err(Refused::Outside);
    }
    Ok(Asked {
        file: locate(root, target)?,
        body,
    })
}

/// The head of a request: what arrives up to the blank line that ends it, all of it within `within` - the
/// time left is what each read may wait, so that a client sending a byte at a time is dropped on time.
fn read_head(stream: &mut TcpStream, within: Duration) -> Result<String, Refused> {
    let deadline = Instant::now() + within;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or(Refused::Malformed)?;
        stream
            .set_read_timeout(Some(left))
            .map_err(|_| Refused::Malformed)?;
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(Refused::Malformed),
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
        }
        if let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(String::from_utf8_lossy(&raw[..end]).into_owned());
        }
        if raw.len() > MAX_HEAD {
            return Err(Refused::Malformed);
        }
    }
}

fn write_head(
    out: &mut impl Write,
    (code, reason): (u16, &str),
    content_type: &str,
    length: u64,
) -> std::io::Result<()> {
    write!(
        out,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
    )
}

/// Answers one connection: the file, or why not. The file is streamed, never held whole. A HEAD gets the
/// head alone, whatever the answer.
fn answer(root: &Path, hosts: &Hosts, mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(120)))?;
    let head = read_head(&mut stream, HEAD_WITHIN);
    let wants_body = !head.as_ref().is_ok_and(|h| h.starts_with("HEAD "));
    match head.and_then(|h| ask(root, hosts, &h)) {
        Ok(Asked { file, body }) => match std::fs::File::open(&file) {
            Ok(mut f) => {
                let length = f.metadata()?.len();
                write_head(&mut stream, (200, "OK"), content_type(&file), length)?;
                if body {
                    std::io::copy(&mut f, &mut stream)?;
                }
            }
            Err(_) => refuse(&mut stream, &Refused::Missing, wants_body)?,
        },
        Err(why) => refuse(&mut stream, &why, wants_body)?,
    }
    stream.flush()
}

fn refuse(stream: &mut TcpStream, why: &Refused, with_body: bool) -> std::io::Result<()> {
    let (code, reason) = why.status();
    let text = format!("{code} {reason}\n");
    write_head(
        stream,
        (code, reason),
        "text/plain; charset=utf-8",
        text.len() as u64,
    )?;
    if with_body {
        stream.write_all(text.as_bytes())?;
    }
    Ok(())
}

/// Tells a connection that the server has its fill and closes it: what it takes is a few bytes, written
/// to a fresh socket.
fn too_busy(mut stream: TcpStream) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = write_head(
        &mut stream,
        (503, "Service Unavailable"),
        "text/plain; charset=utf-8",
        0,
    );
}

/// One of the connections being answered: counted while it lives.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A folder being served.
pub struct Server {
    listener: TcpListener,
    root: PathBuf,
    hosts: Hosts,
}

impl Server {
    /// Listens on `listen` (see [`parse_listen`]) for the folder `root`, which must be one.
    pub fn bind(root: &Path, listen: &str) -> Result<Server> {
        let root = root
            .canonicalize()
            .with_context(|| format!("{} is not a folder to serve", root.display()))?;
        if !root.is_dir() {
            bail!("{} is not a folder to serve", root.display());
        }
        let addr = parse_listen(listen)?;
        let listener = TcpListener::bind(addr).with_context(|| format!("listening on {addr}"))?;
        let at = listener.local_addr()?;
        Ok(Server {
            listener,
            root,
            hosts: Hosts::new(listen, at),
        })
    }

    /// The address it listens on, the port it got where none was asked.
    pub fn url(&self) -> Result<String> {
        Ok(format!("http://{}/", self.listener.local_addr()?))
    }

    /// Whether only this machine can reach it.
    pub fn is_loopback(&self) -> bool {
        self.listener
            .local_addr()
            .is_ok_and(|a| a.ip().is_loopback())
    }

    /// Answers until the process is stopped; a connection that fails is that connection's. At most
    /// [`MAX_CONNECTIONS`] at once; a thread that cannot be started, or a connection that cannot be
    /// accepted, costs that connection and a short wait, never the server.
    pub fn run(self) -> Result<()> {
        let active = Arc::new(AtomicUsize::new(0));
        for stream in self.listener.incoming() {
            let Ok(stream) = stream else {
                std::thread::sleep(Duration::from_millis(100)); // out of descriptors, say: do not spin
                continue;
            };
            if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                active.fetch_sub(1, Ordering::SeqCst);
                too_busy(stream);
                continue;
            }
            let slot = Slot(Arc::clone(&active));
            let (root, hosts) = (self.root.clone(), self.hosts.clone());
            // where the thread cannot start, the closure is dropped with its stream and its slot
            let _ = std::thread::Builder::new().spawn(move || {
                let _slot = slot;
                let _ = answer(&root, &hosts, stream);
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tad-serve-unit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("site/data")).unwrap();
        std::fs::write(dir.join("site/index.html"), "<p>").unwrap();
        std::fs::write(dir.join("site/data/a b.json"), "{}").unwrap();
        std::fs::write(dir.join("site/.env"), "SECRET=1").unwrap();
        std::fs::create_dir_all(dir.join("site/.git")).unwrap();
        std::fs::write(dir.join("site/.git/config"), "[core]").unwrap();
        std::fs::write(dir.join("secret"), "s").unwrap();
        dir.canonicalize().unwrap()
    }

    fn here(given: &str) -> Hosts {
        Hosts::new(given, parse_listen(given).unwrap())
    }

    #[test]
    fn a_name_is_a_file_of_the_folder_or_a_refusal() {
        let dir = site("names");
        let root = dir.join("site");
        assert_eq!(locate(&root, "/"), Ok(root.join("index.html")));
        assert_eq!(
            locate(&root, "/data/a%20b.json?x#y"),
            Ok(root.join("data/a b.json"))
        );
        assert_eq!(
            locate(&root, "/data/./a%20b.json"),
            Ok(root.join("data/a b.json"))
        );
        assert_eq!(locate(&root, "/data"), Err(Refused::Missing)); // no index.html there
        assert_eq!(locate(&root, "/none"), Err(Refused::Missing));
        assert_eq!(locate(&root, "/../secret"), Err(Refused::Outside));
        assert_eq!(
            locate(&root, "/data/%2e%2e/%2E%2E/secret"),
            Err(Refused::Outside)
        );
        assert_eq!(locate(&root, "x"), Err(Refused::Malformed));
        assert_eq!(locate(&root, "/%zz"), Err(Refused::Malformed));
        assert_eq!(locate(&root, "/a%00b"), Err(Refused::Malformed));
        assert_eq!(locate(&root, "/a\\b"), Err(Refused::Malformed));
        // what a folder keeps for itself is not for the web, there and where it is a folder's part
        for hidden in [
            "/.env",
            "/%2eenv",
            "/.git/config",
            "/data/.hidden",
            "/.git/",
        ] {
            assert_eq!(locate(&root, hidden), Err(Refused::Missing), "{hidden}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("secret"), root.join("link")).unwrap();
            assert_eq!(locate(&root, "/link"), Err(Refused::Outside));
            std::os::unix::fs::symlink(root.join("data"), root.join("inner")).unwrap();
            assert_eq!(
                locate(&root, "/inner/a%20b.json"),
                Ok(root.join("data/a b.json"))
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_request_is_a_get_or_a_head_in_http_one_for_a_host_that_is_this_machines() {
        let dir = site("requests");
        let root = dir.join("site");
        let hosts = here("127.0.0.1:0");
        let got = |head: &str| ask(&root, &hosts, head);
        let index = root.join("index.html");
        assert_eq!(
            got("GET / HTTP/1.1\r\nHost: 127.0.0.1"),
            Ok(Asked {
                file: index,
                body: true
            })
        );
        assert_eq!(
            got("HEAD / HTTP/1.0\r\nhost: localhost").map(|a| a.body),
            Ok(false)
        );
        assert_eq!(
            got("POST / HTTP/1.1\r\nHost: localhost"),
            Err(Refused::Method)
        );
        assert_eq!(got("GET /"), Err(Refused::Malformed));
        assert_eq!(got("GET / HTTP/2"), Err(Refused::Malformed));
        assert_eq!(got("GET / HTTP/1.1 extra"), Err(Refused::Malformed));
        assert_eq!(got(""), Err(Refused::Malformed));
        // no Host, no answer
        assert_eq!(got("GET / HTTP/1.1"), Err(Refused::Malformed));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A page of another site, its name made to point at 127.0.0.1, sends that name as Host: not answered.
    #[test]
    fn a_host_that_is_not_this_machines_is_refused() {
        let local = here("127.0.0.1:0");
        let mut local_at_7 = local.clone();
        local_at_7.port = 7;
        for ok in [
            "localhost",
            "LOCALHOST:7",
            "127.0.0.1",
            "127.0.0.1:7",
            "[::1]:7",
            "a.localhost",
            "127.1.2.3",
        ] {
            assert!(local_at_7.permit(ok), "{ok}");
        }
        for refused in [
            "evil.example",
            "evil.example:7",
            "localhost.evil.example",
            "localhost:8",
            "127.0.0.1:x",
            "192.168.1.5",
            "[::1",
            "",
        ] {
            assert!(!local_at_7.permit(refused), "{refused}");
        }
        // the address asked for is its own: a name, as given, and its address; and where it is every
        // address, any address but never a name
        let mut named = here("127.0.0.1:0");
        named.names.push("tad.test".into());
        assert!(named.permit("TAD.test"));
        let mut all = here("0.0.0.0:0");
        all.port = 80;
        assert!(all.permit("192.168.1.5:80") && all.permit("[fe80::1]"));
        assert!(!all.permit("evil.example") && !all.permit("192.168.1.5:81"));
    }

    /// One byte every few hundred milliseconds does not hold the read past the time the whole head has.
    #[test]
    fn the_head_of_a_request_has_one_time_for_all_of_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let slow = std::thread::spawn(move || {
            let mut c = TcpStream::connect(addr).unwrap();
            for byte in b"GET / HTTP/1.1\r\nHost: x" {
                if c.write_all(&[*byte]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        });
        let (mut stream, _) = listener.accept().unwrap();
        let started = Instant::now();
        let head = read_head(&mut stream, Duration::from_millis(400));
        assert_eq!(head, Err(Refused::Malformed));
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "{:?}",
            started.elapsed()
        );
        drop(stream);
        slow.join().unwrap();
    }

    #[test]
    fn what_a_browser_runs_has_the_type_it_needs() {
        for (name, ty) in [
            ("a.wasm", "application/wasm"),
            ("a.js", "text/javascript; charset=utf-8"),
            ("a.JSON", "application/json"),
            ("a.html", "text/html; charset=utf-8"),
            ("a.unknown", "application/octet-stream"),
            ("noextension", "application/octet-stream"),
        ] {
            assert_eq!(content_type(Path::new(name)), ty, "{name}");
        }
    }

    #[test]
    fn the_address_is_host_and_port_or_a_port_here() {
        assert_eq!(parse_listen("8080").unwrap().to_string(), "127.0.0.1:8080");
        assert_eq!(
            parse_listen("0.0.0.0:80").unwrap().to_string(),
            "0.0.0.0:80"
        );
        assert_eq!(
            parse_listen(DEFAULT_LISTEN).unwrap().to_string(),
            "127.0.0.1:0"
        );
        assert!(parse_listen("nonsense").is_err() && parse_listen("").is_err());
    }
}
