//! The rules across tables - unique ids, references, appearances, mirrored relations - checked against the rows.
use crate::declaration::{name_field, Rules, Table};
use crate::rows::{rows_of, text};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// The rules across tables, checked against the rows in `dir`; `tables` says how each names its rows.
pub fn check_rules(dir: &Path, tables: &BTreeMap<String, Table>, r: &Rules) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let ids = |to: &[String]| -> HashSet<String> {
        to.iter()
            .flat_map(|t| {
                let f = name_field(tables, t);
                rows_of(dir, t)
                    .into_iter()
                    .filter_map(move |m| text(m.get(f)))
            })
            .collect()
    };
    for u in &r.unique_ids {
        let mut seen: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for t in &u.tables {
            let f = name_field(tables, t);
            for m in rows_of(dir, t) {
                if let Some(id) = text(m.get(f)) {
                    seen.entry(id).or_default().push(t);
                }
            }
        }
        for (id, ts) in seen.iter().filter(|(_, ts)| ts.len() > 1) {
            problems.push(format!(
                "the id '{id}' is used more than once, in: {}",
                ts.join(", ")
            ));
        }
    }
    for x in &r.references {
        let (table, field) = split_field(&x.field)?;
        let known = ids(&x.to);
        for m in rows_of(dir, table) {
            if let Some(v) = text(m.get(field)) {
                if !known.contains(&v) {
                    problems.push(format!(
                        "{table}: {field} '{v}' names nothing in {}",
                        x.to.join(" or ")
                    ));
                }
            }
        }
    }
    for a in &r.appears_in {
        let (table, field) = split_field(&a.within)?;
        let found: HashSet<String> = rows_of(dir, table)
            .iter()
            .filter_map(|m| text(m.get(field)))
            .collect();
        let f = name_field(tables, &a.table);
        for m in rows_of(dir, &a.table) {
            if let Some(id) = text(m.get(f)) {
                if !found.contains(&id) {
                    problems.push(format!(
                        "{}: '{id}' appears nowhere in {}",
                        a.table, a.within
                    ));
                }
            }
        }
    }
    for n in &r.no_mirror {
        let rows = rows_of(dir, &n.table);
        let all: HashSet<(String, String, String)> = rows
            .iter()
            .filter_map(|m| {
                Some((
                    text(m.get(&n.from))?,
                    text(m.get(&n.to))?,
                    text(m.get(&n.kind))?,
                ))
            })
            .filter(|(_, _, k)| n.kinds.contains(k))
            .collect();
        let mut found: Vec<&(String, String, String)> = all
            .iter()
            .filter(|(a, b, k)| a < b && all.contains(&(b.clone(), a.clone(), k.clone())))
            .collect();
        found.sort();
        for (a, b, k) in found {
            problems.push(format!(
                "{}: '{a}' {k} '{b}' is recorded both ways",
                n.table
            ));
        }
    }
    Ok(problems)
}

fn split_field(f: &str) -> Result<(&str, &str)> {
    f.split_once('.')
        .with_context(|| format!("'{f}' should be table.field"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_across_tables_are_checked() {
        let dir = std::env::temp_dir().join(format!("tad-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let w = |t: &str, s: &str| std::fs::write(dir.join(format!("{t}.json")), s).unwrap();
        w("devices", "{\"id\":\"surya\"}\n{\"id\":\"mic\"}\n");
        w("components", "{\"id\":\"mic\"}\n");
        w(
            "support",
            "{\"device_id\":\"surya\"}\n{\"device_id\":\"nowhere\"}\n{\"device_id\":null}\n",
        );
        w("sources", "{\"id\":\"cited\"}\n{\"id\":\"lonely\"}\n");
        w("cites", "{\"source_id\":\"cited\"}\n");
        w("relations", "{\"from_id\":\"a\",\"to_id\":\"b\",\"relation\":\"pairs-with\"}\n{\"from_id\":\"b\",\"to_id\":\"a\",\"relation\":\"pairs-with\"}\n{\"from_id\":\"a\",\"to_id\":\"c\",\"relation\":\"uses\"}\n{\"from_id\":\"c\",\"to_id\":\"a\",\"relation\":\"uses\"}\n");
        let r: Rules = toml::from_str(
            r#"
[[unique_ids]]
tables = ["devices", "components"]
[[references]]
field = "support.device_id"
to = ["devices"]
[[appears_in]]
table = "sources"
in = "cites.source_id"
[[no_mirror]]
table = "relations"
from = "from_id"
to = "to_id"
kind = "relation"
kinds = ["pairs-with"]
"#,
        )
        .unwrap();
        let p = check_rules(&dir, &BTreeMap::new(), &r).unwrap().join("\n");
        assert!(
            p.contains("the id 'mic' is used more than once, in: devices, components"),
            "{p}"
        );
        assert!(
            p.contains("device_id 'nowhere' names nothing in devices") && !p.contains("null"),
            "an empty reference passes: {p}"
        );
        assert!(
            p.contains("'lonely' appears nowhere in cites.source_id") && !p.contains("'cited'"),
            "{p}"
        );
        assert!(
            p.contains("'a' pairs-with 'b' is recorded both ways") && !p.contains("uses"),
            "only the symmetric kinds: {p}"
        );
        assert_eq!(p.lines().count(), 4, "{p}");
    }

    #[test]
    fn a_reference_names_a_row_by_the_one_field_of_its_key() {
        let dir = std::env::temp_dir().join(format!("tad-refkey-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let w = |t: &str, s: &str| std::fs::write(dir.join(format!("{t}.json")), s).unwrap();
        w("backlog", "{\"id\":\"x\"}\n");
        w(
            "parts",
            "{\"component\":\"audio-mic\"}\n{\"component\":\"x\"}\n",
        );
        w(
            "notes",
            "{\"about\":\"audio-mic\"}\n{\"about\":\"x\"}\n{\"about\":\"nothing\"}\n",
        );
        let mut tables = BTreeMap::new();
        tables.insert(
            "parts".to_string(),
            Table {
                key: vec!["component".to_string()],
                ..Default::default()
            },
        );
        let r: Rules = toml::from_str(
            r#"
[[unique_ids]]
tables = ["backlog", "parts"]
[[references]]
field = "notes.about"
to = ["backlog", "parts"]
"#,
        )
        .unwrap();
        let p = check_rules(&dir, &tables, &r).unwrap().join("\n");
        assert!(
            p.contains("about 'nothing' names nothing in backlog or parts"),
            "{p}"
        );
        assert!(
            !p.contains("'audio-mic'"),
            "a part is named by its key: {p}"
        );
        assert!(
            p.contains("the id 'x' is used more than once, in: backlog, parts"),
            "{p}"
        );
        assert_eq!(p.lines().count(), 2, "{p}");
    }
}
