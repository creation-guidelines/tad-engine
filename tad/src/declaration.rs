//! The declaration of a base: its tables, fields, rules across tables and site, as the types tables.toml is read into.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The name of tables.toml's schema under schema/ at the repository's root, generated from [`Declaration`]
/// (the software-engineering canon's practice schema-from-the-types).
pub const DECLARATION_SCHEMA_FILE: &str = "tables.schema.json";

/// One field of a table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct Field {
    pub name: String,
    /// string, integer, number, boolean, date, datetime, or list (of strings)
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty", rename = "enum")]
    pub allowed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<f64>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One table: its fields, its key (a one-field key also names a row to the references that point at it), and pairs of fields that must differ in every row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct Table {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distinct: Vec<[String; 2]>,
    /// Pairs (a, b): when a is given, b is required.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<[String; 2]>,
    /// Rows may carry fields not declared here (a shared minimum that each project extends).
    #[serde(default, skip_serializing_if = "is_false")]
    pub extra_fields: bool,
    /// The field a new row is dated by: `tad set` fills it with today's date when it adds a row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dated: Option<String>,
    pub fields: Vec<Field>,
}

/// Ids unique across several tables.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct UniqueIds {
    pub tables: Vec<String>,
}

/// `field` ("table.field") names a row of one of `to` (by its key when that is one field, else by id); an empty value names nothing and passes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct Reference {
    pub field: String,
    pub to: Vec<String>,
}

/// Every row of `table` appears (by id) among the values of `within` ("table.field").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct AppearsIn {
    pub table: String,
    #[serde(rename = "in")]
    pub within: String,
}

/// In `table`, a relation of one of `kinds` is not also recorded the other way round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct NoMirror {
    pub table: String,
    pub from: String,
    pub to: String,
    pub kind: String,
    pub kinds: Vec<String>,
}

/// Rules across tables.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct Rules {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unique_ids: Vec<UniqueIds>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<Reference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appears_in: Vec<AppearsIn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub no_mirror: Vec<NoMirror>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.unique_ids.is_empty()
            && self.references.is_empty()
            && self.appears_in.is_empty()
            && self.no_mirror.is_empty()
    }
}

/// A repository's tables, declared as data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct Declaration {
    pub tables: BTreeMap<String, Table>,
    #[serde(default, skip_serializing_if = "Rules::is_empty")]
    pub rules: Rules,
    /// How the base presents itself on the web (optional; see view).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<Site>,
}

/// How the base presents itself on the web: what `tad view build` reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct Site {
    /// The viewer's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The field that names a row of `table`: its declared key when that is one field, else `id`.
pub fn name_field<'a>(tables: &'a BTreeMap<String, Table>, table: &str) -> &'a str {
    match tables.get(table).map(|t| t.key.as_slice()) {
        Some([one]) => one,
        _ => "id",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canon's practice schema-from-the-types: the committed schema is what the declaration's types
    /// generate (`UPDATE_SCHEMAS=1 cargo test` renews it).
    #[test]
    fn the_schema_of_tables_toml_is_fresh() {
        schema_from_types::hold::<Declaration>(&format!("../schema/{DECLARATION_SCHEMA_FILE}"));
    }
}
