//! Rows as files of JSON lines, written in canonical form and read two ways: `rows_of` skips a line that is not a row, `parse_rows` refuses it.
use crate::base::table_file;
use crate::declaration::Table;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::path::Path;

/// A row's canonical line: compact JSON, the declared fields in their declared order, an empty field
/// written as null - exactly as DuckDB writes it, so the switch to tad changes no byte.
pub fn canonical_line(t: &Table, row: &serde_json::Map<String, Value>) -> String {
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

pub(crate) fn write_rows(
    file: &Path,
    t: &Table,
    rows: &[serde_json::Map<String, Value>],
) -> Result<bool> {
    let new: String = rows.iter().map(|r| canonical_line(t, r) + "\n").collect();
    let old = read_text(file)?;
    if new == old {
        return Ok(false);
    }
    std::fs::write(file, new).with_context(|| format!("writing {}", file.display()))?;
    Ok(true)
}

/// The text of a table's file: empty where there is no such file, which is a table with no rows. A file
/// that is there and cannot be read (no right to it, not text, a folder) is an error - never read as empty,
/// which a table written after it would then be written over (a `set` on a file that was not UTF-8 left the
/// table as the one row, 2026-12-20).
pub(crate) fn read_text(file: &Path) -> Result<String> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e).with_context(|| format!("reading {}", file.display())),
    }
}

pub(crate) fn parse_rows(file: &Path) -> Result<Vec<serde_json::Map<String, Value>>> {
    let text = read_text(file)?;
    let mut rows = Vec::new();
    for (i, l) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        match serde_json::from_str::<Value>(l) {
            Ok(Value::Object(m)) => rows.push(m),
            _ => bail!("{}, line {}: not a JSON object", file.display(), i + 1),
        }
    }
    Ok(rows)
}

pub(crate) fn rows_of(dir: &Path, table: &str) -> Vec<serde_json::Map<String, Value>> {
    std::fs::read_to_string(table_file(dir, table))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| match serde_json::from_str::<Value>(l) {
            Ok(Value::Object(m)) => Some(m),
            _ => None,
        })
        .collect()
}

pub(crate) fn text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}
