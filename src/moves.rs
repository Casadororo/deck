//! The states of the PRs deck shows, asked on GitHub while they are open, and the PRs of the
//! branches the sessions pushed.
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::scan::{Agent, Snapshot};

/// Whether a word can be a GitHub owner or repository: nothing a shell or a flag parser reads.
pub fn github_name(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with('-')
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Parse only GitHub PR URLs; never pass a URL or repository-controlled flags to a shell.
fn pull_request(url: &str) -> Option<(String, String)> {
    let path = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))?;
    let parts: Vec<_> = path.trim_end_matches('/').split('/').collect();
    if parts.len() != 4 || parts[2] != "pull" {
        return None;
    }
    if !parts[..2].iter().all(|word| github_name(word)) {
        return None;
    }
    if parts[3].is_empty() || !parts[3].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((format!("{}/{}", parts[0], parts[1]), parts[3].into()))
}

/// The pull requests whose head is a branch of a repository (`owner/repo`), newest first, each
/// with when it closed or merged. Forks' branches of the same name left out.
pub fn github_heads((repo, branch): &(String, String)) -> Result<Vec<Head>, String> {
    let args = [
        "pr",
        "list",
        &format!("--repo={repo}"),
        // Glued to its flag: a branch named like an option stays a branch.
        &format!("--head={branch}"),
        "--state=all",
        "--limit=20",
        "--json=url,closedAt,isCrossRepository",
    ];
    let text = gh(&args, &format!("{repo} {branch}"))?;
    let list: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(list
        .iter()
        .filter(|pr| pr["isCrossRepository"] == false)
        .filter_map(|pr| {
            Some(Head {
                url: pr["url"].as_str()?.trim_end_matches('/').to_string(),
                closed: pr["closedAt"].as_str().and_then(crate::scan::parse_iso),
            })
        })
        .collect())
}

/// What gh prints, run without a shell; `what` names what it asked, in the errors.
fn gh(args: &[&str], what: &str) -> Result<String, String> {
    let mut child = Command::new("gh")
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("gh: {e}; confira gh auth login"))?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err(format!("não consultei {what}; confira o acesso do gh"));
            }
            let mut text = String::new();
            child
                .stdout
                .take()
                .ok_or("gh não respondeu")?
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            return Ok(text);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("GitHub não respondeu para {what}"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// How long GitHub's answer for a pull request still open holds before it is asked again.
const WATCH: Duration = Duration::from_secs(5 * 60);

/// The pull requests deck shows, asked on GitHub on a thread of their own while not merged or
/// closed, each at most once every [`WATCH`]: Claude Code's cache, where deck reads their states,
/// renews only while a session works, and an agent left idle showed its PR open after the merge.
pub struct Watch {
    ask: Asks<String>,
    answers: Receiver<(String, Info)>,
    /// Each pull request as GitHub last said it.
    states: HashMap<String, Info>,
}

impl Watch {
    pub fn spawn(info: impl Fn(&str) -> Result<Info, String> + Send + Sync + 'static) -> Self {
        let (ask, answers) = ask_github("deck-prs", move |link: &String| info(link));
        Self {
            ask,
            answers,
            states: HashMap::new(),
        }
    }

    /// The states of `snap`, Claude Code's, with what GitHub said since, which wins unless the
    /// cache already knows the pull request merged or closed; the ones still open go to be asked.
    /// Back come the ones GitHub said reviewed for their author to answer, when it said them
    /// otherwise before: none the first time it answers for one, as when deck opens.
    pub fn update(&mut self, snap: &mut Snapshot) -> Vec<(String, Info)> {
        let mut reviewed = Vec::new();
        for (link, info) in self.answers.try_iter() {
            let before = self.states.insert(link.clone(), info.clone());
            if info.look() == "REVIEWED" && before.is_some_and(|before| before.look() != "REVIEWED")
            {
                reviewed.push((link, info));
            }
        }
        for (link, info) in &self.states {
            let cached = snap.prs.entry(link.clone()).or_default();
            if !finished(cached) {
                *cached = info.look().to_string();
            }
        }
        let links = snap.sessions.iter().flat_map(|agent: &Agent| &agent.prs);
        let open = links
            .map(|link| link.trim_end_matches('/').to_string())
            .filter(|link| !snap.prs.get(link).is_some_and(|state| finished(state)))
            .collect();
        let _ = self.ask.send((open, false));
        reviewed
    }
}

/// How many questions go to GitHub at once: gh takes half a second to answer each, and a dozen
/// branches asked one by one took eight.
const AT_ONCE: usize = 8;

/// What goes to GitHub: a list, and whether to ask again what was asked lately.
type Asks<K> = Sender<(Vec<K>, bool)>;

/// A thread of its own that asks GitHub with `answer`, [`AT_ONCE`] at a time, each thing at most
/// once every [`WATCH`] unless the list says again: the newest list sent is what it asks, and
/// each answer comes back with what it answers.
fn ask_github<K, V>(
    name: &str,
    answer: impl Fn(&K) -> Result<V, String> + Send + Sync + 'static,
) -> (Asks<K>, Receiver<(K, V)>)
where
    K: Clone + Eq + std::hash::Hash + Send + Sync + 'static,
    V: Send + 'static,
{
    let (ask, asked) = mpsc::channel::<(Vec<K>, bool)>();
    let (send, answers) = mpsc::channel();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut when: HashMap<K, Instant> = HashMap::new();
            while let Ok(list) = asked.recv() {
                // Only the newest list: the ones before it came while GitHub answered.
                let (keys, again) = asked.try_iter().last().unwrap_or(list);
                let keys: Vec<K> = (keys.into_iter())
                    .filter(|key| again || !when.get(key).is_some_and(|at| at.elapsed() < WATCH))
                    .collect();
                for some in keys.chunks(AT_ONCE) {
                    let answered: Vec<Result<V, String>> = std::thread::scope(|scope| {
                        let asks: Vec<_> = (some.iter())
                            .map(|key| scope.spawn(|| answer(key)))
                            .collect();
                        (asks.into_iter())
                            .map(|ask| ask.join().unwrap_or_else(|_| Err("gh caiu".into())))
                            .collect()
                    });
                    for (key, value) in some.iter().zip(answered) {
                        when.insert(key.clone(), Instant::now());
                        if let Ok(value) = value
                            && send.send((key.clone(), value)).is_err()
                        {
                            return;
                        }
                    }
                }
            }
        })
        .expect("a thread to ask GitHub");
    (ask, answers)
}

/// A pull request whose head is a branch, and when it closed or merged.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub url: String,
    pub closed: Option<u64>,
}

/// What GitHub answers on a thread of its own, [`ask_github`], kept as it comes.
pub struct Asked<K, V> {
    ask: Asks<K>,
    answers: Receiver<(K, V)>,
    /// What GitHub last said of each.
    pub known: HashMap<K, V>,
}

impl<K, V> Asked<K, V>
where
    K: Clone + Eq + std::hash::Hash + Send + Sync + 'static,
    V: Send + 'static,
{
    pub fn spawn(
        name: &str,
        answer: impl Fn(&K) -> Result<V, String> + Send + Sync + 'static,
    ) -> Self {
        let (ask, answers) = ask_github(name, answer);
        Self {
            ask,
            answers,
            known: HashMap::new(),
        }
    }

    /// Asks for `keys`, the ones asked in the last [`WATCH`] left out.
    pub fn ask(&self, keys: Vec<K>) {
        let _ = self.ask.send((keys, false));
    }

    /// Asks for `keys` again now, however recently they were asked.
    pub fn again(&self, keys: Vec<K>) {
        let _ = self.ask.send((keys, true));
    }

    /// Takes what GitHub said since: whether it said anything.
    pub fn take(&mut self) -> bool {
        let answers: Vec<(K, V)> = self.answers.try_iter().collect();
        let came = !answers.is_empty();
        self.known.extend(answers);
        came
    }
}

/// The pull requests of the branches the sessions pushed, asked on GitHub on a thread of their
/// own: `git push` names the branch and the repository, never the PR. Each repository's
/// (`owner/repo`) branch, with its pull requests.
pub struct Heads(Asked<(String, String), Vec<Head>>);

impl Heads {
    pub fn spawn(
        heads: impl Fn(&(String, String)) -> Result<Vec<Head>, String> + Send + Sync + 'static,
    ) -> Self {
        Self(Asked::spawn("deck-heads", heads))
    }

    /// Takes what GitHub said since, and asks for the branches of `pushes` (repository, branch
    /// and when) without a pull request that got the push: the ones never asked, and the ones
    /// pushed in the last day, whose PR may open after the push.
    pub fn update(&mut self, pushes: &[(String, String, u64)], now: u64) {
        self.0.take();
        let mut ask: Vec<(String, String)> = Vec::new();
        for (repo, branch, at) in pushes {
            let key = (repo.clone(), branch.clone());
            let asked = self.0.known.contains_key(&key);
            if self.prs(&key, *at).next().is_none()
                && (!asked || at + 24 * 3600 >= now)
                && !ask.contains(&key)
            {
                ask.push(key);
            }
        }
        self.0.ask(ask);
    }

    /// The pull requests that got a push of the branch at `at`: the ones not closed before it.
    pub fn prs(&self, key: &(String, String), at: u64) -> impl Iterator<Item = &String> {
        (self.0.known.get(key).into_iter().flatten())
            .filter(move |head| head.closed.is_none_or(|closed| closed >= at))
            .map(|head| &head.url)
    }
}

/// What the PRs menu says of a pull request, as GitHub answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub title: String,
    /// `OPEN`, `DRAFT`, `MERGED` or `CLOSED`, as Claude Code's cache says it.
    pub state: String,
    /// The checks passed, failed and still running.
    pub checks: (usize, usize, usize),
    /// `APPROVED`, `CHANGES_REQUESTED` or `REVIEW_REQUIRED`; none where nobody is asked.
    pub review: Option<String>,
    /// Who else reviewed it asking for changes or commenting, while nobody is asked to review it
    /// now: its author's turn, when any.
    pub to_answer: Vec<String>,
    /// It has the label `review-ok`, someone is asked to review it, and everyone who
    /// reviewed is asked again: the reviewers' turn, every one of them.
    pub in_review: bool,
    pub additions: u64,
    pub deletions: u64,
    /// Its branch and the one it goes into.
    pub head: String,
    pub base: String,
    /// Who opened it, and when it last changed, in Unix seconds.
    pub author: String,
    pub updated: Option<u64>,
    /// The names of the checks that failed.
    pub failing: Vec<String>,
}

/// A pull request as `gh pr view --json` writes it, each check with the workflow run of its
/// check suite, which `gh pr view` leaves out: a check a job posts through the API, as reviewdog
/// does, has no link to a job, and GitHub hangs it on any run of any workflow.
const VIEW: &str = r#"
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) { pullRequest(number: $number) {
    title state isDraft reviewDecision additions deletions headRefName baseRefName updatedAt
    author { login }
    labels(first: 100) { nodes { name } }
    reviewRequests(first: 100) { nodes { requestedReviewer { ... on User { login } ... on Team { name } } } }
    latestReviews(first: 100) { nodes { author { login } state } }
    commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes {
      ... on CheckRun { name status conclusion startedAt
        checkSuite { workflowRun { databaseId workflow { name } } } }
      ... on StatusContext { context state }
    } } } } } }
  } }
}"#;
const VIEW_JQ: &str = ".data.repository.pullRequest
    | .labels |= .nodes | .latestReviews |= .nodes
    | .reviewRequests |= [.nodes[].requestedReviewer]
    | .statusCheckRollup = [.commits.nodes[].commit.statusCheckRollup.contexts.nodes[]?
        | .workflowName = .checkSuite.workflowRun.workflow.name
        | .run = .checkSuite.workflowRun.databaseId]";

/// The title, the state, the checks, the review and the size of a pull request, on GitHub.
pub fn github_info(url: &str) -> Result<Info, String> {
    let (repo, number) =
        pull_request(url).ok_or_else(|| format!("link de PR não suportado: {url}"))?;
    let (owner, name) = repo.split_once('/').unwrap_or_default();
    let args = [
        "api",
        "graphql",
        "-f",
        &format!("query={VIEW}"),
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={name}"),
        "-F",
        &format!("number={number}"),
        "--jq",
        VIEW_JQ,
    ];
    info(&gh(&args, &format!("{repo}#{number}"))?)
}

impl Info {
    /// The state a list colors it by, the first that holds: merged, closed, open and reviewed for
    /// its author to answer, open and approved, its CI failing, its CI running, open and in
    /// review, a draft, open.
    pub fn look(&self) -> &str {
        match self.state.as_str() {
            "MERGED" | "CLOSED" => &self.state,
            "OPEN" if !self.to_answer.is_empty() => "REVIEWED",
            "OPEN" if self.review.as_deref() == Some("APPROVED") => "APPROVED",
            _ if self.checks.1 > 0 => "FAILING",
            _ if self.checks.2 > 0 => "RUNNING",
            "OPEN" if self.in_review => "IN_REVIEW",
            state => state,
        }
    }
}

/// What `gh pr view --json` says, as the menu shows it. A check run counts by its conclusion,
/// a status by its state; one without either still runs. A check that ran again on the same
/// commit counts by its newest run, as `gh pr checks` shows it: a failure the rerun fixed is gone.
/// A check of a workflow run that a newer run of its workflow replaced doesn't count, as the PR's
/// page hides it: the job the newer run cancelled, before that run got to the same job, was no
/// failure, nor the report a job of another workflow posted and GitHub hung on that run.
fn info(text: &str) -> Result<Info, String> {
    let pr: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut checks = (0, 0, 0);
    let mut failing = Vec::new();
    let all = pr["statusCheckRollup"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    fn key(check: &serde_json::Value) -> (Option<&str>, Option<&str>) {
        let name = check["name"].as_str().or(check["context"].as_str());
        (check["workflowName"].as_str(), name)
    }
    // One not started yet is queued after the runs that did.
    fn started(check: &serde_json::Value) -> &str {
        check["startedAt"]
            .as_str()
            .filter(|at| !at.starts_with("0001"))
            .unwrap_or("9999")
    }
    // The workflow run of a GitHub Actions check, from its check suite.
    fn run(check: &serde_json::Value) -> Option<u64> {
        check["run"].as_u64()
    }
    for (i, check) in all.iter().enumerate() {
        let rerun = all.iter().enumerate().any(|(j, other)| {
            (key(other) == key(check) && (started(other), j) > (started(check), i))
                || (run(check).is_some()
                    && other["workflowName"] == check["workflowName"]
                    && run(other) > run(check))
        });
        if rerun {
            continue;
        }
        match check["conclusion"].as_str().or(check["state"].as_str()) {
            Some("SUCCESS" | "NEUTRAL" | "SKIPPED") => checks.0 += 1,
            Some("FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED")
            | Some("STARTUP_FAILURE" | "STALE") => {
                checks.1 += 1;
                let name = check["name"].as_str().or(check["context"].as_str());
                failing.extend(name.map(str::to_string));
            }
            _ => checks.2 += 1,
        }
    }
    let text = |field: &str| pr[field].as_str().unwrap_or_default().to_string();
    let list = |field: &str| pr[field].as_array().map_or(&[][..], Vec::as_slice);
    let author = pr["author"]["login"].as_str().unwrap_or_default();
    let state = pr["state"].as_str().unwrap_or_default();
    Ok(Info {
        title: pr["title"].as_str().unwrap_or_default().to_string(),
        state: if state == "OPEN" && pr["isDraft"] == true {
            "DRAFT".into()
        } else {
            state.into()
        },
        checks,
        review: pr["reviewDecision"]
            .as_str()
            .filter(|review| !review.is_empty())
            .map(str::to_string),
        to_answer: (list("latestReviews").iter())
            .filter(|_| list("reviewRequests").is_empty())
            .filter(|review| {
                review["author"]["login"] != author
                    && matches!(
                        review["state"].as_str(),
                        Some("CHANGES_REQUESTED" | "COMMENTED")
                    )
            })
            .filter_map(|review| review["author"]["login"].as_str().map(str::to_string))
            .collect(),
        in_review: list("labels")
            .iter()
            .any(|label| label["name"] == "review-ok")
            && !list("reviewRequests").is_empty()
            && list("latestReviews").iter().all(|review| {
                let login = &review["author"]["login"];
                login == author
                    || (list("reviewRequests").iter()).any(|asked| &asked["login"] == login)
            }),
        additions: pr["additions"].as_u64().unwrap_or(0),
        deletions: pr["deletions"].as_u64().unwrap_or(0),
        head: text("headRefName"),
        base: text("baseRefName"),
        author: author.to_string(),
        updated: pr["updatedAt"].as_str().and_then(crate::scan::parse_iso),
        failing,
    })
}

fn finished(state: &str) -> bool {
    matches!(state, "MERGED" | "CLOSED")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn github_urls_and_states_never_turn_errors_or_closed_prs_into_merges() {
        assert_eq!(
            pull_request("https://github.com/acme/repo/pull/123"),
            Some(("acme/repo".into(), "123".into()))
        );
        for url in [
            "https://github.com.evil/acme/repo/pull/1",
            "https://github.com/acme/repo/issues/1",
            "https://github.com/-x/repo/pull/1",
            "https://github.com/acme/repo/pull/--help",
        ] {
            assert!(pull_request(url).is_none());
        }
    }

    #[test]
    fn the_prs_menu_counts_the_checks_by_conclusion_and_a_draft_as_such() {
        let text = r#"{"title":"Nota","state":"OPEN","isDraft":true,"reviewDecision":"",
            "additions":3,"deletions":1,"headRefName":"fix/nota","baseRefName":"main",
            "author":{"login":"ana"},"updatedAt":"2026-10-19T10:00:00Z","statusCheckRollup":[
            {"__typename":"CheckRun","name":"lint","status":"COMPLETED","conclusion":"SUCCESS"},
            {"__typename":"CheckRun","name":"docs","status":"COMPLETED","conclusion":"SKIPPED"},
            {"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"FAILURE"},
            {"__typename":"CheckRun","name":"e2e","status":"IN_PROGRESS","conclusion":""},
            {"__typename":"StatusContext","context":"deploy","state":"PENDING"},
            {"__typename":"StatusContext","context":"labels / tipo","state":"ERROR"}]}"#;
        assert_eq!(
            info(text),
            Ok(Info {
                title: "Nota".into(),
                state: "DRAFT".into(),
                checks: (2, 2, 2),
                review: None,
                to_answer: Vec::new(),
                in_review: false,
                additions: 3,
                deletions: 1,
                head: "fix/nota".into(),
                base: "main".into(),
                author: "ana".into(),
                updated: crate::scan::parse_iso("2026-10-19T10:00:00Z"),
                failing: vec!["test".into(), "labels / tipo".into()],
            })
        );
        // Its CI failing tells more than the draft, the merge more than the CI.
        let failing = info(text).unwrap();
        assert_eq!(failing.look(), "FAILING");
        // Its CI still running, with nothing failed: it says so over the draft, and over in review.
        let running = Info {
            checks: (2, 0, 2),
            ..failing.clone()
        };
        assert_eq!(running.look(), "RUNNING");
        let in_review = Info {
            state: "OPEN".into(),
            in_review: true,
            ..running
        };
        assert_eq!(in_review.look(), "RUNNING");
        let merged = Info {
            state: "MERGED".into(),
            ..failing
        };
        assert_eq!(merged.look(), "MERGED");
        // Approved tells more than its CI, less than the merge; a draft is no approval yet.
        let approved = Info {
            state: "OPEN".into(),
            review: Some("APPROVED".into()),
            ..merged
        };
        assert_eq!(approved.look(), "APPROVED");
        let draft = Info {
            state: "DRAFT".into(),
            ..approved
        };
        assert_eq!(draft.look(), "FAILING");
    }

    #[test]
    fn a_pull_request_reviewed_by_someone_else_is_its_authors_turn_until_asked_again() {
        // Bruno asked for changes, and nobody asked him again yet.
        let text = r#"{"state":"OPEN","author":{"login":"ana"},"reviewDecision":"CHANGES_REQUESTED",
            "latestReviews":[{"author":{"login":"bruno-dev"},"state":"CHANGES_REQUESTED"}],
            "reviewRequests":[]}"#;
        let reviewed = info(text).unwrap();
        assert_eq!(reviewed.to_answer, ["bruno-dev"]);
        assert_eq!(reviewed.look(), "REVIEWED");
        // A comment asks for an answer too.
        let commented = text.replace(r#""state":"CHANGES_REQUESTED"}"#, r#""state":"COMMENTED"}"#);
        assert_eq!(info(&commented).unwrap().look(), "REVIEWED");
        // Asked again, the reviewer's turn; approved, or only the author's own replies: not yet.
        let asked = text.replace(
            r#""reviewRequests":[]"#,
            r#""reviewRequests":[{"login":"bruno-dev"}]"#,
        );
        assert_eq!(info(&asked).unwrap().look(), "OPEN");
        let approved = text.replace("CHANGES_REQUESTED", "APPROVED");
        assert_eq!(info(&approved).unwrap().look(), "APPROVED");
        let own = text
            .replace("bruno-dev", "ana")
            .replace(r#""state":"CHANGES_REQUESTED"}"#, r#""state":"COMMENTED"}"#);
        assert_eq!(info(&own).unwrap().look(), "OPEN");
        // It tells more than an approval or its CI failing, less than the merge; a draft waits
        // for nobody.
        let failing = Info {
            review: Some("APPROVED".into()),
            checks: (0, 1, 0),
            ..reviewed
        };
        assert_eq!(failing.look(), "REVIEWED");
        let merged = Info {
            state: "MERGED".into(),
            ..failing.clone()
        };
        assert_eq!(merged.look(), "MERGED");
        let draft = Info {
            state: "DRAFT".into(),
            ..failing
        };
        assert_eq!(draft.look(), "FAILING");
    }

    #[test]
    fn a_super_reviewed_pull_request_is_in_review_while_every_reviewer_is_still_to_answer() {
        // review-ok, and Bruno asked to review, not yet.
        let text = r#"{"state":"OPEN","isDraft":false,"author":{"login":"ana"},
            "reviewDecision":"CHANGES_REQUESTED","latestReviews":[],
            "reviewRequests":[{"__typename":"User","login":"bruno-dev"}],
            "labels":[{"name":"Pending Review"},{"name":"review-ok"}]}"#;
        assert_eq!(info(text).unwrap().look(), "IN_REVIEW");
        // Without the label, or with nobody asked: open.
        let unlabeled = text.replace("review-ok", "Tipo - Melhoria");
        assert_eq!(info(&unlabeled).unwrap().look(), "OPEN");
        let unasked = text.replace(r#"{"__typename":"User","login":"bruno-dev"}"#, "");
        assert_eq!(info(&unasked).unwrap().look(), "OPEN");
        // Bruno asked again after his review: still his turn. Ana's own replies don't count.
        let again = text.replace(
            r#""latestReviews":[]"#,
            r#""latestReviews":[{"author":{"login":"bruno-dev"},"state":"CHANGES_REQUESTED"},
                {"author":{"login":"ana"},"state":"COMMENTED"}]"#,
        );
        assert_eq!(info(&again).unwrap().look(), "IN_REVIEW");
        // Carlo reviewed and was not asked again: not every reviewer waits.
        let one = text.replace(
            r#""latestReviews":[]"#,
            r#""latestReviews":[{"author":{"login":"CarloAlmeida"},"state":"COMMENTED"}]"#,
        );
        assert_eq!(info(&one).unwrap().look(), "OPEN");
        // Its CI failing tells more; a draft is in nobody's review.
        let failing = Info {
            checks: (0, 1, 0),
            ..info(text).unwrap()
        };
        assert_eq!(failing.look(), "FAILING");
        let draft = text.replace(r#""isDraft":false"#, r#""isDraft":true"#);
        assert_eq!(info(&draft).unwrap().look(), "DRAFT");
    }

    #[test]
    fn a_check_counts_by_its_newest_run_on_the_commit() {
        // PR Tests ran twice, brakeman failed the first time only.
        let text = r#"{"state":"OPEN","statusCheckRollup":[
            {"name":"run_brakeman","workflowName":"PR Tests","startedAt":"2026-10-19T17:35:43Z",
             "conclusion":"FAILURE"},
            {"name":"run_brakeman","workflowName":"PR Tests","startedAt":"2026-10-19T18:23:04Z",
             "conclusion":"SUCCESS"},
            {"name":"brakeman","workflowName":"ISO 42001","startedAt":"2026-10-19T17:35:40Z",
             "conclusion":"SUCCESS"},
            {"name":"run_tests","workflowName":"PR Tests","startedAt":"2026-10-19T17:36:09Z",
             "conclusion":"FAILURE"},
            {"name":"run_tests","workflowName":"PR Tests","startedAt":"0001-01-01T00:00:00Z",
             "status":"QUEUED","conclusion":""},
            {"name":"detect","workflowName":"PR Tests","startedAt":"2026-10-19T17:35:10Z",
             "conclusion":"SUCCESS"},
            {"name":"detect","workflowName":"RBIs","startedAt":"2026-10-19T17:35:10Z",
             "conclusion":"FAILURE"}]}"#;
        let info = info(text).unwrap();
        // The rerun of the tests still queued; the same name in another workflow its own check.
        assert_eq!(info.checks, (3, 1, 1));
        assert_eq!(info.failing, vec!["detect".to_string()]);
        assert_eq!(info.look(), "FAILING");
    }

    #[test]
    fn a_job_of_a_run_a_newer_run_replaced_is_no_failure() {
        // the run 3 cancelled the run 2, whose auto_fix_failures job it
        // hasn't got to yet: its tests still run, and nothing failed.
        let job = |name: &str, run: u32, started: &str, conclusion: &str| {
            format!(
                r#"{{"name":"{name}","workflowName":"PR Tests","startedAt":"{started}",
                "conclusion":"{conclusion}","run":{run}}}"#
            )
        };
        let rollup = |tests: &str| {
            let jobs = [
                job("run_tests", 1, "2026-11-18T16:05:04Z", "SKIPPED"),
                job("run_tests", 2, "2026-11-18T16:06:32Z", "CANCELLED"),
                job("auto_fix_failures", 1, "2026-11-18T16:05:04Z", "SKIPPED"),
                job("auto_fix_failures", 2, "2026-11-18T17:00:07Z", "CANCELLED"),
                job("run_rubocop", 3, "2026-11-18T16:59:09Z", "SUCCESS"),
                job("run_tests", 3, "2026-11-18T17:00:57Z", tests),
            ];
            info(&format!(
                r#"{{"state":"OPEN","statusCheckRollup":[{}]}}"#,
                jobs.join(",")
            ))
            .unwrap()
        };
        let running = rollup("");
        assert_eq!(running.checks, (1, 0, 1));
        assert_eq!(running.look(), "RUNNING");
        // The newest run failing still fails.
        assert_eq!(rollup("FAILURE").failing, vec!["run_tests".to_string()]);
    }

    #[test]
    fn a_report_github_hung_on_a_replaced_run_is_no_failure() {
        // PR Tests' run_brakeman passed and posted reviewdog's brakeman
        // report, failed, which GitHub hung on the Review gate's first run; a newer run of
        // the gate replaced it, and the PR's page shows every check green.
        let text = r#"{"state":"OPEN","statusCheckRollup":[
            {"name":"super_review_ok","workflowName":"Review gate","run":1,
             "startedAt":"2026-11-19T16:31:49Z","conclusion":"FAILURE"},
            {"name":"super_review_ok","workflowName":"Review gate","run":3,
             "startedAt":"2026-11-19T16:41:44Z","conclusion":"SUCCESS"},
            {"name":"run_brakeman","workflowName":"PR Tests","run":4,
             "startedAt":"2026-11-19T16:42:43Z","conclusion":"SUCCESS"},
            {"name":"brakeman","workflowName":"Review gate","run":1,
             "startedAt":"2026-11-19T16:45:29Z","conclusion":"FAILURE"}]}"#;
        let info = info(text).unwrap();
        assert_eq!((info.checks, info.look()), ((2, 0, 0), "OPEN"));
    }

    #[test]
    fn github_tells_the_merge_of_a_pull_request_claude_code_left_open() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        // GitHub: #2 merged while its agent sat idle, #1 still open.
        let mut watch = Watch::spawn(move |link: &str| {
            log.lock().unwrap().push(link.to_string());
            let merged = link.ends_with("/2");
            Ok(Info {
                state: if merged { "MERGED" } else { "OPEN" }.into(),
                ..Info::default()
            })
        });
        let pr = |n: u32| format!("https://github.com/acme/app/pull/{n}");
        let snap = |cache: &[(u32, &str)]| {
            let mut agent = Agent::made_up("a1", "idle", crate::scan::Activity::Idle);
            agent.prs = vec![pr(1), format!("{}/", pr(2)), pr(3)];
            Snapshot {
                sessions: vec![agent],
                prs: (cache.iter())
                    .map(|(n, state)| (pr(*n), state.to_string()))
                    .collect(),
                ..Snapshot::default()
            }
        };
        // Claude Code's cache, written before the idle agent's PR merged.
        let cache = [(1, "OPEN"), (2, "OPEN"), (3, "MERGED")];
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut now = snap(&cache);
        while watch.states.len() < 2 {
            assert!(Instant::now() < deadline, "GitHub's answers never came");
            std::thread::sleep(Duration::from_millis(10));
            now = snap(&cache);
            watch.update(&mut now);
        }
        assert_eq!(now.prs[&pr(2)], "MERGED");
        assert_eq!(now.prs[&pr(1)], "OPEN");
        // Each asked once however many scans went by, and the one already merged never.
        let mut once = asked.lock().unwrap().clone();
        once.sort();
        assert_eq!(once, [pr(1), pr(2)]);

        // Claude Code saw #1 merge after GitHub said it open: the older answer does not undo it.
        let mut later = snap(&[(1, "MERGED"), (2, "OPEN"), (3, "MERGED")]);
        watch.update(&mut later);
        assert_eq!(later.prs[&pr(1)], "MERGED");
        assert_eq!(later.prs[&pr(2)], "MERGED");
    }

    #[test]
    fn github_tells_a_pull_request_just_reviewed_once_and_not_the_ones_reviewed_before_deck() {
        let (ask, _asked) = mpsc::channel();
        let (send, answers) = mpsc::channel();
        let mut watch = Watch {
            ask,
            answers,
            states: HashMap::new(),
        };
        let pr = |n: u32| format!("https://github.com/acme/app/pull/{n}");
        let said = |state: &str, by: &[&str]| Info {
            state: state.into(),
            to_answer: by.iter().map(|login| login.to_string()).collect(),
            ..Info::default()
        };
        // #1 open and #2 already reviewed when deck opened: no news.
        send.send((pr(1), said("OPEN", &[]))).unwrap();
        send.send((pr(2), said("OPEN", &["caio"]))).unwrap();
        let mut snap = Snapshot::default();
        assert!(watch.update(&mut snap).is_empty());
        assert_eq!(snap.prs[&pr(2)], "REVIEWED");
        // Bruno reviews #1: once, with who; asked again the same, nothing new.
        send.send((pr(1), said("OPEN", &["bruno-dev"]))).unwrap();
        send.send((pr(2), said("OPEN", &["caio"]))).unwrap();
        let reviewed = watch.update(&mut snap);
        assert_eq!(reviewed.len(), 1, "{reviewed:?}");
        assert_eq!(reviewed[0].0, pr(1));
        assert_eq!(reviewed[0].1.to_answer, ["bruno-dev"]);
        send.send((pr(1), said("OPEN", &["bruno-dev"]))).unwrap();
        assert!(watch.update(&mut snap).is_empty());
        // Asked to review again, and reviewed again: news again.
        send.send((pr(1), said("OPEN", &[]))).unwrap();
        assert!(watch.update(&mut snap).is_empty());
        send.send((pr(1), said("OPEN", &["bruno-dev"]))).unwrap();
        assert_eq!(watch.update(&mut snap).len(), 1);
    }
}
