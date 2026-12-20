//! tad's own installed tools: the folder tad keeps what it installs for itself, and the steps every pinned
//! tool is installed by - downloaded, held to its pinned SHA-256, renamed into place whole, with the
//! fingerprint beside it that tells a whole install from a partial one. What a pinned tool is, its version and
//! its fingerprint belong to the module that runs it; this one knows none of them, and calls up into none.
//!
//! Its surface: [`home`], [`installed`], [`Scratch`], [`download`], [`place`], [`run_program`], [`sha256_of`]
//! and [`hex`].
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// Where tad keeps what it installs for itself: `tad_home` (the contract's TAD_HOME), else the user's data
/// folder - the platform's XDG_DATA_HOME and HOME, which no contract declares as its own.
pub(crate) fn home(tad_home: Option<&Path>) -> PathBuf {
    if let Some(h) = tad_home {
        return h.to_path_buf();
    }
    if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()) {
        return PathBuf::from(x).join("tad");
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share/tad")
}

/// Whether `binary` is a whole install: it is there, and its SHA-256 is the one written beside it
/// when it was installed.
pub(crate) fn installed(binary: &Path) -> bool {
    let Ok(written) = std::fs::read_to_string(binary_fingerprint_path(binary)) else {
        return false;
    };
    sha256_of(binary).is_ok_and(|got| got == written.trim())
}

/// A folder of one run's own beside a tool tad installs, removed when the run is done with it - so that
/// runs installing at once never write the same file (backlog engine-install-race).
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(beside: &Path) -> Result<Scratch> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = beside.join(format!(".install-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).with_context(|| format!("making {}", dir.display()))?;
        Ok(Scratch(dir))
    }

    /// The folder itself.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// A path of `name` in the folder.
    pub(crate) fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Makes `unpacked` (in the run's `scratch`) executable and renames it into place at `path`, with its
/// fingerprint beside it - the binary first, the fingerprint after: a run that reads between the two sees
/// no whole install and installs again, never trusts a half one.
pub(crate) fn place(scratch: &Scratch, unpacked: &Path, path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(unpacked, std::fs::Permissions::from_mode(0o755))?;
    }
    let written = scratch.join("fingerprint.sha256");
    std::fs::write(&written, sha256_of(unpacked)?)?;
    std::fs::rename(unpacked, path).with_context(|| format!("placing {}", path.display()))?;
    std::fs::rename(&written, binary_fingerprint_path(path))?;
    Ok(())
}

/// Downloads `url` to `to` with curl and checks its SHA-256 against the pinned `fingerprint`: what is
/// downloaded and does not match is never used (shared by every binary tad installs for itself).
pub(crate) fn download(what: &str, url: &str, to: &Path, fingerprint: &str) -> Result<()> {
    // a stalled network fails (after 30 s to connect, 10 minutes in all) rather than hangs
    run_program(
        what,
        "curl",
        &[
            "-fsSL",
            "--connect-timeout",
            "30",
            "--max-time",
            "600",
            "-o",
            &to.to_string_lossy(),
            url,
        ],
    )?;
    if sha256_of(to)? != fingerprint {
        bail!("{what}'s download does not match its pinned fingerprint - nothing installed");
    }
    Ok(())
}

/// Runs a program that installing `what` needs, and fails when it cannot be started or fails.
pub(crate) fn run_program(what: &str, program: &str, args: &[&str]) -> Result<()> {
    let ok = std::process::Command::new(program)
        .args(args)
        .status()
        .with_context(|| format!("{program} is needed to install {what}"))?
        .success();
    if !ok {
        bail!("{program} failed");
    }
    Ok(())
}

/// The SHA-256 of the file at `path`, in lowercase hex.
pub(crate) fn sha256_of(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(hex(Sha256::digest(
        std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
    )
    .as_slice()))
}

/// `bytes` as lowercase hex, two digits each.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The file beside the installed binary that holds the binary's own SHA-256, written when it was
/// installed: what tells a whole install from a partial one.
fn binary_fingerprint_path(binary: &Path) -> PathBuf {
    binary.with_extension("sha256")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number no other call in this process gets: a test's folder of its own.
    fn unique() -> u64 {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    #[test]
    fn a_digest_is_written_in_lowercase_hex() {
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
    }

    /// A whole install is a binary whose SHA-256 is the one written beside it; one cut short, or with no
    /// fingerprint written, is not, and is installed again (backlog engine-install-race).
    #[test]
    fn only_a_binary_with_its_fingerprint_beside_it_is_installed() {
        let d =
            std::env::temp_dir().join(format!("tad-installed-{}-{}", std::process::id(), unique()));
        std::fs::create_dir_all(&d).unwrap();
        let binary = d.join("duckdb");
        assert!(!installed(&binary));
        std::fs::write(&binary, b"a whole binary").unwrap();
        assert!(!installed(&binary));
        std::fs::write(
            binary_fingerprint_path(&binary),
            sha256_of(&binary).unwrap(),
        )
        .unwrap();
        assert!(installed(&binary));
        std::fs::write(&binary, b"a whole bin").unwrap();
        assert!(!installed(&binary));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_scratch_folder_is_removed_when_it_is_dropped() {
        let d =
            std::env::temp_dir().join(format!("tad-scratch-{}-{}", std::process::id(), unique()));
        std::fs::create_dir_all(&d).unwrap();
        let scratch = Scratch::new(&d).unwrap();
        let inside = scratch.path().to_path_buf();
        std::fs::write(scratch.join("partial"), b"half a download").unwrap();
        assert!(inside.is_dir());
        drop(scratch);
        assert!(!inside.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
