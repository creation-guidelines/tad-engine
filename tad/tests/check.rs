//! `tad check` over the named statements (decision 2026-12-24-check-binds-the-statements): each file of
//! queries/ and records/ is parsed and bound against the declared tables, none of it run; what does not is
//! a problem named by file and line, and what could only be parsed is said. These ask tad's own DuckDB
//! (`tad engine`, which land-check runs before the tests).
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TABLES: &str = r#"
[tables.items]
key = ["id"]
fields = [
  { name = "id", type = "string", required = true },
  { name = "kind", type = "string" },
  { name = "size", type = "integer" },
  { name = "opened", type = "date" },
]
"#;

const ROWS: &str = "{\"id\":\"a\",\"kind\":\"big\",\"size\":2,\"opened\":\"2026-01-02\"}\n";

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn base(name: &str, statements: &[(&str, &str)]) -> Scratch {
    let root = std::env::temp_dir().join(format!("tad-check-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::write(root.join("tables.toml"), TABLES).unwrap();
    std::fs::write(root.join("data/items.json"), ROWS).unwrap();
    for (file, text) in statements {
        let file = root.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    Scratch(root)
}

fn check_with(dir: &Path, envs: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tad"))
        .arg("check")
        .env_remove("TAD_DUCKDB")
        .envs(envs.iter().copied())
        .current_dir(dir)
        .output()
        .unwrap()
}

fn check(dir: &Path) -> (String, String, i32) {
    said(&check_with(dir, &[]))
}

fn said(o: &Output) -> (String, String, i32) {
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
        o.status.code().unwrap_or(-1),
    )
}

#[test]
fn a_statement_that_does_not_parse_is_refused_by_file_and_line_and_left_as_it_is() {
    let text = "-- broken\nSELECT\n  id\nFRM items\nWHERE (id;\n";
    let b = base("parse", &[("queries/broken.sql", text)]);
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("queries/broken.sql:4: Parser Error: syntax error"),
        "{out}{err}"
    );
    assert!(out.contains("1 problems in 1 rows"), "{out}");
    assert_eq!(
        std::fs::read_to_string(b.0.join("queries/broken.sql")).unwrap(),
        text
    );
}

#[test]
fn a_column_or_table_that_is_gone_is_refused_at_its_line() {
    let b = base(
        "gone",
        &[
            (
                "queries/gone.sql",
                "-- é € gone column\n-- --kind string\nSELECT id,\n  colour\nFROM items\nWHERE kind = $kind;\n",
            ),
            (
                "records/two.sql",
                "-- its second statement names a table that is gone\n-- --id string\nDELETE FROM items WHERE id = $id;\n\nINSERT INTO things (id)\nVALUES ($id);\n",
            ),
            ("queries/fine.sql", "-- fine\nSELECT id FROM items;\n"),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("queries/gone.sql:4: Binder Error: Referenced column \"colour\" not found"),
        "{out}{err}"
    );
    assert!(
        out.contains("records/two.sql:5: Catalog Error: Table with name things does not exist"),
        "{out}{err}"
    );
    assert!(!out.contains("fine.sql"), "{out}");
    assert!(
        out.contains("2 problems in 1 rows and 3 statements"),
        "{out}"
    );
}

#[test]
fn a_header_tad_q_could_not_read_is_refused() {
    let b = base("header", &[("queries/q.sql", "-- q\nSELECT $nope;\n")]);
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("queries/q.sql:1: $nope is used but not declared"),
        "{out}{err}"
    );
}

#[test]
fn what_tad_q_and_tad_r_would_run_is_not_refused() {
    let b = base(
        "good",
        &[
            (
                "queries/since.sql",
                "-- since\n-- --since string\n-- --days integer = 3\n-- --kinds list?\nSELECT id, \"size\"\nFROM items\nWHERE opened >= $since AND opened > today() - INTERVAL $days DAY\n  AND ($kinds IS NULL OR list_contains($kinds, kind));\n",
            ),
            (
                "queries/pivot.sql",
                "-- a pivot takes its columns from the data\nPIVOT items ON kind USING sum(\"size\");\n",
            ),
            (
                "records/item.sql",
                "-- an item, guarded; a string given for a number\n-- --id string\n-- --size string\nSELECT CASE WHEN EXISTS (SELECT 1 FROM items WHERE id = $id) THEN error('there: ' || $id) END;\n\nCREATE TEMP TABLE given AS SELECT $id AS id;\n\nINSERT INTO items (id, \"size\")\nSELECT id, $size FROM given; -- after\n",
            ),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("all is well: 1 tables, 1 rows, 3 statements\n", "", 0)
    );
    assert_eq!(
        std::fs::read_to_string(b.0.join("data/items.json")).unwrap(),
        ROWS
    );
}

#[test]
fn what_needs_a_file_the_check_does_not_have_is_parsed_and_said_and_the_rest_still_bound() {
    let b = base(
        "file",
        &[(
            "records/report.sql",
            "-- rows of a report\n-- --report string\nINSERT INTO items (id)\nSELECT id FROM read_json_auto($report);\n\nDELETE FROM items WHERE nope = 1;\n",
        )],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("records/report.sql:6: Binder Error: Referenced column \"nope\""),
        "{out}{err}"
    );
    assert!(
        err.contains("parsed, not bound: records/report.sql:4 - Permission Error:"),
        "{err}"
    );

    std::fs::write(
        b.0.join("records/report.sql"),
        "-- rows of a report\n-- --report string\nINSERT INTO items (id)\nSELECT id FROM read_json_auto($report);\n",
    )
    .unwrap();
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("all is well"), "{out}");
    assert!(err.contains("parsed, not bound"), "{err}");
}

#[test]
fn a_base_with_no_statements_asks_no_duckdb() {
    let b = base("none", &[]);
    let (out, err, code) = said(&check_with(&b.0, &[("TAD_DUCKDB", "/nonexistent/duckdb")]));
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("all is well: 1 tables, 1 rows\n", "", 0)
    );
}

#[test]
fn statements_that_cannot_be_checked_are_never_all_well() {
    let b = base("noengine", &[("queries/q.sql", "-- q\nSELECT 1;\n")]);
    for engine in ["/nonexistent/duckdb", "/bin/false"] {
        let (out, err, code) = said(&check_with(&b.0, &[("TAD_DUCKDB", engine)]));
        assert_eq!(code, 1, "{engine}: {out}{err}");
        assert!(!out.contains("all is well"), "{out}");
        assert!(
            format!("{out}{err}").contains("the named statements were not checked"),
            "{out}{err}"
        );
    }
}

#[test]
fn a_failure_that_only_the_stand_in_value_or_an_unloaded_extension_makes_is_no_refusal() {
    let b = base(
        "value",
        &[
            (
                "queries/field.sql",
                "-- one field, chosen by name\n-- --field string\nSELECT struct_extract({a: 1}, $field);\n",
            ),
            (
                "queries/extension.sql",
                "-- an extension the check does not load\nSELECT '1.1.1.1'::INET;\n",
            ),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        err.contains("parsed, not bound: queries/field.sql:3 - Binder Error: Could not find key"),
        "{err}"
    );
    assert!(
        err.contains("parsed, not bound: queries/extension.sql:2 - Catalog Error"),
        "{err}"
    );
}

#[test]
fn a_gone_column_is_still_refused_where_the_data_does_not_load() {
    let b = base(
        "badrow",
        &[("queries/gone.sql", "-- gone\nSELECT colour FROM items;\n")],
    );
    std::fs::write(b.0.join("data/items.json"), "not a row\n").unwrap();
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("queries/gone.sql:2: Binder Error"),
        "{out}{err}"
    );
}

#[test]
fn a_word_no_statement_begins_with_is_a_syntax_error_and_a_byte_order_mark_hides_nothing() {
    let b = base(
        "misspelled",
        &[
            (
                "queries/misspelled.sql",
                "-- misspelled\nSELCT id FROM items;\n",
            ),
            (
                "queries/bom.sql",
                "\u{feff}-- marked\nSELECT colour FROM items;\n",
            ),
            (
                "queries/analyze.sql",
                "-- not a statement\n(ANALYZE) COPY (SELECT 1) TO 'p.csv';\n",
            ),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    for want in [
        "queries/misspelled.sql:2: Parser Error",
        "queries/bom.sql:2: Binder Error",
        "queries/analyze.sql:2: Parser Error",
    ] {
        assert!(out.contains(want), "{want} not in {out}{err}");
    }
}

#[test]
fn a_check_writes_no_file_and_reads_none() {
    let b = base(
        "shut",
        &[
            (
                "queries/copy.sql",
                "-- hidden after an escaped quote\nSELECT E'it\\'s' AS a; COPY (SELECT 1) TO 'quote.csv';\nSELECT 1; -- ;\rCOPY (SELECT 1) TO 'return.csv';\n",
            ),
            (
                "records/create.sql",
                "-- what is run can reach nothing\nCREATE TABLE got AS SELECT error(content) FROM read_text('tables.toml');\n",
            ),
            (
                "records/attach.sql",
                "-- nor make a database on disk\nATTACH 'made.db' AS m;\n",
            ),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 0, "{out}{err}");
    for made in ["quote.csv", "return.csv", "made.db"] {
        assert!(!b.0.join(made).exists(), "{made} was written: {out}{err}");
    }
    assert!(!format!("{out}{err}").contains("key ="), "{out}{err}");
    assert!(
        err.contains("records/create.sql:2 - Permission Error"),
        "{err}"
    );
}

#[test]
fn what_follows_a_statement_that_could_not_be_run_is_said_not_passed_over() {
    let b = base(
        "guard",
        &[(
            "records/guarded.sql",
            "-- a guard that fires on empty tables\nCREATE TEMP TABLE p AS SELECT CASE WHEN NOT EXISTS (SELECT 1 FROM items WHERE id = 'z') THEN error('no z') END AS x;\n\nDELETE FROM items WHERE nope = 1;\nSELECT * FROM p;\n",
        )],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("records/guarded.sql:4: Binder Error"),
        "{out}{err}"
    );
    for line in [2, 5] {
        assert!(
            err.contains(&format!("parsed, not bound: records/guarded.sql:{line} - ")),
            "{line}: {err}"
        );
    }
}

#[test]
fn what_an_earlier_statement_set_or_attached_is_there_for_the_next() {
    let b = base(
        "set",
        &[
            (
                "records/variable.sql",
                "-- a variable names a column\n-- --column string = id\nSET VARIABLE wanted = 'id';\nSELECT COLUMNS(getvariable('wanted')) FROM items;\n",
            ),
            (
                "records/schema.sql",
                "-- a database of its own\nATTACH ':memory:' AS m;\nCREATE TABLE m.t (secret VARCHAR, persistent VARCHAR);\nUSE m;\nSELECT secret, persistent FROM t;\nUSE memory;\nSELECT id FROM items;\n",
            ),
            (
                "records/quoted.sql",
                "-- an escaped quote in what makes a table\n-- --id string\nCREATE TEMP TABLE given AS SELECT $id AS id, E'\\'' AS q;\nSELECT id, q FROM given;\n",
            ),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("all is well: 1 tables, 1 rows, 3 statements\n", "", 0)
    );
}

#[test]
fn a_line_is_counted_in_characters_and_every_kind_of_statement_is_bound() {
    let b = base(
        "lines",
        &[
            (
                "queries/wide.sql",
                "-- wide\nSELECT 'éééééééééééééééééééééééééééééééééééééééé' AS a,\n  nope,\n  1\nFROM items;\n",
            ),
            ("queries/table.sql", "-- short\nTABLE gone;\n"),
            (
                "records/merge.sql",
                "-- merge\nMERGE INTO items USING items AS u ON items.nope = u.id WHEN MATCHED THEN DELETE;\n",
            ),
            ("records/truncate.sql", "-- truncate\nTRUNCATE gone;\n"),
            ("records/copy.sql", "-- copy\nCOPY (SELECT nope FROM items) TO 'x.csv';\n"),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    for want in [
        "queries/wide.sql:3: Binder Error",
        "queries/table.sql:2: Catalog Error",
        "records/merge.sql:2: Binder Error",
        "records/truncate.sql:2: Catalog Error",
        "records/copy.sql:2: Binder Error",
    ] {
        assert!(out.contains(want), "{want} not in {out}{err}");
    }
}

#[test]
fn a_query_that_ends_in_a_comment_runs_and_an_editors_lock_file_is_no_statement() {
    let b = base(
        "comment",
        &[(
            "queries/newest.sql",
            "-- newest\nSELECT id FROM items -- newest last",
        )],
    );
    std::os::unix::fs::symlink("nobody@nowhere.1", b.0.join("queries/.#newest.sql")).unwrap();
    let (out, err, code) = check(&b.0);
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("all is well: 1 tables, 1 rows, 1 statements\n", "", 0)
    );
    let q = Command::new(env!("CARGO_BIN_EXE_tad"))
        .args(["q", "newest", "--format", "csv"])
        .env_remove("TAD_DUCKDB")
        .current_dir(&b.0)
        .output()
        .unwrap();
    assert_eq!(said(&q), ("id\na\n".to_string(), String::new(), 0));
}

#[test]
fn only_what_may_name_what_was_not_made_is_left_unbound() {
    let b = base(
        "unmade",
        &[(
            "records/load.sql",
            "-- a table from a file, then what has nothing to do with it\n-- --file string\nCREATE TEMP TABLE g AS FROM read_csv($file);\nSELECT nope FROM items;\nSELECT * FROM gone;\nSELECT anything FROM g;\nCREATE TEMP TABLE h AS FROM g;\nFROM h;\n",
        )],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    for want in [
        "records/load.sql:4: Binder Error",
        "records/load.sql:5: Catalog Error",
        "2 problems in 1 rows and 1 statements",
    ] {
        assert!(out.contains(want), "{want} not in {out}{err}");
    }
    for line in [3, 6, 7, 8] {
        assert!(
            err.contains(&format!("parsed, not bound: records/load.sql:{line} - ")),
            "{line}: {err}"
        );
    }
}

#[test]
fn what_duckdb_takes_for_space_or_one_string_is_taken_so_here() {
    let b = base(
        "spaces",
        &[
            (
                "queries/pasted.sql",
                "-- a zero width space, pasted\n\u{200b}SELECT nope FROM items;\n",
            ),
            (
                "queries/continued.sql",
                "-- a string carried over a line keeps its escapes\nSELECT E'a'\n'\\'; ' AS x;\nSELECT nope FROM items;\n",
            ),
            (
                "records/session.sql",
                "-- the session's schema\nATTACH ':memory:' AS m;\nCREATE TABLE m.t (a int);\nSET SESSION schema = 'm';\nFROM t;\n",
            ),
        ],
    );
    let (out, err, code) = check(&b.0);
    assert_eq!(code, 1, "{out}{err}");
    for want in [
        "queries/pasted.sql:2: Binder Error",
        "queries/continued.sql:4: Binder Error",
        "2 problems in 1 rows and 3 statements",
    ] {
        assert!(out.contains(want), "{want} not in {out}{err}");
    }
    assert_eq!(err, "");
}
