//! What the integration tests share: folders and git repositories of their own.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// An empty folder of this test's.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("deck-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    // git takes no address with Windows's `\\?\`.
    match dir.to_string_lossy().strip_prefix(r"\\?\") {
        Some(plain) => PathBuf::from(plain),
        None => dir,
    }
}

/// The address of the repository in `dir`, for git: `file:///home/a/deck`, `file:///C:/deck`.
pub fn address(dir: &Path) -> String {
    let path = dir.display().to_string().replace('\\', "/");
    format!("file:///{}", path.trim_start_matches('/'))
}

/// `git <args>` in `dir`, which must work; what it printed.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        text(&output.stderr)
    );
    text(&output.stdout)
}

/// A git repository in `dir`, on main, set up as `own` sets it up.
pub fn init(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["-c", "init.defaultBranch=main", "init", "-q"]);
    own(dir);
}

/// The repository in `dir` with an author of its own and none of the user's signing or hooks,
/// for the commits and tags of the test and of what it runs.
pub fn own(dir: &Path) {
    for (key, value) in [
        ("user.name", "deck"),
        ("user.email", "deck@example.com"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
    ] {
        git(dir, &["config", key, value]);
    }
}

/// One more commit, with nothing in it: a merge, as far as tags go.
pub fn commit(dir: &Path, subject: &str) {
    git(dir, &["commit", "-q", "--allow-empty", "-m", subject]);
}

/// The commit `dir` is at, abbreviated as git shows it.
pub fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "--short", "HEAD"])
        .trim()
        .to_string()
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
