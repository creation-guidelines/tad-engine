//! The rows of each table checked against its declaration: types, required fields, allowed values, patterns, ranges, keys.
use crate::base::table_file;
use crate::declaration::{Declaration, Table};
use crate::rows::{Line, Rows};
use crate::rules::check_rules;
use anyhow::{Context, Result};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// Every row of every declared table in `dir` (one file of JSON lines each, named by [`table_file`]) checked
/// against the declaration. Returns the problems found, each naming its table and row.
pub fn check(dir: &Path, d: &Declaration) -> Result<(usize, Vec<String>)> {
    let mut problems = Vec::new();
    let mut rows = 0;
    for (name, t) in &d.tables {
        let file = table_file(dir, name);
        // a table with no file, or one that cannot be read, has no rows to check
        let Some(file_rows) = Rows::readable(&file) else {
            continue;
        };
        let patterns = patterns_of(t)
            .with_context(|| format!("{name}: a pattern is not a regular expression"))?;
        let mut keys: HashSet<String> = HashSet::new();
        for line in file_rows.lines() {
            rows += 1;
            let (number, row) = match line {
                Line::Row { number, row } => (*number, row),
                Line::NotARow(bad) => {
                    problems.push(format!("{name}, {bad}"));
                    continue;
                }
            };
            let at = format!("{name}, line {number}");
            for p in row_problems(t, row, &patterns) {
                problems.push(format!("{at}: {p}"));
            }
            if !t.key.is_empty() {
                let k: Vec<String> = t
                    .key
                    .iter()
                    .map(|f| row.get(f).map(|v| v.to_string()).unwrap_or_default())
                    .collect();
                if !keys.insert(k.join("\u{1f}")) {
                    problems.push(format!(
                        "{at}: the key ({}) is not unique: {}",
                        t.key.join(", "),
                        k.join(", ")
                    ));
                }
            }
        }
    }
    problems.extend(check_rules(dir, &d.tables, &d.rules)?);
    Ok((rows, problems))
}

/// One row checked against its table: undeclared fields (unless the table allows extra fields),
/// types, required fields, allowed values, patterns, prefixes, ranges, differing pairs and
/// dependencies. A key's uniqueness and the rules across tables need the whole data: see `check`.
pub fn check_row(t: &Table, row: &serde_json::Map<String, Value>) -> Result<Vec<String>> {
    let patterns = patterns_of(t).context("a pattern is not a regular expression")?;
    Ok(row_problems(t, row, &patterns))
}

fn patterns_of(t: &Table) -> std::result::Result<BTreeMap<&str, Regex>, regex::Error> {
    t.fields
        .iter()
        .filter_map(|f| {
            f.pattern
                .as_ref()
                .map(|p| Regex::new(p).map(|r| (f.name.as_str(), r)))
        })
        .collect()
}

fn row_problems(
    t: &Table,
    row: &serde_json::Map<String, Value>,
    patterns: &BTreeMap<&str, Regex>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if !t.extra_fields {
        for k in row.keys() {
            if !t.fields.iter().any(|f| &f.name == k) {
                problems.push(format!("the field {k} is not declared"));
            }
        }
    }
    for f in &t.fields {
        let v = match row.get(&f.name) {
            None | Some(Value::Null) => {
                if f.required {
                    problems.push(format!("{} is required", f.name));
                }
                continue;
            }
            Some(v) => v,
        };
        if !type_fits(&f.ty, v) {
            problems.push(format!("{} should be a {}, not {v}", f.name, f.ty));
            continue;
        }
        if let Some(n) = v.as_f64() {
            if f.minimum.is_some_and(|m| n < m) || f.maximum.is_some_and(|m| n > m) {
                problems.push(format!(
                    "{} {n} is outside {} to {}",
                    f.name,
                    f.minimum.unwrap_or(f64::MIN),
                    f.maximum.unwrap_or(f64::MAX)
                ));
            }
        }
        if let Some(s) = v.as_str() {
            if !f.allowed.is_empty() && !f.allowed.iter().any(|a| a == s) {
                problems.push(format!(
                    "{} '{s}' is not one of: {}",
                    f.name,
                    f.allowed.join(", ")
                ));
            }
            if let Some(r) = patterns.get(f.name.as_str()) {
                if !r.is_match(s) {
                    problems.push(format!("{} '{s}' does not match {}", f.name, r.as_str()));
                }
            }
            if let Some(p) = &f.starts_with {
                if !s.starts_with(p.as_str()) {
                    problems.push(format!("{} '{s}' should start with {p}", f.name));
                }
            }
        }
    }
    for [a, b] in &t.distinct {
        if row.get(a).is_some() && row.get(a) == row.get(b) {
            problems.push(format!("{a} and {b} must differ"));
        }
    }
    for [a, b] in &t.requires {
        let given = |k: &str| row.get(k).is_some_and(|v| !v.is_null());
        if given(a) && !given(b) {
            problems.push(format!("{b} is required when {a} is given"));
        }
    }
    problems
}

fn type_fits(ty: &str, v: &Value) -> bool {
    match ty {
        "string" => v.is_string(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "date" => v.as_str().is_some_and(|s| s.len() == 10 && is_date(s)),
        "datetime" => v.as_str().is_some_and(is_date),
        "list" => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
        _ => false,
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !s[..10]
            .chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let (m, d): (u32, u32) = (s[5..7].parse().unwrap_or(0), s[8..10].parse().unwrap_or(0));
    (1..=12).contains(&m) && (1..=31).contains(&d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_sql::{from_sql, SCHEMA};

    #[test]
    fn every_kind_of_problem_is_found() {
        let d = from_sql(SCHEMA).unwrap();
        let dir = std::env::temp_dir().join(format!("tad-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("components.json"),
            "{\"id\":\"mic\",\"name\":\"Mic\",\"category\":\"audio\"}\n",
        )
        .unwrap();
        assert_eq!(check(&dir, &d).unwrap(), (1, vec![]), "a good row passes");
        std::fs::write(
            dir.join("components.json"),
            "{\"id\":\"Bad Id\",\"name\":\"X\",\"category\":\"audio\"}\n{\"id\":\"a\",\"category\":\"maybe\"}\n{\"id\":\"b\",\"name\":\"B\",\"category\":\"other\",\"extra\":1}\n{\"id\":\"b\",\"name\":\"B\",\"category\":\"other\"}\n",
        )
        .unwrap();
        std::fs::write(dir.join("sources.json"), "{\"id\":\"s\",\"title\":\"T\",\"url\":\"http://x\",\"year\":\"1999\",\"tags\":[\"a\"]}\n").unwrap();
        std::fs::write(
            dir.join("relations.json"),
            "{\"from_id\":\"a\",\"to_id\":\"a\",\"relation\":\"r\"}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("days.json"),
            "{\"id\":\"d\",\"entry_date\":\"2026-13-01\",\"readiness\":12,\"origin_year\":2001}\n",
        )
        .unwrap();
        let (_, p) = check(&dir, &d).unwrap();
        let all = p.join("\n");
        for want in [
            "does not match",
            "name is required",
            "'maybe' is not one of",
            "extra is not declared",
            "is not unique",
            "should start with https://",
            "year should be a integer",
            "must differ",
            "entry_date should be a date",
            "readiness 12 is outside 1 to 9",
            "origin_author is required when origin_year is given",
        ] {
            assert!(all.contains(want), "missing '{want}' in:\n{all}");
        }
    }
}
