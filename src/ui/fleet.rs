//! The agents tab: the Claude Code accounts deck reads, each a card with how much of its limits went
//! in the last five hours and the last week, and every session of all of them, in your groups and
//! then by account and repository, in the order you leave them, each opened in its own account.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Clear, ListItem, Padding, Paragraph};
use unicode_width::UnicodeWidthStr;

use super::{
    Body, Cell, Details, Item, KEEP, Piece, Spot, Tab, View, age, ago, color, fit_left, fit_pieces,
    fitted, icon, item_texts, label, links, pad, paragraph, paragraph_upto, plural, prompt, select,
    spans_width, tilde, truncate_line,
};
use crate::agy::Provider;
use crate::fleet::{Account, HISTORY, Usage, Window};
use crate::keys::Action;
use crate::scan::{Activity, Agent};
use crate::theme::Palette;

/// Figures read longer ago than this show in grey, and the details say how old they are.
const STALE: u64 = 600;
/// A card is never narrower than this; fewer fit on a line, and the rest go to the next.
const CARD_MIN: usize = 34;
/// The cells of a card's chart, and the most a session's name takes.
const CHART: usize = 12;
/// The models a new session can run, as `claude --model` takes them.
pub const MODELS: [&str; 3] = ["opus", "sonnet", "haiku"];
/// The efforts a new session can run at, as `--effort` takes them; the first leaves it to the CLI.
pub const EFFORTS: [&str; 6] = ["padrão", "low", "medium", "high", "xhigh", "max"];

/// The models offered for a new session of `provider`.
pub fn models_for(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::Claude => &MODELS,
        Provider::Agy => &crate::agy::MODELS,
    }
}

/// Which provider the new-session box targets right now, given its chosen or auto account.
pub fn draft_provider(draft: &Draft, accounts: &[Account], auto: Option<usize>) -> Provider {
    draft
        .account
        .or(auto)
        .and_then(|at| accounts.get(at))
        .map_or(Provider::Claude, |account| account.provider)
}
/// The points of a limit a session already at work counts as used, for the readings to catch up.
const WORKING_SHARE: f64 = 5.0;
/// The points of the week a whole five hours spends: 13 to 16 in each account's readings of a
/// week of October 2026.
// ponytail: one figure for every account; from each account's history if their plans differ.
const WEEK_PER_FIVE: f64 = 0.15;
/// When the working day ends, in seconds from midnight in the machine's clock: a five hours that
/// turns before it fills again for the rest of the day, and one that turns after it is all that is
/// left of the day.
// ponytail: one hour for everyone, the 7pm the readings of October 2026 show; a setting if someone
// works to another.
const DAY_ENDS: i64 = 19 * 3600;

/// What the selection points at: an account, whose `claude agents` Enter opens, or a session of
/// one, by its account and its id.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Account(PathBuf),
    Session(PathBuf, String),
    /// The line of one of your groups, or of a section, by its place among them: Enter folds it
    /// and opens it, and renaming names it.
    Group(bool, usize),
}

/// A column of a session's line. The name is always there; the others show, in the order you
/// leave them, as the columns menu says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    /// Whose the session is, where the accounts are together.
    Account,
    Name,
    Model,
    Effort,
    Tokens,
    Pr,
    Folder,
    What,
    /// Where the columns after it start keeping to the line's end.
    Edge,
    Age,
}

impl Column {
    /// In the order deck comes with: what it asks or does right after its name.
    pub const ALL: [Column; 10] = [
        Column::Account,
        Column::Name,
        Column::What,
        Column::Edge,
        Column::Model,
        Column::Effort,
        Column::Tokens,
        Column::Pr,
        Column::Folder,
        Column::Age,
    ];

    /// Its name in the file that keeps the columns, and in the menu.
    pub fn name(self) -> &'static str {
        match self {
            Column::Account => "conta",
            Column::Name => "nome",
            Column::Model => "modelo",
            Column::Effort => "esforço",
            Column::Tokens => "tokens",
            Column::Pr => "pr",
            Column::Folder => "pasta",
            Column::What => "faz",
            Column::Edge => "direita",
            Column::Age => "tempo",
        }
    }

    fn said(self) -> &'static str {
        match self {
            Column::Account => "a conta (1), com as contas juntas",
            Column::Name => "o nome da sessão",
            Column::Model => "o modelo",
            Column::Effort => "o esforço (high)",
            Column::Tokens => "os tokens",
            Column::Pr => "o PR",
            Column::Folder => "a pasta do worktree (fix-login)",
            Column::What => "o que pergunta ou faz",
            Column::Edge => "à direita, na borda:",
            Column::Age => "há quanto tempo mudou (5m), sempre no fim",
        }
    }

    pub fn named(name: &str) -> Option<Column> {
        Column::ALL.into_iter().find(|column| column.name() == name)
    }
}

/// The columns as deck comes: all but the worktree's folder, which the repository's line says.
pub fn columns() -> Vec<(Column, bool)> {
    Column::ALL
        .into_iter()
        .map(|column| (column, column != Column::Folder))
        .collect()
}

/// A new session, as `claude agents` starts one: what to ask, and where and how it runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub prompt: crate::field::Field,
    /// The folders it can start in: the sessions' repositories and their neighbors, and the one
    /// chosen.
    pub folders: Vec<PathBuf>,
    pub folder: usize,
    /// The list of the choice lit, while it is open, as ui::select opens it.
    pub open: Option<select::Open>,
    /// The account chosen; none is auto, the one with the most room.
    pub account: Option<usize>,
    pub model: usize,
    /// Of EFFORTS.
    pub effort: usize,
    /// Which of the choices the keys change: the prompt, the folder, the account, the model, the
    /// effort.
    pub field: usize,
    /// Sent to `claude --bg`, its answer still to come: it goes when the session begins, and
    /// stays, what it says kept, when Claude Code refuses it.
    pub starting: bool,
}

impl Draft {
    pub const FIELDS: usize = 5;
    pub const FOLDER: usize = 1;
}

/// Whether a choice of the box is a select: all but the prompt.
pub fn is_select(field: usize) -> bool {
    field != 0
}

/// The options of a select of the box: the folders, auto and the
/// accounts, the models, the efforts.
pub fn items(
    draft: &Draft,
    field: usize,
    accounts: &[Account],
    auto: Option<usize>,
) -> Vec<select::Item> {
    let item = |label: String, detail: String| select::Item { label, detail };
    let named = |account: &Account| format!("{} {}", account.label, who(account));
    match field {
        0 => Vec::new(),
        Draft::FOLDER => draft
            .folders
            .iter()
            .map(|folder| {
                let name = folder
                    .file_name()
                    .map_or(String::new(), |name| name.to_string_lossy().into_owned());
                item(tilde(&folder.display().to_string()), name)
            })
            .collect(),
        2 => {
            let auto = auto
                .and_then(|at| accounts.get(at))
                .map_or("auto".into(), |account| {
                    format!("auto → {}", named(account))
                });
            std::iter::once(item(auto, "a de mais folga".into()))
                .chain(accounts.iter().map(|account| {
                    let fit = match fits(account) {
                        Some(true) => "cabe",
                        Some(false) => "pode não caber",
                        None => "",
                    };
                    item(named(account), fit.into())
                }))
                .collect()
        }
        3 => {
            let provider = draft_provider(draft, accounts, auto);
            models_for(provider)
                .iter()
                .map(|model| {
                    let detail = match provider {
                        Provider::Claude => String::new(),
                        Provider::Agy => crate::agy::model_detail(model).into(),
                    };
                    item((*model).into(), detail)
                })
                .collect()
        }
        _ => EFFORTS
            .iter()
            .map(|effort| item((*effort).into(), String::new()))
            .collect(),
    }
}

/// The option a select of the box or the form has, by its place among its items.
pub fn chosen(draft: &Draft, field: usize) -> usize {
    match field {
        0 => 0,
        Draft::FOLDER => draft.folder,
        2 => draft.account.map_or(0, |at| at + 1),
        3 => draft.model,
        _ => draft.effort,
    }
}

/// The option `at` of a select of the box or the form, chosen.
pub fn choose(draft: &mut Draft, field: usize, at: usize) {
    match field {
        0 => {}
        Draft::FOLDER => draft.folder = at,
        2 => draft.account = at.checked_sub(1),
        3 => draft.model = at,
        _ => draft.effort = at,
    }
}

/// The new session's select open, over the screen as a dropdown from its value on the line under
/// the box, in the footer: the list goes over the box and what is above it. Its options, for a
/// click.
pub(super) fn draw_list(frame: &mut Frame, view: &View, footer: Rect) -> Vec<(Rect, Spot)> {
    let Some(draft) = view
        .agents
        .draft
        .as_ref()
        .filter(|_| view.tab == Tab::Fleet)
    else {
        return Vec::new();
    };
    let Some(open) = draft.open.as_ref().filter(|_| is_select(draft.field)) else {
        return Vec::new();
    };
    let width = usize::from(footer.width);
    // The value lit begins with its arrow, under the box.
    let line = under(view, draft, width);
    let x = line
        .spans
        .iter()
        .position(|span| span.content == "‹ ")
        .map_or(0, |at| spans_width(&line.spans[..at]));
    let row = prompt_box(draft, width, &view.palette).len();
    let at = (
        footer.x + u16::try_from(x).unwrap_or(0),
        footer.y + u16::try_from(row).unwrap_or(0),
    );
    let auto = roomiest(view.accounts, &view.snap.sessions, view.snap.now);
    let items = items(draft, draft.field, view.accounts, auto);
    let chosen = chosen(draft, draft.field);
    select::overlay(frame, at, open, &items, chosen, &view.palette)
}

/// The agents tab's own state, kept between frames: the filters, the order and the columns you
/// chose, and what is open over the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Agents {
    /// Only who waits for you.
    pub waiting: bool,
    /// Only who waits for you and who works: the idle and the stopped hidden.
    pub quiet: bool,
    /// The leme app's sessions hidden, on from the start.
    pub hide_leme: bool,
    /// One account's sessions only.
    pub account: Option<PathBuf>,
    /// Part of a session's name, or of one of its PRs' number, and whether it is being typed.
    pub query: String,
    pub typing: bool,
    /// The sessions in the order you left them, by id; one not in it goes last, a new one after
    /// the others, as in claude agents. Only you move them.
    pub order: Vec<String>,
    pub columns: Vec<(Column, bool)>,
    /// The columns menu, and its line chosen.
    pub menu: Option<usize>,
    pub draft: Option<Draft>,
    /// The new session put away with Ctrl+S, for its box to open with it again.
    pub kept: Option<Draft>,
    /// The sessions stopped at their limit that `R` resumes when it turns: id and when.
    pub resumes: Vec<(String, u64)>,
    /// Where the accounts' limits show.
    pub limits: Limits,
    /// Only the sessions that changed in the last day, or week.
    pub recent: Recent,
    /// The sessions of every account together, by folder only.
    pub together: bool,
    /// Your groups of sessions, in the order they were made: each a name and the ids of its
    /// sessions. They show over the accounts, a session in one at most.
    pub groups: Vec<(String, Vec<String>)>,
    /// The groups' list, open over the list for the session of this id.
    pub grouping: Option<(String, select::Open)>,
    /// Your sections, inside the repositories, kept as the groups are: a section shows in the
    /// repository of its sessions, where its first one is.
    pub sections: Vec<(String, Vec<String>)>,
    /// A group's or a section's name being written over its line.
    pub naming: Option<Naming>,
    /// The sessions of the groups and sections folded, by id: one of them folds its whole.
    pub closed: Vec<String>,
}

/// A group's name, or a section's, being written over its line: which, by its place among them,
/// and the name.
#[derive(Clone, Debug, PartialEq)]
pub struct Naming {
    pub top: bool,
    pub at: usize,
    pub name: crate::field::Field,
}

/// What a section is called until you name it.
pub const NEW_SECTION: &str = "nova seção";

/// How recently a session must have changed for the list to show it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Recent {
    #[default]
    All,
    Day,
    Week,
}

impl Recent {
    pub const ALL: [Recent; 3] = [Recent::All, Recent::Day, Recent::Week];

    /// As the filter's chip says it, and the file keeps it.
    pub fn name(self) -> &'static str {
        match self {
            Recent::All => "tudo",
            Recent::Day => "hoje",
            Recent::Week => "semana",
        }
    }

    /// What choosing it does, as Ctrl+P says.
    pub fn said(self) -> &'static str {
        match self {
            Recent::All => "Filtrar por período: as sessões de qualquer data",
            Recent::Day => "Filtrar por período: só as sessões de hoje (24 h)",
            Recent::Week => "Filtrar por período: só as sessões da semana (7 dias)",
        }
    }

    /// How long ago, at most, in seconds.
    fn within(self) -> Option<u64> {
        match self {
            Recent::All => None,
            Recent::Day => Some(86_400),
            Recent::Week => Some(7 * 86_400),
        }
    }

    pub fn next(self) -> Recent {
        let at = Recent::ALL
            .iter()
            .position(|recent| *recent == self)
            .unwrap_or(0);
        Recent::ALL[(at + 1) % Recent::ALL.len()]
    }
}

/// Where the accounts' limits show: in cards over the list, on each account's line, or nowhere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Limits {
    #[default]
    Cards,
    Lines,
    Hidden,
}

impl Limits {
    pub const ALL: [Limits; 3] = [Limits::Cards, Limits::Lines, Limits::Hidden];

    /// As the file keeps it.
    pub fn name(self) -> &'static str {
        match self {
            Limits::Cards => "cards",
            Limits::Lines => "lines",
            Limits::Hidden => "hidden",
        }
    }

    /// What choosing it does, as Ctrl+P says.
    pub fn said(self) -> &'static str {
        match self {
            Limits::Cards => "Limites das contas: em cartões, sobre a lista",
            Limits::Lines => "Limites das contas: na linha de cada conta",
            Limits::Hidden => "Limites das contas: esconder",
        }
    }

    pub fn next(self) -> Limits {
        let at = Limits::ALL
            .iter()
            .position(|limits| *limits == self)
            .unwrap_or(0);
        Limits::ALL[(at + 1) % Limits::ALL.len()]
    }
}

impl Default for Agents {
    fn default() -> Self {
        Self {
            waiting: false,
            quiet: false,
            hide_leme: true,
            account: None,
            query: String::new(),
            typing: false,
            order: Vec::new(),
            columns: columns(),
            menu: None,
            draft: None,
            kept: None,
            resumes: Vec::new(),
            limits: Limits::Cards,
            recent: Recent::All,
            together: false,
            groups: Vec::new(),
            grouping: None,
            sections: Vec::new(),
            naming: None,
            closed: Vec::new(),
        }
    }
}

/// What deck tells in a corner until you open it, dismiss it, or it stops being true.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// A session that started waiting for you.
    Waiting {
        dir: PathBuf,
        id: String,
        name: String,
        account: String,
        question: String,
    },
    /// A pull request someone else reviewed, for its author to answer: who, and whether they
    /// asked for changes.
    Reviewed {
        link: String,
        title: String,
        by: Vec<String>,
        changes: bool,
    },
}

/// A session's state as the tab orders it: one stopped while it asked you still waits for you,
/// and asks again when it comes back.
pub fn state(agent: &Agent) -> Activity {
    if agent.activity == Activity::Gone && agent.needs.is_some() {
        Activity::Waiting
    } else {
        agent.activity
    }
}

/// The sessions of the accounts, waiting for you first, then at work, idle and stopped, the
/// newest first in each.
pub fn sessions<'a>(accounts: &[Account], all: &'a [Agent]) -> Vec<&'a Agent> {
    let mut list: Vec<&Agent> = all
        .iter()
        .filter(|session| {
            accounts
                .iter()
                .any(|account| account.dir == session.claude_dir)
        })
        .collect();
    list.sort_by_key(|session| (state(session), Reverse(session.started)));
    list
}

/// Whether this machine has both Claude Code and Antigravity (`agy`) accounts, in which case deck
/// defaults to a unified per-repository list with inline `agy ` prefixes instead of a padded
/// account column.
pub fn mixed_providers(accounts: &[Account]) -> bool {
    accounts.iter().any(|a| a.provider == Provider::Claude)
        && accounts.iter().any(|a| a.provider == Provider::Agy)
}

/// The repository a session works in, its worktree's when it is in one: its name and its folder.
pub fn repository(cwd: &Path) -> (String, String) {
    let text = cwd.to_string_lossy();
    let mut folder = text
        .split_once("/.claude/worktrees/")
        .or_else(|| text.split_once("\\.claude\\worktrees\\"))
        .map_or(text.as_ref(), |(repository, _)| repository)
        .trim_end_matches(['/', '\\'])
        .to_string();
    // Normalize Windows drive letter casing (`c:\...` -> `C:\...`) so Claude and agy sessions in
    // the same folder always group together.
    if folder.as_bytes().get(1) == Some(&b':') && folder.as_bytes()[0].is_ascii_lowercase() {
        folder.replace_range(0..1, &folder[0..1].to_ascii_uppercase());
    }
    let name = folder
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_string();
    (name, folder)
}

/// The worktree a session works in, when it is in one: `slot-1`.
fn worktree(cwd: &Path) -> String {
    let text = cwd.to_string_lossy();
    text.split_once("/.claude/worktrees/")
        .or_else(|| text.split_once("\\.claude\\worktrees\\"))
        .map(|(_, rest)| {
            rest.trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .unwrap_or_default()
}

/// A line of the list.
enum Entry<'a> {
    /// One of your groups, by its place among them, and its sessions shown when it is folded.
    Group(usize, Vec<&'a Agent>),
    /// One of your sections, inside a repository, as a group is.
    Section(usize, Vec<&'a Agent>),
    Account(usize),
    Repository(String, String),
    Session(&'a Agent),
    Blank,
    /// How many sessions the filters leave out.
    Hidden(usize),
}

/// Whether the leme filter hides a session: out of every count and notice, and out of the list
/// but while a search is on, which finds it.
pub fn tucked(session: &Agent, agents: &Agents) -> bool {
    agents.hide_leme && session.of_leme()
}

/// Whether the filters leave a session in the list, `now`.
fn shown(session: &Agent, agents: &Agents, now: u64) -> bool {
    let st = state(session);
    (!agents.waiting || st == Activity::Waiting)
        && agents
            .recent
            .within()
            .is_none_or(|within| now.saturating_sub(session.updated) <= within)
        && (!agents.quiet
            || matches!(
                st,
                Activity::Waiting | Activity::Working | Activity::LongShell | Activity::Shell
            ))
        && agents
            .account
            .as_ref()
            .is_none_or(|dir| *dir == session.claude_dir)
        && found(session, &agents.query)
}

/// Whether the search holds the session: its name holds the query, or the number of a PR it
/// worked on starts with it, written `PR #100`, `#100` or `100`. Every session while it is empty.
fn found(session: &Agent, query: &str) -> bool {
    let query = query.to_lowercase();
    let number = (query.trim().trim_start_matches("pr").trim_start()).trim_start_matches('#');
    session.name.to_lowercase().contains(&query)
        || (!number.is_empty()
            && (session.prs.iter()).any(|link| pr_number(link).starts_with(number)))
}

/// A PR's number, the end of its link: `42` of `…/pull/42`.
fn pr_number(link: &str) -> &str {
    link.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

fn filtering(agents: &Agents) -> bool {
    agents.waiting
        || agents.quiet
        || agents.account.is_some()
        || agents.recent != Recent::All
        || !agents.query.is_empty()
}

/// The group a session is in, by its id.
pub fn group_of<'a>(agents: &'a Agents, id: &str) -> Option<&'a str> {
    (agents.groups.iter())
        .find(|(_, ids)| ids.iter().any(|other| other == id))
        .map(|(name, _)| name.as_str())
}

/// Whether a group, or a section, of these sessions is folded.
pub fn folded(agents: &Agents, ids: &[String]) -> bool {
    ids.iter().any(|id| agents.closed.contains(id))
}

/// The section a session is in, by its place among them.
pub fn section_of(agents: &Agents, id: &str) -> Option<usize> {
    (agents.sections.iter()).position(|(_, ids)| ids.iter().any(|other| other == id))
}

/// Where a session's place in the list is ranked: by the order you left it in, and a session not
/// in it after the others, the newest last.
fn rank(agents: &Agents, session: &Agent) -> (usize, u64) {
    (agents.order.iter())
        .position(|id| *id == session.id)
        .map_or((usize::MAX, session.started), |at| (at, 0))
}

/// A repository's sessions, in their order, as its lines group them: each alone, or a section
/// with its sessions, where its first one is.
pub fn parts<'a>(sessions: &[&'a Agent], agents: &Agents) -> Vec<(Option<usize>, Vec<&'a Agent>)> {
    let mut parts: Vec<(Option<usize>, Vec<&Agent>)> = Vec::new();
    for session in sessions {
        let section = section_of(agents, &session.id);
        match parts
            .iter_mut()
            .find(|(k, _)| section.is_some() && *k == section)
        {
            Some((_, members)) => members.push(session),
            None => parts.push((section, vec![session])),
        }
    }
    parts
}

/// The parts of the repository the session `id` is listed in, every one of its sessions, the
/// filters aside; none for a session in a group, which is listed over the accounts.
pub fn block<'a>(
    accounts: &[Account],
    all: &'a [Agent],
    agents: &Agents,
    id: &str,
) -> Vec<(Option<usize>, Vec<&'a Agent>)> {
    let Some(session) = all.iter().find(|s| s.id == id) else {
        return Vec::new();
    };
    if group_of(agents, id).is_some() {
        return Vec::new();
    }
    // The repository by its folder with the accounts together, and else by its name in the account.
    let place = |s: &Agent| {
        let (name, folder) = repository(&s.cwd);
        if agents.together {
            (None, folder)
        } else {
            (Some(s.claude_dir.clone()), name)
        }
    };
    let here = place(session);
    let mut theirs: Vec<&Agent> = all
        .iter()
        .filter(|s| accounts.iter().any(|account| account.dir == s.claude_dir))
        .filter(|s| group_of(agents, &s.id).is_none() && place(s) == here)
        .collect();
    theirs.sort_by_key(|s| rank(agents, s));
    parts(&theirs, agents)
}

/// A repository's parts by their sessions' ids: each section's place among yours, or none for a
/// session alone, and its sessions.
pub type Parts = Vec<(Option<usize>, Vec<String>)>;

/// Whether the list shows the session of `id`.
pub fn shows(shown: &[Pick], id: &str) -> bool {
    (shown.iter()).any(|pick| matches!(pick, Pick::Session(_, other) if other == id))
}

/// Whether the list shows a repository's part: a session of it, or its section's line, folded too.
pub fn lit(part: &(Option<usize>, Vec<String>), shown: &[Pick]) -> bool {
    part.1.iter().any(|id| shows(shown, id))
        || part
            .0
            .is_some_and(|k| shown.contains(&Pick::Group(false, k)))
}

/// The part shown right above `at` among a repository's parts, or right below.
pub fn beside(parts: &Parts, at: usize, up: bool, shown: &[Pick]) -> Option<usize> {
    if up {
        (0..at).rev().find(|&t| lit(&parts[t], shown))
    } else {
        (at + 1..parts.len()).find(|&t| lit(&parts[t], shown))
    }
}

/// The session `id` out of its section, among its repository's parts by id: right before the
/// section when it was its first, and else right after. Where its part is now; where it was, when
/// it was in no section.
pub fn take_out(parts: &mut Parts, id: &str) -> Option<usize> {
    let at = parts
        .iter()
        .position(|(_, ids)| ids.iter().any(|x| x == id))?;
    if parts[at].0.is_none() {
        return Some(at);
    }
    let ids = &mut parts[at].1;
    let j = ids.iter().position(|x| x == id)?;
    ids.remove(j);
    let alone = (None, vec![id.to_string()]);
    Some(if ids.is_empty() {
        parts[at] = alone;
        at
    } else if j == 0 {
        parts.insert(at, alone);
        at
    } else {
        parts.insert(at + 1, alone);
        at + 1
    })
}

/// The lines of a repository's sessions: each alone, or a section's line and its sessions.
fn repository_lines<'a>(sessions: &[&'a Agent], agents: &Agents, list: &mut Vec<Entry<'a>>) {
    for (section, members) in parts(sessions, agents) {
        match section {
            Some(k) if folded(agents, &agents.sections[k].1) => {
                list.push(Entry::Section(k, members));
            }
            Some(k) => {
                list.push(Entry::Section(k, Vec::new()));
                list.extend(members.into_iter().map(Entry::Session));
            }
            None => list.extend(members.into_iter().map(Entry::Session)),
        }
    }
}

/// The options of the groups' list for the session `id`, and the one it is in: your groups, each
/// with its sessions; none, back to its account and repository; and, when what is typed names no
/// group, a new one by it.
pub fn group_items(
    agents: &Agents,
    all: &[Agent],
    id: &str,
    typed: &str,
) -> (Vec<select::Item>, usize) {
    let mut items: Vec<select::Item> = (agents.groups.iter())
        .map(|(name, ids)| {
            let n = ids
                .iter()
                .filter(|id| all.iter().any(|s| s.id == **id))
                .count();
            select::Item {
                label: name.clone(),
                detail: format!("{n} {}", plural(n, "sessão", "sessões")),
            }
        })
        .collect();
    let chosen = (agents.groups.iter())
        .position(|(_, ids)| ids.iter().any(|other| other == id))
        .unwrap_or(items.len());
    items.push(select::Item {
        label: "sem grupo".into(),
        detail: "na conta e no repositório dela".into(),
    });
    let name = typed.trim().to_lowercase();
    if !name.is_empty() && !(agents.groups.iter()).any(|(group, _)| group.to_lowercase() == name) {
        // As typed, spaces too, for the list's filter to keep it while the name is written.
        items.push(select::Item {
            label: format!("novo grupo «{typed}»"),
            detail: String::new(),
        });
    }
    (items, chosen)
}

/// The list, top to bottom: your groups and their sessions; each account, its repositories and
/// their other sessions, in the order you left them; and how many the filters leave out.
fn entries<'a>(
    accounts: &[Account],
    all: &'a [Agent],
    agents: &Agents,
    now: u64,
) -> Vec<Entry<'a>> {
    let mut list = Vec::new();
    let mut hidden = 0;
    let rank = |session: &Agent| rank(agents, session);
    let ours = |s: &&Agent| accounts.iter().any(|account| account.dir == s.claude_dir);
    // What the leme filter hides is not counted among the ones filtered out: its chip says it.
    let kept =
        |s: &&Agent| !tucked(s, agents) || (!agents.query.is_empty() && found(s, &agents.query));
    // Your groups first, each with its sessions of every account.
    for (at, (_, ids)) in agents.groups.iter().enumerate() {
        let theirs: Vec<&Agent> = all
            .iter()
            .filter(|s| ids.contains(&s.id) && ours(s) && kept(s))
            // Together, as there, the other accounts' are not counted out.
            .filter(|s| {
                !agents.together || (agents.account.as_ref()).is_none_or(|dir| *dir == s.claude_dir)
            })
            .collect();
        let mut mine: Vec<&Agent> = theirs
            .iter()
            .copied()
            .filter(|s| shown(s, agents, now))
            .collect();
        hidden += theirs.len() - mine.len();
        if mine.is_empty() {
            continue;
        }
        mine.sort_by_key(|s| rank(s));
        // The groups one under the other: only the accounts' part comes after a blank line.
        if folded(agents, ids) {
            list.push(Entry::Group(at, mine));
        } else {
            list.push(Entry::Group(at, Vec::new()));
            list.extend(mine.into_iter().map(Entry::Session));
        }
    }
    let ungrouped = |s: &&Agent| group_of(agents, &s.id).is_none();
    // Every account's sessions together, by folder: the account a column of each.
    if agents.together {
        let theirs: Vec<&Agent> = all
            .iter()
            .filter(ours)
            .filter(ungrouped)
            .filter(kept)
            .filter(|s| {
                agents
                    .account
                    .as_ref()
                    .is_none_or(|dir| *dir == s.claude_dir)
            })
            .collect();
        let mut mine: Vec<&Agent> = theirs
            .iter()
            .copied()
            .filter(|s| shown(s, agents, now))
            .collect();
        hidden += theirs.len() - mine.len();
        if !list.is_empty() && !mine.is_empty() {
            list.push(Entry::Blank);
        }
        mine.sort_by(|a, b| {
            let (a_name, a_folder) = repository(&a.cwd);
            let (b_name, b_folder) = repository(&b.cwd);
            (a_name, a_folder)
                .cmp(&(b_name, b_folder))
                .then_with(|| rank(a).cmp(&rank(b)))
        });
        for run in mine.chunk_by(|a, b| repository(&a.cwd).1 == repository(&b.cwd).1) {
            let (name, folder) = repository(&run[0].cwd);
            list.push(Entry::Repository(name, folder));
            repository_lines(run, agents, &mut list);
        }
        if hidden > 0 && filtering(agents) {
            list.push(Entry::Blank);
            list.push(Entry::Hidden(hidden));
        }
        return list;
    }
    for (index, account) in accounts.iter().enumerate() {
        let theirs: Vec<&Agent> = all
            .iter()
            .filter(|s| s.claude_dir == account.dir)
            .filter(ungrouped)
            .filter(kept)
            .collect();
        let mut mine: Vec<&Agent> = theirs
            .iter()
            .copied()
            .filter(|s| shown(s, agents, now))
            .collect();
        hidden += theirs.len() - mine.len();
        let elsewhere = agents
            .account
            .as_ref()
            .is_some_and(|dir| *dir != account.dir);
        if elsewhere || (mine.is_empty() && filtering(agents)) {
            continue;
        }
        mine.sort_by(|a, b| {
            repository(&a.cwd)
                .0
                .cmp(&repository(&b.cwd).0)
                .then_with(|| rank(a).cmp(&rank(b)))
        });
        if !list.is_empty() {
            list.push(Entry::Blank);
        }
        list.push(Entry::Account(index));
        for run in mine.chunk_by(|a, b| repository(&a.cwd).0 == repository(&b.cwd).0) {
            let (name, folder) = repository(&run[0].cwd);
            list.push(Entry::Repository(name, folder));
            repository_lines(run, agents, &mut list);
        }
    }
    if hidden > 0 && filtering(agents) {
        list.push(Entry::Blank);
        list.push(Entry::Hidden(hidden));
    }
    list
}

/// The lines the selection moves through, top to bottom: your groups and sections, each account
/// and its sessions.
pub fn picks(accounts: &[Account], all: &[Agent], agents: &Agents, now: u64) -> Vec<Pick> {
    entries(accounts, all, agents, now)
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Group(k, _) => Some(Pick::Group(true, k)),
            Entry::Section(k, _) => Some(Pick::Group(false, k)),
            Entry::Account(index) => Some(Pick::Account(accounts[index].dir.clone())),
            Entry::Session(session) => Some(Pick::Session(
                session.claude_dir.clone(),
                session.id.clone(),
            )),
            _ => None,
        })
        .collect()
}

/// The sessions of the selection's repository, in the list's order: the group `Shift+↑↓` moves
/// one inside of.
pub fn group(
    accounts: &[Account],
    all: &[Agent],
    agents: &Agents,
    id: &str,
    now: u64,
) -> Vec<String> {
    let entries = entries(accounts, all, agents, now);
    let mut groups: Vec<Vec<String>> = Vec::new();
    for entry in entries {
        match entry {
            Entry::Session(session) => match groups.last_mut() {
                Some(group) => group.push(session.id.clone()),
                None => groups.push(vec![session.id.clone()]),
            },
            _ => groups.push(Vec::new()),
        }
    }
    groups
        .into_iter()
        .find(|group| group.iter().any(|other| other == id))
        .unwrap_or_default()
}

/// The account of a line, and its session when it is a session's.
pub fn find<'a>(
    accounts: &'a [Account],
    all: &'a [Agent],
    pick: &Pick,
) -> Option<(&'a Account, Option<&'a Agent>)> {
    let (Pick::Account(dir) | Pick::Session(dir, _)) = pick else {
        return None;
    };
    let account = accounts.iter().find(|account| &account.dir == dir)?;
    match pick {
        Pick::Account(_) => Some((account, None)),
        Pick::Session(_, id) => all
            .iter()
            .find(|session| &session.claude_dir == dir && &session.id == id)
            .map(|session| (account, Some(session))),
        Pick::Group(..) => None,
    }
}

/// When today's working day ends, DAY_ENDS in the machine's clock.
fn day_end(now: u64) -> i64 {
    let since_midnight = (now as i64 + crate::scan::local_offset()).rem_euclid(86_400);
    now as i64 - since_midnight + DAY_ENDS
}

/// The account with the most room for one more session: what it can still spend today, less
/// WORKING_SHARE for each session already at work. That is what is left of its five hours, and of
/// the next five hours as much as fits between its turn and the day's end and as the week holds a
/// day until it turns, but never more than its week holds in points of the five hours.
pub fn roomiest(accounts: &[Account], all: &[Agent], now: u64) -> Option<usize> {
    accounts
        .iter()
        .enumerate()
        .filter_map(|(index, account)| {
            let usage = account.usage.as_ref()?;
            // A window that turned since the reading has all its room again.
            let left = |window: Option<Window>| {
                100.0
                    - window.map_or(0.0, |w| {
                        if w.resets_at.is_some_and(|at| at <= now) {
                            0.0
                        } else {
                            w.used
                        }
                    })
            };
            let working = all
                .iter()
                .filter(|s| s.claude_dir == account.dir && state(s) == Activity::Working)
                .count();
            // One that turned, or was never read, turns five hours after the next session starts.
            let turns = usage
                .session
                .and_then(|w| w.resets_at)
                .filter(|at| *at > now)
                .unwrap_or(now + 5 * 3600);
            // The morning's, turning at 2pm, has a whole five hours more; one turning at 6:59pm
            // has a minute of it, not the hundred points that sent sessions to an account at 78%.
            let again =
                100.0 * ((day_end(now) - turns as i64) as f64 / (5.0 * 3600.0)).clamp(0.0, 1.0);
            let week = left(usage.week) / WEEK_PER_FIVE;
            // That next five hours is spent from the days the week still has to last: a week at 55%
            // turning in five days holds 61 points a day, not the 100 of one at 0% turning in six,
            // which a five hours turning 20 minutes earlier won by 3 points on November 23, 2026.
            // ponytail: calendar days, weekend included; workdays if the weekend skews it.
            let days = usage
                .week
                .and_then(|w| w.resets_at)
                .filter(|at| *at > now)
                .map_or(7.0, |at| (at - now) as f64 / 86_400.0)
                .max(1.0);
            let room = (left(usage.session) + again.min(week / days)).min(week)
                - WORKING_SHARE * working as f64;
            Some((index, room))
        })
        // The first of the roomiest on a tie.
        .min_by(|(_, a), (_, b)| b.total_cmp(a))
        .map(|(index, _)| index)
}

/// A simple guess at whether a new session fits in the account before its limits turn: some
/// room left in the five hours and in the week.
pub fn fits(account: &Account) -> Option<bool> {
    let usage = account.usage.as_ref()?;
    let five = usage.session.map_or(0.0, |window| window.used);
    let week = usage.week.map_or(0.0, |window| window.used);
    Some(five < 80.0 && week < 90.0)
}

/// `opus`, `opus 1M`, `opus 5.5`, `neon 4`, `carbon 4`, `orchestrator`: the model as people say
/// it, from `opus[1m]`, `claude-opus-5-5`, or `gemini-4-neon-xhigh`; a date at the end goes.
fn model(session: &Agent) -> String {
    let Some(model) = &session.model else {
        return String::new();
    };
    if let Some(rest) = model.strip_prefix("gemini-") {
        let (base, _) = crate::agy::split_model_effort(rest);
        let parts: Vec<&str> = base.split('-').collect();
        return match parts.as_slice() {
            ["pro", "orchestrator"] => "orchestrator".into(),
            ["pro", "orchestrator", planner] => format!("orchestrator {planner}"),
            [ver, name] if ver.chars().all(|c| c.is_ascii_digit() || c == '.') => {
                format!("{name} {ver}")
            }
            ["helium"] => "helium".into(),
            _ => format!("gemini {}", parts.join(" ")),
        };
    }
    let wide = model.ends_with("[1m]");
    let id = model.trim_start_matches("claude-").trim_end_matches("[1m]");
    let (id, _) = crate::agy::split_model_effort(id);
    let mut parts = id.split('-');
    let name = parts.next().unwrap_or_default().to_string();
    let version: Vec<&str> = parts.filter(|part| part.len() <= 2).collect();
    let mut said = name;
    if !version.is_empty() {
        said = format!("{said} {}", version.join("."));
    }
    if wide {
        said.push_str(" 1M");
    }
    said
}

/// `184k`, `1.4M`.
fn tokens(session: &Agent) -> String {
    session.tokens.map(count).unwrap_or_default()
}

fn count(n: u64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1000 => format!("{}k", n / 1000),
        n => n.to_string(),
    }
}

/// The pull request a session's line shows, of the ones it worked on, the one most worth a look
/// by its state: reviewed for you to answer, its CI failing, a draft, approved, open or its CI
/// running, merged, closed. Of two alike, the first, or the last when they merged or closed.
fn shown_pr<'a>(session: &'a Agent, states: &HashMap<String, String>) -> Option<&'a String> {
    (session.prs.iter().enumerate())
        .min_by_key(|(at, link)| {
            let rank = match super::pr_state(states, link) {
                Some("REVIEWED") => 0,
                Some("FAILING") => 1,
                Some("DRAFT") => 2,
                Some("APPROVED") => 3,
                Some("MERGED") => 5,
                Some("CLOSED") => 6,
                _ => 4,
            };
            (rank, if rank > 4 { usize::MAX - at } else { *at })
        })
        .map(|(_, link)| link)
}

/// `PR #42`, and `PR #42 +2` when the session worked on two more, which its details list: a line
/// with every one of five PRs left the others without room for what they do.
fn pr(session: &Agent, states: &HashMap<String, String>) -> String {
    let Some(link) = shown_pr(session, states) else {
        return String::new();
    };
    let number = pr_number(link);
    match session.prs.len() {
        1 => format!("PR #{number}"),
        n => format!("PR #{number} +{}", n - 1),
    }
}

/// A session as an item of the list: its name, what it asks or does, and the columns of `facts`,
/// in their order.
fn session_item(view: &View, session: &Agent, facts: &[Column], spin: &str) -> Item {
    let p = &view.palette;
    let st = state(session);
    let limited = session.limited.is_some();
    let icon = if limited {
        Span::styled("⏸", Style::new().fg(p.yellow))
    } else {
        Span::styled(icon(st, spin).to_string(), color(st, p))
    };
    let name = session.name.clone();
    let style = if session.activity == Activity::Gone && !limited {
        p.muted()
    } else {
        Style::new()
    };
    let (what, what_style) = match &session.limited {
        Some(at) => (limit_said(view, session, *at), Style::new().fg(p.yellow)),
        None => doing(session, p),
    };
    let facts = facts
        .iter()
        .map(|column| match column {
            Column::Model => Span::styled(model(session), p.muted()),
            Column::Effort => Span::styled(session.effort.clone().unwrap_or_default(), p.muted()),
            // The total, its subagents' part in it: the details say how much.
            Column::Tokens => match tokens(session) {
                tokens if tokens.is_empty() => Span::raw(""),
                tokens => Span::styled(format!("{tokens:>5}"), p.muted()),
            },
            Column::Pr => Span::styled(
                pr(session, &view.snap.prs),
                shown_pr(session, &view.snap.prs).map_or(Style::new().fg(p.cyan), |link| {
                    super::pr_style(&view.snap.prs, link, p)
                }),
            ),
            Column::Folder => Span::styled(worktree(&session.cwd), p.muted()),
            // Under its account's line, the account goes without saying.
            Column::Account
                if !view.agents.together && group_of(view.agents, &session.id).is_none() =>
            {
                Span::raw("")
            }
            Column::Account => view
                .accounts
                .iter()
                .find(|account| account.dir == session.claude_dir)
                .map_or(Span::raw(""), |account| {
                    Span::styled(
                        account.label.clone(),
                        Style::new().fg(tint(view.accounts, &account.dir, p)).bold(),
                    )
                }),
            Column::Name | Column::What | Column::Edge | Column::Age => Span::raw(""),
        })
        .collect();
    let mixed = mixed_providers(view.accounts);
    let in_mixed = view.agents.together || group_of(view.agents, &session.id).is_some();
    let claude_accounts = view
        .accounts
        .iter()
        .filter(|account| account.provider == Provider::Claude)
        .count();
    let prefix = if mixed && in_mixed && (session.provider == Provider::Agy || claude_accounts > 1)
    {
        view.accounts
            .iter()
            .find(|account| account.dir == session.claude_dir)
            .map(|account| {
                Span::styled(
                    format!("{} ", account.label),
                    Style::new().fg(tint(view.accounts, &account.dir, p)).bold(),
                )
            })
    } else {
        None
    };
    Item {
        icon,
        prefix,
        name: Span::styled(name, style),
        what: (!what.is_empty()).then(|| Span::styled(what, what_style)),
        facts,
        editing: view
            .renaming
            .filter(|renaming| renaming.of(session))
            .map(|renaming| (Cell::Name, renaming.name.clone())),
        // Under its section's line.
        indent: if group_of(view.agents, &session.id).is_none()
            && section_of(view.agents, &session.id).is_some()
        {
            super::LEVEL
        } else {
            0
        },
        // At the line's end, unless its column is off.
        age: if view.agents.columns.contains(&(Column::Age, false)) {
            String::new()
        } else {
            age(view.snap.now, session.updated)
        },
    }
}

/// What a session stopped at its limit says: when the limit turns, and whether `R` scheduled its
/// return.
fn limit_said(view: &View, session: &Agent, at: u64) -> String {
    let when = clock(at);
    let scheduled = view.agents.resumes.iter().any(|(id, _)| *id == session.id);
    match (at <= view.snap.now, scheduled) {
        (true, _) => "parou no limite, que já zerou: R a retoma".into(),
        (false, true) => format!("parou no limite · retoma às {when}, quando zerar"),
        (false, false) => format!("parou no limite · zera às {when}; R agenda a retomada"),
    }
}

/// `14:13`, in the machine's time.
pub fn clock(at: u64) -> String {
    let offset = crate::scan::local_offset();
    let seconds = (at as i64 + offset).rem_euclid(86_400);
    format!("{:02}:{:02}", seconds / 3600, seconds % 3600 / 60)
}

/// A limit over its own time, the last five hours or the last week, `cells` wide: each cell the
/// most used in its slice of time, blank where deck read nothing.
fn chart(
    history: &[Usage],
    now: u64,
    week: bool,
    cells: usize,
    style: Style,
    p: &Palette,
) -> Vec<Span<'static>> {
    const BARS: [&str; 8] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
    let span = if week { HISTORY } else { 5 * 3600 };
    let slice = span / cells.max(1) as u64;
    (0..cells)
        .map(|cell| {
            let from = now.saturating_sub(span) + cell as u64 * slice;
            let most = history
                .iter()
                .filter(|usage| usage.as_of >= from && usage.as_of < from + slice)
                .filter_map(|usage| if week { usage.week } else { usage.session })
                .map(|window| window.used)
                .fold(None, |most: Option<f64>, used| {
                    Some(most.map_or(used, |m| m.max(used)))
                });
            match most {
                Some(used) => {
                    let at = ((used / 100.0) * 7.0).round().clamp(0.0, 7.0) as usize;
                    Span::styled(BARS[at], style)
                }
                None => Span::styled("·", p.muted()),
            }
        })
        .collect()
}

/// `5h ▁▂▃▄▅▆  41% 2h13`: one limit, its chart `cells` wide, or only its figures with none; the
/// time it turns in, with `turn`.
fn limit(
    view: &View,
    account: &Account,
    week: bool,
    cells: usize,
    turn: bool,
) -> Vec<Span<'static>> {
    let p = &view.palette;
    let now = view.snap.now;
    let name = if week { "7d " } else { "5h " };
    // Never read: why, on the five hours' line, and when deck asks again, on the week's.
    let Some(usage) = &account.usage else {
        let said = match &account.refused {
            Some(refused) if week => format!("de novo às {}", clock(refused.again)),
            Some(refused) => refused.why.clone(),
            None if account.read => "sem leitura".into(),
            None => "lendo…".into(),
        };
        let style = if account.refused.is_some() {
            Style::new().fg(p.yellow)
        } else {
            p.muted()
        };
        return vec![Span::raw(name), Span::styled(said, style)];
    };
    let Some(window) = (if week { usage.week } else { usage.session }) else {
        return vec![Span::raw(name), Span::styled("—", p.muted())];
    };
    if window.resets_at.is_some_and(|at| at <= now) {
        return vec![Span::raw(name), Span::styled("zerou", p.muted())];
    }
    let stale = now.saturating_sub(usage.as_of) > STALE;
    let style = if stale {
        p.muted()
    } else {
        Style::new().fg(level(window.used, p))
    };
    let mut spans = vec![Span::raw(name)];
    if cells > 0 {
        spans.extend(chart(&account.history, now, week, cells, style, p));
    }
    spans.push(Span::styled(
        format!(" {:>3.0}%", window.used),
        style.bold(),
    ));
    if turn {
        let turns = window
            .resets_at
            .map(|at| short(at - now))
            .unwrap_or_default();
        spans.push(Span::styled(format!(" {turns}"), p.muted()));
    }
    spans
}

/// `◆ 1  ⠸ 1  ● 1  ✗ 1  ⏸ 1`: the account's sessions by state, the ended ones too, which its
/// `claude agents` still lists.
fn counts(view: &View, account: &Account, spin: &str) -> Vec<Span<'static>> {
    let p = &view.palette;
    let mine = || {
        view.snap
            .sessions
            .iter()
            .filter(|s| s.claude_dir == account.dir && !tucked(s, view.agents))
    };
    let mut spans = Vec::new();
    for activity in [
        Activity::Waiting,
        Activity::Working,
        Activity::LongShell,
        Activity::Shell,
        Activity::Idle,
        Activity::Gone,
    ] {
        let n = mine()
            .filter(|s| state(s) == activity && s.limited.is_none())
            .count();
        if n > 0 {
            spans.push(Span::styled(
                format!("{} {n}  ", icon(activity, spin)),
                color(activity, p),
            ));
        }
    }
    let limited = mine().filter(|s| s.limited.is_some()).count();
    if limited > 0 {
        spans.push(Span::styled(
            format!("⏸ {limited} no limite"),
            Style::new().fg(p.yellow),
        ));
    }
    if spans.is_empty() {
        spans.push(Span::styled("nenhuma sessão", p.muted()));
    }
    spans
}

/// The accounts side by side, each a card in its color: who, the plan, both limits over their own
/// time and its sessions by state. The one with the most room says so.
fn cards(view: &View, width: usize, spin: &str) -> Vec<Line<'static>> {
    let p = &view.palette;
    let n = view.accounts.len();
    let per = (width / CARD_MIN).clamp(1, n.max(1));
    let best = roomiest(view.accounts, &view.snap.sessions, view.snap.now);
    let mut lines = Vec::new();
    for (row, chunk) in view.accounts.chunks(per).enumerate() {
        let w = (width + 1) / per - 1;
        let built: Vec<Vec<Line<'static>>> = chunk
            .iter()
            .enumerate()
            .map(|(at, account)| {
                card(
                    view,
                    account,
                    row * per + at == best.unwrap_or(n),
                    w,
                    spin,
                    p,
                )
            })
            .collect();
        for line in 0..6 {
            let mut spans = Vec::new();
            for (at, card) in built.iter().enumerate() {
                if at > 0 {
                    spans.push(Span::raw(" "));
                }
                spans.extend(card[line].spans.clone());
            }
            lines.push(Line::from(spans));
        }
    }
    lines
}

/// One card, `width` wide, six lines tall, framed in the account's color.
fn card(
    view: &View,
    account: &Account,
    best: bool,
    width: usize,
    spin: &str,
    p: &Palette,
) -> Vec<Line<'static>> {
    let tint = Style::new().fg(tint(view.accounts, &account.dir, p));
    let inner = width.saturating_sub(4);
    let title = match account.provider {
        Provider::Claude => format!(" conta {} ", account.label),
        Provider::Agy => format!(" {} ", account.label),
    };
    let top = vec![
        Span::styled("╭", tint),
        Span::styled(title.clone(), tint.bold()),
        Span::styled("─".repeat(width.saturating_sub(2 + title.width())), tint),
        Span::styled("╮", tint),
    ];
    let note = if best { " mais folga " } else { "" };
    // A reading gone old says when it was read and, while the address refuses, why.
    let old = account
        .usage
        .as_ref()
        .filter(|usage| view.snap.now.saturating_sub(usage.as_of) > STALE)
        .map(|usage| {
            let read = format!(" lido {} ", ago(view.snap.now, usage.as_of));
            let why = account
                .refused
                .as_ref()
                .map(|refused| format!("{}· {} ", read, refused.why))
                .unwrap_or_default();
            let room = width.saturating_sub(4 + note.width());
            if !why.is_empty() && why.width() <= room {
                why
            } else {
                read
            }
        })
        .unwrap_or_default();
    let bottom = vec![
        Span::styled("╰", tint),
        Span::styled("─", tint),
        Span::styled(old.clone(), Style::new().fg(p.yellow)),
        Span::styled(
            "─".repeat(width.saturating_sub(3 + old.width() + note.width())),
            tint,
        ),
        Span::styled(note, Style::new().fg(p.green)),
        Span::styled("╯", tint),
    ];
    let side = |content: Vec<Span<'static>>| {
        let mut spans = vec![Span::styled("│ ", tint)];
        spans.extend(pad(content, inner));
        spans.push(Span::styled(" │", tint));
        Line::from(spans)
    };
    let mut head = vec![Span::raw(who(account)).bold()];
    let plan = [account.org.clone(), account.plan.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    if !plan.is_empty() {
        head.push(Span::styled(format!("  {plan}"), p.muted()));
    }
    let cells = inner.saturating_sub(3 + 5 + 6).min(CHART);
    vec![
        Line::from(top),
        side(head),
        side(limit(view, account, false, cells, true)),
        side(limit(view, account, true, cells, true)),
        side(counts(view, account, spin)),
        Line::from(bottom),
    ]
}

/// The filters' lines, drawn as the footer's keys: each filter a chip, lit when on, and its key
/// before it when it has one; the accounts one strip, the chosen lit and each number in its card's
/// color; the search against the line's end. Where one line is narrow, the names shorten and they
/// go on as many lines as they need, a filter or a strip never split between two while it fits on
/// one, and the search, its word gone, against the end of the first line with room for it; no
/// filter leaves. And what a click on each chip does, from where to where.
fn filters(view: &View, width: usize) -> (Vec<Line<'static>>, Vec<(Rect, Spot)>) {
    /// The gap before a piece, its spans, and its click.
    type Piece = (usize, Vec<Span<'static>>, Option<Spot>);
    let p = &view.palette;
    let agents = view.agents;
    let key = |action| view.keys.label(action, Tab::Fleet);
    let keyed = |action| {
        key(action).map(|key| Span::styled(format!("{key} "), Style::new().fg(p.accent).bold()))
    };
    let off = p.muted().bg(p.selection);
    let lit = Style::new().fg(p.bg).bg(p.accent).bold();
    // Each filter one group, each strip another.
    let groups = |long: bool| {
        let (waiting, quiet) = if long {
            ("esperando você", "esconder ociosas e paradas")
        } else {
            ("esperando", "esconder")
        };
        let mut groups: Vec<Vec<Piece>> = Vec::new();
        for (action, text, set) in [
            (Action::FilterWaiting, waiting, agents.waiting),
            (Action::FilterQuiet, quiet, agents.quiet),
        ] {
            let mut chip: Vec<Span<'static>> = keyed(action).into_iter().collect();
            chip.push(Span::styled(
                format!(" {text} "),
                if set { lit } else { off },
            ));
            groups.push(vec![(2, chip, Some(Spot::Action(action)))]);
        }
        // The leme's sessions, how many, only where there are some.
        let leme = sessions(view.accounts, &view.snap.sessions)
            .into_iter()
            .filter(|session| session.of_leme())
            .count();
        if leme > 0 {
            let action = Action::FilterLeme;
            let text = if long {
                format!(" esconder {leme} do leme ")
            } else {
                format!(" {leme} do leme ")
            };
            let mut chip: Vec<Span<'static>> = keyed(action).into_iter().collect();
            chip.push(Span::styled(text, if agents.hide_leme { lit } else { off }));
            groups.push(vec![(2, chip, Some(Spot::Action(action)))]);
        }
        // How recently they changed, a strip as the accounts'.
        let mut label: Vec<Span<'static>> = keyed(Action::FilterRecent).into_iter().collect();
        label.push(Span::styled("período ", p.muted()));
        let mut strip = vec![(3, label, None)];
        for recent in Recent::ALL {
            let style = if agents.recent == recent { lit } else { off };
            let chip = vec![Span::styled(format!(" {} ", recent.name()), style)];
            strip.push((0, chip, Some(Spot::Period(recent))));
        }
        groups.push(strip);
        let mut label: Vec<Span<'static>> = keyed(Action::FilterAccount).into_iter().collect();
        label.push(Span::styled("conta ", p.muted()));
        let mut strip = vec![(3, label, None)];
        let mut every = vec![("todas".to_string(), None)];
        for account in view.accounts {
            every.push((account.label.clone(), Some(account.dir.clone())));
        }
        for (text, dir) in every {
            let style = match &dir {
                _ if agents.account == dir => lit,
                Some(dir) => off.fg(tint(view.accounts, dir, p)),
                None => off,
            };
            let chip = vec![Span::styled(format!(" {text} "), style)];
            strip.push((0, chip, Some(Spot::Account(dir))));
        }
        groups.push(strip);
        groups
    };
    let search = Some(Spot::Action(Action::Search));
    let typing = agents.typing || !agents.query.is_empty();
    let mut right: Vec<Piece> = match key(Action::Search) {
        Some(key) => {
            let mut cap = super::key_piece(&key, "buscar", p);
            let word = cap.split_off(1);
            vec![(0, cap, search.clone()), (0, word, search.clone())]
        }
        None => vec![(0, vec![Span::styled("buscar", p.muted())], search.clone())],
    };
    if typing {
        // The query where the word was.
        right.truncate(1);
        let mut query = vec![
            Span::styled(" / ", Style::new().fg(p.accent).bold()),
            Span::raw(agents.query.clone()),
        ];
        if agents.typing {
            query.push(Span::styled("█", Style::new().fg(p.accent)));
        }
        right.push((0, query, search));
    }
    // A column of margin on each side, and at least two between the filters and the search.
    let room = width.saturating_sub(2);
    let wide = |pieces: &[Piece]| -> usize {
        pieces
            .iter()
            .enumerate()
            .map(|(at, (gap, spans, _))| if at > 0 { *gap } else { 0 } + spans_width(spans))
            .sum()
    };
    let lay = |groups: Vec<Vec<Piece>>| {
        let mut rows: Vec<Vec<Piece>> = vec![Vec::new()];
        for group in groups {
            let whole = wide(&group);
            for (at, piece) in group.into_iter().enumerate() {
                let row = rows.last().expect("one row at least");
                let need = if at == 0 {
                    whole
                } else {
                    spans_width(&piece.1)
                };
                if !row.is_empty() && wide(row) + piece.0 + need > room {
                    rows.push(Vec::new());
                }
                rows.last_mut().expect("one row at least").push(piece);
            }
        }
        rows
    };
    let fits = |row: &[Piece], right: &[Piece]| wide(row) + 2 + wide(right) <= room;
    // The long names while the filters and the search's key fit on one line.
    let mut rows = lay(groups(true));
    if rows.len() > 1 || !fits(&rows[0], &right[..1]) {
        rows = lay(groups(false));
    }
    let mut beside = rows.iter().position(|row| fits(row, &right));
    if beside.is_none() && !typing {
        right.truncate(1);
        beside = rows.iter().position(|row| fits(row, &right));
    }
    let beside = beside.unwrap_or_else(|| {
        rows.push(Vec::new());
        rows.len() - 1
    });
    let mut lines = Vec::new();
    let mut spots = Vec::new();
    let mut put = |spans: &mut Vec<Span<'static>>, y: usize, (_, piece, spot): Piece| {
        let from = spans_width(spans.iter()) as u16;
        spans.extend(piece);
        let to = spans_width(spans.iter()) as u16;
        if let Some(spot) = spot {
            spots.push((Rect::new(from, y as u16, to.saturating_sub(from), 1), spot));
        }
    };
    let right_wide = wide(&right);
    let mut right = Some(right);
    for (y, row) in rows.into_iter().enumerate() {
        let used = wide(&row);
        let mut spans = vec![Span::raw(" ")];
        for (at, piece) in row.into_iter().enumerate() {
            if at > 0 {
                spans.push(Span::raw(" ".repeat(piece.0)));
            }
            put(&mut spans, y, piece);
        }
        if y == beside {
            spans.push(Span::raw(
                " ".repeat(room.saturating_sub(used + right_wide)),
            ));
            for piece in right.take().into_iter().flatten() {
                put(&mut spans, y, piece);
            }
        }
        let mut line = Line::from(spans);
        truncate_line(&mut line, width);
        lines.push(line);
    }
    (lines, spots)
}

/// Where each account's card shows among the cards, for a click to choose the account.
fn card_spots(view: &View, width: usize) -> Vec<(Rect, Spot)> {
    let n = view.accounts.len();
    let per = (width / CARD_MIN).clamp(1, n.max(1));
    let w = (width + 1) / per - 1;
    view.accounts
        .iter()
        .enumerate()
        .map(|(at, account)| {
            let (row, column) = (at / per, at % per);
            let area = Rect::new((column * (w + 1)) as u16, (row * 6) as u16, w as u16, 6);
            (area, Spot::Pick(Pick::Account(account.dir.clone())))
        })
        .collect()
}

/// The tab's list: in the minimal deck, the cards and the filters stay on top; beside the agent's
/// Claude Code (`one`), the filters do, and each account's line carries its limits.
pub(super) fn body(view: &View, spin: &str, width: usize, one: bool) -> Body {
    let p = &view.palette;
    if view.accounts.is_empty() {
        let mut head = vec![Line::from("")];
        head.extend(paragraph(
            "Nenhuma conta do Claude Code nem do agy nesta máquina.",
            " ",
            width,
            Style::new(),
        ));
        head.extend(paragraph(
            "O deck lê ~/.claude, ~/.claude-*, ~/.gemini/antigravity-cli, ou --claude-dir e --agy-dir.",
            " ",
            width,
            p.muted(),
        ));
        return Body {
            spots: Vec::new(),
            head_spots: Vec::new(),
            head,
            items: Vec::new(),
            at: None,
        };
    }
    // The limits where you chose: in cards, unless they do not fit side by side, where each
    // account's line carries them instead; on the lines; or nowhere.
    let limits = view.agents.limits;
    let carded = limits == Limits::Cards && !one && width / CARD_MIN >= view.accounts.len();
    let compact = !carded && limits != Limits::Hidden;
    let mut head = Vec::new();
    let mut head_spots = Vec::new();
    if carded {
        head.extend(cards(view, width, spin));
        head_spots.extend(card_spots(view, width));
        head.push(Line::from(""));
    } else if compact && view.agents.together {
        for (row, account) in view.accounts.iter().enumerate() {
            head.push(account_line(view, account, true, width));
            head_spots.push((
                Rect::new(0, row as u16, width as u16, 1),
                Spot::Pick(Pick::Account(account.dir.clone())),
            ));
        }
        head.push(Line::from(""));
    }
    let (lines, chips) = filters(view, width);
    let y = head.len() as u16;
    head_spots.extend(
        chips
            .into_iter()
            .map(|(at, spot)| (Rect { y: y + at.y, ..at }, spot)),
    );
    head.extend(lines);
    head.push(Line::from(""));
    // The highlight symbol takes a column from every item.
    let width = width.saturating_sub(1);
    let entries = entries(
        view.accounts,
        &view.snap.sessions,
        view.agents,
        view.snap.now,
    );
    let listed: Vec<&Agent> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Session(session) => Some(*session),
            _ => None,
        })
        .collect();
    // The columns chosen, in their order; the folder leaves a narrow line first, then the tokens,
    // the effort, the model and the PR. Beside the session's pane, whose details say them, the
    // model, effort, tokens, PR and folder do not show. When Claude and `agy` coexist, the inline
    // prefix replaces the padded `Column::Account` column so Claude sessions stay flush left.
    let mixed = mixed_providers(view.accounts);
    let on: Vec<Column> = view
        .agents
        .columns
        .iter()
        .filter(|(column, shown)| matches!(column, Column::Name | Column::Edge) || *shown)
        // Whose a session is shows where the accounts are together, and in your groups.
        .filter(|(column, _)| {
            *column != Column::Account
                || (!mixed
                    && (view.agents.together
                        || (listed.iter()).any(|s| group_of(view.agents, &s.id).is_some())))
        })
        .map(|(column, _)| *column)
        .filter(|column| !one || matches!(column, Column::Name | Column::What | Column::Edge))
        // The age is no cell: it keeps to the line's end, or leaves it.
        .filter(|column| *column != Column::Age)
        .collect();
    let facts: Vec<Column> = on
        .iter()
        .copied()
        .filter(|column| {
            matches!(
                column,
                Column::Account
                    | Column::Model
                    | Column::Effort
                    | Column::Tokens
                    | Column::Pr
                    | Column::Folder
            )
        })
        .collect();
    let cell = |column: Column| match column {
        Column::Name => Cell::Name,
        Column::What => Cell::What,
        Column::Edge => Cell::Edge,
        fact => Cell::Fact(
            facts
                .iter()
                .position(|kept| *kept == fact)
                .unwrap_or(usize::MAX),
        ),
    };
    let sessions: Vec<Item> = listed
        .iter()
        .map(|session| session_item(view, session, &facts, spin))
        .collect();
    let leaving: Vec<Cell> = [
        Column::Folder,
        Column::Tokens,
        Column::Effort,
        Column::Model,
        Column::Pr,
    ]
    .into_iter()
    .map(cell)
    .collect();
    let cells = fitted(
        on.iter().copied().map(cell).collect(),
        &sessions,
        width,
        &leaving,
    );
    let mut texts = item_texts(&sessions, &cells, width, one, p).into_iter();
    let mut items = Vec::new();
    let mut spots = Vec::new();
    let mut at = None;
    if listed.is_empty() {
        let all = &view.snap.sessions;
        let said = if filtering(view.agents) {
            "Nenhuma sessão passa pelos filtros."
        } else if !all.is_empty() && all.iter().all(|session| tucked(session, view.agents)) {
            "Só há sessões do leme, e elas estão escondidas."
        } else {
            "Nenhuma sessão aberta. ⏎ numa conta abre o claude agents ou agy agentview dela, para começar uma."
        };
        items.push(ListItem::new(Text::from(paragraph(
            said,
            " ",
            width,
            p.muted(),
        ))));
        items.push(ListItem::new(""));
        spots.extend([None, None]);
    }
    for entry in entries {
        let (line, spot) = match entry {
            Entry::Group(k, ref hidden) | Entry::Section(k, ref hidden) => {
                let pick = Pick::Group(matches!(entry, Entry::Group(..)), k);
                if view.picked == Some(&pick) {
                    at = Some(items.len());
                }
                let line = named(view, matches!(pick, Pick::Group(true, _)), k, hidden, width);
                (line, Some(Spot::Pick(pick)))
            }
            Entry::Account(index) => {
                let account = &view.accounts[index];
                let pick = Pick::Account(account.dir.clone());
                if view.picked == Some(&pick) {
                    at = Some(items.len());
                }
                (
                    account_line(view, account, compact, width),
                    Some(Spot::Pick(pick)),
                )
            }
            // The folder first, where the sessions' icons are, and then its name.
            Entry::Repository(name, folder) => (
                Line::from(vec![
                    Span::styled(tilde(&folder), Style::new().fg(p.title)),
                    Span::styled(format!("  {name}"), p.muted()),
                ]),
                None,
            ),
            Entry::Session(session) => {
                let pick = Pick::Session(session.claude_dir.clone(), session.id.clone());
                if view.picked == Some(&pick) {
                    at = Some(items.len());
                }
                items.push(ListItem::new(texts.next().unwrap_or_default()));
                spots.push(Some(Spot::Pick(pick)));
                continue;
            }
            Entry::Blank => (Line::from(""), None),
            Entry::Hidden(n) => (
                Line::styled(
                    format!(" {n} {} fora dos filtros", plural(n, "sessão", "sessões")),
                    p.muted(),
                ),
                None,
            ),
        };
        items.push(ListItem::new(line));
        spots.push(spot);
    }
    Body {
        spots,
        head_spots,
        head,
        items,
        at,
    }
}

/// A group's line, or a section's: its mark and its name, or the name being written; folded, how
/// many sessions it keeps out of sight, and how many of them wait for you.
fn named(view: &View, top: bool, at: usize, hidden: &[&Agent], width: usize) -> Line<'static> {
    let p = &view.palette;
    let list = if top {
        &view.agents.groups
    } else {
        &view.agents.sections
    };
    let name = list
        .get(at)
        .map(|(name, _)| name.clone())
        .unwrap_or_default();
    let mark = if hidden.is_empty() { "▾ " } else { "▸ " };
    let mut spans = vec![Span::styled(mark, Style::new().fg(p.accent))];
    match (view.agents.naming.as_ref()).filter(|n| n.top == top && n.at == at) {
        Some(naming) => spans.extend(super::writing(
            &naming.name,
            width.saturating_sub(mark.width()),
            p,
        )),
        None => spans.push(Span::styled(name, Style::new().fg(p.accent).bold())),
    }
    if !hidden.is_empty() {
        let n = hidden.len();
        let said = format!("  {n} {}", plural(n, "sessão", "sessões"));
        spans.push(Span::styled(said, p.muted()));
        let waiting = (hidden.iter())
            .filter(|s| state(s) == Activity::Waiting && !tucked(s, view.agents))
            .count();
        if waiting > 0 {
            let said = format!("  ◆ {waiting} esperando você");
            spans.push(Span::styled(said, color(Activity::Waiting, p)));
        }
    }
    Line::from(spans)
}

/// An account's line: its number and who; where no card says it, also its limits.
fn account_line(view: &View, account: &Account, one: bool, width: usize) -> Line<'static> {
    let p = &view.palette;
    let tint = Style::new().fg(tint(view.accounts, &account.dir, p)).bold();
    let mut spans = vec![
        Span::styled(format!(" {}  ", account.label), tint),
        Span::styled(who(account), tint),
        Span::styled(
            format!("  {}", account.plan.clone().unwrap_or_default()),
            p.muted(),
        ),
    ];
    if one {
        let used = spans_width(&spans);
        let both = |(cells, turn)| {
            let mut limits = vec![Span::raw("   ")];
            limits.extend(limit(view, account, false, cells, turn));
            limits.push(Span::raw("  "));
            limits.extend(limit(view, account, true, cells, turn));
            limits
        };
        // The plan gives way first, then the time each limit turns in, then the charts.
        let tries = [(6, true), (6, false), (0, true), (0, false)];
        let fits = |used: usize| {
            tries
                .into_iter()
                .map(both)
                .find(|limits| used + spans_width(limits) <= width)
        };
        match fits(used) {
            Some(limits) => spans.extend(limits),
            None => {
                spans.pop();
                if let Some(limits) = fits(spans_width(&spans)) {
                    spans.extend(limits);
                }
            }
        }
    }
    let mut line = Line::from(spans);
    truncate_line(&mut line, width);
    line
}

/// A new session, as Claude Code asks for one: the box to write in and, under it, where and how
/// it runs, the choice the arrows change lit. It takes the footer's place.
pub(super) fn draft(view: &View, width: usize, most: u16) -> Option<Vec<Line<'static>>> {
    let draft = view
        .agents
        .draft
        .as_ref()
        .filter(|_| view.tab == Tab::Fleet)?;
    let p = &view.palette;
    let mut lines = prompt_box(draft, width, p);
    lines.push(under(view, draft, width));
    // What Claude Code answered, as a folder it does not trust yet, with what was written still
    // there to send again.
    if let Some(message) = view.message {
        let yellow = Style::new().fg(p.yellow);
        lines.extend(super::paragraph_upto(
            message,
            "  ",
            width,
            usize::from(most),
            yellow,
        ));
    }
    Some(lines)
}

/// The new session's box to write in.
fn prompt_box(draft: &Draft, width: usize, p: &Palette) -> Vec<Line<'static>> {
    prompt::lines(
        &draft.prompt,
        draft.field == 0,
        "o que a sessão vai fazer",
        "começa",
        None,
        width,
        p,
    )
}

/// The line under the new session's box: where and how it runs, the choice lit with its arrows.
fn under(view: &View, draft: &Draft, width: usize) -> Line<'static> {
    let p = &view.palette;
    let auto = roomiest(view.accounts, &view.snap.sessions, view.snap.now);
    let chosen = draft.account.or(auto);
    let account = chosen.and_then(|index| view.accounts.get(index));
    // The account by its number and who it is, or by its number alone where the line is short.
    let who_runs = |whole: bool| {
        let named = |account: &Account| {
            if whole {
                format!("{} {}", account.label, who(account))
            } else {
                account.label.clone()
            }
        };
        match (draft.account, account) {
            (None, Some(account)) => format!("auto → {}", named(account)),
            (Some(_), Some(account)) => named(account),
            (_, None) => "auto".into(),
        }
    };
    let fit = account.and_then(fits).map_or(String::new(), |fits| {
        if fits {
            " · cabe".into()
        } else {
            " · pode não caber".into()
        }
    });
    let folder = draft
        .folders
        .get(draft.folder)
        .map_or("aqui".into(), |folder| tilde(&folder.display().to_string()));
    let choice = |field: usize, text: String| select::value(&text, draft.field == field, p);
    // Where it runs first, then who runs it and how.
    let fit_style = if account.and_then(fits) == Some(false) {
        Style::new().fg(p.yellow)
    } else {
        p.muted()
    };
    let provider = draft_provider(draft, view.accounts, auto);
    let models = models_for(provider);
    let model_name = models.get(draft.model).copied().unwrap_or(models[0]);
    let line = |whole: bool| {
        let mut spans = vec![Span::styled("  pasta ", p.muted())];
        spans.extend(choice(Draft::FOLDER, folder.clone()));
        spans.push(Span::styled("   conta ", p.muted()));
        spans.extend(choice(2, who_runs(whole)));
        spans.push(Span::styled(fit.clone(), fit_style));
        spans.push(Span::styled("   modelo ", p.muted()));
        spans.extend(choice(3, model_name.to_string()));
        spans.push(Span::styled("   esforço ", p.muted()));
        spans.extend(choice(4, EFFORTS[draft.effort].to_string()));
        spans
    };
    let mut under = line(true);
    if spans_width(&under) > width {
        under = line(false);
    }
    let hint = "   tab escolha · ←→ muda · espaço lista";
    if draft.open.is_none() && spans_width(&under) + hint.width() <= width {
        under.push(Span::styled(hint, p.muted()));
    }
    let mut under = Line::from(under);
    truncate_line(&mut under, width);
    under
}

/// The last `width` columns of `text`.
pub(super) fn tail(text: &str, width: usize) -> String {
    let mut kept: Vec<char> = Vec::new();
    let mut used = 0;
    for c in text.chars().rev() {
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w > width {
            break;
        }
        used += w;
        kept.push(c);
    }
    kept.into_iter().rev().collect()
}

/// The columns menu, over the screen: each column on or off, in its order.
pub(super) fn draw_menu(frame: &mut Frame, view: &View) {
    let Some(chosen) = view.agents.menu.filter(|_| view.tab == Tab::Fleet) else {
        return;
    };
    let p = &view.palette;
    let lines: Vec<Line> = view
        .agents
        .columns
        .iter()
        .enumerate()
        .map(|(at, (column, on))| {
            let mark = match (column, on) {
                (Column::Name, _) => "[•] ",
                (Column::Edge, _) => "─── ",
                (_, true) => "[x] ",
                (_, false) => "[ ] ",
            };
            let said = match column {
                Column::Edge => Span::styled(column.said(), p.muted()),
                _ => Span::raw(column.said()),
            };
            let line = Line::from(vec![
                Span::styled(mark, Style::new().fg(p.accent).bold()),
                said,
            ]);
            if at == chosen {
                line.style(Style::new().bg(p.selection))
            } else {
                line
            }
        })
        .collect();
    let screen = frame.area();
    let width = 64.min(screen.width);
    let height = (lines.len() as u16 + 2).min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(p.accent))
        .title(" Colunas das sessões ")
        .title_bottom(
            Line::styled(
                " espaço liga · Shift+↑↓ move de lugar e de lado · Esc fecha ",
                p.muted(),
            )
            .right_aligned(),
        )
        .padding(Padding::horizontal(1));
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// The groups' list open over the list, dropping from the line of the session it is for, as a
/// select's: your groups, none, and a new one by the name typed. Its options, for a click.
pub(super) fn draw_grouping(
    frame: &mut Frame,
    view: &View,
    spots: &[(Rect, Spot)],
) -> Vec<(Rect, Spot)> {
    let Some((id, open)) = view
        .agents
        .grouping
        .as_ref()
        .filter(|_| view.tab == Tab::Fleet)
    else {
        return Vec::new();
    };
    let screen = frame.area();
    let anchor = spots
        .iter()
        .find(|(_, spot)| matches!(spot, Spot::Pick(Pick::Session(_, other)) if other == id))
        .map_or((screen.width / 4, screen.height / 3), |(line, _)| {
            (line.x + 2, line.y)
        });
    let (items, chosen) = group_items(view.agents, &view.snap.sessions, id, &open.typed);
    select::overlay(frame, anchor, open, &items, chosen, &view.palette)
}

/// The newest notice, in the corner over the footer, and how many wait behind it: a session that
/// waits for you, in purple, with its name, its account and its question; a pull request reviewed,
/// in the yellow of a PR to answer, with its title and who reviewed it. Under them, the keys.
pub(super) fn draw_notice(frame: &mut Frame, view: &View, footer: u16) {
    let Some(notice) = view.notices.last() else {
        return;
    };
    let p = &view.palette;
    let screen = frame.area();
    let width = 64.min(screen.width);
    let inner = usize::from(width).saturating_sub(4);
    let open = view
        .keys
        .label(Action::Notice, view.tab)
        .map_or_else(String::new, |key| format!("{key} abre · "));
    let (lines, tint, title) = match notice {
        Notice::Waiting {
            name,
            account,
            question,
            ..
        } => {
            let acct = if account == "agy" || account.starts_with("agy-") {
                format!(" · {account}")
            } else {
                format!(" · conta {account}")
            };
            let mut lines = vec![Line::from(vec![
                Span::raw(name.clone()).bold(),
                Span::styled(acct, p.muted()),
            ])];
            lines.extend(paragraph_upto(
                question,
                "",
                inner,
                2,
                color(Activity::Waiting, p),
            ));
            (lines, p.purple, " ◆ espera você ")
        }
        Notice::Reviewed {
            link,
            title,
            by,
            changes,
        } => {
            let mut lines = vec![Line::from(vec![
                Span::raw(title.clone()).bold(),
                Span::styled(format!(" · {}", super::pr_name(link)), p.muted()),
            ])];
            let said = if *changes {
                "mudanças pedidas por"
            } else {
                "comentários de"
            };
            lines.extend(paragraph_upto(
                &format!("{said} {}", by.join(", ")),
                "",
                inner,
                2,
                Style::new().fg(p.yellow),
            ));
            (lines, p.yellow, " ↩ revisão no PR ")
        }
    };
    let mut lines = lines;
    let more = match view.notices.len() - 1 {
        0 => String::new(),
        n => format!(" · mais {n} {}", plural(n, "aviso", "avisos")),
    };
    lines.push(Line::styled(format!("{open}Esc dispensa{more}"), p.muted()));
    let height = (lines.len() as u16 + 2).min(screen.height);
    let area = Rect::new(
        screen.x + screen.width - width,
        screen.y + screen.height.saturating_sub(footer + height),
        width,
        height,
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(tint))
        .title(Span::styled(title, Style::new().fg(tint).bold()))
        .padding(Padding::horizontal(1));
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// What a session asks you, or does: what it asks in the color of waiting.
fn doing(session: &Agent, p: &Palette) -> (String, Style) {
    match (&session.needs, &session.detail) {
        (Some(needs), _) => (needs.clone(), color(Activity::Waiting, p)),
        (None, Some(detail)) => (detail.clone(), p.muted()),
        (None, None) if !session.background => ("sessão interativa".into(), p.muted()),
        (None, None) => (String::new(), p.muted()),
    }
}

/// Who is logged in to the account, or why the tab does not know.
pub(super) fn who(account: &Account) -> String {
    match &account.email {
        Some(email) => email.clone(),
        None if account.read => {
            format!("{} · sem login", tilde(&account.dir.display().to_string()))
        }
        None => tilde(&account.dir.display().to_string()),
    }
}

/// One color per account, apart from the colors of the states: the same on its card and on its
/// line.
fn tint(accounts: &[Account], dir: &Path, p: &Palette) -> Color {
    let tints = [p.cyan, p.blue, p.red, p.green, p.yellow];
    let index = accounts
        .iter()
        .position(|account| account.dir == dir)
        .unwrap_or(0);
    tints[index % tints.len()]
}

fn level(used: f64, p: &Palette) -> Color {
    if used >= 80.0 {
        p.red
    } else if used >= 50.0 {
        p.yellow
    } else {
        p.green
    }
}

/// `3 sessões  ◆ 1`: how many sessions the account has, and how many wait for you.
fn summary(account: &Account, sessions: &[&Agent], p: &Palette) -> Vec<Span<'static>> {
    let mine: Vec<&&Agent> = sessions
        .iter()
        .filter(|session| session.claude_dir == account.dir)
        .collect();
    let waiting = mine
        .iter()
        .filter(|session| state(session) == Activity::Waiting)
        .count();
    let n = mine.len();
    let mut spans = vec![Span::raw(match n {
        0 => "nenhuma sessão".to_string(),
        n => format!("{n} {}", plural(n, "sessão", "sessões")),
    })];
    if waiting > 0 {
        spans.push(Span::styled(
            format!("  ◆ {waiting}"),
            color(Activity::Waiting, p),
        ));
    }
    spans
}

/// The state of every session, for the top line.
pub(super) fn states(view: &View) -> Vec<Activity> {
    sessions(view.accounts, &view.snap.sessions)
        .into_iter()
        .filter(|session| !tucked(session, view.agents))
        .map(state)
        .collect()
}

/// The details of the line chosen: of a session, what it asks or does, where and in what
/// account; of an account, who is logged in, its limits and its sessions.
pub(super) fn details(view: &View, spin: &str, width: usize) -> Option<Details> {
    let (account, session) = find(view.accounts, &view.snap.sessions, view.picked?)?;
    let (p, now) = (&view.palette, view.snap.now);
    let mut lines = Vec::new();
    let Some(session) = session else {
        let mut head: Vec<Piece> = vec![(KEEP, vec![Span::raw(who(account)).bold()])];
        if let Some(org) = &account.org {
            head.push((2, vec![Span::styled(format!(" · {org}"), p.muted())]));
        }
        if let Some(plan) = &account.plan {
            head.push((3, vec![Span::raw(format!(" · {plan}"))]));
        }
        lines.push(fit_pieces(head, width));
        match &account.usage {
            Some(usage) => {
                for (name, window) in [("5 horas", usage.session), ("semana", usage.week)] {
                    let Some(window) = window else { continue };
                    let turns = match window.resets_at {
                        Some(at) if at <= now => " · já zerou".to_string(),
                        Some(at) => format!(" · zera em {}", short(at - now)),
                        None => String::new(),
                    };
                    let style = Style::new().fg(level(window.used, p));
                    lines.push(Line::from(vec![
                        Span::raw(format!("{name}: ")),
                        Span::styled(format!("{:.0}%", window.used), style.bold()),
                        Span::styled(turns, p.muted()),
                    ]));
                }
                if now.saturating_sub(usage.as_of) > STALE {
                    lines.push(Line::styled(
                        format!("lido {}", ago(now, usage.as_of)),
                        p.muted(),
                    ));
                }
            }
            None if account.refused.is_some() => {}
            None if account.read => lines.push(Line::styled("sem leitura do uso", p.muted())),
            None => lines.push(Line::styled("lendo…", p.muted())),
        }
        if let Some(refused) = &account.refused {
            lines.push(Line::styled(
                format!(
                    "uso sem resposta: {}; de novo às {}",
                    refused.why,
                    clock(refused.again)
                ),
                Style::new().fg(p.yellow),
            ));
        }
        let mut sessions = sessions(view.accounts, &view.snap.sessions);
        sessions.retain(|session| !tucked(session, view.agents));
        let mut counts = summary(account, &sessions, p);
        for activity in [
            Activity::Working,
            Activity::LongShell,
            Activity::Shell,
            Activity::Idle,
            Activity::Gone,
        ] {
            let n = sessions
                .iter()
                .filter(|session| session.claude_dir == account.dir && state(session) == activity)
                .count();
            if n > 0 {
                let said = format!("  {} {n} {}", icon(activity, spin), label(activity));
                counts.push(Span::styled(said, color(activity, p)));
            }
        }
        let mut counts = Line::from(counts);
        super::truncate_line(&mut counts, width);
        lines.push(counts);
        let open_hint = match account.provider {
            Provider::Claude => {
                "⏎ abre aqui o claude agents desta conta, para começar uma sessão nela ou parar uma."
            }
            Provider::Agy => {
                "⏎ abre aqui o agy agentview desta conta, para acompanhar ou abrir qualquer conversa."
            }
        };
        lines.extend(paragraph(open_hint, "", width, Style::new().fg(p.accent)));
        let title = match account.provider {
            Provider::Claude => format!(
                " conta {} ",
                fit_left(&account.label, width.saturating_sub(8))
            ),
            Provider::Agy => format!(" {} ", fit_left(&account.label, width.saturating_sub(2))),
        };
        return Some(Details {
            title,
            place: Some(Line::styled(
                tilde(&account.dir.display().to_string()),
                p.muted(),
            )),
            lines,
        });
    };
    let state = state(session);
    let acct_tag = match account.provider {
        Provider::Claude => format!(" · conta {}", account.label),
        Provider::Agy => format!(" · {}", account.label),
    };
    let head: Vec<Piece> = vec![
        (
            KEEP,
            vec![Span::styled(
                format!("{} {}", icon(state, spin), label(state)),
                color(state, p),
            )],
        ),
        (
            3,
            vec![Span::styled(
                acct_tag,
                Style::new().fg(tint(view.accounts, &account.dir, p)),
            )],
        ),
        (
            1,
            vec![Span::styled(format!(" {}", who(account)), p.muted())],
        ),
        (
            2,
            vec![Span::styled(
                format!(" · mudou {}", ago(now, session.updated)),
                p.muted(),
            )],
        ),
    ];
    lines.push(fit_pieces(head, width));
    let effort = session.effort.clone().unwrap_or_default();
    let tokens = match session.subagents {
        0 => tokens(session),
        n => format!("{} ({} de subagentes)", tokens(session), count(n)),
    };
    let spent: Vec<String> = [model(session), effort, tokens, pr(session, &view.snap.prs)]
        .into_iter()
        .filter(|said| !said.is_empty())
        .collect();
    if !spent.is_empty() {
        lines.push(Line::styled(spent.join(" · "), p.muted()));
    }
    let (what, style) = match session.limited {
        Some(at) => (limit_said(view, session, at), Style::new().fg(p.yellow)),
        None => doing(session, p),
    };
    if !what.is_empty() {
        lines.extend(paragraph_upto(&what, "", width, 3, style));
    }
    if session.activity == Activity::Gone && session.background {
        let said = "parada, sem processo: ⏎ a traz de volta, aqui, na conta dela";
        lines.extend(paragraph(said, "", width, p.muted()));
    }
    lines.extend(links(&session.prs, &view.snap.prs, "", width, p));
    Some(Details {
        title: format!(" {} ", fit_left(&session.name, width.saturating_sub(2))),
        place: Some(Line::styled(
            tilde(&session.cwd.display().to_string()),
            p.muted(),
        )),
        lines,
    })
}

/// What the agent's pane says, in the split, before one opens there: how Enter opens an account's
/// `claude agents`, or a session stopped; None where the session's own words fit.
pub(super) fn pane(view: &View) -> Option<String> {
    let (account, session) = find(view.accounts, &view.snap.sessions, view.picked?)?;
    match session {
        None => Some(match account.provider {
            Provider::Claude => format!(
                "⏎ abre aqui o claude agents de {}: a lista de sessões da conta {}, para começar uma ou \
                 parar uma.",
                who(account),
                account.label
            ),
            Provider::Agy => format!(
                "⏎ abre aqui o agy agentview de {}: todas as conversas do agy, o que espera você.",
                who(account)
            ),
        }),
        Some(session) if session.activity == Activity::Gone && session.background => {
            // The key that takes it out in this tab, or else the way to it in Ctrl+P.
            let keys = view.keys;
            let where_ = match account.provider {
                Provider::Claude => "a tira do claude agents",
                Provider::Agy => "a arquiva no agy",
            };
            let out = match keys.label(Action::Stop, super::Tab::Fleet) {
                Some(key) => format!("; {key} duas vezes {where_}"),
                None => keys
                    .label(Action::Commands, super::Tab::Fleet)
                    .map_or_else(String::new, |key| format!("; no {key}, Matar")),
            };
            let in_acct = match account.provider {
                Provider::Claude => format!("na conta {}", account.label),
                Provider::Agy => format!("no {}", account.label),
            };
            Some(format!(
                "{} está parada, sem processo. ⏎ a traz de volta aqui, {in_acct}{out}.",
                session.name
            ))
        }
        Some(_) => None,
    }
}

/// `45m`, `2h13`, `3d4h`: how long until a window turns.
fn short(seconds: u64) -> String {
    if seconds < 3600 {
        format!("{}m", (seconds / 60).max(1))
    } else if seconds < 86_400 {
        format!("{}h{:02}", seconds / 3600, seconds % 3600 / 60)
    } else {
        format!("{}d{}h", seconds / 86_400, seconds % 86_400 / 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_models_as_people_do() {
        let said = |id: &str| {
            let mut session = Agent::made_up("a", "a", Activity::Idle);
            session.model = Some(id.into());
            model(&session)
        };
        assert_eq!(said("opus"), "opus");
        assert_eq!(said("opus[1m]"), "opus 1M");
        assert_eq!(said("claude-opus-5-5"), "opus 5.5");
        assert_eq!(said("claude-sonnet-4-5-20250929"), "sonnet 4.5");
        assert_eq!(said("gemini-4-neon"), "neon 4");
        assert_eq!(said("gemini-4-neon-xhigh"), "neon 4");
        assert_eq!(said("gemini-4-carbon-high"), "carbon 4");
        assert_eq!(said("gemini-4-hydrogen-medium"), "hydrogen 4");
        assert_eq!(said("gemini-helium-low"), "helium");
        assert_eq!(said("gemini-pro-orchestrator-neon"), "orchestrator neon");
        assert_eq!(said("gemini-pro-orchestrator"), "orchestrator");
    }

    #[test]
    fn extracts_repository_and_worktree_for_unix_and_windows_paths() {
        assert_eq!(
            repository(Path::new("/home/ana/code/deck")),
            ("deck".into(), "/home/ana/code/deck".into())
        );
        assert_eq!(
            repository(Path::new("C:\\Users\\Rodrigo\\Documents\\Github\\deck")),
            (
                "deck".into(),
                "C:\\Users\\Rodrigo\\Documents\\Github\\deck".into()
            )
        );
        assert_eq!(
            repository(Path::new(
                "C:\\Users\\Rodrigo\\code\\billing\\.claude\\worktrees\\fix-1"
            )),
            ("billing".into(), "C:\\Users\\Rodrigo\\code\\billing".into())
        );
        assert_eq!(
            worktree(Path::new(
                "C:\\Users\\Rodrigo\\code\\billing\\.claude\\worktrees\\fix-1"
            )),
            "fix-1"
        );
    }

    #[test]
    fn the_auto_account_has_the_most_left_for_the_rest_of_the_day() {
        let end = day_end(1_800_000_000) as u64;
        assert_eq!(clock(end), "19:00");
        let (noon, two, three) = (end - 7 * 3600, end - 5 * 3600, end - 4 * 3600);
        let account = |n: &str, five, turns, week| Account {
            dir: PathBuf::from(n),
            usage: Some(Usage {
                session: Some(Window {
                    used: five,
                    resets_at: Some(turns),
                }),
                week: Some(Window {
                    used: week,
                    resets_at: Some(end + 3 * 86_400),
                }),
                as_of: 0,
            }),
            ..Account::default()
        };
        let working = |n: &str| {
            let mut session = Agent::made_up(n, n, Activity::Working);
            session.claude_dir = PathBuf::from(n);
            session
        };
        let pick = |accounts: &[Account], all: &[Agent], now| roomiest(accounts, all, now);
        // At noon the five hours fills again at 2pm, and the week is what is left for the day: 15%
        // of it holds more than 10%, though the other one has more of its five hours left now.
        let morning = [account("1", 40.0, two, 90.0), account("2", 55.0, two, 85.0)];
        assert_eq!(pick(&morning, &[], noon), Some(1));
        // At 3pm the five hours is all that is left of the day: 30 points are fewer than the 66
        // the other one's week at 90% still holds.
        let afternoon = [account("1", 10.0, end, 90.0), account("2", 70.0, end, 85.0)];
        assert_eq!(pick(&afternoon, &[], three), Some(0));
        // The week at 95% holds 33 points of the five hours: fewer than the other one's 40.
        let week_near = [account("1", 0.0, end, 95.0), account("2", 60.0, end, 30.0)];
        assert_eq!(pick(&week_near, &[], three), Some(1));
        // More than 8, the afternoon's last.
        let five_near = [account("1", 0.0, end, 95.0), account("2", 92.0, end, 30.0)];
        assert_eq!(pick(&five_near, &[], three), Some(0));
        // But in the morning those 8 fill again at 2pm.
        let five_near = [account("1", 0.0, two, 95.0), account("2", 92.0, two, 30.0)];
        assert_eq!(pick(&five_near, &[], noon), Some(1));
        // A five hours that turned has its room again.
        assert_eq!(pick(&five_near, &[], two), Some(1));
        // A five hours turning just before the day ends adds only what fits until then: the
        // readings of 4:37pm on November 16, 2026, an account at 78% turning at 6:59pm and one at
        // 82% at 6:19pm against one at 10% turning at 7:09pm, with three sessions at work.
        let late = [
            account("1", 78.0, end - 60, 23.0),
            account("2", 10.0, end + 540, 10.0),
            account("3", 82.0, end - 41 * 60, 25.0),
        ];
        let three_at_work = [working("2"), working("2"), working("2")];
        assert_eq!(pick(&late, &three_at_work, end - 143 * 60), Some(1));
        // The afternoon's five hours is spent from what the week holds a day: the readings of
        // 9:26am on November 23, 2026, the five hours at 2% in 1 and in 2, but the week of 1 at 0%
        // turning in six days and a half and that of 2 at 55% turning in five, and the week of 3
        // turned at 8am from 100%. Five hours turning 20 minutes earlier gave it to 2.
        let now = end - 34_440;
        let week = |mut account: Account, used, turns| {
            account.usage.as_mut().unwrap().week = Some(Window {
                used,
                resets_at: Some(turns),
            });
            account
        };
        let monday = [
            week(account("1", 2.0, now + 17_039, 0.0), 0.0, now + 571_239),
            week(account("2", 2.0, now + 15_839, 0.0), 55.0, now + 419_639),
            week(account("3", 0.0, now - 1, 0.0), 100.0, now - 5_160),
        ];
        assert_eq!(pick(&monday, &[], now), Some(0));
        // The sessions at work count too.
        let even = [account("1", 20.0, end, 20.0), account("2", 25.0, end, 20.0)];
        assert_eq!(pick(&even, &[], three), Some(0));
        assert_eq!(pick(&even, &[working("1"), working("1")], three), Some(1));
    }
}
