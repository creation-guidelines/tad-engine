//! The rows of a table, which have one reader and one writer. A table is a file of JSON lines: [`Rows::read`]
//! reads it - a missing file said as such, one that cannot be read an error, each line numbered and a line
//! that is no row named by its number - and [`write_rows`] writes it, whole and only where it changes. What a
//! caller does with a missing file or a line that is no row is its own to say: it asks the reader and chooses.
use crate::base::table_file;
use crate::declaration::Table;
use crate::whole::write_whole;
use anyhow::{anyhow, Context, Result};
use serde_json::{Map, Value};
use std::path::Path;

/// A row: its fields by name.
pub(crate) type Row = Map<String, Value>;

/// A line of a table's file that is no row: not JSON, or JSON that is no object.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NotARow {
    /// The line's number in its file, from 1.
    pub(crate) line: usize,
}

impl std::fmt::Display for NotARow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: not a JSON object", self.line)
    }
}

impl std::error::Error for NotARow {}

/// A non-blank line of a table's file.
#[derive(Debug)]
pub(crate) enum Line {
    Row { number: usize, row: Row },
    NotARow(NotARow),
}

/// What a table's file holds: its text, and its non-blank lines, numbered as the file numbers them.
#[derive(Debug)]
pub(crate) struct Rows {
    text: String,
    lines: Vec<Line>,
}

impl Rows {
    /// The file `file` read: `None` where there is no such file, an error where there is one that cannot be
    /// read. A line that is no row is not an error here - it is a [`Line::NotARow`], for the caller to
    /// say, skip or refuse.
    pub(crate) fn read(file: &Path) -> Result<Option<Rows>> {
        Ok(read_text(file)?.map(Rows::of_text))
    }

    /// As [`Rows::read`], where a missing file is a table with no rows.
    pub(crate) fn read_or_empty(file: &Path) -> Result<Rows> {
        Ok(Rows::read(file)?.unwrap_or_else(|| Rows::of_text(String::new())))
    }

    /// As [`Rows::read`] for a reader that is only to look at the rows and goes on without them: a file that
    /// is missing and one that cannot be read are both `None`. `tad check`, the rules across tables and the
    /// viewer's count have always read an unreadable file as one that is not there; a change of its own
    /// can make it an error (it would end a check that now ends with the problems it found).
    pub(crate) fn readable(file: &Path) -> Option<Rows> {
        Rows::read(file).ok().flatten()
    }

    /// A table's text read as its lines.
    pub(crate) fn of_text(text: String) -> Rows {
        let lines = text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| match serde_json::from_str::<Value>(l) {
                Ok(Value::Object(row)) => Line::Row { number: i + 1, row },
                _ => Line::NotARow(NotARow { line: i + 1 }),
            })
            .collect();
        Rows { text, lines }
    }

    /// The text the file held.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// The non-blank lines, in order.
    pub(crate) fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// How many non-blank lines, rows or not.
    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    /// Every row, or the first line that is none.
    pub(crate) fn strict(self) -> Result<Vec<Row>, NotARow> {
        self.lines
            .into_iter()
            .map(|l| match l {
                Line::Row { row, .. } => Ok(row),
                Line::NotARow(bad) => Err(bad),
            })
            .collect()
    }

    /// As [`Rows::strict`], the error naming the `file` it was read from.
    pub(crate) fn strict_in(self, file: &Path) -> Result<Vec<Row>> {
        self.strict()
            .map_err(|bad| anyhow!("{}, {bad}", file.display()))
    }

    /// The rows, the lines that are none left out: for a caller whose lines that are no row are said by
    /// another (`tad check` names each).
    pub(crate) fn skipping_bad(self) -> Vec<Row> {
        self.lines
            .into_iter()
            .filter_map(|l| match l {
                Line::Row { row, .. } => Some(row),
                Line::NotARow(_) => None,
            })
            .collect()
    }
}

/// The text of `file`: `None` where there is no such file, an error where it cannot be read.
fn read_text(file: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", file.display())),
    }
}

/// Whether a table's file has anything in it - what the engine is asked to read: a file that is missing,
/// empty or out of reach is not.
pub(crate) fn has_content(file: &Path) -> bool {
    std::fs::metadata(file).is_ok_and(|m| m.len() > 0)
}

/// A row's canonical line: compact JSON, the declared fields in their declared order, an empty field
/// written as null - exactly as DuckDB writes it, so the switch to tad changes no byte.
pub fn canonical_line(t: &Table, row: &Map<String, Value>) -> String {
    let parts: Vec<String> = t
        .fields
        .iter()
        .map(|f| {
            format!(
                "{}:{}",
                Value::String(f.name.clone()),
                row.get(&f.name).cloned().unwrap_or(Value::Null)
            )
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}

/// `rows` written to `file` in canonical form, whole, and only where that differs from what is there (a
/// file not there is as an empty one); whether it was written. A file that cannot be read is an error, never
/// read as empty and written over.
pub(crate) fn write_rows(file: &Path, t: &Table, rows: &[Row]) -> Result<bool> {
    let new: String = rows.iter().map(|r| canonical_line(t, r) + "\n").collect();
    let old = read_text(file)?.unwrap_or_default();
    if new == old {
        return Ok(false);
    }
    write_whole(file, new).with_context(|| format!("writing {}", file.display()))?;
    Ok(true)
}

/// Every row of `file`, a missing file having none; a line that is no row is an error naming its number.
pub(crate) fn parse_rows(file: &Path) -> Result<Vec<Row>> {
    Rows::read_or_empty(file)?.strict_in(file)
}

/// The rows of `table` in `dir`, as the rules across tables read them: a table whose file is missing or
/// cannot be read has none, and a line that is no row is left out (`tad check` says it).
pub(crate) fn rows_of(dir: &Path, table: &str) -> Vec<Row> {
    Rows::readable(&table_file(dir, table))
        .map(Rows::skipping_bad)
        .unwrap_or_default()
}

pub(crate) fn text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Rows {
        Rows::of_text(text.to_string())
    }

    #[test]
    fn lines_are_numbered_as_the_file_numbers_them_and_blank_ones_are_no_lines() {
        let r = rows("{\"id\":\"a\"}\n\n  \nnot json\n[1]\r\n{\"id\":\"b\"}");
        assert_eq!(r.len(), 4);
        let numbers: Vec<Option<usize>> = r
            .lines()
            .iter()
            .map(|l| match l {
                Line::Row { number, .. } => Some(*number),
                Line::NotARow(_) => None,
            })
            .collect();
        assert_eq!(numbers, [Some(1), None, None, Some(6)]);
        assert_eq!(r.strict().unwrap_err(), NotARow { line: 4 });
    }

    #[test]
    fn a_line_that_is_no_row_is_named_by_its_number_or_left_out() {
        let text = "{\"id\":\"a\"}\nnot json\n{\"id\":\"b\"}\n";
        assert_eq!(
            rows(text)
                .strict_in(Path::new("data/items.json"))
                .unwrap_err()
                .to_string(),
            "data/items.json, line 2: not a JSON object"
        );
        let kept = rows(text).skipping_bad();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[1]["id"], "b");
    }

    #[test]
    fn a_missing_file_is_none_and_a_folder_where_it_should_be_is_an_error() {
        let dir = std::env::temp_dir().join(format!("tad-rows-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder.json")).unwrap();
        assert!(Rows::read(&dir.join("missing.json")).unwrap().is_none());
        assert_eq!(
            Rows::read_or_empty(&dir.join("missing.json"))
                .unwrap()
                .len(),
            0
        );
        assert!(parse_rows(&dir.join("missing.json")).unwrap().is_empty());
        let e = Rows::read(&dir.join("folder.json"))
            .unwrap_err()
            .to_string();
        assert!(e.starts_with("reading "), "{e}");
        assert!(Rows::readable(&dir.join("folder.json")).is_none());
        assert!(!has_content(&dir.join("missing.json")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
