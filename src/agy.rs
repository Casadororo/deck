//! Antigravity CLI (`agy` / Gemini) integration: discovers local `agy` app data directories
//! (`~/.gemini/antigravity-cli`, `~/.gemini/antigravity-cli-*`, or `$ANTIGRAVITY_APP_DATA_DIR`),
//! reads live conversation state from running `agy` daemons via `ConversationService` over local
//! HTTP+JSON, reads saved conversations, annotations, workspace history and transcripts directly
//! from disk, queries quota limits with `agy usage --json`, and starts, renames, resumes or
//! archives `agy` conversations on demand.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sysinfo::System;

use crate::fleet::{Usage, Window};
use crate::scan::{Activity, parse_iso};

/// Which agent CLI owns an account and its sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Provider {
    #[default]
    Claude,
    /// Google Antigravity CLI (`agy`, Gemini models).
    Agy,
}

impl Provider {
    /// Human-readable name for panels and messages.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Agy => "agy",
        }
    }

    /// Serialized key in deck's `killed` file.
    pub fn key(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Agy => "agy",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "agy" | "gemini" => Provider::Agy,
            _ => Provider::Claude,
        }
    }
}

/// The Gemini / Antigravity models offered in the new-session box, passed to `agy --model`.
pub const MODELS: [&str; 6] = [
    "gemini-4-neon",
    "gemini-4-carbon",
    "gemini-4-hydrogen",
    "gemini-helium",
    "gemini-pro-orchestrator-neon",
    "gemini-pro-orchestrator",
];

/// Friendly descriptions beside each model in the new-session select dropdown.
pub fn model_detail(model: &str) -> &'static str {
    match model {
        "gemini-4-neon" => "Gemini 4 Neon",
        "gemini-4-carbon" => "Gemini 4 Carbon",
        "gemini-4-hydrogen" => "Gemini 4 Hydrogen",
        "gemini-helium" => "Gemini Helium",
        "gemini-pro-orchestrator-neon" => "Orchestrator Neon",
        "gemini-pro-orchestrator" => "Orchestrator Carbon",
        _ => "",
    }
}

/// Strips the Windows extended-length verbatim prefix (`\\?\C:\...`) returned by
/// `fs::canonicalize`, leaving normal drive paths clean for display, `tilde()`, and child
/// environment variables.
pub fn clean_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            if rest.as_bytes().get(1) == Some(&b':') {
                return PathBuf::from(rest);
            }
            if let Some(unc) = rest.strip_prefix("UNC\\") {
                return PathBuf::from(format!(r"\\{unc}"));
            }
        }
    }
    path
}

/// The user's home directory, checking `HOME` first (so Unix and test overrides work) and
/// `USERPROFILE` on Windows.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|home| !home.is_empty()))
        .map(PathBuf::from)
}

/// `~/.gemini/antigravity-cli`, the default directory `agy` uses without `ANTIGRAVITY_APP_DATA_DIR`.
pub fn default_dir() -> Option<PathBuf> {
    Some(home_dir()?.join(".gemini").join("antigravity-cli"))
}

pub fn is_default_dir(dir: &Path) -> bool {
    let Some(default) = default_dir() else {
        return false;
    };
    dir == default
        || dir
            .canonicalize()
            .ok()
            .zip(default.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
}

/// Discovers local Antigravity CLI directories: `$ANTIGRAVITY_APP_DATA_DIR`,
/// `$ANTIGRAVITY_DATA_DIR`, `~/.gemini/antigravity-cli`, and any `~/.gemini/antigravity-cli-*`
/// containing conversations, brain logs, daemons or settings.
pub fn dirs() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for var in ["ANTIGRAVITY_APP_DATA_DIR", "ANTIGRAVITY_DATA_DIR"] {
        if let Some(dir) = std::env::var_os(var).filter(|dir| !dir.is_empty()) {
            let path = PathBuf::from(dir);
            if looks_like_agy_dir(&path) {
                candidates.push(path);
            }
        }
    }
    if let Some(home) = home_dir() {
        let gemini = home.join(".gemini");
        let mut found: Vec<PathBuf> = fs::read_dir(&gemini)
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        found.retain(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            (name == "antigravity-cli" || name.starts_with("antigravity-cli-"))
                && looks_like_agy_dir(path)
        });
        found.sort();
        candidates.extend(found);
    }
    let mut unique: Vec<PathBuf> = Vec::new();
    for dir in candidates {
        let real = clean_path(dir.canonicalize().unwrap_or(dir));
        if !unique.contains(&real) {
            unique.push(real);
        }
    }
    unique
}

fn looks_like_agy_dir(path: &Path) -> bool {
    path.is_dir()
        && (path.join("conversations").is_dir()
            || path.join("brain").is_dir()
            || path.join("daemon").is_dir()
            || path.join("settings.json").is_file())
}

/// Label for an `agy` account directory: `"agy"` for `antigravity-cli`, `"agy-2"` for
/// `antigravity-cli-2`, or the folder's name otherwise.
pub fn account_label(dir: &Path) -> String {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    if name == "antigravity-cli" {
        "agy".to_string()
    } else if let Some(rest) = name.strip_prefix("antigravity-cli-") {
        format!("agy-{rest}")
    } else {
        name.to_string()
    }
}

/// Applies `ANTIGRAVITY_APP_DATA_DIR` to a `std::process::Command` when `dir` is non-default.
pub fn apply_env(cmd: &mut Command, dir: &Path) {
    if is_default_dir(dir) {
        cmd.env_remove("ANTIGRAVITY_APP_DATA_DIR");
    } else {
        cmd.env("ANTIGRAVITY_APP_DATA_DIR", dir);
    }
}

/// Applies `ANTIGRAVITY_APP_DATA_DIR` to a `portable_pty::CommandBuilder` when `dir` is
/// non-default.
pub fn apply_pty_env(cmd: &mut portable_pty::CommandBuilder, dir: &Path) {
    if is_default_dir(dir) {
        cmd.env_remove("ANTIGRAVITY_APP_DATA_DIR");
    } else {
        cmd.env("ANTIGRAVITY_APP_DATA_DIR", dir);
    }
}

/// A running `agy` local CLI language server daemon discovered in `<agy_dir>/daemon/*.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daemon {
    pub pid: u64,
    pub port: u16,
    pub csrf_token: String,
}

/// Live daemons in `<dir>/daemon/*.json` whose PIDs are an `agy` running on this machine,
/// prioritizing the shared `cli-server.json` daemon first and most recently written next,
/// deduplicated by `(pid, port)`.
pub fn daemons(dir: &Path, system: &System) -> Vec<Daemon> {
    let mut entries: Vec<(bool, std::time::SystemTime, Daemon)> = fs::read_dir(dir.join("daemon"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                return None;
            }
            let value: Value = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
            let pid = value["pid"].as_u64()?;
            let port_raw = value["httpPort"]
                .as_u64()
                .or_else(|| value["port"].as_u64())?;
            let port = u16::try_from(port_raw).ok()?;
            let csrf_token = value["csrfToken"].as_str()?.to_string();
            if port == 0 || csrf_token.is_empty() {
                return None;
            }
            // A daemon file that outlived its agy may name a PID that is another program's now.
            crate::agents::identity_for(system, pid, Provider::Agy)?;
            let is_shared = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == "cli-server.json");
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            Some((
                is_shared,
                mtime,
                Daemon {
                    pid,
                    port,
                    csrf_token,
                },
            ))
        })
        .collect();
    entries.sort_by(|(a_shared, a_time, _), (b_shared, b_time, _)| {
        b_shared.cmp(a_shared).then_with(|| b_time.cmp(a_time))
    });
    let mut seen: HashSet<(u64, u16)> = HashSet::new();
    entries
        .into_iter()
        .filter_map(|(_, _, daemon)| seen.insert((daemon.pid, daemon.port)).then_some(daemon))
        .collect()
}

/// Whether the shared local `agy` CLI server (`<dir>/daemon/cli-server.json`) is currently
/// accepting connections on localhost.
pub fn server_running(dir: &Path) -> bool {
    let path = dir.join("daemon").join("cli-server.json");
    let Ok(bytes) = fs::read(&path) else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let Some(port) = value["port"]
        .as_u64()
        .or_else(|| value["httpPort"].as_u64())
        .and_then(|p| u16::try_from(p).ok())
        .filter(|&p| p != 0)
    else {
        return false;
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok()
}

/// Ensures the detached shared local `agy` CLI server (`agy server start`) is running for `dir`
/// so conversations launched with `agy --server` keep working even after deck closes or restarts.
/// Returns `true` when the shared server is reachable and `--server` can be passed safely.
pub fn ensure_server(agy: &str, dir: &Path) -> bool {
    if server_running(dir) {
        return true;
    }
    if !looks_like_agy_dir(dir) {
        return false;
    }
    let mut cmd = Command::new(agy);
    cmd.args(["server", "start"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apply_env(&mut cmd, dir);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return false;
                }
                break;
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return server_running(dir);
            }
        }
    }
    let ready_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < ready_deadline {
        if server_running(dir) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    server_running(dir)
}

/// Calls `product.v1.ConversationService/<method>` on a local `agy` daemon over HTTP/1.1 using
/// plain `TcpStream` (zero subprocesses, cross-platform).
pub fn rpc(
    daemon: &Daemon,
    method: &str,
    body: &Value,
    timeout: Duration,
) -> Result<Value, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], daemon.port));
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("agy daemon {}: {e}", daemon.port))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let payload = body.to_string();
    let request = format!(
        "POST /product.v1.ConversationService/{method} HTTP/1.1\r\n\
         Host: 127.0.0.1:{}\r\n\
         Content-Type: application/json\r\n\
         Connect-Protocol-Version: 1\r\n\
         x-antigravity-csrf-token: {}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n\
         {payload}",
        daemon.port,
        daemon.csrf_token,
        payload.len()
    );
    stream
        .write_all(request.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|e| format!("agy rpc {method}: {e}"))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("agy rpc {method}: {e}"))?;
    let (status, response_body) = parse_http_response(&raw)?;
    if !(200..300).contains(&status) {
        let message = serde_json::from_slice::<Value>(&response_body)
            .ok()
            .and_then(|v| v["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(format!("agy {method}: {message}"));
    }
    serde_json::from_slice(&response_body).map_err(|e| format!("agy {method}: {e}"))
}

/// Parses an HTTP/1.1 response into `(status_code, body_bytes)`, supporting both plain and
/// `Transfer-Encoding: chunked` bodies.
fn parse_http_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "resposta HTTP inválida do agy".to_string())?;
    let head = std::str::from_utf8(&raw[..split])
        .map_err(|_| "cabeçalho HTTP inválido do agy".to_string())?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "status HTTP ausente na resposta do agy".to_string())?;
    let chunked = head.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    let rest = &raw[split + 4..];
    let body = if chunked {
        decode_chunked(rest)?
    } else {
        rest.to_vec()
    };
    Ok((status, body))
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") {
        let size_str = std::str::from_utf8(&data[..crlf])
            .map_err(|_| "chunk inválido do agy".to_string())?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| "tamanho de chunk inválido do agy".to_string())?;
        data = &data[crlf + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            out.extend_from_slice(data);
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}

/// Live conversation state returned by `ConversationService/ListConversations`.
#[derive(Clone, Debug)]
pub struct LiveConversation {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub run_state: String,
    pub archived: bool,
    pub created: Option<u64>,
    pub updated: Option<u64>,
    pub pid: u64,
    /// Number of descendant subagent conversations currently running/cancelling under this
    /// top-level conversation while the parent itself may be idle waiting for their replies.
    pub active_subagents: usize,
    /// Most recent `updateTime` among currently running descendant subagents, if any.
    pub subagent_updated: Option<u64>,
}

/// Top-level live conversations plus any `child_id -> parent_id` links observed from the daemon.
#[derive(Clone, Debug, Default)]
pub struct LiveSnapshot {
    pub conversations: HashMap<String, LiveConversation>,
    pub parents: HashMap<String, String>,
}

/// Maximum number of top-level idle conversations per daemon checked for running subagents (in
/// addition to any conversation already known to have subagents on disk).
const MAX_IDLE_PARENT_QUERIES: usize = 30;
/// Maximum descendant depth traversed when looking for running subagents (`parent -> child -> ...`).
const MAX_SUBAGENT_DEPTH: usize = 4;
/// Maximum child `ListConversations` RPCs issued under a single top-level conversation per scan.
const MAX_SUBAGENT_QUERIES_PER_ROOT: usize = 16;

fn is_running_state(state: &str) -> bool {
    matches!(state, "RUN_STATE_RUNNING" | "RUN_STATE_CANCELLING")
}

/// Queries live daemons of `dir` for non-archived top-level conversations, and when
/// `check_subagents` is true, also inspects child/descendant subagents of idle conversations via
/// `ListConversations(parentConversationId)` so a parent waiting on a running subagent still
/// reports as working.
pub fn list_conversations(
    dir: &Path,
    system: &System,
    timeout: Duration,
    known_parents: &HashSet<String>,
    check_subagents: bool,
    now: u64,
) -> LiveSnapshot {
    let mut found: HashMap<String, LiveConversation> = HashMap::new();
    let mut parents: HashMap<String, String> = HashMap::new();
    let mut inline_children: Vec<(String, String, String, Option<u64>, u64)> = Vec::new();
    let mut daemon_roots: Vec<(Daemon, Vec<String>)> = Vec::new();

    for daemon in daemons(dir, system) {
        let mut page_token = String::new();
        let mut roots = Vec::new();
        let mut root_seen: HashSet<String> = HashSet::new();
        for _ in 0..5 {
            let mut req = json!({ "pageSize": 100, "includeArchived": false });
            if !page_token.is_empty() {
                req["pageToken"] = Value::String(page_token.clone());
            }
            let Ok(resp) = rpc(&daemon, "ListConversations", &req, timeout) else {
                break;
            };
            let Some(list) = resp["conversations"].as_array() else {
                break;
            };
            for item in list {
                let Some(id) = item["id"].as_str().filter(|id| !id.is_empty()) else {
                    continue;
                };
                let run_state = item["state"]["runState"]
                    .as_str()
                    .unwrap_or("RUN_STATE_IDLE")
                    .to_string();
                let updated = item["state"]["updateTime"].as_str().and_then(parse_iso);
                if let Some(parent) = item["metadata"]["parentConversationId"]
                    .as_str()
                    .filter(|parent| !parent.is_empty())
                {
                    parents.insert(id.to_string(), parent.to_string());
                    inline_children.push((
                        id.to_string(),
                        parent.to_string(),
                        run_state,
                        updated,
                        daemon.pid,
                    ));
                    continue;
                }
                if root_seen.insert(id.to_string()) {
                    roots.push(id.to_string());
                }
                let conv = LiveConversation {
                    title: clean_text(&item["annotations"], "title"),
                    summary: clean_text(&item["state"], "summary"),
                    run_state,
                    archived: item["annotations"]["archived"].as_bool().unwrap_or(false),
                    created: item["metadata"]["createTime"].as_str().and_then(parse_iso),
                    updated,
                    pid: daemon.pid,
                    active_subagents: 0,
                    subagent_updated: None,
                };
                match found.get(id) {
                    Some(existing)
                        if is_running_state(&existing.run_state)
                            && !is_running_state(&conv.run_state) => {}
                    Some(existing)
                        if existing.run_state == conv.run_state
                            && existing.updated > conv.updated => {}
                    _ => {
                        found.insert(id.to_string(), conv);
                    }
                }
            }
            match resp["nextPageToken"]
                .as_str()
                .filter(|token| !token.is_empty())
            {
                Some(next) => page_token = next.to_string(),
                None => break,
            }
        }
        if !roots.is_empty() {
            daemon_roots.push((daemon, roots));
        }
    }

    let mut counted_active: HashSet<(String, String)> = HashSet::new();

    // Roll up any child conversations that appeared directly in top-level responses.
    for (child_id, parent_id, run_state, updated, pid) in inline_children {
        if !is_running_state(&run_state) {
            continue;
        }
        let mut root_id = parent_id;
        let mut hops = 0usize;
        while hops < 16 {
            let Some(next) = parents.get(&root_id) else {
                break;
            };
            if next == &root_id {
                break;
            }
            root_id = next.clone();
            hops += 1;
        }
        if counted_active.insert((root_id.clone(), child_id))
            && let Some(root) = found.get_mut(&root_id)
        {
            root.active_subagents += 1;
            root.subagent_updated = match (root.subagent_updated, updated) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            if !is_running_state(&root.run_state) {
                root.pid = pid;
            }
        }
    }

    // `ListConversations` omits child subagent conversations unless queried with
    // `parentConversationId`. For idle top-level conversations, check whether any child or
    // descendant subagent is currently running.
    if check_subagents {
        for (daemon, roots) in daemon_roots {
            let mut idle_checked = 0usize;
            for root_id in roots {
                let already_running = found
                    .get(&root_id)
                    .is_some_and(|conv| is_running_state(&conv.run_state));
                if already_running {
                    continue;
                }
                let known = known_parents.contains(&root_id);
                if !known {
                    if idle_checked >= MAX_IDLE_PARENT_QUERIES {
                        continue;
                    }
                    idle_checked += 1;
                }
                let mut queue: VecDeque<(String, usize)> = VecDeque::from([(root_id.clone(), 0)]);
                let mut seen: HashSet<String> = HashSet::from([root_id.clone()]);
                let mut queries = 0usize;
                while let Some((parent_id, depth)) = queue.pop_front() {
                    if depth >= MAX_SUBAGENT_DEPTH || queries >= MAX_SUBAGENT_QUERIES_PER_ROOT {
                        break;
                    }
                    queries += 1;
                    let req = json!({
                        "parentConversationId": parent_id,
                        "pageSize": 100,
                        "includeArchived": false,
                    });
                    let Ok(resp) = rpc(&daemon, "ListConversations", &req, timeout) else {
                        break;
                    };
                    let Some(children) = resp["conversations"].as_array() else {
                        break;
                    };
                    for child in children {
                        let Some(child_id) = child["id"].as_str().filter(|id| !id.is_empty())
                        else {
                            continue;
                        };
                        parents
                            .entry(child_id.to_string())
                            .or_insert_with(|| parent_id.clone());
                        if !seen.insert(child_id.to_string()) {
                            continue;
                        }
                        let child_state = child["state"]["runState"]
                            .as_str()
                            .unwrap_or("RUN_STATE_IDLE");
                        let child_updated =
                            child["state"]["updateTime"].as_str().and_then(parse_iso);
                        let running = is_running_state(child_state);
                        if running
                            && counted_active.insert((root_id.clone(), child_id.to_string()))
                            && let Some(root) = found.get_mut(&root_id)
                        {
                            root.active_subagents += 1;
                            root.subagent_updated = match (root.subagent_updated, child_updated) {
                                (Some(a), Some(b)) => Some(a.max(b)),
                                (a, b) => a.or(b),
                            };
                            if !is_running_state(&root.run_state) {
                                root.pid = daemon.pid;
                            }
                        }
                        // Descend into children that are running, already known to have
                        // subagents on disk, or updated in the last minute (newly spawned
                        // grandchild whose transcript may not exist on disk yet).
                        let maybe_has_children = running
                            || known_parents.contains(child_id)
                            || child_updated.is_some_and(|ts| now.saturating_sub(ts) <= 60);
                        if depth + 1 < MAX_SUBAGENT_DEPTH && maybe_has_children {
                            queue.push_back((child_id.to_string(), depth + 1));
                        }
                    }
                }
            }
        }
    }

    LiveSnapshot {
        conversations: found,
        parents,
    }
}

/// Calls `ConversationService/UpdateConversation` on the first reachable live daemon of `dir`.
pub fn update_conversation(dir: &Path, id: &str, annotations: Value) -> Result<(), String> {
    let system = crate::agents::processes();
    let live = daemons(dir, &system);
    if live.is_empty() {
        return Err("nenhum servidor agy ativo encontrado".into());
    }
    let body = json!({
        "conversationId": id,
        "annotations": annotations,
    });
    let mut last_err = String::new();
    for daemon in &live {
        match rpc(daemon, "UpdateConversation", &body, Duration::from_secs(3)) {
            Ok(_) => return Ok(()),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

/// Renames an `agy` conversation: via a live daemon's `UpdateConversation` RPC when running, or
/// by updating `annotations/<id>.pbtxt` when no daemon is active.
pub fn rename(dir: &Path, id: &str, name: &str) -> Result<(), String> {
    if update_conversation(dir, id, json!({ "title": name })).is_ok() {
        return Ok(());
    }
    let path = dir.join("annotations").join(format!("{id}.pbtxt"));
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let updated = set_pbtxt_title(&existing, name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("annotations: {e}"))?;
    }
    fs::write(&path, updated).map_err(|e| format!("annotations: {e}"))
}

/// Archives an `agy` conversation via `UpdateConversation` (returning `Ok(true)` so deck can
/// recover it with `X`), or falls back to `agy conversations clean --yes <id>` when no daemon is
/// active (returning `Ok(false)` since clean deletes permanently).
pub fn archive_or_clean(agy: &str, dir: &Path, id: &str) -> Result<bool, String> {
    if update_conversation(dir, id, json!({ "archived": true })).is_ok() {
        return Ok(true);
    }
    clean_conversation(agy, dir, id).map(|()| false)
}

/// Unarchives a previously archived `agy` conversation.
pub fn unarchive(dir: &Path, id: &str) -> Result<(), String> {
    if update_conversation(dir, id, json!({ "archived": false })).is_ok() {
        return Ok(());
    }
    let path = dir.join("annotations").join(format!("{id}.pbtxt"));
    if let Ok(text) = fs::read_to_string(&path) {
        let updated = text
            .replace("archived:true", "archived:false")
            .replace("archived: true", "archived: false");
        fs::write(&path, updated).map_err(|e| format!("annotations: {e}"))?;
    }
    Ok(())
}

/// Runs `agy conversations clean --yes <id>`.
pub fn clean_conversation(agy: &str, dir: &Path, id: &str) -> Result<(), String> {
    run_sync(agy, &["conversations", "clean", "--yes", id], dir, None).map(|_| ())
}

/// Starts a new `agy` conversation in background via `agy [--server] -p <prompt> --model <model>
/// [--effort <effort>]` in `cwd`. Waits briefly to catch immediate startup failures, then detaches
/// so the turn continues running in the background while deck tracks it.
pub fn new_session(
    agy: &str,
    dir: &Path,
    cwd: &Path,
    model: &str,
    effort: Option<&str>,
    prompt: &str,
) -> Result<String, String> {
    let mut args = Vec::new();
    if ensure_server(agy, dir) {
        args.push("--server");
    }
    args.extend(["-p", prompt, "--model", model]);
    if let Some(effort) = effort {
        args.extend(["--effort", effort]);
    }
    spawn_background(agy, &args, dir, cwd, "sessão agy iniciada em background")
}

/// Continues an `agy` conversation in background via `agy [--server] --conversation <id> -p
/// continue`.
pub fn continue_session(
    agy: &str,
    dir: &Path,
    cwd: &Path,
    session: &str,
) -> Result<String, String> {
    let cwd = cwd.ancestors().find(|at| at.is_dir()).unwrap_or(cwd);
    let short: String = session.chars().take(8).collect();
    let mut args = Vec::new();
    if ensure_server(agy, dir) {
        args.push("--server");
    }
    args.extend(["--conversation", session, "-p", "continue"]);
    spawn_background(agy, &args, dir, cwd, &format!("{short} retomada no agy"))
}

fn spawn_background(
    agy: &str,
    args: &[&str],
    dir: &Path,
    cwd: &Path,
    ok_msg: &str,
) -> Result<String, String> {
    let mut cmd = Command::new(agy);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    apply_env(&mut cmd, dir);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("agy: {e}"))?;
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if status.success() {
                return Ok(ok_msg.to_string());
            }
            let mut said = String::new();
            if let Some(mut err) = child.stderr.take() {
                let _ = err.read_to_string(&mut said);
            }
            let first = said.lines().map(str::trim).find(|line| !line.is_empty());
            return Err(match first {
                Some(line) => format!("agy: {line}"),
                None => format!("agy saiu com {status}"),
            });
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Drain stderr in a background thread so the detached child never blocks on a full pipe,
    // and reap it when it finishes.
    let _ = std::thread::Builder::new()
        .name("deck-agy-bg".into())
        .spawn(move || {
            let _ = child.wait_with_output();
        });
    Ok(ok_msg.to_string())
}

/// Runs an `agy` subcommand synchronously with a 15-second timeout.
pub fn run_sync(
    agy: &str,
    args: &[&str],
    dir: &Path,
    cwd: Option<&Path>,
) -> Result<String, String> {
    let what = args.iter().take(2).copied().collect::<Vec<_>>().join(" ");
    let mut cmd = Command::new(agy);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    apply_env(&mut cmd, dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("agy {what}: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("agy {what} não respondeu em 15 s"));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    if status.success() {
        return Ok(out);
    }
    let mut err = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut err);
    }
    err.push_str(&out);
    let said = err.lines().map(str::trim).find(|line| !line.is_empty());
    Err(match said {
        Some(said) => format!("agy {what}: {said}"),
        None => format!("agy {what} saiu com {status}"),
    })
}

/// Queries the signed-in account email using `agy login --status`.
pub fn ask_email(agy: &str, dir: &Path) -> Option<String> {
    let out = run_sync(agy, &["login", "--status"], dir, None).ok()?;
    parse_login_status(&out)
}

/// Parses `"Signed in as user@example.com (Google OAuth)."` from `agy login --status`.
pub fn parse_login_status(text: &str) -> Option<String> {
    let after = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Signed in as "))?;
    let email = after
        .split_whitespace()
        .next()?
        .trim_end_matches(['.', ',']);
    (!email.is_empty() && email.contains('@')).then(|| email.to_string())
}

/// Queries quota limits using `agy usage --json`. Returns `(usage_result, retry_after_secs)`.
pub fn ask_usage(agy: &str, dir: &Path, now: u64) -> (Result<Usage, String>, u64) {
    let out = match run_sync(agy, &["usage", "--json"], dir, None) {
        Ok(out) => out,
        Err(err) => {
            let why = if err.contains("not found") || err.contains("No such file") {
                "agy não encontrado".into()
            } else if err.contains("429") || err.to_lowercase().contains("rate") {
                return (Err("muitos pedidos ao agy".into()), 900);
            } else if err.to_lowercase().contains("sign in")
                || err.to_lowercase().contains("login")
                || err.to_lowercase().contains("auth")
            {
                "sem login no agy".into()
            } else {
                "sem resposta do agy usage".into()
            };
            return (Err(why), 300);
        }
    };
    let parsed = serde_json::from_str::<Value>(&out)
        .ok()
        .and_then(|value| parse_usage(&value, now));
    match parsed {
        Some(usage) => (Ok(usage), 300),
        None => (Err("resposta sem o uso".into()), 300),
    }
}

/// Parses `agy usage --json` output into deck's `Usage` (5-hour and weekly windows).
/// Prefers the `"Gemini Models"` quota group (falling back to the first group with buckets).
pub fn parse_usage(body: &Value, as_of: u64) -> Option<Usage> {
    let groups = body["command"]["data"]["groups"]
        .as_array()
        .or_else(|| body["data"]["groups"].as_array())
        .or_else(|| body["groups"].as_array())?;
    let group = groups
        .iter()
        .find(|g| {
            g["name"]
                .as_str()
                .is_some_and(|name| name.to_ascii_lowercase().contains("gemini"))
        })
        .or_else(|| groups.first())?;
    let buckets = group["buckets"].as_array()?;
    let mut session = None;
    let mut week = None;
    for bucket in buckets {
        let remaining = bucket["remaining_fraction"].as_f64()?;
        let used = ((1.0 - remaining) * 100.0).clamp(0.0, 100.0);
        let resets_at = bucket["reset_time"]
            .as_str()
            .filter(|s| !s.is_empty())
            .and_then(parse_iso);
        let window = Window { used, resets_at };
        let kind = bucket["window"].as_str().unwrap_or_default();
        let id = bucket["id"].as_str().unwrap_or_default();
        if kind == "5h" || id.ends_with("-5h") {
            session = Some(window);
        } else if kind == "weekly" || kind == "7d" || id.ends_with("-weekly") {
            week = Some(window);
        }
    }
    (session.is_some() || week.is_some()).then_some(Usage {
        session,
        week,
        as_of,
    })
}

/// Parsed fields of `<agy_dir>/annotations/<id>.pbtxt`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Annotation {
    pub title: Option<String>,
    pub archived: bool,
}

pub fn read_annotation(path: &Path) -> Annotation {
    let Ok(text) = fs::read_to_string(path) else {
        return Annotation::default();
    };
    parse_annotation(&text)
}

pub fn parse_annotation(text: &str) -> Annotation {
    let title = extract_pbtxt_string(text, "title");
    let archived = text.contains("archived:true") || text.contains("archived: true");
    Annotation { title, archived }
}

fn extract_pbtxt_string(text: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    let mut rest = text;
    while let Some(at) = rest.find(&prefix) {
        let boundary = at == 0
            || rest.as_bytes()[at - 1].is_ascii_whitespace()
            || rest.as_bytes()[at - 1] == b'{';
        rest = &rest[at + prefix.len()..];
        if !boundary {
            continue;
        }
        let after = rest.trim_start();
        let Some(quoted) = after.strip_prefix('"') else {
            continue;
        };
        let mut out = String::new();
        let mut chars = quoted.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    let trimmed = out.split_whitespace().collect::<Vec<_>>().join(" ");
                    return (!trimmed.is_empty()).then_some(trimmed);
                }
                '\\' => match chars.next() {
                    Some('n') => out.push(' '),
                    Some('t') => out.push(' '),
                    Some(escaped) => out.push(escaped),
                    None => break,
                },
                other => out.push(other),
            }
        }
    }
    None
}

fn set_pbtxt_title(text: &str, title: &str) -> String {
    let escaped = title.replace('\\', "\\\\").replace('"', "\\\"");
    let replacement = format!("title:\"{escaped}\"");
    if let Some(at) = text.find("title:") {
        let after = &text[at + "title:".len()..];
        let trimmed = after.trim_start();
        if let Some(quoted) = trimmed.strip_prefix('"') {
            let mut chars = quoted.char_indices();
            let mut end = None;
            while let Some((idx, c)) = chars.next() {
                if c == '\\' {
                    let _ = chars.next();
                } else if c == '"' {
                    end = Some(idx + 1);
                    break;
                }
            }
            if let Some(end) = end {
                let offset = text.len() - quoted.len() + end;
                return format!("{}{replacement}{}", &text[..at], &text[offset..]);
            }
        }
    }
    if text.trim().is_empty() {
        format!("{replacement}\n")
    } else {
        format!("{replacement} {}", text.trim_start())
    }
}

/// Workspace and prompt metadata read incrementally from `<agy_dir>/history.jsonl`.
#[derive(Clone, Debug, Default)]
pub struct HistoryEntry {
    pub workspace: PathBuf,
    pub first_prompt: String,
    pub last_prompt: String,
    pub first_ts: u64,
    pub last_ts: u64,
}

#[derive(Default)]
pub struct HistoryCache {
    offset: u64,
    pub entries: HashMap<String, HistoryEntry>,
}

impl HistoryCache {
    pub fn read(&mut self, path: &Path) {
        if fs::metadata(path).is_ok_and(|meta| meta.len() < self.offset) {
            *self = HistoryCache::default();
        }
        let Ok(mut file) = fs::File::open(path) else {
            return;
        };
        let Ok(len) = file.metadata().map(|meta| meta.len()) else {
            return;
        };
        if len <= self.offset || file.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut bytes = Vec::new();
        if file
            .take(len - self.offset)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return;
        }
        let Some(end) = bytes.iter().rposition(|&b| b == b'\n') else {
            return;
        };
        self.offset += end as u64 + 1;
        bytes.truncate(end);
        for line in bytes.split(|&b| b == b'\n') {
            let Ok(value) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            let Some(id) = value["conversationId"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let workspace = value["workspace"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let display = value["display"]
                .as_str()
                .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let ts = value["timestamp"].as_u64().unwrap_or(0) / 1000;
            let entry = self.entries.entry(id.to_string()).or_default();
            if let Some(ws) = workspace {
                entry.workspace = ws;
            }
            if entry.first_prompt.is_empty() && !display.is_empty() {
                entry.first_prompt = display.clone();
            }
            if !display.is_empty() {
                entry.last_prompt = display;
            }
            if ts > 0 {
                if entry.first_ts == 0 || ts < entry.first_ts {
                    entry.first_ts = ts;
                }
                if ts > entry.last_ts {
                    entry.last_ts = ts;
                }
            }
        }
    }
}

/// Splits an `agy` model identifier such as `"gemini-4-neon-xhigh"` or `"claude-opus-5-5-high"`
/// into its base model and reasoning effort suffix.
pub fn split_model_effort(model: &str) -> (String, Option<String>) {
    const EFFORTS: [&str; 6] = ["xhigh", "high", "medium", "low", "max", "none"];
    for effort in EFFORTS {
        let suffix = format!("-{effort}");
        if let Some(base) = model.strip_suffix(&suffix)
            && !base.is_empty()
        {
            return (base.to_string(), Some(effort.to_string()));
        }
    }
    (model.to_string(), None)
}

/// If a `brain/<id>/.system_generated/logs/transcript.jsonl` belongs to a subagent spawned by
/// another conversation, returns the parent conversation's ID. Reads the complete first line so
/// subagents with initial prompts longer than 4 KB are still recognized.
pub fn subagent_parent(transcript: &Path) -> Option<String> {
    let file = fs::File::open(transcript).ok()?;
    let mut reader = BufReader::new(file);
    let mut first = String::new();
    if reader.read_line(&mut first).ok()? == 0 {
        return None;
    }
    let value: Value = serde_json::from_str(first.trim_end()).ok()?;
    if value["source"] != "SYSTEM" || value["type"] != "SYSTEM_MESSAGE" {
        return None;
    }
    let content = value["content"].as_str()?;
    let after = content.split_once("sender=")?.1;
    let sender = after.split_whitespace().next()?;
    if sender.is_empty() || sender == "system" || sender.contains('/') {
        return None;
    }
    Some(sender.to_string())
}

/// What the end of an `agy` transcript says about its latest turn.
#[derive(Clone, Default, Debug)]
pub struct AgyTurn {
    pub at: Option<u64>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub detail: Option<String>,
    pub needs: Option<String>,
    pub limited: Option<u64>,
    pub shell_since: Option<u64>,
}

impl AgyTurn {
    pub fn of(end: &str) -> Self {
        let mut turn = Self::default();
        let mut saw_user_or_result_after_planner = false;
        let mut checked_latest_step = false;
        for line in end.lines().rev() {
            let Ok(entry) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let ts = entry["created_at"].as_str().and_then(parse_iso);
            turn.at = turn.at.or(ts);
            let kind = entry["type"].as_str().unwrap_or_default();
            let status = entry["status"].as_str().unwrap_or_default();

            if !checked_latest_step {
                checked_latest_step = true;
                if status.contains("WAIT")
                    || status.contains("PENDING")
                    || status.contains("APPROV")
                {
                    turn.needs = clean_text(&entry, "content")
                        .or_else(|| Some("aguardando aprovação".into()));
                } else if status == "RUNNING"
                    && entry["content"]
                        .as_str()
                        .is_some_and(|c| c.contains("Tool is running as a background task"))
                {
                    turn.shell_since = ts;
                } else if status == "ERROR"
                    && entry["content"].as_str().is_some_and(|c| {
                        let lower = c.to_ascii_lowercase();
                        lower.contains("rate limit")
                            || lower.contains("quota")
                            || lower.contains("429")
                    })
                {
                    turn.limited = Some(0);
                    turn.needs = Some("rate limited · limite da conta atingido".into());
                }
            }

            if kind == "PLANNER_RESPONSE" {
                if !saw_user_or_result_after_planner
                    && turn.needs.is_none()
                    && let Some(calls) = entry["tool_calls"].as_array()
                    && let Some(question) = calls.iter().find_map(asked_question)
                {
                    turn.needs = Some(question);
                }
                if turn.detail.is_none() {
                    turn.detail = entry["tool_calls"]
                        .as_array()
                        .and_then(|calls| {
                            calls.iter().rev().find_map(|call| {
                                call["args"]["toolSummary"]
                                    .as_str()
                                    .map(unquote_arg)
                                    .filter(|s| !s.is_empty())
                            })
                        })
                        .or_else(|| first_content_line(entry["content"].as_str()));
                }
                if let Some(model) = entry["model"].as_str().filter(|m| !m.is_empty()) {
                    let (base, effort) = split_model_effort(model);
                    turn.model = Some(base);
                    turn.effort = effort;
                    break;
                }
            } else if matches!(kind, "USER_INPUT" | "GENERIC") {
                saw_user_or_result_after_planner = true;
            }
        }
        turn
    }
}

fn asked_question(call: &Value) -> Option<String> {
    if call["name"] != "ask_question" {
        return None;
    }
    let raw = call["args"]["questions"].as_str()?;
    let decoded = unquote_arg(raw);
    if let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&decoded)
        && let Some(q) = list
            .first()
            .and_then(|item| item["question"].as_str())
            .map(str::trim)
            .filter(|q| !q.is_empty())
    {
        return Some(q.to_string());
    }
    Some("aguardando sua resposta".into())
}

fn first_content_line(content: Option<&str>) -> Option<String> {
    let line = content?
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('<'))?;
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

/// Unwraps a JSON-encoded string argument as `agy` logs tool call args (`"\"git status\""`).
pub fn unquote_arg(raw: &str) -> String {
    serde_json::from_str::<String>(raw)
        .unwrap_or_else(|_| raw.to_string())
        .trim()
        .to_string()
}

/// Incremental transcript reader for an `agy` conversation: tracks total `output_tokens` and
/// pull request writes / git pushes from `run_command` tool calls.
#[derive(Default)]
pub struct TranscriptTail {
    offset: u64,
    pub output_tokens: u64,
    pending_cmd: Option<String>,
    pub written: Vec<(String, u64)>,
    pub pushes: Vec<(String, String, u64)>,
}

impl TranscriptTail {
    pub fn read(&mut self, path: &Path) {
        if fs::metadata(path).is_ok_and(|meta| meta.len() < self.offset) {
            *self = Self::default();
        }
        for line in crate::scan::grown(path, &mut self.offset).split(|&b| b == b'\n') {
            if let Ok(line) = std::str::from_utf8(line) {
                self.line(line);
            }
        }
    }

    fn line(&mut self, line: &str) {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let at = entry["created_at"]
            .as_str()
            .and_then(parse_iso)
            .unwrap_or(0);
        match entry["type"].as_str() {
            Some("PLANNER_RESPONSE") => {
                if let Some(out) = entry["output_tokens"].as_u64() {
                    self.output_tokens = self.output_tokens.saturating_add(out);
                }
                if let Some(calls) = entry["tool_calls"].as_array() {
                    for call in calls {
                        if call["name"] == "run_command"
                            && let Some(raw) = call["args"]["CommandLine"].as_str()
                        {
                            self.pending_cmd = Some(unquote_arg(raw));
                        }
                    }
                }
            }
            Some("GENERIC") => {
                if let Some(cmd) = self.pending_cmd.take()
                    && let Some(content) = entry["content"].as_str()
                {
                    crate::scan::record_command_prs(
                        at,
                        &cmd,
                        content,
                        &mut self.written,
                        &mut self.pushes,
                    );
                }
            }
            _ => {}
        }
    }

    pub fn worked(&self, heads: Option<&crate::moves::Heads>) -> Vec<String> {
        crate::scan::worked_prs(&self.written, &self.pushes, heads)
    }
}

/// Computes `Activity` for an `agy` conversation from live daemon state (including running
/// descendant subagents), transcript cues, and whether a DB WAL file indicates an active open
/// session.
pub fn activity(
    live: Option<&LiveConversation>,
    wal_open: bool,
    turn: &AgyTurn,
    now: u64,
    long_shell: u64,
) -> Activity {
    if turn.needs.is_some() {
        return Activity::Waiting;
    }
    if let Some(live) = live {
        if is_running_state(&live.run_state) || live.active_subagents > 0 {
            return Activity::Working;
        }
        if let Some(since) = turn.shell_since {
            return if now.saturating_sub(since) > long_shell {
                Activity::LongShell
            } else {
                Activity::Shell
            };
        }
        let recent = turn
            .at
            .or(live.updated)
            .is_some_and(|at| now.saturating_sub(at) <= 15 * 60);
        return if wal_open || recent {
            Activity::Idle
        } else {
            Activity::Gone
        };
    }
    Activity::Gone
}

/// Discovers conversation IDs present in `<dir>` across live daemons, `conversations/*.db`, and
/// `brain/*/`, where the ones deleted stay (`saved` tells them apart). Every id deck acts on comes
/// from here, and goes to `agy`'s command line and into a file name: one that is not an id
/// (`agents::valid`) is left out.
pub fn conversation_ids(dir: &Path, live: &HashMap<String, LiveConversation>) -> Vec<String> {
    let mut ids: HashSet<String> = live.keys().cloned().collect();
    if let Ok(entries) = fs::read_dir(dir.join("conversations")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("db")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && !stem.is_empty()
            {
                ids.insert(stem.to_string());
            }
        }
    }
    if let Ok(entries) = fs::read_dir(dir.join("brain")) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.is_empty() && !name.starts_with('.') {
                    ids.insert(name);
                }
            }
        }
    }
    let mut list: Vec<String> = ids
        .into_iter()
        .filter(|id| crate::agents::valid(id))
        .collect();
    list.sort();
    list
}

/// Whether `agy` still keeps the conversation: its file, `<id>.db`, or `<id>.pb` in the older
/// format, which `agy conversations list` shows too. `agy` writes the file before `brain/<id>`, and
/// `agy conversations clean` deletes it but leaves `brain/<id>`, transcript included, so a folder
/// there alone is a conversation deleted.
pub fn saved(dir: &Path, id: &str) -> bool {
    let conversations = dir.join("conversations");
    ["db", "pb"]
        .iter()
        .any(|format| conversations.join(format!("{id}.{format}")).is_file())
}

/// Default fallback workspace from `<dir>/settings.json` (`trustedWorkspaces[0]`).
pub fn default_workspace(dir: &Path) -> Option<PathBuf> {
    let settings: Value =
        serde_json::from_slice(&fs::read(dir.join("settings.json")).ok()?).ok()?;
    settings["trustedWorkspaces"]
        .as_array()?
        .first()?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// Path to an `agy` conversation's JSONL transcript on disk.
pub fn transcript_path(dir: &Path, id: &str) -> Option<PathBuf> {
    let path = dir
        .join("brain")
        .join(id)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    path.is_file().then_some(path)
}

fn clean_text(value: &Value, key: &str) -> Option<String> {
    let text = value[key]
        .as_str()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::saved::tests::scratch;
    use std::net::TcpListener;

    /// A process that passes for an `agy` daemon: this test binary again, under the name `agy`,
    /// waiting on its input. Killed when dropped.
    pub(crate) struct StandIn(std::process::Child);

    impl StandIn {
        pub(crate) fn start(dir: &Path) -> Self {
            fs::create_dir_all(dir).unwrap();
            let program = dir.join(format!("agy{}", std::env::consts::EXE_SUFFIX));
            let this = std::env::current_exe().unwrap();
            if fs::hard_link(&this, &program).is_err() {
                fs::copy(&this, &program).unwrap();
            }
            loop {
                let spawned = Command::new(&program)
                    .args(["--exact", "agy::tests::stands_in_for_agy"])
                    .env("DECK_STAND_IN", "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                match spawned {
                    // A copy just written, still open in a child another test forked meanwhile.
                    Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    child => return Self(child.unwrap()),
                }
            }
        }

        pub(crate) fn pid(&self) -> u64 {
            u64::from(self.0.id())
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// What `StandIn` runs; in the suite it does nothing.
    #[test]
    fn stands_in_for_agy() {
        if std::env::var_os("DECK_STAND_IN").is_some() {
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
        }
    }

    #[test]
    fn a_conversation_whose_id_is_not_one_is_left_out_and_the_others_stay() {
        let dir = scratch("agy-ids");
        let real = "3363ffb1-c662-4ab0-a3d2-1e9c888aad96";
        for sub in ["conversations", "brain"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        fs::write(dir.join("conversations").join(format!("{real}.db")), b"").unwrap();
        fs::write(dir.join("conversations").join("--all.db"), b"").unwrap();
        fs::create_dir_all(dir.join("brain").join("a b")).unwrap();
        let live = ["c1", "../../escaped", "-x"]
            .into_iter()
            .map(|id| {
                let conversation = LiveConversation {
                    title: None,
                    summary: None,
                    run_state: "RUN_STATE_IDLE".into(),
                    archived: false,
                    created: None,
                    updated: None,
                    pid: 1,
                    active_subagents: 0,
                    subagent_updated: None,
                };
                (id.to_string(), conversation)
            })
            .collect();
        assert_eq!(conversation_ids(&dir, &live), [real, "c1"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_agy_usage_json_into_five_hour_and_weekly_windows() {
        let body = json!({
            "status": "SUCCESS",
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "buckets": [
                                {
                                    "id": "gemini-weekly",
                                    "window": "weekly",
                                    "remaining_fraction": 0.83,
                                    "reset_time": "2026-12-27T19:15:34Z"
                                },
                                {
                                    "id": "gemini-5h",
                                    "window": "5h",
                                    "remaining_fraction": 0.35,
                                    "reset_time": "2026-12-21T00:15:34Z"
                                }
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 1.0},
                                {"id": "3p-5h", "window": "5h", "remaining_fraction": 1.0}
                            ]
                        }
                    ]
                }
            }
        });
        let usage = parse_usage(&body, 1000).unwrap();
        assert_eq!(usage.as_of, 1000);
        let session = usage.session.unwrap();
        assert!((session.used - 65.0).abs() < 0.01);
        assert_eq!(session.resets_at, parse_iso("2026-12-21T00:15:34Z"));
        let week = usage.week.unwrap();
        assert!((week.used - 17.0).abs() < 0.01);
        assert_eq!(week.resets_at, parse_iso("2026-12-27T19:15:34Z"));
        assert_eq!(parse_usage(&json!({}), 1000), None);
    }

    #[test]
    fn parses_login_status_and_splits_model_effort() {
        assert_eq!(
            parse_login_status("Signed in as ana@example.com (Google OAuth).\n").as_deref(),
            Some("ana@example.com")
        );
        assert_eq!(parse_login_status("Not signed in."), None);
        assert_eq!(
            split_model_effort("gemini-4-neon-xhigh"),
            ("gemini-4-neon".into(), Some("xhigh".into()))
        );
        assert_eq!(
            split_model_effort("gemini-4-carbon-high"),
            ("gemini-4-carbon".into(), Some("high".into()))
        );
        assert_eq!(
            split_model_effort("gemini-pro-orchestrator-neon"),
            ("gemini-pro-orchestrator-neon".into(), None)
        );
        assert_eq!(
            split_model_effort("claude-opus-5-5-medium"),
            ("claude-opus-5-5".into(), Some("medium".into()))
        );
    }

    #[test]
    fn parses_and_updates_pbtxt_annotations() {
        let raw = r#"title:"Clone \"Deck\" Repo" last_user_view_time:{seconds:1797794197} archived:false"#;
        let ann = parse_annotation(raw);
        assert_eq!(ann.title.as_deref(), Some("Clone \"Deck\" Repo"));
        assert!(!ann.archived);
        let updated = set_pbtxt_title(raw, "New Title");
        let parsed = parse_annotation(&updated);
        assert_eq!(parsed.title.as_deref(), Some("New Title"));
        assert!(updated.contains("last_user_view_time"));
        assert!(parse_annotation("title:\"x\" archived:true").archived);
    }

    #[test]
    fn extracts_tokens_model_waiting_and_prs_from_agy_transcript() {
        let dir = scratch("agy-transcript");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("transcript.jsonl");
        let lines = [
            json!({
                "step_index": 0,
                "source": "USER_EXPLICIT",
                "type": "USER_INPUT",
                "status": "DONE",
                "created_at": "2026-12-20T20:00:00Z",
                "content": "Abre o PR"
            }),
            json!({
                "step_index": 1,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "status": "DONE",
                "created_at": "2026-12-20T20:01:00Z",
                "model": "gemini-4-neon-xhigh",
                "output_tokens": 500,
                "tool_calls": [{
                    "name": "run_command",
                    "args": {
                        "CommandLine": "\"gh pr create --fill\"",
                        "toolSummary": "\"Open pull request\""
                    }
                }]
            }),
            json!({
                "step_index": 2,
                "source": "MODEL",
                "type": "GENERIC",
                "status": "DONE",
                "created_at": "2026-12-20T20:01:05Z",
                "content": "Command exited with code 0.\n\nCommand output:\nhttps://github.com/acme/deck/pull/9\n"
            }),
            json!({
                "step_index": 3,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "status": "DONE",
                "created_at": "2026-12-20T20:02:00Z",
                "model": "gemini-4-neon-xhigh",
                "output_tokens": 250,
                "tool_calls": [{
                    "name": "ask_question",
                    "args": {
                        "questions": "[{\"question\":\"Posso fazer merge?\"}]"
                    }
                }]
            }),
        ];
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        fs::write(&path, &text).unwrap();

        let mut tail = TranscriptTail::default();
        tail.read(&path);
        assert_eq!(tail.output_tokens, 750);
        assert_eq!(
            tail.worked(None),
            vec!["https://github.com/acme/deck/pull/9"]
        );

        let turn = AgyTurn::of(&text);
        assert_eq!(turn.model.as_deref(), Some("gemini-4-neon"));
        assert_eq!(turn.effort.as_deref(), Some("xhigh"));
        assert_eq!(turn.needs.as_deref(), Some("Posso fazer merge?"));
        assert_eq!(turn.at, parse_iso("2026-12-20T20:02:00Z"));

        // Subagent header detection.
        let sub = dir.join("sub.jsonl");
        fs::write(
            &sub,
            format!(
                "{}\n",
                json!({
                    "step_index": 0,
                    "source": "SYSTEM",
                    "type": "SYSTEM_MESSAGE",
                    "content": "[Message] timestamp=2026-12-20T20:00:00Z sender=parent-123 priority=HIGH"
                })
            ),
        )
        .unwrap();
        assert_eq!(subagent_parent(&sub).as_deref(), Some("parent-123"));
        assert_eq!(subagent_parent(&path), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rpc_talks_connect_http_json_to_local_daemon() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = [0u8; 2048];
            let n = sock.read(&mut req).unwrap();
            let req_text = String::from_utf8_lossy(&req[..n]);
            assert!(req_text.contains("POST /product.v1.ConversationService/ListConversations"));
            assert!(req_text.contains("x-antigravity-csrf-token: tok-123"));
            let body = r#"{"conversations":[{"id":"c1","annotations":{"title":"Demo"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(resp.as_bytes()).unwrap();
        });
        let daemon = Daemon {
            pid: u64::from(std::process::id()),
            port,
            csrf_token: "tok-123".into(),
        };
        let resp = rpc(
            &daemon,
            "ListConversations",
            &json!({"pageSize": 5}),
            Duration::from_secs(2),
        )
        .unwrap();
        server.join().unwrap();
        assert_eq!(resp["conversations"][0]["id"], "c1");
        assert_eq!(resp["conversations"][0]["annotations"]["title"], "Demo");
    }

    #[test]
    fn reads_history_jsonl_incrementally() {
        let dir = scratch("agy-history");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
        fs::write(
            &path,
            format!(
                "{}\n",
                json!({
                    "display": "primeiro pedido",
                    "timestamp": 1_790_000_000_000_u64,
                    "workspace": "/home/ana/code/deck",
                    "conversationId": "conv-1"
                })
            ),
        )
        .unwrap();
        let mut cache = HistoryCache::default();
        cache.read(&path);
        assert_eq!(
            cache.entries["conv-1"].workspace,
            PathBuf::from("/home/ana/code/deck")
        );
        assert_eq!(cache.entries["conv-1"].first_prompt, "primeiro pedido");
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(
            file,
            "{}",
            json!({
                "display": "segundo pedido",
                "timestamp": 1_790_000_060_000_u64,
                "workspace": "/home/ana/code/deck",
                "conversationId": "conv-1"
            })
        )
        .unwrap();
        cache.read(&path);
        assert_eq!(cache.entries["conv-1"].first_prompt, "primeiro pedido");
        assert_eq!(cache.entries["conv-1"].last_prompt, "segundo pedido");
        assert_eq!(cache.entries["conv-1"].last_ts, 1_790_000_060);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn account_labels_name_default_and_numbered_agy_dirs() {
        assert_eq!(
            account_label(Path::new("/home/ana/.gemini/antigravity-cli")),
            "agy"
        );
        assert_eq!(
            account_label(Path::new("/home/ana/.gemini/antigravity-cli-2")),
            "agy-2"
        );
        assert_eq!(account_label(Path::new("/tmp/work-agy")), "work-agy");
    }

    #[test]
    fn daemons_recognizes_prioritizes_and_deduplicates_cli_server_json() {
        let dir = scratch("agy-cli-server-daemons");
        let daemon_dir = dir.join("daemon");
        fs::create_dir_all(&daemon_dir).unwrap();
        let agy = StandIn::start(&dir);
        let pid = agy.pid();
        // A PID that is running but is not agy's: this test's.
        fs::write(
            daemon_dir.join("cli_63000.json"),
            json!({"pid": std::process::id(), "httpPort": 63000, "csrfToken": "stale-tok"})
                .to_string(),
        )
        .unwrap();
        // Shared server writes both cli-server.json (with "port") and cli_<port>.json (with "httpPort").
        fs::write(
            daemon_dir.join("cli-server.json"),
            json!({
                "pid": pid,
                "port": 61086,
                "csrfToken": "shared-tok",
                "mode": "local"
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            daemon_dir.join("cli_61086.json"),
            json!({
                "pid": pid,
                "httpPort": 61086,
                "csrfToken": "shared-tok"
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            daemon_dir.join("cli_62000.json"),
            json!({
                "pid": pid,
                "httpPort": 62000,
                "csrfToken": "other-tok"
            })
            .to_string(),
        )
        .unwrap();

        let system = crate::agents::processes();
        let list = daemons(&dir, &system);
        assert_eq!(
            list.len(),
            2,
            "duplicate (pid, port) should be deduplicated"
        );
        assert_eq!(list[0].port, 61086, "cli-server.json should be prioritized");
        assert_eq!(list[0].csrf_token, "shared-tok");
        assert_eq!(list[1].port, 62000);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_running_and_ensure_server_detect_live_cli_server() {
        let dir = scratch("agy-server-live");
        let daemon_dir = dir.join("daemon");
        fs::create_dir_all(&daemon_dir).unwrap();
        assert!(!server_running(&dir));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        fs::write(
            daemon_dir.join("cli-server.json"),
            json!({
                "pid": u64::from(std::process::id()),
                "port": port,
                "csrfToken": "live-tok"
            })
            .to_string(),
        )
        .unwrap();

        assert!(server_running(&dir));
        assert!(ensure_server("agy-nonexistent-binary", &dir));

        drop(listener);
        // A child another test is spawning holds a copy of the listener until its `exec`, and the
        // port accepts until then. No new child can get one now, so the wait ends.
        let deadline = Instant::now() + Duration::from_secs(5);
        while server_running(&dir) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!server_running(&dir));

        // Non-agy directories skip spawning `agy server start`.
        let empty = scratch("agy-not-a-dir");
        assert!(!ensure_server("agy-nonexistent-binary", &empty));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn subagent_parent_handles_long_initial_prompts_and_ignores_task_or_system_senders() {
        let dir = scratch("agy-subagent-long");
        fs::create_dir_all(&dir).unwrap();
        let long_brief = "detalhe ".repeat(800); // > 6 KB first line
        let long_sub = dir.join("long.jsonl");
        fs::write(
            &long_sub,
            format!(
                "{}\n",
                json!({
                    "step_index": 0,
                    "source": "SYSTEM",
                    "type": "SYSTEM_MESSAGE",
                    "content": format!("[Message] timestamp=2026-12-24T17:00:00Z sender=parent-long-123 priority=HIGH content={long_brief}")
                })
            ),
        )
        .unwrap();
        assert_eq!(
            subagent_parent(&long_sub).as_deref(),
            Some("parent-long-123")
        );

        let task_msg = dir.join("task.jsonl");
        fs::write(
            &task_msg,
            format!(
                "{}\n",
                json!({
                    "step_index": 0,
                    "source": "SYSTEM",
                    "type": "SYSTEM_MESSAGE",
                    "content": "[Message] sender=conv-1/task-99 priority=HIGH"
                })
            ),
        )
        .unwrap();
        assert_eq!(subagent_parent(&task_msg), None);

        let sys_msg = dir.join("sys.jsonl");
        fs::write(
            &sys_msg,
            format!(
                "{}\n",
                json!({
                    "step_index": 0,
                    "source": "SYSTEM",
                    "type": "SYSTEM_MESSAGE",
                    "content": "[Message] sender=system priority=LOW"
                })
            ),
        )
        .unwrap();
        assert_eq!(subagent_parent(&sys_msg), None);

        // Idle parent with an active subagent reports Working, unless the parent needs user input.
        let idle_with_sub = LiveConversation {
            title: Some("Leme".into()),
            summary: None,
            run_state: "RUN_STATE_IDLE".into(),
            archived: false,
            created: Some(100),
            updated: Some(100),
            pid: 1,
            active_subagents: 1,
            subagent_updated: Some(200),
        };
        assert_eq!(
            activity(Some(&idle_with_sub), false, &AgyTurn::default(), 210, 1800),
            Activity::Working
        );
        let needs_turn = AgyTurn {
            needs: Some("Posso continuar?".into()),
            ..AgyTurn::default()
        };
        assert_eq!(
            activity(Some(&idle_with_sub), false, &needs_turn, 210, 1800),
            Activity::Waiting
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
