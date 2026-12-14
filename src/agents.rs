//! The sessions deck starts, stops and brings back in Claude Code, and identity-checked local process
//! control.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};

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
    if process.name().to_str() == Some("claude") || name == "claude" {
        return true;
    }
    name == "node"
        && process.cmd().get(1).is_some_and(|arg| {
            let script = Path::new(arg).file_name().and_then(|name| name.to_str());
            matches!(script, Some("claude" | "cli.js")) && arg.to_string_lossy().contains("claude")
        })
}

pub fn identity(system: &System, pid: u64) -> Option<Process> {
    let process = system.process(Pid::from_u32(u32::try_from(pid).ok()?))?;
    claude(process).then(|| Process::of(process))?
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// `claude rm`: the session, running or done, is killed and leaves `claude agents`, with its
    /// worktree.
    Remove {
        id: String,
        dir: PathBuf,
    },
    Process(Process),
}

impl Stop {
    pub fn run(&self) -> Result<String, String> {
        self.run_with("claude")
    }

    fn run_with(&self, claude: &str) -> Result<String, String> {
        match self {
            Self::Remove { id, dir } => session(claude, "rm", id, dir)
                .map(|()| format!("agente {id} removido do claude agents")),
            Self::Process(target) => stop_process(target),
        }
    }
}

/// A session the agents tab starts or brings back, in its own Claude Code account.
#[derive(Clone, Debug, PartialEq)]
pub enum Session {
    /// `claude --bg --model <model> <prompt>`, in the folder chosen: a new session.
    New {
        dir: PathBuf,
        cwd: PathBuf,
        model: String,
        /// `claude --effort`, when one was chosen.
        effort: Option<String>,
        prompt: String,
    },
    /// A session stopped at its account's limit, still waiting for you in `claude agents`:
    /// "continue" typed into a `claude attach` of it, as you would, once the limit turned. It goes
    /// on as the same session, with its conversation, model and effort. A `claude --bg --resume`
    /// would start another session beside it instead.
    Continue { id: String, dir: PathBuf },
    /// A session stopped: `claude respawn`, back in the background with its conversation.
    Respawn { id: String, dir: PathBuf },
    /// A session Ctrl+X killed, which `claude rm` took out of `claude agents` with its worktree
    /// but not its conversation: `claude --bg --resume <session>`, in the folder it ran in, or
    /// the nearest one left, brings it back under the same id, waiting for you to say what next.
    Recover {
        session: String,
        dir: PathBuf,
        cwd: PathBuf,
        model: Option<String>,
        effort: Option<String>,
    },
    /// A session renamed: Claude Code's own `/rename`, typed into a `claude attach` of it that
    /// leaves after. The session goes on, even while it works.
    Rename {
        id: String,
        dir: PathBuf,
        name: String,
    },
}

impl Session {
    pub fn run(&self) -> Result<String, String> {
        self.run_with("claude")
    }

    fn run_with(&self, claude: &str) -> Result<String, String> {
        match self {
            Self::New {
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
                        format!("CLAUDE_CONFIG_DIR={} ", crate::ui::tilde(&dir.to_string_lossy()))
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
                type_line(&mut attach, "continue");
                settle(&mut attach, Duration::from_secs(3), false);
                Ok(format!("{id} retomada com “continue”"))
            }
            Self::Recover {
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
            Self::Rename { id, dir, name } => {
                rename(claude, id, dir, name).map(|()| format!("agora se chama «{name}»"))
            }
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
    let mut attach = attached(claude, id, dir)?;
    type_rename(&mut attach, name);
    settle(&mut attach, Duration::from_secs(3), false);
    Ok(())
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
    settle(&mut attach, Duration::from_secs(8), true);
    if let Some(why) = attach.ended.take() {
        return Err(format!("claude attach {id}: {why}"));
    }
    Ok(attach)
}

/// Claude Code's `/rename <name>`, typed into its terminal.
pub fn type_rename(attach: &mut crate::embed::Embed, name: &str) {
    type_line(attach, &format!("/rename {name}"));
}

/// A line typed into Claude Code's prompt, and Enter.
fn type_line(attach: &mut crate::embed::Embed, line: &str) {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for c in line.chars() {
        attach.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    attach.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
}

/// Until the terminal has been quiet a moment after it drew something (with `prompt`, Claude
/// Code's prompt, `❯`), or `most` passed, or it closed.
fn settle(attach: &mut crate::embed::Embed, most: Duration, prompt: bool) {
    let start = Instant::now();
    let mut drawn = false;
    let mut quiet = Instant::now();
    while start.elapsed() < most && attach.ended.is_none() {
        if attach.pump() {
            drawn = !prompt || attach.screen().contents().contains('❯');
            quiet = Instant::now();
        } else if drawn && quiet.elapsed() >= Duration::from_millis(600) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A session's id as Claude Code writes it, never an option: letters, digits and dashes, a letter
/// or a digit first.
fn valid(id: &str) -> bool {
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
mod tests {
    use super::*;
    use crate::saved::tests::{executable, scratch};

    /// One POSIX shell word.
    fn quote(word: &str) -> String {
        format!("'{}'", word.replace('\'', "'\\''"))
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
            dir: dir.join("account"),
            cwd: dir.clone(),
            model: "opus".into(),
            effort: effort.map(str::to_string),
            prompt: "Faz o filtro".into(),
        };
        let claude = program.to_str().unwrap();
        assert!(new(Some("low")).run_with(claude).is_ok());
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            "--bg\n--model\nopus\n--effort\nlow\nFaz o filtro\n"
        );
        // Without an effort chosen, Claude Code's own.
        assert!(new(None).run_with(claude).is_ok());
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            "--bg\n--model\nopus\nFaz o filtro\n"
        );
        // A folder Claude Code does not trust yet: what to run there, in that account.
        executable(
            &program,
            "#!/bin/sh\necho 'Workspace not trusted. Run `claude` in /x once and accept the trust prompt, then retry.' >&2\nexit 1\n",
        );
        let refused = new(None).run_with(claude).unwrap_err();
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
        let output = dir.join("called");
        // A `claude attach` that draws its prompt and keeps the line it is given.
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$CLAUDE_CONFIG_DIR\" \"$@\" > {out}\nprintf '❯ '\n\
             read line\nprintf '%s\\n' \"$line\" >> {out}\nprintf 'working\\n'\nsleep 1\n",
            out = quote(output.to_str().unwrap())
        );
        executable(&program, &script);
        let continued = Session::Continue {
            id: "job-123".into(),
            dir: dir.join("account"),
        };
        assert_eq!(
            continued.run_with(program.to_str().unwrap()),
            Ok("job-123 retomada com “continue”".into())
        );
        let account = dir.join("account");
        let expected = format!("{}\nattach\njob-123\ncontinue\n", account.display());
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut called = String::new();
        while Instant::now() < deadline {
            called = std::fs::read_to_string(&output).unwrap_or_default();
            if called == expected {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // The session itself, attached: no `claude stop`, no `--resume` of another one.
        assert_eq!(called, expected);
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
            session: "1a2b3c4d-0000".into(),
            dir: dir.join("account"),
            cwd: dir.join("wt/gone"),
            model: Some("claude-opus-5-5".into()),
            effort: None,
        };
        assert_eq!(
            recover.run_with(program.to_str().unwrap()),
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
            remove.run_with(program.to_str().unwrap()),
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
            remove.run_with(program.to_str().unwrap()),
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
}
