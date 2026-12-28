//! Reads what runs on this computer: Claude Code sessions and background jobs (`<claude
//! dir>/sessions`, `<claude dir>/jobs`), Antigravity (`agy` / Gemini) conversations
//! (`<agy dir>/daemon`, `<agy dir>/conversations`, `<agy dir>/brain`), and, in their transcripts,
//! the pull requests each worked on.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::agy::Provider;
use crate::moves::github_name;

/// A shell left running for longer than this, its session's turn over, is worth a look.
const LONG_SHELL: u64 = 30 * 60;

/// Most urgent first: the order in which a row picks the agent it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Activity {
    Waiting,
    Working,
    /// Its turn over, with a shell it left running for longer than `LONG_SHELL`.
    LongShell,
    /// Its turn over, with a shell it left running in background.
    Shell,
    Idle,
    Gone,
}

#[derive(Clone, Debug)]
pub struct Agent {
    /// Which CLI owns this session: Claude Code or Antigravity (`agy`).
    pub provider: Provider,
    /// What `claude attach` takes (the job id of a Claude background session), or the
    /// conversation UUID of an `agy` session.
    pub id: String,
    pub name: String,
    pub claude_dir: PathBuf,
    pub cwd: PathBuf,
    pub background: bool,
    /// Verified local process, for stopping interactive sessions without trusting a stale PID.
    pub process: Option<crate::agents::Process>,
    pub activity: Activity,
    pub detail: Option<String>,
    pub needs: Option<String>,
    /// The pull requests it worked on, in the order it first did: the ones gh wrote to for it and
    /// the ones of the branches it pushed. One it only read or mentioned is not here.
    pub prs: Vec<String>,
    pub updated: u64,
    /// When it started, which keeps the fleet's order while what it does changes.
    pub started: u64,
    /// Whether the fleet shows it: what its account's `claude agents` lists, every background
    /// session, running, done or failed, and the interactive sessions open.
    pub listed: bool,
    /// The model the session runs, as its last turn says: `claude-opus-5-5`. Before a turn, what
    /// `claude --bg --model` took: `opus`.
    pub model: Option<String>,
    /// The effort it runs at, as its last turn says, or `claude --bg --effort` before one: `high`.
    pub effort: Option<String>,
    /// How many tokens it has spent, as its job counts them: what its process wrote, its
    /// subagents' answers too.
    pub tokens: Option<u64>,
    /// Of those, how many its subagents wrote, as their transcripts say.
    pub subagents: u64,
    /// Stopped at its account's limit: when the limit turns, in Unix seconds, or 0 when the
    /// transcript does not say.
    pub limited: Option<u64>,
    /// The whole session id, which `claude --bg --resume` takes.
    pub session: String,
    transcript: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Snapshot {
    pub now: u64,
    /// Every session the fleet shows, of every account.
    pub sessions: Vec<Agent>,
    /// Each pull request's state, by its link, as Claude Code last saw it (`OPEN`, `DRAFT`,
    /// `MERGED`, `CLOSED`), from every account's `gh-pr-status-cache.json`; `APPROVED` for one
    /// open and approved, `FAILING` for one open or a draft whose CI failed, `RUNNING` for one whose
    /// CI still runs.
    pub prs: HashMap<String, String>,
}

impl Agent {
    /// Whether the stop key reaches it: a background session of Claude Code, running or exited,
    /// leaves `claude agents`; any other agent, while its process runs.
    pub fn killable(&self) -> bool {
        self.background || self.activity != Activity::Gone && self.process.is_some()
    }

    /// Whether the leme app opened it: a job of its own, `leme · …`, or a conversation of its,
    /// which runs in a folder of its data. `leme: …` is yours, an agent on leme's code.
    pub fn of_leme(&self) -> bool {
        self.name.starts_with("leme · ")
            || leme_data().is_some_and(|data| self.cwd.starts_with(data))
    }
}

/// The leme app's data folder: `$XDG_DATA_HOME/leme`, or `~/.local/share/leme`.
pub fn leme_data() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| crate::agy::home_dir().map(|home| home.join(".local/share")))?;
    Some(base.join("leme"))
}

#[cfg(test)]
impl Agent {
    /// A background agent made up for tests, with nothing read from the disk.
    pub fn made_up(id: &str, name: &str, activity: Activity) -> Self {
        Self {
            provider: Provider::Claude,
            id: id.into(),
            name: name.into(),
            claude_dir: PathBuf::from("/home/ana/.claude"),
            cwd: PathBuf::from("/home/ana/app"),
            background: true,
            process: None,
            activity,
            detail: None,
            needs: None,
            prs: Vec::new(),
            updated: 0,
            started: 0,
            listed: true,
            model: None,
            effort: None,
            tokens: None,
            subagents: 0,
            limited: None,
            session: format!("{id}-0000"),
            transcript: None,
        }
    }
}

/// What a job's `claude --bg` took after `flag`: its `--model` or its `--effort`.
fn respawn_flag(job: &Value, flag: &str) -> Option<String> {
    let flags = job["respawnFlags"].as_array()?;
    let at = flags.iter().position(|other| other == flag)?;
    flags.get(at + 1)?.as_str().map(str::to_string)
}

pub struct Scanner {
    sources: Vec<(PathBuf, Provider)>,
    tails: HashMap<PathBuf, Tail>,
    agy_tails: HashMap<PathBuf, crate::agy::TranscriptTail>,
    agy_turns: HashMap<PathBuf, (u64, crate::agy::AgyTurn)>,
    agy_histories: HashMap<PathBuf, crate::agy::HistoryCache>,
    agy_parents: HashMap<PathBuf, Option<String>>,
    transcripts: HashMap<String, Option<PathBuf>>,
    /// Each transcript's length when last read, and its last turn then.
    turns: HashMap<PathBuf, (u64, Turn)>,
    /// What each subagent's transcript says it wrote.
    spent: HashMap<PathBuf, Spent>,
    /// Asks GitHub the pull requests of the branches the sessions pushed; none in a test, where
    /// only what gh wrote to counts.
    pub heads: Option<crate::moves::Heads>,
}

impl Scanner {
    #[cfg(test)]
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self::with_sources(
            dirs.into_iter()
                .map(|dir| (dir, Provider::Claude))
                .collect(),
        )
    }

    pub fn with_sources(sources: Vec<(PathBuf, Provider)>) -> Self {
        Self {
            sources,
            tails: HashMap::new(),
            agy_tails: HashMap::new(),
            agy_turns: HashMap::new(),
            agy_histories: HashMap::new(),
            agy_parents: HashMap::new(),
            transcripts: HashMap::new(),
            turns: HashMap::new(),
            spent: HashMap::new(),
            heads: None,
        }
    }

    /// Every session the agents tab shows, of every account, with the pull requests each worked
    /// on, and each pull request's state.
    pub fn scan(&mut self) -> Snapshot {
        let now = now();
        let system = crate::agents::processes();
        let mut sessions = Vec::new();
        for (dir, provider) in self.sources.clone() {
            match provider {
                Provider::Claude => sessions.extend(self.read_agents(&dir, &system, true)),
                Provider::Agy => sessions.extend(self.read_agy(&dir, &system, true, now)),
            }
        }
        // The fleet shows every session its account lists.
        sessions.retain(|agent| agent.listed);
        for agent in &sessions {
            let Some(path) = agent.transcript.clone() else {
                continue;
            };
            match agent.provider {
                Provider::Claude => self.tails.entry(path.clone()).or_default().read(&path),
                Provider::Agy => self.agy_tails.entry(path.clone()).or_default().read(&path),
            }
        }
        // The pull requests each worked on, said by its transcript, not by Claude Code: it links a
        // session to the PR of the branch of the folder the session opened in, whichever branch
        // the push went to, and to one PR at a time.
        let pushes: Vec<(String, String, u64)> = sessions
            .iter()
            .flat_map(|agent| {
                let Some(path) = agent.transcript.as_ref() else {
                    return Vec::new();
                };
                match agent.provider {
                    Provider::Claude => self
                        .tails
                        .get(path)
                        .map(|tail| tail.pushes.clone())
                        .unwrap_or_default(),
                    Provider::Agy => self
                        .agy_tails
                        .get(path)
                        .map(|tail| tail.pushes.clone())
                        .unwrap_or_default(),
                }
            })
            .collect();
        if let Some(heads) = &mut self.heads {
            heads.update(&pushes, now);
        }
        for agent in &mut sessions {
            let Some(path) = agent.transcript.as_ref() else {
                continue;
            };
            match agent.provider {
                Provider::Claude => {
                    if let Some(tail) = self.tails.get(path) {
                        agent.prs = tail.worked(self.heads.as_ref());
                    }
                }
                Provider::Agy => {
                    if let Some(tail) = self.agy_tails.get(path) {
                        agent.prs = tail.worked(self.heads.as_ref());
                        let total = tail.output_tokens.saturating_add(agent.subagents);
                        if total > 0 {
                            agent.tokens = Some(total);
                        }
                    }
                }
            }
        }
        let mut prs = HashMap::new();
        for (dir, provider) in &self.sources {
            if *provider != Provider::Claude {
                continue;
            }
            let Some(Value::Object(cache)) = read_json(&dir.join("gh-pr-status-cache.json")) else {
                continue;
            };
            for (link, status) in cache {
                let Some(state) = status["state"].as_str() else {
                    continue;
                };
                // Its CI failing tells more than its CI running, both more than open or draft,
                // less than approved; approved less than merged or closed.
                let count = |of: &str| status["checks"][of].as_u64().unwrap_or(0);
                let state = match state {
                    "OPEN" if status["review"] == "APPROVED" => "APPROVED",
                    "OPEN" | "DRAFT" if count("failed") > 0 => "FAILING",
                    "OPEN" | "DRAFT" if count("pending") > 0 => "RUNNING",
                    state => state,
                };
                prs.insert(link.trim_end_matches('/').to_string(), state.to_string());
            }
        }
        Snapshot { now, sessions, prs }
    }

    /// The sessions the agents tab lists, without reading a transcript but the end of each: what
    /// deck opens on, in a few milliseconds. The boards come from the transcripts, read whole the
    /// first time, which takes most of a second, and so do the subagents' tokens: their
    /// transcripts, read whole too, took 600 ms of a glance of 105 sessions.
    pub fn glance(&mut self) -> Snapshot {
        let now = now();
        let system = crate::agents::processes();
        let mut sessions = Vec::new();
        for (dir, provider) in self.sources.clone() {
            match provider {
                Provider::Claude => sessions.extend(self.read_agents(&dir, &system, false)),
                Provider::Agy => sessions.extend(self.read_agy(&dir, &system, false, now)),
            }
        }
        sessions.retain(|agent| agent.listed);
        Snapshot {
            now,
            sessions,
            ..Snapshot::default()
        }
    }

    /// Reads Antigravity (`agy`) conversations from live daemons (`daemon/*.json` +
    /// `ConversationService/ListConversations`) merged with disk state (`conversations/*.db`,
    /// `annotations/*.pbtxt`, `history.jsonl`, `brain/<id>/.system_generated/logs/transcript.jsonl`).
    fn read_agy(
        &mut self,
        dir: &Path,
        system: &sysinfo::System,
        full: bool,
        now: u64,
    ) -> Vec<Agent> {
        let history_path = dir.join("history.jsonl");
        let history = self.agy_histories.entry(dir.to_path_buf()).or_default();
        history.read(&history_path);
        let history_entries = history.entries.clone();
        let fallback_cwd = crate::agy::default_workspace(dir).unwrap_or_default();

        let timeout = if full {
            Duration::from_millis(800)
        } else {
            Duration::from_millis(300)
        };
        // Inspect subagent parent links on disk first so `list_conversations` knows which idle
        // conversations already have children to check even if they are older than the top-N list.
        let mut direct_parents: HashMap<String, String> = HashMap::new();
        for id in crate::agy::conversation_ids(dir, &HashMap::new()) {
            let Some(transcript) = crate::agy::transcript_path(dir, &id) else {
                continue;
            };
            let parent = self
                .agy_parents
                .entry(transcript)
                .or_insert_with_key(|path| crate::agy::subagent_parent(path))
                .clone();
            if let Some(parent_id) = parent {
                direct_parents.insert(id, parent_id);
            }
        }
        let known_parents: HashSet<String> = direct_parents.values().cloned().collect();
        let live_snap =
            crate::agy::list_conversations(dir, system, timeout, &known_parents, full, now);
        let live = &live_snap.conversations;
        for (child_id, parent_id) in &live_snap.parents {
            direct_parents
                .entry(child_id.clone())
                .or_insert_with(|| parent_id.clone());
        }
        let ids = crate::agy::conversation_ids(dir, live);

        // Identify all direct and nested subagent conversations so they are excluded from the
        // top-level list and their output tokens roll up into their root conversation.
        let mut subagents_of: HashMap<String, Vec<PathBuf>> = HashMap::new();
        let mut child_ids: HashSet<String> = HashSet::new();
        for id in &ids {
            if let Some(root_id) = resolve_root_parent(id, &direct_parents) {
                child_ids.insert(id.clone());
                if let Some(transcript) = crate::agy::transcript_path(dir, id) {
                    subagents_of.entry(root_id).or_default().push(transcript);
                }
            }
        }

        let mut agents = Vec::new();
        for id in ids {
            if child_ids.contains(&id) {
                continue;
            }
            let live_conv = live.get(&id);
            // Deleted, with only its transcript left. A subagent's still counts above: its tokens
            // were spent all the same.
            if live_conv.is_none() && !crate::agy::saved(dir, &id) {
                continue;
            }
            let annotation =
                crate::agy::read_annotation(&dir.join("annotations").join(format!("{id}.pbtxt")));
            if annotation.archived || live_conv.is_some_and(|conv| conv.archived) {
                continue;
            }
            let hist = history_entries.get(&id);
            let transcript = crate::agy::transcript_path(dir, &id);
            // Skip empty conversation shells that have no transcript, title, summary, or prompt
            // history yet (comparable to Claude Code's warm spare sessions).
            if transcript.is_none()
                && annotation.title.is_none()
                && live_conv
                    .and_then(|c| c.title.as_ref().or(c.summary.as_ref()))
                    .is_none()
                && hist.is_none()
            {
                continue;
            }
            let turn = self.agy_last_turn(transcript.as_deref());
            let db_path = dir.join("conversations").join(format!("{id}.db"));
            let wal_open = dir
                .join("conversations")
                .join(format!("{id}.db-wal"))
                .is_file();
            let db_mtime = fs::metadata(&db_path)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let updated = turn
                .at
                .or_else(|| live_conv.and_then(|c| c.updated))
                .or_else(|| hist.map(|h| h.last_ts).filter(|&ts| ts > 0))
                .unwrap_or(db_mtime)
                .max(live_conv.and_then(|c| c.subagent_updated).unwrap_or(0));
            let started = live_conv
                .and_then(|c| c.created)
                .or_else(|| hist.map(|h| h.first_ts).filter(|&ts| ts > 0))
                .unwrap_or(updated);
            let name = live_conv
                .and_then(|c| c.title.clone())
                .or(annotation.title)
                .or_else(|| {
                    live_conv
                        .and_then(|c| c.summary.as_deref())
                        .map(short_title)
                        .filter(|s| !s.is_empty())
                })
                .or_else(|| {
                    hist.map(|h| short_title(&h.first_prompt))
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or_else(|| id.chars().take(8).collect());
            let detail = turn
                .detail
                .clone()
                .or_else(|| {
                    hist.map(|h| h.last_prompt.clone())
                        .filter(|s| !s.is_empty() && *s != name)
                })
                .or_else(|| {
                    live_conv
                        .and_then(|c| c.summary.clone())
                        .filter(|s| *s != name)
                })
                .or_else(|| {
                    live_conv
                        .filter(|c| c.active_subagents > 0)
                        .map(|c| match c.active_subagents {
                            1 => "1 subagente rodando".into(),
                            n => format!("{n} subagentes rodando"),
                        })
                });
            let cwd = hist
                .map(|h| h.workspace.clone())
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| fallback_cwd.clone());
            let activity = crate::agy::activity(live_conv, wal_open, &turn, now, LONG_SHELL);
            let process = live_conv
                .filter(|c| c.run_state == "RUN_STATE_RUNNING" || c.active_subagents > 0)
                .and_then(|c| crate::agents::identity_for(system, c.pid, Provider::Agy));
            let subagents = if full {
                subagents_of
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .map(|path| {
                        let tail = self.agy_tails.entry(path.clone()).or_default();
                        tail.read(path);
                        tail.output_tokens
                    })
                    .sum()
            } else {
                0
            };
            agents.push(Agent {
                provider: Provider::Agy,
                id: id.clone(),
                name,
                claude_dir: dir.to_path_buf(),
                cwd,
                background: true,
                process,
                activity,
                detail,
                needs: turn.needs,
                prs: Vec::new(),
                updated,
                started,
                listed: true,
                model: turn.model,
                effort: turn.effort,
                tokens: None,
                subagents,
                limited: turn.limited,
                session: id,
                transcript,
            });
        }
        agents
    }

    /// The `agy` session's last turn, read again only when its transcript grows.
    fn agy_last_turn(&mut self, transcript: Option<&Path>) -> crate::agy::AgyTurn {
        let Some(transcript) = transcript else {
            return crate::agy::AgyTurn::default();
        };
        let Ok(len) = fs::metadata(transcript).map(|meta| meta.len()) else {
            return crate::agy::AgyTurn::default();
        };
        if let Some((_, turn)) = self
            .agy_turns
            .get(transcript)
            .filter(|(read, _)| *read == len)
        {
            return turn.clone();
        }
        let turn = end(transcript)
            .map(|end| crate::agy::AgyTurn::of(&end))
            .unwrap_or_default();
        self.agy_turns
            .insert(transcript.to_path_buf(), (len, turn.clone()));
        turn
    }

    /// `subagents`: whether to read the subagents' transcripts, for their tokens.
    fn read_agents(&mut self, dir: &Path, system: &sysinfo::System, subagents: bool) -> Vec<Agent> {
        let mut live: Vec<Value> = Vec::new();
        for path in files(&dir.join("sessions")) {
            let Some(session) = read_json(&path) else {
                continue;
            };
            let Some(pid) = session["pid"].as_u64() else {
                continue;
            };
            // A spare Claude Code keeps warm for the next `claude --bg`, named by its id: no
            // session yet, and `claude agents` does not list it.
            if session["spare"] == true {
                continue;
            }
            if alive(pid, session["procStart"].as_str()) {
                live.push(session);
            }
        }

        let mut agents = Vec::new();
        let mut claimed: HashSet<String> = HashSet::new();
        for job_dir in files(&dir.join("jobs")) {
            let Some(job) = read_json(&job_dir.join("state.json")) else {
                continue;
            };
            let id = file_name(&job_dir);
            let session_id = text(&job, "sessionId").unwrap_or_default();
            let session = live.iter().find(|session| {
                session["jobId"].as_str() == Some(&id)
                    || (!session_id.is_empty()
                        && session["sessionId"].as_str() == Some(&session_id))
            });
            let updated = text(&job, "updatedAt")
                .and_then(|at| parse_iso(&at))
                .unwrap_or(0);
            let updated = updated.max(session.map_or(0, |session| {
                session["updatedAt"].as_u64().unwrap_or(0) / 1000
            }));
            let looping = job["inFlight"]["kinds"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "session_cron"));
            // Work still in flight after the turn: a cron, a shell, a message queued, a monitor.
            let flight = &job["inFlight"];
            let pending = looping
                || ["tasks", "queued", "drainableMonitors"]
                    .iter()
                    .any(|count| flight[*count].as_u64().unwrap_or(0) > 0);
            // `claude agents` lists every job it keeps, done or failed too, however old.
            if let Some(session) = session {
                claimed.insert(
                    session["sessionId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
            let needs = text(&job, "needs");
            let status = session.and_then(|session| session["status"].as_str());
            let activity = match activity(
                session.is_some(),
                status,
                job["state"].as_str(),
                job["tempo"].as_str(),
                needs.is_some(),
            ) {
                // Without its process, but with work in flight: it comes back, as for its cron.
                Activity::Gone if pending => Activity::Idle,
                activity => activity,
            };
            let transcript = text(&job, "linkScanPath")
                .map(PathBuf::from)
                .filter(|path| path.is_file())
                .or_else(|| self.transcript(dir, &session_id));
            let activity = shell(activity, session, now());
            let turn = self.last_turn(transcript.as_deref());
            let updated = turn.at.unwrap_or(updated);
            let intent = text(&job, "intent");
            // Claude Code says a session stopped at its account's limit in what it needs, and
            // when the limit turns in the transcript's line about it.
            let limited = needs
                .as_deref()
                .filter(|needs| needs.starts_with("rate limited"))
                .map(|_| transcript.as_deref().and_then(limit_resets).unwrap_or(0));
            let subagents = if subagents {
                self.subagents(transcript.as_deref())
            } else {
                0
            };
            agents.push(Agent {
                provider: Provider::Claude,
                name: session
                    .and_then(|session| text(session, "name"))
                    .or_else(|| text(&job, "name"))
                    .or_else(|| intent.clone())
                    .unwrap_or_else(|| id.clone()),
                claude_dir: dir.to_path_buf(),
                cwd: session
                    .and_then(|session| text(session, "cwd"))
                    .or_else(|| text(&job, "cwd"))
                    .map(PathBuf::from)
                    .unwrap_or_default(),
                background: true,
                process: session
                    .and_then(|s| s["pid"].as_u64())
                    .and_then(|pid| crate::agents::identity(system, pid)),
                activity,
                detail: text(&job, "detail"),
                needs,
                prs: Vec::new(),
                updated,
                started: text(&job, "createdAt")
                    .and_then(|at| parse_iso(&at))
                    .unwrap_or(updated),
                listed: true,
                // `claude --bg` takes `opus` or `opus[1m]` and runs the same model, and without
                // `--effort` runs at Claude Code's own: the turn says which.
                model: turn.model.or_else(|| respawn_flag(&job, "--model")),
                effort: turn.effort.or_else(|| respawn_flag(&job, "--effort")),
                // Claude Code writes the job's count when the session's own turns move, and the
                // subagents' transcripts as they answer: one in background runs ahead of it.
                tokens: job["tokens"].as_u64().map(|tokens| tokens.max(subagents)),
                subagents,
                limited,
                session: session_id.clone(),
                transcript,
                id,
            });
        }

        for session in &live {
            let session_id = text(session, "sessionId").unwrap_or_default();
            if session_id.is_empty() || claimed.contains(&session_id) {
                continue;
            }
            let status = session["status"].as_str();
            let transcript = self.transcript(dir, &session_id);
            let activity = shell(
                activity(true, status, None, None, false),
                Some(session),
                now(),
            );
            let turn = self.last_turn(transcript.as_deref());
            agents.push(Agent {
                provider: Provider::Claude,
                id: session_id.chars().take(8).collect(),
                name: text(session, "name").unwrap_or_else(|| "sessão interativa".into()),
                claude_dir: dir.to_path_buf(),
                cwd: text(session, "cwd").map(PathBuf::from).unwrap_or_default(),
                background: session["kind"] == "bg",
                process: session["pid"]
                    .as_u64()
                    .and_then(|pid| crate::agents::identity(system, pid)),
                activity,
                detail: None,
                needs: None,
                prs: Vec::new(),
                updated: turn
                    .at
                    .unwrap_or(session["updatedAt"].as_u64().unwrap_or(0) / 1000),
                started: session["startedAt"].as_u64().unwrap_or(0) / 1000,
                // claude agents lists its background sessions only: one open in a terminal
                // stays there, and reaches the boards alone.
                listed: session["kind"] == "bg",
                model: turn.model,
                effort: turn.effort,
                tokens: None,
                subagents: 0,
                limited: None,
                session: session_id.clone(),
                transcript,
            });
        }
        agents
    }

    /// The session's last turn, as its transcript says it. Read again only when the transcript
    /// grows.
    fn last_turn(&mut self, transcript: Option<&Path>) -> Turn {
        let Some(transcript) = transcript else {
            return Turn::default();
        };
        let Ok(len) = fs::metadata(transcript).map(|meta| meta.len()) else {
            return Turn::default();
        };
        if let Some((_, turn)) = self.turns.get(transcript).filter(|(read, _)| *read == len) {
            return turn.clone();
        }
        let turn = end(transcript)
            .map(|end| Turn::of(&end))
            .unwrap_or_default();
        self.turns
            .insert(transcript.to_path_buf(), (len, turn.clone()));
        turn
    }

    /// The tokens a session's subagents wrote: the `output_tokens` of their answers, in
    /// `<session id>/subagents/agent-*.jsonl` beside its transcript. Each file is read only as it
    /// grows.
    fn subagents(&mut self, transcript: Option<&Path>) -> u64 {
        let Some(dir) = transcript.map(|path| path.with_extension("").join("subagents")) else {
            return 0;
        };
        files(&dir)
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
            .map(|path| {
                let spent = self.spent.entry(path.clone()).or_default();
                spent.read(&path);
                spent.answers.values().sum::<u64>()
            })
            .sum()
    }

    /// `<claude dir>/projects/<folder>/<session id>.jsonl`, looked up once per session.
    fn transcript(&mut self, dir: &Path, session: &str) -> Option<PathBuf> {
        if session.is_empty() {
            return None;
        }
        self.transcripts
            .entry(session.to_string())
            .or_insert_with(|| {
                files(&dir.join("projects"))
                    .into_iter()
                    .map(|project| project.join(format!("{session}.jsonl")))
                    .find(|path| path.is_file())
            })
            .clone()
    }
}

/// Resolves a subagent conversation id transitively up `direct_parents` (`grandchild -> child ->
/// root`), returning `None` if `id` is already a top-level conversation. Guarded against cycles.
fn resolve_root_parent(id: &str, direct_parents: &HashMap<String, String>) -> Option<String> {
    let mut cur = direct_parents.get(id)?;
    let mut seen: HashSet<&str> = HashSet::from([id]);
    for _ in 0..16 {
        if !seen.insert(cur.as_str()) {
            break;
        }
        match direct_parents.get(cur) {
            Some(next) => cur = next,
            None => break,
        }
    }
    Some(cur.clone())
}

/// A session's last turn, as its transcript's end says it.
#[derive(Clone, Default)]
struct Turn {
    /// When: the last line with a time. Claude Code also moves its `updatedAt` when it writes a
    /// recap or a title, or marks it failed on a restart.
    at: Option<u64>,
    /// The model and the effort of the last answer: `claude-opus-5-5`, `xhigh`. Claude Code's own
    /// lines about an error say `<synthetic>`.
    model: Option<String>,
    effort: Option<String>,
}

impl Turn {
    fn of(end: &str) -> Turn {
        let mut turn = Turn::default();
        for line in end.lines().rev() {
            let Ok(line) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            turn.at = turn
                .at
                .or_else(|| line["timestamp"].as_str().and_then(parse_iso));
            let model = text(&line["message"], "model").filter(|model| model != "<synthetic>");
            if line["type"] == "assistant" && model.is_some() {
                turn.model = model;
                turn.effort = text(&line, "effort");
                break;
            }
        }
        turn
    }
}

/// What a transcript says about the pull requests its session worked on, read incrementally:
/// only the lines appended since the last scan are parsed.
#[derive(Default)]
struct Tail {
    offset: u64,
    /// Commands waiting for their output: tool use id → the command.
    pending: HashMap<String, String>,
    /// The pull requests gh wrote to (`gh pr create`, `comment`, `merge`...), and when.
    written: Vec<(String, u64)>,
    /// The branches the session pushed: the repository (`owner/repo`), the branch and when first.
    pushes: Vec<(String, String, u64)>,
}

/// The whole lines a file grew by since `offset`, which moves past them: a line still being
/// written waits for the next scan.
pub(crate) fn grown(path: &Path, offset: &mut u64) -> Vec<u8> {
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(len) = file.metadata().map(|meta| meta.len()) else {
        return Vec::new();
    };
    if len <= *offset || file.seek(SeekFrom::Start(*offset)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.take(len - *offset).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let Some(end) = bytes.iter().rposition(|&byte| byte == b'\n') else {
        return Vec::new();
    };
    *offset += end as u64 + 1;
    bytes.truncate(end);
    bytes
}

/// What a subagent's transcript says it wrote, read incrementally: the `output_tokens` of each
/// answer. Claude Code writes an answer in one line per part, each with the count so far: the
/// last one counts.
#[derive(Default)]
struct Spent {
    offset: u64,
    /// Message id → its output tokens.
    answers: HashMap<String, u64>,
}

impl Spent {
    fn read(&mut self, path: &Path) {
        for line in grown(path, &mut self.offset).split(|&byte| byte == b'\n') {
            let Ok(line) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            let message = &line["message"];
            if let (Some(id), Some(tokens)) = (
                message["id"].as_str(),
                message["usage"]["output_tokens"].as_u64(),
            ) {
                self.answers.insert(id.to_string(), tokens);
            }
        }
    }
}

impl Tail {
    fn read(&mut self, path: &Path) {
        if fs::metadata(path).is_ok_and(|meta| meta.len() < self.offset) {
            *self = Tail::default();
        }
        for line in grown(path, &mut self.offset).split(|&byte| byte == b'\n') {
            if let Ok(line) = std::str::from_utf8(line) {
                self.line(line);
            }
        }
    }

    fn line(&mut self, line: &str) {
        let wanted = line.contains(r#""name":"Bash""#)
            || self.pending.keys().any(|id| line.contains(id.as_str()));
        if !wanted {
            return;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            return;
        };
        // A copy of what went to the API, without a time: calls and results already read.
        if entry["type"] == "api-request-blob" {
            return;
        }
        let at = entry["timestamp"].as_str().and_then(parse_iso).unwrap_or(0);
        let Some(blocks) = entry["message"]["content"].as_array() else {
            return;
        };
        for block in blocks {
            match block["type"].as_str() {
                // Every command: a script (`bash open_pr.sh`) pushes too, and only its output
                // says so.
                Some("tool_use") if block["name"] == "Bash" => {
                    if let Some(id) = block["id"].as_str() {
                        let command = block["input"]["command"].as_str().unwrap_or_default();
                        self.pending.insert(id.to_string(), command.to_string());
                    }
                }
                // A command's output counts even when it ends in an error: `gh pr create` printed
                // the PR before what came after it failed.
                Some("tool_result") => {
                    let id = block["tool_use_id"].as_str().unwrap_or_default();
                    let Some(command) = self.pending.remove(id) else {
                        continue;
                    };
                    let text = match &block["content"] {
                        Value::String(text) => text.clone(),
                        Value::Array(parts) => parts
                            .iter()
                            .filter_map(|part| part["text"].as_str())
                            .collect(),
                        _ => continue,
                    };
                    self.bash(at, &command, &text);
                }
                _ => {}
            }
        }
    }

    /// What a command did to pull requests: the ones gh wrote to, and the branches pushed.
    fn bash(&mut self, at: u64, command: &str, text: &str) {
        record_command_prs(at, command, text, &mut self.written, &mut self.pushes);
    }

    /// The pull requests the session worked on, in the order it first did: the ones gh wrote to,
    /// and the ones GitHub said got its pushes.
    fn worked(&self, heads: Option<&crate::moves::Heads>) -> Vec<String> {
        worked_prs(&self.written, &self.pushes, heads)
    }
}

pub(crate) fn record_command_prs(
    at: u64,
    command: &str,
    text: &str,
    written_out: &mut Vec<(String, u64)>,
    pushes_out: &mut Vec<(String, String, u64)>,
) {
    if gh_writes(command) {
        for link in written(text) {
            if !written_out.iter().any(|(known, _)| *known == link) {
                written_out.push((link, at));
            }
        }
    }
    for (repo, branch) in pushed(text) {
        if !pushes_out
            .iter()
            .any(|(r, b, _)| *r == repo && *b == branch)
        {
            pushes_out.push((repo, branch, at));
        }
    }
}

pub(crate) fn worked_prs(
    written_prs: &[(String, u64)],
    pushes: &[(String, String, u64)],
    heads: Option<&crate::moves::Heads>,
) -> Vec<String> {
    let mut work: Vec<(u64, &String)> = written_prs.iter().map(|(link, at)| (*at, link)).collect();
    for (repo, branch, at) in pushes {
        let key = (repo.clone(), branch.clone());
        work.extend(
            heads
                .into_iter()
                .flat_map(|heads| heads.prs(&key, *at))
                .map(|link| (*at, link)),
        );
    }
    work.sort_by_key(|(at, _)| *at);
    let mut links: Vec<String> = Vec::new();
    for (_, link) in work {
        if !links.contains(link) {
            links.push(link.clone());
        }
    }
    links
}

/// First ~56 characters of a prompt, trimmed at a word boundary, as a fallback title for an
/// untitled `agy` conversation.
fn short_title(text: &str) -> String {
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (count, c) in cleaned.chars().enumerate() {
        if count >= 56 {
            if let Some(space) = out.rfind(' ')
                && space >= 24
            {
                out.truncate(space);
            }
            out.push('…');
            return out;
        }
        out.push(c);
    }
    out
}

/// Pull request links in a text, once each: `https://github.com/<owner>/<repo>/pull/<n>`.
pub fn pull_requests(text: &str) -> Vec<String> {
    let mut links: Vec<String> = Vec::new();
    for (start, _) in text.match_indices("https://github.com/") {
        let path = &text[start + "https://github.com/".len()..];
        let mut parts = path.splitn(4, '/');
        let (Some(owner), Some(repo), Some("pull"), Some(rest)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let link = format!("https://github.com/{owner}/{repo}/pull/{number}");
        // Anyone writes the text: a PR's comment, a page the session read.
        let named = github_name(owner) && github_name(repo);
        if named && !number.is_empty() && !links.contains(&link) {
            links.push(link);
        }
    }
    links
}

/// Whether a command writes to a pull request with gh: creates, edits, comments, reviews, merges,
/// closes, reopens or marks one ready. `gh pr view`, `diff`, `checks` and `list` only read.
fn gh_writes(command: &str) -> bool {
    const WRITES: [&str; 8] = [
        "create", "edit", "comment", "review", "merge", "close", "reopen", "ready",
    ];
    command
        .match_indices("gh pr ")
        .filter_map(|(at, _)| command[at + "gh pr ".len()..].split_whitespace().next())
        .any(|verb| WRITES.contains(&verb))
}

/// The pull requests gh says it wrote to: the link `gh pr create`, `edit` and `comment` print
/// alone on a line, and the `owner/repo#n` after "pull request" in what `merge`, `close`,
/// `reopen`, `ready` and `review` say: "✓ Merged pull request acme/app#7 (Nota)".
fn written(text: &str) -> Vec<String> {
    let mut links: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim) {
        let alone = pull_requests(line).into_iter().filter(|link| {
            line.strip_prefix(link.as_str()).is_some_and(|rest| {
                rest.is_empty() || rest == "/" || rest.starts_with("#issuecomment-")
            })
        });
        let said = line.match_indices("ull request ").filter_map(|(at, _)| {
            let named = line[at + "ull request ".len()..]
                .split_whitespace()
                .next()?;
            let (repo, number) = named.split_once('#')?;
            let number: String = number.chars().take_while(char::is_ascii_digit).collect();
            let repo = github_repo(&format!("github.com/{repo}"))?;
            (!number.is_empty()).then(|| format!("https://github.com/{repo}/pull/{number}"))
        });
        for link in alone.chain(said) {
            if !links.contains(&link) {
                links.push(link);
            }
        }
    }
    links
}

/// The branches a `git push` says it sent, with their repository (`owner/repo`): after its
/// `To <remote>` line, one line per ref, as ` <flag> <summary> <from> -> <to>`. The rejected
/// (`!`), the deleted (`-`), the ones already there (`=`) and the tags are left out.
fn pushed(text: &str) -> Vec<(String, String)> {
    let mut sent = Vec::new();
    let mut repo: Option<String> = None;
    for line in text.lines() {
        if let Some(remote) = line.strip_prefix("To ") {
            repo = github_repo(remote.trim());
            continue;
        }
        let (Some(at), Some((_, to))) = (&repo, line.split_once(" -> ")) else {
            repo = None;
            continue;
        };
        let flag = line.strip_prefix(' ').and_then(|line| line.chars().next());
        let branch = to.split_whitespace().next().unwrap_or_default();
        let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        if matches!(flag, Some(' ' | '+' | '*'))
            && !line.contains("[new tag]")
            && !branch.is_empty()
        {
            sent.push((at.clone(), branch.to_string()));
        }
    }
    sent
}

/// `owner/repo` of a GitHub remote: `github.com:acme/app.git`, `git@github.com:acme/app`,
/// `https://github.com/acme/app.git`.
fn github_repo(remote: &str) -> Option<String> {
    let (_, path) = remote.split_once("github.com")?;
    let path = path.get(1..)?.trim_end_matches('/');
    let (owner, repo) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    (github_name(owner) && github_name(repo)).then(|| format!("{owner}/{repo}"))
}

/// When the account's limit turns, as the transcript's last line about a stop at it says, in Unix
/// seconds: `quotaLimits.resetsAt`, or the same under `apiErrorParams` in newer Claude Codes. Only
/// the transcript's end is read.
fn limit_resets(transcript: &Path) -> Option<u64> {
    end(transcript)?
        .lines()
        .rev()
        .filter(|line| line.contains("\"rate_limit\""))
        .find_map(|line| {
            let value: Value = serde_json::from_str(line).ok()?;
            value["quotaLimits"]["resetsAt"]
                .as_u64()
                .or_else(|| value["apiErrorParams"]["rate_limit_info"]["resetsAt"].as_u64())
        })
}

/// A transcript's last 256 KB, where its last turns are: the longest last turn here was 106 KB.
fn end(transcript: &Path) -> Option<String> {
    let mut file = fs::File::open(transcript).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(256 * 1024)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What a Claude Code session is doing, from its status and, for a background job, the job's
/// state and tempo (the same reading grove makes).
pub fn activity(
    alive: bool,
    status: Option<&str>,
    state: Option<&str>,
    tempo: Option<&str>,
    needs: bool,
) -> Activity {
    if !alive {
        return Activity::Gone;
    }
    let asks = |text: Option<&str>| {
        text.is_some_and(|text| {
            ["block", "wait", "permission", "input"]
                .iter()
                .any(|word| text.contains(word))
        })
    };
    // The job's state stays `blocked` after you answer, until the turn ends: what it needs and
    // its tempo are what say it waits now.
    if needs || asks(tempo) || asks(status) {
        Activity::Waiting
    } else if status.is_some_and(|status| status != "idle")
        || (state == Some("working") && tempo == Some("active"))
    {
        Activity::Working
    } else {
        Activity::Idle
    }
}

/// A session at work whose turn ended (`shell`) with a shell still running in background only
/// waits for it, `now`: for long once the shell runs past `LONG_SHELL`. One still at work beside
/// its shell is `busy`, and works.
fn shell(activity: Activity, session: Option<&Value>, now: u64) -> Activity {
    let Some(session) = session.filter(|s| activity == Activity::Working && s["status"] == "shell")
    else {
        return activity;
    };
    let since = session["statusUpdatedAt"].as_u64().unwrap_or(0) / 1000;
    if now.saturating_sub(since) > LONG_SHELL {
        Activity::LongShell
    } else {
        Activity::Shell
    }
}

/// The machine's offset from UTC, in seconds: what `date +%z` says on Unix, or
/// `[TimeZoneInfo]::Local` on Windows, read once.
pub fn local_offset() -> i64 {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        #[cfg(windows)]
        {
            let out = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "[int][TimeZoneInfo]::Local.GetUtcOffset((Get-Date)).TotalSeconds",
                ])
                .output();
            out.ok()
                .and_then(|out| String::from_utf8_lossy(&out.stdout).trim().parse().ok())
                .unwrap_or(0)
        }
        #[cfg(not(windows))]
        {
            let out = std::process::Command::new("date").arg("+%z").output();
            let text = out.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
            let text = text.unwrap_or_default();
            let sign = if text.starts_with('-') { -1 } else { 1 };
            let digits = text.trim_start_matches(['+', '-']);
            let hours: i64 = digits.get(..2).and_then(|h| h.parse().ok()).unwrap_or(0);
            let minutes: i64 = digits.get(2..4).and_then(|m| m.parse().ok()).unwrap_or(0);
            sign * (hours * 3600 + minutes * 60)
        }
    })
}

/// A session file outlives a crash, and pids get reused: the process must still be the one that
/// wrote the file, same start time.
#[cfg(target_os = "linux")]
fn alive(pid: u64, start: Option<&str>) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let started = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().nth(19));
    start.is_none_or(|start| started == Some(start))
}

// ponytail: trusts the session file outside Linux; Claude Code removes it when the session exits.
#[cfg(not(target_os = "linux"))]
fn alive(_pid: u64, _start: Option<&str>) -> bool {
    true
}

/// `2026-09-28T14:18:32.123Z` → seconds since the epoch (UTC; Claude Code writes Z).
pub fn parse_iso(text: &str) -> Option<u64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// A string field, whitespace collapsed, absent when empty.
fn text(value: &Value, key: &str) -> Option<String> {
    let text = value[key]
        .as_str()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::tests::scratch;

    /// Seconds since the epoch → `2026-09-28T14:18:32Z`, as Claude Code writes them.
    fn iso(at: u64) -> String {
        let days = i64::try_from(at / 86_400).unwrap();
        let rest = at % 86_400;
        // The civil date of a day (Howard Hinnant's algorithm), parse_iso backwards.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted + 2) / 5 + 1;
        let month = if shifted < 10 {
            shifted + 3
        } else {
            shifted - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
    }

    #[test]
    fn knows_the_sessions_of_the_leme_app_from_yours() {
        let data = leme_data().unwrap();
        let session = |name: &str, cwd: PathBuf| Agent {
            cwd,
            ..Agent::made_up("a1", name, Activity::Idle)
        };
        let repository = PathBuf::from("/home/ana/leme");
        // A job of its own, wherever it works, and a conversation, by its folder.
        assert!(session("leme · Revisar a nota", repository.clone()).of_leme());
        assert!(session("cerebro-b0", data.join("cerebro")).of_leme());
        // Yours, on leme's code.
        assert!(!session("leme: botão de voltar", repository.clone()).of_leme());
        assert!(!session("cerebro-b0", repository).of_leme());
    }

    #[test]
    fn reads_iso_timestamps() {
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2000-03-01T00:00:00.000Z"), Some(951_868_800));
        assert_eq!(parse_iso("2026-09-30T20:23:01.422Z"), Some(1_790_799_781));
        assert_eq!(parse_iso("ontem"), None);
        for at in [0, 951_868_800, 1_790_799_781, 4_102_444_799] {
            assert_eq!(parse_iso(&iso(at)), Some(at), "{}", iso(at));
        }
    }

    #[test]
    fn the_fleet_has_what_claude_agents_lists_and_the_boards_only_the_last_day() {
        let dir = scratch("fleet-sessions");
        let job = |id: &str, name: &str, state: serde_json::Value| {
            fs::create_dir_all(dir.join("jobs").join(id)).unwrap();
            let state = serde_json::json!({"sessionId": format!("s-{id}"), "name": name})
                .as_object()
                .unwrap()
                .clone()
                .into_iter()
                .chain(state.as_object().unwrap().clone())
                .collect::<serde_json::Map<_, _>>();
            let path = dir.join("jobs").join(id).join("state.json");
            fs::write(path, serde_json::Value::Object(state).to_string()).unwrap();
        };
        let old = iso(now() - 3 * 86_400);
        job(
            "v1v00001",
            "viva",
            serde_json::json!({"state": "working", "updatedAt": iso(now()), "tokens": 184_000,
                "respawnFlags": ["--agent", "claude", "--effort", "xhigh", "--model", "opus[1m]"]}),
        );
        // Stopped three days ago, asking you: the card's board no longer shows it, the fleet does.
        let blocked = serde_json::json!({"state": "blocked", "needs": "Subo?", "updatedAt": old});
        job("b10c0007", "nota fiscal", blocked);
        // Stopped at its account's five hours, with the transcript's line about it.
        let transcript = dir.join("limit.jsonl");
        let stop = serde_json::json!({"type": "assistant", "error": "rate_limit",
            "isApiErrorMessage": true, "quotaLimits": {"status": "rejected",
            "resetsAt": 1_790_188_200_u64, "rateLimitType": "five_hour"}});
        fs::write(&transcript, format!("{{\"type\":\"user\"}}\n{stop}\n")).unwrap();
        let needs = "rate limited — wait and retry · You've hit your session limit · resets 3:30pm";
        // Its subagents wrote 1,000 tokens, more than the job counted before they ended: an
        // answer in two lines, the last with its count, and another answer.
        let subagents = dir.join("limit/subagents");
        fs::create_dir_all(&subagents).unwrap();
        let answer = |id: &str, tokens: u64| {
            serde_json::json!({"type": "assistant", "message": {"id": id,
                "usage": {"input_tokens": 9, "output_tokens": tokens}}})
        };
        let lines = [answer("m1", 3), answer("m1", 900), answer("m2", 100)];
        let lines = lines.map(|line| format!("{line}\n")).concat();
        fs::write(subagents.join("agent-a1.jsonl"), lines).unwrap();
        fs::write(
            subagents.join("agent-a1.meta.json"),
            "{\"agentType\":\"Explore\"}",
        )
        .unwrap();
        let at_limit = serde_json::json!({"state": "blocked", "needs": needs, "updatedAt": old,
            "tokens": 600, "linkScanPath": transcript});
        job("l1m1t001", "migração", at_limit);
        // Done an hour ago, and three days ago: claude agents still lists both.
        let done = serde_json::json!({"state": "done", "updatedAt": iso(now() - 3600)});
        job("d0ne0001", "pronta", done);
        let gone = serde_json::json!({"state": "done", "updatedAt": old});
        job("d0ne0002", "antiga", gone);
        // Done, with a cron that brings it back.
        let cron = serde_json::json!({"state": "done", "updatedAt": old,
            "inFlight": {"kinds": ["session_cron"]}});
        job("c40n0001", "loop", cron);
        // Done, without its process, with work still in flight: a shell running, a message queued.
        let shell = serde_json::json!({"state": "done", "updatedAt": old,
            "inFlight": {"tasks": 1, "queued": 0, "kinds": ["local_bash"]}});
        job("b4sh0001", "testes", shell);
        let queued = serde_json::json!({"state": "done", "updatedAt": old,
            "inFlight": {"tasks": 0, "queued": 1, "kinds": []}});
        job("qu3u0001", "fila", queued);
        fs::create_dir_all(dir.join("sessions")).unwrap();
        // This test's own process, alive: the job's session, and an interactive one.
        let pid = std::process::id();
        let session = |file: &str, value: serde_json::Value| {
            fs::write(dir.join("sessions").join(file), value.to_string()).unwrap();
        };
        session(
            "1.json",
            serde_json::json!({"pid": pid, "sessionId": "s-v1v00001",
            "jobId": "v1v00001", "kind": "bg", "status": "busy"}),
        );
        session(
            "2.json",
            serde_json::json!({"pid": pid, "sessionId": "1a7e4ac7-9999",
            "kind": "interactive", "name": "no terminal", "startedAt": 7000}),
        );
        // A spare Claude Code keeps warm, named by its id, with no job yet: not a session.
        fs::create_dir_all(dir.join("jobs/5pa4e001/tmp")).unwrap();
        session(
            "3.json",
            serde_json::json!({"pid": pid, "sessionId": "5pa4e001-0000", "jobId": "5pa4e001",
            "kind": "bg", "name": "5pa4e001", "spare": true, "status": "idle"}),
        );

        // The pull requests' states, as Claude Code keeps them.
        let cache = serde_json::json!({
            "https://github.com/acme/app/pull/7": {"number": 7, "state": "MERGED"},
            "https://github.com/acme/app/pull/8": {"number": 8, "state": "OPEN"},
            // CI failing: open or a draft, it says so; merged, the merge.
            "https://github.com/acme/app/pull/9": {"state": "OPEN", "checks": {"failed": 1}},
            "https://github.com/acme/app/pull/10": {"state": "DRAFT", "checks": {"failed": 2}},
            "https://github.com/acme/app/pull/11": {"state": "MERGED", "checks": {"failed": 1}},
            "https://github.com/acme/app/pull/12": {"state": "DRAFT", "checks": {"failed": 0}},
            // Approved: open, it says so over its CI.
            "https://github.com/acme/app/pull/13":
                {"state": "OPEN", "review": "APPROVED", "checks": {"failed": 1}},
            // CI running: open or a draft, it says so; failing too, the failure.
            "https://github.com/acme/app/pull/14": {"state": "DRAFT", "checks": {"pending": 3}},
            "https://github.com/acme/app/pull/15":
                {"state": "OPEN", "checks": {"failed": 1, "pending": 3}},
        });
        fs::write(dir.join("gh-pr-status-cache.json"), cache.to_string()).unwrap();

        let snap = Scanner::new(vec![dir.clone()]).scan();
        let state = |n: u32| snap.prs[&format!("https://github.com/acme/app/pull/{n}")].as_str();
        assert_eq!(
            [7, 8, 9, 10, 11, 12, 13, 14, 15].map(state),
            [
                "MERGED", "OPEN", "FAILING", "FAILING", "MERGED", "DRAFT", "APPROVED", "RUNNING",
                "FAILING"
            ]
        );
        let mut ids: Vec<&str> = snap
            .sessions
            .iter()
            .map(|agent| agent.id.as_str())
            .collect();
        ids.sort();
        assert_eq!(
            ids,
            [
                "b10c0007", "b4sh0001", "c40n0001", "d0ne0001", "d0ne0002", "l1m1t001", "qu3u0001",
                "v1v00001"
            ]
        );
        // They come back on their own: not ended.
        for id in ["b4sh0001", "c40n0001", "qu3u0001"] {
            let pending = snap.sessions.iter().find(|agent| agent.id == id).unwrap();
            assert_eq!(pending.activity, Activity::Idle, "{id}");
        }
        let blocked = snap
            .sessions
            .iter()
            .find(|agent| agent.id == "b10c0007")
            .unwrap();
        assert_eq!(
            (blocked.activity, blocked.needs.as_deref()),
            (Activity::Gone, Some("Subo?"))
        );
        let limited = snap
            .sessions
            .iter()
            .find(|agent| agent.id == "l1m1t001")
            .unwrap();
        assert_eq!(
            limited.limited,
            Some(1_790_188_200),
            "the reset the transcript says"
        );
        assert_eq!(limited.session, "s-l1m1t001");
        assert_eq!((limited.tokens, limited.subagents), (Some(1000), 1000));
        // deck opens on a glance, which leaves the subagents' transcripts, read whole, to the scan.
        let glance = Scanner::new(vec![dir.clone()]).glance();
        let glanced = glance.sessions.iter().find(|agent| agent.id == "l1m1t001");
        assert_eq!(
            glanced.map(|agent| (agent.tokens, agent.subagents)),
            Some((Some(600), 0))
        );
        let alive = snap
            .sessions
            .iter()
            .find(|agent| agent.id == "v1v00001")
            .unwrap();
        assert_eq!(
            (
                alive.model.as_deref(),
                alive.effort.as_deref(),
                alive.tokens
            ),
            (Some("opus[1m]"), Some("xhigh"), Some(184_000))
        );
        // One open in a terminal is not claude agents'.
        assert!(!snap.sessions.iter().any(|agent| agent.id == "1a7e4ac7"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_changed_when_it_last_took_a_turn_not_when_claude_code_touched_it() {
        let dir = scratch("last-turn");
        fs::create_dir_all(dir.join("jobs/1c0n5001")).unwrap();
        let transcript = dir.join("icons.jsonl");
        let turn = now() - 2 * 86_400;
        // The turn, then what Claude Code writes after it without a time: a title, the costs.
        let lines = [
            serde_json::json!({"type": "assistant", "timestamp": iso(turn)}),
            serde_json::json!({"type": "system", "subtype": "turn_duration", "timestamp": iso(turn)}),
            serde_json::json!({"type": "ai-title", "aiTitle": "Ícones"}),
            serde_json::json!({"type": "cost-state"}),
        ];
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        fs::write(&transcript, text).unwrap();
        // A recap an hour ago moved the job's updatedAt.
        let state = serde_json::json!({"sessionId": "s-icons", "name": "V-Icons", "state": "done",
            "updatedAt": iso(now() - 3600), "linkScanPath": transcript});
        fs::write(dir.join("jobs/1c0n5001/state.json"), state.to_string()).unwrap();

        let mut scanner = Scanner::new(vec![dir.clone()]);
        assert_eq!(scanner.scan().sessions[0].updated, turn);
        // You write to it again: the new turn counts.
        let again = serde_json::json!({"type": "user", "timestamp": iso(turn + 86_400)});
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(&transcript)
            .unwrap();
        std::io::Write::write_all(&mut file, format!("{again}\n").as_bytes()).unwrap();
        assert_eq!(scanner.scan().sessions[0].updated, turn + 86_400);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_runs_the_model_and_the_effort_its_last_answer_says() {
        let dir = scratch("turn-model");
        fs::create_dir_all(dir.join("jobs/m0de1001")).unwrap();
        let transcript = dir.join("model.jsonl");
        fs::write(&transcript, "").unwrap();
        // `opus[1m]` and no `--effort`: the same model as `opus`, at Claude Code's own effort.
        let state = serde_json::json!({"sessionId": "s-model", "name": "Modelo", "state": "done",
            "respawnFlags": ["--model", "opus[1m]"], "linkScanPath": transcript});
        fs::write(dir.join("jobs/m0de1001/state.json"), state.to_string()).unwrap();
        let ran = |scanner: &mut Scanner| {
            let session = scanner.scan().sessions.remove(0);
            (session.model, session.effort)
        };

        // Before its first answer, what `claude --bg` took.
        let mut scanner = Scanner::new(vec![dir.clone()]);
        assert_eq!(ran(&mut scanner), (Some("opus[1m]".into()), None));
        // Then what its last answer ran, past Claude Code's own line about an error.
        let lines = [
            serde_json::json!({"type": "assistant", "effort": "high",
                "message": {"model": "claude-sonnet-5-5"}}),
            serde_json::json!({"type": "assistant", "effort": "xhigh",
                "message": {"model": "claude-opus-5-5"}}),
            serde_json::json!({"type": "assistant", "message": {"model": "<synthetic>"}}),
            serde_json::json!({"type": "user", "message": {"content": "continue"}}),
        ];
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        fs::write(&transcript, text).unwrap();
        assert_eq!(
            ran(&mut scanner),
            (Some("claude-opus-5-5".into()), Some("xhigh".into()))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_left_with_a_shell_waits_for_it() {
        let now = 1_792_512_800;
        let session = |status: &str, ago: u64| serde_json::json!({"status": status, "statusUpdatedAt": (now - ago) * 1000});
        // Its turn ended with a shell running: it waits for it, for long past half an hour.
        let fresh = session("shell", 60);
        assert_eq!(shell(Activity::Working, Some(&fresh), now), Activity::Shell);
        let old = session("shell", LONG_SHELL + 1);
        assert_eq!(
            shell(Activity::Working, Some(&old), now),
            Activity::LongShell
        );
        // At work beside its shell, or asking: what it was.
        let busy = session("busy", 3600);
        assert_eq!(
            shell(Activity::Working, Some(&busy), now),
            Activity::Working
        );
        assert_eq!(shell(Activity::Waiting, Some(&old), now), Activity::Waiting);
    }

    #[test]
    fn tells_waiting_from_working() {
        assert_eq!(
            activity(false, Some("busy"), None, None, false),
            Activity::Gone
        );
        assert_eq!(
            activity(true, Some("busy"), Some("working"), Some("blocked"), true),
            Activity::Waiting
        );
        assert_eq!(
            activity(true, Some("busy"), None, None, false),
            Activity::Working
        );
        // Answered: back at work, though the job's state still says blocked.
        assert_eq!(
            activity(true, Some("busy"), Some("blocked"), Some("active"), false),
            Activity::Working
        );
        assert_eq!(
            activity(true, Some("idle"), Some("working"), Some("active"), false),
            Activity::Working
        );
        assert_eq!(
            activity(true, Some("idle"), Some("done"), Some("idle"), false),
            Activity::Idle
        );
        // Running a command in its terminal is working too, as claude agents says.
        assert_eq!(
            activity(true, Some("shell"), Some("working"), Some("idle"), false),
            Activity::Working
        );
    }

    #[test]
    fn a_session_works_on_the_prs_gh_wrote_to_and_the_ones_of_the_branches_it_pushed() {
        use crate::moves::{Head, Heads};
        use std::sync::{Arc, Mutex};
        let mut tail = Tail::default();
        let mut n = 0;
        let mut bash = |tail: &mut Tail, at: &str, command: &str, output: &str, failed: bool| {
            n += 1;
            let id = format!("b{n}");
            let use_ = serde_json::json!({"timestamp": at, "message": {"content": [
                {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]}});
            let result = serde_json::json!({"timestamp": at, "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "content": output, "is_error": failed}]}});
            tail.line(&use_.to_string());
            tail.line(&result.to_string());
        };
        let pr = |repo: &str, n: u32| format!("https://github.com/acme/{repo}/pull/{n}");
        // Read, not worked on: a PR it reviewed, and one it only mentioned.
        bash(
            &mut tail,
            "2026-10-15T10:00:00Z",
            "gh pr view 9 --repo acme/app --json url --jq .url && gh pr diff 9",
            &pr("app", 9),
            false,
        );
        tail.line(
            &serde_json::json!({"timestamp": "2026-10-15T10:00:01Z", "message": {"content": [
            {"type": "text", "text": format!("Li o {}", pr("app", 10))}]}})
            .to_string(),
        );
        // Pushed feat/x of acme/app, quietly once and then saying it.
        bash(&mut tail, "2026-10-15T10:01:00Z", "git push -q", "", false);
        bash(
            &mut tail,
            "2026-10-15T10:02:00Z",
            "cd ../app-wt && git push -u origin HEAD 2>&1 | tail -3",
            "To github.com:acme/app.git\n   1a2b3c4..5d6e7f8  HEAD -> feat/x\nbranch 'feat/x' set up to track 'origin/feat/x'.",
            false,
        );
        // Created a PR on another repository, and what came after the creation failed.
        bash(
            &mut tail,
            "2026-10-15T10:03:00Z",
            "gh pr create --repo acme/docs --fill && gh pr view --repo acme/docs",
            &format!(
                "{}\nargument required when using the --repo flag",
                pr("docs", 4)
            ),
            true,
        );
        // Merged and commented ones of a third.
        bash(
            &mut tail,
            "2026-10-15T10:04:00Z",
            "gh pr merge 5 -R acme/api --squash; gh pr comment 6 -R acme/api -F body.md",
            &format!(
                "✓ Squashed and merged pull request acme/api#5 (Nota)\n{}#issuecomment-77",
                pr("api", 6)
            ),
            false,
        );
        // A push refused, and a tag.
        bash(
            &mut tail,
            "2026-10-15T10:05:00Z",
            "git push origin feat/y v1.2",
            "To https://github.com/acme/app.git\n ! [rejected]        feat/y -> feat/y (fetch first)\n * [new tag]         v1.2 -> v1.2",
            false,
        );
        // Pushed feat/z and opened its PR from a script: only the output says so.
        bash(
            &mut tail,
            "2026-10-15T10:06:00Z",
            "bash /tmp/open_pr.sh 2>&1 | tail -3",
            &format!(
                "To github.com:acme/app.git\n * [new branch]      HEAD -> feat/z\n{}",
                pr("app", 11)
            ),
            false,
        );
        // Claude Code copies what went to the API, calls included, after their results.
        tail.line(
            &serde_json::json!({"type": "api-request-blob", "message": {"content": [
            {"type": "tool_use", "id": "b6", "name": "Bash", "input": {"command": "bash /tmp/open_pr.sh"}}]}})
            .to_string(),
        );
        assert_eq!(
            tail.worked(None),
            [pr("docs", 4), pr("api", 5), pr("api", 6)]
        );
        let at = |time: &str| parse_iso(time).unwrap();
        assert_eq!(
            tail.pushes,
            [
                (
                    "acme/app".into(),
                    "feat/x".into(),
                    at("2026-10-15T10:02:00Z")
                ),
                (
                    "acme/app".into(),
                    "feat/z".into(),
                    at("2026-10-15T10:06:00Z")
                ),
            ]
        );
        assert!(tail.pending.is_empty());

        // GitHub: feat/x had #3, merged before the push, and has #8, open; feat/z has #11.
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        let mut heads = Heads::spawn(move |key: &(String, String)| {
            log.lock().unwrap().push(key.clone());
            if key.1 == "feat/z" {
                return Ok(vec![Head {
                    url: pr("app", 11),
                    closed: None,
                }]);
            }
            let merged = parse_iso("2026-10-01T00:00:00Z");
            Ok(vec![
                Head {
                    url: pr("app", 8),
                    closed: None,
                },
                Head {
                    url: pr("app", 3),
                    closed: merged,
                },
            ])
        });
        let now = parse_iso("2026-10-15T11:00:00Z").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while tail.worked(Some(&heads)).len() < 5 {
            assert!(
                std::time::Instant::now() < deadline,
                "GitHub never answered"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
            heads.update(&tail.pushes, now);
        }
        // In the order it worked on them: the push came before the PRs gh wrote to.
        assert_eq!(
            tail.worked(Some(&heads)),
            [
                pr("app", 8),
                pr("docs", 4),
                pr("api", 5),
                pr("api", 6),
                pr("app", 11)
            ]
        );
        heads.update(&tail.pushes, now);
        asked.lock().unwrap().sort();
        assert_eq!(
            *asked.lock().unwrap(),
            [
                ("acme/app".into(), "feat/x".into()),
                ("acme/app".into(), "feat/z".into())
            ]
        );
    }

    #[test]
    fn finds_the_pull_requests_in_a_text() {
        let text = r#"{"id":648,"comments":[{"body":"PR aberto: https://github.com/acme/design-hub/pull/13.\nCI verde"},{"body":"[review](https://github.com/org/app/pull/7#issuecomment-1) e https://github.com/acme/design-hub/pull/13"},{"body":"https://github.com/org/app/issues/9"}]}"#;
        assert_eq!(
            pull_requests(text),
            [
                "https://github.com/acme/design-hub/pull/13",
                "https://github.com/org/app/pull/7"
            ]
        );
    }

    #[test]
    fn a_link_with_more_than_a_name_in_it_is_no_pull_request() {
        for bad in ["a&b", "a b", "a\"b", "a'b", "a|b", "a^b", "a%b", "-a"] {
            for link in [
                format!("https://github.com/{bad}/app/pull/1"),
                format!("https://github.com/acme/{bad}/pull/1"),
            ] {
                assert_eq!(pull_requests(&link), Vec::<String>::new(), "{link}");
            }
        }
        assert_eq!(
            pull_requests("Veja (https://github.com/a-c.me_1/my.app-2_x/pull/12), e \"só\"."),
            ["https://github.com/a-c.me_1/my.app-2_x/pull/12"]
        );
    }

    #[test]
    fn scans_agy_conversations_from_daemon_and_disk_with_subagents_and_prs() {
        use std::io::Write;
        use std::net::TcpListener;

        let dir = scratch("agy-scan");
        let work_id = "11111111-2222-3333-4444-555555555555";
        let wait_id = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        let arch_id = "99999999-8888-7777-6666-555555555555";
        let sub_id = "sub00000-1111-2222-3333-444444444444";

        for sub in ["daemon", "annotations", "conversations"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for id in [work_id, wait_id, arch_id, sub_id] {
            fs::create_dir_all(dir.join("brain").join(id).join(".system_generated/logs")).unwrap();
            fs::write(dir.join("conversations").join(format!("{id}.db")), b"").unwrap();
        }
        fs::write(
            dir.join("settings.json"),
            serde_json::json!({"trustedWorkspaces": ["/home/ana/code/fallback"]}).to_string(),
        )
        .unwrap();
        fs::write(
            dir.join("annotations").join(format!("{arch_id}.pbtxt")),
            "title:\"Antiga\" archived:true\n",
        )
        .unwrap();
        fs::write(
            dir.join("annotations").join(format!("{wait_id}.pbtxt")),
            "title:\"Revisão Gemini\"\n",
        )
        .unwrap();
        let hist = [
            serde_json::json!({
                "display": "Implementar agy",
                "timestamp": (now() - 60) * 1000,
                "workspace": "/home/ana/code/deck",
                "conversationId": work_id
            }),
            serde_json::json!({
                "display": "Revisar arquitetura",
                "timestamp": (now() - 120) * 1000,
                "workspace": "/home/ana/code/portal",
                "conversationId": wait_id
            }),
        ];
        fs::write(
            dir.join("history.jsonl"),
            hist.iter().map(|h| format!("{h}\n")).collect::<String>(),
        )
        .unwrap();

        let work_lines = [
            serde_json::json!({
                "step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT",
                "status": "DONE", "created_at": iso(now() - 60), "content": "Abre PR"
            }),
            serde_json::json!({
                "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "status": "DONE", "created_at": iso(now() - 30),
                "model": "gemini-4-neon-xhigh", "output_tokens": 800,
                "tool_calls": [{
                    "name": "run_command",
                    "args": {"CommandLine": "\"gh pr create --fill\"", "toolSummary": "\"Open PR\""}
                }]
            }),
            serde_json::json!({
                "step_index": 2, "source": "MODEL", "type": "GENERIC",
                "status": "DONE", "created_at": iso(now() - 20),
                "content": "Command exited with code 0.\n\nCommand output:\nhttps://github.com/acme/deck/pull/8\n"
            }),
        ];
        fs::write(
            dir.join("brain")
                .join(work_id)
                .join(".system_generated/logs/transcript.jsonl"),
            work_lines
                .iter()
                .map(|l| format!("{l}\n"))
                .collect::<String>(),
        )
        .unwrap();

        let sub_lines = [
            serde_json::json!({
                "step_index": 0, "source": "SYSTEM", "type": "SYSTEM_MESSAGE",
                "status": "DONE", "created_at": iso(now() - 25),
                "content": format!("[Message] sender={work_id} priority=HIGH")
            }),
            serde_json::json!({
                "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "status": "DONE", "created_at": iso(now() - 22),
                "model": "gemini-4-hydrogen-high", "output_tokens": 1200
            }),
        ];
        fs::write(
            dir.join("brain")
                .join(sub_id)
                .join(".system_generated/logs/transcript.jsonl"),
            sub_lines
                .iter()
                .map(|l| format!("{l}\n"))
                .collect::<String>(),
        )
        .unwrap();

        let wait_lines = [serde_json::json!({
            "step_index": 0, "source": "MODEL", "type": "PLANNER_RESPONSE",
            "status": "DONE", "created_at": iso(now() - 10),
            "model": "gemini-4-carbon-high", "output_tokens": 300,
            "tool_calls": [{
                "name": "ask_question",
                "args": {"questions": "[{\"question\":\"Posso prosseguir?\"}]"}
            }]
        })];
        fs::write(
            dir.join("brain")
                .join(wait_id)
                .join(".system_generated/logs/transcript.jsonl"),
            wait_lines
                .iter()
                .map(|l| format!("{l}\n"))
                .collect::<String>(),
        )
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let work_created = iso(now() - 60);
        let work_updated = iso(now() - 5);
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf);
            let body = serde_json::json!({
                "conversations": [
                    {
                        "id": work_id,
                        "metadata": {"createTime": work_created},
                        "annotations": {"title": "Integrar agy no deck"},
                        "state": {"summary": "Implementar agy", "runState": "RUN_STATE_RUNNING", "updateTime": work_updated}
                    }
                ]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes());
        });
        let agy = crate::agy::tests::StandIn::start(&dir);
        fs::write(
            dir.join("daemon").join(format!("cli_{port}.json")),
            serde_json::json!({
                "pid": agy.pid(),
                "httpPort": port,
                "csrfToken": "tok-scan"
            })
            .to_string(),
        )
        .unwrap();

        let mut scanner = Scanner::with_sources(vec![(dir.clone(), Provider::Agy)]);
        let snap = scanner.scan();
        server.join().unwrap();

        let ids: Vec<&str> = snap.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, [work_id, wait_id], "archived and subagent excluded");

        let work = snap.sessions.iter().find(|s| s.id == work_id).unwrap();
        assert_eq!(work.provider, Provider::Agy);
        assert_eq!(work.name, "Integrar agy no deck");
        assert_eq!(work.activity, Activity::Working);
        assert_eq!(work.cwd, PathBuf::from("/home/ana/code/deck"));
        assert_eq!(work.model.as_deref(), Some("gemini-4-neon"));
        assert_eq!(work.effort.as_deref(), Some("xhigh"));
        assert_eq!((work.tokens, work.subagents), (Some(2000), 1200));
        assert_eq!(work.prs, ["https://github.com/acme/deck/pull/8"]);

        let wait = snap.sessions.iter().find(|s| s.id == wait_id).unwrap();
        assert_eq!(wait.name, "Revisão Gemini");
        assert_eq!(wait.activity, Activity::Waiting);
        assert_eq!(wait.needs.as_deref(), Some("Posso prosseguir?"));
        assert_eq!(wait.model.as_deref(), Some("gemini-4-carbon"));
        assert_eq!(wait.effort.as_deref(), Some("high"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_agy_conversation_deleted_leaves_the_list_though_its_transcript_stays() {
        let dir = scratch("agy-deleted");
        let kept = "11111111-2222-3333-4444-000000000001";
        let old_format = "11111111-2222-3333-4444-000000000002";
        let deleted = "11111111-2222-3333-4444-000000000003";
        let deleted_child = "11111111-2222-3333-4444-000000000004";
        let orphan = "11111111-2222-3333-4444-000000000005";

        let conversations = dir.join("conversations");
        fs::create_dir_all(&conversations).unwrap();
        let write_transcript = |id: &str, first: serde_json::Value, tokens: u64| {
            let logs = dir.join("brain").join(id).join(".system_generated/logs");
            fs::create_dir_all(&logs).unwrap();
            let answer = serde_json::json!({
                "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "status": "DONE", "created_at": iso(now() - 30),
                "model": "gemini-4-neon-high", "output_tokens": tokens
            });
            fs::write(
                logs.join("transcript.jsonl"),
                format!("{first}\n{answer}\n"),
            )
            .unwrap();
        };
        let asked = || {
            serde_json::json!({
                "step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT",
                "status": "DONE", "created_at": iso(now() - 60), "content": "Arruma os testes"
            })
        };
        let sent_by = |parent: &str| {
            serde_json::json!({
                "step_index": 0, "source": "SYSTEM", "type": "SYSTEM_MESSAGE",
                "status": "DONE", "created_at": iso(now() - 60),
                "content": format!("[Message] sender={parent} priority=HIGH")
            })
        };
        write_transcript(kept, asked(), 500);
        write_transcript(old_format, asked(), 100);
        write_transcript(deleted, asked(), 900);
        write_transcript(deleted_child, sent_by(kept), 70);
        write_transcript(orphan, sent_by(deleted), 30);
        for file in [
            format!("{kept}.db"),
            format!("{old_format}.pb"),
            format!("{deleted}.db"),
        ] {
            fs::write(conversations.join(file), b"").unwrap();
        }
        // What `agy conversations clean` does: the file goes, `brain/<id>` stays.
        fs::remove_file(conversations.join(format!("{deleted}.db"))).unwrap();

        let mut scanner = Scanner::with_sources(vec![(dir.clone(), Provider::Agy)]);
        let snap = scanner.scan();

        let mut ids: Vec<&str> = snap.sessions.iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            [kept, old_format],
            "the deleted one and its subagent are out"
        );
        let parent = snap.sessions.iter().find(|s| s.id == kept).unwrap();
        assert_eq!(
            parent.subagents, 70,
            "a deleted subagent's tokens still count"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_idle_parent_with_running_subagents_or_grandchildren_reports_working() {
        use std::io::Write;
        use std::net::TcpListener;

        let dir = scratch("agy-subagent-working");
        let parent_direct = "11111111-aaaa-bbbb-cccc-000000000001";
        let child_running = "22222222-aaaa-bbbb-cccc-000000000002";
        let parent_nested = "33333333-aaaa-bbbb-cccc-000000000003";
        let child_idle = "44444444-aaaa-bbbb-cccc-000000000004";
        let grandchild_running = "55555555-aaaa-bbbb-cccc-000000000005";
        let parent_quiet = "66666666-aaaa-bbbb-cccc-000000000006";
        let child_done = "77777777-aaaa-bbbb-cccc-000000000007";

        for sub in ["daemon", "annotations", "conversations"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for id in [
            parent_direct,
            child_running,
            parent_nested,
            child_idle,
            grandchild_running,
            parent_quiet,
            child_done,
        ] {
            fs::create_dir_all(dir.join("brain").join(id).join(".system_generated/logs")).unwrap();
            fs::write(dir.join("conversations").join(format!("{id}.db")), b"").unwrap();
        }

        let write_transcript = |id: &str, lines: &[serde_json::Value]| {
            fs::write(
                dir.join("brain")
                    .join(id)
                    .join(".system_generated/logs/transcript.jsonl"),
                lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
            )
            .unwrap();
        };

        let old_ts = now() - 300;
        let fresh_ts = now() - 5;
        let long_brief = "briefing detalhado ".repeat(350); // > 6 KB line 1

        write_transcript(
            parent_direct,
            &[serde_json::json!({
                "step_index": 0, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "status": "DONE", "created_at": iso(old_ts),
                "model": "gemini-4-neon-xhigh", "output_tokens": 500,
                "content": "Subi o subagente"
            })],
        );
        write_transcript(
            child_running,
            &[
                serde_json::json!({
                    "step_index": 0, "source": "SYSTEM", "type": "SYSTEM_MESSAGE",
                    "status": "DONE", "created_at": iso(old_ts),
                    "content": format!("[Message] sender={parent_direct} priority=HIGH {long_brief}")
                }),
                serde_json::json!({
                    "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                    "status": "DONE", "created_at": iso(fresh_ts),
                    "model": "gemini-4-neon-high", "output_tokens": 1100
                }),
            ],
        );

        write_transcript(
            parent_nested,
            &[serde_json::json!({
                "step_index": 0, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "status": "DONE", "created_at": iso(old_ts),
                "model": "gemini-4-neon-xhigh", "output_tokens": 400
            })],
        );
        write_transcript(
            child_idle,
            &[
                serde_json::json!({
                    "step_index": 0, "source": "SYSTEM", "type": "SYSTEM_MESSAGE",
                    "status": "DONE", "created_at": iso(old_ts),
                    "content": format!("[Message] sender={parent_nested} priority=HIGH")
                }),
                serde_json::json!({
                    "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                    "status": "DONE", "created_at": iso(old_ts),
                    "model": "gemini-4-neon-high", "output_tokens": 300
                }),
            ],
        );
        write_transcript(
            grandchild_running,
            &[
                serde_json::json!({
                    "step_index": 0, "source": "SYSTEM", "type": "SYSTEM_MESSAGE",
                    "status": "DONE", "created_at": iso(fresh_ts),
                    "content": format!("[Message] sender={child_idle} priority=HIGH")
                }),
                serde_json::json!({
                    "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                    "status": "DONE", "created_at": iso(fresh_ts),
                    "model": "gemini-4-carbon-high", "output_tokens": 700
                }),
            ],
        );

        write_transcript(
            parent_quiet,
            &[serde_json::json!({
                "step_index": 0, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "status": "DONE", "created_at": iso(old_ts),
                "model": "gemini-4-carbon-high", "output_tokens": 200
            })],
        );
        write_transcript(
            child_done,
            &[serde_json::json!({
                "step_index": 0, "source": "SYSTEM", "type": "SYSTEM_MESSAGE",
                "status": "DONE", "created_at": iso(old_ts),
                "content": format!("[Message] sender={parent_quiet} priority=HIGH")
            })],
        );

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let old_iso = iso(old_ts);
        let fresh_iso = iso(fresh_ts);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_server = stop.clone();
        // Handle top-level ListConversations + parentConversationId child queries.
        let server = std::thread::spawn(move || {
            while let Ok((mut sock, _)) = listener.accept() {
                if stop_server.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("{}");
                let parsed: serde_json::Value =
                    serde_json::from_str(body_str).unwrap_or_else(|_| serde_json::json!({}));
                let parent_filter = parsed["parentConversationId"].as_str();
                let body = match parent_filter {
                    None => serde_json::json!({
                        "conversations": [
                            {
                                "id": parent_direct,
                                "metadata": {"createTime": old_iso},
                                "annotations": {"title": "Leme"},
                                "state": {"runState": "RUN_STATE_IDLE", "updateTime": old_iso}
                            },
                            {
                                "id": parent_nested,
                                "metadata": {"createTime": old_iso},
                                "annotations": {"title": "Nested"},
                                "state": {"runState": "RUN_STATE_IDLE", "updateTime": old_iso}
                            },
                            {
                                "id": parent_quiet,
                                "metadata": {"createTime": old_iso},
                                "annotations": {"title": "Quiet"},
                                "state": {"runState": "RUN_STATE_IDLE", "updateTime": old_iso}
                            }
                        ]
                    }),
                    Some(p) if p == parent_direct => serde_json::json!({
                        "conversations": [{
                            "id": child_running,
                            "metadata": {"parentConversationId": parent_direct},
                            "state": {"runState": "RUN_STATE_RUNNING", "updateTime": fresh_iso}
                        }]
                    }),
                    Some(p) if p == parent_nested => serde_json::json!({
                        "conversations": [{
                            "id": child_idle,
                            "metadata": {"parentConversationId": parent_nested},
                            "state": {"runState": "RUN_STATE_IDLE", "updateTime": old_iso}
                        }]
                    }),
                    Some(p) if p == child_idle => serde_json::json!({
                        "conversations": [{
                            "id": grandchild_running,
                            "metadata": {"parentConversationId": child_idle},
                            "state": {"runState": "RUN_STATE_RUNNING", "updateTime": fresh_iso}
                        }]
                    }),
                    Some(p) if p == parent_quiet => serde_json::json!({
                        "conversations": [{
                            "id": child_done,
                            "metadata": {"parentConversationId": parent_quiet},
                            "state": {"runState": "RUN_STATE_IDLE", "updateTime": old_iso}
                        }]
                    }),
                    _ => serde_json::json!({"conversations": []}),
                }
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes());
            }
        });

        let agy = crate::agy::tests::StandIn::start(&dir);
        fs::write(
            dir.join("daemon").join(format!("cli_{port}.json")),
            serde_json::json!({
                "pid": agy.pid(),
                "httpPort": port,
                "csrfToken": "tok-sub"
            })
            .to_string(),
        )
        .unwrap();

        let mut scanner = Scanner::with_sources(vec![(dir.clone(), Provider::Agy)]);
        let snap = scanner.scan();
        drop(agy);
        stop.store(true, std::sync::atomic::Ordering::Release);
        let _ = std::net::TcpStream::connect(("127.0.0.1", port));
        server.join().unwrap();

        let mut ids: Vec<&str> = snap.sessions.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        assert_eq!(
            ids,
            [parent_direct, parent_nested, parent_quiet],
            "all direct (>4 KB prompt) and nested subagents must be excluded from top-level"
        );

        let direct = snap
            .sessions
            .iter()
            .find(|s| s.id == parent_direct)
            .unwrap();
        assert_eq!(direct.activity, Activity::Working);
        assert_eq!(direct.updated, fresh_ts);
        assert_eq!((direct.tokens, direct.subagents), (Some(1600), 1100));
        assert!(direct.process.is_some());

        let nested = snap
            .sessions
            .iter()
            .find(|s| s.id == parent_nested)
            .unwrap();
        assert_eq!(nested.activity, Activity::Working);
        assert_eq!(nested.updated, fresh_ts);
        assert_eq!((nested.tokens, nested.subagents), (Some(1400), 1000));
        assert_eq!(nested.detail.as_deref(), Some("1 subagente rodando"));

        let quiet = snap.sessions.iter().find(|s| s.id == parent_quiet).unwrap();
        assert_eq!(quiet.activity, Activity::Idle);

        let _ = fs::remove_dir_all(&dir);
    }
}
