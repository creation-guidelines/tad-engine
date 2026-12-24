//! Every statement a base keeps, checked (decision 2026-12-24-check-binds-the-statements): each file of
//! `queries/` and `records/` is read as `tad q` and `tad r` read it, parsed whole by DuckDB, and each of its
//! statements bound against the declared tables under `EXPLAIN`, which plans and runs nothing. What a later
//! statement may name (`CREATE`, `ALTER`, `DROP`, ...) is run, in an empty database in memory that has no
//! access to any file or host. A file that does not parse, or that names what is not there, is refused; what
//! cannot be bound without what the check does not have (a file named by a parameter) is said to be parsed
//! only.
use super::{is_name, parse, quoted_end, Kind};
use crate::base::Base;
use crate::sql::{load_script, schema_script, DuckDb, EngineError};
use crate::Declaration;
use anyhow::{bail, Context, Result};
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Said before any statement is bound: nothing from here on reaches a file or a host, and it cannot be
/// switched back - so that a statement that does run can change nothing but the database in memory.
const SHUT: &str =
    "SET autoinstall_known_extensions=false;\nSET autoload_known_extensions=false;\n\
                    SET enable_external_access=false;\n";

/// The most DuckDB processes at once.
const WORKERS: usize = 8;

/// What is wrong with a statement, or could not be seen of it.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// `tad q` or `tad r` could not run it: why.
    Refused(String),
    /// It was parsed, and could not be bound: why.
    NotBound(String),
}

/// A verdict and the place it is of.
#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub file: PathBuf,
    pub line: usize,
    pub verdict: Verdict,
}

impl Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = self.file.strip_prefix(".").unwrap_or(&self.file).display();
        match &self.verdict {
            Verdict::Refused(why) => write!(f, "{file}:{}: {why}", self.line),
            Verdict::NotBound(why) => {
                write!(f, "parsed, not bound: {file}:{} - {why}", self.line)
            }
        }
    }
}

/// What the check of a base's statements found.
#[derive(Debug, Default)]
pub struct Checked {
    /// How many statement files were read.
    pub statements: usize,
    pub findings: Vec<Finding>,
}

/// The statements of the base's `queries/` and `records/` - the `.sql` files `tad q` and `tad r` run by
/// name - each with its kind, in order. A folder that cannot be read is an error, never an empty one.
pub fn files(base: &Base) -> Result<Vec<(Kind, PathBuf)>> {
    let mut files = Vec::new();
    for kind in Kind::ALL {
        let dir = base.statements_dir(kind);
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("reading {}", dir.display())),
        };
        let mut found = Vec::new();
        for entry in entries {
            let file = entry
                .with_context(|| format!("reading {}", dir.display()))?
                .path();
            let named = file.extension().is_some_and(|x| x == "sql")
                && file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(is_name);
            if named && !file.is_dir() {
                found.push(file);
            }
        }
        found.sort();
        files.extend(found.into_iter().map(|file| (kind, file)));
    }
    Ok(files)
}

/// Checks each of `files` against the tables `d` declares, with `engine`. An error is that the check could
/// not be made at all.
pub fn check(
    base: &Base,
    d: &Declaration,
    files: &[(Kind, PathBuf)],
    engine: &DuckDb,
) -> Result<Checked> {
    let binder = Binder {
        engine,
        schema: schema_script(d) + SHUT,
        data: load_script(base.data_dir(), base.data_dir(), d) + SHUT,
        rows: OnceLock::new(),
    };
    if let Some(e) = engine.attempt(&binder.schema)? {
        bail!(
            "the declared tables cannot be made in DuckDB: {}",
            e.reason()
        );
    }
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(WORKERS);
    let findings = std::thread::scope(|scope| {
        let binder = &binder;
        let running: Vec<_> = files
            .chunks(files.len().div_ceil(workers).max(1))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .flat_map(|(kind, file)| binder.file(*kind, file))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        running
            .into_iter()
            .flat_map(|one| {
                one.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    Ok(Checked {
        statements: files.len(),
        findings,
    })
}

/// A statement file's body as tad runs it, each `$NAME` a stand-in literal of its type - and again with other
/// stand-ins. The lines are the file's.
struct Body {
    text: String,
    other: String,
}

impl Body {
    fn read(kind: Kind, file: &Path) -> Result<Body> {
        let name = file
            .file_stem()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let text = std::fs::read_to_string(file).context("it cannot be read")?;
        let statement = parse(kind, &name, &text)?;
        // DuckDB takes a byte order mark for white space
        let unmarked = |s: String| s.trim_start_matches('\u{feff}').to_string();
        Ok(Body {
            text: unmarked(statement.with_stand_ins()?),
            other: unmarked(statement.with_other_stand_ins()?),
        })
    }
}

/// What the statements before made, with each set of stand-ins.
#[derive(Default)]
struct Made {
    text: String,
    other: String,
}

/// What a statement is bound against: the declared tables empty, and filled from their files.
struct Binder<'a> {
    engine: &'a DuckDb,
    schema: String,
    data: String,
    /// The setup a refusal is confirmed against, found the first time one is.
    rows: OnceLock<String>,
}

impl Binder<'_> {
    /// The findings of one file.
    fn file(&self, kind: Kind, file: &Path) -> Vec<Finding> {
        let at = |line, verdict| Finding {
            file: file.to_path_buf(),
            line,
            verdict,
        };
        let body = match Body::read(kind, file) {
            Ok(body) => body,
            Err(e) => return vec![at(1, Verdict::Refused(format!("{e:#}")))],
        };
        match self.body(&body) {
            Ok(found) => found
                .into_iter()
                .map(|(line, verdict)| at(line, verdict))
                .collect(),
            Err(e) => vec![at(
                1,
                Verdict::Refused(format!("it could not be checked: {e:#}")),
            )],
        }
    }

    /// The verdicts on a body, each with its line: its syntax first, the whole of it; then all its statements
    /// bound at once, which is all a sound file needs; else each on its own.
    fn body(&self, body: &Body) -> Result<Vec<(usize, Verdict)>> {
        if let Some(e) = self.engine.syntax_error(&body.text)? {
            let at = e.position_in(&body.text).unwrap_or_default();
            return Ok(vec![(
                line_at(&body.text, at),
                Verdict::Refused(e.reason()),
            )]);
        }
        let pieces = split(&body.text);
        let unbound = |piece: &Piece| match &piece.how {
            How::ParseOnly(word) => Some((
                line_at(&body.text, piece.at),
                Verdict::NotBound(format!("tad binds no {word} statement")),
            )),
            _ => None,
        };
        let whole: String = pieces.iter().filter_map(Piece::script).collect();
        if self
            .engine
            .attempt(&format!("{}{whole}", self.schema))?
            .is_none()
        {
            return Ok(pieces.iter().filter_map(unbound).collect());
        }
        let others = split(&body.other);
        let mut found = Vec::new();
        let mut made = Made::default();
        // the statements that did not make what they were to make: each with its line
        let mut unmade: Vec<(usize, &Piece)> = Vec::new();
        for (i, piece) in pieces.iter().enumerate() {
            let Some(script) = piece.script() else {
                found.extend(unbound(piece));
                continue;
            };
            let other = others.get(i).and_then(Piece::script).unwrap_or_default();
            let prefix = format!("{}{}", self.schema, made.text);
            let full = format!("{prefix}{script}");
            let Some(e) = self.engine.attempt(&full)? else {
                if piece.how == How::Run {
                    made.text.push_str(&script);
                    made.other.push_str(&other);
                }
                continue;
            };
            let line = line_at(&body.text, piece.stopped_at(&e, &prefix, &full));
            // the first of those this one may need: it names what that one was to make, or that one was to
            // change where names are looked up
            let needs = unmade.iter().find(|(_, before)| {
                before
                    .target()
                    .is_none_or(|name| piece.words.iter().any(|w| w == name))
            });
            let verdict = match needs {
                _ if !e.is_of_a_name_or_type() => Some(Verdict::NotBound(e.reason())),
                Some((before, _)) => Some(Verdict::NotBound(format!(
                    "{} (the statement at line {before} did not make what it may name)",
                    e.reason()
                ))),
                None => self.confirmed(&e, &made, &script, &other)?,
            };
            found.extend(verdict.map(|v| (line, v)));
            if piece.how == How::Run {
                unmade.push((line_at(&body.text, piece.at), piece));
            }
        }
        Ok(found)
    }

    /// What `e`, a name or type not there when `script` was bound against the empty tables, says of the
    /// statement. It is refused where it says so with the rows in the tables too, and says the same with other
    /// values for its parameters; it is nothing where the rows make what it names (a PIVOT's columns); and
    /// where it is of a parameter's value, the statement is parsed only.
    fn confirmed(
        &self,
        e: &EngineError,
        made: &Made,
        script: &str,
        other: &str,
    ) -> Result<Option<Verdict>> {
        let rows = self.with_rows()?;
        let stand_ins = format!("{rows}{}{script}", made.text);
        if self.engine.attempt(&stand_ins)?.is_none() {
            return Ok(None);
        }
        let again = self
            .engine
            .attempt(&format!("{rows}{}{other}", made.other))?;
        Ok(Some(match again {
            Some(again) if again.reason() == e.reason() => Verdict::Refused(e.reason()),
            _ => Verdict::NotBound(e.reason()),
        }))
    }

    /// The tables filled from their files; empty where the files do not load, which the rows' own check says.
    fn with_rows(&self) -> Result<&str> {
        if let Some(setup) = self.rows.get() {
            return Ok(setup);
        }
        let loads = self.engine.attempt(&self.data)?.is_none();
        Ok(self
            .rows
            .get_or_init(|| if loads { &self.data } else { &self.schema }.clone()))
    }
}

/// How one statement of a body is checked.
#[derive(Debug, PartialEq, Eq)]
enum How {
    /// Bound under `EXPLAIN`, which runs nothing.
    Explain,
    /// Run in the empty database in memory, since a later statement may name what it makes.
    Run,
    /// Only parsed: the word it begins with.
    ParseOnly(String),
}

/// One statement of a body.
#[derive(Debug)]
struct Piece {
    /// Where it begins in the body, in characters.
    at: usize,
    text: String,
    how: How,
    /// Its words and marks in upper case, in order; a quoted name is one, a string an empty one.
    words: Vec<String>,
}

const EXPLAIN: &str = "EXPLAIN ";

impl Piece {
    fn explained(&self) -> &'static str {
        match self.how {
            How::Explain => EXPLAIN,
            _ => "",
        }
    }

    /// What DuckDB is given for it, if it is given anything.
    fn script(&self) -> Option<String> {
        match self.how {
            How::ParseOnly(_) => None,
            _ => Some(format!("{}{}\n;\n", self.explained(), self.text)),
        }
    }

    /// The name a `CREATE`, `ALTER` or `DROP` is of, where it says one: the word after its kind (`t` of
    /// `TABLE IF NOT EXISTS m.t`). None for what changes where names are looked up (`USE`, `SET`, ...).
    fn target(&self) -> Option<&str> {
        let word = |i: usize| self.words.get(i).map_or("", String::as_str);
        // a rename that did not happen leaves the new name missing, whatever it is
        if !matches!(word(0), "CREATE" | "ALTER" | "DROP")
            || self.words.iter().any(|w| w == "RENAME")
        {
            return None;
        }
        let kind = self.words.iter().position(|w| {
            matches!(
                w.as_str(),
                "TABLE" | "VIEW" | "MACRO" | "FUNCTION" | "TYPE" | "SEQUENCE" | "SCHEMA"
            )
        })?;
        let mut i = kind + 1;
        while matches!(word(i), "IF" | "NOT" | "EXISTS") {
            i += 1;
        }
        while word(i + 1) == "." {
            i += 2;
        }
        Some(word(i)).filter(|name| !name.is_empty())
    }

    /// Where in the body `e` stopped: `full` is the script that was run, `prefix` what stood before this
    /// statement's in it. Its first character where DuckDB does not say.
    fn stopped_at(&self, e: &EngineError, prefix: &str, full: &str) -> usize {
        let before = prefix.chars().count() + self.explained().len();
        self.at
            + e.position_in(full)
                .and_then(|p| p.checked_sub(before))
                .unwrap_or_default()
    }
}

/// The line of the character at `at`.
fn line_at(body: &str, at: usize) -> usize {
    1 + body.chars().take(at).filter(|&c| c == '\n').count()
}

/// The statements of a body: split at each semicolon outside quoted text and comments, each from its first
/// character that is not of a comment.
fn split(body: &str) -> Vec<Piece> {
    let c: Vec<char> = body.chars().collect();
    let in_a_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    // DuckDB takes a zero width space and a byte order mark for white space, as pasted text can carry them
    let is_space = |ch: char| ch.is_whitespace() || matches!(ch, '\u{200b}' | '\u{feff}');
    let mut pieces = Vec::new();
    let mut begins = None;
    let mut words: Vec<String> = Vec::new();
    let mut i = 0;
    let mut emit = |begins: &mut Option<usize>, words: &mut Vec<String>, to: usize| {
        let words = std::mem::take(words);
        pieces.extend(begins.take().map(|from| Piece {
            at: from,
            text: c[from..to].iter().collect(),
            how: how(&words),
            words,
        }));
    };
    while i < c.len() {
        if let Some(end) = quoted_end(&c, i) {
            // a comment begins no statement; quoted text is part of one, and a quoted name a word of it
            if !matches!(c[i], '-' | '/') {
                begins.get_or_insert(i);
                words.push(match c[i] {
                    '"' => c[i + 1..end - 1].iter().collect::<String>().to_uppercase(),
                    _ => String::new(),
                });
            }
            i = end;
        } else if c[i] == ';' {
            emit(&mut begins, &mut words, i);
            i += 1;
        } else if is_space(c[i]) {
            i += 1;
        } else {
            begins.get_or_insert(i);
            let mut end = i + 1;
            while in_a_word(c[i]) && end < c.len() && in_a_word(c[end]) {
                end += 1;
            }
            words.push(c[i..end].iter().collect::<String>().to_uppercase());
            i = end;
        }
    }
    emit(&mut begins, &mut words, c.len());
    pieces
}

/// How a statement of these words (upper case, in order) is checked.
fn how(words: &[String]) -> How {
    let word = |i: usize| words.get(i).map_or("", String::as_str);
    match word(0) {
        "SELECT" | "WITH" | "FROM" | "VALUES" | "INSERT" | "UPDATE" | "DELETE" | "MERGE"
        | "TRUNCATE" | "TABLE" | "COPY" | "CALL" | "PIVOT" | "UNPIVOT" | "DESCRIBE"
        | "SUMMARIZE" | "SHOW" | "(" => How::Explain,
        "CREATE" | "ALTER" | "DROP" | "USE" | "ATTACH" | "DETACH" => How::Run,
        "SET"
            if matches!(
                word(if matches!(word(1), "SESSION" | "LOCAL") {
                    2
                } else {
                    1
                }),
                "VARIABLE" | "SCHEMA" | "SEARCH_PATH"
            ) =>
        {
            How::Run
        }
        other => How::ParseOnly(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(body: &str) -> Vec<(usize, String, How)> {
        split(body)
            .into_iter()
            .map(|p| (line_at(body, p.at), p.text, p.how))
            .collect()
    }

    #[test]
    fn a_body_is_split_at_its_semicolons_never_inside_quotes_or_comments() {
        let body =
            "-- é; a header\nSELECT 'a;€', \"b;\" /* ; /* ; */ ; */;\n\n  CREATE TEMP TABLE t (a int);\nSET x = 1; -- ;\nSET VARIABLE v = 1;\nFROM t";
        let pieces = [
            (2, "SELECT 'a;€', \"b;\" /* ; /* ; */ ; */", How::Explain),
            (4, "CREATE TEMP TABLE t (a int)", How::Run),
            (5, "SET x = 1", How::ParseOnly("SET".to_string())),
            (6, "SET VARIABLE v = 1", How::Run),
            (7, "FROM t", How::Explain),
        ];
        assert_eq!(
            texts(body),
            pieces.map(|(line, text, how)| (line, text.to_string(), how))
        );
        assert_eq!(texts("-- nothing but this\n;\n"), []);
    }

    /// The one reader of quoting (`quoted_end`) is held to DuckDB's: each body is two statements to both,
    /// and each piece parses on its own.
    #[test]
    fn what_is_split_is_what_duckdb_reads() {
        let duckdb = DuckDb::pinned(None, None).unwrap();
        for body in [
            "SELECT E'it\\'s;' AS a; SELECT 2",
            "SELECT e'\\\\' AS a; SELECT 2",
            "SELECT 'a\\' AS a; SELECT 2",
            "SELECT $$;'$$; SELECT 2",
            "SELECT $tag$;$$;$tag$; SELECT 2",
            "SELECT 1 -- it's;\rAS a; SELECT 2",
            "SELECT /* /* ; */ ' */ 1; SELECT 2",
            "SELECT 'a'';' AS \"b;\"\"\"; SELECT 2",
            "SELECT E'a'\n'\\'; ' AS x; SELECT 2",
            "SELECT E'a' -- ;'\n  -- ;'\n'\\'; ' AS x; SELECT 2",
            "SELECT E'a' AS x, '\\' AS y; SELECT 2",
            "SELECT 'a'\n'\\' AS x; SELECT 2",
            "\u{200b}SELECT 1;\u{feff}SELECT 2",
        ] {
            let pieces = split(body);
            assert_eq!(pieces.len(), 2, "{body:?}: {pieces:?}");
            for text in pieces.iter().map(|p| p.text.as_str()).chain([body]) {
                let said = duckdb.syntax_error(text).unwrap();
                assert!(said.is_none(), "{text:?}: {said:?}");
            }
        }
    }
}
