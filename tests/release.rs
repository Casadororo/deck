//! .github/release.sh, the version each merge into main publishes, run on repositories made
//! here: with --dry-run, which version and on which commit; for real, on a crate of nothing, that
//! it builds nothing. The real run on deck itself, which `deck update` then installs, is the
//! ignored test in tests/update.rs.

// release.sh is a script of bash, which runs in the workflow, on Linux.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use common::{commit, git, head, init, own, scratch, text};

/// A repository of a crate named deck, with Cargo.toml at `version`.
fn deck_at(dir: &Path, version: &str) {
    init(dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    raise(dir, version);
}

/// Cargo.toml at `version`, committed, as a PR that sets it would merge.
fn raise(dir: &Path, version: &str) {
    let manifest =
        format!("[package]\nname = \"deck\"\nversion = \"{version}\"\nedition = \"2024\"\n");
    fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    git(dir, &["add", "-A"]);
    commit(dir, &format!("deck {version}"));
}

/// `.github/release.sh`, to run in `dir`.
fn release_in(dir: &Path) -> Command {
    let mut command =
        Command::new(Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/release.sh"));
    command.current_dir(dir);
    command
}

/// What `.github/release.sh --dry-run` says in `dir`.
fn dry_run(dir: &Path) -> Output {
    release_in(dir).arg("--dry-run").output().unwrap()
}

/// What it would publish in `dir`, which it must say without failing.
fn would(dir: &Path) -> String {
    let output = dry_run(dir);
    assert!(output.status.success(), "{}", text(&output.stderr));
    text(&output.stdout)
}

/// What it says when the version needs a commit of its own, over the merge in `dir`.
fn on_a_commit_of_its_own(dir: &Path, version: &str) -> String {
    format!(
        "Would publish deck {version}: tag v{version} on a commit over {} with Cargo.toml and \
         Cargo.lock at {version}.\n",
        head(dir)
    )
}

/// `version` on a commit of its own over the merge `dir` is at, tagged and left off main, as the
/// workflow leaves the next patch.
fn released_off_main(dir: &Path, version: &str) {
    git(dir, &["checkout", "-q", "--detach"]);
    commit(dir, &format!("chore: Release v{version}"));
    git(dir, &["tag", &format!("v{version}")]);
    git(dir, &["checkout", "-q", "main"]);
}

#[test]
fn the_first_version_is_the_one_in_cargo_toml_on_the_merge_itself() {
    let dir = scratch("release-first");
    deck_at(&dir, "0.2.0");
    assert_eq!(
        would(&dir),
        format!("Would publish deck 0.2.0: tag v0.2.0 on {}.\n", head(&dir))
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn each_merge_after_it_publishes_the_next_patch() {
    let dir = scratch("release-next");
    deck_at(&dir, "0.2.0");
    git(&dir, &["tag", "v0.2.0"]);
    commit(&dir, "feat: Something new");
    assert_eq!(would(&dir), on_a_commit_of_its_own(&dir, "0.2.1"));

    for tag in ["v0.2.9", "v0.2.10", "v0.3.0-rc.1", "nightly", "v1"] {
        git(&dir, &["tag", tag, "HEAD~1"]);
    }
    assert_eq!(
        would(&dir),
        on_a_commit_of_its_own(&dir, "0.2.11"),
        "after the highest by version, not by text; pre-releases and other tags aside"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_pr_that_raises_cargo_toml_past_the_tags_publishes_that_version() {
    let dir = scratch("release-raised");
    deck_at(&dir, "0.2.0");
    git(&dir, &["tag", "v0.2.4"]);
    raise(&dir, "0.3.0");
    assert_eq!(
        would(&dir),
        format!("Would publish deck 0.3.0: tag v0.3.0 on {}.\n", head(&dir)),
        "a new minor, on the merge itself"
    );

    raise(&dir, "0.1.0");
    assert_eq!(
        would(&dir),
        on_a_commit_of_its_own(&dir, "0.2.5"),
        "a lower Cargo.toml changes nothing"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_merge_already_in_a_version_publishes_nothing() {
    let dir = scratch("release-done");
    deck_at(&dir, "0.2.0");
    git(&dir, &["tag", "v0.2.0"]);
    let merge = head(&dir);
    assert_eq!(
        would(&dir),
        format!("Already published: v0.2.0 has {merge}.\n")
    );

    // The commit of its own that the next patch went on, over the next merge.
    commit(&dir, "fix: Something wrong");
    let merge = head(&dir);
    released_off_main(&dir, "0.2.1");
    assert_eq!(
        would(&dir),
        format!("Already published: v0.2.1 has {merge}.\n"),
        "a run of the workflow again publishes nothing new"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_pre_release_on_the_merge_is_no_version_published() {
    let dir = scratch("release-pre");
    deck_at(&dir, "0.2.0");
    git(&dir, &["tag", "v0.2.0"]);
    commit(&dir, "feat: Something new");
    for tag in ["v0.3.0-rc.1", "nightly", "v1"] {
        git(&dir, &["tag", tag]);
    }
    assert_eq!(
        would(&dir),
        on_a_commit_of_its_own(&dir, "0.2.1"),
        "only a tag like vX.Y.Z, as deck update counts them"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_clone_that_only_pulled_fetches_the_tags_off_main_first() {
    let dir = scratch("release-pulled");
    let origin = dir.join("origin.git");
    let origin = origin.to_string_lossy();
    git(
        &dir,
        &[
            "-c",
            "init.defaultBranch=main",
            "init",
            "-q",
            "--bare",
            &origin,
        ],
    );
    // Where the workflow publishes, and a clone of it from before the next version.
    let work = dir.join("work");
    deck_at(&work, "0.2.0");
    git(&work, &["tag", "v0.2.0"]);
    git(&work, &["remote", "add", "origin", &origin]);
    git(&work, &["push", "-q", "origin", "main", "v0.2.0"]);
    let clone = dir.join("clone");
    git(&dir, &["clone", "-q", &origin, &clone.to_string_lossy()]);
    own(&clone);

    // The next merge, published on a commit of its own.
    commit(&work, "fix: Something wrong");
    let merge = head(&work);
    git(&work, &["push", "-q", "origin", "main"]);
    released_off_main(&work, "0.2.1");
    git(&work, &["push", "-q", "origin", "v0.2.1"]);

    git(&clone, &["pull", "-q", "--ff-only"]);
    assert_eq!(head(&clone), merge);
    assert_eq!(
        git(&clone, &["tag", "--list"]),
        "v0.2.0\n",
        "the pull leaves the tag off main behind"
    );
    assert_eq!(
        would(&clone),
        format!("Already published: v0.2.1 has {merge}.\n")
    );
    assert_eq!(git(&clone, &["tag", "--list"]), "v0.2.0\nv0.2.1\n");

    // With origin out of reach: the tags here, and a word about it.
    let gone = dir.join("gone");
    git(
        &clone,
        &["remote", "set-url", "origin", &gone.to_string_lossy()],
    );
    commit(&clone, "feat: Something new");
    assert_eq!(
        would(&clone),
        format!(
            "::warning::Could not fetch the tags of origin; choosing among the ones here\n{}",
            on_a_commit_of_its_own(&clone, "0.2.2")
        )
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_version_not_like_1_2_3_is_refused() {
    let dir = scratch("release-odd");
    deck_at(&dir, "0.3.0-rc.1");
    let output = dry_run(&dir);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "::error::The version in Cargo.toml, 0.3.0-rc.1, is not like 1.2.3\n"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn publishing_builds_nothing_and_takes_only_a_cargo_lock_that_goes_with_cargo_toml() {
    let dir = scratch("release-unbuilt");
    let origin = dir.join("origin.git");
    git(&dir, &["init", "-q", "--bare", &origin.to_string_lossy()]);
    let work = dir.join("work");
    deck_at(&work, "0.2.0");
    // The crate says its version, as deck does, and a build would run its build.rs, which
    // leaves its mark.
    fs::write(
        work.join("src/main.rs"),
        "fn main() { println!(\"deck {}\", env!(\"CARGO_PKG_VERSION\")) }\n",
    )
    .unwrap();
    fs::write(
        work.join("build.rs"),
        "fn main() { std::fs::write(\"built\", \"\").unwrap(); }\n",
    )
    .unwrap();
    fs::write(
        work.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"deck\"\nversion = \"0.2.0\"\n",
    )
    .unwrap();
    git(&work, &["add", "-A"]);
    commit(&work, "feat: Something new");
    git(&work, &["tag", "v0.2.0", "HEAD~1"]);
    git(
        &work,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    );
    let outputs = dir.join("outputs");
    let publish = || {
        release_in(&work)
            .env("GITHUB_OUTPUT", &outputs)
            .env_remove("GITHUB_STEP_SUMMARY")
            .output()
            .unwrap()
    };

    let output = publish();
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(!work.join("built").exists(), "it built the crate");
    assert_eq!(git(&origin, &["tag", "--list"]), "v0.2.1\n");
    assert_eq!(fs::read_to_string(&outputs).unwrap(), "version=0.2.1\n");

    // The next merge raises Cargo.toml and leaves Cargo.lock behind.
    git(&work, &["checkout", "-q", "main"]);
    raise(&work, "0.3.0");
    assert!(!publish().status.success());
    assert_eq!(git(&origin, &["tag", "--list"]), "v0.2.1\n", "no tag");
    fs::remove_dir_all(&dir).unwrap();
}
