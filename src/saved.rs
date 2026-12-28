//! What deck keeps between runs, one file each in `$XDG_CONFIG_HOME/deck/` or `~/.config/deck/`:
//! the theme, the tab it opens in, whether it shows the details panel and the agent's Claude Code
//! beside the list, and the keys set for the commands (`keys`). The readings of the accounts'
//! usage are kept in the same folder, by `fleet`, in `usage`, and, by `update`, when a deck last
//! looked for a newer version, in `update`, and how it went, in `update.log`. The agents Ctrl+X
//! killed, which `X` brings back, are in `killed`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::agy::Provider;
use crate::theme::{THEMES, find};

/// `$XDG_CONFIG_HOME/deck`, or `~/.config/deck`.
pub fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| crate::agy::home_dir().map(|home| home.join(".config")))?;
    Some(base.join("deck"))
}

/// Makes deck's folder `dir`, and on Unix leaves it to its owner alone, also one an earlier deck
/// made with the system's umask. Only that folder: never a parent. Where it cannot be tightened,
/// writing in it goes on.
pub fn create_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// The files in deck's folder: `theme`, the name of the theme in use, `tabs`, the tabs in their
/// order, and `tab`, the one deck opens in, `details`, `on` or `off`, whether the details panel
/// shows, `claude`, `on` or `off`, whether the agent's Claude Code shows beside the list,
/// `autoupdate`, `on` or `off`, whether deck updates itself, and `agy`, `on` or `off`, whether it
/// reads the `agy` folders it finds.
pub struct Saved {
    /// None without a $HOME: nothing is read, and saving says why it cannot.
    pub dir: Option<PathBuf>,
}

impl Saved {
    pub fn links(&self) -> crate::links::Mode {
        self.read("links")
            .as_deref()
            .and_then(crate::links::Mode::parse)
            .unwrap_or_default()
    }

    pub fn save_links(&self, mode: crate::links::Mode) -> Result<(), String> {
        self.write("links", mode.name(), "o modo dos links")
    }

    pub fn theme(&self) -> Option<usize> {
        find(&self.read("theme")?)
    }

    pub fn save_theme(&self, theme: usize) -> Result<(), String> {
        self.write("theme", THEMES[theme].name, "o tema")
    }

    /// The tab deck opens in, among the ones on; the first of them, unless the file names another.
    pub fn tab(&self, tabs: &[crate::ui::Tab]) -> crate::ui::Tab {
        let name = self.read("tab").unwrap_or_default();
        tabs.iter()
            .copied()
            .find(|tab| tab.name() == name.trim())
            .or_else(|| tabs.first().copied())
            .unwrap_or_default()
    }

    /// Every tab in the order the top line shows them, and whether it is on: one per line, deck's
    /// own by name and yours as `name: command`, a `-` before the ones off (`ui::parse_tabs`).
    pub fn tabs(&self) -> Vec<(crate::ui::Tab, bool)> {
        crate::ui::parse_tabs(&self.read("tabs").unwrap_or_default())
    }

    pub fn save_tabs(&self, tabs: &[(crate::ui::Tab, bool)]) -> Result<(), String> {
        let lines: Vec<String> = tabs
            .iter()
            .map(|(tab, on)| format!("{}{}", if *on { "" } else { "-" }, tab.line()))
            .collect();
        self.write("tabs", &lines.join("\n"), "as abas")
    }

    pub fn save_tab(&self, tab: crate::ui::Tab) -> Result<(), String> {
        self.write("tab", tab.name(), "a aba")
    }

    /// The agents tab's sessions in the order you left them: one id per line.
    pub fn order(&self) -> Vec<String> {
        let text = self.read("order").unwrap_or_default();
        text.lines()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect()
    }

    pub fn save_order(&self, order: &[String]) -> Result<(), String> {
        self.write("order", &order.join("\n"), "a ordem das sessões")
    }

    /// The agents tab's groups, over the accounts, in the order they were made: each name on a
    /// line of its own, and the ids of its sessions under it, indented.
    pub fn groups(&self) -> Vec<(String, Vec<String>)> {
        self.named("groups")
    }

    pub fn save_groups(&self, groups: &[(String, Vec<String>)]) -> Result<(), String> {
        self.save_named("groups", groups, "os grupos das sessões")
    }

    /// The sessions of the agents tab's groups and sections folded: one id per line.
    pub fn closed(&self) -> Vec<String> {
        let text = self.read("closed").unwrap_or_default();
        text.lines()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect()
    }

    pub fn save_closed(&self, closed: &[String]) -> Result<(), String> {
        self.write("closed", &closed.join("\n"), "as seções recolhidas")
    }

    /// The agents tab's sections, inside the repositories, as the groups are kept.
    pub fn sections(&self) -> Vec<(String, Vec<String>)> {
        self.named("sections")
    }

    pub fn save_sections(&self, sections: &[(String, Vec<String>)]) -> Result<(), String> {
        self.save_named("sections", sections, "as seções das sessões")
    }

    /// Names, each on a line, with the ids under it, indented.
    fn named(&self, file: &str) -> Vec<(String, Vec<String>)> {
        let mut named: Vec<(String, Vec<String>)> = Vec::new();
        for line in self.read(file).unwrap_or_default().lines() {
            let text = line.trim();
            if text.is_empty() {
                continue;
            }
            if !line.starts_with(char::is_whitespace) {
                named.push((text.into(), Vec::new()));
            } else if let Some((_, ids)) = named.last_mut() {
                ids.push(text.into());
            }
        }
        named
    }

    fn save_named(
        &self,
        file: &str,
        named: &[(String, Vec<String>)],
        what: &str,
    ) -> Result<(), String> {
        let lines: Vec<String> = named
            .iter()
            .flat_map(|(name, ids)| {
                std::iter::once(name.clone()).chain(ids.iter().map(|id| format!("  {id}")))
            })
            .collect();
        self.write(file, &lines.join("\n"), what)
    }

    /// The columns of the agents tab's sessions, in their order, the ones off after a `-`:
    /// `nome,modelo,-tokens,pr,-pasta,faz`. A column the file leaves out goes at the end, as
    /// deck comes with it, so that one deck adds shows.
    pub fn columns(&self) -> Vec<(crate::ui::fleet::Column, bool)> {
        use crate::ui::fleet::{Column, columns};
        let text = self.read("columns").unwrap_or_default();
        let mut kept: Vec<(Column, bool)> = Vec::new();
        for word in text.split(',').map(str::trim) {
            let (on, name) = match word.strip_prefix('-') {
                Some(name) => (false, name),
                None => (true, word),
            };
            if let Some(column) = Column::named(name)
                && !kept.iter().any(|(other, _)| *other == column)
            {
                kept.push((column, on));
            }
        }
        for (column, on) in columns() {
            if !kept.iter().any(|(other, _)| *other == column) {
                // Whose the session is goes first, as deck comes.
                if column == Column::Account {
                    kept.insert(0, (column, on));
                } else {
                    kept.push((column, on));
                }
            }
        }
        // The age keeps to the end, as it shows.
        kept.sort_by_key(|(column, _)| *column == Column::Age);
        kept
    }

    pub fn save_columns(&self, columns: &[(crate::ui::fleet::Column, bool)]) -> Result<(), String> {
        let text: Vec<String> = columns
            .iter()
            .map(|(column, on)| format!("{}{}", if *on { "" } else { "-" }, column.name()))
            .collect();
        self.write("columns", &text.join(","), "as colunas das sessões")
    }

    /// The model and the effort a new session starts with, as you left them the last time:
    /// `sonnet high`, by their place in MODELS and EFFORTS. The first of each where the file says
    /// none.
    pub fn choice(&self) -> (usize, usize) {
        use crate::ui::fleet::{EFFORTS, MODELS};
        let text = self.read("session").unwrap_or_default();
        let mut words = text.split_whitespace();
        let mut at = |list: &[&str]| {
            let word = words.next()?;
            list.iter().position(|other| *other == word)
        };
        (at(&MODELS).unwrap_or(0), at(&EFFORTS).unwrap_or(0))
    }

    pub fn save_choice(&self, model: usize, effort: usize) -> Result<(), String> {
        use crate::ui::fleet::{EFFORTS, MODELS};
        let value = format!("{} {}", MODELS[model], EFFORTS[effort]);
        self.write("session", &value, "o modelo e o esforço da sessão nova")
    }

    /// The model and the effort a new `agy` session starts with, by their place in
    /// `agy::MODELS` and `EFFORTS`.
    pub fn agy_choice(&self) -> (usize, usize) {
        use crate::agy::MODELS;
        use crate::ui::fleet::EFFORTS;
        let text = self.read("agy-session").unwrap_or_default();
        let mut words = text.split_whitespace();
        let mut at = |list: &[&str]| {
            let word = words.next()?;
            list.iter().position(|other| *other == word)
        };
        (at(&MODELS).unwrap_or(0), at(&EFFORTS).unwrap_or(0))
    }

    pub fn save_agy_choice(&self, model: usize, effort: usize) -> Result<(), String> {
        use crate::agy::MODELS;
        use crate::ui::fleet::EFFORTS;
        let value = format!("{} {}", MODELS[model], EFFORTS[effort]);
        self.write("agy-session", &value, "o modelo e o esforço do agy")
    }

    /// The account a new session starts in, as you left it the last time, by its label (`2`);
    /// none is auto, also where the file says `auto`.
    pub fn account(&self) -> Option<String> {
        self.read("account").filter(|label| label != "auto")
    }

    pub fn save_account(&self, label: Option<&str>) -> Result<(), String> {
        let value = label.unwrap_or("auto");
        self.write("account", value, "a conta da sessão nova")
    }

    /// Whether the agents' sessions of every account show together, by folder only; `None` when
    /// the user has not chosen yet (letting deck default to unified when Claude and `agy` coexist).
    pub fn together_saved(&self) -> Option<bool> {
        match self.read("together")?.as_str() {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        }
    }

    pub fn together(&self) -> bool {
        self.together_saved().unwrap_or(false)
    }

    pub fn save_together(&self, together: bool) -> Result<(), String> {
        let value = if together { "on" } else { "off" };
        self.write("together", value, "as contas juntas na aba agents")
    }

    /// How recently the agents' sessions must have changed; any time when the file says nothing
    /// it knows.
    pub fn recent(&self) -> crate::ui::fleet::Recent {
        let saved = self.read("recent");
        crate::ui::fleet::Recent::ALL
            .into_iter()
            .find(|recent| saved.as_deref() == Some(recent.name()))
            .unwrap_or_default()
    }

    pub fn save_recent(&self, recent: crate::ui::fleet::Recent) -> Result<(), String> {
        self.write("recent", recent.name(), "o filtro de período das sessões")
    }

    /// Where the accounts' limits show; cards when the file says nothing it knows.
    pub fn limits(&self) -> crate::ui::fleet::Limits {
        let saved = self.read("limits");
        crate::ui::fleet::Limits::ALL
            .into_iter()
            .find(|limits| saved.as_deref() == Some(limits.name()))
            .unwrap_or_default()
    }

    pub fn save_limits(&self, limits: crate::ui::fleet::Limits) -> Result<(), String> {
        self.write("limits", limits.name(), "onde ficam os limites das contas")
    }

    pub fn quiet(&self) -> bool {
        self.read("quiet").is_some_and(|quiet| quiet == "on")
    }

    pub fn save_quiet(&self, quiet: bool) -> Result<(), String> {
        self.write(
            "quiet",
            if quiet { "on" } else { "off" },
            "o filtro das sessões",
        )
    }

    /// Whether the leme app's sessions are hidden; anything but `off` hides them.
    pub fn hide_leme(&self) -> bool {
        self.read("leme").is_none_or(|hide| hide != "off")
    }

    pub fn save_hide_leme(&self, hide: bool) -> Result<(), String> {
        let value = if hide { "on" } else { "off" };
        self.write("leme", value, "o filtro das sessões do leme")
    }

    /// Whether the details panel shows; anything but `on` hides it.
    pub fn details(&self) -> bool {
        self.read("details").is_some_and(|details| details == "on")
    }

    pub fn save_details(&self, details: bool) -> Result<(), String> {
        let value = if details { "on" } else { "off" };
        self.write("details", value, "o painel de detalhes")
    }

    /// Whether the agent's Claude Code shows beside the list on a wide screen; anything but `on`
    /// hides it.
    pub fn claude(&self) -> bool {
        self.read("claude").is_some_and(|claude| claude == "on")
    }

    pub fn save_claude(&self, claude: bool) -> Result<(), String> {
        let value = if claude { "on" } else { "off" };
        self.write("claude", value, "o Claude Code ao lado da lista")
    }

    /// Whether deck updates itself (`update::auto`); anything but `off` does.
    pub fn auto_update(&self) -> bool {
        self.read("autoupdate").is_none_or(|on| on != "off")
    }

    pub fn save_auto_update(&self, on: bool) -> Result<(), String> {
        let value = if on { "on" } else { "off" };
        self.write("autoupdate", value, "o deck se atualizar sozinho")
    }

    /// Whether deck reads the `agy` folders it finds on this machine; anything but `off` does.
    pub fn agy(&self) -> bool {
        self.read("agy").is_none_or(|on| on != "off")
    }

    pub fn save_agy(&self, on: bool) -> Result<(), String> {
        let value = if on { "on" } else { "off" };
        self.write("agy", value, "o agy no deck")
    }

    /// The agents Ctrl+X killed, the last first: one JSON per line in `killed`, the last
    /// `KILLED`. A line it cannot read is left out.
    pub fn killed(&self) -> Vec<Dead> {
        let text = self.read("killed").unwrap_or_default();
        let mut dead: Vec<Dead> = text
            .lines()
            .filter_map(|line| Dead::of(&serde_json::from_str(line).ok()?))
            .collect();
        dead.reverse();
        dead
    }

    /// `dead` among the killed, once: killed again, it is the last.
    pub fn bury(&self, dead: &Dead) -> Result<(), String> {
        let mut all = self.killed();
        all.retain(|other| other.session != dead.session);
        all.insert(0, dead.clone());
        all.truncate(KILLED);
        self.save_killed(&all)
    }

    /// The session back: it leaves the killed.
    pub fn unbury(&self, session: &str) -> Result<(), String> {
        let mut all = self.killed();
        all.retain(|dead| dead.session != session);
        self.save_killed(&all)
    }

    fn save_killed(&self, all: &[Dead]) -> Result<(), String> {
        let lines: Vec<String> = all.iter().rev().map(Dead::line).collect();
        self.write("killed", &lines.join("\n"), "os agentes mortos")
    }

    pub fn read(&self, file: &str) -> Option<String> {
        let text = fs::read_to_string(self.dir.as_ref()?.join(file)).ok()?;
        Some(text.trim().to_owned())
    }

    /// `what` names what the file keeps, for the message when it cannot be saved. The file is
    /// written beside and then put in place of the last one, so that another deck, which reads
    /// it again with the disk, never reads half of it.
    pub fn write(&self, file: &str, value: &str, what: &str) -> Result<(), String> {
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| format!("sem $HOME para salvar {what}"))?;
        let path = dir.join(file);
        let temp = dir.join(format!(".{file}-{}", std::process::id()));
        let write = || -> std::io::Result<()> {
            create_dir(dir)?;
            fs::write(&temp, format!("{value}\n"))?;
            fs::rename(&temp, &path)
        };
        write().map_err(|error| {
            let _ = fs::remove_file(&temp);
            format!("não salvei {what} em {}: {error}", path.display())
        })
    }
}

/// How many agents killed `killed` keeps.
const KILLED: usize = 50;

/// An agent Ctrl+X killed, as `killed` keeps it: when, its provider, its name, and what
/// `claude --bg --resume` or `agy` unarchive takes to bring it back.
#[derive(Clone, Debug, PartialEq)]
pub struct Dead {
    pub provider: Provider,
    pub at: u64,
    pub name: String,
    pub session: String,
    pub dir: PathBuf,
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Dead {
    fn line(&self) -> String {
        let mut obj = serde_json::json!({
            "at": self.at,
            "name": self.name,
            "session": self.session,
            "dir": self.dir.to_string_lossy(),
            "cwd": self.cwd.to_string_lossy(),
            "model": self.model,
            "effort": self.effort,
        });
        if self.provider != Provider::Claude {
            obj["provider"] = serde_json::Value::String(self.provider.key().into());
        }
        obj.to_string()
    }

    fn of(value: &serde_json::Value) -> Option<Dead> {
        let text = |key: &str| value[key].as_str().map(str::to_string);
        Some(Dead {
            provider: value["provider"]
                .as_str()
                .map(Provider::from_key)
                .unwrap_or(Provider::Claude),
            at: value["at"].as_u64().unwrap_or(0),
            name: text("name").unwrap_or_default(),
            session: text("session").filter(|session| !session.is_empty())?,
            dir: text("dir")?.into(),
            cwd: text("cwd")?.into(),
            model: text("model"),
            effort: text("effort"),
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A folder of its own in the system's temporary one: no test writes to `~/.config`.
    pub fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("deck-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    /// A script that runs, written by a child process: a file this process writes stays open, for
    /// a moment, in any child another test starts meanwhile, and running it then fails with "Text
    /// file busy". The one before, which may still be running, gives its name to a new file.
    #[cfg(unix)]
    pub fn executable(path: &std::path::Path, text: &str) {
        let source = path.with_extension("source");
        fs::write(&source, text).unwrap();
        let _ = fs::remove_file(path);
        let installed = std::process::Command::new("install")
            .args(["-m", "755"])
            .arg(&source)
            .arg(path)
            .status()
            .unwrap();
        assert!(installed.success());
    }

    #[cfg(unix)]
    #[test]
    fn decks_folder_is_its_owners_alone_also_one_already_there() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let home = scratch("folder-mode");
        let dir = home.join("deck");
        fs::create_dir_all(&dir).unwrap();
        for folder in [&home, &dir] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o775)).unwrap();
        }
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        saved.save_claude(true).unwrap();
        assert_eq!((mode(&dir), mode(&home)), (0o700, 0o775));

        fs::remove_dir_all(&dir).unwrap();
        saved.save_claude(true).unwrap();
        assert_eq!((mode(&dir), mode(&home)), (0o700, 0o775));
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn link_mode_is_saved_per_machine_and_defaults_to_browser() {
        let dir = scratch("links-mode");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert_eq!(saved.links(), crate::links::Mode::Browser);
        saved.save_links(crate::links::Mode::Terminal).unwrap();
        assert_eq!(saved.links(), crate::links::Mode::Terminal);
        saved.save_links(crate::links::Mode::Browser).unwrap();
        assert_eq!(saved.links(), crate::links::Mode::Browser);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hides_the_details_unless_the_file_says_on() {
        let dir = scratch("details");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert!(!saved.details(), "nothing saved: hidden");
        saved.save_details(true).unwrap();
        assert!(saved.details());
        let read = || fs::read_to_string(dir.join("details")).unwrap();
        assert_eq!(read(), "on\n");
        saved.save_details(false).unwrap();
        assert!(!saved.details());
        assert_eq!(read(), "off\n");
        for (text, details) in [
            ("on\n", true),
            ("  on  ", true),
            ("off\n", false),
            ("sim\n", false),
            ("", false),
        ] {
            fs::write(dir.join("details"), text).unwrap();
            assert_eq!(saved.details(), details, "{text:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shows_claude_beside_the_list_only_when_the_file_says_on() {
        let dir = scratch("claude");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert!(!saved.claude(), "nothing saved: hidden");
        saved.save_claude(false).unwrap();
        assert!(!saved.claude());
        let read = || fs::read_to_string(dir.join("claude")).unwrap();
        assert_eq!(read(), "off\n");
        saved.save_claude(true).unwrap();
        assert!(saved.claude());
        assert_eq!(read(), "on\n");
        for (text, claude) in [
            ("on\n", true),
            ("  on  ", true),
            ("off\n", false),
            ("sim\n", false),
            ("", false),
        ] {
            fs::write(dir.join("claude"), text).unwrap();
            assert_eq!(saved.claude(), claude, "{text:?}");
        }
        assert_eq!(
            Saved { dir: None }.save_claude(false),
            Err("sem $HOME para salvar o Claude Code ao lado da lista".into())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn updates_itself_unless_the_file_says_off() {
        let dir = scratch("autoupdate");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert!(saved.auto_update(), "nothing saved: on");
        saved.save_auto_update(false).unwrap();
        assert!(!saved.auto_update());
        assert_eq!(fs::read_to_string(dir.join("autoupdate")).unwrap(), "off\n");
        saved.save_auto_update(true).unwrap();
        assert!(saved.auto_update());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_agy_unless_the_file_says_off() {
        let dir = scratch("agy-off");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert!(saved.agy(), "nothing saved: on");
        saved.save_agy(false).unwrap();
        assert!(!saved.agy());
        assert_eq!(fs::read_to_string(dir.join("agy")).unwrap(), "off\n");
        saved.save_agy(true).unwrap();
        assert!(saved.agy());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_agents_groups_each_name_over_its_sessions() {
        let dir = scratch("agents-groups");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert!(saved.groups().is_empty(), "nothing saved: no group");
        let groups = vec![
            (
                "Release 4.2: RCB".to_string(),
                vec!["a1".into(), "b2".into()],
            ),
            ("BI".to_string(), vec!["c3".into()]),
        ];
        saved.save_groups(&groups).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("groups")).unwrap(),
            "Release 4.2: RCB\n  a1\n  b2\nBI\n  c3\n"
        );
        assert_eq!(saved.groups(), groups);
        // Written by hand: blank lines are let go, and a tab indents as the spaces do.
        fs::write(dir.join("groups"), "\nBI\n\tc3\n\n  d4\n").unwrap();
        assert_eq!(
            saved.groups(),
            [("BI".to_string(), vec!["c3".to_string(), "d4".into()])]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_agents_order_columns_and_filter() {
        use crate::ui::fleet::Column;
        let dir = scratch("agents-saved");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert_eq!(
            saved.columns(),
            crate::ui::fleet::columns(),
            "as deck comes"
        );
        assert!(saved.order().is_empty() && !saved.quiet());
        let mut columns = saved.columns();
        columns.swap(0, 2);
        columns[3].1 = false;
        saved.save_columns(&columns).unwrap();
        assert_eq!(saved.columns(), columns);
        // A column the file leaves out comes back at the end, the account at the start; one it
        // does not know is ignored.
        std::fs::write(dir.join("columns"), "-modelo,pasta,nada\n").unwrap();
        let read = saved.columns();
        assert_eq!(
            &read[..3],
            &[
                (Column::Account, true),
                (Column::Model, false),
                (Column::Folder, true)
            ]
        );
        assert_eq!(read.len(), Column::ALL.len());
        saved.save_order(&["b2".into(), "a1".into()]).unwrap();
        assert_eq!(saved.order(), ["b2", "a1"]);
        saved.save_quiet(true).unwrap();
        assert!(saved.quiet());
        // The new session's model and effort: opus and Claude Code's own until one is chosen.
        assert_eq!(saved.choice(), (0, 0));
        saved.save_choice(1, 5).unwrap();
        assert_eq!(saved.choice(), (1, 5));
        std::fs::write(dir.join("session"), "nada high\n").unwrap();
        assert_eq!(
            saved.choice(),
            (0, 3),
            "a model it does not know is the first"
        );
        // Its account: auto until one is chosen, and auto again.
        assert_eq!(saved.account(), None);
        saved.save_account(Some("2")).unwrap();
        assert_eq!(saved.account().as_deref(), Some("2"));
        saved.save_account(None).unwrap();
        assert_eq!(saved.account(), None);
        // The new agy session's model and effort are saved independently.
        assert_eq!(saved.agy_choice(), (0, 0));
        saved.save_agy_choice(2, 3).unwrap();
        assert_eq!(saved.agy_choice(), (2, 3));
        assert_eq!(saved.choice(), (0, 3), "claude choice untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deck_s_tabs_off_are_written_with_a_dash() {
        use crate::ui::Tab;
        let dir = scratch("tabs-off");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        assert_eq!(
            saved.tabs(),
            Tab::ALL.map(|tab| (tab, tab != Tab::Ttyd)).to_vec()
        );
        saved.save_tabs(&Tab::ALL.map(|tab| (tab, false))).unwrap();
        let written = saved.read("tabs").unwrap_or_default();
        for tab in Tab::ALL {
            let off = format!("-{}", tab.name());
            assert!(written.lines().any(|line| line == off), "{off}");
        }
        assert_eq!(saved.tabs(), Tab::ALL.map(|tab| (tab, false)).to_vec());
        // On, each one is written and read on.
        saved.save_tabs(&Tab::ALL.map(|tab| (tab, true))).unwrap();
        assert_eq!(saved.tabs(), Tab::ALL.map(|tab| (tab, true)).to_vec());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_agents_killed_the_last_first_and_each_once() {
        let saved = Saved {
            dir: Some(scratch("killed")),
        };
        assert!(saved.killed().is_empty());
        let dead = |at, session: &str| Dead {
            provider: Provider::Claude,
            at,
            name: format!("agente {session}"),
            session: session.into(),
            dir: "/home/ana/.claude".into(),
            cwd: "/home/ana/deck".into(),
            model: Some("claude-opus-5-5".into()),
            effort: None,
        };
        saved.bury(&dead(1, "a1")).unwrap();
        saved.bury(&dead(2, "b2")).unwrap();
        assert_eq!(saved.killed(), [dead(2, "b2"), dead(1, "a1")]);
        // Killed again after it came back: once, the last.
        saved.bury(&dead(3, "a1")).unwrap();
        assert_eq!(saved.killed(), [dead(3, "a1"), dead(2, "b2")]);
        saved.unbury("a1").unwrap();
        assert_eq!(saved.killed(), [dead(2, "b2")]);
        // A line it cannot read is left out, and only the last ones are kept.
        let file = saved.dir.as_ref().unwrap().join("killed");
        fs::write(
            &file,
            format!("oops\n{}", fs::read_to_string(&file).unwrap()),
        )
        .unwrap();
        assert_eq!(saved.killed(), [dead(2, "b2")]);
        for at in 0..60 {
            saved.bury(&dead(at, &format!("s{at}"))).unwrap();
        }
        let all = saved.killed();
        assert_eq!((all.len(), all[0].at, all[49].at), (KILLED, 59, 10));
        // An agy session round-trips with its provider kept, while legacy lines default to Claude.
        let agy_dead = Dead {
            provider: Provider::Agy,
            ..dead(99, "agy-uuid-1")
        };
        saved.bury(&agy_dead).unwrap();
        assert_eq!(saved.killed()[0], agy_dead);
        let _ = fs::remove_dir_all(saved.dir.unwrap());
    }

    #[test]
    fn says_why_it_cannot_save() {
        let homeless = Saved { dir: None };
        assert!(!homeless.claude());
        assert!(!homeless.details());
        assert_eq!(
            homeless.save_details(true),
            Err("sem $HOME para salvar o painel de detalhes".into())
        );
        // A file where the folder should be.
        let file = scratch("blocked");
        fs::write(&file, "").unwrap();
        let blocked = Saved {
            dir: Some(file.clone()),
        };
        let error = blocked.save_details(true).unwrap_err();
        let path = file.join("details");
        assert!(
            error.starts_with(&format!(
                "não salvei o painel de detalhes em {}: ",
                path.display()
            )),
            "{error}"
        );
        let _ = fs::remove_file(&file);
    }
}
