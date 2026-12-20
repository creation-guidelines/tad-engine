//! The edits of a base's rows - canonical rewriting and the checked setting of one row - each kept only when every rule holds.
use crate::base::table_file;
use crate::calendar::today;
use crate::check::check;
use crate::declaration::{Declaration, Field};
use crate::rows::{text, write_rows, Rows};
use crate::whole::write_whole;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::path::Path;

/// Rewrites every declared table in canonical form, keeping its rows in their order - only when the
/// data checks out, as Python's canon validated on import. Returns the tables whose files changed.
pub fn canon(dir: &Path, d: &Declaration) -> Result<Vec<String>> {
    let (_, problems) = check(dir, d)?;
    if !problems.is_empty() {
        bail!(
            "{} problems - canon writes nothing until they are fixed:\n{}",
            problems.len(),
            problems.join("\n")
        );
    }
    let mut changed = Vec::new();
    for (name, t) in &d.tables {
        let file = table_file(dir, name);
        // a table with no file has nothing to rewrite
        let Some(rows) = Rows::read(&file)? else {
            continue;
        };
        if write_rows(&file, t, &rows.strict_in(&file)?)? {
            changed.push(name.clone());
        }
    }
    Ok(changed)
}

/// Adds or updates one row (found by its key), then checks the whole repository; if anything breaks,
/// the file is put back as it was and the problems are named. New rows go at the end, as DuckDB would.
pub fn set(
    dir: &Path,
    d: &Declaration,
    table: &str,
    key: &[String],
    changes: &[(String, String)],
) -> Result<String> {
    let t = d
        .tables
        .get(table)
        .with_context(|| format!("no table {table} is declared"))?;
    if t.key.is_empty() || key.len() != t.key.len() {
        bail!(
            "{table} is keyed by ({}); give that many --key values",
            t.key.join(", ")
        );
    }
    let file = table_file(dir, table);
    // a table with no file yet is one with no rows, made by this set
    let read = Rows::read_or_empty(&file)?;
    let old = read.text().to_string();
    let mut rows = read.strict_in(&file)?;
    let pos = rows.iter().position(|r| {
        t.key
            .iter()
            .zip(key)
            .all(|(k, v)| text(r.get(k)).as_deref() == Some(v.as_str()))
    });
    let mut row = match pos {
        Some(i) => rows[i].clone(),
        None => t
            .key
            .iter()
            .zip(key)
            .map(|(k, v)| {
                Ok((
                    k.clone(),
                    typed(
                        t.fields
                            .iter()
                            .find(|f| &f.name == k)
                            .context("a key field is not declared")?,
                        v,
                    )?,
                ))
            })
            .collect::<Result<_>>()?,
    };
    for (f, v) in changes {
        if t.key.contains(f) {
            bail!("{f} is part of the key, given by --key");
        }
        let field = t
            .fields
            .iter()
            .find(|x| &x.name == f)
            .with_context(|| format!("{table} has no field {f}"))?;
        row.insert(f.clone(), typed(field, v)?);
    }
    if pos.is_none() {
        if let Some(f) = &t.dated {
            if row.get(f).is_none_or(Value::is_null) {
                row.insert(f.clone(), Value::String(today()));
            }
        }
    }
    let added = pos.is_none();
    match pos {
        Some(i) => rows[i] = row,
        None => rows.push(row),
    }
    write_rows(&file, t, &rows)?;
    let (_, problems) = check(dir, d)?;
    if !problems.is_empty() {
        write_whole(&file, old)?;
        bail!(
            "nothing changed - this would break {} rule(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    }
    Ok(format!(
        "{} {table}/{}",
        if added { "added" } else { "updated" },
        key.join("/")
    ))
}

/// A value for a field, typed by its declaration; an empty value is null.
fn typed(f: &Field, s: &str) -> Result<Value> {
    if s.is_empty() {
        return Ok(Value::Null);
    }
    Ok(match f.ty.as_str() {
        "integer" => Value::from(
            s.trim()
                .parse::<i64>()
                .with_context(|| format!("{} is a whole number, not '{s}'", f.name))?,
        ),
        "number" => Value::from(
            s.trim()
                .parse::<f64>()
                .with_context(|| format!("{} is a number, not '{s}'", f.name))?,
        ),
        "boolean" => match s.trim() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => bail!("{} is true or false, not '{s}'", f.name),
        },
        "list" => Value::Array(
            s.split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(|x| Value::String(x.into()))
                .collect(),
        ),
        _ => Value::String(s.into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::check_row;
    use crate::declaration::Table;
    use crate::from_sql::{from_sql, SCHEMA};

    #[test]
    fn canon_writes_declared_order_with_nulls_and_set_checks_before_it_keeps() {
        let d = from_sql(SCHEMA).unwrap();
        let dir = std::env::temp_dir().join(format!("tad-canon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("components.json");
        std::fs::write(
            &f,
            "{\"category\": \"audio\", \"id\": \"mic\", \"name\": \"Микрофон \\\"1\\\"\"}\n",
        )
        .unwrap();
        assert_eq!(canon(&dir, &d).unwrap(), vec!["components"]);
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            "{\"id\":\"mic\",\"name\":\"Микрофон \\\"1\\\"\",\"category\":\"audio\"}\n"
        );
        assert!(
            canon(&dir, &d).unwrap().is_empty(),
            "canonical data is left byte for byte"
        );
        assert_eq!(
            set(
                &dir,
                &d,
                "components",
                &["mic".into()],
                &[("category".into(), "display".into())]
            )
            .unwrap(),
            "updated components/mic"
        );
        assert_eq!(
            set(
                &dir,
                &d,
                "components",
                &["cam".into()],
                &[
                    ("name".into(), "Camera".into()),
                    ("category".into(), "other".into())
                ]
            )
            .unwrap(),
            "added components/cam"
        );
        assert!(
            std::fs::read_to_string(&f)
                .unwrap()
                .ends_with("{\"id\":\"cam\",\"name\":\"Camera\",\"category\":\"other\"}\n"),
            "new rows at the end"
        );
        let before = std::fs::read_to_string(&f).unwrap();
        let e = set(
            &dir,
            &d,
            "components",
            &["mic".into()],
            &[("category".into(), "maybe".into())],
        )
        .unwrap_err()
        .to_string();
        assert!(
            e.contains("nothing changed") && e.contains("'maybe' is not one of"),
            "{e}"
        );
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            before,
            "a refused edit leaves the file as it was"
        );
        std::fs::write(dir.join("days.json"), "").unwrap();
        assert_eq!(
            set(
                &dir,
                &d,
                "days",
                &["d".into()],
                &[
                    ("entry_date".into(), "2026-11-11".into()),
                    ("readiness".into(), "3".into())
                ]
            )
            .unwrap(),
            "added days/d"
        );
        assert!(
            std::fs::read_to_string(dir.join("days.json"))
                .unwrap()
                .contains("\"readiness\":3,\"origin_year\":null"),
            "typed by the declaration, empty fields null"
        );
    }

    #[test]
    fn extra_fields_dated_rows_and_one_row_checked() {
        let t: Table = toml::from_str(
            r#"
key = ["id"]
extra_fields = true
dated = "opened"
fields = [{ name = "id", type = "string", required = true }, { name = "status", type = "string", enum = ["open", "done"] }, { name = "opened", type = "string" }]
"#,
        )
        .unwrap();
        let row = |s: &str| match serde_json::from_str::<Value>(s).unwrap() {
            Value::Object(m) => m,
            _ => unreachable!(),
        };
        assert!(
            check_row(&t, &row(r#"{"id":"a","status":"open","mine":1}"#))
                .unwrap()
                .is_empty(),
            "an extra field is allowed"
        );
        let p = check_row(&t, &row(r#"{"status":"maybe"}"#))
            .unwrap()
            .join("\n");
        assert!(
            p.contains("id is required") && p.contains("'maybe' is not one of"),
            "{p}"
        );
        let mut strict = t.clone();
        strict.extra_fields = false;
        assert!(check_row(&strict, &row(r#"{"id":"a","mine":1}"#))
            .unwrap()
            .join("")
            .contains("mine is not declared"));
        let d = Declaration {
            tables: [("items".to_string(), t)].into_iter().collect(),
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("tad-dated-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("items.json"), "").unwrap();
        set(
            &dir,
            &d,
            "items",
            &["x".into()],
            &[("status".into(), "open".into())],
        )
        .unwrap();
        let line = std::fs::read_to_string(dir.join("items.json")).unwrap();
        assert!(
            line.contains(&format!("\"opened\":\"{}\"", today())),
            "a new row is dated: {line}"
        );
        let day = today();
        assert!(
            day.len() == 10
                && day.as_bytes()[4] == b'-'
                && day[..4].parse::<i32>().unwrap() >= 2026,
            "{day}"
        );
    }
}
