//! bin/update-pins.sh moves a follower's pin in a worktree of its own and never in the follower's shared
//! clone (backlog update-pins-in-its-own-worktree; decision 2026-12-09-update-pins-in-a-worktree-of-its-own):
//! on 2026-12-07 its `git checkout -B build/tad-0.8.0` left ~/Projects/linux-phone-oco/docs off main, and
//! the lab's release timer skipped docs for six days. Each case runs the script itself against a follower
//! cloned from a local origin, with `gh` and `land` stood in by programs that only answer and record: the
//! shared clone must end on the branch it was on, with what it held, and the run's worktree gone.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The pin line of linux-phone-oco/docs' bin/install-tad.sh on its main (2026-12-09), the line the script reads
/// and moves; the rest of the follower's install script is a stand-in that installs a tad doing nothing, but
/// whose canon exits with $TAD_CANON_EXIT, and which records the commands it was run with in ~/tad-ran.
const INSTALL: &str = r#"#!/bin/sh
set -eu
version="${TAD_VERSION:-0.8.0}"
mkdir -p "$TAD_DEST"
cat > "$TAD_DEST/tad" <<'TAD'
#!/bin/sh
echo "$1" >> "$HOME/tad-ran"
[ "$1" != canon ] || exit "${TAD_CANON_EXIT:-0}"
TAD
chmod 755 "$TAD_DEST/tad"
"#;

/// tad's latest release when this was written: tad-v0.10.0 (tad/Cargo.toml, CHANGELOG.md).
const LATEST: &str = "0.10.0";

/// The stand-in for land: records where it ran, on which branch, the commit's title, the pin line and how many
/// paths are left uncommitted, one a line, then exits with $LAND_EXIT.
const LAND: &str = r#"#!/bin/sh
{ pwd; git branch --show-current; git log -1 --format=%s; grep '^version=' bin/install-tad.sh; git status --porcelain | wc -l; } >> "$HOME/landed"
exit "${LAND_EXIT:-0}"
"#;

struct Lab {
    home: PathBuf,
    stubs: PathBuf,
    clone: PathBuf,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// A command that sees nothing of the caller's git or worktree setting: its own HOME, no global or system
/// config, none of the variables that point git at another repository or sign as someone.
fn isolated(program: &str, home: &Path) -> Command {
    let mut c = Command::new(program);
    c.env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    for v in [
        "XDG_CONFIG_HOME",
        "AGENT_WORKTREES",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_CEILING_DIRECTORIES",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
    ] {
        c.env_remove(v);
    }
    c
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = isolated("git", dir)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", said(&o));
    String::from_utf8_lossy(&o.stdout).trim_end().to_string()
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn write_program(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    Command::new("chmod")
        .args(["755"])
        .arg(path)
        .status()
        .unwrap();
}

/// A home with an origin holding the follower's main (bin/install-tad.sh pinned at `pin`), its shared clone at
/// ~/Projects/o/follower, and stand-ins for `gh` (answers tad-vLATEST) and `land` (LAND).
fn lab(name: &str, pin: &str) -> Lab {
    let home = std::env::temp_dir().join(format!("tad-update-pins-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let (origin, stubs, clone) = (
        home.join("origin"),
        home.join("stubs"),
        home.join("Projects/o/follower"),
    );
    for d in [origin.join("bin"), stubs.clone(), home.join("Projects/o")] {
        std::fs::create_dir_all(d).unwrap();
    }
    write_program(
        &origin.join("bin/install-tad.sh"),
        &INSTALL.replace("0.8.0", pin),
    );
    git(&origin, &["init", "-q", "-b", "main"]);
    git(&origin, &["add", "-A"]);
    git(&origin, &["commit", "-qm", "start"]);
    git(
        &home,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    write_program(
        &stubs.join("gh"),
        &format!("#!/bin/sh\necho tad-v${{TAD_LATEST:-{LATEST}}}\n"),
    );
    write_program(&stubs.join("land"), LAND);
    Lab { home, stubs, clone }
}

fn update_pins(lab: &Lab, env: &[(&str, &str)]) -> Output {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bin/update-pins.sh");
    let path = format!("{}:{}", lab.stubs.display(), std::env::var("PATH").unwrap());
    isolated("sh", &lab.home)
        .arg(script)
        .arg("o/follower")
        .env("PATH", path)
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

/// Where the run's worktree is made: the worktree home's REPO/build/tad-LATEST, as ideal-agent's branch places one.
fn worktree(lab: &Lab) -> PathBuf {
    lab.home
        .join(".local/share/agent-worktrees/follower/build")
        .join(format!("tad-{LATEST}"))
}

/// The shared clone's worktrees: itself, and any the run left.
fn worktrees(lab: &Lab) -> usize {
    git(&lab.clone, &["worktree", "list", "--porcelain"])
        .lines()
        .filter(|l| l.starts_with("worktree "))
        .count()
}

/// The shared clone holds only itself as a worktree and no build/tad-* branch.
fn nothing_left(lab: &Lab) {
    assert!(!worktree(lab).exists(), "the run's worktree was left");
    assert_eq!(worktrees(lab), 1);
    assert_eq!(
        git(&lab.clone, &["branch", "--list", "build/*"]),
        "",
        "a build branch was left in the shared clone"
    );
}

/// What the shared clone is: its branch, its commit, and every path it holds changed, staged or not.
fn state(lab: &Lab) -> (String, String, String) {
    (
        git(&lab.clone, &["branch", "--show-current"]),
        git(&lab.clone, &["rev-parse", "HEAD"]),
        git(&lab.clone, &["status", "--porcelain"]),
    )
}

#[test]
fn a_bump_lands_from_its_own_worktree_and_the_clone_stays_on_main_and_clean() {
    let lab = lab("lands", "0.8.0");
    let before = state(&lab);
    let o = update_pins(&lab, &[]);
    assert!(o.status.success(), "{}", said(&o));
    let landed = std::fs::read_to_string(lab.home.join("landed")).unwrap();
    let wt = worktree(&lab).display().to_string();
    let branch = format!("build/tad-{LATEST}");
    let title = format!("build: tad {LATEST}");
    let pin = format!("version=\"${{TAD_VERSION:-{LATEST}}}\"");
    assert_eq!(
        landed.lines().map(str::trim).collect::<Vec<_>>(),
        [wt.as_str(), &branch, &title, &pin, "0"],
        "land ran elsewhere, or on a tree without the bump committed"
    );
    assert_eq!(before.0, "main");
    assert_eq!(state(&lab), before);
    nothing_left(&lab);
}

/// The new tad canonicalizes the data, then lays out the .sql (tad fmt), before the bump is committed.
#[test]
fn a_bump_runs_the_new_tads_canon_and_then_its_fmt() {
    let lab = lab("fmt", "0.8.0");
    let o = update_pins(&lab, &[]);
    assert!(o.status.success(), "{}", said(&o));
    let ran = std::fs::read_to_string(lab.home.join("tad-ran")).unwrap();
    assert_eq!(ran, "canon\nfmt\n");
}

#[test]
fn a_refused_bump_leaves_the_clone_on_its_branch_with_its_work() {
    let lab = lab("refused", "0.8.0");
    git(&lab.clone, &["switch", "-q", "-c", "topic"]);
    std::fs::write(lab.clone.join("work-in-hand"), "kept\n").unwrap();
    std::fs::write(lab.clone.join("staged"), "kept\n").unwrap();
    git(&lab.clone, &["add", "staged"]);
    let install = lab.clone.join("bin/install-tad.sh");
    let changed = std::fs::read_to_string(&install).unwrap() + "# changed by hand\n";
    std::fs::write(&install, changed).unwrap();
    let before = state(&lab);
    let o = update_pins(&lab, &[("LAND_EXIT", "1")]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("refused"), "{}", said(&o));
    assert_eq!(state(&lab), before);
    assert_eq!(before.0, "topic");
    assert_eq!(before.2.lines().count(), 3, "{}", before.2);
    nothing_left(&lab);
}

#[test]
fn a_failing_canon_stops_before_land_and_ends_what_it_started() {
    let lab = lab("canon", "0.8.0");
    let before = state(&lab);
    let o = update_pins(&lab, &[("TAD_CANON_EXIT", "1")]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(
        !lab.home.join("landed").exists(),
        "land ran after canon failed"
    );
    assert_eq!(state(&lab), before);
    nothing_left(&lab);
}

#[test]
fn a_current_pin_makes_no_worktree_and_lands_nothing() {
    let lab = lab("current", LATEST);
    let o = update_pins(&lab, &[]);
    assert!(o.status.success(), "{}", said(&o));
    assert!(said(&o).contains(&format!("tad {LATEST}, current")));
    assert!(!lab.home.join("landed").exists());
    assert!(!lab.home.join(".local/share/agent-worktrees").exists());
    nothing_left(&lab);
}

#[test]
fn a_worktree_a_killed_run_left_is_replaced() {
    let lab = lab("killed", "0.8.0");
    let wt = worktree(&lab);
    let branch = format!("build/tad-{LATEST}");
    git(
        &lab.clone,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            &branch,
            wt.to_str().unwrap(),
            "origin/main",
        ],
    );
    std::fs::write(wt.join("left"), "by a killed run\n").unwrap();
    let o = update_pins(&lab, &[]);
    assert!(o.status.success(), "{}", said(&o));
    assert_eq!(git(&lab.clone, &["branch", "--show-current"]), "main");
    nothing_left(&lab);
}

/// The old script's leftover: the shared clone itself on build/tad-VERSION. The run cannot make its worktree on
/// that branch, says so, and leaves the clone as it was.
#[test]
fn a_clone_left_on_the_build_branch_is_refused_and_left_as_it_is() {
    let lab = lab("on-build", "0.8.0");
    git(
        &lab.clone,
        &["switch", "-q", "-c", &format!("build/tad-{LATEST}")],
    );
    let before = state(&lab);
    let o = update_pins(&lab, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(
        said(&o).contains("could not make its worktree"),
        "{}",
        said(&o)
    );
    assert!(!lab.home.join("landed").exists());
    assert_eq!(state(&lab), before);
    assert_eq!(worktrees(&lab), 1);
}

#[test]
fn a_relative_worktree_home_is_refused() {
    let lab = lab("relative", "0.8.0");
    let o = update_pins(&lab, &[("AGENT_WORKTREES", "worktrees")]);
    assert_eq!(o.status.code(), Some(2), "{}", said(&o));
    assert!(!lab.home.join("landed").exists());
    nothing_left(&lab);
}

/// The ikb pin line of linux-phone-oco/docs' bin/install-ikb.sh on its main (2026-12-09), at `version`.
fn with_ikb(lab: &Lab, version: &str) {
    let origin = lab.home.join("origin");
    std::fs::write(
        origin.join("bin/install-ikb.sh"),
        format!("#!/bin/sh\nversion=\"${{IKB_VERSION:-{version}}}\" # x-release-please-version\n"),
    )
    .unwrap();
    git(&origin, &["add", "-A"]);
    git(&origin, &["commit", "-qm", "ikb"]);
}

/// From tad 0.13.0 the changed: line is on stderr, which ikb reads from 0.11.1 on (backlog pins-wait-for-ikb).
#[test]
fn a_base_whose_ikb_is_older_than_0_11_1_keeps_its_tad_below_0_13() {
    let lab = lab("ikb-old", "0.12.0");
    with_ikb(&lab, "0.11.0");
    let before = state(&lab);
    let o = update_pins(&lab, &[("TAD_LATEST", "0.13.0")]);
    assert!(o.status.success(), "{}", said(&o));
    assert!(
        said(&o).contains("waits for its ikb pin (0.11.0) to reach 0.11.1 before tad 0.13.0"),
        "{}",
        said(&o)
    );
    assert!(!lab.home.join("landed").exists(), "it landed");
    assert_eq!(state(&lab), before);
    assert_eq!(worktrees(&lab), 1);
}

#[test]
fn a_base_whose_ikb_is_at_0_11_1_moves_to_0_13() {
    let lab = lab("ikb-new", "0.12.0");
    with_ikb(&lab, "0.11.1");
    let o = update_pins(&lab, &[("TAD_LATEST", "0.13.0")]);
    assert!(o.status.success(), "{}", said(&o));
    let landed = std::fs::read_to_string(lab.home.join("landed")).unwrap();
    assert!(
        landed.contains("version=\"${TAD_VERSION:-0.13.0}\""),
        "{landed}"
    );
}

#[test]
fn an_older_ikb_does_not_hold_a_tad_below_0_13() {
    let lab = lab("ikb-old-tad-old", "0.8.0");
    with_ikb(&lab, "0.6.1");
    let o = update_pins(&lab, &[]);
    assert!(o.status.success(), "{}", said(&o));
    assert!(lab.home.join("landed").exists(), "{}", said(&o));
}

#[test]
fn a_base_with_no_ikb_moves_to_0_13() {
    let lab = lab("no-ikb", "0.12.0");
    let o = update_pins(&lab, &[("TAD_LATEST", "0.13.0")]);
    assert!(o.status.success(), "{}", said(&o));
    assert!(lab.home.join("landed").exists(), "{}", said(&o));
}

#[test]
fn a_base_already_at_0_13_moves_on_whatever_its_ikb() {
    let lab = lab("ikb-old-tad-new", "0.13.0");
    with_ikb(&lab, "0.11.0");
    let o = update_pins(&lab, &[("TAD_LATEST", "0.13.1")]);
    assert!(o.status.success(), "{}", said(&o));
    assert!(lab.home.join("landed").exists(), "{}", said(&o));
}
