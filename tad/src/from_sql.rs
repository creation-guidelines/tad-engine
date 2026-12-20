//! The translation of a schema written in SQL (as DuckDB writes it) into a declaration, refusing what it does not know.
use crate::declaration::{Declaration, Field, Table};
use anyhow::{bail, Context, Result};
use regex::Regex;

/// Translates a schema written in SQL (as DuckDB writes it) into a declaration.
pub fn from_sql(sql: &str) -> Result<Declaration> {
    use sqlparser::{ast::Statement, dialect::DuckDbDialect, parser::Parser};
    let cleaned = sql.replace(";;", ";");
    let statements = Parser::parse_sql(&DuckDbDialect {}, &cleaned)
        .context("the schema is not SQL this tool can read")?;
    let mut d = Declaration::default();
    for st in statements {
        let Statement::CreateTable(ct) = st else {
            bail!(
                "only CREATE TABLE is expected in a schema, found: {}",
                cut(&st.to_string())
            );
        };
        let name = unquote(&ct.name.to_string());
        let mut t = Table::default();
        let mut checks: Vec<String> = Vec::new();
        for c in &ct.columns {
            let mut f = Field {
                name: unquote(&c.name.to_string()),
                ty: type_of(&c.data_type.to_string())
                    .with_context(|| format!("{name}.{}", c.name))?,
                ..Default::default()
            };
            for o in &c.options {
                let txt = o.option.to_string();
                if txt == "NOT NULL" {
                    f.required = true;
                } else if txt.starts_with("PRIMARY KEY") {
                    f.required = true;
                    t.key.push(f.name.clone());
                } else if txt.starts_with("DEFAULT") || txt == "NULL" {
                } else if let Some(inner) = txt.strip_prefix("CHECK") {
                    checks.push(inner.to_string());
                } else {
                    bail!(
                        "{name}.{}: a column option this tool does not know: {txt}",
                        f.name
                    );
                }
            }
            t.fields.push(f);
        }
        for k in &ct.constraints {
            let txt = k.to_string();
            if let Some(cols) = txt.strip_prefix("PRIMARY KEY") {
                for c in names_in(cols) {
                    field_mut(&mut t, &name, &c)?.required = true;
                    t.key.push(c);
                }
            } else if let Some(inner) = txt.strip_prefix("CHECK") {
                checks.push(inner.to_string());
            } else {
                bail!(
                    "{name}: a table constraint this tool does not know: {}",
                    cut(&txt)
                );
            }
        }
        for c in &checks {
            apply_check(&mut t, &name, c)?;
        }
        d.tables.insert(name, t);
    }
    Ok(d)
}

/// Applies one CHECK, recognised from its printed form; refuses what it does not recognise.
fn apply_check(t: &mut Table, table: &str, text: &str) -> Result<()> {
    let mut e = strip_parens(text);
    // "(A IS NULL) OR (rule)": guarded by A. A rule about A itself is A's own rule (an empty value is
    // allowed anyway unless A is required); "B IS NOT NULL" means B is required when A is given; any
    // other rule guarded by another field is refused rather than guessed.
    let nullable = Regex::new(r"^\((\S+) IS NULL\)\s+OR\s+(\(.*\))$")?;
    let owned;
    let mut guard: Option<String> = None;
    if let Some(m) = nullable.captures(e) {
        guard = Some(unquote(&m[1]));
        owned = m[2].to_string();
        e = strip_parens(&owned);
    }
    let same = |name: &str| -> Result<()> {
        match &guard {
            Some(g) if *g != unquote(name) => bail!("{table}: a rule on {} guarded by {g}, which this tool does not know, refused rather than dropped", unquote(name)),
            _ => Ok(()),
        }
    };
    let quoted = r"'((?:[^']|'')*)'";
    let pat = Regex::new(&format!(r"^regexp_matches\(\s*(\S+?)\s*,\s*{quoted}\s*\)$"))?;
    let within = Regex::new(r"^(\S+)\s+IN\s+\((.*)\)$")?;
    let starts = Regex::new(&format!(r"^starts_with\(\s*(\S+?)\s*,\s*{quoted}\s*\)$"))?;
    let differ = Regex::new(r"^(\S+)\s*(?:<>|!=)\s*(\S+)$")?;
    let between = Regex::new(r"^(\S+)\s+BETWEEN\s+(-?[0-9.]+)\s+AND\s+(-?[0-9.]+)$")?;
    let not_null = Regex::new(r"^(\S+)\s+IS NOT NULL$")?;
    if let Some(m) = not_null.captures(e) {
        let f = unquote(&m[1]);
        match &guard {
            Some(g) if *g != f => t.requires.push([g.clone(), f]),
            _ => field_mut(t, table, &f)?.required = true,
        }
    } else if let Some(m) = pat.captures(e) {
        same(&m[1])?;
        field_mut(t, table, &m[1])?.pattern = Some(m[2].replace("''", "'"));
    } else if let Some(m) = within.captures(e) {
        same(&m[1])?;
        let items: Vec<String> = Regex::new(quoted)?
            .captures_iter(&m[2])
            .map(|c| c[1].replace("''", "'"))
            .collect();
        if items.is_empty() {
            bail!("{table}: an IN list with no plain values: {}", cut(e));
        }
        field_mut(t, table, &m[1])?.allowed = items;
    } else if let Some(m) = starts.captures(e) {
        same(&m[1])?;
        field_mut(t, table, &m[1])?.starts_with = Some(m[2].replace("''", "'"));
    } else if let Some(m) = between.captures(e) {
        same(&m[1])?;
        let f = field_mut(t, table, &m[1])?;
        f.minimum = Some(m[2].parse()?);
        f.maximum = Some(m[3].parse()?);
    } else if let Some(m) = differ.captures(e) {
        if guard.is_some() {
            bail!(
                "{table}: a guarded comparison, refused rather than dropped: {}",
                cut(e)
            );
        }
        t.distinct.push([unquote(&m[1]), unquote(&m[2])]);
    } else {
        bail!(
            "{table}: a check this tool does not know yet, refused rather than dropped: {}",
            cut(e)
        );
    }
    Ok(())
}

fn names_in(list: &str) -> Vec<String> {
    strip_parens(list)
        .split(',')
        .map(unquote)
        .filter(|s| !s.is_empty())
        .collect()
}

fn type_of(sql: &str) -> Result<String> {
    let t = sql.trim().to_uppercase();
    if t.ends_with("[]") {
        return Ok("list".into());
    }
    let base = t.split('(').next().unwrap_or("").trim();
    Ok(match base {
        "VARCHAR" | "TEXT" | "STRING" | "CHAR" | "UUID" => "string",
        "INTEGER" | "INT" | "BIGINT" | "SMALLINT" | "TINYINT" | "HUGEINT" | "UINTEGER"
        | "UBIGINT" => "integer",
        "DOUBLE" | "FLOAT" | "REAL" | "DECIMAL" | "NUMERIC" => "number",
        "BOOLEAN" | "BOOL" => "boolean",
        "DATE" => "date",
        "TIMESTAMP" | "DATETIME" | "TIMESTAMPTZ" => "datetime",
        other => bail!("a column type this tool does not know: {other}"),
    }
    .into())
}

fn field_mut<'a>(t: &'a mut Table, table: &str, name: &str) -> Result<&'a mut Field> {
    let name = unquote(name);
    t.fields
        .iter_mut()
        .find(|f| f.name == name)
        .with_context(|| format!("{table}: a check names a field it does not have: {name}"))
}

/// The text inside outer parentheses that enclose the whole expression, repeatedly.
fn strip_parens(mut s: &str) -> &str {
    loop {
        let t = s.trim();
        if !(t.starts_with('(') && t.ends_with(')')) {
            return t;
        }
        let mut depth = 0i32;
        let mut whole = true;
        for (i, ch) in t.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i != t.len() - 1 {
                        whole = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if !whole {
            return t;
        }
        s = &t[1..t.len() - 1];
    }
}

fn cut(s: &str) -> String {
    s.chars().take(160).collect()
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

/// A schema as DuckDB writes it: the fixture of the tests of this module, of `check` and of `edit`.
#[cfg(test)]
pub(crate) const SCHEMA: &str = r#"CREATE TABLE components(id VARCHAR PRIMARY KEY, "name" VARCHAR NOT NULL, category VARCHAR NOT NULL, CHECK(regexp_matches(id, '^[a-z0-9]+(-[a-z0-9]+)*$')), CHECK((category IN ('audio', 'display', 'other'))));;
CREATE TABLE sources(id VARCHAR PRIMARY KEY, title VARCHAR NOT NULL, url VARCHAR NOT NULL, "year" INTEGER, tags VARCHAR[] DEFAULT(main.list_value()) NOT NULL, CHECK(starts_with(url, 'https://')));;
CREATE TABLE relations(from_id VARCHAR, to_id VARCHAR, relation VARCHAR, PRIMARY KEY(from_id, to_id, relation), CHECK((from_id != to_id)));;
CREATE TABLE days(id VARCHAR PRIMARY KEY, entry_date DATE NOT NULL, readiness INTEGER, origin_year INTEGER, origin_author VARCHAR, CHECK(readiness BETWEEN 1 AND 9), CHECK(entry_date IS NOT NULL), CHECK(((origin_year IS NULL) OR (origin_author IS NOT NULL))), CHECK(((origin_year IS NULL) OR (origin_year BETWEEN 1950 AND 2100))));;"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duckdb_schema_becomes_a_declaration() {
        let d = from_sql(SCHEMA).unwrap();
        let c = &d.tables["components"];
        assert_eq!(c.key, vec!["id"]);
        assert_eq!(
            c.fields[0].pattern.as_deref(),
            Some("^[a-z0-9]+(-[a-z0-9]+)*$")
        );
        assert_eq!(c.fields[2].allowed, vec!["audio", "display", "other"]);
        assert!(
            c.fields[1].required && c.fields[1].name == "name",
            "quoted names unquoted"
        );
        let s = &d.tables["sources"];
        assert_eq!(s.fields[2].starts_with.as_deref(), Some("https://"));
        assert_eq!(
            (s.fields[3].ty.as_str(), s.fields[4].ty.as_str()),
            ("integer", "list")
        );
        let r = &d.tables["relations"];
        assert_eq!(r.key, vec!["from_id", "to_id", "relation"]);
        assert_eq!(
            r.distinct,
            vec![["from_id".to_string(), "to_id".to_string()]]
        );
        assert_eq!(d.tables["days"].fields[1].ty, "date");
        assert_eq!(
            (
                d.tables["days"].fields[2].minimum,
                d.tables["days"].fields[2].maximum
            ),
            (Some(1.0), Some(9.0))
        );
        assert_eq!(
            d.tables["days"].fields[3].minimum,
            Some(1950.0),
            "an empty-or-range check is a range"
        );
        assert_eq!(
            d.tables["days"].requires,
            vec![["origin_year".to_string(), "origin_author".to_string()]],
            "a guard on another field is a dependency"
        );
        assert!(
            !d.tables["days"].fields[4].required,
            "not required on its own"
        );
        assert!(from_sql(
            "CREATE TABLE t(a INTEGER, b VARCHAR, CHECK(((a IS NULL) OR (b IN ('x')))));"
        )
        .unwrap_err()
        .to_string()
        .contains("guarded by a"));
        let again: Declaration = toml::from_str(&toml::to_string(&d).unwrap()).unwrap();
        assert_eq!(again, d, "a declaration survives being written as TOML");
    }

    #[test]
    fn what_it_does_not_know_is_refused() {
        assert!(from_sql("CREATE TABLE t(a VARCHAR, CHECK(length(a) > 3));")
            .unwrap_err()
            .to_string()
            .contains("refused rather than dropped"));
        assert!(from_sql("CREATE TABLE t(a BLOB);").is_err());
        assert!(from_sql("CREATE VIEW v AS SELECT 1;").is_err());
    }
}
