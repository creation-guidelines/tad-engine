//! `tad engine` run by several sessions at once (backlog engine-install-race): seen on 2026-12-09 when
//! two land-checks installed into the one shared folder and failed - "Permission denied" starting
//! DuckDB, then "DuckDB's download does not match its pinned fingerprint". Each run now installs whole,
//! and a run that finds a whole install leaves it. Three runs started together make the race likely,
//! not certain; what holds every time is the end: a whole engine, its fingerprint beside it, nothing
//! of a run's own left. Downloads DuckDB's pinned release, as CI's own `tad engine` step does.
use std::process::{Command, Output};

fn engine(home: &std::path::Path) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_tad"))
        .arg("engine")
        .env("TAD_HOME", home)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn runs_installing_at_once_each_finish_with_a_whole_engine() {
    let home = std::env::temp_dir().join(format!("tad-engine-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);

    let runs: Vec<_> = (0..3).map(|_| engine(&home)).collect();
    for run in runs {
        let out = run.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", said(&out));
    }

    let dir = std::fs::read_dir(&home)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let version = Command::new(dir.join("duckdb"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(version.status.success(), "{}", said(&version));
    // nothing of a run's own is left beside it: only the binary and its fingerprint
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["duckdb", "duckdb.sha256"]);

    // a whole install is left as it is: the same file (inode) - a reinstall renames a new one in, and
    // its time is the archive's, so a time would not tell
    use std::os::unix::fs::MetadataExt;
    let before = std::fs::metadata(dir.join("duckdb")).unwrap().ino();
    let again = engine(&home).wait_with_output().unwrap();
    assert!(again.status.success(), "{}", said(&again));
    let after = std::fs::metadata(dir.join("duckdb")).unwrap().ino();
    assert_eq!(before, after);

    std::fs::remove_dir_all(&home).unwrap();
}
