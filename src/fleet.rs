//! The Claude Code accounts deck reads, as the fleet tab shows them: who is logged in to each and
//! how much of its limits went. Never written by deck: an old login Claude Code renews, by its
//! `claude auth status`, and the token goes, by curl's stdin, only to the address its own `/usage`
//! asks. The sessions of every account come from the scan. The readings of the last week are kept
//! in deck's `usage` file, for the charts of the next deck.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde_json::Value;

use crate::agy::Provider;
use crate::scan::{now, parse_iso};

/// The address Claude Code's `/usage` asks, and the beta header it sends with its login.
const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const OAUTH_BETA: &str = "oauth-2025-04-20";
/// How often the reader looks at whether an account is due to be asked again.
const TICK: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default)]
pub struct Account {
    /// Which CLI owns this account: Claude Code or Antigravity (`agy` / Gemini).
    pub provider: Provider,
    /// "1" for ~/.claude, "2" for ~/.claude-2, "agy" for ~/.gemini/antigravity-cli, else the
    /// folder's name: how the fleet calls it.
    pub label: String,
    pub dir: PathBuf,
    /// ~/.claude, the account Claude Code runs in without CLAUDE_CONFIG_DIR.
    pub default: bool,
    /// Whether its files were read: before, the fleet says it is reading them.
    pub read: bool,
    pub email: Option<String>,
    pub org: Option<String>,
    pub plan: Option<String>,
    pub usage: Option<Usage>,
    /// The readings of the last `HISTORY`, oldest first: the cards' chart. Kept in deck's `usage`
    /// file, so it opens with what the last deck read of this login.
    pub history: Vec<Usage>,
    /// Why the usage address did not answer the last time, while it does not; the last reading
    /// stays meanwhile.
    pub refused: Option<Refusal>,
}

/// Why the usage address did not answer, and when deck asks it again.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub why: String,
    pub again: u64,
}

/// How far back the readings are kept: the week's chart.
pub const HISTORY: u64 = 7 * 86400;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    /// The five-hour window and the week's.
    pub session: Option<Window>,
    pub week: Option<Window>,
    /// When it was read.
    pub as_of: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    /// From 0 to 100.
    pub used: f64,
    pub resets_at: Option<u64>,
}

impl Account {
    /// The accounts of the Claude Code folders deck reads, ~/.claude first and then by number.
    #[cfg(test)]
    pub fn of(dirs: &[PathBuf]) -> Vec<Account> {
        let sources: Vec<(PathBuf, Provider)> = dirs
            .iter()
            .map(|dir| (dir.clone(), Provider::Claude))
            .collect();
        Self::of_sources(&sources)
    }

    /// The accounts of every Claude Code and Antigravity (`agy`) folder deck reads: Claude Code
    /// accounts first (by number), then `agy` accounts (`agy`, `agy-2`, …).
    pub fn of_sources(sources: &[(PathBuf, Provider)]) -> Vec<Account> {
        let mut accounts: Vec<Account> = sources
            .iter()
            .map(|(dir, provider)| match provider {
                Provider::Claude => {
                    let name = dir.file_name().unwrap_or_default().to_string_lossy();
                    let label = match name.strip_prefix(".claude-") {
                        _ if name == ".claude" => "1".to_string(),
                        Some(number) => number.to_string(),
                        None => name.to_string(),
                    };
                    Account {
                        provider: Provider::Claude,
                        label,
                        default: crate::is_default_dir(dir),
                        dir: dir.clone(),
                        ..Account::default()
                    }
                }
                Provider::Agy => Account {
                    provider: Provider::Agy,
                    label: crate::agy::account_label(dir),
                    default: crate::agy::is_default_dir(dir),
                    dir: dir.clone(),
                    org: Some("Antigravity".into()),
                    plan: Some("Gemini".into()),
                    ..Account::default()
                },
            })
            .collect();
        accounts.sort_by_key(|account| {
            let group = match account.provider {
                Provider::Claude => 0u8,
                Provider::Agy => 1u8,
            };
            let order = match account.provider {
                Provider::Claude => account.label.parse().unwrap_or(u32::MAX),
                Provider::Agy if account.label == "agy" => 0,
                Provider::Agy => account
                    .label
                    .strip_prefix("agy-")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(u32::MAX),
            };
            (group, order, account.label.clone())
        });
        accounts
    }

    /// The usage read now among the readings of the last `HISTORY`, once each; whether it is new.
    fn remember(&mut self, now: u64) -> bool {
        self.history.retain(|usage| usage.as_of + HISTORY >= now);
        let new = self.usage.as_ref().filter(|usage| {
            usage.as_of + HISTORY >= now
                && self
                    .history
                    .last()
                    .is_none_or(|last| last.as_of < usage.as_of)
        });
        if let Some(usage) = new {
            self.history.push(usage.clone());
        }
        new.is_some()
    }

    /// Claude Code's global settings for this account: the login's name and the last usage shown.
    /// Pointed at ~/.claude, CLAUDE_CONFIG_DIR would move them into it; without it, they are
    /// ~/.claude.json.
    fn global_config(&self) -> PathBuf {
        if self.default {
            self.dir.with_file_name(".claude.json")
        } else {
            self.dir.join(".claude.json")
        }
    }
}

/// The accounts read on a thread of their own, only while the fleet shows: deck that never opens
/// its tab asks nothing with anyone's login.
pub struct Reader {
    out: Receiver<Vec<Account>>,
    wake: Sender<()>,
    watching: Arc<AtomicBool>,
}

impl Reader {
    /// `file`, deck's `usage` file: the readings kept, and where each new one goes.
    pub fn spawn(accounts: Vec<Account>, file: Option<PathBuf>) -> Self {
        let (send, out) = channel();
        let (wake, woken) = channel();
        let watching = Arc::new(AtomicBool::new(false));
        let watched = Arc::clone(&watching);
        std::thread::Builder::new()
            .name("deck-fleet".into())
            .spawn(move || follow(accounts, file, &watched, &send, &woken))
            .expect("a thread to read the accounts");
        Self {
            out,
            wake,
            watching,
        }
    }

    /// Whether the fleet shows: from now on it is read when due, at once the first time.
    pub fn watch(&self, on: bool) {
        if self.watching.swap(on, Ordering::Relaxed) != on && on {
            let _ = self.wake.send(());
        }
    }

    /// The accounts as last read, when a reading came since the last call.
    pub fn latest(&self) -> Option<Vec<Account>> {
        self.out.try_iter().last()
    }
}

fn follow(
    accounts: Vec<Account>,
    file: Option<PathBuf>,
    watching: &AtomicBool,
    out: &Sender<Vec<Account>>,
    wake: &Receiver<()>,
) {
    let mut watches = Watch::all(accounts, file);
    loop {
        if watching.load(Ordering::Relaxed) && read(&mut watches, now(), out).is_err() {
            return;
        }
        if let Err(RecvTimeoutError::Disconnected) = wake.recv_timeout(TICK) {
            return;
        }
    }
}

/// One reading of the accounts due, as a picture of the screen takes it.
pub fn read_once(accounts: Vec<Account>) -> Vec<Account> {
    let (send, out) = channel();
    let mut watches: Vec<Watch> = accounts.into_iter().map(Watch::new).collect();
    let _ = read(&mut watches, now(), &send);
    out.try_iter().last().unwrap_or_default()
}

/// Who is logged in to each account due, sent at once, and then how much of its limits went, all
/// of them asked side by side: a slow one holds the others back by its own time only.
fn read(watches: &mut [Watch], now: u64, out: &Sender<Vec<Account>>) -> Result<(), ()> {
    let due = |watch: &Watch| now >= watch.ask_after;
    if !watches.iter().any(due) {
        return Ok(());
    }
    let configs: Vec<_> = watches
        .iter_mut()
        .filter(|watch| due(watch))
        .map(Watch::know)
        .collect();
    let send =
        |watches: &[Watch]| out.send(watches.iter().map(|watch| watch.account.clone()).collect());
    send(watches).map_err(|_| ())?;
    std::thread::scope(|scope| {
        for (watch, config) in watches.iter_mut().filter(|watch| due(watch)).zip(configs) {
            scope.spawn(move || watch.ask(now, config.as_ref()));
        }
    });
    send(watches).map_err(|_| ())
}

/// An account as the reader follows it.
struct Watch {
    account: Account,
    /// From when its usage address may be asked again.
    ask_after: u64,
    /// The last usage it answered.
    live: Option<Usage>,
    oauth: Option<Value>,
    /// deck's `usage` file; None, nothing kept.
    file: Option<PathBuf>,
    /// The Claude Code that renews an old login: `claude`, a stand-in in the tests.
    claude: String,
    /// The Antigravity CLI that answers login status and quota usage: `agy`, a stand-in in tests.
    agy: String,
}

impl Watch {
    fn new(account: Account) -> Self {
        Self {
            account,
            ask_after: 0,
            live: None,
            oauth: None,
            file: None,
            claude: "claude".into(),
            agy: "agy".into(),
        }
    }

    fn all(accounts: Vec<Account>, file: Option<PathBuf>) -> Vec<Watch> {
        accounts
            .into_iter()
            .map(|account| Watch {
                file: file.clone(),
                ..Watch::new(account)
            })
            .collect()
    }

    /// Who is logged in, the plan and the last usage Claude Code saved, from the account's files.
    fn know(&mut self) -> Option<Value> {
        if self.account.provider == Provider::Agy {
            let was = self.account.read.then(|| self.account.email.clone());
            self.account.read = true;
            if self.account.org.is_none() {
                self.account.org = Some("Antigravity".into());
            }
            if self.account.plan.is_none() {
                self.account.plan = Some("Gemini".into());
            }
            if was.as_ref() != Some(&self.account.email)
                && let Some(file) = &self.file
            {
                self.account.history = kept(file, &self.account, now());
            }
            self.account.usage = self
                .live
                .clone()
                .or_else(|| self.account.history.last().cloned());
            self.remember(now());
            return None;
        }
        let config = read_json(&self.account.global_config());
        let was = self.account.read.then(|| self.account.email.clone());
        self.account.read = true;
        if let Some(config) = &config {
            self.account.email = text(&config["oauthAccount"], "emailAddress");
            self.account.org = text(&config["oauthAccount"], "organizationName");
        }
        // The readings kept of this login: when deck opens, and when another logs in here.
        if was.as_ref() != Some(&self.account.email)
            && let Some(file) = &self.file
        {
            self.account.history = kept(file, &self.account, now());
        }
        self.oauth = oauth(&self.account.dir);
        if let Some(oauth) = &self.oauth {
            self.account.plan = plan(
                oauth["subscriptionType"].as_str(),
                oauth["rateLimitTier"].as_str(),
            );
        }
        self.account.usage = self.newest(config.as_ref());
        self.remember(now());
        config
    }

    /// How much of the limits went, live from the address Claude Code's `/usage` asks (or from
    /// `agy usage --json`), with this account's own login; and when to ask again, as vitals does.
    fn ask(&mut self, now: u64, config: Option<&Value>) {
        if self.account.provider == Provider::Agy {
            if self.account.email.is_none()
                && let Some(email) = crate::agy::ask_email(&self.agy, &self.account.dir)
            {
                self.account.email = Some(email);
                if let Some(file) = &self.file {
                    self.account.history = kept(file, &self.account, now);
                }
            }
            let (live, wait) = crate::agy::ask_usage(&self.agy, &self.account.dir, now);
            match live {
                Ok(live) => {
                    self.live = Some(live);
                    self.account.refused = None;
                }
                Err(why) => {
                    self.account.refused = Some(Refusal {
                        why,
                        again: now + wait,
                    })
                }
            }
            self.account.usage = self
                .live
                .clone()
                .or_else(|| self.account.history.last().cloned());
            self.remember(now);
            self.ask_after = now + wait;
            return;
        }
        self.renew(now);
        let (live, wait) = self
            .oauth
            .as_ref()
            .map_or((Err("sem login".to_string()), 300), |oauth| ask(oauth, now));
        // A refusal keeps the last reading, and says why and when deck asks again.
        match live {
            Ok(live) => {
                self.live = Some(live);
                self.account.refused = None;
            }
            Err(why) => {
                self.account.refused = Some(Refusal {
                    why,
                    again: now + wait,
                })
            }
        }
        self.account.usage = self.newest(config);
        self.remember(now);
        self.ask_after = now + wait;
    }

    /// An old token renewed by Claude Code first. It renews it only when it next talks to the API,
    /// and with none of its sessions open, as when deck opens with the machine, nothing would.
    /// `claude auth status` renews it as a session would, under Claude Code's own lock on the
    /// login, and sends no message: nothing of the limits goes.
    fn renew(&mut self, now: u64) {
        let renewable = |oauth: &Value| {
            oauth["refreshToken"]
                .as_str()
                .is_some_and(|t| !t.is_empty())
                && old(oauth, now)
        };
        if self.oauth.as_ref().is_some_and(renewable) {
            let status = ["auth", "status", "--json"];
            let _ = crate::agents::run(&self.claude, &status, &self.account.dir, None);
            self.oauth = oauth(&self.account.dir);
        }
    }

    /// The usage read now in the chart and, when new, at the end of deck's `usage` file.
    fn remember(&mut self, now: u64) {
        if self.account.remember(now)
            && let (Some(file), Some(usage)) = (&self.file, &self.account.usage)
        {
            keep(file, &self.account, usage);
        }
    }

    /// The live usage or the one Claude Code saved, whichever is newer.
    fn newest(&self, config: Option<&Value>) -> Option<Usage> {
        match (self.live.clone(), config.and_then(saved)) {
            (Some(live), Some(saved)) if saved.as_of > live.as_of => Some(saved),
            (live, saved) => live.or(saved),
        }
    }
}

/// The live usage, or why the address did not give it; and how long to wait before asking again.
/// The address allows few questions: one every five minutes, and fifteen after it says too many.
fn ask(oauth: &Value, now: u64) -> (Result<Usage, String>, u64) {
    let Some(token) = oauth["accessToken"]
        .as_str()
        .filter(|token| !token.is_empty())
    else {
        return (Err("sem login".into()), 300);
    };
    // Still old after `renew`: Claude Code could not renew it, as before the network comes up when
    // the machine starts. Again in a minute.
    if old(oauth, now) {
        return (Err("login não renovado".into()), 60);
    }
    match curl(token) {
        Ok((200, body)) => match serde_json::from_str(&body)
            .ok()
            .and_then(|body| parse(&body, now))
        {
            Some(usage) => (Ok(usage), 300),
            None => (Err("resposta sem o uso".into()), 300),
        },
        Ok((429, _)) => (Err("muitos pedidos à API".into()), 900),
        Ok((401 | 403, _)) => (Err("login recusado pela API".into()), 300),
        Ok((code, _)) => (Err(format!("a API respondeu {code}")), 300),
        Err(_) => (Err("sem conexão com a API".into()), 300),
    }
}

/// A token old, or about to be in the minute deck takes to ask with it.
fn old(oauth: &Value, now: u64) -> bool {
    oauth["expiresAt"].as_u64().unwrap_or(0) <= (now + 60) * 1000
}

/// The login of the Claude Code account in `dir`, as Claude Code keeps it.
fn oauth(dir: &Path) -> Option<Value> {
    read_json(&dir.join(".credentials.json")).map(|login| login["claudeAiOauth"].clone())
}

/// A GET of the usage address through the machine's curl, so its proxy and certificates apply.
/// The token goes in by stdin, never on the command line that `ps` shows.
fn curl(token: &str) -> Result<(u16, String), String> {
    let mut child = Command::new("curl")
        // First of all, so that no ~/.curlrc changes the question.
        .arg("--disable")
        .args(["--silent", "--connect-timeout", "5", "--max-time", "15"])
        .args([
            "--write-out",
            "\n%{http_code}",
            "--header",
            "Accept: application/json",
        ])
        .args(["--header", &format!("anthropic-beta: {OAUTH_BETA}")])
        .args([
            "--header",
            concat!("User-Agent: deck/", env!("CARGO_PKG_VERSION")),
        ])
        .args(["--header", "@-", "--url", USAGE_URL])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "Authorization: Bearer {token}");
    }
    let out = child
        .wait_with_output()
        .map_err(|error| format!("curl: {error}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, status) = text.rsplit_once('\n').ok_or("curl não disse o status")?;
    let status = status
        .trim()
        .parse()
        .map_err(|_| "curl não disse o status")?;
    Ok((status, body.to_string()))
}

/// The usage answer, or the copy of it Claude Code saved: `five_hour` and `seven_day`, with their
/// resets in UTC.
fn parse(body: &Value, as_of: u64) -> Option<Usage> {
    let window = |key: &str| {
        Some(Window {
            used: body[key]["utilization"].as_f64()?.clamp(0.0, 100.0),
            resets_at: body[key]["resets_at"].as_str().and_then(parse_iso),
        })
    };
    let usage = Usage {
        session: window("five_hour"),
        week: window("seven_day"),
        as_of,
    };
    (usage.session.is_some() || usage.week.is_some()).then_some(usage)
}

/// The figures Claude Code saved the last time it showed them, if they belong to the account
/// logged in now.
fn saved(config: &Value) -> Option<Usage> {
    let cached = &config["cachedUsageUtilization"];
    if cached["accountUuid"] != config["oauthAccount"]["accountUuid"] {
        return None;
    }
    parse(
        &cached["utilization"],
        cached["fetchedAtMs"].as_u64()? / 1000,
    )
}

/// "Team 5x" from the subscription "team" and the tier "default_claude_max_5x".
fn plan(subscription: Option<&str>, tier: Option<&str>) -> Option<String> {
    let mut chars = subscription?.chars();
    let mut name: String = chars.next()?.to_uppercase().chain(chars).collect();
    if let Some(multiple) = tier
        .and_then(|tier| tier.rsplit('_').next())
        .filter(|last| {
            last.strip_suffix('x')
                .is_some_and(|times| times.parse::<u32>().is_ok())
        })
    {
        name = format!("{name} {multiple}");
    }
    Some(name.replace('_', " "))
}

/// Whose readings a line of deck's `usage` file has: the account's folder and the login.
fn owner(account: &Account) -> String {
    format!(
        "{}\t{}",
        account.dir.display(),
        account.email.as_deref().unwrap_or_default()
    )
}

/// A reading as a line of deck's `usage` file: whose, when it was read, and each limit's use and
/// reset, tab-separated; a limit not read leaves its two empty.
fn line(account: &Account, usage: &Usage) -> String {
    let window = |window: Option<Window>| match window {
        Some(Window { used, resets_at }) => {
            format!(
                "{used}\t{}",
                resets_at.map(|at| at.to_string()).unwrap_or_default()
            )
        }
        None => "\t".into(),
    };
    format!(
        "{}\t{}\t{}\t{}\n",
        owner(account),
        usage.as_of,
        window(usage.session),
        window(usage.week)
    )
}

/// Whose a line is, and its reading.
fn unline(line: &str) -> Option<(&str, Usage)> {
    let fields: Vec<&str> = line.rsplitn(6, '\t').collect();
    let [week_at, week, session_at, session, as_of, owner] = fields[..] else {
        return None;
    };
    let window = |used: &str, at: &str| {
        Some(Window {
            used: used.parse().ok()?,
            resets_at: at.parse().ok(),
        })
    };
    let usage = Usage {
        session: window(session, session_at),
        week: window(week, week_at),
        as_of: as_of.parse().ok()?,
    };
    Some((owner, usage))
}

/// The readings of `account`'s login in deck's `usage` file, oldest first and once each. The file
/// loses the ones older than `HISTORY`, of every account, on the way.
fn kept(file: &Path, account: &Account, now: u64) -> Vec<Usage> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let recent: Vec<(&str, &str, Usage)> = text
        .lines()
        .filter_map(|line| unline(line).map(|(owner, usage)| (line, owner, usage)))
        .filter(|(.., usage)| usage.as_of + HISTORY >= now)
        .collect();
    if recent.len() < text.lines().count() {
        // ponytail: a reading another deck appends meanwhile is lost, one point of its chart; a
        // lock on the file if that ever shows.
        let lines: String = recent
            .iter()
            .map(|(line, ..)| format!("{line}\n"))
            .collect();
        let temp = file.with_extension(std::process::id().to_string());
        if std::fs::write(&temp, lines)
            .and_then(|()| std::fs::rename(&temp, file))
            .is_err()
        {
            let _ = std::fs::remove_file(&temp);
        }
    }
    let owner = owner(account);
    let mut mine: Vec<Usage> = recent
        .into_iter()
        .filter(|(_, of, _)| *of == owner)
        .map(|(.., usage)| usage)
        .collect();
    mine.sort_by_key(|usage| usage.as_of);
    mine.dedup_by_key(|usage| usage.as_of);
    mine
}

/// `usage` at the end of deck's `usage` file. Where it cannot be written, the chart lasts only
/// while deck runs.
fn keep(file: &Path, account: &Account, usage: &Usage) {
    let _ = file.parent().map(crate::saved::create_dir);
    if let Ok(mut out) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = out.write_all(line(account, usage).as_bytes());
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn text(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn calls_each_account_by_its_number_and_reads_the_default_ones_settings_beside_it() {
        let home = crate::agy::home_dir().unwrap();
        let dirs = [".claude-10", ".claude-2", ".claude", "trabalho"].map(|dir| home.join(dir));
        let accounts = Account::of(&dirs);
        let labels: Vec<&str> = accounts
            .iter()
            .map(|account| account.label.as_str())
            .collect();
        assert_eq!(labels, ["1", "2", "10", "trabalho"]);
        assert!(accounts[0].default && !accounts[1].default);
        assert_eq!(accounts[0].global_config(), home.join(".claude.json"));
        assert_eq!(
            accounts[1].global_config(),
            home.join(".claude-2/.claude.json")
        );
    }

    #[test]
    fn reads_nothing_until_the_fleet_shows_and_then_who_is_logged_in_at_once() {
        let home = crate::saved::tests::scratch("fleet-reader");
        let dir = home.join(".claude-2");
        std::fs::create_dir_all(&dir).unwrap();
        // No .credentials.json: no login to ask the usage with, and no curl.
        let config = json!({
            "oauthAccount": {"accountUuid": "a", "emailAddress": "ana@acme.ai"},
            "cachedUsageUtilization": {"fetchedAtMs": 9000, "accountUuid": "a",
                "utilization": {"five_hour": {"utilization": 12.0}}},
        });
        std::fs::write(dir.join(".claude.json"), config.to_string()).unwrap();
        let reader = Reader::spawn(Account::of(std::slice::from_ref(&dir)), None);
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            reader.latest().is_none(),
            "the tab never showed: nothing read"
        );
        reader.watch(true);
        let start = std::time::Instant::now();
        let read = loop {
            if let Some(read) = reader.latest() {
                break read;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "nothing read");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(read[0].read && read[0].label == "2");
        assert_eq!(read[0].email.as_deref(), Some("ana@acme.ai"));
        assert_eq!(read[0].usage.as_ref().unwrap().session.unwrap().used, 12.0);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn keeps_each_reading_of_the_last_hours_once() {
        let reading = |as_of| Usage {
            as_of,
            ..Usage::default()
        };
        let mut account = Account::default();
        for as_of in [100, 100, 280, 460] {
            account.usage = Some(reading(as_of));
            account.remember(500);
        }
        let read: Vec<u64> = account.history.iter().map(|usage| usage.as_of).collect();
        assert_eq!(read, [100, 280, 460]);
        account.remember(HISTORY + 300);
        let read: Vec<u64> = account.history.iter().map(|usage| usage.as_of).collect();
        assert_eq!(read, [460], "older than {HISTORY} s goes");
    }

    #[test]
    fn keeps_the_readings_of_each_login_for_the_next_deck_and_only_a_week() {
        let home = crate::saved::tests::scratch("fleet-usage");
        let file = home.join("deck/usage");
        let account = |dir: &str, email: &str| Account {
            dir: PathBuf::from(dir),
            email: Some(email.into()),
            ..Account::default()
        };
        let ana = account("/h/.claude", "ana@acme.ai");
        let reading = |as_of, used| Usage {
            session: Some(Window {
                used,
                resets_at: Some(as_of + 3600),
            }),
            week: None,
            as_of,
        };
        keep(&file, &ana, &reading(100, 12.5));
        keep(
            &file,
            &account("/h/.claude", "bia@acme.ai"),
            &reading(200, 50.0),
        );
        keep(
            &file,
            &account("/h/.claude-2", "ana@acme.ai"),
            &reading(300, 70.0),
        );
        // Two decks keep the copy Claude Code saved, each once.
        keep(&file, &ana, &reading(400, 30.0));
        keep(&file, &ana, &reading(400, 30.0));
        assert_eq!(
            kept(&file, &ana, 500),
            [reading(100, 12.5), reading(400, 30.0)]
        );
        // A week on, the older readings leave the file, of every account.
        assert_eq!(kept(&file, &ana, 100 + HISTORY + 1), [reading(400, 30.0)]);
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 4);

        // A deck keeps what it reads, the next opens with it, and another login starts anew.
        let dir = home.join(".claude-2");
        std::fs::create_dir_all(&dir).unwrap();
        let login = |email: &str| {
            let config = json!({
                "oauthAccount": {"accountUuid": "a", "emailAddress": email},
                "cachedUsageUtilization": {"fetchedAtMs": now() * 1000, "accountUuid": "a",
                    "utilization": {"seven_day": {"utilization": 41.0}}},
            });
            std::fs::write(dir.join(".claude.json"), config.to_string()).unwrap();
        };
        let deck = || Watch::all(Account::of(std::slice::from_ref(&dir)), Some(file.clone()));
        login("ana@acme.ai");
        let mut first = deck();
        first[0].know();
        let mut next = deck();
        next[0].know();
        assert_eq!(next[0].account.history, first[0].account.history);
        assert_eq!(next[0].account.history.len(), 1, "kept once");
        login("bia@acme.ai");
        next[0].know();
        assert_eq!(next[0].account.history.len(), 1, "bia's only");
        // The first deck to open took the readings of a week ago out.
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 2);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn reads_the_usage_live_or_as_claude_code_saved_it() {
        let answer = json!({
            "five_hour": {"utilization": 57.0, "resets_at": "2026-10-13T16:00:00+00:00"},
            "seven_day": {"utilization": 130.0, "resets_at": "2026-10-16T09:00:00.123Z"},
        });
        let usage = parse(&answer, 7).unwrap();
        let session = usage.session.unwrap();
        assert_eq!(
            (session.used, session.resets_at),
            (57.0, Some(1_791_907_200))
        );
        assert_eq!(usage.week.unwrap().used, 100.0);
        assert_eq!(usage.as_of, 7);
        assert_eq!(parse(&json!({}), 7), None);

        let config = |owner: &str| {
            json!({
                "oauthAccount": {"accountUuid": "a"},
                "cachedUsageUtilization": {"fetchedAtMs": 9000, "accountUuid": owner, "utilization": answer},
            })
        };
        assert_eq!(saved(&config("a")).unwrap().as_of, 9);
        assert_eq!(saved(&config("b")), None, "figures of another login");
        // The newer of the two wins.
        let mut watch = Watch::new(Account::default());
        watch.live = Some(Usage {
            as_of: 8,
            ..usage.clone()
        });
        assert_eq!(watch.newest(Some(&config("a"))).unwrap().as_of, 9);
        watch.live = Some(Usage { as_of: 10, ..usage });
        assert_eq!(watch.newest(Some(&config("a"))).unwrap().as_of, 10);
    }

    #[cfg(unix)]
    #[test]
    fn has_claude_code_renew_an_old_login_before_asking_with_it() {
        let home = crate::saved::tests::scratch("fleet-renew");
        let dir = home.join(".claude-2");
        std::fs::create_dir_all(&dir).unwrap();
        let login = |token: &str, expires: u64| {
            let login = json!({"claudeAiOauth": {"accessToken": token, "refreshToken": "r",
                "expiresAt": expires}});
            std::fs::write(dir.join(".credentials.json"), login.to_string()).unwrap();
        };
        // A Claude Code that renews the login of the account it runs in, and says how it ran.
        let program = home.join("claude");
        let called = home.join("called");
        let renewed = r#"{"claudeAiOauth":{"accessToken":"t2","refreshToken":"r2","expiresAt":9999999999000}}"#;
        crate::saved::tests::executable(
            &program,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$CLAUDE_CONFIG_DIR\" \"$@\" > '{}'\n\
                 printf '%s' '{renewed}' > \"$CLAUDE_CONFIG_DIR/.credentials.json\"\n",
                called.display()
            ),
        );
        login("t", 1_000_030_000);
        let mut watch = Watch::new(Account::of(std::slice::from_ref(&dir)).remove(0));
        watch.claude = program.to_string_lossy().into();
        watch.know();
        watch.renew(1_000_000);
        assert_eq!(
            std::fs::read_to_string(&called).unwrap(),
            format!("{}\nauth\nstatus\n--json\n", dir.display())
        );
        assert_eq!(watch.oauth.as_ref().unwrap()["accessToken"], "t2");
        // A token still good is not renewed.
        let _ = std::fs::remove_file(&called);
        watch.renew(1_000_000);
        assert!(!called.exists(), "renewed a token still good");

        // A Claude Code that could not renew it, as before the network comes up: why, and again
        // in a minute, with no question to the address.
        crate::saved::tests::executable(&program, "#!/bin/sh\nexit 0\n");
        login("t", 1_000_030_000);
        watch.know();
        watch.ask(1_000_000, None);
        assert_eq!(
            watch.account.refused,
            Some(Refusal {
                why: "login não renovado".into(),
                again: 1_000_060
            })
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn asks_nothing_with_a_token_left_old_and_names_plans_as_people_call_them() {
        let expiring = json!({"accessToken": "t", "expiresAt": 1_000_030_000_u64});
        assert_eq!(
            ask(&expiring, 1_000_000),
            (Err("login não renovado".into()), 60)
        );
        assert_eq!(ask(&json!({}), 1_000_000), (Err("sem login".into()), 300));
        // A refusal keeps the last reading shown, and says why and when deck asks again.
        let mut watch = Watch::new(Account::default());
        let read = Usage {
            as_of: 999_000,
            ..Usage::default()
        };
        watch.live = Some(read.clone());
        watch.oauth = Some(json!({}));
        watch.ask(1_000_000, None);
        assert_eq!(watch.account.usage, Some(read.clone()));
        assert_eq!(
            watch.account.refused,
            Some(Refusal {
                why: "sem login".into(),
                again: 1_000_300
            })
        );
        // A token with nothing to renew it by keeps the last reading too, and deck looks again in
        // a minute.
        watch.oauth = Some(expiring);
        watch.ask(1_000_000, None);
        assert_eq!(watch.account.usage, Some(read));
        assert_eq!(watch.ask_after, 1_000_060);
        assert_eq!(
            plan(Some("team"), Some("default_claude_max_5x")).as_deref(),
            Some("Team 5x")
        );
        assert_eq!(
            plan(Some("max"), Some("default_claude_max_20x")).as_deref(),
            Some("Max 20x")
        );
        assert_eq!(
            plan(Some("team"), Some("default_raven")).as_deref(),
            Some("Team")
        );
        assert_eq!(plan(None, Some("default_raven")), None);
    }

    #[test]
    fn orders_claude_accounts_before_agy_accounts_with_gemini_defaults() {
        let sources = [
            (
                PathBuf::from("/home/ana/.gemini/antigravity-cli-2"),
                Provider::Agy,
            ),
            (PathBuf::from("/home/ana/.claude-2"), Provider::Claude),
            (
                PathBuf::from("/home/ana/.gemini/antigravity-cli"),
                Provider::Agy,
            ),
            (PathBuf::from("/home/ana/.claude"), Provider::Claude),
        ];
        let accounts = Account::of_sources(&sources);
        let labels: Vec<(&str, Provider)> = accounts
            .iter()
            .map(|a| (a.label.as_str(), a.provider))
            .collect();
        assert_eq!(
            labels,
            [
                ("1", Provider::Claude),
                ("2", Provider::Claude),
                ("agy", Provider::Agy),
                ("agy-2", Provider::Agy),
            ]
        );
        assert_eq!(accounts[2].org.as_deref(), Some("Antigravity"));
        assert_eq!(accounts[2].plan.as_deref(), Some("Gemini"));
    }

    #[cfg(unix)]
    #[test]
    fn reads_agy_account_email_and_usage_from_cli() {
        let home = crate::saved::tests::scratch("fleet-agy");
        let dir = home.join(".gemini/antigravity-cli");
        std::fs::create_dir_all(&dir).unwrap();
        let program = home.join("agy");
        let usage_json = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.8,"reset_time":"2026-12-27T19:00:00Z"},{"id":"gemini-5h","window":"5h","remaining_fraction":0.4,"reset_time":"2026-12-21T00:00:00Z"}]}]}}}"#;
        crate::saved::tests::executable(
            &program,
            &format!(
                "#!/bin/sh\nif [ \"$1\" = \"login\" ]; then\n  echo 'Signed in as ana@google.dev (Google OAuth).'\nelse\n  printf '%s\\n' '{usage_json}'\nfi\n"
            ),
        );
        let account = Account::of_sources(&[(dir.clone(), Provider::Agy)]).remove(0);
        let mut watch = Watch::new(account);
        watch.agy = program.to_string_lossy().into();
        watch.know();
        watch.ask(1_790_000_000, None);
        assert_eq!(watch.account.email.as_deref(), Some("ana@google.dev"));
        assert!(watch.account.refused.is_none());
        let usage = watch.account.usage.as_ref().unwrap();
        assert!((usage.session.unwrap().used - 60.0).abs() < 0.01);
        assert!((usage.week.unwrap().used - 20.0).abs() < 0.01);
        let _ = std::fs::remove_dir_all(&home);
    }
}
