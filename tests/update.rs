//! `deck update` and `deck --version` as the user runs them: the deck `cargo test` built, copied
//! into a temporary folder, with $DECK_REPO at a repository made here; never GitHub, never the
//! deck installed in ~/.cargo/bin. The real thing, a merge that .github/release.sh publishes and
//! `deck update` installs, builds deck again and takes a minute or more:
//! `cargo test --test update -- --ignored`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{address, commit, git, head, init, scratch, text};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A repository in `dir` with these tags, each on an empty commit of its own: all that
/// `deck update --check` reads. Its address, for $DECK_REPO.
fn tagged(dir: &Path, tags: &[&str]) -> String {
    init(dir);
    for tag in tags {
        commit(dir, tag);
        git(dir, &["tag", tag]);
    }
    address(dir)
}

/// The deck `cargo test` built, copied into `dir` as the deck in use.
fn copy_of_deck(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let deck = bin.join(format!("deck{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_deck"), &deck).unwrap();
    deck
}

/// `deck <args>`, reading the repository at `repo`.
fn deck(deck: &Path, repo: &str, args: &[&str]) -> Output {
    Command::new(deck)
        .args(args)
        .env("DECK_REPO", repo)
        .output()
        .unwrap()
}

/// This deck's version with `bump` applied to its numbers.
fn bumped(bump: fn(&mut semver::Version)) -> String {
    let mut version = semver::Version::parse(VERSION).unwrap();
    bump(&mut version);
    version.to_string()
}

/// The next minor version after this deck's, as a PR that raises Cargo.toml would publish it.
fn next() -> String {
    bumped(|version| (version.minor, version.patch) = (version.minor + 1, 0))
}

#[test]
fn says_its_version() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_deck"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(text(&output.stdout), format!("deck {VERSION}\n"), "{flag}");
    }
}

#[test]
fn update_check_compares_with_the_highest_tag() {
    let dir = scratch("check");
    let copy = copy_of_deck(&dir);
    let before = fs::read(&copy).unwrap();
    let next = next();
    assert!(semver::Version::parse(VERSION).unwrap() > semver::Version::new(0, 0, 1));

    let out = tagged(
        &dir.join("out"),
        &["v0.0.1", &format!("v{next}"), "v99.0.0-rc.1", "nightly"],
    );
    let output = deck(&copy, &out, &["update", "--check"]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(text(&output.stderr), "Procurando um deck mais novo…\n");
    assert_eq!(
        text(&output.stdout),
        format!("Saiu o deck {next} (este é o {VERSION}): `deck update` instala.\n")
    );

    let latest = tagged(&dir.join("latest"), &["v0.0.1", &format!("v{VERSION}")]);
    let output = deck(&copy, &latest, &["update", "--check"]);
    assert!(output.status.success());
    assert_eq!(
        text(&output.stdout),
        format!("deck {VERSION} é a versão mais nova.\n")
    );
    let output = deck(&copy, &latest, &["update"]);
    assert!(output.status.success());
    assert_eq!(
        text(&output.stdout),
        format!("deck {VERSION} é a versão mais nova.\n"),
        "nothing to install"
    );
    // As the deck open runs it, saying the same.
    let output = deck(&copy, &latest, &["update", "--quiet"]);
    assert!(output.status.success());
    assert_eq!(
        text(&output.stdout),
        format!("deck {VERSION} é a versão mais nova.\n")
    );

    let older = tagged(&dir.join("older"), &["v0.0.1"]);
    let output = deck(&copy, &older, &["update", "--check"]);
    assert!(output.status.success());
    assert_eq!(
        text(&output.stdout),
        format!("deck {VERSION} é mais novo que a última versão publicada, 0.0.1.\n")
    );

    let none = tagged(&dir.join("none"), &[]);
    let output = deck(&copy, &none, &["update", "--check"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        format!(
            "Procurando um deck mais novo…\ndeck: {none} ainda não tem versão publicada: \
             nenhuma tag vX.Y.Z\n"
        )
    );

    let gone = address(&dir.join("gone"));
    let output = deck(&copy, &gone, &["update"]);
    assert_eq!(output.status.code(), Some(1));
    let said = text(&output.stderr);
    assert!(
        said.contains(&format!("deck: sem acesso a {gone} (")),
        "{said}"
    );

    let output = deck(&copy, &out, &["update", "--nada"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).starts_with("deck: opção desconhecida para deck update: --nada"));

    assert_eq!(fs::read(&copy).unwrap(), before, "a check changes nothing");
    let left: Vec<_> = fs::read_dir(dir.join("bin")).unwrap().collect();
    assert_eq!(left.len(), 1, "nothing beside the deck in use");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[cfg(unix)]
fn update_says_so_before_building_when_the_folder_takes_no_new_deck() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("locked");
    let copy = copy_of_deck(&dir);
    let out = tagged(&dir.join("out"), &[&format!("v{}", next())]);
    let bin = dir.join("bin");
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o555)).unwrap();
    // Whoever writes anywhere (root) has no such folder to try.
    if fs::write(bin.join("probe"), "").is_ok() {
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        return fs::remove_dir_all(&dir).unwrap();
    }
    let output = deck(&copy, &out, &["update"]);
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        format!(
            "Procurando um deck mais novo…\ndeck: não dá para gravar em {}: Permission denied \
             (os error 13)\n",
            bin.display()
        ),
        "no build announced, none made"
    );
    assert_eq!(text(&output.stdout), "");
    fs::remove_dir_all(&dir).unwrap();
}

/// Copies the files of `from` into `to`, folders and all.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            copy_tree(&path, &to.join(entry.file_name()));
        } else {
            fs::copy(&path, to.join(entry.file_name())).unwrap();
        }
    }
}

/// What cargo keeps of the repositories it fetched with git: `$CARGO_HOME/git`.
fn cargo_git() -> PathBuf {
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from);
    home.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cargo"))
        .join("git")
}

#[test]
#[ignore = "builds deck again, to update to the version published, a minute or more"]
fn a_merge_publishes_a_version_that_update_puts_in_place_of_a_copy_of_deck() {
    let dir = scratch("update");
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    // GitHub, for this test. Its name is on what cargo keeps of it, which the test takes away.
    let name = format!("deck-update-test-{}", std::process::id());
    let origin = dir.join(format!("{name}.git"));
    git(&dir, &["init", "-q", "--bare", &origin.to_string_lossy()]);

    // This code, merged into main: the workflow publishes the version in Cargo.toml, on the merge.
    let work = dir.join("work");
    init(&work);
    for file in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(here.join(file), work.join(file)).unwrap();
    }
    copy_tree(&here.join("src"), &work.join("src"));
    git(&work, &["add", "-A"]);
    commit(&work, &format!("deck {VERSION}"));
    git(
        &work,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    );
    git(&work, &["push", "-q", "origin", "main"]);
    let release = || {
        let output = Command::new(here.join(".github/release.sh"))
            .current_dir(&work)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output.stderr));
        text(&output.stdout)
    };
    let first = head(&work);
    assert_eq!(
        release(),
        format!("Published deck {VERSION}: tag v{VERSION} on {first}.\n")
    );
    assert_eq!(
        git(
            &origin,
            &["rev-parse", "--short", &format!("v{VERSION}^{{commit}}")]
        )
        .trim(),
        first
    );
    assert_eq!(
        release(),
        format!("Already published: v{VERSION} has {first}.\n"),
        "the same merge again"
    );

    // The next merge: the next patch, on a commit of its own.
    commit(&work, "feat: Something new");
    git(&work, &["push", "-q", "origin", "main"]);
    let merge = head(&work);
    let next = bumped(|version| version.patch += 1);
    assert_eq!(
        release(),
        format!(
            "Published deck {next}: tag v{next} on {}, a commit over {merge} with Cargo.toml and \
             Cargo.lock at {next}.\n",
            head(&work)
        )
    );
    let tag = format!("v{next}");
    assert_eq!(
        git(&origin, &["rev-parse", "--short", "main"]).trim(),
        merge
    );
    assert_eq!(
        git(
            &origin,
            &["rev-parse", "--short", &format!("{tag}^{{commit}}^")]
        )
        .trim(),
        merge,
        "the tag's commit is the merge with the new version"
    );
    let changed = git(&origin, &["diff", "--stat", &merge, &tag]);
    assert!(
        changed.contains("2 files changed, 2 insertions(+), 2 deletions(-)"),
        "{changed}"
    );
    // A pre-release is no version to install.
    git(&work, &["tag", "v99.0.0-rc.1"]);
    git(&work, &["push", "-q", "origin", "v99.0.0-rc.1"]);

    let repo = format!("file://{}", origin.display());
    let copy = copy_of_deck(&dir);
    let version = |copy: &Path| text(&deck(copy, &repo, &["--version"]).stdout);
    assert_eq!(version(&copy), format!("deck {VERSION}\n"));
    let output = deck(&copy, &repo, &["update", "--check"]);
    assert_eq!(
        text(&output.stdout),
        format!("Saiu o deck {next} (este é o {VERSION}): `deck update` instala.\n")
    );

    let output = deck(&copy, &repo, &["update"]);
    let said = text(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert_eq!(
        said,
        format!("Procurando um deck mais novo…\nCompilando o deck {next} com o cargo…\n")
    );
    assert_eq!(
        text(&output.stdout),
        format!("Atualizado deck {VERSION} → {next}: {}\n", copy.display())
    );
    assert_eq!(
        version(&copy),
        format!("deck {next}\n"),
        "the new deck in use"
    );
    let left: Vec<_> = fs::read_dir(dir.join("bin")).unwrap().collect();
    assert_eq!(left.len(), 1, "nothing left beside it");

    let output = deck(&copy, &repo, &["update", "--check"]);
    assert_eq!(
        text(&output.stdout),
        format!("deck {next} é a versão mais nova.\n")
    );

    fs::remove_dir_all(&dir).unwrap();
    for kept in ["db", "checkouts"] {
        let entries = fs::read_dir(cargo_git().join(kept)).into_iter().flatten();
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(&format!("{name}-"))
            {
                fs::remove_dir_all(entry.path()).unwrap();
            }
        }
    }
}
