//! What each command does with a table's file - a canonical one, a non-canonical one, one with a line that is
//! no row, one that is missing, one that cannot be read - pinned byte for byte (remark
//! tad-rows-read-and-written-seven-ways), so that a change to how the rows are read or written moves none
//! of them unseen. A place where a command's answer moved is marked "was:" with what it said before.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const TABLES: &str = r#"[tables.targets]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "note", type = "string" }]

[tables.refs]
key = ["id"]
fields = [{ name = "id", type = "string", required = true }, { name = "to", type = "string" }]

[[rules.references]]
field = "refs.to"
to = ["targets"]
"#;

/// A scratch base of two tables and a reference between them, with no table file yet.
struct Base(PathBuf);

impl Base {
    fn new(name: &str) -> Base {
        let root = std::env::temp_dir().join(format!("tad-rows-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("tables.toml"), TABLES).unwrap();
        Base(root)
    }

    fn table(&self, name: &str, text: &str) -> &Base {
        std::fs::write(self.file(name), text).unwrap();
        self
    }

    fn file(&self, table: &str) -> PathBuf {
        self.0.join("data").join(format!("{table}.json"))
    }

    fn read(&self, table: &str) -> String {
        std::fs::read_to_string(self.file(table)).unwrap()
    }

    fn run(&self, args: &[&str]) -> Said {
        let o = Command::new(env!("CARGO_BIN_EXE_tad"))
            .args(args)
            .env_remove("TAD_HOME")
            .env_remove("TAD_DUCKDB")
            .current_dir(&self.0)
            .output()
            .unwrap();
        Said {
            out: String::from_utf8(o.stdout).unwrap(),
            err: String::from_utf8(o.stderr).unwrap(),
            code: o.status.code().unwrap(),
        }
    }

    /// Takes the right to read `table`'s file away (mode 000). False where that takes nothing away - root
    /// reads every file - and the test says on stderr that it did not run: what it holds for a file that is
    /// not text, or a folder, is held by the tests of those, which root runs too.
    fn made_unreadable(&self, table: &str) -> bool {
        std::fs::set_permissions(self.file(table), std::fs::Permissions::from_mode(0o000)).unwrap();
        let unreadable = std::fs::read(self.file(table)).is_err();
        if !unreadable {
            eprintln!(
                "SKIPPED: this process reads a file of mode 000 (it runs as root), so what a file it cannot read does is not tested here"
            );
        }
        unreadable
    }

    /// The table's file as bytes that are no text (a lone 0xff is no UTF-8).
    fn table_that_is_not_text(&self, table: &str) -> &Base {
        std::fs::write(self.file(table), b"{\"id\":\"a\"}\n\xff\xfe\n").unwrap();
        self
    }

    /// A folder where the table's file should be.
    fn table_that_is_a_folder(&self, table: &str) -> &Base {
        std::fs::create_dir_all(self.file(table)).unwrap();
        self
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        if self.file("targets").is_file() {
            let _ = std::fs::set_permissions(
                self.file("targets"),
                std::fs::Permissions::from_mode(0o644),
            );
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
struct Said {
    out: String,
    err: String,
    code: i32,
}

impl Said {
    fn is(&self, out: &str, err: &str, code: i32) {
        assert_eq!(
            (self.out.as_str(), self.err.as_str(), self.code),
            (out, err, code),
            "stdout, stderr, exit code"
        );
    }
}

const REFS: &str =
    "{\"id\":\"r1\",\"to\":\"a\"}\n{\"id\":\"r2\",\"to\":\"b\"}\n{\"id\":\"r3\",\"to\":\"zz\"}\n";

#[test]
fn a_bad_line_in_a_referenced_table_is_one_problem_and_its_rows_are_no_reference_target() {
    let b = Base::new("bad-referenced");
    b.table("targets", "{\"id\":\"a\"}\nnot json\n{\"id\":\"b\"}\n")
        .table("refs", REFS);
    // both messages: the line that is no row, and the rule that goes on without it
    b.run(&["check"]).is(
        "targets, line 2: not a JSON object\nrefs: to 'zz' names nothing in targets\n2 problems in 6 rows\n",
        "",
        1,
    );
    // a line that is JSON but no object is the same problem
    b.table("targets", "{\"id\":\"a\"}\n[1]\n{\"id\":\"b\"}\n");
    b.run(&["check"]).is(
        "targets, line 2: not a JSON object\nrefs: to 'zz' names nothing in targets\n2 problems in 6 rows\n",
        "",
        1,
    );
}

#[test]
fn a_table_whose_file_is_missing_has_no_rows_and_a_reference_to_it_names_nothing() {
    let b = Base::new("missing");
    b.table("refs", REFS);
    b.run(&["check"]).is(
        "refs: to 'a' names nothing in targets\nrefs: to 'b' names nothing in targets\nrefs: to 'zz' names nothing in targets\n3 problems in 3 rows\n",
        "",
        1,
    );
    b.run(&["export", "sqlite", "o.db"]).is(
        "o.db: 2 tables, 3 rows, 2 primary keys, 1 foreign keys, declared and not enforced\n",
        "",
        0,
    );
    // canon leaves a missing file missing; set makes it
    assert!(!b.file("targets").exists());
    b.table("refs", "{\"id\":\"r1\",\"to\":\"a\"}\n");
    b.run(&["canon"]).is(
        "",
        "tad: 1 problems - canon writes nothing until they are fixed:\nrefs: to 'a' names nothing in targets\n",
        1,
    );
    assert!(!b.file("targets").exists());
    b.run(&["set", "targets", "--key", "a", "--set", "note=n"])
        .is("added targets/a\n", "", 0);
    assert_eq!(b.read("targets"), "{\"id\":\"a\",\"note\":\"n\"}\n");
}

#[test]
fn canon_leaves_a_canonical_file_byte_for_byte_and_rewrites_any_other() {
    let b = Base::new("canon");
    let canonical = "{\"id\":\"a\",\"note\":null}\n{\"id\":\"b\",\"note\":\"x\"}\n";
    b.table("targets", canonical);
    let inode = |p: &Path| std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(p).unwrap());
    let before = inode(&b.file("targets"));
    b.run(&["canon"]).is("canonical already\n", "", 0);
    assert_eq!(b.read("targets"), canonical);
    assert_eq!(
        inode(&b.file("targets")),
        before,
        "a canonical file is not written at all"
    );
    // spaces, a blank line, the fields out of order, a field left out
    b.table(
        "targets",
        "{ \"note\": \"x\", \"id\": \"b\" }\n\n{\"id\":\"a\"}\r\n",
    );
    b.run(&["canon"]).is("canonical now: targets\n", "", 0);
    assert_eq!(
        b.read("targets"),
        "{\"id\":\"b\",\"note\":\"x\"}\n{\"id\":\"a\",\"note\":null}\n"
    );
    b.run(&["canon"]).is("canonical already\n", "", 0);
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_write_leaves_no_file_beside_the_table() {
    let b = Base::new("beside");
    b.table("targets", "{ \"id\": \"a\" }\n");
    b.run(&["canon"]).is("canonical now: targets\n", "", 0);
    b.run(&["set", "targets", "--key", "z", "--set", "note=n"])
        .is("added targets/z\n", "", 0);
    b.run(&["set", "targets", "--key", "q", "--set", "id=x"])
        .is("", "tad: id is part of the key, given by --key\n", 1);
    assert_eq!(names_in(&b.0.join("data")), ["targets.json"]);
    assert_eq!(
        b.read("targets"),
        "{\"id\":\"a\",\"note\":null}\n{\"id\":\"z\",\"note\":\"n\"}\n"
    );
}

/// A table the process may not write (mode 0444) is refused, as it was when a table was written in place:
/// writing it whole beside it and renaming would have replaced it. Not run as root, and says so.
#[test]
fn a_read_only_table_is_refused_and_left_as_it_was() {
    let b = Base::new("read-only");
    let before = "{ \"id\": \"a\" }\n";
    b.table("targets", before);
    std::fs::set_permissions(b.file("targets"), std::fs::Permissions::from_mode(0o444)).unwrap();
    if std::fs::OpenOptions::new()
        .write(true)
        .open(b.file("targets"))
        .is_ok()
    {
        eprintln!("SKIPPED: this process writes a file of mode 444 (it runs as root)");
        return;
    }
    let said = "tad: writing data/targets.json: Permission denied (os error 13)\n";
    b.run(&["canon"]).is("", said, 1);
    b.run(&["set", "targets", "--key", "z", "--set", "note=n"])
        .is("", said, 1);
    assert_eq!(b.read("targets"), before);
    assert_eq!(names_in(&b.0.join("data")), ["targets.json"]);
}

#[test]
fn a_command_that_reads_a_table_strictly_names_the_line_that_is_no_row() {
    let b = Base::new("strict");
    b.table("targets", "{\"id\":\"a\"}\nnot json\n");
    // canon, behind check, says what check says
    b.run(&["canon"]).is(
        "",
        "tad: 1 problems - canon writes nothing until they are fixed:\ntargets, line 2: not a JSON object\n",
        1,
    );
    b.run(&["set", "targets", "--key", "a", "--set", "note=n"])
        .is("", "tad: data/targets.json, line 2: not a JSON object\n", 1);
    b.run(&["export", "sqlite", "o.db"]).is(
        "",
        "tad: data/targets.json, line 2: not a JSON object\n",
        1,
    );
    assert_eq!(b.read("targets"), "{\"id\":\"a\"}\nnot json\n");
}

#[test]
fn a_set_that_would_break_a_rule_puts_the_file_back_as_it_was() {
    let b = Base::new("set-back");
    let before = "{ \"id\": \"a\" }\n\n{\"id\":\"b\"}\n";
    b.table("targets", before);
    b.table("refs", "{\"id\":\"r1\",\"to\":\"a\"}\n");
    b.run(&["set", "refs", "--key", "r1", "--set", "to=nowhere"]).is(
        "",
        "tad: nothing changed - this would break 1 rule(s):\nrefs: to 'nowhere' names nothing in targets\n",
        1,
    );
    assert_eq!(b.read("refs"), "{\"id\":\"r1\",\"to\":\"a\"}\n");
    assert_eq!(
        b.read("targets"),
        before,
        "a table it did not touch is untouched"
    );
}

#[test]
fn an_unreadable_table_file_reads_as_no_rows_where_a_base_is_only_checked_or_counted() {
    let b = Base::new("unreadable-read");
    b.table("targets", "{\"id\":\"a\"}\n").table("refs", REFS);
    if !b.made_unreadable("targets") {
        return;
    }
    // today: the file is skipped, as if it were not there
    b.run(&["check"]).is(
        "refs: to 'a' names nothing in targets\nrefs: to 'b' names nothing in targets\nrefs: to 'zz' names nothing in targets\n3 problems in 3 rows\n",
        "",
        1,
    );
    let built = b.run(&["view", "build", "site"]);
    assert_eq!(
        (built.out.as_str(), built.err.as_str(), built.code),
        (
            "",
            "tad: reading data/targets.json: Permission denied (os error 13)\n",
            1
        )
    );
}

/// A table tad cannot read is an error for every command that reads it to rewrite or export it, and never
/// read as empty. Before (2026-12-20): `canon` said "canonical already", `export` wrote it as 0 rows, and
/// `set` read it as empty and wrote the table over with the one row.
#[test]
fn a_table_that_is_not_text_is_an_error_and_is_never_written_over() {
    let b = Base::new("not-text");
    b.table_that_is_not_text("targets");
    let before = std::fs::read(b.file("targets")).unwrap();
    let said = "tad: reading data/targets.json: stream did not contain valid UTF-8\n";
    b.run(&["set", "targets", "--key", "z", "--set", "note=n"])
        .is("", said, 1);
    assert_eq!(
        std::fs::read(b.file("targets")).unwrap(),
        before,
        "the table is as it was: a set never writes it over with the one row"
    );
    b.run(&["canon"]).is("", said, 1);
    b.run(&["export", "sqlite", "o.db"]).is("", said, 1);
    assert_eq!(std::fs::read(b.file("targets")).unwrap(), before);
    assert!(!b.0.join("o.db").exists());
    // what check says of it is not changed here: the table is skipped, as one that is not there
    b.run(&["check"])
        .is("all is well: 2 tables, 0 rows\n", "", 0);
}

/// Was: `canon` and `export` read the folder as an empty table; `set` ended with "writing ...: Is a
/// directory".
#[test]
fn a_folder_where_a_table_should_be_is_an_error() {
    let b = Base::new("folder");
    b.table_that_is_a_folder("targets");
    let said = "tad: reading data/targets.json: Is a directory (os error 21)\n";
    b.run(&["canon"]).is("", said, 1);
    b.run(&["set", "targets", "--key", "z", "--set", "note=n"])
        .is("", said, 1);
    b.run(&["export", "sqlite", "o.db"]).is("", said, 1);
    assert!(b.file("targets").is_dir());
}

/// The same for a file the process may not read (mode 000). Not run as root, and says so.
#[test]
fn an_unreadable_table_file_is_an_error_and_is_never_written_over() {
    let b = Base::new("unreadable-write");
    b.table("targets", "{\"id\":\"a\"}\n");
    if !b.made_unreadable("targets") {
        return;
    }
    let said = "tad: reading data/targets.json: Permission denied (os error 13)\n";
    // was: "canonical already"
    b.run(&["canon"]).is("", said, 1);
    // was: "tad: writing data/targets.json: Permission denied (os error 13)"
    b.run(&["set", "targets", "--key", "z", "--set", "note=n"])
        .is("", said, 1);
    // was: an export of 0 rows from it
    b.run(&["export", "sqlite", "o.db"]).is("", said, 1);
    std::fs::set_permissions(b.file("targets"), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(b.read("targets"), "{\"id\":\"a\"}\n");
}

#[test]
fn the_viewer_counts_every_non_blank_line_of_a_table_and_none_of_a_missing_file() {
    let b = Base::new("view-count");
    b.table("targets", "{\"id\":\"a\"}\n\nnot json\n{\"id\":\"b\"}\n");
    b.run(&["view", "build", "site"])
        .is("site: 2 tables, 0 queries; 4 files written\n", "", 0);
    let manifest = std::fs::read_to_string(b.0.join("site/tad-view.json")).unwrap();
    let rows: Vec<&str> = manifest
        .lines()
        .filter(|l| l.trim_start().starts_with("\"rows\":"))
        .map(str::trim)
        .collect();
    assert_eq!(rows, ["\"rows\": 0,", "\"rows\": 3,"], "refs, then targets");
    // the table as it is, a bad line and all
    assert_eq!(
        std::fs::read_to_string(b.0.join("site/data/targets.json")).unwrap(),
        b.read("targets")
    );
    assert!(!b.0.join("site/data/refs.json").exists());
}
