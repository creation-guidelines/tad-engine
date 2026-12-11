//! The style file of tad fmt: `.sql-formatter.json` in each folder of .sql files, which sql-formatter reads
//! (`-c`) and tad reads the indentation from, for its post-pass. Where a folder has none, tad writes the
//! default - style D of decision 2026-12-11-sql-laid-out-by-sql-formatter: keywords, functions, types and
//! names kept as they are written, two-space indents, a call longer than 50 broken one argument a line,
//! AND/OR leading, `$name` parameters. Where one is there it is read as it is: sql-formatter's own options
//! are all open to it (its schema here names only what the default holds).
use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The style file's name, in the folder it styles.
pub const STYLE_FILE: &str = ".sql-formatter.json";

/// The name of its schema under schema/ at the repository's root, generated from [`Style`].
pub const STYLE_SCHEMA_FILE: &str = "sql-formatter-style.schema.json";

/// How a kind of word is cased: `preserve` keeps what was written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Case {
    Preserve,
    Upper,
    Lower,
}

/// Where a logical operator (AND, OR) goes when a condition is broken over lines.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Newline {
    Before,
    After,
}

/// The `$name` parameters of a named statement, as sql-formatter is told to read them.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ParamTypes {
    /// The prefixes of named parameters.
    pub named: Vec<String>,
}

/// What tad writes as a folder's `.sql-formatter.json`: sql-formatter's options (version 15), those the
/// default sets. The file may hold any other option sql-formatter takes; tad reads only the indentation.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    /// The SQL dialect.
    pub language: String,
    pub keyword_case: Case,
    pub function_case: Case,
    pub data_type_case: Case,
    pub identifier_case: Case,
    /// Spaces in one level of indentation.
    pub tab_width: usize,
    /// How long a parenthesised expression may be before each of its parts has a line of its own.
    pub expression_width: usize,
    pub logical_operator_newline: Newline,
    pub param_types: ParamTypes,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            language: "duckdb".to_string(),
            keyword_case: Case::Preserve,
            function_case: Case::Preserve,
            data_type_case: Case::Preserve,
            identifier_case: Case::Preserve,
            tab_width: 2,
            expression_width: 50,
            logical_operator_newline: Newline::Before,
            param_types: ParamTypes {
                named: vec!["$".to_string()],
            },
        }
    }
}

/// The schema of the style file at tad's release `version`: raw GitHub at its tag, the first line of the
/// file (the canon's practice schema-from-the-types).
pub fn schema_url(version: &str) -> String {
    schema_from_types::raw_url(
        env!("CARGO_PKG_REPOSITORY"),
        &format!("tad-v{version}"),
        &format!("schema/{STYLE_SCHEMA_FILE}"),
    )
}

/// The default style file as it is written: pretty JSON naming its schema on its first line, ending in a
/// newline.
pub fn default_text(version: &str) -> Result<String> {
    let json = serde_json::to_string_pretty(&Style::default())? + "\n";
    schema_from_types::named(schema_from_types::Format::Json, &json, &schema_url(version))
        .context("naming the style file's schema")
}

/// The two options of a style file tad reads: the width of one level of indentation, or tabs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Indentation {
    tab_width: Option<usize>,
    use_tabs: Option<bool>,
}

/// One level of indentation as the style file says (sql-formatter's default: two spaces).
pub fn indent_of(style_text: &str) -> Result<String> {
    let got: Indentation =
        serde_json::from_str(style_text).context("the style file is not JSON of options")?;
    Ok(if got.use_tabs == Some(true) {
        "\t".to_string()
    } else {
        " ".repeat(got.tab_width.unwrap_or(2))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canon's practice schema-from-the-types: the committed schema is what the style's types generate
    /// (`UPDATE_SCHEMAS=1 cargo test` renews it).
    #[test]
    fn the_schema_of_the_style_file_is_fresh() {
        schema_from_types::hold::<Style>(&format!("../schema/{STYLE_SCHEMA_FILE}"));
    }

    #[test]
    fn the_default_names_its_schema_first_and_is_style_d() {
        let text = default_text("1.2.3").unwrap();
        let first = text.lines().nth(1).unwrap();
        assert_eq!(
            first.trim(),
            "\"$schema\": \"https://raw.githubusercontent.com/creation-guidelines/tad-engine/tad-v1.2.3/schema/sql-formatter-style.schema.json\","
        );
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["language"], "duckdb");
        assert_eq!(json["expressionWidth"], 50);
        assert_eq!(json["logicalOperatorNewline"], "before");
        assert_eq!(json["paramTypes"]["named"][0], "$");
    }

    #[test]
    fn the_indentation_is_read_from_the_file_and_defaults_to_two_spaces() {
        assert_eq!(indent_of(&default_text("1.2.3").unwrap()).unwrap(), "  ");
        assert_eq!(indent_of(r#"{"tabWidth": 4}"#).unwrap(), "    ");
        assert_eq!(
            indent_of(r#"{"useTabs": true, "tabWidth": 4}"#).unwrap(),
            "\t"
        );
        assert_eq!(indent_of("{}").unwrap(), "  ");
        assert!(indent_of("not json").is_err());
    }
}
