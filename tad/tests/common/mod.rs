//! What the tests of `tad view serve` share: a served folder, and a request sent as written - a client
//! library would tidy a `..` away before it reached the server, and what the server does with it is the test.
#![allow(dead_code)] // each test file takes the part it needs
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// A running `tad view serve`, stopped when it goes out of scope.
pub struct Served {
    child: Child,
    /// The address it printed, `http://127.0.0.1:PORT/`.
    pub url: String,
}

impl Served {
    /// Runs `tad view serve ARGS` in `dir`, with `envs` set, and waits for the address it prints on stdout.
    pub fn start(dir: &Path, args: &[&str], envs: &[(&str, &Path)]) -> Served {
        let child = Command::new(env!("CARGO_BIN_EXE_tad"))
            .args(["view", "serve"])
            .args(args)
            .envs(envs.iter().map(|(k, v)| (*k, *v)))
            .current_dir(dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // owned from here on: a panic below drops it, which kills the child and waits for it
        let mut served = Served {
            child,
            url: String::new(),
        };
        let mut first = String::new();
        BufReader::new(served.child.stdout.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        assert!(
            first.starts_with("http://"),
            "tad view serve printed {first:?}, not an address"
        );
        served.url = first.trim().to_string();
        served
    }

    /// `host:port`.
    pub fn host(&self) -> &str {
        self.url.trim_start_matches("http://").trim_end_matches('/')
    }

    /// Sends `request_line` (as written, e.g. `GET /../x HTTP/1.1`) and reads the whole answer.
    pub fn ask(&self, request_line: &str) -> Reply {
        self.send(&format!(
            "{request_line}\r\nHost: {}\r\nConnection: close\r\n\r\n",
            self.host()
        ))
    }

    /// Sends `raw` whole - its own headers, or none - and reads the whole answer.
    pub fn send(&self, raw: &str) -> Reply {
        let mut s = TcpStream::connect(self.host()).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut answer = Vec::new();
        s.read_to_end(&mut answer).unwrap();
        Reply::parse(&answer)
    }

    pub fn get(&self, path: &str) -> Reply {
        self.ask(&format!("GET {path} HTTP/1.1"))
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An HTTP answer: its status, its headers (names lower-cased) and its body.
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    fn parse(raw: &[u8]) -> Reply {
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("an answer with a head");
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .expect("a status line");
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect();
        Reply {
            status,
            headers,
            body: raw[split + 4..].to_vec(),
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}
