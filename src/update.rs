//! `deck update`: deck's newest version in place of the one running, as `grove update`,
//! `meridian update` and `vitals update` do, saying the same things. On Linux and Windows x86_64,
//! the newest version is the latest release, which the Release workflow publishes minutes after the
//! tag, with a deck built for each and its SHA-256; deck downloads them from the release's public
//! pages with the machine's curl, so its proxy and certificates apply, and needs no login.
//!
//! Elsewhere, without curl, or when the release's deck does not run here (a glibc older than 2.34),
//! deck builds its newest version from the code instead, with this computer's git and cargo,
//! through the same access that installed it. A version is then a tag `vX.Y.Z` of the repository,
//! and the newest is the highest one, pre-releases aside; `git ls-remote` lists the tags without
//! downloading anything. In place of the release's SHA-256, git checks the code (the tag names a
//! commit) and cargo the dependencies (`--locked`: Cargo.lock has the SHA-256 of each crate).
//!
//! Either way, the new deck takes the place of the running one only once its `--version` says the
//! new version, in one rename, so an update cut short leaves the old deck as it was. On Windows,
//! where a program that runs cannot be written over, the old deck is first renamed aside.
//!
//! An open deck also runs it on its own, as Claude Code does (`auto`): every hour, quietly, and
//! the footer says when the new deck is in place, for the next deck opened. Only a release's deck,
//! or one cargo built from the repository it fetched, does (`release`), and Ctrl+D turns it off,
//! saved.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};

use semver::Version;
use sha2::{Digest, Sha256};

/// Where deck's code is, as the README's `cargo install` reaches it.
pub const REPO: &str = "https://github.com/Casadororo/deck.git";

/// Where deck's releases are: `latest` names the newest, `download/<tag>/<file>` its files.
const RELEASES: &str = "https://github.com/Casadororo/deck/releases";

/// The deck a release has for this system, with its SHA-256 in `ASSET.sha256`.
const ASSET: &str = if cfg!(windows) {
    "deck-x86_64-windows.exe"
} else {
    "deck-x86_64-linux"
};

/// Whether the releases have a deck for this computer: the Release workflow builds them for Linux
/// and Windows, x86_64 only.
const READY_MADE: bool = cfg!(all(
    any(target_os = "linux", windows),
    target_arch = "x86_64"
));

/// Where curl writes what nobody reads: Windows's own curl opens no /dev/null.
const NOWHERE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// What this deck says to `--version`, and an update checks the new one says.
pub const VERSION: &str = concat!("deck ", env!("CARGO_PKG_VERSION"));

/// Whether this deck updates itself: whether it is a release's, which the Release workflow builds
/// with DECK_RELEASE, or cargo built it from the repository it fetched, as `cargo install --git`
/// and `deck update` without a release build it, an old deck's too. One built from a clone, as
/// `cargo install --path .` builds it, says the version of the main, lower than every tag, and
/// would be replaced by the newest the first time it opened.
pub fn release() -> bool {
    option_env!("DECK_RELEASE").is_some() || fetched(Path::new(env!("CARGO_MANIFEST_DIR")))
}

/// Whether the code at `dir` is cargo's copy of a repository it fetched with git:
/// `$CARGO_HOME/git/checkouts/<repository>/<commit>`.
fn fetched(dir: &Path) -> bool {
    dir.ancestors().any(|dir| dir.ends_with("git/checkouts"))
}

/// How often the decks open look for a newer version on their own, all of them together.
pub const EVERY: Duration = Duration::from_secs(60 * 60);

/// How the tag of a version becomes a deck: `cargo install` into a folder, or what a test puts
/// there. Takes the repository, the tag and the folder.
type Build<'a> = dyn Fn(&str, &str, &Path) -> Result<(), String> + 'a;

/// What puts a release's files in a folder: `download`, or what a test puts there.
pub(crate) type Fetch<'a> = dyn Fn(&Path) -> Result<(), String> + 'a;

/// The repository in DECK_REPO, or REPO: an https address, a fork or a copy.
pub fn repo(var: Option<OsString>) -> String {
    let var = var.map(|var| var.to_string_lossy().trim().to_string());
    var.filter(|repo| !repo.is_empty())
        .unwrap_or_else(|| REPO.to_string())
}

/// `deck update`, or with `check` only whether there is a newer version, `quiet` as in
/// `unasked`: what it does on the standard error, how it went on the standard output. Err is why
/// nothing changed.
pub fn run(repo: &str, check: bool, quiet: bool) -> Result<(), String> {
    let current = current();
    eprintln!("Procurando um deck mais novo…");
    let released = released(READY_MADE, repo, &last_release);
    let from_release = released.is_some();
    let (latest, tag) = match released {
        Some(released) => released,
        None => latest(repo, quiet)?,
    };
    if let Some(said) = verdict(&current, &latest, check) {
        println!("{said}");
        return Ok(());
    }
    let installed = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map(crate::agy::clean_path)
        .map_err(|error| format!("achar o deck em uso: {error}"))?;
    let place = Beside::new(installed)?;
    let fetch = |folder: &Path| download(&tag, ASSET, folder);
    let fetch = from_release.then_some(&fetch as &Fetch<'_>);
    let build = |repo: &str, tag: &str, root: &Path| cargo(repo, tag, root, quiet);
    install(&place, repo, &tag, &format!("deck {latest}"), fetch, &build)?;
    println!(
        "Atualizado deck {current} → {latest}: {}",
        place.installed.display()
    );
    Ok(())
}

/// The update an open deck does on its own, on a thread of its own: every EVERY, counted among
/// all the decks open by the file `update` in `dir`, and while it is `on`, `deck update --quiet`,
/// which writes in `update.log`. Once a new deck is in place, it says so to `said`, and ends. It
/// ends too, leaving it as it is, once the deck installed is no longer this one: another deck's
/// update, or a `cargo install --path .`.
pub fn auto(dir: &Path, on: &dyn Fn() -> bool, said: &Sender<String>) {
    let Ok(installed) = std::env::current_exe().and_then(fs::canonicalize) else {
        return;
    };
    let ours = modified(&installed);
    let _ = crate::saved::create_dir(dir);
    while ours.is_some() && modified(&installed) == ours {
        if on() && due(&dir.join("update"), SystemTime::now()) {
            let _ = quietly(&installed, &dir.join("update.log"));
            if modified(&installed) != ours {
                if let Ok(says) = version_of(&installed) {
                    let _ = said.send(format!("{says} instalado: reabra o deck para usar"));
                }
                return;
            }
        }
        std::thread::sleep(EVERY);
    }
}

/// `deck update --quiet` of the deck at `installed`, written in `log`, in a process group of its
/// own: a deck closed in the middle of it, or its terminal, leaves it to finish.
fn quietly(installed: &Path, log: &Path) -> io::Result<ExitStatus> {
    let log = fs::File::create(log)?;
    let mut command = Command::new(installed);
    command
        .args(["update", "--quiet"])
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        // A console of its own, unseen: closing deck's ends all that runs in it.
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.status()
}

/// When the file at `path` was last written: a deck replaced is a new file.
fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

/// Whether EVERY passed since a deck last looked, by the time in seconds in the file `stamp`; if
/// so, `now` goes there, for the other decks open. A stamp that cannot be written is never due:
/// it would be every time.
fn due(stamp: &Path, now: SystemTime) -> bool {
    let secs = |time: SystemTime| {
        time.duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    };
    let last = fs::read_to_string(stamp)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok());
    if last.is_some_and(|last| secs(now).saturating_sub(last) < EVERY.as_secs()) {
        return false;
    }
    fs::write(stamp, secs(now).to_string()).is_ok()
}

/// This deck's version.
fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml's version is like 1.2.3")
}

/// What deck says when there is nothing to install, or None when `latest` is to be installed.
fn verdict(current: &Version, latest: &Version, check: bool) -> Option<String> {
    match latest.cmp(current) {
        Ordering::Equal => Some(format!("deck {current} é a versão mais nova.")),
        Ordering::Less => Some(format!(
            "deck {current} é mais novo que a última versão publicada, {latest}."
        )),
        Ordering::Greater if check => Some(format!(
            "Saiu o deck {latest} (este é o {current}): `deck update` instala."
        )),
        Ordering::Greater => None,
    }
}

/// The newest version among the tags `git ls-remote --tags --refs` printed, with its tag: tags
/// like `v1.2.3`, the pre-releases (`v1.3.0-rc.1`) aside, as GitHub's latest release leaves them.
fn newest(refs: &str) -> Option<(Version, String)> {
    refs.lines()
        .filter_map(|line| line.split_once('\t')?.1.trim().strip_prefix("refs/tags/"))
        .filter_map(|tag| {
            let version = Version::parse(tag.strip_prefix('v')?).ok()?;
            version.pre.is_empty().then(|| (version, tag.to_string()))
        })
        .max()
}

/// The version of deck's latest release, with its tag, as `view` says it, when this deck updates
/// from the releases: where they have a deck for it (`ready_made`), from deck's repository, not a
/// $DECK_REPO. None when it builds from the tags instead, saying why when the releases could not
/// tell: no curl, no network, no release yet.
fn released(
    ready_made: bool,
    repo: &str,
    view: &dyn Fn() -> Result<String, String>,
) -> Option<(Version, String)> {
    if !ready_made || repo != REPO {
        return None;
    }
    let tag = view()
        .map_err(|why| eprintln!("Sem a última release ({why}): procurando pelas tags."))
        .ok()?;
    let tag = tag.trim();
    let version = Version::parse(tag.strip_prefix('v')?).ok()?;
    Some((version, tag.to_string()))
}

/// The tag of deck's latest release: GitHub sends `latest` on to its tag's page.
pub(crate) fn last_release() -> Result<String, String> {
    let latest = format!("{RELEASES}/latest");
    let at = curl(&[
        "--head",
        "--output",
        NOWHERE,
        "--write-out",
        "%{url_effective}",
        &latest,
    ])?;
    let tag = at.trim().rsplit_once("/tag/").map(|(_, tag)| tag);
    tag.filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("nenhuma release em {RELEASES}"))
}

/// The asset of deck's release `tag` and its `.sha256`, in `folder`.
pub(crate) fn download(tag: &str, asset: &str, folder: &Path) -> Result<(), String> {
    for file in [asset.to_string(), format!("{asset}.sha256")] {
        let to = folder.join(&file);
        let from = format!("{RELEASES}/download/{tag}/{file}");
        curl(&["--output", &to.to_string_lossy(), &from])?;
    }
    Ok(())
}

/// What curl prints, following GitHub's redirects over https only, or why it did not: the first
/// line it said.
fn curl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("curl")
        // First of all, so that no ~/.curlrc changes the question.
        .arg("-q")
        .args(["--silent", "--show-error", "--fail", "--location"])
        .args(["--proto", "=https", "--max-time", "300"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "não achei o curl".to_string(),
            _ => format!("curl: {error}"),
        })?;
    if !output.status.success() {
        return Err(match first_line(&output.stderr) {
            Some(said) => said,
            None => format!("o curl saiu com {}", output.status),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The first line a program wrote that says something.
fn first_line(output: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(output);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    line.map(str::to_string)
}

/// The newest version of `repo`, with its tag, `quiet` as in `unasked`.
fn latest(repo: &str, quiet: bool) -> Result<(Version, String), String> {
    newest(&tags(repo, quiet)?)
        .ok_or_else(|| format!("{repo} ainda não tem versão publicada: nenhuma tag vX.Y.Z"))
}

/// The tags of `repo`, through the machine's git, as `git ls-remote --tags --refs` prints them.
fn tags(repo: &str, quiet: bool) -> Result<String, String> {
    let output = unasked("git", quiet)
        .args(["ls-remote", "--tags", "--refs", repo])
        .output()
        .map_err(|error| missing("git", error))?;
    if !output.status.success() {
        return Err(match first_line(&output.stderr) {
            Some(said) => format!("sem acesso a {repo} ({said})"),
            None => format!("sem acesso a {repo} (o git saiu com {})", output.status),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// git, or the cargo that goes through it, asking nothing on the terminal: an https address
/// without a login would ask for a password GitHub no longer takes. `quiet`, deck updating itself
/// while it shows, ssh does not ask for a key's passphrase either, which would be written over
/// the screen, with nobody to answer: without the key in the agent, there is no update.
fn unasked(program: &str, quiet: bool) -> Command {
    let mut command = Command::new(program);
    command.env("GIT_TERMINAL_PROMPT", "0");
    if quiet {
        command.stdin(Stdio::null());
        if std::env::var_os("GIT_SSH_COMMAND").is_none() {
            command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
    }
    command
}

/// `cargo install` of `tag` from `repo` into `root`, through the machine's git, which has the
/// user's access to the repository. Cargo's own messages, errors included, go to the standard
/// error as they come; `quiet`, at the lowest priority: deck updating itself takes only the CPU
/// the agents leave.
fn cargo(repo: &str, tag: &str, root: &Path, quiet: bool) -> Result<(), String> {
    let mut command = if quiet && cfg!(not(windows)) {
        let mut nice = unasked("nice", true);
        nice.args(["-n", "19", "cargo"]);
        nice
    } else {
        unasked("cargo", quiet)
    };
    #[cfg(windows)]
    if quiet {
        use std::os::windows::process::CommandExt;
        const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
        command.creation_flags(IDLE_PRIORITY_CLASS);
    }
    command
        .args(["install", "--quiet", "--locked"])
        .args(["--git", repo, "--tag", tag])
        .arg("--root")
        .arg(root)
        .arg("deck")
        .env("CARGO_NET_GIT_FETCH_WITH_CLI", "true");
    let status = command.status().map_err(|error| missing("cargo", error))?;
    if !status.success() {
        return Err(format!(
            "o cargo não compilou o deck da tag {tag} ({status}); nada mudou"
        ));
    }
    Ok(())
}

/// Why `program` did not run: most often, it is not installed.
fn missing(program: &str, error: io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        format!("não achei o {program}: o deck update compila com o git e o cargo desta máquina")
    } else {
        format!("{program}: {error}")
    }
}

/// Where the new deck goes: a file beside the running one, on the same disk, so that one rename
/// puts it in place of the old.
pub(crate) struct Beside {
    installed: PathBuf,
    staged: Scratch,
}

impl Beside {
    /// The place beside `installed`, once a file could be made there: before building, whether
    /// the new deck can go there at all. The file goes away at once: what waits there during a
    /// download or a build is its `folder`.
    pub(crate) fn new(installed: PathBuf) -> Result<Self, String> {
        let dir = installed
            .parent()
            .ok_or_else(|| format!("{} não está numa pasta", installed.display()))?;
        let name = format!(
            ".deck-update-{}{}",
            std::process::id(),
            std::env::consts::EXE_SUFFIX
        );
        let staged = Scratch(dir.join(name));
        fs::File::create(&staged.0)
            .and_then(|_| fs::remove_file(&staged.0))
            .map_err(|error| format!("não dá para gravar em {}: {error}", dir.display()))?;
        #[cfg(windows)]
        clear_replaced(dir);
        Ok(Self { installed, staged })
    }

    /// A folder beside for a download or a build, `kind`, made now and for this user alone: no
    /// one else could have put something in it. One of the same name, left by an update cut short
    /// whose process had this id, goes first, and one that cannot go fails the update, nothing in
    /// it used. Those with other ids stay: they may be of an update still running.
    fn folder(&self, kind: &str) -> Result<Scratch, String> {
        let path = self.staged.0.with_extension(kind);
        let fail = |what: &str, error: io::Error| {
            format!("não dá para {what} {}: {error}; nada mudou", path.display())
        };
        if let Err(error) = fs::remove_dir_all(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(fail("apagar a sobra de outra atualização,", error));
        }
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder
        };
        // `create` fails on a folder already there, which create_dir_all would take.
        builder
            .create(&path)
            .map_err(|error| fail("criar", error))?;
        Ok(Scratch(path))
    }

    /// A release's `asset`, which `fetch` puts in a folder beside, staged once its SHA-256 is the
    /// one the release has in `asset.sha256`, executable. The folder goes away, whatever happens.
    pub(crate) fn download(&self, asset: &str, fetch: &Fetch<'_>) -> Result<(), String> {
        let folder = self.folder("download")?;
        let fail = |error: io::Error| format!("baixar o {asset}: {error}; nada mudou");
        fetch(&folder.0)?;
        let file = folder.0.join(asset);
        let bytes = fs::read(&file).map_err(fail)?;
        let sum = fs::read_to_string(folder.0.join(format!("{asset}.sha256"))).unwrap_or_default();
        if sum.split_whitespace().next() != Some(&format!("{:x}", Sha256::digest(&bytes))) {
            return Err(format!(
                "o {asset} baixado não confere com o SHA-256 da release; nada mudou"
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).map_err(fail)?;
        }
        fs::rename(&file, &self.staged.0).map_err(fail)
    }

    /// The file staged in place of the installed one, in one rename.
    #[cfg(not(windows))]
    pub(crate) fn put(&self) -> Result<(), String> {
        fs::rename(&self.staged.0, &self.installed)
            .map_err(|error| format!("trocar {}: {error}; nada mudou", self.installed.display()))
    }

    /// The file staged in place of the installed one. Windows writes over no program that runs, and
    /// this one does, but renames it: the old deck goes aside first, and comes back if the new one
    /// cannot take its place. It stays there while a deck runs from it, until the next update.
    #[cfg(windows)]
    pub(crate) fn put(&self) -> Result<(), String> {
        let installed = self.installed.display();
        let old = self.staged.0.with_extension(REPLACED);
        fs::rename(&self.installed, &old)
            .map_err(|error| format!("afastar {installed}: {error}; nada mudou"))?;
        if let Err(error) = fs::rename(&self.staged.0, &self.installed) {
            return Err(match fs::rename(&old, &self.installed) {
                Ok(()) => format!("trocar {installed}: {error}; nada mudou"),
                Err(back) => format!(
                    "trocar {installed}: {error}; o deck antigo ficou em {} ({back})",
                    old.display()
                ),
            });
        }
        // Gone at once when nothing runs from it.
        let _ = fs::remove_file(&old);
        Ok(())
    }
}

/// The extension of a deck an update put aside, `.deck-update-<id>.old`.
#[cfg(windows)]
const REPLACED: &str = "old";

/// The decks other updates put aside in `dir`, gone, but the ones that still run.
#[cfg(windows)]
fn clear_replaced(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let ours = entry
            .file_name()
            .to_string_lossy()
            .starts_with(".deck-update-");
        if ours && path.extension().is_some_and(|ext| ext == REPLACED) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Puts `tag` of `repo` in `place` once it says it is `expected`, like "deck 0.3.0": the release's
/// deck, downloaded by `fetch`, when the version is a release's and that deck runs here; otherwise
/// built by `build` in a folder beside. What is left behind goes away when this ends; a Ctrl+C
/// or a crash during a download or a build leaves its folder there.
fn install(
    place: &Beside,
    repo: &str,
    tag: &str,
    expected: &str,
    fetch: Option<&Fetch<'_>>,
    build: &Build<'_>,
) -> Result<(), String> {
    let put = |says: String, what: &str| {
        if says != expected {
            return Err(format!(
                "o {what} diz {says:?}, e não {expected:?}; nada mudou"
            ));
        }
        place.put()
    };
    let staged = &place.staged.0;
    if let Some(fetch) = fetch {
        eprintln!("Baixando o {expected} da release…");
        place.download(ASSET, fetch)?;
        match version_of(staged) {
            Ok(says) => return put(says, &format!("deck baixado da release {tag}")),
            Err(why) => eprintln!("O deck da release não roda nesta máquina ({why})."),
        }
        let _ = fs::remove_file(staged);
    }
    let root = place.folder("build")?;
    eprintln!("Compilando o {expected} com o cargo…");
    build(repo, tag, &root.0)?;
    let built = root
        .0
        .join("bin")
        .join(format!("deck{}", std::env::consts::EXE_SUFFIX));
    fs::rename(&built, staged).map_err(|error| format!("mover o deck compilado: {error}"))?;
    let says = version_of(staged)
        .map_err(|why| format!("o deck compilado não rodou ({why}); nada mudou"))?;
    put(says, &format!("deck compilado da tag {tag}"))
}

/// What `executable --version` prints, like "deck 0.3.0", or why it did not run: a glibc older
/// than the one it was built with says so before it starts. A deck just written may not run for
/// a moment ("Text file busy"): a child that another thread forked meanwhile holds it open for
/// writing until it runs its own program. So it asks again, for up to a second.
fn version_of(executable: &Path) -> Result<String, String> {
    let mut busy = 0;
    let output = loop {
        match Command::new(executable).arg("--version").output() {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy && busy < 100 => {
                busy += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            output => break output.map_err(|error| error.to_string())?,
        }
    };
    if !output.status.success() {
        return Err(match first_line(&output.stderr) {
            Some(said) => format!("{}: {said}", output.status),
            None => output.status.to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// A file or folder of the update's, gone when it is dropped: the build, the download, and the new
/// deck until it is in place.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = if self.0.is_dir() {
            fs::remove_dir_all(&self.0)
        } else {
            fs::remove_file(&self.0)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::tests::scratch;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn newer_means_a_higher_version() {
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("1.0.0") > version("1.0.0-rc.1"));
        assert!(version("0.2.1") > version("0.2.0"));
        assert_eq!(version("0.2.0").cmp(&version("0.2.0")), Ordering::Equal);
        assert!(
            Version::parse(env!("CARGO_PKG_VERSION")).is_ok(),
            "deck's own version is like 1.2.3"
        );
        assert_eq!(VERSION, format!("deck {}", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn says_what_the_other_clis_say() {
        let (old, new) = (version("0.2.0"), version("0.3.0"));
        assert_eq!(
            verdict(&old, &old, false).as_deref(),
            Some("deck 0.2.0 é a versão mais nova.")
        );
        assert_eq!(
            verdict(&old, &old, true).as_deref(),
            Some("deck 0.2.0 é a versão mais nova.")
        );
        assert_eq!(
            verdict(&new, &old, true).as_deref(),
            Some("deck 0.3.0 é mais novo que a última versão publicada, 0.2.0.")
        );
        assert_eq!(
            verdict(&old, &new, true).as_deref(),
            Some("Saiu o deck 0.3.0 (este é o 0.2.0): `deck update` instala.")
        );
        assert_eq!(verdict(&old, &new, false), None, "installs it");
    }

    #[test]
    fn updates_itself_when_cargo_fetched_its_code() {
        let checkout = "/home/a/.cargo/git/checkouts/deck-2415516a0a49d6b5/36ec346";
        assert!(
            fetched(Path::new(checkout)),
            "cargo install --git, deck update"
        );
        assert!(
            !fetched(Path::new("/home/a/Documents/Github/deck")),
            "a clone"
        );
        assert!(!release(), "this deck, built from a clone");
    }

    #[test]
    fn the_newest_version_is_the_highest_tag() {
        let refs = "\
            1111111111111111111111111111111111111111\trefs/tags/v0.2.0\n\
            2222222222222222222222222222222222222222\trefs/tags/v0.10.0\n\
            3333333333333333333333333333333333333333\trefs/tags/v0.9.0\n\
            4444444444444444444444444444444444444444\trefs/tags/v0.11.0-rc.1\n\
            5555555555555555555555555555555555555555\trefs/tags/nightly\n\
            6666666666666666666666666666666666666666\trefs/tags/v1\n\
            7777777777777777777777777777777777777777\trefs/tags/0.12.0\n";
        assert_eq!(
            newest(refs),
            Some((version("0.10.0"), "v0.10.0".into())),
            "by version, not by text; no pre-release, no tag that is not v1.2.3"
        );
        assert_eq!(newest(""), None, "nothing published yet");
        assert_eq!(
            newest("1111111111111111111111111111111111111111\trefs/tags/v0.3.0-beta\n"),
            None
        );
    }

    #[test]
    fn deck_repo_changes_the_repository() {
        assert_eq!(repo(None), REPO);
        assert_eq!(repo(Some("".into())), REPO);
        assert_eq!(
            repo(Some(" https://github.com/acme/deck \n".into())),
            "https://github.com/acme/deck"
        );
    }

    /// A deck that says `says` to `--version`, as a build leaves it in `root`.
    #[cfg(unix)]
    fn built(root: &Path, says: &str) {
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let script = format!("#!/bin/sh\necho '{says}'\n");
        crate::saved::tests::executable(&bin.join("deck"), &script);
    }

    /// What is in `dir`, by name.
    #[cfg(unix)]
    fn listed(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// The update to the tag v0.3.0 of ssh://repo of the deck at `installed`: downloaded by
    /// `fetch` from its release, when there is one, or built by `build`.
    fn to_0_3_0(
        installed: &Path,
        fetch: Option<&Fetch<'_>>,
        build: &Build<'_>,
    ) -> Result<(), String> {
        let place = Beside::new(installed.to_path_buf())?;
        install(&place, "ssh://repo", "v0.3.0", "deck 0.3.0", fetch, build)
    }

    /// A release whose deck is `script`, with its SHA-256, or another (`right`), as gh puts them in
    /// the folder. Counts in `asked` the downloads.
    #[cfg(unix)]
    fn published<'a>(
        script: &'a str,
        right: bool,
        asked: &'a std::cell::Cell<u32>,
    ) -> impl Fn(&Path) -> Result<(), String> + 'a {
        move |folder| {
            asked.set(asked.get() + 1);
            let asset = folder.join(ASSET);
            crate::saved::tests::executable(&asset, script);
            let sum = format!("{:x}", Sha256::digest(fs::read(&asset).unwrap()));
            let sum = if right { sum } else { "0".repeat(64) };
            fs::write(
                folder.join(format!("{ASSET}.sha256")),
                format!("{sum}  {ASSET}\n"),
            )
            .unwrap();
            Ok(())
        }
    }

    /// A deck that says `says` to `--version`.
    #[cfg(unix)]
    fn saying(says: &str) -> String {
        format!("#!/bin/sh\necho '{says}'\n")
    }

    #[test]
    #[cfg(unix)]
    fn puts_the_new_deck_in_place_only_once_it_says_the_new_version() {
        let dir = scratch("update");
        fs::create_dir_all(&dir).unwrap();
        let installed = dir.join("deck");
        fs::write(&installed, "the deck in use").unwrap();
        let same = |reason: &str| {
            let deck = fs::read_to_string(&installed).unwrap();
            assert_eq!(deck, "the deck in use", "{reason}");
            assert_eq!(listed(&dir), ["deck"], "nothing left beside it: {reason}");
        };

        let failed = to_0_3_0(&installed, None, &|_, _, _| {
            Err("o cargo não compilou".into())
        });
        assert_eq!(failed, Err("o cargo não compilou".into()));
        same("a build that failed");

        let wrong = to_0_3_0(&installed, None, &|_, _, root| {
            built(root, "deck 0.2.0");
            Ok(())
        });
        let said = "o deck compilado da tag v0.3.0 diz \"deck 0.2.0\", e não \"deck 0.3.0\"; \
                    nada mudou";
        assert_eq!(wrong, Err(said.into()));
        same("a deck of another version");

        let empty = to_0_3_0(&installed, None, &|_, _, _| Ok(()));
        assert!(empty.unwrap_err().starts_with("mover o deck compilado"));
        same("a build that left no deck");

        let asked = std::cell::RefCell::new(None);
        to_0_3_0(&installed, None, &|repo, tag, root| {
            *asked.borrow_mut() = Some((repo.to_string(), tag.to_string(), root.to_path_buf()));
            built(root, "deck 0.3.0");
            Ok(())
        })
        .unwrap();
        let (repo, tag, root) = asked.into_inner().unwrap();
        assert_eq!((repo.as_str(), tag.as_str()), ("ssh://repo", "v0.3.0"));
        assert_eq!(listed(&dir), ["deck"], "in place, nothing beside it");
        let said = Command::new(&installed).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout), "deck 0.3.0\n");
        assert!(!root.exists(), "the build's folder is gone: {root:?}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_decks_open_look_once_every_hour_among_them() {
        let dir = scratch("update-due");
        fs::create_dir_all(&dir).unwrap();
        let stamp = dir.join("update");
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        assert!(due(&stamp, at(10_000)), "never looked");
        assert_eq!(fs::read_to_string(&stamp).unwrap(), "10000");
        assert!(!due(&stamp, at(10_001)), "another deck, a second later");
        assert!(!due(&stamp, at(10_000 + 3599)));
        assert!(due(&stamp, at(10_000 + 3600)), "an hour later");
        assert!(!due(&stamp, at(10_000 + 3601)));
        fs::write(&stamp, "garbage").unwrap();
        assert!(due(&stamp, at(20_000)), "a stamp it cannot read is no look");
        assert!(
            !due(&dir.join("gone").join("update"), at(30_000)),
            "never, where it cannot say it looked"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_newest_is_the_latest_release_where_there_is_one_and_the_highest_tag_otherwise() {
        let unasked =
            || -> Result<String, String> { panic!("no release asked where there is none") };
        assert_eq!(
            released(false, REPO, &unasked),
            None,
            "another system: cargo"
        );
        let copy = "file:///home/a/deck";
        assert_eq!(released(true, copy, &unasked), None, "$DECK_REPO: cargo");
        let no_curl = || Err("não achei o curl".to_string());
        assert_eq!(released(true, REPO, &no_curl), None, "no curl: cargo");
        let latest = || Ok("v0.3.0\n".to_string());
        assert_eq!(
            released(true, REPO, &latest),
            Some((version("0.3.0"), "v0.3.0".into())),
            "the release"
        );
        assert_eq!(released(true, REPO, &|| Ok("nightly".into())), None);
    }

    #[test]
    #[cfg(unix)]
    fn puts_the_releases_deck_in_place_once_its_sha_256_and_version_are_right() {
        let dir = scratch("update-release");
        fs::create_dir_all(&dir).unwrap();
        let installed = dir.join("deck");
        fs::write(&installed, "the deck in use").unwrap();
        let same = |reason: &str| {
            let deck = fs::read_to_string(&installed).unwrap();
            assert_eq!(deck, "the deck in use", "{reason}");
            assert_eq!(listed(&dir), ["deck"], "nothing left beside it: {reason}");
        };
        let no_build = |_: &str, _: &str, _: &Path| -> Result<(), String> {
            panic!("no cargo when the release's deck runs")
        };
        let asked = std::cell::Cell::new(0);
        let right = saying("deck 0.3.0");

        let offline = |_: &Path| Err("curl: offline".to_string());
        assert_eq!(
            to_0_3_0(&installed, Some(&offline), &no_build),
            Err("curl: offline".into())
        );
        same("no download");

        let wrong = to_0_3_0(
            &installed,
            Some(&published(&right, false, &asked)),
            &no_build,
        );
        let said = format!("o {ASSET} baixado não confere com o SHA-256 da release; nada mudou");
        assert_eq!(wrong, Err(said));
        same("a SHA-256 that is not the release's");

        let older = saying("deck 0.2.0");
        let other = to_0_3_0(
            &installed,
            Some(&published(&older, true, &asked)),
            &no_build,
        );
        let said = "o deck baixado da release v0.3.0 diz \"deck 0.2.0\", e não \"deck 0.3.0\"; \
                    nada mudou";
        assert_eq!(other, Err(said.into()));
        same("a deck of another version");

        to_0_3_0(
            &installed,
            Some(&published(&right, true, &asked)),
            &no_build,
        )
        .unwrap();
        assert_eq!(asked.get(), 3);
        assert_eq!(listed(&dir), ["deck"], "in place, nothing beside it");
        let said = Command::new(&installed).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout), "deck 0.3.0\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn builds_with_cargo_when_the_releases_deck_does_not_run_here() {
        let dir = scratch("update-old-glibc");
        fs::create_dir_all(&dir).unwrap();
        let installed = dir.join("deck");
        fs::write(&installed, "the deck in use").unwrap();
        let loader = "deck: /lib/x86_64-linux-gnu/libc.so.6: version `GLIBC_2.34' not found \
                      (required by deck)";
        let old_glibc = format!("#!/bin/sh\ncat >&2 <<'EOF'\n{loader}\nEOF\nexit 1\n");
        let asked = std::cell::Cell::new(0);
        let fetch = published(&old_glibc, true, &asked);

        let staged = dir.join("staged");
        crate::saved::tests::executable(&staged, &old_glibc);
        assert_eq!(
            version_of(&staged),
            Err(format!("exit status: 1: {loader}")),
            "why it does not run, as the update says it"
        );
        fs::remove_file(&staged).unwrap();
        fs::remove_file(staged.with_extension("source")).unwrap();

        let cargo = std::cell::Cell::new(false);
        let building = format!(".deck-update-{}.build", std::process::id());
        to_0_3_0(&installed, Some(&fetch), &|repo, tag, root| {
            assert_eq!((repo, tag), ("ssh://repo", "v0.3.0"));
            assert_eq!(
                listed(&dir),
                [building.as_str(), "deck"],
                "only the build's folder beside it: the download is gone"
            );
            cargo.set(true);
            built(root, "deck 0.3.0");
            Ok(())
        })
        .unwrap();
        assert_eq!(
            (asked.get(), cargo.get()),
            (1, true),
            "downloaded, then built"
        );
        assert_eq!(listed(&dir), ["deck"]);
        let said = Command::new(&installed).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout), "deck 0.3.0\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn two_builds_at_once_build_in_folders_of_their_own() {
        let dir = scratch("update-two");
        let (one, other) = (dir.join("one"), dir.join("other"));
        for deck in [&one, &other] {
            fs::create_dir_all(deck).unwrap();
            fs::write(deck.join("deck"), "the deck in use").unwrap();
        }
        to_0_3_0(&one.join("deck"), None, &|_, _, root| {
            built(root, "deck 0.3.0");
            to_0_3_0(&other.join("deck"), None, &|_, _, inner| {
                assert_ne!(inner, root);
                built(inner, "deck 0.3.0");
                Ok(())
            })
        })
        .unwrap();
        for deck in [&one, &other] {
            let said = Command::new(deck.join("deck")).arg("--version").output();
            assert_eq!(
                String::from_utf8_lossy(&said.unwrap().stdout),
                "deck 0.3.0\n"
            );
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn downloads_and_builds_only_in_a_folder_made_right_then() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("update-left");
        fs::create_dir_all(&dir).unwrap();
        let installed = dir.join("deck");
        fs::write(&installed, "the deck in use").unwrap();
        let place = Beside::new(installed.clone()).unwrap();
        let chmod = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap()
        };
        let no_fetch = |_: &Path| -> Result<(), String> { panic!("downloads into a folder left") };
        let no_build = |_: &str, _: &str, _: &Path| -> Result<(), String> {
            panic!("builds in a folder left")
        };

        for (kind, fetch) in [("download", Some(&no_fetch as &Fetch<'_>)), ("build", None)] {
            let left = place.staged.0.with_extension(kind);
            built(&left, "deck 0.3.0");
            chmod(&left.join("bin"), 0o555);
            chmod(&left, 0o555);
            // Whoever writes anywhere (root) has no such folder to try.
            if fs::write(left.join("probe"), "").is_ok() {
                chmod(&left, 0o755);
                chmod(&left.join("bin"), 0o755);
                return fs::remove_dir_all(&dir).unwrap();
            }
            let error = to_0_3_0(&installed, fetch, &no_build).unwrap_err();
            let said = format!(
                "não dá para apagar a sobra de outra atualização, {}: ",
                left.display()
            );
            assert!(error.starts_with(&said), "{error}");
            assert_eq!(fs::read_to_string(&installed).unwrap(), "the deck in use");
            chmod(&left, 0o755);
            chmod(&left.join("bin"), 0o755);
            fs::remove_dir_all(&left).unwrap();
        }

        // One that can go, goes: the build starts in an empty folder of this user's alone.
        built(&place.staged.0.with_extension("build"), "deck 0.2.0");
        to_0_3_0(&installed, None, &|_, _, root| {
            assert_eq!(root.parent(), Some(dir.as_path()), "beside the deck");
            assert!(listed(root).is_empty(), "nothing of what was left");
            let mode = fs::metadata(root).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
            built(root, "deck 0.3.0");
            Ok(())
        })
        .unwrap();
        assert_eq!(listed(&dir), ["deck"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn asks_the_version_again_while_the_deck_just_written_is_still_open_for_writing() {
        let dir = scratch("update-busy");
        fs::create_dir_all(&dir).unwrap();
        let deck = dir.join("deck");
        crate::saved::tests::executable(&deck, &saying("deck 0.3.0"));
        // As a child forked meanwhile by another thread holds it, until it runs its own program.
        let writing = fs::OpenOptions::new().append(true).open(&deck).unwrap();
        let held = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(writing);
        });
        assert_eq!(version_of(&deck), Ok("deck 0.3.0".into()));
        held.join().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn takes_the_place_of_a_deck_that_runs_and_clears_it_on_the_next_update() {
        let dir = scratch("update-running");
        fs::create_dir_all(&dir).unwrap();
        // A copy of this test, waiting on its input. No hard link: Windows deletes one that runs.
        let installed = dir.join("deck.exe");
        fs::copy(std::env::current_exe().unwrap(), &installed).unwrap();
        let mut running = Command::new(&installed)
            .args(["--exact", "agy::tests::stands_in_for_agy"])
            .env("DECK_STAND_IN", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let left = || {
            let names = fs::read_dir(&dir).unwrap().flatten();
            names
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == REPLACED))
                .count()
        };
        let place = Beside::new(installed.clone()).unwrap();

        assert!(place.put().unwrap_err().ends_with("; nada mudou"));
        assert!(installed.is_file(), "nothing staged: the old one is back");
        assert_eq!(left(), 0);

        fs::write(&place.staged.0, "the new deck").unwrap();
        place.put().unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "the new deck");
        assert_eq!(left(), 1, "the old one still runs");

        running.kill().unwrap();
        running.wait().unwrap();
        Beside::new(installed.clone()).unwrap();
        assert_eq!(left(), 0, "it ended");
        assert_eq!(fs::read_to_string(&installed).unwrap(), "the new deck");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_so_before_building_when_the_new_deck_cannot_go_there() {
        let dir = scratch("update-nowhere").join("gone");
        let error = to_0_3_0(&dir.join("deck"), None, &|_, _, _| {
            panic!("no build for a deck it cannot put in place")
        })
        .unwrap_err();
        assert!(
            error.starts_with(&format!("não dá para gravar em {}: ", dir.display())),
            "{error}"
        );
    }
}
