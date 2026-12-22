//! The sessions deck starts, stops and brings back in Claude Code and Antigravity (`agy`), and
//! identity-checked local process control.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};

use crate::agy::Provider;

/// A PID alone is never enough to authorize stopping a process.
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub pid: u32,
    start: u64,
    exe: PathBuf,
}

impl Process {
    fn of(process: &sysinfo::Process) -> Option<Self> {
        Some(Self {
            pid: process.pid().as_u32(),
            start: process.start_time(),
            exe: process.exe()?.into(),
        })
    }
    fn matches(&self, process: &sysinfo::Process) -> bool {
        Self::of(process).as_ref() == Some(self)
    }
}

pub fn processes() -> System {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        // The processes alone: their threads, which sysinfo also lists, are most of the entries.
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_exe(UpdateKind::Always)
            .with_cmd(UpdateKind::Always),
    );
    system
}

/// Whether the process is Claude Code: native installations resolve the executable symlink to a
/// version number, and an npm one is node running Claude Code's script.
fn claude(process: &sysinfo::Process) -> bool {
    let Some(name) = process.exe().and_then(|exe| exe.file_name()?.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    let proc_name = process
        .name()
        .to_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if matches!(proc_name.as_str(), "claude" | "claude.exe")
        || matches!(lower.as_str(), "claude" | "claude.exe")
    {
        return true;
    }
    matches!(lower.as_str(), "node" | "node.exe")
        && process.cmd().get(1).is_some_and(|arg| {
            let script = Path::new(arg).file_name().and_then(|name| name.to_str());
            matches!(script, Some("claude" | "cli.js")) && arg.to_string_lossy().contains("claude")
        })
}

/// Whether the process is Antigravity CLI (`agy`).
fn agy(process: &sysinfo::Process) -> bool {
    let Some(name) = process.exe().and_then(|exe| exe.file_name()?.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    let proc_name = process
        .name()
        .to_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    matches!(proc_name.as_str(), "agy" | "agy.exe") || matches!(lower.as_str(), "agy" | "agy.exe")
}

pub fn identity(system: &System, pid: u64) -> Option<Process> {
    identity_for(system, pid, Provider::Claude)
}

pub fn identity_for(system: &System, pid: u64, provider: Provider) -> Option<Process> {
    let process = system.process(Pid::from_u32(u32::try_from(pid).ok()?))?;
    let matches = match provider {
        Provider::Claude => claude(process),
        Provider::Agy => agy(process),
    };
    matches.then(|| Process::of(process))?
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// `claude rm`: the session, running or done, is killed and leaves `claude agents`, with its
    /// worktree.
    Remove {
        id: String,
        dir: PathBuf,
    },
    /// Archives an `agy` conversation via `ConversationService/UpdateConversation` (recoverable
    /// with `X`), or cleans it with `agy conversations clean --yes <session>` when no daemon runs.
    AgyArchive {
        session: String,
        dir: PathBuf,
    },
    Process(Process),
}

impl Stop {
    pub fn run(&self) -> Result<String, String> {
        self.run_with("claude", "agy")
    }

    fn run_with(&self, claude: &str, agy: &str) -> Result<String, String> {
        match self {
            Self::Remove { id, dir } => session(claude, "rm", id, dir)
                .map(|()| format!("agente {id} removido do claude agents")),
            Self::AgyArchive { session, dir } => {
                let short: String = session.chars().take(8).collect();
                match crate::agy::archive_or_clean(agy, dir, session)? {
                    true => Ok(format!("conversa {short} arquivada no agy")),
                    false => Ok(format!("conversa {short} removida do agy")),
                }
            }
            Self::Process(target) => stop_process(target),
        }
    }
}

/// A session the agents tab starts or brings back, in its own Claude Code or `agy` account.
#[derive(Clone, Debug, PartialEq)]
pub enum Session {
    /// `claude --bg --model <model> <prompt>` or `agy -p <prompt> --model <model>`, in the folder
    /// chosen: a new session.
    New {
        provider: Provider,
        dir: PathBuf,
        cwd: PathBuf,
        model: String,
        /// `--effort`, when one was chosen.
        effort: Option<String>,
        prompt: String,
    },
    /// A session stopped at its account's limit, still waiting for you in `claude agents`:
    /// "continue" typed into a `claude attach` of it, as you would, once the limit turned. It goes
    /// on as the same session, with its conversation, model and effort. A `claude --bg --resume`
    /// would start another session beside it instead.
    Continue { id: String, dir: PathBuf },
    /// An `agy` conversation continued in background: `agy --conversation <session> -p continue`.
    AgyContinue {
        session: String,
        dir: PathBuf,
        cwd: PathBuf,
    },
    /// A session stopped: `claude respawn`, back in the background with its conversation.
    Respawn { id: String, dir: PathBuf },
    /// A session Ctrl+X killed: for Claude Code, `claude --bg --resume <session>`; for `agy`,
    /// unarchived via `UpdateConversation`.
    Recover {
        provider: Provider,
        session: String,
        dir: PathBuf,
        cwd: PathBuf,
        model: Option<String>,
        effort: Option<String>,
    },
    /// A session renamed: Claude Code's `/rename` typed into `claude attach`, or `agy`'s
    /// `UpdateConversation` (with annotation fallback).
    Rename {
        provider: Provider,
        id: String,
        dir: PathBuf,
        name: String,
    },
}

impl Session {
    pub fn run(&self) -> Result<String, String> {
        self.run_with("claude", "agy")
    }

    fn run_with(&self, claude: &str, agy: &str) -> Result<String, String> {
        match self {
            Self::New {
                provider: Provider::Agy,
                dir,
                cwd,
                model,
                effort,
                prompt,
            } => crate::agy::new_session(agy, dir, cwd, model, effort.as_deref(), prompt),
            Self::New {
                provider: Provider::Claude,
                dir,
                cwd,
                model,
                effort,
                prompt,
            } => {
                let mut args = vec!["--bg", "--model", model];
                if let Some(effort) = effort {
                    args.extend(["--effort", effort]);
                }
                args.push(prompt);
                let said = run(claude, &args, dir, Some(cwd)).map_err(|error| {
                    // Claude Code starts no session in a folder it does not trust yet, and asks
                    // for that trust only in a session of its own, in that account.
                    if !error.contains("Workspace not trusted") {
                        return error;
                    }
                    let account = if crate::is_default_dir(dir) {
                        String::new()
                    } else {
                        format!(
                            "CLAUDE_CONFIG_DIR={} ",
                            crate::ui::tilde(&dir.to_string_lossy())
                        )
                    };
                    format!(
                        "o Claude Code não confia nesta pasta ainda: rode `cd {} && {account}claude`, aceite e dê enter de novo",
                        crate::ui::tilde(&cwd.to_string_lossy())
                    )
                })?;
                let first = said.lines().map(str::trim).find(|line| !line.is_empty());
                Ok(first.map_or_else(
                    || "sessão começou".into(),
                    |line| format!("sessão nova: {line}"),
                ))
            }
            Self::Continue { id, dir } => {
                let mut attach = attached(claude, id, dir)?;
                type_line(&mut attach, "continue")?;
                Ok(format!("{id} retomada com “continue”"))
            }
            Self::AgyContinue { session, dir, cwd } => {
                crate::agy::continue_session(agy, dir, cwd, session)
            }
            Self::Recover {
                provider: Provider::Agy,
                session: whole,
                dir,
                ..
            } => {
                if !valid(whole) {
                    return Err("identificador de conversa inválido".into());
                }
                crate::agy::unarchive(dir, whole)?;
                let id: String = whole.chars().take(8).collect();
                Ok(format!("{id} de volta no agy"))
            }
            Self::Recover {
                provider: Provider::Claude,
                session: whole,
                dir,
                cwd,
                model,
                effort,
            } => {
                if !valid(whole) {
                    return Err("identificador de sessão inválido".into());
                }
                let cwd = cwd.ancestors().find(|at| at.is_dir()).unwrap_or(cwd);
                resume(claude, whole, dir, cwd, model, effort)?;
                let id: String = whole.chars().take(8).collect();
                Ok(format!("{id} de volta, em background"))
            }
            Self::Respawn { id, dir } => session(claude, "respawn", id, dir)
                .map(|()| format!("{id} de volta, em background")),
            Self::Rename {
                provider: Provider::Agy,
                id,
                dir,
                name,
            } => crate::agy::rename(dir, id, name).map(|()| format!("agora se chama «{name}»")),
            Self::Rename {
                provider: Provider::Claude,
                id,
                dir,
                name,
            } => rename(claude, id, dir, name).map(|()| format!("agora se chama «{name}»")),
        }
    }
}

/// `claude --bg --resume <session>`, with the model and the effort it ran with (without them,
/// Claude Code's own), waiting for you.
fn resume(
    claude: &str,
    whole: &str,
    dir: &Path,
    cwd: &Path,
    model: &Option<String>,
    effort: &Option<String>,
) -> Result<String, String> {
    let mut args = vec!["--bg", "--resume", whole];
    if let Some(model) = model {
        args.extend(["--model", model]);
    }
    if let Some(effort) = effort {
        args.extend(["--effort", effort]);
    }
    run(claude, &args, dir, Some(cwd))
}

/// `/rename <name>` typed into a `claude attach` of the session, in its account, as a person
/// would: once Claude Code drew its prompt, and the attach leaves once it took the name.
fn rename(claude: &str, id: &str, dir: &Path, name: &str) -> Result<(), String> {
    type_rename(&mut attached(claude, id, dir)?, name)
}

/// A `claude attach` of the session, in its account, once Claude Code drew its prompt.
fn attached(claude: &str, id: &str, dir: &Path) -> Result<crate::embed::Embed, String> {
    if !valid(id) {
        return Err("identificador de sessão inválido".into());
    }
    let mut command = portable_pty::CommandBuilder::new(claude);
    command.args(["attach", id]);
    if crate::is_default_dir(dir) {
        command.env_remove("CLAUDE_CONFIG_DIR");
    } else {
        command.env("CLAUDE_CONFIG_DIR", dir);
    }
    let mut attach = crate::embed::Embed::spawn(command, id, id, (30, 100))
        .map_err(|e| format!("claude attach: {e}"))?;
    settle(&mut attach, Duration::from_secs(8));
    if let Some(why) = attach.ended.take() {
        return Err(format!("claude attach {id}: {why}"));
    }
    Ok(attach)
}

/// Claude Code's `/rename <name>`, typed into its terminal.
pub fn type_rename(attach: &mut crate::embed::Embed, name: &str) -> Result<(), String> {
    type_line(attach, &format!("/rename {name}"))
}

/// A line typed into Claude Code's empty prompt, and Enter. With anything else on the screen,
/// not one letter: everything deck types into a session goes through here. It only worked once
/// the screen shows that Claude Code took the line; without that in `TAKEN`, the error says so,
/// and nothing is typed again: the line may still arrive.
fn type_line(attach: &mut crate::embed::Embed, line: &str) -> Result<(), String> {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    // What the program already wrote, so the screen read is its latest.
    attach.pump();
    if !at_prompt(attach.screen()) {
        return Err(format!(
            "não digitei nada em {}: a tela dela não mostra o prompt vazio",
            attach.name
        ));
    }
    let before = taken(attach.screen(), line);
    for c in line.chars() {
        attach.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    attach.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let start = Instant::now();
    while start.elapsed() < TAKEN && attach.ended.is_none() {
        attach.pump();
        if taken(attach.screen(), line) > before {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(format!(
        "digitei em {}, mas não consegui confirmar: confira a sessão",
        attach.name
    ))
}

/// How long Claude Code has to show that it took a line: it takes tens of milliseconds, and
/// more only on a machine that is stuck.
const TAKEN: Duration = Duration::from_secs(5);

/// How many times the screen shows that Claude Code took `line`, as 2.1.355 draws it. A line sent
/// goes to the conversation after `❯` and a space (in the input box the space is a no-break one,
/// so what is still there does not count). A `/rename` to a session at work does not go there:
/// what shows, at work or not, is the name at the end of the rule above the input box, cut with
/// `…` when it does not fit.
fn taken(screen: &vt100::Screen, line: &str) -> usize {
    let name = line.strip_prefix("/rename ");
    screen
        .rows(0, screen.size().1)
        .filter(|row| {
            let row = row.trim_end();
            let Some(name) = name else {
                return row.strip_prefix("❯ ") == Some(line);
            };
            row.strip_suffix(" ─").is_some_and(|rule| {
                let shown = rule.trim_start_matches(['─', ' ']);
                shown == name
                    || shown
                        .strip_suffix('…')
                        .is_some_and(|start| name.starts_with(start))
            })
        })
        .count()
}

/// Whether the terminal waits at Claude Code's empty prompt: the cursor two columns into a line
/// that starts with `❯`, between the two rules of the input box (the one above may carry the
/// session's name, and then only ends as a rule). A menu also marks its choice with `❯`, but
/// indented, and there one digit picks an option, with no Enter. The prompt is what is looked
/// for, not the menus: a screen deck does not know is not typed into.
fn at_prompt(screen: &vt100::Screen) -> bool {
    let (row, col) = screen.cursor_position();
    let lines: Vec<String> = screen.rows(0, screen.size().1).collect();
    let line = |at: usize| lines.get(at).map_or("", |line| line.trim_end());
    let row = usize::from(row);
    col == 2
        && row > 0
        && line(row).starts_with('❯')
        && line(row - 1).ends_with('─')
        && line(row + 1).starts_with('─')
}

/// Until the terminal has been quiet a moment after it drew Claude Code's prompt, `❯`, or `most`
/// passed, or it closed.
fn settle(attach: &mut crate::embed::Embed, most: Duration) {
    let start = Instant::now();
    let mut drawn = false;
    let mut quiet = Instant::now();
    while start.elapsed() < most && attach.ended.is_none() {
        if attach.pump() {
            drawn = attach.screen().contents().contains('❯');
            quiet = Instant::now();
        } else if drawn && quiet.elapsed() >= Duration::from_millis(600) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A session's id as Claude Code writes it, never an option: letters, digits and dashes, a letter
/// or a digit first.
pub(crate) fn valid(id: &str) -> bool {
    id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// `claude <verb> <id>` in the session's Claude Code account, given 15 s. What Claude Code says
/// when it refuses, as `claude rm` does for a worktree with commits not pushed, comes back.
fn session(claude: &str, verb: &str, id: &str, dir: &Path) -> Result<(), String> {
    if !valid(id) {
        return Err("identificador de sessão inválido".into());
    }
    run(claude, &[verb, id], dir, None).map(|_| ())
}

/// `claude <args>` in the Claude Code account of `dir`, in `cwd` when given, given 15 s: what it
/// printed, or what it said when it failed. The error names only the first argument and the
/// second, never a prompt.
pub(crate) fn run(
    claude: &str,
    args: &[&str],
    dir: &Path,
    cwd: Option<&Path>,
) -> Result<String, String> {
    let what = args.iter().take(2).copied().collect::<Vec<_>>().join(" ");
    let mut cmd = Command::new(claude);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    if crate::is_default_dir(dir) {
        cmd.env_remove("CLAUDE_CONFIG_DIR");
    } else {
        cmd.env("CLAUDE_CONFIG_DIR", dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("claude {what}: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "claude {what} não respondeu em 15 s; confira a sessão"
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // A few lines at most: they fit in the pipe while the child runs.
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
    }
    if status.success() {
        return Ok(out);
    }
    let mut said = String::new();
    if let Some(mut err) = child.stderr.take() {
        let _ = std::io::Read::read_to_string(&mut err, &mut said);
    }
    said.push_str(&out);
    let said = said.lines().map(str::trim).find(|line| !line.is_empty());
    Err(match said {
        Some(said) => format!("claude {what}: {said}"),
        None => format!("claude {what} saiu com {status}"),
    })
}

fn stop_process(target: &Process) -> Result<String, String> {
    let mut system = processes();
    let pid = Pid::from_u32(target.pid);
    // Never stop deck or the process/terminal that owns it.
    let mut ancestor = Some(Pid::from_u32(std::process::id()));
    while let Some(at) = ancestor {
        if at == pid {
            return Err("não posso parar o deck nem o processo que o abriu".into());
        }
        ancestor = system.process(at).and_then(|p| p.parent());
    }
    let Some(process) = system.process(pid).filter(|p| target.matches(p)) else {
        return Err("o agente já saiu ou o PID agora pertence a outro processo".into());
    };
    if process.kill_with(Signal::Term) != Some(true) {
        return Err("não foi possível pedir que o agente pare".into());
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
        );
        let Some(process) = system.process(pid).filter(|p| target.matches(p)) else {
            break;
        };
        if process.status() == sysinfo::ProcessStatus::Zombie {
            break;
        }
        if Instant::now() >= deadline {
            if !process.kill() {
                return Err("o agente não aceitou o encerramento".into());
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(format!("agente local (PID {}) parado", target.pid))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::saved::tests::executable;
    use crate::saved::tests::scratch;

    /// One POSIX shell word.
    #[cfg(unix)]
    fn quote(word: &str) -> String {
        format!("'{}'", word.replace('\'', "'\\''"))
    }

    /// Screens as Claude Code 2.1.355 draws them, each ending where it leaves the cursor: the
    /// prompt of a session stopped at its limit, and the menus, which mark their choice with `❯`
    /// too.
    pub(crate) const PROMPT: &str = "❯ diga oi\r\n  ⎿  You've hit your 5-hour limit · resets 11:40am\r\n\r\n\
         ────────────────\r\n❯\u{a0}\r\n────────────────\r\n  ⏵⏵ auto mode on\x1b[5;3H";
    pub(crate) const PERMISSION: &str = "────────────────\r\n Bash command\r\n\r\n Do you want to proceed?\r\n \
         ❯ 1. Yes\r\n   4. No\r\n\r\n tab to amend · esc to cancel\r\n──────── nota ─\x1b[5;2H";
    /// The limit's own menu leaves the cursor in the column the prompt has it.
    const LIMIT: &str = "▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔\r\n  What do you want to do?\r\n\r\n  ❯ 1. Stop and wait for limit \
         to reset\r\n    2. Don’t continue automatically\r\n\r\n  enter to confirm · esc to cancel\x1b[4;3H";

    /// A `claude` whose `attach` draws `screen` and keeps in `typed` every byte it is given, as
    /// it comes.
    #[cfg(unix)]
    pub(crate) fn showing(program: &Path, screen: &str, typed: &Path) {
        let drawn = program.with_extension("screen");
        std::fs::write(&drawn, screen).unwrap();
        let script = format!(
            "#!/bin/sh\nstty raw -echo\n: > {typed}\ncat {drawn}\nexec cat >> {typed}\n",
            typed = quote(typed.to_str().unwrap()),
            drawn = quote(drawn.to_str().unwrap()),
        );
        executable(program, &script);
    }

    /// A `claude` as `showing`'s that reads the `line` it is typed, and its Enter, and only then
    /// draws `then`, as Claude Code does once it takes it.
    #[cfg(unix)]
    pub(crate) fn taking(program: &Path, screen: &str, typed: &Path, line: &str, then: &str) {
        showing(program, screen, typed);
        let drawn = program.with_extension("then");
        std::fs::write(&drawn, then).unwrap();
        let script = std::fs::read_to_string(program).unwrap().replace(
            "exec cat",
            &format!(
                "head -c {} >> {}\ncat {}\nexec cat",
                line.len() + 1,
                quote(typed.to_str().unwrap()),
                quote(drawn.to_str().unwrap()),
            ),
        );
        executable(program, &script);
    }

    /// What `typed` holds once it is `wanted`, or after 5 s.
    #[cfg(unix)]
    pub(crate) fn typed_into(typed: &Path, wanted: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let text = std::fs::read_to_string(typed).unwrap_or_default();
            if text == wanted || Instant::now() >= deadline {
                return text;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn only_claude_codes_empty_prompt_is_typed_into() {
        let shows = |screen: &str| {
            let mut parser = vt100::Parser::new(30, 100, 0);
            parser.process(screen.as_bytes());
            at_prompt(parser.screen())
        };
        assert!(shows(PROMPT));
        // A long name takes the whole of the rule above, but for its end.
        assert!(shows("abcdefghij… ─\r\n❯\u{a0}\r\n────\x1b[2;3H"));
        let question = "────\r\n  Qual banco?\r\n  ❯ 1. Postgres\r\n    2. SQLite\x1b[3;3H";
        let trust = " Yes, or no?\r\n\r\n ❯ No, exit\r\n   Yes, I trust this folder\x1b[3;2H";
        // Something written and not sent: Enter would send it along.
        let draft = "────\r\n❯\u{a0}rascunho\r\n────\x1b[2;11H";
        let shell = "────\r\n!\u{a0}\r\n────\x1b[2;3H";
        // A message sent before, where a menu left the cursor: no input box around it.
        let history = "\r\n❯ diga oi\r\n\r\n\x1b[2;3H";
        for screen in [
            PERMISSION, LIMIT, question, trust, draft, shell, history, "",
        ] {
            assert!(!shows(screen), "{screen:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_session_showing_a_menu_is_typed_nothing() {
        let dir = scratch("menu-command");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("claude");
        let typed = dir.join("typed");
        let continued = Session::Continue {
            id: "job-123".into(),
            dir: dir.join("account"),
        };
        // A digit of the name would pick an option of the menu.
        let renamed = Session::Rename {
            provider: Provider::Claude,
            id: "job-123".into(),
            dir: dir.join("account"),
            name: "fatura 1".into(),
        };
        for screen in [PERMISSION, LIMIT] {
            showing(&program, screen, &typed);
            for session in [&continued, &renamed] {
                assert_eq!(
                    session.run_with(program.to_str().unwrap(), "agy"),
                    Err(
                        "não digitei nada em job-123: a tela dela não mostra o prompt vazio".into()
                    ),
                    "{session:?}"
                );
                assert_eq!(std::fs::read_to_string(&typed).unwrap(), "", "{session:?}");
            }
        }
        // At the prompt, the name is typed, and shows at the end of the rule above it.
        taking(
            &program,
            PROMPT,
            &typed,
            "/rename fatura 1",
            "\x1b[4;1H──────── fatura 1 ─\x1b[5;3H",
        );
        assert_eq!(
            renamed.run_with(program.to_str().unwrap(), "agy"),
            Ok("agora se chama «fatura 1»".into())
        );
        assert_eq!(
            typed_into(&typed, "/rename fatura 1\r"),
            "/rename fatura 1\r"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn claude_code_took_a_line_once_the_screen_shows_it_sent_or_the_new_name() {
        let shows = |screen: &str, line: &str| {
            let mut parser = vt100::Parser::new(30, 100, 0);
            parser.process(screen.as_bytes());
            taken(parser.screen(), line)
        };
        assert_eq!(shows("❯ continue   \r\n", "continue"), 1);
        // Still in the input box, where a long line stays when its Enter became a new line.
        assert_eq!(shows("────\r\n❯\u{a0}continue\r\n────", "continue"), 0);
        assert_eq!(shows("❯ continue o relatório", "continue"), 0);
        // The name in the rule, whole or cut by a narrow terminal, as at work.
        let rename = "/rename nome que não cabe";
        assert_eq!(shows("──── nome que não cabe ─", rename), 1);
        assert_eq!(shows(" nome que não ca… ─", rename), 1);
        for other in [
            "──── outro nome ─",
            " nome que nã0… ─",
            "────────",
            "❯ /rename nome que não cabe",
        ] {
            assert_eq!(shows(other, rename), 0, "{other}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_line_claude_code_did_not_show_taking_is_not_said_to_have_worked() {
        let dir = scratch("stuck-command");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("claude");
        // Stuck after its prompt: it redraws on its own, and reads only too late. The "continue"
        // on the screen is from before.
        let drawn = dir.join("screen");
        std::fs::write(
            &drawn,
            "❯ continue\r\n\r\n──── nota ─\r\n❯\u{a0}\r\n────────\x1b[4;3H",
        )
        .unwrap();
        executable(
            &program,
            &format!(
                "#!/bin/sh\nstty raw -echo\ncat {}\nsleep 1\nprintf '\\033[6;1H12:00\\033[4;3H'\nsleep 30\n",
                quote(drawn.to_str().unwrap())
            ),
        );
        let sessions = [
            Session::Continue {
                id: "job-123".into(),
                dir: dir.join("account"),
            },
            Session::Rename {
                provider: Provider::Claude,
                id: "job-123".into(),
                dir: dir.join("account"),
                name: "fatura 1".into(),
            },
        ];
        // At once: each waits for as long as deck does.
        std::thread::scope(|scope| {
            for session in &sessions {
                let claude = program.to_str().unwrap();
                scope.spawn(move || {
                    assert_eq!(
                        session.run_with(claude, "agy"),
                        Err(
                            "digitei em job-123, mas não consegui confirmar: confira a sessão"
                                .into()
                        ),
                        "{session:?}"
                    );
                });
            }
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_processes_leave_their_threads_out() {
        // This test's own threads, at least, are there to be left out.
        let _thread = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(500)));
        let system = processes();
        assert!(system.process(Pid::from_u32(std::process::id())).is_some());
        assert!(
            system
                .processes()
                .values()
                .all(|process| process.thread_kind() != Some(sysinfo::ThreadKind::Userland))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_new_session_runs_claude_bg_with_the_model_and_the_effort_chosen() {
        let dir = scratch("new-command");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("claude");
        let output = dir.join("called");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\necho 'backgrounded · 1a2b3c4d'\n",
            quote(output.to_str().unwrap())
        );
        executable(&program, &script);
        let new = |effort: Option<&str>| Session::New {
            provider: Provider::Claude,
            dir: dir.join("account"),
            cwd: dir.clone(),
            model: "opus".into(),
            effort: effort.map(str::to_string),
            prompt: "Faz o filtro".into(),
        };
        let claude = program.to_str().unwrap();
        assert!(new(Some("low")).run_with(claude, "agy").is_ok());
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            "--bg\n--model\nopus\n--effort\nlow\nFaz o filtro\n"
        );
        // Without an effort chosen, Claude Code's own.
        assert!(new(None).run_with(claude, "agy").is_ok());
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            "--bg\n--model\nopus\nFaz o filtro\n"
        );
        // A folder Claude Code does not trust yet: what to run there, in that account.
        executable(
            &program,
            "#!/bin/sh\necho 'Workspace not trusted. Run `claude` in /x once and accept the trust prompt, then retry.' >&2\nexit 1\n",
        );
        let refused = new(None).run_with(claude, "agy").unwrap_err();
        let account = dir.join("account");
        assert!(
            refused.contains("não confia nesta pasta")
                && refused.contains(&format!(
                    "`cd {} && CLAUDE_CONFIG_DIR={} claude`",
                    crate::ui::tilde(&dir.to_string_lossy()),
                    crate::ui::tilde(&account.to_string_lossy())
                )),
            "{refused}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_session_at_its_limit_continues_as_itself_with_continue_typed_into_its_attach() {
        let dir = scratch("continue-command");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("claude");
        let typed = dir.join("typed");
        // The line sent goes to the conversation.
        taking(
            &program,
            PROMPT,
            &typed,
            "continue",
            "\x1b[3;1H❯ continue\x1b[5;3H",
        );
        let called = dir.join("called");
        // Before drawing it, what it was asked and in which account.
        let script = std::fs::read_to_string(&program).unwrap().replacen(
            "\n",
            &format!(
                "\nprintf '%s\\n' \"$CLAUDE_CONFIG_DIR\" \"$@\" > {}\n",
                quote(called.to_str().unwrap())
            ),
            1,
        );
        executable(&program, &script);
        let continued = Session::Continue {
            id: "job-123".into(),
            dir: dir.join("account"),
        };
        assert_eq!(
            continued.run_with(program.to_str().unwrap(), "agy"),
            Ok("job-123 retomada com “continue”".into())
        );
        assert_eq!(typed_into(&typed, "continue\r"), "continue\r");
        // The session itself, attached: no `claude stop`, no `--resume` of another one.
        assert_eq!(
            std::fs::read_to_string(&called).unwrap(),
            format!("{}\nattach\njob-123\n", dir.join("account").display())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_session_killed_comes_back_under_its_id_in_the_nearest_folder_left_without_a_prompt() {
        let dir = scratch("recover-command");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("claude");
        let output = dir.join("called");
        let script = format!(
            "#!/bin/sh\npwd > {out}\nprintf '%s\\n' \"$@\" >> {out}\n",
            out = quote(output.to_str().unwrap())
        );
        executable(&program, &script);
        // `claude rm` took the worktree it ran in.
        let recover = Session::Recover {
            provider: Provider::Claude,
            session: "1a2b3c4d-0000".into(),
            dir: dir.join("account"),
            cwd: dir.join("wt/gone"),
            model: Some("claude-opus-5-5".into()),
            effort: None,
        };
        assert_eq!(
            recover.run_with(program.to_str().unwrap(), "agy"),
            Ok("1a2b3c4d de volta, em background".into())
        );
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            format!(
                "{}\n--bg\n--resume\n1a2b3c4d-0000\n--model\nclaude-opus-5-5\n",
                dir.canonicalize().unwrap().display()
            )
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn removing_runs_claude_rm_in_the_account_and_says_why_claude_refused() {
        let dir = scratch("remove-command");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("claude");
        let output = dir.join("called");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$CLAUDE_CONFIG_DIR\" \"$@\" > {}\n",
            quote(output.to_str().unwrap())
        );
        executable(&program, &script);
        let remove = Stop::Remove {
            id: "job-123".into(),
            dir: dir.join("account"),
        };
        assert_eq!(
            remove.run_with(program.to_str().unwrap(), "agy"),
            Ok("agente job-123 removido do claude agents".into())
        );
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            format!("{}\nrm\njob-123\n", dir.join("account").display())
        );
        // Claude Code keeps a worktree with commits not pushed, and says so.
        executable(
            &program,
            "#!/bin/sh\necho\necho 'job-123 has unpushed commits' >&2\nexit 1\n",
        );
        assert_eq!(
            remove.run_with(program.to_str().unwrap(), "agy"),
            Err("claude rm job-123: job-123 has unpushed commits".into())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn stopping_checks_identity_and_leaves_other_processes_alone() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let mut bystander = Command::new("sleep").arg("30").spawn().unwrap();
        let system = processes();
        let target = Process::of(system.process(Pid::from_u32(child.id())).unwrap()).unwrap();
        let mut stale = target.clone();
        stale.start += 1;
        assert!(stop_process(&stale).is_err());
        assert!(child.try_wait().unwrap().is_none());
        assert!(stop_process(&target).is_ok());
        child.wait().unwrap();
        assert!(bystander.try_wait().unwrap().is_none());
        bystander.kill().unwrap();
        bystander.wait().unwrap();
        let own = Process::of(system.process(Pid::from_u32(std::process::id())).unwrap()).unwrap();
        assert!(stop_process(&own).is_err());
    }

    #[test]
    fn agy_rename_archive_and_recover_talk_to_live_daemon_and_fall_back_to_annotations() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let dir = scratch("agy-actions");
        std::fs::create_dir_all(dir.join("daemon")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut bodies = Vec::new();
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).unwrap();
                bodies.push(String::from_utf8_lossy(&buf[..n]).into_owned());
                let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}";
                let _ = sock.write_all(resp.as_bytes());
            }
            bodies
        });
        let agy = crate::agy::tests::StandIn::start(&dir);
        std::fs::write(
            dir.join("daemon").join(format!("cli_{port}.json")),
            serde_json::json!({
                "pid": agy.pid(),
                "httpPort": port,
                "csrfToken": "tok-act"
            })
            .to_string(),
        )
        .unwrap();

        let id = "11111111-2222-3333-4444-555555555555";
        let renamed = Session::Rename {
            provider: Provider::Agy,
            id: id.into(),
            dir: dir.clone(),
            name: "Novo nome".into(),
        };
        assert_eq!(
            renamed.run_with("claude", "agy"),
            Ok("agora se chama «Novo nome»".into())
        );

        let archived = Stop::AgyArchive {
            session: id.into(),
            dir: dir.clone(),
        };
        assert_eq!(
            archived.run_with("claude", "agy"),
            Ok("conversa 11111111 arquivada no agy".into())
        );

        let recovered = Session::Recover {
            provider: Provider::Agy,
            session: id.into(),
            dir: dir.clone(),
            cwd: dir.clone(),
            model: None,
            effort: None,
        };
        assert_eq!(
            recovered.run_with("claude", "agy"),
            Ok("11111111 de volta no agy".into())
        );

        let calls = server.join().unwrap();
        assert!(calls[0].contains("\"title\":\"Novo nome\""), "{}", calls[0]);
        assert!(calls[1].contains("\"archived\":true"), "{}", calls[1]);
        assert!(calls[2].contains("\"archived\":false"), "{}", calls[2]);

        // Without a daemon, rename falls back to annotations/<id>.pbtxt.
        let offline = scratch("agy-offline-rename");
        std::fs::create_dir_all(&offline).unwrap();
        let renamed = Session::Rename {
            provider: Provider::Agy,
            id: id.into(),
            dir: offline.clone(),
            name: "Sem daemon".into(),
        };
        assert!(renamed.run_with("claude", "agy").is_ok());
        assert_eq!(
            crate::agy::read_annotation(&offline.join("annotations").join(format!("{id}.pbtxt")))
                .title
                .as_deref(),
            Some("Sem daemon")
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&offline);
    }

    #[cfg(unix)]
    #[test]
    fn agy_new_session_and_continue_invoke_agy_with_model_effort_and_conversation() {
        let dir = scratch("agy-cli-run");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("agy");
        let output = dir.join("called");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\n",
            quote(output.to_str().unwrap())
        );
        executable(&program, &script);
        let agy = program.to_str().unwrap();

        let new = Session::New {
            provider: Provider::Agy,
            dir: dir.join("account"),
            cwd: dir.clone(),
            model: "gemini-4-neon".into(),
            effort: Some("xhigh".into()),
            prompt: "Faz o PR".into(),
        };
        // `agy` goes on in the background: its file may be written after `run_with` returns.
        assert!(new.run_with("claude", agy).is_ok());
        let wanted = "-p\nFaz o PR\n--model\ngemini-4-neon\n--effort\nxhigh\n";
        assert_eq!(typed_into(&output, wanted), wanted);

        let cont = Session::AgyContinue {
            session: "11111111-2222-3333-4444-555555555555".into(),
            dir: dir.join("account"),
            cwd: dir.clone(),
        };
        assert!(cont.run_with("claude", agy).is_ok());
        let wanted = "--conversation\n11111111-2222-3333-4444-555555555555\n-p\ncontinue\n";
        assert_eq!(typed_into(&output, wanted), wanted);

        // When the shared cli-server is reachable, deck prepends `--server` so active turns
        // survive closing or restarting deck.
        let shared = dir.join("shared-account");
        std::fs::create_dir_all(shared.join("daemon")).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::fs::write(
            shared.join("daemon").join("cli-server.json"),
            serde_json::json!({
                "pid": std::process::id(),
                "port": port,
                "csrfToken": "tok-shared"
            })
            .to_string(),
        )
        .unwrap();

        let new_shared = Session::New {
            provider: Provider::Agy,
            dir: shared.clone(),
            cwd: dir.clone(),
            model: "gemini-4-neon".into(),
            effort: None,
            prompt: "Oi".into(),
        };
        assert!(new_shared.run_with("claude", agy).is_ok());
        let wanted = "--server\n-p\nOi\n--model\ngemini-4-neon\n";
        assert_eq!(typed_into(&output, wanted), wanted);
        drop(listener);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
