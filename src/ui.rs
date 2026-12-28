use std::collections::HashMap;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Clear, List, ListItem, ListState, Padding, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::keys::{Action, Keys};
use crate::scan::{Activity, Agent, Snapshot};
use crate::search::Commands;
use crate::theme::{Palette, Picker, THEMES};

pub mod fleet;
pub mod prompt;
pub mod select;

/// What deck shows, one tab at a time: the fleet of this computer's Claude Code accounts, vitals,
/// and the tabs of yours, each a command of the terminal running inside deck as vitals does. A tab
/// is a variant here, its name, and what its body, details, footer and help say; the top line lists
/// them in the order of `~/.config/deck/tabs`, and the key of each is its number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Fleet,
    /// vitals, the monitor of CPU, memory, disks and the AI limits, running inside deck.
    Vitals,
    /// The switch of ttyd, deck in the browser of another computer (beta): off until turned on,
    /// and only in the deck of this computer, not in the one ttyd opens.
    Ttyd,
    /// A tab of yours: the command its terminal runs, and its name on the top line.
    Term {
        name: &'static str,
        command: &'static str,
    },
}

impl Tab {
    /// deck's own tabs, in the order it comes with; each is a context of the keys.
    pub const ALL: [Tab; 3] = [Tab::Fleet, Tab::Vitals, Tab::Ttyd];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Fleet => "agents",
            Tab::Vitals => "vitals",
            Tab::Ttyd => "ttyd",
            Tab::Term { name, .. } => name,
        }
    }

    /// deck's own tab of the name.
    pub fn named(name: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|tab| tab.name() == name)
    }

    /// Whether the tab takes the screen under the top line, without the agents' list: a terminal,
    /// vitals or yours, whose keys go to it once you enter it, or ttyd's switch.
    pub fn terminal(self) -> bool {
        matches!(self, Tab::Vitals | Tab::Ttyd | Tab::Term { .. })
    }

    /// The tab of a line of `~/.config/deck/tabs`: deck's own by its name, or yours, `name:
    /// command`, or only the command, named after its program: `htop`, `pods: watch kubectl get
    /// pods`. A name has no spaces.
    pub fn parse(line: &str) -> Option<Tab> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        if let Some(own) = Tab::named(line) {
            return Some(own);
        }
        let (name, command) = match line.split_once(':') {
            Some((name, command))
                if !name.is_empty()
                    && !name.contains(char::is_whitespace)
                    && !command.trim().is_empty() =>
            {
                (name, command.trim())
            }
            _ => {
                let program = line.split_whitespace().next().unwrap_or(line);
                (program.rsplit('/').next().unwrap_or(program), line)
            }
        };
        // ponytail: the words of a tab of yours live as long as deck, leaked once each time the
        // tabs change; an owned name if they ever change often.
        let leak = |text: &str| -> &'static str { Box::leak(text.to_string().into_boxed_str()) };
        Some(Tab::Term {
            name: leak(name),
            command: leak(command),
        })
    }

    /// Its line in `~/.config/deck/tabs`.
    pub fn line(self) -> String {
        match self {
            Tab::Term { name, command } => format!("{name}: {command}"),
            own => own.name().into(),
        }
    }
}

/// The tabs in the order of the file's lines, each on unless its line starts with `-`, deck's own
/// that it leaves out at the end, on but ttyd, a beta, and each name once: the first tab of a
/// name, and never one of yours with the name of one of deck's.
pub fn parse_tabs(lines: &str) -> Vec<(Tab, bool)> {
    let mut tabs: Vec<(Tab, bool)> = Vec::new();
    let parsed = lines.lines().filter_map(|line| {
        let line = line.trim();
        let (on, line) = match line.strip_prefix('-') {
            Some(off) => (false, off.trim()),
            None => (true, line),
        };
        // Tabs that left deck: their lines, in a file written before, are no commands of yours.
        if ["boards", "slack", "email", "desk", "web", "semana"].contains(&line) {
            return None;
        }
        Tab::parse(line).map(|tab| (tab, on))
    });
    for (tab, on) in parsed.chain(Tab::ALL.map(|tab| (tab, tab != Tab::Ttyd))) {
        let own = matches!(tab, Tab::Term { .. }) && Tab::named(tab.name()).is_some();
        if !own && !tabs.iter().any(|(other, _)| other.name() == tab.name()) {
            tabs.push((tab, on));
        }
    }
    tabs
}

/// The tabs on, the ones the top line shows, in their order.
pub fn shown(tabs: &[(Tab, bool)]) -> Vec<Tab> {
    tabs.iter()
        .filter(|(_, on)| *on)
        .map(|(tab, _)| *tab)
        .collect()
}

/// `1` for the first of `tabs`, and on to `9`: the key that shows the tab.
pub fn number(tabs: &[Tab], tab: Tab) -> Option<char> {
    let at = tabs.iter().position(|other| *other == tab)?;
    char::from_digit(u32::try_from(at).ok()? + 1, 10)
}

/// The tab of the number, among `tabs`.
pub fn numbered(tabs: &[Tab], key: char) -> Option<Tab> {
    let at = key.to_digit(10)?.checked_sub(1)?;
    tabs.get(usize::try_from(at).ok()?).copied()
}

/// The tabs' modal, over any tab: every tab in its order, on or off, and a last line to add one.
/// The line chosen has a form beside the list: whether the tab is on, the name and the command of
/// one of yours, what it is doing and what it shows. Everything works with the keys or the mouse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabsMenu {
    /// The line chosen among every tab, on or off; one past the last, the new tab's.
    pub at: usize,
    /// Where the keys go: the list, or a field of the form.
    pub focus: TabField,
    /// The name and the command being written: the chosen tab's, or empty for a new one.
    pub name: crate::field::Field,
    pub command: crate::field::Field,
    /// Whether it asks to take the chosen tab out: y does.
    pub removing: bool,
    /// Why what was written was not kept, or what a tab of deck's cannot do.
    pub error: Option<String>,
}

/// Where the keys of the tabs' modal go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabField {
    #[default]
    List,
    Name,
    Command,
}

/// What a button of the tabs' modal does; its keys do the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabDo {
    /// The chosen tab on, or off.
    Turn(bool),
    Up,
    Down,
    /// The form's fields, to write the tab again.
    Edit,
    Save,
    Cancel,
    /// Taking the tab out: it asks first, and Yes or No answers.
    Remove,
    Yes,
    No,
    /// The chosen tab's terminal, closed: the program stops until the tab shows again.
    Stop,
    New,
    Close,
}

/// How far a session inside its section goes in.
const LEVEL: usize = 2;

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The details panel at full size: five lines between its borders.
const DETAILS: u16 = 7;
/// The smallest details panel worth drawing: one line between its borders.
const DETAILS_MIN: u16 = 3;
/// An item's age, ` 12m`, on the end of its line.
const AGE_WIDTH: usize = 6;
/// The least and, when the room is not wider, the most of an item's name.
const NAME_LEAST: usize = 12;
const NAME_MOST: usize = 28;
/// What an item asks or does keeps this much room beside its name, or goes to a line of its own.
const AGENT_MIN: usize = 16;
/// A message longer than a line takes at most this many lines of the footer.
const MESSAGE_LINES: u16 = 3;
/// Below this width, spend vertical space instead of truncating names and actions.
const PORTRAIT: usize = 55;
/// From this width up, the top line shows the tabs in every tab, its words leaving first to make
/// room, so that it does not change from one tab to the other; narrower, as in a pane beside other
/// tools, only where they fit beside everything.
const TABS_WIDTH: usize = 100;
/// From this size up, the list goes to the left and the selection, with its agent's Claude Code,
/// to the right; below it, or with the agent hidden by `c`, the list has the screen, as in a tmux
/// pane.
const SPLIT_WIDTH: u16 = 120;
const SPLIT_HEIGHT: u16 = 30;
/// On the right of the split, the details panel never takes more than this many lines from the
/// agent's terminal.
const SPLIT_DETAILS: u16 = 9;
/// The columns the split keeps on the right for Claude Code, borders and gap included, and the
/// fewest it leaves the list with.
const AGENT_WIDTH: u16 = 83;
const SPLIT_LIST: u16 = 46;

/// A piece of a line and its rank: on a narrow screen the pieces of the lowest rank leave first.
type Piece = (u8, Vec<Span<'static>>);
/// The rank of a piece that never leaves.
const KEEP: u8 = u8::MAX;

/// Everything a frame shows.
pub struct View<'a> {
    pub tab: Tab,
    /// Every tab, in the order the top line shows them.
    pub tabs: &'a [Tab],
    /// The tabs' modal, while open, every tab with whether it is on, since when each terminal tab
    /// runs, and the screen of the one chosen in the modal.
    pub tabs_menu: Option<&'a TabsMenu>,
    /// The PRs of the selection in their modal, P.
    pub prs: Option<Prs<'a>>,
    /// The agents Ctrl+X killed, in their modal, X.
    pub killed: Option<Killed<'a>>,
    pub all: &'a [(Tab, bool)],
    pub running: Vec<(Tab, u64)>,
    pub glimpse: Option<&'a vt100::Screen>,
    pub snap: &'a Snapshot,
    /// The Claude Code accounts, for the fleet, and its line chosen.
    pub accounts: &'a [crate::fleet::Account],
    pub picked: Option<&'a fleet::Pick>,
    /// The agents tab's filters, order, columns and what is open over its list.
    pub agents: &'a fleet::Agents,
    /// What deck tells in a corner of every tab, the newest last.
    pub notices: &'a [fleet::Notice],
    pub message: Option<&'a str>,
    pub tick: usize,
    pub palette: Palette,
    /// Whether the terminal shows 24-bit color, for the theme strips in the picker.
    pub truecolor: bool,
    pub picker: Option<&'a Picker>,
    /// The details of the selection in a panel at the bottom, shown with `d`; without it, its
    /// lines go to the body.
    pub details: bool,
    /// The commands of the selection, while Ctrl+P lists them.
    pub commands: Option<&'a Commands>,
    /// What the footer asks, in place of the keys, before a change: `y` says yes.
    pub question: Option<Question>,
    pub menu: Option<Menu>,
    /// An agent's name being written on its own line, as `claude agents` renames.
    pub renaming: Option<Renaming<'a>>,
    /// The agent's Claude Code open in deck, when one is.
    pub agent: Option<AgentPane<'a>>,
    /// Whether vitals is installed: until it is, its tab is faded.
    pub vitals: bool,
    /// The terminal of the tab shown, vitals or one of yours, while it runs.
    pub term: Option<AgentPane<'a>>,
    /// The modal that offers to install vitals, while open: true once `cargo install` runs.
    pub offer: Option<bool>,
    /// ttyd's service as its tab last read it.
    pub ttyd: Option<&'a crate::ttyd::State>,
    /// Whether the bar beside the list holds the agent's Claude Code, saved; off, the list is alone
    /// at any size, as in a narrow tmux pane beside other tools.
    pub claude: bool,
    /// Every key, over the screen.
    pub help: bool,
    /// The keys of the commands, for the footer and the help to say only the ones set.
    pub keys: &'a Keys,
}

/// A terminal open in deck: the screen of an agent's `claude attach` or `agy --conversation`, of
/// vitals, or of a tab of yours.
pub struct AgentPane<'a> {
    pub provider: crate::agy::Provider,
    pub screen: &'a vt100::Screen,
    pub name: &'a str,
    /// The keys go to the agent.
    pub focused: bool,
}

/// Where the frame put what the mouse can reach.
#[derive(Debug, Default)]
pub struct Drawn {
    /// What a click reaches, where: the tabs, the footer's keys, the list's lines, Ctrl+P's
    /// commands; the ones drawn last, over the others, last.
    pub spots: Vec<(Rect, Spot)>,
    /// Where the agent's terminal shows, inside its borders, or would show if one were open: the
    /// size `claude attach` starts in.
    pub room: Rect,
    /// Whether the agent's terminal is on the screen.
    pub agent: bool,
    /// Whether the frame was the wide one, the agent's pane beside the list.
    pub split: bool,
}

/// What a click on the screen reaches.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    /// A tab of the top line.
    Tab(Tab),
    /// A key of the footer, as the screen says it.
    Key(String),
    /// A line of the agents: an account or a session.
    Pick(fleet::Pick),
    /// A command of Ctrl+P, by its place among the ones shown.
    Command(usize),
    /// A command, as a filter of the agents does.
    Action(Action),
    /// The agents of one account, or of all.
    Account(Option<std::path::PathBuf>),
    /// An option of the select open, in the new session's box, by its place among all.
    Choice(usize),
    /// How recently the agents' sessions changed, as their filter chooses.
    Period(fleet::Recent),
    /// The + after the tabs: the tabs' modal, writing a new one.
    NewTab,
    /// A line of the tabs' modal, by its place.
    TabLine(usize),
    /// A field of the tabs' modal.
    TabField(TabField),
    /// A button of the tabs' modal.
    TabDo(TabDo),
    /// The PRs modal, a line of it by its place, and a button by its key.
    Prs,
    PrLine(usize),
    PrKey(ratatui::crossterm::event::KeyCode),
    /// The killed list, or a line of it by its place, and a button by its key.
    Dead(Option<usize>),
    DeadKey(ratatui::crossterm::event::KeyCode),
}

/// A scrollable choice or preview; the last line always keeps the action keys visible.
#[derive(Clone, Debug)]
pub struct Menu {
    pub title: String,
    pub items: Vec<String>,
    pub selected: usize,
    pub help: String,
}

/// The pull requests of the selection, as their modal shows them: what they are of (`da sessão
/// BI Perf`), the links, what GitHub said of each, and the one chosen.
pub struct Killed<'a> {
    pub dead: &'a [crate::saved::Dead],
    pub selected: usize,
}

pub struct Prs<'a> {
    pub of: &'a str,
    pub links: &'a [String],
    pub known: Option<&'a HashMap<String, crate::moves::Info>>,
    pub selected: usize,
}

/// A question of the footer: what comes before a name, the name, a session's or a group's, and what
/// comes after it, which ends in `y/n`. When the footer has no room for it whole, the name gives
/// way, cut between words, so that the rest always shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    before: String,
    name: String,
    after: String,
}

impl Question {
    pub fn new(before: &str, name: &str, after: &str) -> Self {
        Self {
            before: before.to_string(),
            name: name.to_string(),
            after: after.to_string(),
        }
    }

    /// The question in at most `lines` lines of `width` columns, wrapped between words: whole, or
    /// with as much of the name as fits.
    fn fit(&self, width: usize, lines: usize) -> String {
        let said = |name: &str| format!("{}{name}{}", self.before, self.after);
        let fits = |text: &String| wrap(text, width).len() <= lines;
        let whole = said(&self.name);
        if fits(&whole) {
            return whole;
        }
        (1..self.name.width())
            .rev()
            .map(|room| said(&fit_words(&self.name, room)))
            .find(fits)
            .unwrap_or(whole)
    }
}

pub fn draw(frame: &mut Frame, view: &View) {
    draw_interactive(frame, view);
}

pub fn draw_interactive(frame: &mut Frame, view: &View) -> Drawn {
    let screen = frame.area();
    frame.buffer_mut().set_style(screen, view.palette.base());
    if view.tab.terminal() {
        return draw_term(frame, view);
    }
    let fits = screen.width >= SPLIT_WIDTH && screen.height >= SPLIT_HEIGHT;
    if fits && view.claude {
        return draw_split(frame, view);
    }
    // Without Claude Code beside the list, an agent opened takes the screen.
    if let Some(agent) = view.agent.as_ref().filter(|agent| agent.focused) {
        return draw_alone(frame, view, agent);
    }
    let p = &view.palette;
    let spin = SPINNER[view.tick % SPINNER.len()];
    let width = usize::from(screen.width);
    let body = fleet::body(view, spin, width, false);
    // The panels draw inside their borders.
    let inner = width.saturating_sub(2);
    let details = fleet::details(view, spin, inner);
    // A message too long for a line takes a few, as many as a third of the screen.
    let footer_lines = if width < PORTRAIT && screen.height >= 24 {
        7
    } else {
        MESSAGE_LINES
    };
    let keys = footer(
        view,
        width,
        (screen.height / 3).clamp(1, footer_lines),
        p,
        false,
    );
    let mut parts = plan(
        screen.height,
        body.height(),
        details.as_ref().map(Details::height),
        lines(keys.len()),
    );
    if !view.details && details.is_some() {
        parts = without_details(parts);
    }
    let [summary_area, body_area, details_area, footer_area] =
        Layout::vertical(parts.map(Constraint::Length)).areas(screen);

    frame.render_widget(summary(view, spin, width, p), summary_area);
    let mut spots = draw_body(frame, body_area, body, p);
    if let Some(details) = details
        && !details_area.is_empty()
    {
        draw_details(frame, details_area, details, 0, p);
    }
    frame.render_widget(Paragraph::new(keys), footer_area);
    // An agent opened here takes everything between the top line and the footer.
    let room = Rect::new(
        screen.x,
        summary_area.bottom(),
        screen.width,
        footer_area.y.saturating_sub(summary_area.bottom()),
    );
    spots.extend(chrome(
        frame.buffer_mut(),
        view.tabs,
        summary_area,
        footer_area,
        p,
    ));
    spots.extend(fleet::draw_list(frame, view, footer_area));
    let grouping = fleet::draw_grouping(frame, view, &spots);
    spots.extend(grouping);
    let spots = overlays(frame, view, footer_area.height, spots);
    Drawn {
        spots,
        room: room.inner(Margin::new(1, 1)),
        agent: false,
        split: false,
    }
}

/// The theme list, a menu, the help or a text entry over the screen, when one is open; then the
/// list under it takes no click.
fn overlays(
    frame: &mut Frame,
    view: &View,
    footer: u16,
    spots: Vec<(Rect, Spot)>,
) -> Vec<(Rect, Spot)> {
    let p = &view.palette;
    if let Some(picker) = view.picker {
        draw_picker(frame, picker, view.truecolor, p);
    }
    if let Some(menu) = &view.menu {
        draw_menu(frame, menu, p);
    }
    let mut commands = Vec::new();
    if let Some(open) = view.commands {
        commands = draw_commands(frame, open, p);
    }
    if let Some(menu) = view.tabs_menu {
        commands.extend(draw_tabs_menu(frame, view, menu));
    }
    if let Some(prs) = &view.prs {
        commands.extend(draw_prs(frame, view, prs));
    }
    if let Some(killed) = &view.killed {
        commands.extend(draw_killed(frame, view, killed));
    }
    if view.help {
        draw_help(frame, view.keys, view.tab, view.tabs, p);
    }
    fleet::draw_menu(frame, view);
    fleet::draw_notice(frame, view, footer);
    if let Some(installing) = view.offer {
        draw_offer(frame, installing, SPINNER[view.tick % SPINNER.len()], p);
    }
    if view.picker.is_some()
        || view.commands.is_some()
        || view.menu.is_some()
        || view.question.is_some()
        || view.help
        || view.agents.menu.is_some()
        || view.offer.is_some()
        || view.tabs_menu.is_some()
        || view.prs.is_some()
        || view.killed.is_some()
    {
        commands
    } else {
        spots
    }
}

/// The top line's tabs and the footer's keys, where they were drawn, for a click on them: a tab
/// is its number and name, and a key its cap and what it says after it.
fn chrome(
    buffer: &Buffer,
    tabs: &[Tab],
    top: Rect,
    footer: Rect,
    p: &Palette,
) -> Vec<(Rect, Spot)> {
    let mut spots = Vec::new();
    let line: Vec<(u16, char)> = (top.x..top.right())
        .filter_map(|x| {
            let symbol = buffer[(x, top.y)].symbol();
            symbol.chars().next().map(|c| (x, c))
        })
        .collect();
    for &tab in tabs {
        let said: Vec<char> = match number(tabs, tab) {
            Some(key) => format!("{key} {}", tab.name()),
            None => tab.name().into(),
        }
        .chars()
        .collect();
        let found = line
            .windows(said.len())
            .find(|cells| cells.iter().map(|(_, c)| *c).eq(said.iter().copied()));
        if let Some(cells) = found {
            let (from, to) = (cells[0].0, cells[cells.len() - 1].0);
            spots.push((Rect::new(from, top.y, to - from + 1, 1), Spot::Tab(tab)));
        }
    }
    // The + after the tabs, with a column of room on each side for the click.
    let after = spots.iter().map(|(area, _)| area.right()).max();
    let plus = after.and_then(|after| line.iter().find(|&&(x, c)| x >= after && c == '+'));
    if let Some(&(x, _)) = plus {
        let from = x.saturating_sub(1).max(top.x);
        spots.push((Rect::new(from, top.y, x + 2 - from, 1), Spot::NewTab));
    }
    for y in footer.y..footer.bottom() {
        let cap = |x: u16| buffer[(x, y)].bg == p.selection;
        let mut x = footer.x;
        while x < footer.right() {
            if !cap(x) {
                x += 1;
                continue;
            }
            let from = x;
            let mut label = String::new();
            while x < footer.right() && cap(x) {
                label.push_str(buffer[(x, y)].symbol());
                x += 1;
            }
            // What the key does, up to two spaces.
            while x + 1 < footer.right()
                && !cap(x)
                && !(buffer[(x, y)].symbol() == " " && buffer[(x + 1, y)].symbol() == " ")
            {
                x += 1;
            }
            let label = label.trim().to_string();
            if !label.is_empty() {
                spots.push((Rect::new(from, y, x - from, 1), Spot::Key(label)));
            }
        }
    }
    spots
}

/// A wide screen: the top line, then the list on the left, and on the right the selection's
/// details over its agent's Claude Code, and the footer.
fn draw_split(frame: &mut Frame, view: &View) -> Drawn {
    let (snap, p) = (view.snap, &view.palette);
    let spin = SPINNER[view.tick % SPINNER.len()];
    let screen = frame.area();
    let width = usize::from(screen.width);
    let keys = footer(view, width, MESSAGE_LINES, p, true);
    let [summary_area, middle, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(lines(keys.len())),
    ])
    .areas(screen);
    frame.render_widget(summary(view, spin, width, p), summary_area);
    frame.render_widget(Paragraph::new(keys), footer_area);

    // Two fifths for the list, as long as Claude Code, which wants 80 columns, keeps them; the
    // list never narrower than SPLIT_LIST.
    let list_width = (screen.width * 2 / 5)
        .min(screen.width.saturating_sub(AGENT_WIDTH))
        .clamp(SPLIT_LIST, 96);
    let [left, _, right] = Layout::horizontal([
        Constraint::Length(list_width),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(middle);

    let body = fleet::body(view, spin, usize::from(left.width), true);
    let mut spots = draw_body(frame, left, body, p);

    // Borders and a column of margin on each side.
    let inner = usize::from(right.width).saturating_sub(4);
    let details = fleet::details(view, spin, inner);
    let details_height = details
        .as_ref()
        .map_or(0, |details| details.height().min(SPLIT_DETAILS));
    let [details_area, agent_area] =
        Layout::vertical([Constraint::Length(details_height), Constraint::Min(0)]).areas(right);
    if let Some(details) = details {
        draw_details(frame, details_area, details, 1, p);
    }
    let room = match &view.agent {
        Some(agent) => draw_agent(frame, agent_area, agent, p),
        None => {
            let found = view
                .picked
                .and_then(|pick| fleet::find(view.accounts, &snap.sessions, pick));
            let provider = found.map_or(crate::agy::Provider::Claude, |(acct, _)| acct.provider);
            let session = found.and_then(|(_, session)| session);
            match fleet::pane(view) {
                Some(said) => draw_no_agent(
                    frame,
                    agent_area,
                    provider,
                    Err(&said),
                    view.keys,
                    view.tab,
                    p,
                ),
                None => draw_no_agent(
                    frame,
                    agent_area,
                    provider,
                    Ok(session),
                    view.keys,
                    view.tab,
                    p,
                ),
            }
        }
    };
    spots.extend(chrome(
        frame.buffer_mut(),
        view.tabs,
        summary_area,
        footer_area,
        p,
    ));
    spots.extend(fleet::draw_list(frame, view, footer_area));
    let grouping = fleet::draw_grouping(frame, view, &spots);
    spots.extend(grouping);
    let spots = overlays(frame, view, footer_area.height, spots);
    Drawn {
        spots,
        room,
        agent: view.agent.is_some(),
        split: true,
    }
}

/// A narrow screen with the agent in front: the top line, its Claude Code, and the footer.
fn draw_alone(frame: &mut Frame, view: &View, agent: &AgentPane) -> Drawn {
    let p = &view.palette;
    let spin = SPINNER[view.tick % SPINNER.len()];
    let screen = frame.area();
    let width = usize::from(screen.width);
    let keys = footer(view, width, MESSAGE_LINES, p, false);
    let [summary_area, agent_area, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(lines(keys.len())),
    ])
    .areas(screen);
    frame.render_widget(summary(view, spin, width, p), summary_area);
    let room = draw_agent(frame, agent_area, agent, p);
    frame.render_widget(Paragraph::new(keys), footer_area);
    Drawn {
        spots: chrome(frame.buffer_mut(), view.tabs, summary_area, footer_area, p),
        room,
        agent: true,
        split: false,
    }
}

/// A terminal tab, vitals or yours: the top line, the terminal as it draws itself, without a
/// frame of deck's around its own panels, and the footer. Before it runs, or once it quit, how to
/// open it.
fn draw_term(frame: &mut Frame, view: &View) -> Drawn {
    let p = &view.palette;
    let spin = SPINNER[view.tick % SPINNER.len()];
    let screen = frame.area();
    let width = usize::from(screen.width);
    let keys = footer(view, width, MESSAGE_LINES, p, false);
    let [summary_area, room, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(lines(keys.len())),
    ])
    .areas(screen);
    frame.render_widget(summary(view, spin, width, p), summary_area);
    match &view.term {
        Some(pane) => {
            let cursor = crate::embed::render(pane.screen, room, frame.buffer_mut(), p.base());
            if let Some(cursor) = cursor.filter(|_| pane.focused) {
                frame.set_cursor_position(cursor);
            }
        }
        None if view.tab == Tab::Ttyd => {
            let text = ttyd_lines(view.ttyd.cloned().unwrap_or_default(), width, p);
            frame.render_widget(Paragraph::new(text), room);
        }
        None => {
            let said = match view.tab {
                Tab::Term { command, .. } => format!("⏎ roda aqui {command}"),
                _ => "⏎ abre aqui o vitals: CPU, memória, swap, discos e quanto dos limites do \
                      Claude Code e do Codex você já usou."
                    .into(),
            };
            let text = [
                vec![Line::from("")],
                paragraph(&said, "  ", width, p.muted()),
            ]
            .concat();
            frame.render_widget(Paragraph::new(text), room);
        }
    }
    frame.render_widget(Paragraph::new(keys), footer_area);
    let spots = chrome(frame.buffer_mut(), view.tabs, summary_area, footer_area, p);
    let spots = overlays(frame, view, footer_area.height, spots);
    Drawn {
        spots,
        room,
        agent: view.term.is_some(),
        split: false,
    }
}

/// The ttyd tab: whether its service runs, the page Tailscale publishes, and what Enter does.
fn ttyd_lines(state: crate::ttyd::State, width: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut head = vec![Span::raw("  ")];
    head.push(if state.on {
        Span::styled("● ligado", Style::new().fg(p.green).bold())
    } else {
        Span::styled("● desligado", p.muted().bold())
    });
    match state.address.as_ref().filter(|_| state.on) {
        Some(address) => head.push(Span::styled(
            format!("   {address}"),
            Style::new().fg(p.accent).bold(),
        )),
        None => head.push(Span::styled("   ttyd · beta", p.muted())),
    }
    let said = match (state.installed, state.on, state.address.is_some()) {
        _ if state.old => {
            "Este serviço é de uma versão antiga do deck e escuta na porta 7681, sem senha. ⏎ \
             desliga; ⏎ de novo liga o novo, sem a porta."
        }
        (_, true, true) => {
            "Abra esse endereço no navegador do outro computador: cada página abre um deck só \
             dela. Não há senha: alcança a página quem as regras de acesso da sua tailnet \
             deixarem, e quem tem conta neste computador. ⏎ desliga o ttyd e tira a página do \
             Tailscale."
        }
        (_, true, false) if state.publish.is_some() => {
            "O ttyd está ligado, mas o Tailscale não publica a página. Publicar um socket pode \
             pedir root: rode o comando abaixo uma vez, noutro terminal (para copiar, arraste com \
             Shift), depois saia desta aba e volte. ⏎ desliga o ttyd."
        }
        (_, true, false) => {
            "Sem o Tailscale, não há endereço para abrir: o ttyd escuta só num socket que só o \
             seu usuário alcança. ⏎ desliga o ttyd."
        }
        (false, false, _) => {
            "O ttyd não está instalado. No Ubuntu, sudo apt install ttyd; ou baixe-o de \
             github.com/tsl0922/ttyd/releases para uma pasta do PATH."
        }
        (true, false, _) => {
            "⏎ liga o ttyd, e o deck abre no navegador de outro computador, pelo Tailscale. Não há \
             senha: alcança a página quem as regras de acesso da sua tailnet deixarem, e quem tem \
             conta neste computador. Ele segue ligado quando o deck fecha, e volta com o \
             computador."
        }
    };
    let mut lines = [
        vec![Line::from(""), Line::from(head), Line::from("")],
        paragraph(said, "  ", width, p.muted()),
    ]
    .concat();
    // On a line of its own, to be copied whole where the screen is wide enough.
    if let Some(command) = &state.publish {
        lines.push(Line::from(""));
        lines.extend(paragraph(command, "  ", width, Style::new().fg(p.accent)));
    }
    lines
}

/// vitals as it looks, with made-up readings: what `vitals` draws of its demo in 60 x 14, in the
/// terminal's colors.
const VITALS_PICTURE: &[u8] = include_bytes!("vitals.ans");
const VITALS_SIZE: (u16, u16) = (60, 14);

/// The modal that offers vitals while it is not installed: what it is, a picture of it where it
/// fits, and y to install it; then, while `cargo install` runs, that it is installing.
fn draw_offer(frame: &mut Frame, installing: bool, spin: &str, p: &Palette) {
    let screen = frame.area();
    let (cols, rows) = VITALS_SIZE;
    // Two columns of margin inside each border.
    let width = (cols + 6).min(screen.width);
    let wrap = usize::from(width).saturating_sub(4);
    let said = "CPU, memória, swap, discos e quanto dos limites do Claude Code e do Codex você já \
                usou, numa aba do deck.";
    let mut text = vec![Line::from("")];
    text.extend(paragraph(said, "  ", wrap, Style::new()));
    text.push(Line::from(""));
    let top = lines(text.len());
    let (asked, keys) = if installing {
        (
            format!("{spin} Instalando com cargo install…"),
            "leva um ou dois minutos · Esc fecha, e a instalação segue",
        )
    } else {
        (
            "O vitals não está instalado. Instalar?".to_string(),
            "y instala com cargo install · outra tecla fecha",
        )
    };
    let mut tail = paragraph(&asked, "  ", wrap, Style::new().fg(p.yellow).bold());
    tail.extend(paragraph(keys, "  ", wrap, p.muted()));
    // The picture only whole, with a line under it.
    let picture =
        screen.width >= cols + 6 && top + rows + 1 + lines(tail.len()) + 2 <= screen.height;
    if picture {
        text.extend((0..=rows).map(|_| Line::from("")));
    }
    text.extend(tail);
    let height = (lines(text.len()) + 2).min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(p.accent))
        .title(Span::styled(" vitals ", Style::new().fg(p.title).bold()));
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(Paragraph::new(text).block(block), area);
    if !picture {
        return;
    }
    let at = Rect::new(area.x + 3, area.y + 1 + top, cols, rows);
    let mut parser = vt100::Parser::new(rows, cols, 0);
    parser.process(VITALS_PICTURE);
    crate::embed::render(parser.screen(), at, frame.buffer_mut(), p.base());
    // In deck's theme: the terminal's colors become the theme's, as vitals draws the same theme.
    for position in at.positions() {
        let cell = &mut frame.buffer_mut()[position];
        cell.fg = match cell.fg {
            Color::Indexed(1) => p.red,
            Color::Indexed(2) => p.green,
            Color::Indexed(3) => p.yellow,
            Color::Indexed(4) => p.blue,
            Color::Indexed(5) => p.purple,
            Color::Indexed(6) => p.cyan,
            other => other,
        };
    }
}

/// The agent's Claude Code in a panel: its name on top, and at the bottom how to leave it or come
/// back to it. The frame lights up while the keys go to it. Returns where its screen goes.
fn draw_agent(frame: &mut Frame, area: Rect, agent: &AgentPane, p: &Palette) -> Rect {
    let hint = if agent.focused {
        " Ctrl+Z volta ao deck "
    } else {
        " Tab entra · Esc fecha "
    };
    let border = if agent.focused {
        Style::new().fg(p.accent)
    } else {
        p.muted()
    };
    let mut block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(border)
        .title(Line::from(vec![
            Span::styled(format!(" {} ", agent.provider.name()), p.muted()),
            Span::styled(format!("{} ", agent.name), Style::new().fg(p.title).bold()),
        ]))
        .title_bottom(Line::styled(hint, border).right_aligned());
    let back = agent.screen.scrollback();
    if back > 0 {
        block = block.title_bottom(Line::styled(
            format!(" ↑ {back} linhas · role para descer "),
            Style::new().fg(p.yellow),
        ));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let cursor = crate::embed::render(agent.screen, inner, frame.buffer_mut(), p.base());
    if let Some(cursor) = cursor.filter(|_| agent.focused) {
        frame.set_cursor_position(cursor);
    }
    inner
}

/// Where the agent's Claude Code goes, before one is open: what Enter would open there, or how to
/// get to an agent from where the list is.
fn draw_no_agent(
    frame: &mut Frame,
    area: Rect,
    provider: crate::agy::Provider,
    agent: Result<Option<&Agent>, &str>,
    keys: &Keys,
    tab: Tab,
    p: &Palette,
) -> Rect {
    let block = panel(format!(" {} ", provider.name()), p);
    let inner = block.inner(area);
    let width = usize::from(inner.width).saturating_sub(4);
    let agent = match agent {
        Ok(agent) => agent,
        Err(how) => {
            let text = [vec![Line::from("")], paragraph(how, "  ", width, p.muted())].concat();
            frame.render_widget(Paragraph::new(text).block(block), area);
            return inner;
        }
    };
    let said = match agent {
        Some(agent) if !agent.background => vec![(
            format!(
                "{} é uma sessão interativa: ela está no terminal onde foi aberta.",
                agent.name
            ),
            p.muted(),
        )],
        Some(agent) if agent.activity == Activity::Gone => {
            let mut said = vec![(format!("{} encerrou.", agent.name), p.muted())];
            if let Some(key) = keys.label(Action::Stop, tab) {
                let what = match agent.provider {
                    crate::agy::Provider::Claude => {
                        "tirá-lo do claude agents, junto com o worktree dele."
                    }
                    crate::agy::Provider::Agy => "arquivar a conversa no agy.",
                };
                said.push((
                    format!("{key} duas vezes: {what}"),
                    Style::new().fg(p.accent),
                ));
            }
            said
        }
        Some(agent) => vec![
            (
                format!("⏎ abre aqui o {} de {}", agent.provider.name(), agent.name),
                Style::new().fg(p.accent),
            ),
            (
                "Ctrl+Z volta ao deck, e a sessão segue rodando.".to_string(),
                p.muted(),
            ),
        ],
        None => vec![(
            "Nenhum agente desta máquina nesta linha.".to_string(),
            p.muted(),
        )],
    };
    let mut text = vec![Line::from("")];
    for (said, style) in said {
        text.extend(paragraph(&said, "  ", width, style));
    }
    frame.render_widget(Paragraph::new(text).block(block), area);
    inner
}

/// Every key of the tab, over the screen: deck's own, then the commands that have one there; any
/// key closes it.
/// What a tab of deck's shows, and what it reads while on, for the tabs' modal.
fn about(tab: Tab) -> &'static str {
    match tab {
        Tab::Fleet => {
            "As contas do Claude Code e do agy e todas as sessões delas, e o aviso de quem passa \
             a esperar você. Ligada, lê as sessões a cada 2 s e, com a aba aberta, o uso das contas."
        }
        Tab::Vitals => "O monitor de CPU, memória, swap, discos e limites de IA, o vitals do PATH.",
        Tab::Ttyd => {
            "Beta: liga e desliga o ttyd, que abre o deck no navegador de outro computador, pelo \
             Tailscale. Só no deck deste computador, não no que o navegador abre."
        }
        Tab::Term { .. } => "",
    }
}

/// The tabs' modal: big, over the screen, but not all of it. On top, the top line as it will be;
/// on the left, every tab in its order, and a line to add one; on the right, the form of the line
/// chosen; under it all, its keys. Where a click reaches each line, field and button.
fn draw_tabs_menu(frame: &mut Frame, view: &View, menu: &TabsMenu) -> Vec<(Rect, Spot)> {
    let p = &view.palette;
    let all = view.all;
    let screen = frame.area();
    let width = (screen.width * 9 / 10).clamp(screen.width.min(60), 110);
    let height = screen
        .height
        .saturating_sub(4)
        .clamp(screen.height.min(16), 28);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(p.accent))
        .title(Span::styled(" Abas ", Style::new().fg(p.accent).bold()))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(block, area);
    let mut spots = Vec::new();
    if inner.height < 6 {
        return spots;
    }
    let at = menu.at.min(all.len());
    let chosen = all.get(at).map(|(tab, _)| *tab);
    let behind = |tab: Tab| tab != view.tab && view.running.iter().any(|(other, _)| *other == tab);
    let buf = frame.buffer_mut();
    // The top line as it will be: the tabs on, the one chosen lit.
    let mut line = vec![Span::styled("A linha de cima fica", p.muted())];
    for &tab in view.tabs {
        let key = number(view.tabs, tab).map_or_else(|| " ".into(), |key| format!(" {key} "));
        line.push(Span::styled(
            format!("  {key}"),
            p.muted().add_modifier(Modifier::DIM),
        ));
        let style = if Some(tab) == chosen {
            Style::new().fg(p.accent).bold().underlined()
        } else {
            p.muted()
        };
        line.push(Span::styled(tab.name(), style));
    }
    line.push(Span::styled("   +", p.muted().bold()));
    buf.set_line(inner.x, inner.y, &Line::from(line), inner.width);
    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 4);
    // The list.
    let list = Rect::new(body.x, body.y, (body.width / 3).clamp(22, 36), body.height);
    let panel = |title: String, color| {
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(color))
            .title(Span::styled(title, Style::new().fg(color).bold()))
            .padding(Padding::horizontal(1))
    };
    let left = panel(" Na ordem da linha de cima ".into(), p.blue);
    let inside = left.inner(list);
    ratatui::widgets::Widget::render(left, list, buf);
    for line in 0..=all.len() {
        let y = inside.y + lines(line);
        if y >= inside.bottom() {
            break;
        }
        let row = Rect::new(inside.x, y, inside.width, 1);
        if line == at {
            buf.set_style(row, Style::new().bg(p.selection));
            buf.set_string(list.x + 1, y, "▌", Style::new().fg(p.accent));
        }
        spots.push((row, Spot::TabLine(line)));
        let Some(&(tab, on)) = all.get(line) else {
            let new = Line::from(vec![
                Span::styled("+ ", Style::new().fg(p.accent).bold()),
                Span::styled("nova aba", p.muted()),
            ]);
            buf.set_line(row.x, y, &new, row.width);
            let key = Style::new().fg(p.fg).bg(p.selection).bold();
            buf.set_stringn(row.right().saturating_sub(3), y, " n ", 3, key);
            continue;
        };
        let key = number(view.tabs, tab).map_or_else(|| "  ".into(), |key| format!("{key} "));
        let name = if on {
            Style::new().fg(p.title).bold()
        } else {
            p.muted().add_modifier(Modifier::CROSSED_OUT)
        };
        let (tag, style) = if !on {
            ("desligada", p.muted())
        } else if matches!(tab, Tab::Term { .. }) {
            ("comando", Style::new().fg(p.cyan))
        } else if tab == Tab::Ttyd {
            ("beta", Style::new().fg(p.yellow))
        } else {
            ("do deck", p.muted())
        };
        let dot = if behind(tab) { "● " } else { "" };
        let right = dot.width() + tag.width();
        let room = usize::from(row.width).saturating_sub(right + 1);
        let start = Line::from(vec![
            Span::styled(key, p.muted()),
            Span::styled(tab.name().to_string(), name),
        ]);
        buf.set_line(row.x, y, &start, lines(room));
        let x = row.right().saturating_sub(lines(right));
        let x = buf
            .set_stringn(x, y, dot, usize::MAX, Style::new().fg(p.green))
            .0;
        buf.set_string(x, y, tag, style);
    }
    // The form of the line chosen.
    let form = Rect::new(
        list.right() + 1,
        body.y,
        body.right().saturating_sub(list.right() + 1),
        body.height,
    );
    let title = chosen.map_or_else(|| " nova aba ".into(), |tab| format!(" {} ", tab.name()));
    let right = panel(title, p.accent);
    let inside = right.inner(form);
    ratatui::widgets::Widget::render(right, form, buf);
    if inside.height < 3 || inside.width < 20 {
        return spots;
    }
    let (x, end) = (inside.x, inside.right());
    let label = 11u16;
    let mut y = inside.y;
    // A button: its key in a cap, as the footer says keys, and what it does beside it.
    let cap = Style::new().fg(p.fg).bg(p.selection).bold();
    let button = |buf: &mut Buffer, x: u16, y: u16, key: &str, said: &str, style: Style| {
        let room = |x: u16| usize::from(end.saturating_sub(x));
        let x = if key.is_empty() {
            x
        } else {
            buf.set_stringn(x, y, format!(" {key} "), room(x), cap).0
        };
        buf.set_stringn(x, y, format!(" {said} "), room(x), style).0
    };
    let lit = Style::new()
        .fg(p.accent)
        .add_modifier(Modifier::REVERSED | Modifier::BOLD);
    let on = chosen.is_none_or(|tab| view.tabs.contains(&tab));
    // Whether the tab is on: a switch, its two sides buttons.
    if chosen.is_some() {
        buf.set_string(x, y, "A aba", p.muted());
        let (yes, no) = if on {
            (
                Style::new()
                    .fg(p.green)
                    .add_modifier(Modifier::REVERSED | Modifier::BOLD),
                p.muted(),
            )
        } else {
            (
                p.muted(),
                Style::new()
                    .fg(p.yellow)
                    .add_modifier(Modifier::REVERSED | Modifier::BOLD),
            )
        };
        let from = buf
            .set_stringn(
                x + label,
                y,
                " espaço ",
                usize::from(end.saturating_sub(x)),
                cap,
            )
            .0;
        let to = button(buf, from, y, "", "● ligada", yes);
        spots.push((
            Rect::new(from, y, to - from, 1),
            Spot::TabDo(TabDo::Turn(true)),
        ));
        let from = to + 1;
        let to = button(buf, from, y, "", "desligada", no);
        spots.push((
            Rect::new(from, y, to - from, 1),
            Spot::TabDo(TabDo::Turn(false)),
        ));
        y += 2;
    }
    let yours = chosen.is_none_or(|tab| matches!(tab, Tab::Term { .. }));
    if yours {
        let mut field =
            |y: u16, said: &str, which: TabField, text: &crate::field::Field, hint: &str| {
                let focused = menu.focus == which;
                let style = if focused {
                    Style::new().fg(p.accent).bold()
                } else {
                    p.muted()
                };
                buf.set_string(x, y, said, style);
                let room = Rect::new(x + label, y, end.saturating_sub(x + label), 1);
                buf.set_style(room, Style::new().bg(p.selection));
                if focused {
                    buf.set_string(room.x.saturating_sub(1), y, "▌", Style::new().fg(p.accent));
                }
                let width = usize::from(room.width).saturating_sub(2);
                if text.text.is_empty() && !hint.is_empty() {
                    let hint =
                        Span::styled(hint.to_string(), p.muted().add_modifier(Modifier::ITALIC));
                    let at = if focused {
                        buf.set_stringn(room.x + 1, y, " ", 1, Style::new().reversed())
                            .0
                    } else {
                        room.x + 1
                    };
                    buf.set_span(at, y, &hint, lines(width.saturating_sub(1)));
                } else if focused {
                    // The cursor in sight: a long command scrolls under it.
                    let mut start = 0;
                    while text.text[start..text.cursor].width() >= width {
                        start += text.text[start..].chars().next().map_or(1, char::len_utf8);
                    }
                    let seen = crate::field::Field {
                        text: text.text[start..].into(),
                        cursor: text.cursor - start,
                    };
                    let spans = seen.spans(Style::new().fg(p.fg), Style::new().reversed());
                    buf.set_line(room.x + 1, y, &Line::from(spans), lines(width + 1));
                } else {
                    buf.set_stringn(room.x + 1, y, &text.text, width, Style::new().fg(p.fg));
                }
                spots.push((room, Spot::TabField(which)));
            };
        let writing = menu.focus != TabField::List;
        let (name, command) = match chosen {
            Some(Tab::Term { name, command }) if !writing => (
                crate::field::Field::new(name),
                crate::field::Field::new(command),
            ),
            _ => (menu.name.clone(), menu.command.clone()),
        };
        field(
            y,
            "Nome",
            TabField::Name,
            &name,
            "o do programa, se ficar vazio",
        );
        y += 2;
        field(
            y,
            "Comando",
            TabField::Command,
            &command,
            "htop, watch kubectl get pods…",
        );
        y += 2;
        if chosen.is_none() {
            let said = "Qualquer comando do terminal: o htop, o lazygit, um watch kubectl get pods, \
                        um tail -f de um log. Ele roda pelo sh -c, na pasta em que o deck abriu, \
                        como o vitals: Enter ou Tab na aba lhe passam as teclas, e Ctrl+Z as devolve.";
            let words = paragraph(said, "", usize::from(inside.width), p.muted());
            let used = lines(words.len());
            ratatui::widgets::Widget::render(
                Paragraph::new(words),
                Rect::new(x, y, inside.width, used),
                buf,
            );
            y += used + 1;
        }
    } else if let Some(tab) = chosen
        && tab != Tab::Vitals
    {
        let words = paragraph(about(tab), "", usize::from(inside.width), p.muted());
        let used = lines(words.len());
        ratatui::widgets::Widget::render(
            Paragraph::new(words),
            Rect::new(x, y, inside.width, used),
            buf,
        );
        y += used + 1;
    } else if let Some(tab) = chosen {
        buf.set_stringn(x, y, about(tab), usize::from(inside.width), p.muted());
        y += 2;
    }
    // What it is doing, and, while it runs behind, the button that stops it.
    let since = chosen.and_then(|tab| view.running.iter().find(|(other, _)| *other == tab));
    let state: Option<(String, Style)> = match (chosen, since) {
        (None, _) => None,
        (Some(_), _) if !on => Some(("desligada: não roda e não gasta nada".into(), p.muted())),
        (Some(tab), Some((_, at))) if tab != view.tab => Some((
            format!(
                "● rodando {}, também quando você está em outra aba",
                ago(view.snap.now, *at)
            ),
            Style::new().fg(p.green),
        )),
        (Some(_), Some((_, at))) => Some((
            format!("● rodando {}", ago(view.snap.now, *at)),
            Style::new().fg(p.green),
        )),
        (Some(tab), None) if tab.terminal() => {
            Some(("○ parada: roda quando você vai à aba".into(), p.muted()))
        }
        (Some(_), None) => Some(("● ligada".into(), Style::new().fg(p.green))),
    };
    if let Some((said, style)) = state {
        buf.set_stringn(x, y, &said, usize::from(inside.width), style);
        if since.is_some() && chosen != Some(view.tab) {
            y += 1;
            let to = button(buf, x, y, "p", "parar agora", lit);
            spots.push((Rect::new(x, y, to - x, 1), Spot::TabDo(TabDo::Stop)));
        }
        y += 2;
    }
    // What it shows now: its terminal's screen, cut to the box.
    let bottom = inside
        .bottom()
        .saturating_sub(2 + u16::from(menu.error.is_some()));
    if chosen.is_some_and(Tab::terminal) && on && bottom > y + 2 {
        let glimpse = Rect::new(x, y, inside.width, bottom - y);
        let box_ = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(p.muted())
            .title(Span::styled(" o que ela mostra agora ", p.muted()));
        let room = box_.inner(glimpse);
        ratatui::widgets::Widget::render(box_, glimpse, buf);
        match view.glimpse {
            Some(screen) => {
                crate::embed::render(screen, room, buf, p.base());
            }
            None => {
                buf.set_stringn(
                    room.x + 1,
                    room.y,
                    "nada ainda: ela roda quando você vai à aba",
                    usize::from(room.width).saturating_sub(1),
                    p.muted(),
                );
            }
        }
    }
    // Under the form: the error, and the buttons of what it does, asks or writes.
    let y = inside.bottom() - 1;
    if let Some(error) = &menu.error {
        buf.set_stringn(
            x,
            y - 1,
            error,
            usize::from(inside.width),
            Style::new().fg(p.red),
        );
    }
    let buttons: Vec<(&str, &str, TabDo)> = if menu.removing {
        let name = chosen.map_or("", Tab::name);
        let asked = format!("Tirar a aba «{name}»?  ");
        let to = buf
            .set_stringn(
                x,
                y,
                &asked,
                usize::from(inside.width),
                Style::new().fg(p.yellow).bold(),
            )
            .0;
        let mut at = to;
        for (key, said, what) in [("y", "tirar", TabDo::Yes), ("n", "manter", TabDo::No)] {
            let from = at;
            at = button(buf, from, y, key, said, lit);
            spots.push((Rect::new(from, y, at - from, 1), Spot::TabDo(what)));
            at += 1;
        }
        Vec::new()
    } else if menu.focus != TabField::List {
        vec![
            ("⏎", "salvar", TabDo::Save),
            ("Esc", "cancelar", TabDo::Cancel),
        ]
    } else {
        let mut list = Vec::new();
        if chosen.is_some() {
            list.push(("⇧↑", "subir", TabDo::Up));
            list.push(("⇧↓", "descer", TabDo::Down));
        }
        if yours {
            let edit = if chosen.is_some() {
                "editar"
            } else {
                "escrever"
            };
            list.push(("⏎", edit, TabDo::Edit));
        }
        if chosen.is_some_and(|tab| matches!(tab, Tab::Term { .. })) {
            list.push(("x", "tirar", TabDo::Remove));
        }
        list
    };
    let mut at = x;
    for (key, said, what) in buttons {
        let from = at;
        at = button(buf, from, y, key, said, lit);
        spots.push((Rect::new(from, y, at - from, 1), Spot::TabDo(what)));
        at += 1;
    }
    // The modal's own keys, on its last line, the buttons having theirs; each cap reaches what it
    // does.
    let y = inner.bottom() - 1;
    let keys: Vec<(&str, &str, Option<TabDo>)> = if menu.focus != TabField::List {
        vec![("Tab", "outro campo", None)]
    } else {
        vec![
            ("↑↓", "escolher", None),
            ("⇧", "é o Shift", None),
            ("n", "nova aba", Some(TabDo::New)),
            ("Esc", "fechar", Some(TabDo::Close)),
        ]
    };
    let mut x = inner.x;
    for (key, said, what) in keys {
        let from = x;
        for span in key_piece(key, said, p) {
            x = buf.set_span(x, y, &span, inner.right().saturating_sub(x)).0;
        }
        if let Some(what) = what {
            spots.push((Rect::new(from, y, x - from, 1), Spot::TabDo(what)));
        }
        x = (x + 2).min(inner.right());
    }
    spots
}

fn draw_help(frame: &mut Frame, keys: &Keys, tab: Tab, tabs: &[Tab], p: &Palette) {
    let (numbers, said) = crate::keys::tabs(tabs);
    let mut fixed: Vec<(String, String)> = crate::keys::fixed(tab)
        .iter()
        .map(|&(key, said)| (key.into(), said.into()))
        .collect();
    fixed.push((numbers, said));
    let commands: Vec<(String, String)> = crate::keys::ACTIONS
        .iter()
        .filter_map(|&(action, _, said, _)| {
            let labels: Vec<String> = keys
                .strokes(action, tab)
                .into_iter()
                .map(|stroke| stroke.label())
                .collect();
            (!labels.is_empty()).then(|| (labels.join(" "), said.to_string()))
        })
        .collect();
    let set = match (
        keys.label(Action::Commands, tab),
        keys.label(Action::DeckCommands, tab),
    ) {
        (Some(tab), Some(deck)) => format!(
            "{tab} lista os comandos da aba, e {deck} os do deck; Tab num deles define a tecla"
        ),
        (Some(key), None) => {
            format!("{key} lista os comandos da aba; Tab num deles define a tecla")
        }
        (None, Some(key)) => {
            format!("{key} lista os comandos do deck; Tab num deles define a tecla")
        }
        (None, None) => "deck keys lista os comandos e define as teclas".into(),
    };
    let mut rows: Vec<(Option<&str>, String, String)> =
        vec![(Some("Teclas"), String::new(), String::new())];
    rows.extend(fixed.into_iter().map(|(key, what)| (None, key, what)));
    rows.push((None, String::new(), String::new()));
    rows.push((Some("Comandos"), String::new(), String::new()));
    rows.extend(commands.into_iter().map(|(key, what)| (None, key, what)));
    let screen = frame.area();
    // One column while it fits the screen's height; else the keys in two, half in each.
    let columns: usize = if lines(rows.len()) + 4 <= screen.height || screen.width < 60 {
        1
    } else {
        2
    };
    let width = if columns == 1 { 72 } else { 130 }.min(screen.width);
    let per = rows.len().div_ceil(columns);
    let height = (lines(per) + 4).min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(p.accent))
        .title(format!(" Teclas · {} ", tab.name()))
        .title_bottom(Line::styled(" qualquer tecla fecha ", p.muted()).right_aligned());
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(block, area);
    let [keys_area, note_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(2)]).areas(inner);
    let areas = Layout::horizontal(vec![Constraint::Fill(1); columns])
        .spacing(2)
        .split(keys_area);
    for (column, chunk) in rows.chunks(per).enumerate() {
        // What each key does, cut between words where the column ends.
        let room = usize::from(areas[column].width).saturating_sub(13);
        let text: Vec<Line> = chunk
            .iter()
            .map(|(head, key, what)| match head {
                Some(name) => Line::styled(name.to_string(), Style::new().fg(p.title).bold()),
                None if key.is_empty() => Line::from(""),
                None => Line::from(vec![
                    Span::styled(format!("  {key:<11}"), Style::new().fg(p.accent).bold()),
                    Span::raw(fit_words(what, room)),
                ]),
            })
            .collect();
        frame.render_widget(Paragraph::new(text), areas[column]);
    }
    let note = vec![Line::from(""), Line::styled(set, p.muted())];
    frame.render_widget(Paragraph::new(note), note_area);
}

fn control_lines(text: &str, width: usize, p: &Palette) -> Vec<Line<'static>> {
    flow(
        Vec::new(),
        text.split(" · ")
            .map(|part| vec![Span::styled(part.to_string(), p.muted())])
            .collect(),
        Span::raw(" · "),
        "",
        width,
    )
}

fn draw_menu(frame: &mut Frame, menu: &Menu, p: &Palette) {
    let area = frame.area();
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    let block = panel(format!(" {} ", menu.title), p);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    let help_lines = control_lines(&menu.help, usize::from(inner.width), p);
    let help_height = (help_lines.len() as u16).min(inner.height.saturating_sub(1).max(1));
    let list = Rect {
        height: inner.height.saturating_sub(help_height),
        ..inner
    };
    if usize::from(inner.width) < PORTRAIT {
        let items: Vec<_> = menu
            .items
            .iter()
            .map(|item| {
                ListItem::new(Text::from(paragraph_upto(
                    item,
                    " ",
                    usize::from(list.width).saturating_sub(1),
                    3,
                    Style::new(),
                )))
            })
            .collect();
        let widget = List::new(items)
            .highlight_style(Style::new().bg(p.selection).bold())
            .highlight_symbol("›");
        let mut state = ListState::default().with_selected(Some(menu.selected));
        frame.render_stateful_widget(widget, list, &mut state);
    } else {
        let count = usize::from(list.height);
        let first = menu.selected.saturating_sub(count.saturating_sub(1));
        for (row, (index, item)) in menu
            .items
            .iter()
            .enumerate()
            .skip(first)
            .take(count)
            .enumerate()
        {
            let line = Line::raw(format!(
                "{} {}",
                if index == menu.selected { "›" } else { " " },
                fit(item, usize::from(inner.width).saturating_sub(2))
            ));
            frame.render_widget(
                if index == menu.selected {
                    line.reversed().bold()
                } else {
                    line
                },
                Rect {
                    y: list.y + row as u16,
                    height: 1,
                    ..list
                },
            );
        }
    }
    frame.render_widget(
        Paragraph::new(help_lines).style(p.muted()),
        Rect {
            y: inner.bottom() - help_height,
            height: help_height,
            ..inner
        },
    );
}

/// Lines for each part of the screen, top to bottom: the summary, the body, the details of the
/// selection and the `keys` lines of the footer. `selection` is what the details would fill,
/// borders included. The panel keeps its size while it leaves the body half the screen, or all it
/// needs when that is less. On a screen too short for that the body gets all it needs, or half the
/// screen when not even all of it would show it whole: the details shrink to what they fill and
/// then to what is left, leaving below DETAILS_MIN lines.
fn plan(height: u16, body: u16, selection: Option<u16>, keys: u16) -> [u16; 4] {
    let room = height.saturating_sub(1 + keys);
    let left = |details: u16| room.saturating_sub(details);
    let mut details = selection.map_or(0, |_| DETAILS);
    if left(details) < body.min(room / 2) {
        let want = if body <= room { body } else { room / 2 };
        details = details.min(selection.unwrap_or(0));
        if left(details) < want {
            details = details.min(room.saturating_sub(want));
        }
        if details < DETAILS_MIN {
            details = 0;
        }
    }
    [1, left(details), details, keys]
}

/// The parts of `plan` with the details panel hidden: the body takes its lines.
fn without_details(parts: [u16; 4]) -> [u16; 4] {
    let [summary, area, details, keys] = parts;
    [summary, area.saturating_add(details), 0, keys]
}

fn lines(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}

/// The top line: deck's name and its tabs, each after its key; on the right, who waits for you
/// and who works among the sessions. When it does not fit, the words leave before the counts. The tabs stay from `TABS_WIDTH` up; narrower, they show only where everything else fits
/// beside them, never taking a piece's place.
fn summary(view: &View, spin: &str, width: usize, p: &Palette) -> Line<'static> {
    // vitals and your tabs have no agents of their own: they say who waits for you in the
    // sessions, unless the agents tab is off, and nothing is read.
    let states: Vec<Activity> = if view.tabs.contains(&Tab::Fleet) {
        fleet::states(view)
    } else {
        Vec::new()
    };
    let pieces = |_long: bool| -> Vec<Piece> {
        let mut pieces = Vec::new();
        for (activity, icon, words) in [
            (Activity::Waiting, "◆", "esperando você"),
            (Activity::Working, spin, "trabalhando"),
            (Activity::LongShell, "◷", "shell há mais de 30 min"),
            (Activity::Shell, "◷", "shell rodando"),
        ] {
            let n = states.iter().filter(|state| **state == activity).count();
            if n > 0 {
                pieces.push((
                    3,
                    vec![
                        Span::raw("   "),
                        Span::styled(format!("{icon} {n}"), color(activity, p)),
                    ],
                ));
                // The words leave before the counts: the icons and their colors say the same.
                pieces.push((
                    1,
                    vec![Span::styled(format!(" {words}"), color(activity, p))],
                ));
            }
        }
        pieces.push((KEEP, vec![Span::raw(" ")]));
        pieces
    };
    let tabs = if width >= TABS_WIDTH { KEEP } else { 0 };
    let left = vec![
        (
            KEEP,
            vec![Span::styled(
                " deck ",
                Style::new().fg(p.title).bold().reversed(),
            )],
        ),
        (tabs, self::tabs(view, p)),
    ];
    let long = pieces(true);
    let right = if spans_width(left.iter().chain(&long).flat_map(|(_, spans)| spans)) <= width {
        long
    } else {
        pieces(false)
    };
    spread(left, right, "", width)
}

/// `1 agents   2 vitals   +`: each tab after its key, faded, the one shown lit, and vitals fainter
/// until it is installed; a tenth tab on has no key, only its name. The `+` after them opens the
/// tabs' modal on a new one.
fn tabs(view: &View, p: &Palette) -> Vec<Span<'static>> {
    view.tabs
        .iter()
        .flat_map(|&tab| {
            let name = if tab == view.tab {
                Style::new().fg(p.accent).bold().underlined()
            } else if tab == Tab::Vitals && !view.vitals {
                p.muted().add_modifier(Modifier::DIM | Modifier::ITALIC)
            } else {
                p.muted()
            };
            let key = number(view.tabs, tab).map_or_else(|| " ".into(), |key| format!(" {key} "));
            [
                Span::styled(format!("  {key}"), p.muted().add_modifier(Modifier::DIM)),
                Span::styled(tab.name(), name),
            ]
        })
        .chain([Span::styled("   +", p.muted().bold())])
        .collect()
}

/// What the body shows: lines that stay on top, as the accounts' limits and the filters, and the
/// list under them, which scrolls to the selection.
struct Body {
    /// What each item is, for a click on it.
    spots: Vec<Option<Spot>>,
    /// What a click on the lines on top reaches, where, from their first line's start.
    head_spots: Vec<(Rect, Spot)>,
    head: Vec<Line<'static>>,
    items: Vec<ListItem<'static>>,
    /// The selected item.
    at: Option<usize>,
}

impl Body {
    /// The lines it takes to show it whole.
    fn height(&self) -> u16 {
        lines(self.head.len() + self.items.iter().map(ListItem::height).sum::<usize>())
    }
}

fn draw_body(frame: &mut Frame, area: Rect, body: Body, p: &Palette) -> Vec<(Rect, Spot)> {
    let [head, rest] = Layout::vertical([
        Constraint::Length(lines(body.head.len())),
        Constraint::Min(0),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(body.head), head);
    // The lines on top first, each where it shows inside them.
    let mut spots: Vec<(Rect, Spot)> = body
        .head_spots
        .into_iter()
        .filter(|(at, _)| at.x < head.width && at.y < head.height)
        .map(|(at, spot)| {
            let width = at.width.min(head.width - at.x);
            let height = at.height.min(head.height - at.y);
            (Rect::new(head.x + at.x, head.y + at.y, width, height), spot)
        })
        .collect();
    let heights: Vec<_> = body.items.iter().map(ListItem::height).collect();
    let list = List::new(body.items)
        .highlight_style(Style::new().bg(p.selection))
        .highlight_symbol(Span::styled("▍", Style::new().fg(p.accent)));
    let mut state = ListState::default().with_selected(body.at);
    frame.render_stateful_widget(list, rest, &mut state);
    // Each item shown, where it shows, for a click on it.
    let mut y = rest.y;
    for (item, spot) in body.spots.into_iter().enumerate().skip(state.offset()) {
        let height = u16::try_from(heights.get(item).copied().unwrap_or(1)).unwrap_or(u16::MAX);
        if y >= rest.bottom() {
            break;
        }
        if let Some(spot) = spot {
            let height = height.min(rest.bottom() - y);
            spots.push((Rect::new(rest.x, y, rest.width, height), spot));
        }
        y = y.saturating_add(height);
    }
    spots
}

/// A line of the list: a session of an account, drawn with `item_texts`.
#[derive(Clone)]
struct Item {
    /// How far in its line starts: inside its section.
    indent: usize,
    icon: Span<'static>,
    /// Optional inline prefix right before the name (e.g. `agy ` when Claude and `agy` share a
    /// list), so it never reserves a dedicated blank column on sessions that do not need it.
    prefix: Option<Span<'static>>,
    name: Span<'static>,
    /// What it asks you or does.
    what: Option<Span<'static>>,
    /// The cells after it, by number: a session's model, tokens, PR and folder.
    facts: Vec<Span<'static>>,
    /// The session's name being written in one of its cells.
    editing: Option<(Cell, crate::field::Field)>,
    age: String,
}

impl Item {
    /// What `cell` shows `width` wide: the name being written, when it is written there.
    fn cell(
        &self,
        cell: Cell,
        shown: Vec<Span<'static>>,
        width: usize,
        p: &Palette,
    ) -> Vec<Span<'static>> {
        match &self.editing {
            Some((at, field)) if *at == cell => pad(writing(field, width, p), width),
            _ => pad(shown, width),
        }
    }
}

/// An agent's name being written where it shows, as `claude agents` renames: which agent, of
/// which account, and the name so far.
#[derive(Clone, Copy)]
pub struct Renaming<'a> {
    pub id: &'a str,
    pub dir: &'a std::path::Path,
    pub name: &'a crate::field::Field,
}

impl Renaming<'_> {
    fn of(&self, agent: &Agent) -> bool {
        agent.id == self.id && agent.claude_dir == self.dir
    }
}

/// A name being written, as Claude Code's prompt shows it: underlined, the cursor on its
/// character and, longer than `width`, its end up to the cursor.
fn writing(field: &crate::field::Field, width: usize, p: &Palette) -> Vec<Span<'static>> {
    let style = Style::new().fg(p.fg).underlined();
    // Reversed, the cursor stays lit on the chosen line, whose highlight paints every cell's
    // background.
    let cursor = Style::new().fg(p.accent).reversed();
    if field.text.width() < width {
        return field.spans(style, cursor);
    }
    // Its start leaves only where what comes up to the cursor does not fit.
    let (before, after) = field.text.split_at(field.cursor);
    if before.width() < width {
        return field.spans(style, cursor);
    }
    let before = fleet::tail(before, width.saturating_sub(2));
    let shown = crate::field::Field {
        text: format!("…{before}{after}"),
        cursor: '…'.len_utf8() + before.len(),
    };
    shown.spans(style, cursor)
}

/// A cell of an item's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Name,
    What,
    Fact(usize),
    /// Where the cells after it start keeping to the line's end.
    Edge,
}

/// How wide each cell is, for the items' lines to line up; 0 for one that does not show.
struct Widths {
    name: usize,
    what: usize,
    facts: Vec<usize>,
    /// AGE_WIDTH, or none when no item has an age.
    age: usize,
}

fn shows(cell: Cell, w: &Widths) -> bool {
    match cell {
        Cell::Name => true,
        Cell::What => w.what > 0,
        Cell::Fact(at) => w.facts.get(at).is_some_and(|width| *width > 0),
        Cell::Edge => false,
    }
}

/// The columns of a line besides its name's and what's: the state's icon, the other cells, the
/// spaces between them and the age.
fn fixed(cells: &[Cell], w: &Widths) -> usize {
    let shown: Vec<Cell> = cells
        .iter()
        .copied()
        .filter(|cell| shows(*cell, w))
        .collect();
    let gaps = 2 * shown.len().saturating_sub(1);
    2 + w.facts.iter().sum::<usize>() + gaps + w.age
}

/// Each fact as wide as its longest, and the name and what sharing the rest: the name as wide as
/// the longest, between NAME_LEAST and NAME_MOST or two fifths of the room, and what the rest, when
/// that keeps AGENT_MIN columns; else the name takes all of it.
fn widths(items: &[Item], cells: &[Cell], width: usize) -> Widths {
    let count = items.iter().map(|item| item.facts.len()).max().unwrap_or(0);
    let facts = (0..count)
        .map(|at| {
            if !cells.contains(&Cell::Fact(at)) {
                return 0;
            }
            items
                .iter()
                .filter_map(|item| item.facts.get(at))
                .map(Span::width)
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut w = Widths {
        name: 0,
        what: usize::from(cells.contains(&Cell::What)),
        facts,
        age: if items.iter().any(|item| !item.age.is_empty()) {
            AGE_WIDTH
        } else {
            0
        },
    };
    let room = width.saturating_sub(fixed(cells, &w));
    let longest = items
        .iter()
        .map(|item| {
            // A name being written takes the room it needs, and one more for the cursor.
            let prefix = item.prefix.as_ref().map_or(0, Span::width);
            let name = match &item.editing {
                Some((Cell::Name, field)) => field.text.width() + 1,
                _ => item.name.width(),
            };
            prefix + name + item.indent
        })
        .max()
        .unwrap_or(0);
    w.name = longest
        .clamp(NAME_LEAST, NAME_MOST.max(room * 2 / 5))
        .min(room);
    w.what = if w.what > 0 {
        room.saturating_sub(w.name)
    } else {
        0
    };
    // Without what, the name as wide as the longest, up to all the room: the cells after it stay
    // beside it, and the age keeps to the line's end.
    if w.what < AGENT_MIN {
        w.what = 0;
        w.name = longest
            .max(NAME_LEAST)
            .min(width.saturating_sub(fixed(cells, &w)));
    }
    w
}

/// `cells` less the ones `leaving` names, in its order, until a line `width` wide holds the rest:
/// what beside the name, or the name at NAME_LEAST when what is not asked for. A fact leaves
/// whenever the line lacks room; any other cell only when that is what what lacks.
fn fitted(mut cells: Vec<Cell>, items: &[Item], width: usize, leaving: &[Cell]) -> Vec<Cell> {
    let fits = |cells: &[Cell]| {
        let w = widths(items, cells, width);
        if cells.contains(&Cell::What) {
            w.what > 0
        } else {
            fixed(cells, &w) + NAME_LEAST <= width
        }
    };
    for cell in leaving {
        if fits(&cells) {
            break;
        }
        let without: Vec<Cell> = cells.iter().copied().filter(|kept| kept != cell).collect();
        if matches!(cell, Cell::Fact(_)) || fits(&without) {
            cells = without;
        }
    }
    cells
}

/// The lines of a list's items, alike in both tabs: each on a line, its cells lined up with the
/// others', when what it does fits beside its name, or when `one`, beside the agent's pane, whose
/// details say the rest; else each on two lines, or stacked at a phone's width.
fn item_texts(
    items: &[Item],
    cells: &[Cell],
    width: usize,
    one: bool,
    p: &Palette,
) -> Vec<Text<'static>> {
    let w = widths(items, cells, width);
    let two = two_lined(cells, &w, one);
    items
        .iter()
        .map(|item| {
            if two && width < PORTRAIT - 1 {
                stacked(item, width, p)
            } else if two {
                two_lines(item, width, p)
            } else {
                one_line(item, cells, &w, width, p).into()
            }
        })
        .collect()
}

/// Whether the items take two lines each, or more at a phone's width: what they do not fitting
/// beside their names, away from the agent's pane.
fn two_lined(cells: &[Cell], w: &Widths, one: bool) -> bool {
    !one && cells.contains(&Cell::What) && w.what == 0
}

/// An item at a phone's width: its name on up to three lines, what it asks or does on
/// up to two, and its facts and age.
fn stacked(item: &Item, width: usize, p: &Palette) -> Text<'static> {
    let under = " ".repeat(item.indent + 2);
    let mut lead = vec![
        Span::raw(" ".repeat(item.indent)),
        item.icon.clone(),
        Span::raw(" "),
    ];
    if let Some(prefix) = &item.prefix {
        lead.push(prefix.clone());
    }
    if let Some((cell, field)) = &item.editing {
        let mut lines = vec![];
        let room = width.saturating_sub(spans_width(&lead));
        if *cell == Cell::Name {
            lead.extend(writing(field, room, p));
            lines.push(Line::from(lead));
        } else {
            lead.push(item.name.clone());
            let mut first = Line::from(lead);
            truncate_line(&mut first, width);
            let mut written = vec![Span::raw(under.clone())];
            written.extend(writing(field, width.saturating_sub(under.width()), p));
            lines.extend([first, Line::from(written)]);
        }
        return Text::from(lines);
    }
    let words = item
        .name
        .content
        .split_whitespace()
        .map(|word| vec![Span::styled(word.to_string(), item.name.style)])
        .collect();
    let mut lines = flow(lead, words, Span::raw(" "), &under, width);
    if lines.len() > 3 {
        lines.truncate(3);
        lines[2].spans.push(Span::styled("…", item.name.style));
        truncate_line(&mut lines[2], width);
    }
    if let Some(what) = &item.what {
        lines.extend(paragraph_upto(&what.content, &under, width, 2, what.style));
    }
    let mut tail = vec![Span::raw(under)];
    for fact in &item.facts {
        let fact = fact.content.trim();
        if !fact.is_empty() {
            tail.push(Span::styled(format!("{fact} · "), p.muted()));
        }
    }
    if !item.age.is_empty() {
        tail.push(Span::styled(item.age.clone(), p.muted()));
    }
    let mut tail = Line::from(tail);
    truncate_line(&mut tail, width);
    lines.push(tail);
    Text::from(lines)
}

fn one_line(item: &Item, cells: &[Cell], w: &Widths, width: usize, p: &Palette) -> Line<'static> {
    // The cells before the edge packed after the icon, and the ones after it against the line's
    // end, with the age.
    let edge = cells
        .iter()
        .position(|cell| *cell == Cell::Edge)
        .unwrap_or(cells.len());
    let side = |cells: &[Cell]| -> Vec<Cell> {
        cells
            .iter()
            .copied()
            .filter(|cell| shows(*cell, w))
            .collect()
    };
    let (left, right) = (side(&cells[..edge]), side(&cells[edge..]));
    // The name being written in a cell the line left goes where the name is.
    let item = &match &item.editing {
        Some((cell, field)) if !left.contains(cell) && !right.contains(cell) => Item {
            editing: Some((Cell::Name, field.clone())),
            ..item.clone()
        },
        _ => item.clone(),
    };
    let draw = |shown: &[Cell]| -> Vec<Span<'static>> {
        let mut spans = Vec::new();
        for (at, cell) in shown.iter().enumerate() {
            let next = shown.get(at + 1);
            match cell {
                // Its level's indent and any inline prefix come out of its name room.
                Cell::Name => {
                    let room = w.name.saturating_sub(item.indent);
                    let pw = item.prefix.as_ref().map_or(0, Span::width);
                    if let Some(prefix) = &item.prefix {
                        spans.push(prefix.clone());
                    }
                    spans.extend(item.cell(
                        Cell::Name,
                        vec![item.name.clone()],
                        room.saturating_sub(pw),
                        p,
                    ));
                }
                Cell::What => spans.extend(item.cell(
                    Cell::What,
                    item.what.clone().into_iter().collect(),
                    w.what,
                    p,
                )),
                Cell::Fact(fact) => spans.extend(pad(
                    item.facts.get(*fact).cloned().into_iter().collect(),
                    w.facts[*fact],
                )),
                Cell::Edge => continue,
            }
            if next.is_some() {
                spans.push(Span::raw("  "));
            }
        }
        spans
    };
    let mut spans = vec![
        Span::raw(" ".repeat(item.indent)),
        item.icon.clone(),
        Span::raw(" "),
    ];
    spans.extend(draw(&left));
    let mut end = draw(&right);
    if w.age > 0 {
        end.push(Span::styled(format!(" {:>5}", item.age), p.muted()));
    }
    if !end.is_empty() {
        let gap = if left.is_empty() || right.is_empty() {
            0
        } else {
            2
        };
        let fill = width
            .saturating_sub(spans_width(&spans) + spans_width(&end))
            .max(gap);
        spans.push(Span::raw(" ".repeat(fill)));
        spans.extend(end);
    }
    let mut line = Line::from(spans);
    truncate_line(&mut line, width);
    line
}

/// An item on two lines, where what it does does not fit beside its name: its name and age, and under them what it asks or does and its facts, each only when it
/// fits whole.
fn two_lines(item: &Item, width: usize, p: &Palette) -> Text<'static> {
    let age = if item.age.is_empty() {
        String::new()
    } else {
        format!(" {:>5}", item.age)
    };
    let under = " ".repeat(item.indent + 2);
    let mut first = vec![
        Span::raw(" ".repeat(item.indent)),
        item.icon.clone(),
        Span::raw(" "),
    ];
    if let Some(prefix) = &item.prefix {
        first.push(prefix.clone());
    }
    let room = width.saturating_sub(spans_width(&first) + age.width());
    first.extend(item.cell(Cell::Name, vec![item.name.clone()], room, p));
    first.push(Span::styled(age, p.muted()));
    let mut first = Line::from(first);
    truncate_line(&mut first, width);
    let mut second = vec![Span::raw(under.clone())];
    match &item.editing {
        Some((Cell::What, field)) => {
            second.extend(writing(field, width.saturating_sub(under.width()), p))
        }
        _ => second.extend(item.what.clone()),
    }
    for fact in &item.facts {
        let fact = Span::styled(fact.content.trim().to_string(), fact.style);
        if fact.width() == 0 {
            continue;
        }
        let gap = if second.len() > 1 { 3 } else { 0 };
        if spans_width(&second) + gap + fact.width() > width {
            break;
        }
        if gap > 0 {
            second.push(Span::styled(" · ", p.muted()));
        }
        second.push(fact);
    }
    let mut lines = vec![first];
    if second.len() > 1 {
        let mut second = Line::from(second);
        truncate_line(&mut second, width);
        lines.push(second);
    }
    Text::from(lines)
}

/// `spans` exactly `width` columns wide.
fn pad(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let mut line = Line::from(spans);
    truncate_line(&mut line, width);
    let used = spans_width(&line.spans);
    let mut spans = line.spans;
    spans.push(Span::raw(" ".repeat(width.saturating_sub(used))));
    spans
}

/// The details panel's content.
struct Details {
    title: String,
    /// Where the selection is: the session's account and folder.
    place: Option<Line<'static>>,
    lines: Vec<Line<'static>>,
}

impl Details {
    /// The lines it fills, borders included.
    fn height(&self) -> u16 {
        lines(usize::from(self.place.is_some()) + self.lines.len()).saturating_add(2)
    }
}

/// The details panel, with `margin` columns inside each border. Where the selection is shows on
/// top while everything else fits beside it, and the bottom border says when there is more than
/// fits.
fn draw_details(frame: &mut Frame, area: Rect, details: Details, margin: u16, p: &Palette) {
    let Details {
        title,
        place,
        mut lines,
    } = details;
    let mut block = panel(title, p).padding(Padding::horizontal(margin));
    let room = usize::from(block.inner(area).height);
    if let Some(place) = place
        && lines.len() < room
    {
        lines.insert(0, place);
    }
    if lines.len() > room {
        lines.truncate(room);
        block = block.title_bottom(Line::styled(" … ", p.muted()).right_aligned());
    }
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// Pull request links: on one line when they fit, else one per line.
/// The pull requests' links, each in its state's color, and the state said where it is not open.
fn links(
    prs: &[String],
    states: &HashMap<String, String>,
    indent: &str,
    width: usize,
    p: &Palette,
) -> Vec<Line<'static>> {
    let said = |link: &String| match pr_state(states, link) {
        Some(
            state @ ("MERGED" | "CLOSED" | "APPROVED" | "DRAFT" | "FAILING" | "RUNNING"
            | "REVIEWED" | "IN_REVIEW"),
        ) => {
            format!("{link} {}", state_said(state).1)
        }
        _ => link.clone(),
    };
    let joined = format!(
        "{indent}{}",
        prs.iter().map(said).collect::<Vec<_>>().join("  ")
    );
    if joined.width() <= width {
        let mut spans = vec![Span::raw(indent.to_string())];
        for (at, link) in prs.iter().enumerate() {
            if at > 0 {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::styled(said(link), pr_style(states, link, p)));
        }
        return vec![Line::from(spans)];
    }
    prs.iter()
        .map(|link| {
            let line = fit_left(&format!("{indent}{}", said(link)), width);
            Line::styled(line, pr_style(states, link, p))
        })
        .collect()
}

/// A pull request's state, as Claude Code last saw it.
pub fn pr_state<'a>(states: &'a HashMap<String, String>, link: &str) -> Option<&'a str> {
    states.get(link.trim_end_matches('/')).map(String::as_str)
}

/// A pull request's state, as GitHub names it, with its mark: `✓ merged`, `✕ closed`,
/// `★ approved`, `✗ CI failing`, `↻ CI running`, `↩ reviewed`, `◐ in review`, `◌ draft`,
/// `● open`.
pub fn state_said(state: &str) -> (&'static str, &'static str) {
    match state {
        "MERGED" => ("✓", "merged"),
        "CLOSED" => ("✕", "closed"),
        "APPROVED" => ("★", "approved"),
        "FAILING" => ("✗", "CI failing"),
        "RUNNING" => ("↻", "CI running"),
        "REVIEWED" => ("↩", "reviewed"),
        "IN_REVIEW" => ("◐", "in review"),
        "DRAFT" => ("◌", "draft"),
        _ => ("●", "open"),
    }
}

/// A pull request's color, the first that holds: merged in purple, closed without merging faded,
/// reviewed for its author to answer in yellow, approved in green, its CI failing in red, its CI
/// running in yellow, in review in blue, a draft in grey, open as links are.
pub fn pr_style(states: &HashMap<String, String>, link: &str, p: &Palette) -> Style {
    state_style(pr_state(states, link), p)
}

fn state_style(state: Option<&str>, p: &Palette) -> Style {
    match state {
        Some("MERGED") => Style::new().fg(p.purple),
        Some("CLOSED" | "DRAFT") => p.muted(),
        Some("APPROVED") => Style::new().fg(p.green),
        Some("FAILING") => Style::new().fg(p.red),
        Some("REVIEWED" | "RUNNING") => Style::new().fg(p.yellow),
        Some("IN_REVIEW") => Style::new().fg(p.blue),
        _ => Style::new().fg(p.cyan),
    }
}

/// The review as the modal says it, in its color.
fn review_said(review: Option<&str>, p: &Palette) -> Span<'static> {
    match review {
        Some("APPROVED") => Span::styled("aprovado", Style::new().fg(p.green)),
        Some("CHANGES_REQUESTED") => Span::styled("mudanças pedidas", Style::new().fg(p.red)),
        Some(_) => Span::styled("revisão pendente", Style::new().fg(p.yellow)),
        None => Span::styled("sem revisão", p.muted()),
    }
}

/// `portal#4174`, of a pull request's link.
fn pr_name(link: &str) -> String {
    let path: Vec<&str> = link.trim_end_matches('/').rsplit('/').collect();
    format!("{}#{}", path.get(2).unwrap_or(&""), path[0])
}

/// The PRs as the PRs modal lists them: by number, the oldest first, #1, #5, #12.
pub fn oldest_first(links: &mut [String]) {
    links.sort_by_key(|link| {
        let number = link.trim_end_matches('/').rsplit('/').next();
        number.and_then(|number| number.parse::<u64>().ok())
    });
}

/// The PRs modal: a table, a line a PR (the state, the PR, the title, the checks, the review, the
/// size and who opened it, when), the one chosen in detail under it (the whole title, the branch
/// and its base, the checks that failed by name), and its keys as buttons. Where it is narrow,
/// who, the size, the review and the checks leave the table, in that order, before the title
/// gets shorter than 20.
fn draw_prs(frame: &mut Frame, view: &View, prs: &Prs) -> Vec<(Rect, Spot)> {
    let p = &view.palette;
    let screen = frame.area();
    // The border, a blank, the header, the rows, a blank, the rule, the detail, a blank, the keys.
    let chrome = 10;
    let height = (prs.links.len() as u16 + chrome).min(screen.height.saturating_sub(2));
    let width = screen
        .width
        .saturating_sub(6)
        .clamp(screen.width.min(40), 134);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let title = format!(" PRs {} · {} ", prs.of, prs.links.len());
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(p.accent))
        .title(Span::styled(title, Style::new().fg(p.accent).bold()))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(block, area);
    let mut spots = vec![(area, Spot::Prs)];
    if inner.height < chrome - 2 || inner.width < 30 {
        return spots;
    }
    let info = |link: &String| prs.known.and_then(|known| known.get(link));
    let names: Vec<String> = prs.links.iter().map(|link| pr_name(link)).collect();
    let name_width = names.iter().map(|name| name.width()).max().unwrap_or(0) + 2;
    let mut columns = vec![
        ("CHECKS", 13),
        ("REVISÃO", 18),
        ("TAMANHO", 13),
        ("QUEM", 14),
    ];
    let room = usize::from(inner.width).saturating_sub(2 + 15 + name_width);
    while room.saturating_sub(columns.iter().map(|(_, width)| width).sum()) < 20 {
        if columns.pop().is_none() {
            break;
        }
    }
    let title_width = room.saturating_sub(columns.iter().map(|(_, width)| width).sum());
    let cell = |text: &str, width: usize, style: Style| -> Vec<Span<'static>> {
        pad(
            vec![Span::styled(fit(text, width.saturating_sub(2)), style)],
            width,
        )
    };
    let mut head = vec![Span::raw("  ")];
    for (name, width) in [("ESTADO", 15), ("PR", name_width), ("TÍTULO", title_width)]
        .into_iter()
        .chain(columns.iter().copied())
    {
        head.extend(cell(name, width, p.muted().bold()));
    }
    let buf = frame.buffer_mut();
    buf.set_line(inner.x, inner.y + 1, &Line::from(head), inner.width);
    let rows = usize::from(inner.height - (chrome - 2));
    let first = prs.selected.saturating_sub(rows.saturating_sub(1));
    for (row, (at, link)) in prs
        .links
        .iter()
        .enumerate()
        .skip(first)
        .take(rows)
        .enumerate()
    {
        let y = inner.y + 2 + row as u16;
        let line = Rect::new(inner.x, y, inner.width, 1);
        if at == prs.selected {
            buf.set_style(line, Style::new().bg(p.selection));
            buf.set_string(inner.x, y, "▌", Style::new().fg(p.accent));
        }
        let pr = info(link);
        let state = pr.map_or_else(|| pr_state(&view.snap.prs, link), |pr| Some(pr.look()));
        let (mark, said) = state_said(state.unwrap_or("OPEN"));
        let mut spans = vec![Span::raw("  ")];
        spans.extend(cell(
            &format!("{mark} {said}"),
            15,
            state_style(state, p).bold(),
        ));
        spans.extend(cell(
            &names[at],
            name_width,
            Style::new().fg(p.title).bold(),
        ));
        match pr {
            None => spans.extend(cell("lendo no GitHub…", title_width, p.muted())),
            Some(pr) => {
                spans.extend(cell(&pr.title, title_width, Style::new()));
                for (column, width) in &columns {
                    spans.extend(pad(info_cell(column, pr, view.snap.now, p), *width));
                }
            }
        }
        buf.set_line(inner.x, y, &Line::from(spans), inner.width);
        spots.push((line, Spot::PrLine(at)));
    }
    // The one chosen, whole.
    let y = inner.y + 2 + rows as u16 + 1;
    buf.set_string(inner.x, y, "─".repeat(usize::from(inner.width)), p.muted());
    if let Some(link) = prs.links.get(prs.selected) {
        let x = inner.x + 2;
        let room = inner.width.saturating_sub(2);
        let mut first = vec![Span::styled(
            format!("{}  ", names[prs.selected]),
            Style::new().fg(p.title).bold(),
        )];
        let mut second = Vec::new();
        match info(link) {
            None => second.push(Span::styled("lendo no GitHub…", p.muted())),
            Some(pr) => {
                first.push(Span::styled(pr.title.clone(), Style::new().bold()));
                second.push(Span::styled(
                    format!("{} → {}", pr.head, pr.base),
                    p.muted(),
                ));
                if !pr.failing.is_empty() {
                    second.push(Span::styled(" · ", p.muted()));
                    let failed = format!("✗ {} falhou", pr.failing.join(", "));
                    second.push(Span::styled(failed, Style::new().fg(p.red)));
                }
                let when = pr
                    .updated
                    .map(|at| format!(" · atualizado há {}", age(view.snap.now, at)));
                let who = format!(" · @{}{}", pr.author, when.unwrap_or_default());
                second.push(Span::styled(who, p.muted()));
            }
        }
        let mut first = Line::from(first);
        truncate_line(&mut first, usize::from(room));
        let mut second = Line::from(second);
        truncate_line(&mut second, usize::from(room));
        buf.set_line(x, y + 1, &first, room);
        buf.set_line(x, y + 2, &second, room);
    }
    use ratatui::crossterm::event::KeyCode;
    let keys = [
        ("↑↓", "escolher", None),
        ("⏎", "abrir", Some(KeyCode::Enter)),
        ("t", "abrir todos", Some(KeyCode::Char('t'))),
        ("r", "atualizar", Some(KeyCode::Char('r'))),
        ("Esc", "fechar", Some(KeyCode::Esc)),
    ];
    let y = area.bottom() - 2;
    spots.extend(buttons(buf, inner, y, &keys, Spot::PrKey, p));
    spots
}

/// A modal's keys, as buttons, on the line `y`: the key in a cap and what it does, as the tabs'
/// modal says them, and where each one that does something is, for a click.
fn buttons(
    buf: &mut Buffer,
    inner: Rect,
    y: u16,
    keys: &[(&str, &str, Option<ratatui::crossterm::event::KeyCode>)],
    spot: fn(ratatui::crossterm::event::KeyCode) -> Spot,
    p: &Palette,
) -> Vec<(Rect, Spot)> {
    let cap = Style::new().fg(p.fg).bg(p.selection).bold();
    let mut spots = Vec::new();
    let mut x = inner.x;
    for (key, said, code) in keys {
        let from = x;
        let room = |x: u16| usize::from(inner.right().saturating_sub(x));
        x = buf.set_stringn(x, y, format!(" {key} "), room(x), cap).0;
        x = buf
            .set_stringn(x, y, format!(" {said}"), room(x), p.muted())
            .0;
        if let Some(code) = code {
            spots.push((Rect::new(from, y, x - from, 1), spot(*code)));
        }
        x += 3;
    }
    spots
}

/// The agents Ctrl+X killed, X, the last first: each one's name, how long ago it died, its
/// repository and its account, the one chosen with its folder and its model, and Enter, as a button too, which
/// brings it back.
fn draw_killed(frame: &mut Frame, view: &View, killed: &Killed) -> Vec<(Rect, Spot)> {
    let p = &view.palette;
    let screen = frame.area();
    // The border, a blank, the rows, a blank, the detail, a blank, the keys.
    let chrome = 7;
    let height = (killed.dead.len() as u16 + chrome).min(screen.height.saturating_sub(2));
    let width = screen
        .width
        .saturating_sub(6)
        .clamp(screen.width.min(40), 110);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let title = format!(" Mortos pelo Ctrl+X · {} ", killed.dead.len());
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(p.accent))
        .title(Span::styled(title, Style::new().fg(p.accent).bold()))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(block, area);
    let mut spots = vec![(area, Spot::Dead(None))];
    if inner.height < chrome - 2 || inner.width < 30 {
        return spots;
    }
    let cell = |text: &str, width: usize, style: Style| -> Vec<Span<'static>> {
        pad(
            vec![Span::styled(fit(text, width.saturating_sub(2)), style)],
            width,
        )
    };
    let name_width = (killed.dead.iter().map(|dead| dead.name.width()).max())
        .unwrap_or(0)
        .saturating_add(2)
        .min(usize::from(inner.width) / 2);
    let buf = frame.buffer_mut();
    let rows = usize::from(inner.height - (chrome - 2));
    let first = killed.selected.saturating_sub(rows.saturating_sub(1));
    for (row, (at, dead)) in killed
        .dead
        .iter()
        .enumerate()
        .skip(first)
        .take(rows)
        .enumerate()
    {
        let y = inner.y + 1 + row as u16;
        let line = Rect::new(inner.x, y, inner.width, 1);
        if at == killed.selected {
            buf.set_style(line, Style::new().bg(p.selection));
            buf.set_string(inner.x, y, "▌", Style::new().fg(p.accent));
        }
        let mut spans = vec![Span::raw("  ")];
        spans.extend(cell(
            &dead.name,
            name_width,
            Style::new().fg(p.title).bold(),
        ));
        let account = (view.accounts.iter().find(|account| account.dir == dead.dir)).map_or_else(
            || tilde(&dead.dir.to_string_lossy()),
            |account| match account.provider {
                crate::agy::Provider::Claude => format!("conta {}", account.label),
                crate::agy::Provider::Agy => account.label.clone(),
            },
        );
        spans.extend(cell(&ago(view.snap.now, dead.at), 9, p.muted()));
        spans.extend(cell(&fleet::repository(&dead.cwd).0, 18, Style::new()));
        spans.push(Span::styled(account, p.muted()));
        buf.set_line(inner.x, y, &Line::from(spans), inner.width);
        spots.push((line, Spot::Dead(Some(at))));
    }
    // The one chosen: where it comes back, and with what.
    if let Some(dead) = killed.dead.get(killed.selected) {
        let said: Vec<String> = [Some(tilde(&dead.cwd.to_string_lossy()))]
            .into_iter()
            .chain([dead.model.clone(), dead.effort.clone()])
            .flatten()
            .collect();
        let room = usize::from(inner.width.saturating_sub(2));
        let y = area.bottom() - 4;
        buf.set_stringn(
            inner.x + 2,
            y,
            fit(&said.join(" · "), room),
            room,
            p.muted(),
        );
    }
    use ratatui::crossterm::event::KeyCode;
    let keys = [
        ("↑↓", "escolher", None),
        ("⏎", "trazer de volta", Some(KeyCode::Enter)),
        ("Esc", "fechar", Some(KeyCode::Esc)),
    ];
    spots.extend(buttons(
        buf,
        inner,
        area.bottom() - 2,
        &keys,
        Spot::DeadKey,
        p,
    ));
    spots
}

/// A column of the PRs modal for one pull request: its checks, review, size or who and when.
fn info_cell(column: &str, pr: &crate::moves::Info, now: u64, p: &Palette) -> Vec<Span<'static>> {
    match column {
        "CHECKS" => {
            let (passed, failed, running) = pr.checks;
            ([
                (passed, "✓", p.green),
                (failed, "✗", p.red),
                (running, "⧗", p.yellow),
            ]
            .into_iter())
            .filter(|(n, ..)| *n > 0)
            .map(|(n, mark, color)| Span::styled(format!("{mark}{n} "), Style::new().fg(color)))
            .collect()
        }
        "REVISÃO" => vec![review_said(pr.review.as_deref(), p)],
        "TAMANHO" => vec![
            Span::styled(format!("+{}", pr.additions), Style::new().fg(p.green)),
            Span::raw(" "),
            Span::styled(format!("−{}", pr.deletions), Style::new().fg(p.red)),
        ],
        _ => {
            let when = pr.updated.map(|at| format!(" há {}", age(now, at)));
            vec![Span::styled(
                format!("@{}{}", pr.author, when.unwrap_or_default()),
                p.muted(),
            )]
        }
    }
}

/// The keys of the current view and what they do, then the last message. When they do not fit,
/// they say it shorter, and then the keys needed least leave; the message stays. A message too
/// long for a line of its own goes alone, wrapped between words in up to `most` lines, and so
/// does a question, which leaves no key to show: only `y` says yes.
/// Two keys said as one where they differ only in the arrow: `Shift+↑↓`; else `K/J`.
fn pair(up: &str, down: &str) -> String {
    match (up.strip_suffix('↑'), down.strip_suffix('↓')) {
        (Some(a), Some(b)) if a == b => format!("{a}↑↓"),
        _ => format!("{up}/{down}"),
    }
}

fn footer(view: &View, width: usize, most: u16, p: &Palette, split: bool) -> Vec<Line<'static>> {
    let yellow = Style::new().fg(p.yellow);
    if let Some(question) = &view.question {
        let most = usize::from(most);
        let asked = question.fit(width.saturating_sub(2), most);
        return paragraph_upto(&asked, "  ", width, most, yellow.bold());
    }
    // A new session is written where the footer was, the message under it.
    if let Some(lines) = fleet::draft(view, width, most) {
        return lines;
    }
    if let Some(message) = view.message
        && 2 + message.width() > width
    {
        return paragraph_upto(message, "  ", width, usize::from(most), yellow);
    }
    // Every other key goes to the agent, or to the tab's terminal: only the way back is deck's.
    let term = view.tab.terminal();
    let pane = if term { &view.term } else { &view.agent };
    if let Some(focused_pane) = pane.as_ref().filter(|pane| pane.focused) {
        let goes = match view.tab {
            Tab::Vitals => {
                " · as teclas vão para o vitals, que segue medindo quando você sai".into()
            }
            Tab::Term { name, .. } => {
                format!(" · as teclas vão para o {name}, que segue rodando quando você sai")
            }
            _ => format!(
                " · as teclas vão para o {}, e a sessão segue rodando quando você sai",
                focused_pane.provider.name()
            ),
        };
        let mut back = vec![Span::raw(" ")];
        back.extend(key_piece("Ctrl+Z", "volta ao deck", p));
        back.push(Span::raw(" "));
        let mut pieces: Vec<Piece> = vec![(KEEP, back), (1, vec![Span::styled(goes, p.muted())])];
        if let Some(message) = view.message {
            pieces.push((
                KEEP,
                vec![Span::raw("  "), Span::styled(message.to_string(), yellow)],
            ));
        }
        return vec![fit_pieces(pieces, width)];
    }
    let fleet = view.tab == Tab::Fleet;
    let session = view
        .picked
        .filter(|_| fleet)
        .and_then(|pick| fleet::find(view.accounts, &view.snap.sessions, pick));
    // The commands' own keys, and nothing of the selection: they are the list.
    if let Some(commands) = view.commands {
        let keys = [
            ("↑↓", "escolher"),
            ("Enter", "fazer"),
            ("Tab", "definir tecla"),
            ("Esc", "voltar"),
            ("digite", "filtrar"),
        ];
        let mut pieces: Vec<Piece> = keys
            .iter()
            .map(|&(key, action)| (KEEP, key_piece(key, action, p)))
            .collect();
        // The key of the other list, which opens it in this one's place, while no message
        // needs the room.
        let (other, said) = if commands.deck {
            (Action::Commands, "os da aba")
        } else {
            (Action::DeckCommands, "os do deck")
        };
        if let Some(key) = view
            .keys
            .label(other, view.tab)
            .filter(|_| view.message.is_none())
        {
            pieces.push((KEEP, key_piece(&key, said, p)));
        }
        // What the key just set did, beside the keys, while the list stays.
        if let Some(message) = view.message {
            pieces.push((KEEP, vec![Span::styled(message.to_string(), yellow)]));
        }
        return vec![margins(spread(
            pieces,
            Vec::new(),
            KEY_GAP,
            width.saturating_sub(2),
        ))];
    }
    // A command's key shows only when it has one in the tab.
    let bound = |action| view.keys.label(action, view.tab);
    let fixed = |key: &str, said, brief, rank| Some((key.to_string(), said, brief, rank));
    let entering = format!("entrar no {}", view.tab.name());
    let ranked = |action, said, brief, rank| bound(action).map(|key| (key, said, brief, rank));
    let command = |action, said, brief| ranked(action, said, brief, worth(action));
    // The key, what it does, the same said shorter, and its rank.
    let mut keys: Vec<(String, &str, &str, u8)> = if view.picker.is_some() {
        vec![
            fixed("↑↓", "provar", "provar", 4),
            fixed("Enter", "manter", "manter", 5),
            fixed("Esc", "voltar", "voltar", 6),
            fixed("digite", "filtrar", "filtrar", 3),
        ]
    } else if view.tab == Tab::Ttyd {
        match view.ttyd {
            Some(state) if state.on => vec![fixed("⏎", "desligar o ttyd", "desligar", 9)],
            Some(state) if !state.installed => Vec::new(),
            _ => vec![fixed("⏎", "ligar o ttyd", "ligar", 9)],
        }
    } else if term {
        // A terminal tab says its own keys over this line, as vitals its t.
        vec![fixed("⏎", &entering, "entrar", 9)]
    } else {
        // A group's line, or a section's: Enter folds it, or opens it, and renaming names it.
        let line = match view.picked {
            Some(&fleet::Pick::Group(top, at)) => {
                let list = if top {
                    &view.agents.groups
                } else {
                    &view.agents.sections
                };
                list.get(at).map(|(_, ids)| fleet::folded(view.agents, ids))
            }
            _ => None,
        };
        let (open, brief) = match (session, line) {
            (_, Some(true)) => ("abrir", "abrir"),
            (_, Some(false)) => ("recolher", "recolher"),
            (Some((acct, None)), _) => match acct.provider {
                crate::agy::Provider::Claude => ("claude agents da conta", "agents"),
                crate::agy::Provider::Agy => ("agy agentview", "agentview"),
            },
            _ => ("abrir aqui", "abrir"),
        };
        let order = match (bound(Action::MoveUp), bound(Action::MoveDown)) {
            (Some(up), Some(down)) => Some(pair(&up, &down)),
            (up, down) => up.or(down),
        };
        let resume = session
            .and_then(|(_, session)| session)
            .is_some_and(|session| {
                session.limited.is_some()
                    || (session.activity == Activity::Gone && session.background)
            });
        let agent = session.and_then(|(_, session)| session);
        vec![
            fixed("⏎", open, brief, 9),
            if view.agents.kept.is_some() {
                ranked(Action::New, "pedido guardado", "guardado", 8)
            } else {
                ranked(Action::New, "nova sessão", "nova", 8)
            },
            order.map(|key| (key, "ordenar", "ordenar", worth(Action::MoveUp))),
            resume
                .then(|| command(Action::Resume, "retomar", "retomar"))
                .flatten(),
            agent
                .filter(|agent| !agent.prs.is_empty())
                .and_then(|_| command(Action::Pr, "abrir PR", "PR")),
            agent
                .filter(|agent| agent.background)
                .and_then(|_| command(Action::Rename, "renomear", "renomear")),
            line.and_then(|_| command(Action::Rename, "renomear", "renomear")),
            agent.and_then(|_| command(Action::Group, "grupo", "grupo")),
            command(Action::Columns, "colunas", "colunas"),
            command(Action::Details, "detalhes", "detalhes"),
            command(Action::Theme, "tema", "tema"),
            command(Action::Refresh, "atualizar", "atualizar"),
        ]
    }
    .into_iter()
    .flatten()
    .collect();
    let lists = view.picker.is_none() && view.commands.is_none();
    // The agent opened before, behind the list.
    if lists && view.agent.is_some() {
        let at = keys
            .iter()
            .position(|(key, ..)| key == "⏎")
            .map_or(0, |at| at + 1);
        keys.insert(at, ("Tab".into(), "volta ao agente", "aberto", 9));
    }
    if session
        .and_then(|(_, session)| session)
        .is_some_and(|agent| lists && agent.killable())
    {
        keys.extend(command(Action::Stop, "matar sessão", "matar"));
    }
    // The split shows the details always, and keeps to Enter and the ways back: the rest is in
    // the search and in the commands, as in Obsidian.
    if split && lists {
        keys.retain(|(key, ..)| {
            matches!(key.as_str(), "←→" | "⏎" | "Tab" | "Esc") || key.ends_with("/Esc")
        });
    }
    keep_worthiest(&mut keys);
    // deck's own keys, on the right: the list alone or with the agent's Claude Code beside it; the
    // search, the commands and the help. Moving, leaving and the tabs' keys work without the
    // footer saying so; the help has them.
    let own: Vec<(String, &str, &str, u8)> = [
        (Action::Claude, "claude", "claude", 3, !term),
        (Action::Search, "buscar", "buscar", 7, true),
        (Action::Commands, "comandos", "comandos", KEEP, true),
        (Action::DeckCommands, "deck", "deck", 2, true),
        (Action::Help, "ajuda", "ajuda", 2, true),
    ]
    .into_iter()
    .filter(|&(.., shows)| lists && shows)
    .filter_map(|(action, said, brief, rank, _)| bound(action).map(|key| (key, said, brief, rank)))
    .collect();
    if width < PORTRAIT && most >= 4 {
        // On a phone the selection's keys come first: the search and the help, which Ctrl+P
        // lists, leave before any of them, and then the keys of the lowest rank, rank after rank.
        let mut groups: Vec<Piece> = keys
            .iter()
            .map(|(key, _, brief, rank)| (rank.saturating_add(1), key_piece(key, brief, p)))
            .chain(own.iter().map(|&(ref key, _, brief, rank)| {
                (
                    if rank >= ALWAYS { rank } else { 0 },
                    key_piece(key, brief, p),
                )
            }))
            .collect();
        loop {
            let shown = groups.iter().map(|(_, group)| group.clone()).collect();
            let mut rows = flow(vec![Span::raw(" ")], shown, Span::raw(KEY_GAP), " ", width);
            if let Some(message) = view.message {
                rows.extend(paragraph_upto(message, " ", width, 2, yellow));
            }
            if rows.len() <= usize::from(most) {
                return rows;
            }
            let lowest = groups.iter().map(|(rank, _)| *rank).min();
            if lowest == groups.iter().map(|(rank, _)| *rank).max() {
                break;
            }
            groups.retain(|(rank, _)| Some(*rank) != lowest);
        }
    }
    let pieces = |short: bool| -> (Vec<Piece>, Vec<Piece>) {
        let mut left: Vec<Piece> = Vec::new();
        left.extend(keys.iter().map(|&(ref key, action, brief, rank)| {
            (rank, key_piece(key, if short { brief } else { action }, p))
        }));
        if let Some(message) = view.message {
            left.push((KEEP, vec![Span::styled(message.to_string(), yellow)]));
        }
        let right = own
            .iter()
            .map(|&(ref key, said, brief, rank)| {
                (rank, key_piece(key, if short { brief } else { said }, p))
            })
            .collect();
        (left, right)
    };
    // A column of margin on each side; the keys say it shorter where all do not fit.
    let room = width.saturating_sub(2);
    let (left, right) = pieces(false);
    if pieces_width(&left, KEY_GAP) + KEY_GAP.width() + pieces_width(&right, KEY_GAP) <= room {
        return vec![margins(spread(left, right, KEY_GAP, room))];
    }
    let (left, right) = pieces(true);
    vec![margins(spread(left, right, KEY_GAP, room))]
}

/// How many of the selection's keys the footer shows at most, however wide: the rest are in Ctrl+P
/// and in ?.
const FOOTER_KEYS: usize = 6;

/// How much a command is worth a place in the footer: what the selection is used for most, the
/// most, and what is done once in a while, as the theme, the least. The footer keeps the
/// FOOTER_KEYS worth the most, and where it is narrow the least leave first. Opening the selection
/// (⏎, 9) and the ways back (8) are worth theirs where they are listed, and so is a new session.
fn worth(action: Action) -> u8 {
    use Action::*;
    match action {
        Resume => 8,
        Pr | Stop => 7,
        Prs => 5,
        Details | Rename => 4,
        Columns | Refresh => 2,
        Theme => 1,
        _ => 3,
    }
}

/// The FOOTER_KEYS keys worth the most, in their order; between keys worth the same, the first.
fn keep_worthiest(keys: &mut Vec<(String, &str, &str, u8)>) {
    let mut ranks: Vec<u8> = keys.iter().map(|&(.., rank)| rank).collect();
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    let Some(&least) = ranks.get(FOOTER_KEYS - 1) else {
        return;
    };
    let mut ties = FOOTER_KEYS - ranks.iter().filter(|&&rank| rank > least).count();
    keys.retain(|&(.., rank)| {
        let tie = rank == least && ties > 0;
        ties -= usize::from(tie);
        rank > least || tie
    });
}

/// `line` with a column of margin on each side.
fn margins(mut line: Line<'static>) -> Line<'static> {
    line.spans.insert(0, Span::raw(" "));
    line.spans.push(Span::raw(" "));
    line
}

/// The commands of the selection, or deck's, as Obsidian's palette: what each does, and on the
/// right the key that does the same, narrowed as you type.
fn draw_commands(frame: &mut Frame, commands: &Commands, p: &Palette) -> Vec<(Rect, Spot)> {
    let screen = frame.area();
    let rows = lines(commands.matches.len().max(1)) + 3;
    let (width, height) = (
        64.min(screen.width),
        rows.min(screen.height.saturating_sub(2)),
    );
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height.saturating_sub(height)) / 3,
        width,
        height,
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(if commands.deck {
            " Comandos do deck "
        } else {
            " Comandos da aba "
        })
        .border_style(Style::new().fg(p.accent));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(block, area);
    if inner.is_empty() {
        return Vec::new();
    }
    draw_prompt(frame, &commands.query, inner);
    let list = Rect {
        y: inner.y + 1,
        height: inner.height - 1,
        ..inner
    };
    if list.is_empty() {
        return Vec::new();
    }
    if commands.matches.is_empty() {
        frame.render_widget(
            Line::styled(" nenhum comando com essas palavras", p.muted()),
            Rect { height: 1, ..list },
        );
        return Vec::new();
    }
    let width = usize::from(list.width);
    let visible = usize::from(list.height);
    let first = commands.selected.saturating_sub(visible - 1);
    let mut spots = Vec::new();
    for (row, (position, &index)) in commands
        .matches
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let command = &commands.list[index];
        // The line whose key Tab asked for says so where its key goes.
        let asking = commands.binding && position == commands.selected;
        let hint = if asking {
            " aperte a tecla ".to_string()
        } else if command.hint.is_empty() {
            String::new()
        } else {
            format!(" {} ", command.hint)
        };
        let label = fit(
            &format!(" {}", command.label),
            width.saturating_sub(hint.width()),
        );
        let hint_style = if asking {
            Style::new().fg(p.bg).bg(p.yellow).bold()
        } else {
            Style::new().fg(p.accent).bold()
        };
        let mut line = Line::from(vec![Span::raw(label), Span::styled(hint, hint_style)]);
        if position == commands.selected {
            line = line.style(Style::new().bg(p.selection)).bold();
        }
        let at = Rect {
            y: list.y + row as u16,
            height: 1,
            ..list
        };
        frame.render_widget(line, at);
        spots.push((at, Spot::Command(position)));
    }
    spots
}

/// The themes, each with a strip of its colors: background, working, idle, waiting and accent.
fn draw_picker(frame: &mut Frame, picker: &Picker, truecolor: bool, p: &Palette) {
    let screen = frame.area();
    let (width, height) = (40.min(screen.width), 22.min(screen.height));
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(" Temas ")
        .border_style(Style::new().fg(p.accent));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, p.base());
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    draw_prompt(frame, &picker.query, inner);

    let list = Rect {
        y: inner.y + 1,
        height: inner.height - 1,
        ..inner
    };
    if list.is_empty() {
        return;
    }
    if picker.matches.is_empty() {
        frame.render_widget(
            Line::styled("nenhum tema com esse nome", p.muted()),
            Rect { height: 1, ..list },
        );
        return;
    }
    let visible = usize::from(list.height);
    let first = picker.selected.saturating_sub(visible - 1);
    for (row, (position, &index)) in picker
        .matches
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let theme = crate::theme::palette(&THEMES[index], truecolor);
        let mut spans = vec![Span::raw(" ")];
        for color in [
            theme.bg,
            theme.green,
            theme.yellow,
            theme.purple,
            theme.accent,
        ] {
            spans.push(Span::styled("█", Style::new().fg(color)));
        }
        spans.push(Span::raw(" "));
        let name = Span::raw(format!(" {} ", THEMES[index].name));
        spans.push(if position == picker.selected {
            name.reversed().bold()
        } else {
            name
        });
        frame.render_widget(
            Line::from(spans),
            Rect {
                y: list.y + row as u16,
                height: 1,
                ..list
            },
        );
    }
}

/// What is typed in a list, on the first line of `inner`, with the cursor after it; the start of
/// it leaves when it does not fit.
fn draw_prompt(frame: &mut Frame, query: &str, inner: Rect) {
    let prompt = "› ";
    let room = usize::from(inner.width).saturating_sub(prompt.width() + 1);
    let mut shown = query;
    while shown.width() > room {
        let mut chars = shown.chars();
        chars.next();
        shown = chars.as_str();
    }
    frame.render_widget(
        Line::from(vec![Span::raw(prompt).bold(), Span::raw(shown)]),
        Rect { height: 1, ..inner },
    );
    let cursor = inner.x + (prompt.width() + shown.width()) as u16;
    frame.set_cursor_position((cursor.min(inner.right().saturating_sub(1)), inner.y));
}

fn panel(title: String, p: &Palette) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .title(Span::styled(title, Style::new().fg(p.title)))
        .border_style(p.muted())
}

pub fn icon(activity: Activity, spin: &str) -> &str {
    match activity {
        Activity::Waiting => "◆",
        Activity::Working => spin,
        Activity::LongShell | Activity::Shell => "◷",
        Activity::Idle => "●",
        Activity::Gone => "✗",
    }
}

fn label(activity: Activity) -> &'static str {
    match activity {
        Activity::Waiting => "esperando você",
        Activity::Working => "trabalhando",
        Activity::LongShell => "shell há mais de 30 min",
        Activity::Shell => "shell rodando",
        Activity::Idle => "ocioso",
        Activity::Gone => "encerrado",
    }
}

fn color(activity: Activity, p: &Palette) -> Style {
    match activity {
        Activity::Waiting => Style::new().fg(p.purple),
        Activity::Working => Style::new().fg(p.green),
        Activity::LongShell => Style::new().fg(p.red),
        Activity::Shell => Style::new().fg(p.blue),
        Activity::Idle => Style::new().fg(p.yellow),
        Activity::Gone => p.muted(),
    }
}

/// `agora`, `há 12m`: an age to read in a sentence.
fn ago(now: u64, at: u64) -> String {
    match age(now, at) {
        now if now == "agora" => now,
        age => format!("há {age}"),
    }
}

/// `agora`, `12m`, `3h`, `2d`.
pub fn age(now: u64, at: u64) -> String {
    match now.saturating_sub(at) {
        seconds if seconds < 60 => "agora".into(),
        seconds if seconds < 3600 => format!("{}m", seconds / 60),
        seconds if seconds < 86_400 => format!("{}h", seconds / 3600),
        seconds => format!("{}d", seconds / 86_400),
    }
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

/// A path under $HOME (or %USERPROFILE% on Windows), written from `~`.
pub fn tilde(path: &str) -> String {
    let clean = path.strip_prefix(r"\\?\").unwrap_or(path);
    match crate::agy::home_dir() {
        Some(home) => {
            let home = home.to_string_lossy();
            let home = home.strip_prefix(r"\\?\").unwrap_or(&home);
            if home.is_empty() {
                return clean.to_string();
            }
            if let Some(rest) = clean.strip_prefix(home) {
                format!("~{rest}")
            } else if cfg!(windows)
                && clean.len() >= home.len()
                && clean.is_char_boundary(home.len())
                && clean[..home.len()].eq_ignore_ascii_case(home)
            {
                format!("~{}", &clean[home.len()..])
            } else {
                clean.to_string()
            }
        }
        None => clean.to_string(),
    }
}

fn spans_width<'a, 'b: 'a>(spans: impl IntoIterator<Item = &'a Span<'b>>) -> usize {
    spans.into_iter().map(Span::width).sum()
}

/// The pieces that fit in `width`, in their order: the pieces of the lowest rank leave together,
/// rank after rank, and what still does not fit is cut with `…`.
fn fit_pieces(mut pieces: Vec<Piece>, width: usize) -> Line<'static> {
    while spans_width(pieces.iter().flat_map(|(_, spans)| spans)) > width {
        let lowest = pieces.iter().map(|(rank, _)| *rank).min();
        if lowest == pieces.iter().map(|(rank, _)| *rank).max() {
            break;
        }
        pieces.retain(|(rank, _)| Some(*rank) != lowest);
    }
    let mut line = Line::from(
        pieces
            .into_iter()
            .flat_map(|(_, spans)| spans)
            .collect::<Vec<_>>(),
    );
    truncate_line(&mut line, width);
    line
}

/// How wide `pieces` are with `gap` between each two.
fn pieces_width(pieces: &[Piece], gap: &str) -> usize {
    spans_width(pieces.iter().flat_map(|(_, spans)| spans))
        + pieces.len().saturating_sub(1) * gap.width()
}

/// `left` and `right` on a line `width` wide, `gap` between the pieces of each, `right` against its
/// end: the pieces of the lowest rank leave one at a time, the last first, from either side, and
/// what still does not fit is cut with `…`.
fn spread(mut left: Vec<Piece>, mut right: Vec<Piece>, gap: &str, width: usize) -> Line<'static> {
    // A gap between the two sides too, when both have pieces.
    let between = |left: &[Piece], right: &[Piece]| {
        if left.is_empty() || right.is_empty() {
            0
        } else {
            gap.width()
        }
    };
    let used = |left: &[Piece], right: &[Piece]| {
        pieces_width(left, gap) + between(left, right) + pieces_width(right, gap)
    };
    while used(&left, &right) > width {
        let ranks: Vec<u8> = left.iter().chain(&right).map(|(rank, _)| *rank).collect();
        let lowest = ranks.iter().min().copied();
        if lowest == ranks.iter().max().copied() {
            break;
        }
        let last = |pieces: &[Piece]| pieces.iter().rposition(|(rank, _)| Some(*rank) == lowest);
        match (last(&left), last(&right)) {
            (_, Some(at)) => right.remove(at),
            (Some(at), None) => left.remove(at),
            (None, None) => break,
        };
    }
    let fill = width.saturating_sub(used(&left, &right)) + between(&left, &right);
    let join = |pieces: Vec<Piece>| {
        let mut spans = Vec::new();
        for (at, (_, piece)) in pieces.into_iter().enumerate() {
            if at > 0 {
                spans.push(Span::raw(gap.to_string()));
            }
            spans.extend(piece);
        }
        spans
    };
    let mut spans = join(left);
    spans.push(Span::raw(" ".repeat(fill)));
    spans.extend(join(right));
    let mut line = Line::from(spans);
    truncate_line(&mut line, width);
    line
}

/// A key of the footer on a cap, and what it does after it.
fn key_piece(key: &str, said: &str, p: &Palette) -> Vec<Span<'static>> {
    vec![
        Span::styled(
            format!(" {key} "),
            Style::new().fg(p.fg).bg(p.selection).bold(),
        ),
        Span::styled(format!(" {said}"), p.muted()),
    ]
}

/// Between two keys of the footer.
const KEY_GAP: &str = "  ";
/// A key the footer keeps while there is room for it beside Ctrl+P.
const ALWAYS: u8 = KEEP - 1;

/// Groups of spans laid out on as many lines as `width` asks, a group never split between two:
/// `lead` opens the first line, `indent` the others, and `gap` goes between groups on a line.
fn flow(
    lead: Vec<Span<'static>>,
    groups: Vec<Vec<Span<'static>>>,
    gap: Span<'static>,
    indent: &str,
    width: usize,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut line = lead;
    let mut empty = true;
    for group in groups {
        if !empty && spans_width(&line) + gap.width() + spans_width(&group) > width {
            lines.push(Line::from(std::mem::replace(
                &mut line,
                vec![Span::raw(indent.to_string())],
            )));
            empty = true;
        }
        if !empty {
            line.push(gap.clone());
        }
        line.extend(group);
        empty = false;
    }
    lines.push(Line::from(line));
    for line in &mut lines {
        truncate_line(line, width);
    }
    lines
}

/// `text` wrapped to `width`, every line after `indent`.
fn paragraph(text: &str, indent: &str, width: usize, style: Style) -> Vec<Line<'static>> {
    wrap(text, width.saturating_sub(indent.width()))
        .into_iter()
        .map(|line| Line::styled(format!("{indent}{line}"), style))
        .collect()
}

/// `paragraph` in at most `most` lines: when the text goes on, the last one ends in `…` after the
/// words that fit.
fn paragraph_upto(
    text: &str,
    indent: &str,
    width: usize,
    most: usize,
    style: Style,
) -> Vec<Line<'static>> {
    let room = width.saturating_sub(indent.width());
    let mut lines = wrap(text, room);
    if lines.len() > most {
        let rest = lines.split_off(most.saturating_sub(1)).join(" ");
        lines.push(fit_words(&rest, room));
    }
    lines
        .into_iter()
        .map(|line| Line::styled(format!("{indent}{line}"), style))
        .collect()
}

/// Lines of at most `width` columns, broken between words, and inside a word only when it alone
/// is wider than that.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if line.is_empty() || line.width() + 1 + word.width() > width {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            let mut rest = word;
            while rest.width() > width {
                let mut cut = 0;
                let mut used = 0;
                for (at, c) in rest.char_indices() {
                    let w = c.width().unwrap_or(0);
                    if used + w > width && cut > 0 {
                        break;
                    }
                    used += w;
                    cut = at + c.len_utf8();
                }
                lines.push(rest[..cut].to_string());
                rest = &rest[cut..];
            }
            line.push_str(rest);
        } else {
            line.push(' ');
            line.push_str(word);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Pads or cuts to exactly `width` columns, with `…` where it cuts.
fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return format!("{text}{}", " ".repeat(width - text.width()));
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    format!("{out}{}", " ".repeat(width.saturating_sub(used + 1)))
}

fn fit_left(text: &str, width: usize) -> String {
    fit(text, width).trim_end().to_string()
}

/// `text` in at most `width` columns: whole when it fits, else the words that fit with a `…` after
/// them, and cut inside the first word only when not even it fits.
fn fit_words(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut kept = String::new();
    for word in text.split_whitespace() {
        let more = if kept.is_empty() { 0 } else { 1 };
        if kept.width() + more + word.width() + 1 > width {
            break;
        }
        if more > 0 {
            kept.push(' ');
        }
        kept.push_str(word);
    }
    if kept.is_empty() {
        return fit_left(text, width);
    }
    format!("{kept}…")
}

fn truncate_line(line: &mut Line<'static>, width: usize) {
    let mut used = 0;
    let mut spans = Vec::new();
    for span in line.spans.drain(..) {
        let w = span.content.width();
        if used + w <= width {
            used += w;
            spans.push(span);
        } else {
            let rest = width.saturating_sub(used);
            if rest > 0 {
                spans.push(Span::styled(fit_left(&span.content, rest), span.style));
            }
            break;
        }
    }
    line.spans = spans;
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    use super::*;

    const NOW: u64 = 1_790_000_000;

    fn palette() -> Palette {
        crate::theme::palette(&THEMES[0], false)
    }

    fn text(line: &Line) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    /// `text` with every run of spaces as one: a key on its cap reads `a arquivar`.
    fn words(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The sessions of `fleet()`, for the tests that need only a screen with something on it.
    fn demo() -> Snapshot {
        fleet().1
    }

    /// The keys deck comes with, as a user without keybindings.json has them: the pictures'.
    fn own() -> &'static Keys {
        static OWN: std::sync::OnceLock<Keys> = std::sync::OnceLock::new();
        OWN.get_or_init(Keys::default)
    }

    /// The demo as a user without keybindings.json sees it.
    fn pictured(snap: &Snapshot) -> View<'_> {
        View {
            keys: own(),
            ..view(snap)
        }
    }

    /// deck's keys, as it comes: the ones these footers were written for.
    fn former() -> &'static Keys {
        own()
    }

    /// Three accounts on a working day, as in the README: the first with the billing sessions, the
    /// second near its five-hour limit, the third with a session that waits for you and one stopped
    /// days ago.
    pub(crate) fn fleet() -> (Vec<crate::fleet::Account>, Snapshot) {
        use crate::fleet::{Account, Usage, Window};
        let dir = |label: &str| match label {
            "1" => PathBuf::from("/home/ana/.claude"),
            n => PathBuf::from(format!("/home/ana/.claude-{n}")),
        };
        let window = |used, hours: u64| {
            Some(Window {
                used,
                resets_at: Some(NOW + hours * 3600 + 780),
            })
        };
        let account = |label: &str, email: &str, org: &str, plan: &str, (five, week)| Account {
            provider: crate::agy::Provider::Claude,
            label: label.into(),
            dir: dir(label),
            default: label == "1",
            read: true,
            email: Some(email.into()),
            org: Some(org.into()),
            plan: Some(plan.into()),
            usage: Some(Usage {
                session: window(five, 2),
                week: window(week, 77),
                as_of: NOW - 30,
            }),
            // A reading every 15 minutes of the week while deck was open, ten hours a day: the
            // five hours climbing in each window to where they are now, and the week since it
            // turned, 91 hours ago, after the last one ended at 70%.
            history: (0..7 * 96_u64)
                .rev()
                .map(|back| back * 900 + 30)
                .filter(|ago| ago / 3600 % 24 < 10)
                .map(|ago| {
                    let hours = ago as f64 / 3600.0;
                    // The window that turns in two hours began three hours ago.
                    let into = (3.0 - hours).rem_euclid(5.0);
                    let past = if hours < 91.0 {
                        week * (91.0 - hours) / 91.0
                    } else {
                        70.0 * (259.0 - hours) / 168.0
                    };
                    Usage {
                        session: window((five * into / 3.0).min(100.0), 2),
                        week: window(past, 77),
                        as_of: NOW - ago,
                    }
                })
                .collect(),
            refused: None,
        };
        let accounts = vec![
            account("1", "ana@acme.dev", "Acme", "Max 5x", (18.0, 38.0)),
            account("2", "ana@acme.ai", "Acme AI", "Team 5x", (94.0, 29.0)),
            account("3", "ana@acme.io", "Acme IO", "Team", (41.0, 63.0)),
        ];
        let code = "/home/ana/code";
        let session =
            |label: &str, id: &str, name: &str, cwd: String, activity, minutes: u64, what: &str| {
                let mut agent = Agent::made_up(id, name, activity);
                agent.claude_dir = dir(label);
                agent.cwd = PathBuf::from(cwd);
                agent.updated = NOW - minutes * 60;
                agent.started = NOW - minutes * 60 - 600;
                agent.model = Some(
                    if label == "2" {
                        "claude-sonnet-5-5"
                    } else {
                        "claude-opus-5-5"
                    }
                    .into(),
                );
                agent.effort = Some(
                    match label {
                        "1" => "xhigh",
                        "2" => "medium",
                        _ => "high",
                    }
                    .into(),
                );
                agent.tokens = Some(minutes.min(300) * 900 + 31_000);
                if id == "a1b2c3d4" {
                    agent.subagents = 12_400;
                }
                if id == "49fb7a5e" {
                    agent.prs = vec![
                        "https://github.com/acme/portal/pull/4171".into(),
                        "https://github.com/acme/portal/pull/4174".into(),
                    ];
                }
                let what = (!what.is_empty()).then(|| what.to_string());
                if activity == Activity::Waiting {
                    agent.needs = what;
                } else {
                    agent.detail = what;
                }
                agent
            };
        let worktree = |name| format!("{code}/billing/.claude/worktrees/{name}");
        let mut snap = Snapshot {
            now: NOW,
            ..Snapshot::default()
        };
        snap.prs.insert(
            "https://github.com/acme/portal/pull/4171".into(),
            "MERGED".into(),
        );
        snap.prs.insert(
            "https://github.com/acme/portal/pull/4174".into(),
            "MERGED".into(),
        );
        snap.sessions = vec![
            session(
                "1",
                "a1b2c3d4",
                "boleto vencido",
                worktree("boleto-vencido"),
                Activity::Waiting,
                5,
                "aprovar o push da branch com a correção",
            ),
            session(
                "1",
                "e5f6a7b8",
                "conciliação bancária",
                worktree("conciliacao"),
                Activity::Working,
                0,
                "rodando os testes de integração",
            ),
            session(
                "1",
                "5f169b81",
                "relatório noturno",
                format!("{code}/billing"),
                Activity::Idle,
                5,
                "relatório de ontem pronto em reports/2026-10-14.md",
            ),
            session(
                "2",
                "7f72630a",
                "auto-reviewer",
                format!("{code}/agents"),
                Activity::Working,
                1,
                "lendo as regras de atribuição de revisores",
            ),
            session(
                "3",
                "767fce90",
                "Redesign Agendamento",
                format!("{code}/portal"),
                Activity::Waiting,
                3,
                "Posso apagar o componente antigo de calendário?",
            ),
            session(
                "3",
                "49fb7a5e",
                "BI Perf",
                format!("{code}/portal"),
                Activity::Idle,
                240,
                "As 4 views materializadas caíram de 9 s para 300 ms",
            ),
            session(
                "3",
                "0bc17c92",
                "Migração do Postgres",
                format!("{code}/portal"),
                Activity::Gone,
                4000,
                "",
            ),
            session(
                "1",
                "c3d4e5f6",
                "fix boleto duplicado",
                format!("{code}/billing"),
                Activity::Shell,
                9,
                "PR #4182 aberto; esperando o CI",
            ),
        ];
        (accounts, snap)
    }

    /// The fleet's tab of `fleet()`, with `pick` chosen.
    fn fleet_view<'a>(
        snap: &'a Snapshot,
        accounts: &'a [crate::fleet::Account],
        pick: Option<&'a fleet::Pick>,
    ) -> View<'a> {
        let mut shown = view(snap);
        (shown.accounts, shown.picked) = (accounts, pick);
        shown
    }

    /// The agents tab as deck opens: no filter, the columns as it comes.
    static NO_AGENTS: std::sync::LazyLock<fleet::Agents> =
        std::sync::LazyLock::new(fleet::Agents::default);

    /// The fleet with what the leme app opens, two jobs and a conversation, one job waiting for
    /// you, and a session of yours on leme's code.
    fn with_leme(snap: &mut Snapshot) {
        let code = PathBuf::from("/home/ana/code/portal");
        let data = crate::scan::leme_data().unwrap().join("cerebro");
        for (id, name, cwd, activity, said) in [
            (
                "1e000001",
                "leme · Conferir a nota recusada",
                &code,
                Activity::Waiting,
                "Posso reenviar a nota?",
            ),
            (
                "1e000002",
                "leme · Conciliar o extrato",
                &code,
                Activity::Working,
                "lendo o extrato de outubro",
            ),
            (
                "1e000003",
                "cerebro-b0",
                &data,
                Activity::Idle,
                "caixa de entrada em dia",
            ),
            (
                "1e000004",
                "leme: botão de voltar",
                &code,
                Activity::Idle,
                "o botão volta para a lista",
            ),
        ] {
            let mut agent = Agent::made_up(id, name, activity);
            (agent.cwd, agent.updated) = (cwd.clone(), NOW - 120);
            if activity == Activity::Waiting {
                agent.needs = Some(said.into());
            } else {
                agent.detail = Some(said.into());
            }
            snap.sessions.push(agent);
        }
    }

    #[test]
    fn the_leme_sessions_hide_from_the_start_and_say_how_many() {
        let (accounts, mut snap) = fleet();
        let shown = |snap: &Snapshot, agents: &fleet::Agents| {
            let view = View {
                keys: own(),
                ..agents_view(snap, &accounts, agents, None)
            };
            screen(&view, (140, 40))
        };
        let mut agents = fleet::Agents::default();
        // Without them, nothing of the leme's is on the screen.
        let without = shown(&snap, &agents);
        assert!(!without.contains("do leme"), "{without}");
        with_leme(&mut snap);
        // The top line and the card count who waits without the hidden one, and the line under
        // the list does not count them as filtered out.
        let text = shown(&snap, &agents);
        assert!(text.contains("L  esconder 3 do leme"), "{text}");
        assert!(text.contains("leme: botão de voltar"), "{text}");
        for hidden in ["leme · ", "cerebro", "fora dos filtros"] {
            assert!(!text.contains(hidden), "{hidden}: {text}");
        }
        let top = |text: &str| text.lines().next().unwrap().to_string();
        assert_eq!(top(&text), top(&without), "{text}");
        // A search finds one, and it still counts for nothing.
        agents.query = "nota recusada".into();
        let found = shown(&snap, &agents);
        assert!(found.contains("leme · Conferir a nota recusada"), "{found}");
        // The other hidden ones are not among the filtered out: all but the one found are yours.
        let yours = format!("{} sessões fora dos filtros", snap.sessions.len() - 3);
        assert!(found.contains(&yours), "{yours}: {found}");
        assert_eq!(top(&found), top(&without), "{found}");
        // Shown, they are sessions as any other.
        agents.query.clear();
        agents.hide_leme = false;
        let all = shown(&snap, &agents);
        assert!(all.contains("leme · Conciliar o extrato"), "{all}");
        assert!(all.contains("cerebro-b0"), "{all}");
        assert_ne!(top(&all), top(&without), "{all}");
        // Alone on the machine, hidden: the list does not say there is no session open.
        snap.sessions
            .retain(|session| session.name.starts_with("leme · "));
        let alone = shown(&snap, &fleet::Agents::default());
        assert!(alone.contains("Só há sessões do leme"), "{alone}");
    }

    /// The top line of the pictures: deck's own tabs.
    const PICTURED: [Tab; 2] = [Tab::Fleet, Tab::Vitals];

    /// The agents tab without the details panel, as deck first opens.
    fn view(snap: &Snapshot) -> View<'_> {
        View {
            renaming: None,
            tab: Tab::Fleet,
            snap,
            accounts: &[],
            picked: None,
            agents: &NO_AGENTS,
            notices: &[],
            message: None,
            tick: 0,
            palette: palette(),
            truecolor: true,
            picker: None,
            details: false,
            commands: None,
            question: None,
            menu: None,
            agent: None,
            vitals: true,
            tabs: &PICTURED,
            tabs_menu: None,
            prs: None,
            killed: None,
            all: &[],
            running: Vec::new(),
            glimpse: None,
            term: None,
            offer: None,
            ttyd: None,
            // Today's layout at every size: the split has tests of its own.
            claude: false,
            help: false,
            keys: former(),
        }
    }

    fn render(view: &View, (width, height): (u16, u16)) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, view)).unwrap();
        terminal.backend().buffer().clone()
    }

    fn screen(view: &View, size: (u16, u16)) -> String {
        cerne::snapshot::text(&render(view, size))
    }

    /// The agents tab of `fleet()` with its state as `agents` says.
    fn agents_view<'a>(
        snap: &'a Snapshot,
        accounts: &'a [crate::fleet::Account],
        agents: &'a fleet::Agents,
        pick: Option<&'a fleet::Pick>,
    ) -> View<'a> {
        let mut shown = fleet_view(snap, accounts, pick);
        shown.agents = agents;
        shown
    }

    #[test]
    fn the_tabs_file_orders_deck_s_tabs_names_yours_and_turns_some_off() {
        let tabs = parse_tabs(
            "  htop \n\n-agents\npods: watch -n 5 kubectl get pods\n/usr/bin/btop --utf-force\n\
             vitals: outro\npods: de novo\nagents\n- logs: tail -f log/x.log\n-semana\n- boards\n",
        );
        let names: Vec<(&str, bool)> = tabs.iter().map(|(tab, on)| (tab.name(), *on)).collect();
        // Yours where the file puts them, a - before the ones off, deck's it leaves out at the end
        // and on but ttyd, a beta, each name once; the tabs that left deck, as semana and boards,
        // nowhere.
        assert_eq!(
            names,
            [
                ("htop", true),
                ("agents", false),
                ("pods", true),
                ("btop", true),
                ("logs", false),
                ("vitals", true),
                ("ttyd", false),
            ]
        );
        assert_eq!(
            tabs[2].0,
            Tab::Term {
                name: "pods",
                command: "watch -n 5 kubectl get pods"
            }
        );
        assert_eq!(tabs[3].0.line(), "btop: /usr/bin/btop --utf-force");
        assert_eq!(
            parse_tabs(""),
            Tab::ALL.map(|tab| (tab, tab != Tab::Ttyd)).to_vec(),
            "nothing written: deck's, on but ttyd"
        );
        assert_eq!(parse_tabs("ttyd\n")[0], (Tab::Ttyd, true), "turned on");
        // A colon inside the command is not a name.
        assert_eq!(Tab::parse("ssh host:/tmp").unwrap().name(), "ssh");
        // The top line shows the ones on, numbered among them.
        let shown = shown(&tabs);
        let names: Vec<&str> = shown.iter().map(|tab| tab.name()).collect();
        assert_eq!(names, ["htop", "pods", "btop", "vitals"]);
        assert_eq!(number(&shown, tabs[2].0), Some('2'));
        assert_eq!(numbered(&shown, '3'), Some(tabs[3].0));
        assert_eq!(numbered(&shown, '7'), None);
        let ten: Vec<Tab> = (0..10)
            .filter_map(|n| Tab::parse(&format!("t{n}: true")))
            .collect();
        assert_eq!(number(&ten, ten[9]), None, "a tenth tab has no key");
    }

    #[test]
    fn the_agents_tab_shows_a_card_per_account_and_the_sessions_by_account_and_repository() {
        let (accounts, snap) = fleet();
        let text = screen(&fleet_view(&snap, &accounts, None), (140, 36));
        for expected in [
            "conta 1",
            "Acme AI · Team 5x",
            "mais folga",
            "◆ 2 esperando você",
            "PR #4174 +1",
            "sonnet",
        ] {
            assert!(text.contains(expected), "{expected:?} missing in\n{text}");
        }
        // The last five hours, the window before at its limit and this one climbing to 94%; the
        // week, blank while deck was closed, the last one up to 70% and this one to 29%.
        assert!(text.contains("5h █████▂▃▄▅▅▆█  94% 2h13"), "{text}");
        assert!(text.contains("7d ·▄▅▅▆▆▁▂▂▂▂▃  29% 3d5h"), "{text}");
        // By account, then repository; the card says the board's, and the name loses it.
        let lines: Vec<&str> = text.lines().collect();
        let line = |needle: &str| {
            let found = lines.iter().position(|line| line.contains(needle));
            found.unwrap_or_else(|| panic!("{needle:?} missing in\n{text}"))
        };
        assert!(
            line(" 1  ana@acme.dev") < line("code/billing  billing"),
            "{text}"
        );
        assert!(line("code/billing  billing") < line("boleto vencido"));
        assert!(line("boleto vencido") < line(" 2  ana@acme.ai"));
        assert!(line(" 3  ana@acme.io") < line("code/portal  portal"));
        assert!(line("code/portal  portal") < line("Redesign Agendamento"));
        // A stopped session that asks you still waits for you.
        let mut asking = snap.sessions[6].clone();
        asking.needs = Some("Subo?".into());
        assert_eq!(fleet::state(&asking), Activity::Waiting);
    }

    #[test]
    fn a_narrow_pane_puts_the_limits_on_each_accounts_line_and_says_when_there_is_nothing() {
        let (accounts, snap) = fleet();
        for size in [(84, 20), (60, 30), (45, 30), (35, 50)] {
            let text = screen(&fleet_view(&snap, &accounts, None), size);
            assert!(
                text.contains("ana@acme") && text.contains("boleto vencido"),
                "{size:?}\n{text}"
            );
            assert!(
                !text.contains("╭ conta"),
                "no room for the cards: {size:?}\n{text}"
            );
        }
        let text = screen(&fleet_view(&snap, &accounts, None), (84, 20));
        assert!(text.contains("94%"), "{text}");
        let none = Snapshot::default();
        let text = screen(&fleet_view(&none, &accounts, None), (60, 20));
        assert!(text.contains("Nenhuma sessão aberta"), "{text}");
        assert!(
            text.contains(" 1  ana@acme.dev"),
            "the accounts, for Enter: {text}"
        );
        assert!(screen(&fleet_view(&none, &[], None), (60, 20)).contains("Nenhuma conta"));
    }

    #[test]
    fn a_new_sessions_long_prompt_wraps_between_words_as_claude_codes() {
        let (accounts, snap) = fleet();
        let prompt = "Adicione um filtro na agenda que mostre só os compromissos da semana \
                      e um teste que cubra o filtro vazio";
        let agents = fleet::Agents {
            draft: Some(fleet::Draft {
                prompt: crate::field::Field::new(prompt),
                ..fleet::Draft::default()
            }),
            ..fleet::Agents::default()
        };
        let text = screen(&agents_view(&snap, &accounts, &agents, None), (70, 30));
        let rows: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with('│'))
            .map(|line| line.trim_matches(|c| c == '│' || c == ' '))
            .collect();
        assert!(rows.len() >= 2 && !text.contains("> …"), "{text}");
        assert!(rows[0].starts_with("> Adicione um filtro"), "{text}");
        // Between words: every row ends a word, and the text reads whole across them.
        let whole = rows
            .iter()
            .map(|row| row.trim_start_matches("> "))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            whole.split_whitespace().collect::<Vec<_>>().join(" "),
            prompt,
            "{text}"
        );
    }

    #[test]
    fn together_the_sessions_are_by_folder_only_each_with_its_account() {
        let (accounts, snap) = fleet();
        let agents = fleet::Agents {
            together: true,
            ..fleet::Agents::default()
        };
        let text = screen(&agents_view(&snap, &accounts, &agents, None), (140, 36));
        // No account's line: the folders, one after the other, and each session's account.
        assert!(!text.contains(" 1  ana@acme.dev"), "{text}");
        let line = |needle: &str| {
            text.lines()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle:?} in\n{text}"))
        };
        assert!(
            line("code/agents  agents") < line("code/billing  billing"),
            "{text}"
        );
        assert!(
            line("code/billing  billing") < line("code/portal  portal"),
            "{text}"
        );
        let auto = text
            .lines()
            .find(|line| line.contains("auto-reviewer"))
            .unwrap();
        assert!(auto.trim_start().starts_with("⠋ 2 "), "{auto}");
    }

    #[test]
    fn a_pull_request_is_purple_merged_green_approved_red_failing_yellow_reviewed_blue_in_review() {
        let p = palette();
        let link = "https://github.com/acme/app/pull/1";
        let style = |state: &str| pr_style(&HashMap::from([(link.into(), state.into())]), link, &p);
        assert_eq!(style("MERGED"), Style::new().fg(p.purple));
        assert_eq!(style("APPROVED"), Style::new().fg(p.green));
        assert_eq!(style("FAILING"), Style::new().fg(p.red));
        assert_eq!(style("REVIEWED"), Style::new().fg(p.yellow));
        assert_eq!(style("RUNNING"), Style::new().fg(p.yellow));
        assert_eq!(style("IN_REVIEW"), Style::new().fg(p.blue));
        assert_eq!(style("DRAFT"), p.muted());
        assert_eq!(style("CLOSED"), p.muted());
        assert_eq!(style("OPEN"), Style::new().fg(p.cyan));
        assert_eq!(pr_style(&HashMap::new(), link, &p), Style::new().fg(p.cyan));
    }

    #[test]
    fn a_merged_pull_request_shows_in_purple() {
        let (accounts, mut snap) = fleet();
        let color = |snap: &Snapshot, said: &str| {
            let buffer = render(&fleet_view(snap, &accounts, None), (140, 36));
            let area = buffer.area;
            let at = (0..area.height).find_map(|y| {
                let row: Vec<&str> = (0..area.width).map(|x| buffer[(x, y)].symbol()).collect();
                let text = row.concat();
                text.find(said)
                    .map(|at| (text[..at].chars().count() as u16, y))
            });
            let (x, y) = at.unwrap_or_else(|| panic!("{said} not on the screen"));
            buffer[(x, y)].fg
        };
        // Both of BI Perf's merged: the last, and how many more.
        assert_eq!(color(&snap, "PR #4174 +1"), palette().purple);
        // The first still open: it shows, as a link.
        let open = "https://github.com/acme/portal/pull/4171";
        snap.prs.insert(open.into(), "OPEN".into());
        assert_eq!(color(&snap, "PR #4171 +1"), palette().cyan);
        // The one most worth a look: reviewed, its CI failing, a draft, approved, open, merged,
        // closed.
        let other = "https://github.com/acme/portal/pull/4174";
        let p = palette();
        for (first, second, said) in [
            ("FAILING", "REVIEWED", p.yellow),
            ("DRAFT", "FAILING", p.red),
            ("APPROVED", "DRAFT", p.muted().fg.unwrap_or_default()),
            ("OPEN", "APPROVED", p.green),
            ("CLOSED", "MERGED", p.purple),
        ] {
            snap.prs.insert(open.into(), first.into());
            snap.prs.insert(other.into(), second.into());
            assert_eq!(color(&snap, "PR #4174 +1"), said, "{first} {second}");
        }
    }

    #[test]
    fn the_period_keeps_the_sessions_that_changed_today_or_this_week() {
        let (accounts, mut snap) = fleet();
        // The Postgres migration changed two days ago, and BI Perf now ten days ago.
        snap.sessions[5].updated = NOW - 10 * 86_400;
        let shown = |recent| {
            let agents = fleet::Agents {
                recent,
                ..fleet::Agents::default()
            };
            screen(&agents_view(&snap, &accounts, &agents, None), (140, 36))
        };
        let text = shown(fleet::Recent::Day);
        assert!(
            text.contains("período  tudo  hoje  semana")
                && text.contains("Redesign Agendamento")
                && !text.contains("Migração do Postgres")
                && !text.contains("BI Perf"),
            "{text}"
        );
        let text = shown(fleet::Recent::Week);
        assert!(
            text.contains("Migração do Postgres") && !text.contains("BI Perf"),
            "{text}"
        );
        assert!(shown(fleet::Recent::All).contains("BI Perf"));
    }

    #[test]
    fn the_filters_leave_sessions_out_and_say_how_many() {
        let (accounts, snap) = fleet();
        let shown = |agents: &fleet::Agents| {
            screen(&agents_view(&snap, &accounts, agents, None), (140, 36))
        };
        let waiting = fleet::Agents {
            waiting: true,
            ..fleet::Agents::default()
        };
        let text = shown(&waiting);
        assert!(text.contains("Redesign Agendamento") && text.contains("boleto vencido"));
        assert!(
            !text.contains("BI Perf") && text.contains("6 sessões fora dos filtros"),
            "{text}"
        );
        let quiet = fleet::Agents {
            quiet: true,
            ..fleet::Agents::default()
        };
        let text = shown(&quiet);
        // One waiting for the CI is not idle: it goes on by itself.
        assert!(
            text.contains("auto-reviewer")
                && text.contains("fix boleto duplicado")
                && !text.contains("loop faturamento"),
            "{text}"
        );
        let one = fleet::Agents {
            account: Some(accounts[1].dir.clone()),
            ..fleet::Agents::default()
        };
        let text = shown(&one);
        assert!(text.contains("auto-reviewer") && !text.contains("Redesign Agendamento"));
        assert!(
            !text.contains(" 1  ana@acme.dev"),
            "the other accounts leave the list: {text}"
        );
        let typed = fleet::Agents {
            query: "con".into(),
            typing: true,
            ..fleet::Agents::default()
        };
        let text = shown(&typed);
        assert!(
            text.contains("/ con█") && text.contains("conciliação"),
            "{text}"
        );
        assert!(!text.contains("BI Perf"), "{text}");
    }

    #[test]
    fn a_narrow_pane_wraps_the_filters_and_keeps_every_one_where_its_click_is() {
        let (accounts, snap) = fleet();
        let agents = fleet::Agents::default();
        let view = agents_view(&snap, &accounts, &agents, None);
        for width in [45, 60, 84, 118, 140] {
            let mut terminal = Terminal::new(TestBackend::new(width, 36)).unwrap();
            let mut spots = Vec::new();
            terminal
                .draw(|frame| spots = draw_interactive(frame, &view).spots)
                .unwrap();
            let buffer = terminal.backend().buffer();
            let said = |wanted: Spot| {
                let (at, _) = spots
                    .iter()
                    .find(|(_, spot)| *spot == wanted)
                    .unwrap_or_else(|| panic!("{width}: {wanted:?} not on the screen"));
                (at.x..at.right())
                    .map(|x| buffer[(x, at.y)].symbol())
                    .collect::<String>()
            };
            for (spot, text) in [
                (Spot::Action(Action::FilterWaiting), "esperando"),
                (Spot::Action(Action::FilterQuiet), "esconder"),
                (Spot::Period(fleet::Recent::Week), "semana"),
                (Spot::Account(None), "todas"),
                (
                    Spot::Account(Some(accounts[2].dir.clone())),
                    &accounts[2].label,
                ),
            ] {
                let shown = said(spot);
                assert!(shown.contains(text), "{width}: {shown} is not {text}");
            }
        }
    }

    #[test]
    fn the_columns_follow_the_menu_and_a_new_session_takes_the_footers_place() {
        let (accounts, snap) = fleet();
        let pick = fleet::Pick::Session(accounts[2].dir.clone(), "767fce90".into());
        // The model off, the tokens first.
        let mut columns = fleet::columns();
        columns.retain(|(column, _)| *column != fleet::Column::Tokens);
        columns.insert(0, (fleet::Column::Tokens, true));
        columns
            .iter_mut()
            .filter(|(column, _)| *column == fleet::Column::Model)
            .for_each(|(_, on)| *on = false);
        let mut agents = fleet::Agents {
            columns,
            menu: Some(0),
            ..fleet::Agents::default()
        };
        let text = screen(
            &agents_view(&snap, &accounts, &agents, Some(&pick)),
            (140, 36),
        );
        assert!(
            text.contains("Colunas das sessões") && text.contains("[ ] o modelo"),
            "{text}"
        );
        let redesign = text
            .lines()
            .find(|line| line.contains("Redesign Agendamento"))
            .unwrap();
        assert!(!redesign.contains("opus"), "{redesign}");
        assert!(
            redesign.find("33k").unwrap() < redesign.find("Redesign").unwrap(),
            "{redesign}"
        );
        // A new session: written in a box, with where it runs under it, the footer gone.
        agents.menu = None;
        agents.draft = Some(fleet::Draft {
            prompt: crate::field::Field::new("Adicione um filtro na agenda"),
            ..fleet::Draft::default()
        });
        let text = screen(
            &agents_view(&snap, &accounts, &agents, Some(&pick)),
            (140, 36),
        );
        // The cursor is a lit cell, after the text.
        assert!(
            text.contains("│ > Adicione um filtro na agenda  "),
            "{text}"
        );
        assert!(
            text.contains("auto → 1 ana@acme.dev") && text.contains(" opus "),
            "{text}"
        );
        assert!(
            text.contains("enter começa") && !text.contains("Ctrl+P comandos"),
            "{text}"
        );
    }

    #[test]
    fn without_what_the_columns_stay_beside_the_name_and_the_age_turns_off() {
        let (accounts, snap) = fleet();
        let mut agents = fleet::Agents::default();
        let order = |what: bool, age: bool| {
            vec![
                (fleet::Column::Name, true),
                (fleet::Column::What, what),
                (fleet::Column::Model, true),
                (fleet::Column::Tokens, true),
                (fleet::Column::Pr, true),
                (fleet::Column::Folder, false),
                (fleet::Column::Age, age),
            ]
        };
        let line = |agents: &fleet::Agents| {
            let text = screen(&agents_view(&snap, &accounts, agents, None), (118, 30));
            text.lines()
                .find(|line| line.contains("boleto vencido"))
                .unwrap()
                .to_string()
        };
        // What turned off: the model stays beside the name, not at the line's end, and the age
        // keeps to the end.
        agents.columns = order(false, true);
        let shown = line(&agents);
        let gap = shown.find("opus").unwrap() - shown.find("boleto vencido").unwrap();
        assert!(gap < 30, "{shown}");
        assert!(shown.trim_end().ends_with("5m"), "{shown}");
        // The age turned off.
        agents.columns = order(false, false);
        let shown = line(&agents);
        // The tokens one number, the subagents' in it.
        assert!(
            !shown.contains("5m") && shown.contains("35k") && !shown.contains("12k"),
            "{shown}"
        );
        // After the edge, the tokens keep to the line's end, the model beside the name.
        let mut columns = order(false, true);
        let tokens = columns
            .iter()
            .position(|(column, _)| *column == fleet::Column::Tokens)
            .unwrap();
        columns.insert(tokens, (fleet::Column::Edge, true));
        agents.columns = columns;
        let shown = line(&agents);
        let tokens = shown.find("35k").unwrap();
        assert!(tokens > 90 && shown.find("opus").unwrap() < 50, "{shown}");
    }

    #[test]
    fn a_session_stopped_at_its_limit_says_so_and_a_new_question_shows_in_a_corner() {
        let (accounts, mut snap) = fleet();
        snap.sessions[3].limited = Some(NOW + 3600);
        let mut agents = fleet::Agents::default();
        let text = screen(&agents_view(&snap, &accounts, &agents, None), (140, 36));
        let stopped = text
            .lines()
            .find(|line| line.contains("auto-reviewer"))
            .unwrap();
        assert!(
            stopped.contains("⏸") && stopped.contains("parou no limite · zera às"),
            "{stopped}"
        );
        assert!(
            text.contains("⏸ 1 no limite"),
            "the account's card says it: {text}"
        );
        agents.resumes.push(("7f72630a".into(), NOW + 3600));
        let text = screen(&agents_view(&snap, &accounts, &agents, None), (140, 36));
        assert!(text.contains("parou no limite · retoma às"), "{text}");
        // A session that just started waiting for you, over any tab, Enter left alone.
        let notice = fleet::Notice::Waiting {
            dir: accounts[2].dir.clone(),
            id: "767fce90".into(),
            name: "Redesign Agendamento".into(),
            account: "3".into(),
            question: "Posso apagar o componente antigo?".into(),
        };
        let boards = demo();
        let mut shown = view(&boards);
        let notices = [notice];
        shown.notices = &notices;
        let text = screen(&shown, (118, 30));
        assert!(
            text.contains("◆ espera você") && text.contains("Posso apagar o componente antigo?")
        );
        assert!(text.contains("Ctrl+O abre · Esc dispensa"), "{text}");
    }

    #[test]
    fn the_tabs_show_on_the_top_line_where_they_fit_beside_everything_else() {
        let (accounts, snap) = fleet();
        let shown = fleet_view(&snap, &accounts, None);
        let top = |size| screen(&shown, size).lines().next().unwrap().to_string();
        // Each tab after its key; on the right, who waits for you and who works.
        let wide = top((140, 20));
        assert!(
            wide.starts_with(" deck    1 agents   2 vitals ")
                && wide
                    .trim_end()
                    .ends_with("◆ 2 esperando você   ⠋ 2 trabalhando   ◷ 1 shell rodando"),
            "{wide}"
        );
        // In a pane beside other tools, the words leave before the counts.
        let narrow = top((60, 20));
        assert!(
            narrow.starts_with(" deck ") && narrow.contains("◆ 2") && narrow.width() <= 60,
            "{narrow}"
        );
        // The agents' line says its sessions alike, in the full deck and in the minimal one.
        let mut agents = fleet_view(&snap, &accounts, None);
        let first = |view: &View, size| screen(view, size).lines().next().unwrap().to_string();
        for (mini, size) in [(false, (128, 32)), (true, (125, 29)), (true, (93, 25))] {
            agents.claude = !mini;
            let line = first(&agents, size);
            // Under TABS_WIDTH, the tabs leave where they do not fit beside the counts.
            let tabs = size.0 < 100 || line.starts_with(" deck    1 agents   2 vitals ");
            assert!(tabs && line.contains("◆ 2"), "{size:?}: {line}");
        }
    }

    #[test]
    fn the_ttyd_tab_says_whether_it_is_on_where_its_page_is_and_what_enter_does() {
        let snap = demo();
        let tabs = [Tab::Fleet, Tab::Vitals, Tab::Ttyd];
        let shows = |state: crate::ttyd::State| {
            let shown = View {
                tab: Tab::Ttyd,
                tabs: &tabs,
                ttyd: Some(&state),
                ..view(&snap)
            };
            words(&screen(&shown, (118, 20)))
        };
        let off = shows(crate::ttyd::State {
            installed: true,
            ..Default::default()
        });
        assert!(
            off.contains("● desligado ttyd · beta") && off.contains("⏎ liga o ttyd"),
            "{off}"
        );
        assert!(off.contains("⏎ ligar o ttyd"), "the footer: {off}");
        let on = shows(crate::ttyd::State {
            installed: true,
            on: true,
            address: Some("https://pc.tail1.ts.net:8443".into()),
            ..Default::default()
        });
        assert!(
            on.contains("● ligado https://pc.tail1.ts.net:8443")
                && on.contains("regras de acesso")
                && on.contains("⏎ desligar o ttyd"),
            "{on}"
        );
        let alone = shows(crate::ttyd::State {
            installed: true,
            on: true,
            ..Default::default()
        });
        assert!(alone.contains("Sem o Tailscale"), "{alone}");
        let command = "sudo tailscale serve --bg --tls-terminated-tcp=8443 \
                       unix:/run/user/1000/deck-ttyd/ttyd.sock";
        let refused = shows(crate::ttyd::State {
            installed: true,
            on: true,
            publish: Some(command.into()),
            ..Default::default()
        });
        assert!(
            refused.contains(command) && !refused.contains("Sem o Tailscale"),
            "{refused}"
        );
        let old = shows(crate::ttyd::State {
            installed: true,
            on: true,
            old: true,
            ..Default::default()
        });
        assert!(old.contains("versão antiga"), "{old}");
        let missing = shows(crate::ttyd::State::default());
        assert!(
            missing.contains("O ttyd não está instalado") && !missing.contains("⏎ ligar"),
            "{missing}"
        );
    }

    #[test]
    fn without_vitals_its_tab_is_faded_and_the_offer_shows_it_where_it_fits() {
        let snap = demo();
        let mut shown = view(&snap);
        shown.vitals = false;
        let buffer = render(&shown, (118, 20));
        let top = cerne::snapshot::text(&buffer);
        let line = top.lines().next().unwrap();
        let faded = |x: usize| buffer[(u16::try_from(x).unwrap(), 0)].modifier;
        assert!(faded(line.find("vitals").unwrap()).contains(Modifier::DIM | Modifier::ITALIC));
        assert!(!faded(line.find("agents").unwrap()).contains(Modifier::ITALIC));
        shown.offer = Some(false);
        let offer = screen(&shown, (118, 30));
        assert!(
            offer.contains("Instalar?") && offer.contains("Claude 5h"),
            "{offer}"
        );
        // Too small for the picture: the words alone.
        let small = screen(&shown, (60, 20));
        assert!(
            small.contains("Instalar?") && !small.contains("Claude 5h"),
            "{small}"
        );
        shown.offer = Some(true);
        assert!(screen(&shown, (118, 30)).contains("Instalando com cargo install"));
    }

    #[test]
    fn beside_the_list_the_fleet_says_what_the_line_chosen_is_and_how_enter_opens_it() {
        let (accounts, snap) = fleet();
        let pane = |pick: fleet::Pick| {
            let mut shown = fleet_view(&snap, &accounts, Some(&pick));
            shown.claude = true;
            screen(&shown, (150, 34))
        };
        let account = pane(fleet::Pick::Account(accounts[1].dir.clone()));
        assert!(
            account.contains("abre aqui o claude agents de ana@acme.ai"),
            "{account}"
        );
        assert!(account.contains("5 horas: 94% · zera em 2h13"), "{account}");
        let waiting = pane(fleet::Pick::Session(
            accounts[2].dir.clone(),
            "767fce90".into(),
        ));
        assert!(waiting.contains("◆ esperando você · conta 3"), "{waiting}");
        assert!(
            waiting.contains("abre aqui o Claude Code de Redesign Agendamento"),
            "{waiting}"
        );
        // Of the tokens it spent, its subagents' part.
        let boleto = pane(fleet::Pick::Session(
            accounts[0].dir.clone(),
            "a1b2c3d4".into(),
        ));
        assert!(boleto.contains("35k (12k de subagentes)"), "{boleto}");
        let stopped = pane(fleet::Pick::Session(
            accounts[2].dir.clone(),
            "0bc17c92".into(),
        ));
        assert!(stopped.contains("está parada, sem processo"), "{stopped}");
    }

    #[test]
    fn shows_claude_and_agy_accounts_and_sessions_side_by_side() {
        let (mut accounts, mut snap) = fleet();
        let agy_dir = PathBuf::from("/home/ana/.gemini/antigravity-cli");
        let mut agy = accounts[0].clone();
        agy.provider = crate::agy::Provider::Agy;
        agy.label = "agy".into();
        agy.dir = agy_dir.clone();
        agy.email = Some("ana@google.dev".into());
        agy.org = Some("Antigravity".into());
        agy.plan = Some("Gemini".into());
        accounts = vec![accounts[0].clone(), accounts[1].clone(), agy];
        snap.sessions
            .retain(|s| s.claude_dir != std::path::Path::new("/home/ana/.claude-3"));

        let mut gemini = Agent::made_up("99887766", "Integração Gemini", Activity::Working);
        gemini.provider = crate::agy::Provider::Agy;
        gemini.claude_dir = agy_dir.clone();
        gemini.cwd = PathBuf::from("/home/ana/code/deck");
        gemini.model = Some("gemini-4-neon".into());
        gemini.effort = Some("xhigh".into());
        gemini.tokens = Some(42_000);
        gemini.detail = Some("rodando cargo test".into());
        gemini.updated = NOW - 60;
        gemini.started = NOW - 600;
        gemini.prs = vec!["https://github.com/acme/deck/pull/8".into()];
        snap.prs
            .insert("https://github.com/acme/deck/pull/8".into(), "OPEN".into());
        snap.sessions.push(gemini);

        let text = screen(&fleet_view(&snap, &accounts, None), (140, 36));
        for expected in [
            "╭ agy ─",
            "ana@google.dev",
            "Antigravity · Gemini",
            "Integração Gemini",
            "neon 4",
            "xhigh",
            "PR #8",
        ] {
            assert!(text.contains(expected), "{expected:?} missing in\n{text}");
        }

        // When Claude and agy coexist on the same PC, sessions unify by repository with an inline
        // `agy ` prefix and no extra column gap on Claude lines.
        let one_claude_and_agy = vec![accounts[0].clone(), accounts[2].clone()];
        let mixed_snap = Snapshot {
            sessions: snap
                .sessions
                .iter()
                .filter(|s| s.claude_dir == accounts[0].dir || s.claude_dir == accounts[2].dir)
                .cloned()
                .collect(),
            prs: snap.prs.clone(),
            now: snap.now,
        };
        let unified = fleet::Agents {
            together: true,
            ..fleet::Agents::default()
        };
        let mixed_text = screen(
            &agents_view(&mixed_snap, &one_claude_and_agy, &unified, None),
            (140, 36),
        );
        // Claude sessions sit flush against their icon (no wasted account column gap).
        assert!(
            mixed_text.contains("◆ boleto vencido"),
            "Claude session should not be indented by an account column:\n{mixed_text}"
        );
        // agy sessions carry an inline `agy ` prefix right before their name.
        assert!(
            mixed_text.contains("⠋ agy Integração Gemini"),
            "agy session should carry inline `agy ` prefix:\n{mixed_text}"
        );

        // Split view on the agy account and session shows agy / agy agentview wording.
        let agy_acct_pick = fleet::Pick::Account(agy_dir.clone());
        let mut split = fleet_view(&snap, &accounts, Some(&agy_acct_pick));
        split.claude = true;
        let shown = screen(&split, (150, 34));
        assert!(
            shown.contains("abre aqui o agy agentview de ana@google.dev"),
            "{shown}"
        );
        let agy_sess_pick = fleet::Pick::Session(agy_dir, "99887766".into());
        let mut split_session = fleet_view(&snap, &accounts, Some(&agy_sess_pick));
        split_session.claude = true;
        let shown = screen(&split_session, (150, 34));
        assert!(
            shown.contains("abre aqui o agy de Integração Gemini"),
            "{shown}"
        );
    }

    #[test]
    fn fits_text_to_columns() {
        assert_eq!(fit("abc", 5), "abc  ");
        assert_eq!(fit("abcdef", 4), "abc…");
        assert_eq!(fit("Componentização", 6), "Compo…");
        assert_eq!(fit("", 0), "");
        assert_eq!(
            fit_words("Checklist: Melhorar o uso das APIs", 20),
            "Checklist: Melhorar…"
        );
        assert_eq!(
            fit_words("Checklist: Melhorar o uso", 25),
            "Checklist: Melhorar o uso"
        );
        assert_eq!(fit_words("Componentização do portal", 6), "Compo…");
    }

    #[test]
    fn wraps_between_words() {
        assert_eq!(
            wrap("espera você aprovar o push", 12),
            ["espera você", "aprovar o", "push"]
        );
        assert_eq!(
            wrap("https://a.example/x", 8),
            ["https://", "a.exampl", "e/x"]
        );
        assert!(wrap("", 10).is_empty());
    }

    #[test]
    fn leaves_the_least_important_pieces_out_first() {
        let pieces = || -> Vec<Piece> {
            vec![
                (KEEP, vec![Span::raw("● ")]),
                (1, vec![Span::raw("5f169b81 ")]),
                (KEEP, vec![Span::raw("ocioso")]),
                (2, vec![Span::raw(" · sem loop")]),
            ]
        };
        assert_eq!(
            text(&fit_pieces(pieces(), 40)),
            "● 5f169b81 ocioso · sem loop"
        );
        assert_eq!(text(&fit_pieces(pieces(), 19)), "● ocioso · sem loop");
        assert_eq!(text(&fit_pieces(pieces(), 10)), "● ocioso");
        assert_eq!(text(&fit_pieces(pieces(), 6)), "● oci…");
    }

    #[test]
    fn shares_the_lines_of_a_short_screen() {
        // Roomy: every panel at full size, even when the details fill less, and the body takes
        // the rest.
        assert_eq!(plan(40, 10, Some(4), 1), [1, 31, 7, 1]);
        assert_eq!(plan(40, 10, None, 1), [1, 38, 0, 1]);
        // A pane of 55 x 13 and a short list: the details shrink so it shows whole.
        assert_eq!(plan(13, 7, Some(9), 1), [1, 7, 4, 1]);
        assert_eq!(plan(13, 8, Some(9), 1), [1, 8, 3, 1]);
        // A line more, and the details give way to keep the list whole.
        assert_eq!(plan(13, 9, Some(9), 1), [1, 11, 0, 1]);
        // A long list scrolls anyway: it keeps half the screen, and the details no more than they
        // fill.
        assert_eq!(plan(13, 18, Some(4), 1), [1, 7, 4, 1]);
        assert_eq!(plan(20, 60, Some(9), 1), [1, 11, 7, 1]);
        // Tall enough: the panel stays.
        assert_eq!(plan(30, 60, Some(9), 1), [1, 21, 7, 1]);
        // A message in two lines of the footer: the details give the line up.
        assert_eq!(plan(13, 7, Some(9), 2), [1, 7, 3, 2]);
        assert_eq!(plan(30, 17, Some(9), 3), [1, 19, 7, 3]);
    }

    #[test]
    fn gives_the_lines_of_the_hidden_details_to_the_body() {
        assert_eq!(without_details(plan(30, 14, Some(6), 1)), [1, 28, 0, 1]);
        // Hiding the panel never shows less of the list, and the lines stay the screen's.
        for height in 1..45 {
            for body in 0..50 {
                for (selection, keys) in (3..12).flat_map(|fill| (1..=3).map(move |k| (fill, k))) {
                    let shown = plan(height, body, Some(selection), keys);
                    let parts = without_details(shown);
                    let case = format!("{height} {body} {selection} {keys}");
                    assert_eq!(parts[2], 0, "{case}");
                    assert_eq!(
                        parts.iter().sum::<u16>(),
                        shown.iter().sum::<u16>(),
                        "{case}"
                    );
                    assert!(parts[1] >= shown[1], "{case}");
                }
            }
        }
    }

    #[test]
    fn says_the_keys_shorter_before_leaving_any_out() {
        let snap = demo();
        let cards = view(&snap);
        let footer = |width| {
            let lines = footer(&cards, width, MESSAGE_LINES, &palette(), false);
            assert_eq!(lines.len(), 1, "the keys keep to a line");
            text(&lines[0])
        };
        let wide = words(&footer(200));
        assert!(
            wide.starts_with("⏎ abrir aqui Space nova sessão")
                && wide.ends_with("c claude Ctrl+K buscar Ctrl+P comandos Ctrl+D deck ? ajuda"),
            "{wide}"
        );
        for width in [30, 55, 80, 140] {
            let shown = footer(width);
            assert!(shown.width() <= width && !shown.contains('…'), "{shown}");
            assert!(words(&shown).contains("Ctrl+P comandos"), "{shown}");
        }
    }

    #[test]
    fn wraps_a_long_message_between_words_instead_of_cutting_it() {
        // What deck says as it opens when its login file is open to others.
        let message = "login ignorado, outros podem lê-lo: chmod 600 ~/.config/deck/login";
        let snap = demo();
        {
            let mut shown = view(&snap);
            shown.message = Some(message);
            for size in [(55, 13), (60, 30)] {
                let screen = screen(&shown, size);
                let lines: Vec<&str> = screen.lines().collect();
                let [said, path] = &lines[lines.len() - 2..] else {
                    unreachable!()
                };
                assert_eq!(
                    format!("{} {}", said.trim(), path.trim()),
                    message,
                    "{size:?}, the message whole in the last two lines:\n{screen}"
                );
                assert_eq!(path.trim(), "~/.config/deck/login", "{screen}");
                assert!(lines[0].starts_with(" deck "), "{screen}");
            }
            // Wide, it shares the line with the keys.
            let wide = screen(&shown, (118, 30));
            let last = wide.lines().last().unwrap();
            assert!(
                words(last).contains("Ctrl+P comandos") && last.contains(message),
                "{wide}"
            );
        }

        // On a short pane it keeps to a line, cut between words.
        let mut shown = view(&snap);
        shown.message = Some(message);
        let short = screen(&shown, (55, 5));
        assert_eq!(
            short.lines().last().unwrap().trim_end(),
            "  login ignorado, outros podem lê-lo: chmod 600…",
            "{short}"
        );
        assert!(short.starts_with(" deck "), "{short}");
        // And never in more than MESSAGE_LINES lines.
        let long =
            "uma mensagem comprida demais para caber em três linhas de um rodapé de vinte colunas";
        shown.message = Some(long);
        let lines = footer(&shown, 22, MESSAGE_LINES, &palette(), false);
        assert_eq!(lines.len(), 3);
        assert!(text(&lines[2]).ends_with('…'), "{:?}", lines[2]);
        assert!(lines.iter().all(|line| text(line).width() <= 22));
    }

    #[test]
    fn reads_ages() {
        assert_eq!(age(100, 90), "agora");
        assert_eq!(age(4000, 100), "1h");
        assert_eq!(age(90_000, 0), "1d");
        assert_eq!(
            (ago(100, 90), ago(4000, 100)),
            ("agora".into(), "há 1h".into())
        );
    }

    /// The agents tab at the sizes of narrow, short and square panes, to look at the layout:
    /// `cargo test pictures -- --ignored --nocapture` prints them, and with `DECK_PICTURES=<dir>`
    /// they are also saved there as SVG, in Tokyo Night.
    #[test]
    #[ignore]
    fn pictures() {
        let theme = crate::theme::find("tokyo night").unwrap();
        let tokyo = crate::theme::palette(&THEMES[theme], true);
        let dir = std::env::var_os("DECK_PICTURES").map(PathBuf::from);
        // Every account and every session of all of them, and the details of an account with d.
        let (accounts, fleet_snap) = fleet();
        let account = fleet::Pick::Account(accounts[1].dir.clone());
        let waiting = fleet::Pick::Session(accounts[2].dir.clone(), "767fce90".into());
        for (name, pick, details, size) in [
            ("agents-140x36", &waiting, false, (140, 36)),
            ("agents-118x22", &waiting, false, (118, 22)),
            ("agents-84x20", &waiting, false, (84, 20)),
            ("agents-60x30", &waiting, false, (60, 30)),
            ("agents-45x20", &waiting, false, (45, 20)),
            ("details-agents-60x30", &account, true, (60, 30)),
            ("details-agents-session-60x30", &waiting, true, (60, 30)),
        ] {
            let mut shown = fleet_view(&fleet_snap, &accounts, Some(pick));
            (shown.palette, shown.details, shown.keys) = (tokyo, details, own());
            picture(name, &shown, size, dir.as_deref());
        }
        // With the leme app's sessions, hidden: the chip says how many.
        let (their_accounts, mut with) = fleet();
        with_leme(&mut with);
        let mut shown = fleet_view(&with, &their_accounts, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("leme-140x40", &shown, (140, 40), dir.as_deref());
        // P on BI Perf: its PRs in the modal, with what GitHub says of each: merged, its CI
        // failing, a draft whose CI runs and closed, approved, reviewed for ana to answer, and in
        // review, the second chosen.
        let (_, mut bi_snap) = fleet();
        let pr = |n: u32| format!("https://github.com/acme/portal/pull/{n}");
        let info = |title: &str, state: &str, checks, review: Option<&str>, size: u64, ago: u64| {
            crate::moves::Info {
                title: title.into(),
                state: state.into(),
                checks,
                review: review.map(str::to_string),
                to_answer: Vec::new(),
                in_review: false,
                additions: size,
                deletions: size / 4,
                head: format!("perf/bi-{}", size % 7),
                base: "main".into(),
                author: "ana".into(),
                updated: Some(NOW - ago),
                failing: if checks.1 > 0 {
                    vec!["run_tests".into()]
                } else {
                    Vec::new()
                },
            }
        };
        let known: HashMap<String, crate::moves::Info> = HashMap::from([
            (
                pr(4171),
                info(
                    "Views materializadas nos painéis do BI",
                    "MERGED",
                    (25, 0, 0),
                    Some("APPROVED"),
                    1_599,
                    2 * 86_400,
                ),
            ),
            (
                pr(4174),
                info(
                    "Índices nas views do BI e o refresh a cada 5 min",
                    "OPEN",
                    (22, 1, 2),
                    Some("REVIEW_REQUIRED"),
                    326,
                    2 * 3600,
                ),
            ),
            (
                pr(4180),
                info(
                    "Cache dos filtros do painel de faturas",
                    "DRAFT",
                    (0, 0, 8),
                    None,
                    88,
                    14 * 60,
                ),
            ),
            (
                pr(4162),
                info(
                    "Primeira tentativa de mview, trocada pela #4171",
                    "CLOSED",
                    (20, 0, 0),
                    Some("REVIEW_REQUIRED"),
                    2_210,
                    5 * 86_400,
                ),
            ),
            (
                // Approved, it says so over its CI.
                pr(4183),
                info(
                    "Refresh das views do BI em sequência, de madrugada",
                    "OPEN",
                    (24, 1, 0),
                    Some("APPROVED"),
                    142,
                    40 * 60,
                ),
            ),
            (
                // Changes asked, and nobody asked to review again: ana's turn.
                pr(4186),
                crate::moves::Info {
                    to_answer: vec!["bruno".into()],
                    ..info(
                        "Paginação na lista de faturas do BI",
                        "OPEN",
                        (25, 0, 0),
                        Some("CHANGES_REQUESTED"),
                        97,
                        25 * 60,
                    )
                },
            ),
            (
                // Reviewed, and Bruno asked to review it again: his turn.
                pr(4189),
                crate::moves::Info {
                    in_review: true,
                    ..info(
                        "Exportar o painel do BI em CSV",
                        "OPEN",
                        (25, 0, 0),
                        Some("REVIEW_REQUIRED"),
                        214,
                        10 * 60,
                    )
                },
            ),
        ]);
        let links: Vec<String> = [4171, 4174, 4180, 4162, 4183, 4186, 4189].map(pr).to_vec();
        for session in &mut bi_snap.sessions {
            if session.id == "49fb7a5e" {
                session.prs = links.clone();
            }
        }
        for (link, info) in &known {
            bi_snap.prs.insert(link.clone(), info.look().to_string());
        }
        let bi = fleet::Pick::Session(accounts[2].dir.clone(), "49fb7a5e".into());
        let mut shown = fleet_view(&bi_snap, &accounts, Some(&bi));
        (shown.palette, shown.keys) = (tokyo, own());
        // The modal lists them by number: #4162 first.
        let mut listed = links.clone();
        oldest_first(&mut listed);
        shown.prs = Some(Prs {
            of: "da sessão BI Perf",
            links: &listed,
            known: Some(&known),
            selected: 2,
        });
        picture("prs-140x36", &shown, (140, 36), dir.as_deref());
        picture("prs-84x24", &shown, (84, 24), dir.as_deref());
        // The same session in the list: of its PRs, the one most worth a look, reviewed.
        shown.prs = None;
        picture("agents-prs-140x36", &shown, (140, 36), dir.as_deref());
        // The corner over it: #4186 reviewed, the newest, and a session waiting behind it.
        let notices = [
            fleet::Notice::Waiting {
                dir: accounts[2].dir.clone(),
                id: "767fce90".into(),
                name: "Redesign Agendamento".into(),
                account: "3".into(),
                question: "Posso apagar o componente antigo?".into(),
            },
            fleet::Notice::Reviewed {
                link: pr(4186),
                title: "Paginação na lista de faturas do BI".into(),
                by: vec!["bruno".into()],
                changes: true,
            },
        ];
        shown.notices = &notices;
        picture("notice-review-140x36", &shown, (140, 36), dir.as_deref());
        shown.notices = &notices[..1];
        picture("notice-waiting-140x36", &shown, (140, 36), dir.as_deref());
        shown.notices = &[];
        // The agents Ctrl+X killed, X: the one chosen comes back with Enter or its button.
        let dead = |n: usize, name: &str, cwd: &str, model: &str, effort: &str, minutes: u64| {
            crate::saved::Dead {
                provider: crate::agy::Provider::Claude,
                at: NOW - minutes * 60,
                name: name.into(),
                session: format!("{n}a2b3c4d-0000"),
                dir: accounts[n % accounts.len()].dir.clone(),
                cwd: cwd.into(),
                model: Some(model.into()),
                effort: Some(effort.into()),
            }
        };
        let killed = [
            dead(
                0,
                "nota fiscal duplicada",
                "/home/ana/code/billing",
                "claude-opus-5-5",
                "xhigh",
                4,
            ),
            dead(
                2,
                "BI índices das views",
                "/home/ana/code/portal",
                "claude-sonnet-5-5",
                "medium",
                52,
            ),
            dead(
                0,
                "portal do cliente",
                "/home/ana/code/portal",
                "claude-opus-5-5",
                "high",
                190,
            ),
            dead(
                1,
                "revisar o PR #4162",
                "/home/ana/code/billing/.claude/worktrees/review-4162",
                "claude-opus-5-5",
                "high",
                26 * 60,
            ),
        ];
        let mut shown = fleet_view(&bi_snap, &accounts, Some(&bi));
        (shown.palette, shown.keys) = (tokyo, own());
        shown.killed = Some(Killed {
            dead: &killed,
            selected: 1,
        });
        picture("killed-140x36", &shown, (140, 36), dir.as_deref());
        picture("killed-84x24", &shown, (84, 24), dir.as_deref());

        // What turned off: the columns stay beside the name.
        let agents = fleet::Agents {
            columns: [
                (fleet::Column::Name, true),
                (fleet::Column::What, false),
                (fleet::Column::Model, true),
                (fleet::Column::Tokens, true),
                (fleet::Column::Pr, true),
                (fleet::Column::Folder, false),
                (fleet::Column::Age, true),
            ]
            .to_vec(),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &agents, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("agents-columns-140x36", &shown, (140, 36), dir.as_deref());
        // The columns' menu, the edge between the ones beside the name and the ones at the
        // line's end; and a line with the model and the tokens beside the name, the PR at the end.
        let menu = fleet::Agents {
            menu: Some(3),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &menu, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("columns-menu-140x36", &shown, (140, 36), dir.as_deref());
        let sides = fleet::Agents {
            columns: [
                (fleet::Column::Name, true),
                (fleet::Column::What, false),
                (fleet::Column::Model, true),
                (fleet::Column::Tokens, true),
                (fleet::Column::Edge, true),
                (fleet::Column::Pr, true),
                (fleet::Column::Folder, false),
                (fleet::Column::Age, true),
            ]
            .to_vec(),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &sides, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("agents-sides-140x36", &shown, (140, 36), dir.as_deref());
        // The usage address refused: one account read 25 minutes ago, one never.
        let mut refused = accounts.clone();
        let too_many = crate::fleet::Refusal {
            why: "muitos pedidos à API".into(),
            again: NOW + 600,
        };
        refused[1].usage.as_mut().unwrap().as_of = NOW - 1500;
        refused[1].refused = Some(too_many.clone());
        refused[2].usage = None;
        refused[2].refused = Some(too_many);
        let mut shown = fleet_view(&fleet_snap, &refused, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("agents-refused-140x36", &shown, (140, 36), dir.as_deref());
        // Every account's sessions together, by folder only, each with its account.
        let together = fleet::Agents {
            together: true,
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &together, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("agents-together-140x36", &shown, (140, 36), dir.as_deref());
        // A section inside billing, with the fix and the boleto, its line chosen; one in the portal
        // folded, saying it keeps a session that waits for you; and over the accounts a group with
        // sessions of two of them, and right under it a folded one. Then the groups' list open on
        // the nightly report, a new one being named, and the billing's section getting another
        // name on its line.
        let mut grouped = fleet::Agents {
            groups: vec![
                (
                    "Release 2.14".into(),
                    ["49fb7a5e", "7f72630a"].map(String::from).to_vec(),
                ),
                ("Conciliação".into(), vec!["e5f6a7b8".into()]),
            ],
            sections: vec![
                (
                    "Boletos".into(),
                    ["c3d4e5f6", "a1b2c3d4"].map(String::from).to_vec(),
                ),
                (
                    "Agenda".into(),
                    ["767fce90", "0bc17c92"].map(String::from).to_vec(),
                ),
            ],
            closed: ["767fce90", "e5f6a7b8"].map(String::from).to_vec(),
            ..fleet::Agents::default()
        };
        let boletos = fleet::Pick::Group(false, 0);
        let mut shown = agents_view(&fleet_snap, &accounts, &grouped, Some(&boletos));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("agents-groups-140x36", &shown, (140, 36), dir.as_deref());
        let nightly = fleet::Pick::Session(accounts[0].dir.clone(), "5f169b81".into());
        for (name, typed) in [
            ("group-menu-140x36", ""),
            ("group-new-140x36", "Hotfix boleto"),
        ] {
            // On «sem grupo», after the groups; typed, on the new one after it.
            let none = grouped.groups.len();
            let mut open = select::Open::new(none);
            open.typed = typed.into();
            if !typed.is_empty() {
                open.lit = none + 1;
            }
            grouped.grouping = Some(("5f169b81".into(), open));
            let mut shown = agents_view(&fleet_snap, &accounts, &grouped, Some(&nightly));
            (shown.palette, shown.keys) = (tokyo, own());
            picture(name, &shown, (140, 36), dir.as_deref());
        }
        grouped.grouping = None;
        grouped.naming = Some(fleet::Naming {
            top: false,
            at: 0,
            name: crate::field::Field::new("Boletos do banco"),
        });
        let mut shown = agents_view(&fleet_snap, &accounts, &grouped, Some(&boletos));
        (shown.palette, shown.keys) = (tokyo, own());
        shown.question = Some(Question::new(
            "Nomeando «",
            "Boletos",
            "» · Enter dá o nome · Esc o mantém",
        ));
        picture("section-naming-140x36", &shown, (140, 36), dir.as_deref());
        // The billing's section moved down with Shift+↓ on its line, past the report, the whole of
        // it.
        grouped.naming = None;
        grouped.order = ["5f169b81", "c3d4e5f6", "a1b2c3d4", "e5f6a7b8"]
            .map(String::from)
            .to_vec();
        let mut shown = agents_view(&fleet_snap, &accounts, &grouped, Some(&boletos));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("section-move-140x36", &shown, (140, 36), dir.as_deref());
        // The accounts' limits on each account's line, and nowhere, as l chooses.
        for (name, limits) in [
            ("agents-lines-140x36", fleet::Limits::Lines),
            ("agents-hidden-140x36", fleet::Limits::Hidden),
        ] {
            let agents = fleet::Agents {
                limits,
                ..fleet::Agents::default()
            };
            let mut shown = agents_view(&fleet_snap, &accounts, &agents, Some(&waiting));
            (shown.palette, shown.keys) = (tokyo, own());
            picture(name, &shown, (140, 36), dir.as_deref());
        }
        // The fix's shell running past half an hour, its turn over.
        let (_, mut long) = fleet();
        for session in long.sessions.iter_mut().filter(|s| s.id == "c3d4e5f6") {
            session.activity = Activity::LongShell;
        }
        let mut shown = fleet_view(&long, &accounts, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture(
            "agents-long-shell-140x36",
            &shown,
            (140, 36),
            dir.as_deref(),
        );

        // A name being written on its own line, as claude agents renames.
        let mut written = crate::field::Field::new("Redesign da agenda");
        written.cursor = "Redesign da".len();
        let mut shown = fleet_view(&fleet_snap, &accounts, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        shown.renaming = Some(Renaming {
            id: "767fce90",
            dir: &accounts[2].dir,
            name: &written,
        });
        shown.question = Some(Question::new(
            "Renomeando «",
            "Redesign Agendamento",
            "» · Enter renomeia · Esc cancela",
        ));
        picture("rename-agents-140x36", &shown, (140, 36), dir.as_deref());
        // A new session, its folder chosen as a select: the sessions' repositories and their
        // neighbors over the box, the one chosen lit.
        let draft = fleet::Draft {
            prompt: crate::field::Field::new("Adicione um filtro na agenda"),
            folders: [
                "code/portal",
                "code/billing",
                "code/agents",
                "code/legal",
                "app",
            ]
            .into_iter()
            .chain(["code/vitals"])
            .map(|folder| PathBuf::from(format!("/home/ana/{folder}")))
            .collect(),
            field: fleet::Draft::FOLDER,
            open: Some(select::Open::new(0)),
            effort: 4,
            ..fleet::Draft::default()
        };
        let agents = fleet::Agents {
            draft: Some(draft),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &agents, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("new-session-140x36", &shown, (140, 36), dir.as_deref());
        // What it asks on two lines, Alt+Enter between them.
        let lines = fleet::Agents {
            draft: Some(fleet::Draft {
                prompt: crate::field::Field::new(
                    "Adicione um filtro na agenda que mostre só os compromissos da semana de cada \
                     sala, com a cor da sala e o nome de quem marcou, e que lembre o último \
                     filtro escolhido\ne um teste que cubra o filtro vazio",
                ),
                ..fleet::Draft::default()
            }),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &lines, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        picture(
            "new-session-lines-140x36",
            &shown,
            (140, 36),
            dir.as_deref(),
        );
        // Refused by Claude Code, in a folder it does not trust yet: the box stays, what was
        // written in it, and under it what to run before Enter again.
        let refused = fleet::Agents {
            draft: Some(fleet::Draft {
                prompt: crate::field::Field::new("Adicione um filtro na agenda"),
                folders: vec![PathBuf::from("/home/ana/code/legal")],
                account: Some(1),
                ..fleet::Draft::default()
            }),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &refused, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        shown.message = Some(
            "o Claude Code não confia nesta pasta ainda: rode `cd ~/code/legal && \
             CLAUDE_CONFIG_DIR=~/.claude-2 claude`, aceite e dê enter de novo",
        );
        picture(
            "new-session-untrusted-140x36",
            &shown,
            (140, 36),
            dir.as_deref(),
        );
        // Put away with Ctrl+S: the box gone, and space says it opens with what was written.
        let kept = fleet::Agents {
            kept: refused.draft.clone(),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&fleet_snap, &accounts, &kept, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        shown.message = Some("pedido guardado: espaço o abre de novo");
        picture("new-session-kept-140x36", &shown, (140, 36), dir.as_deref());

        // deck updated itself while open: agents-140x36, the footer saying so.
        let mut shown = fleet_view(&fleet_snap, &accounts, Some(&waiting));
        (shown.palette, shown.keys) = (tokyo, own());
        shown.message = Some("deck 0.2.47 instalado: reabra o deck para usar");
        picture("auto-update-140x36", &shown, (140, 36), dir.as_deref());
        // Ctrl+K found by the number of a PR the session worked on.
        let searched = fleet::Agents {
            query: "#4171".into(),
            ..fleet::Agents::default()
        };
        let mut shown = fleet_view(&fleet_snap, &accounts, None);
        (shown.palette, shown.keys, shown.agents) = (tokyo, own(), &searched);
        picture("search-pr-agents-140x36", &shown, (140, 36), dir.as_deref());

        // No session on this computer yet.
        let nothing = Snapshot::default();
        for (name, size) in [("empty-55x13", (55, 13)), ("empty-60x30", (60, 30))] {
            let mut empty = pictured(&nothing);
            empty.palette = tokyo;
            picture(name, &empty, size, dir.as_deref());
        }

        // Claude Code + Antigravity (agy / Gemini) accounts side by side, plus the new-session box
        // switched to agy showing its Gemini model selector.
        let (mut mixed_accounts, mut mixed_snap) = fleet();
        let agy_dir = PathBuf::from("/home/ana/.gemini/antigravity-cli");
        let mut agy = mixed_accounts[0].clone();
        agy.provider = crate::agy::Provider::Agy;
        agy.label = "agy".into();
        agy.dir = agy_dir.clone();
        agy.email = Some("ana@google.dev".into());
        agy.org = Some("Antigravity".into());
        agy.plan = Some("Gemini".into());
        agy.usage = Some(crate::fleet::Usage {
            session: Some(crate::fleet::Window {
                used: 32.0,
                resets_at: Some(NOW + 3 * 3600 + 2100),
            }),
            week: Some(crate::fleet::Window {
                used: 17.0,
                resets_at: Some(NOW + 6 * 86_400 + 22 * 3600),
            }),
            as_of: NOW - 20,
        });
        mixed_accounts = vec![mixed_accounts[0].clone(), agy];
        mixed_snap
            .sessions
            .retain(|s| s.claude_dir == mixed_accounts[0].dir);
        let mut agy_work = Agent::made_up("3ab36954", "Integração agy / Gemini", Activity::Working);
        agy_work.provider = crate::agy::Provider::Agy;
        agy_work.claude_dir = agy_dir.clone();
        agy_work.cwd = PathBuf::from("/home/ana/code/billing");
        agy_work.model = Some("gemini-4-neon".into());
        agy_work.effort = Some("xhigh".into());
        agy_work.tokens = Some(48_000);
        agy_work.subagents = 14_000;
        agy_work.detail = Some("rodando cargo test e validando PRs".into());
        agy_work.updated = NOW - 30;
        agy_work.started = NOW - 900;
        agy_work.prs = vec!["https://github.com/acme/deck/pull/8".into()];
        let mut agy_wait = Agent::made_up("5a7c1354", "Revisão da API", Activity::Waiting);
        agy_wait.provider = crate::agy::Provider::Agy;
        agy_wait.claude_dir = agy_dir.clone();
        agy_wait.cwd = PathBuf::from("/home/ana/code/portal");
        agy_wait.model = Some("gemini-4-carbon".into());
        agy_wait.effort = Some("high".into());
        agy_wait.tokens = Some(29_000);
        agy_wait.needs = Some("Posso abrir o PR com os testes novos?".into());
        agy_wait.updated = NOW - 180;
        agy_wait.started = NOW - 1800;
        mixed_snap.prs.insert(
            "https://github.com/acme/deck/pull/8".into(),
            "APPROVED".into(),
        );
        mixed_snap.sessions.push(agy_work);
        mixed_snap.sessions.push(agy_wait);

        let agy_pick = fleet::Pick::Session(agy_dir, "3ab36954".into());
        let mixed_agents = fleet::Agents {
            together: true,
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&mixed_snap, &mixed_accounts, &mixed_agents, Some(&agy_pick));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("agents-agy-140x36", &shown, (140, 36), dir.as_deref());

        let agy_draft = fleet::Draft {
            prompt: crate::field::Field::new("Adicionar suporte a filtros de workspace no agy"),
            folders: [
                "/home/ana/code/billing",
                "/home/ana/code/portal",
                "/home/ana/code/deck",
            ]
            .map(PathBuf::from)
            .to_vec(),
            account: Some(1),
            model: 0,
            effort: 4,
            field: 3,
            open: Some(select::Open::new(0)),
            ..fleet::Draft::default()
        };
        let agy_agents = fleet::Agents {
            together: true,
            draft: Some(agy_draft),
            ..fleet::Agents::default()
        };
        let mut shown = agents_view(&mixed_snap, &mixed_accounts, &agy_agents, Some(&agy_pick));
        (shown.palette, shown.keys) = (tokyo, own());
        picture("new-session-agy-140x36", &shown, (140, 36), dir.as_deref());
    }

    /// The split of a wide screen, the agent's Claude Code open in deck, the vitals tab, the offer
    /// of vitals, and the help. With `DECK_AGENT=<dir>`, the agent's screen is what a real
    /// `claude attach` wrote, recorded in `<dir>/<width>x<height>` at the size each picture prints
    /// for its room, and vitals' what `vitals` wrote, in `<dir>/vitals-<width>x<height>`.
    #[test]
    #[ignore]
    fn split_pictures() {
        let theme = crate::theme::find("tokyo night").unwrap();
        let tokyo = crate::theme::palette(&THEMES[theme], true);
        let dir = std::env::var_os("DECK_PICTURES").map(PathBuf::from);
        let recorded = std::env::var_os("DECK_AGENT").map(PathBuf::from);
        let (accounts, fleet_snap) = fleet();
        let boleto = fleet::Pick::Session(accounts[0].dir.clone(), "a1b2c3d4".into());
        // The fleet beside the Claude Code of the session chosen, and that Claude Code alone, with
        // the keys.
        for (name, claude, focused, size) in [
            ("split-agents-150x34", true, false, (150, 34)),
            ("mini-agent-93x25", false, true, (93, 25)),
        ] {
            let mut shown = fleet_view(&fleet_snap, &accounts, Some(&boleto));
            (shown.palette, shown.claude, shown.keys) = (tokyo, claude, own());
            let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
            let mut room = Rect::default();
            terminal
                .draw(|frame| room = draw_interactive(frame, &shown).room)
                .unwrap();
            println!(
                "{name}: the agent's room is {} x {}",
                room.width, room.height
            );
            let mut parser = vt100::Parser::new(room.height, room.width, 0);
            if let Some(dir) = &recorded {
                let file = dir.join(format!("{}x{}", room.width, room.height));
                parser.process(&std::fs::read(file).unwrap_or_default());
            }
            shown.agent = Some(AgentPane {
                provider: crate::agy::Provider::Claude,
                screen: parser.screen(),
                name: "boleto vencido",
                focused,
            });
            picture(name, &shown, size, dir.as_deref());
        }
        // Ctrl+R on a session that asks for permission: the footer says deck typed nothing.
        let mut asking = fleet_view(&fleet_snap, &accounts, Some(&boleto));
        (asking.palette, asking.claude, asking.keys) = (tokyo, true, own());
        asking.message =
            Some("não digitei nada em boleto vencido: a tela dela não mostra o prompt vazio");
        let mut parser = vt100::Parser::new(31, 74, 0);
        parser.process(
            " Bash command\r\n rm -r tmp/boletos\r\n Apaga os boletos gerados no teste\r\n\r\n \
             Do you want to proceed?\r\n \x1b[36m❯ 1. Yes\x1b[0m\r\n   2. No\r\n\r\n \
             \x1b[2mesc to cancel\x1b[0m"
                .as_bytes(),
        );
        asking.agent = Some(AgentPane {
            provider: crate::agy::Provider::Claude,
            screen: parser.screen(),
            name: "boleto vencido",
            focused: false,
        });
        picture("split-refused-150x34", &asking, (150, 34), dir.as_deref());
        // Ctrl+R on a session that shows nothing of what was typed: deck does not say it worked.
        asking.message =
            Some("digitei em boleto vencido, mas não consegui confirmar: confira a sessão");
        let mut terminal = Terminal::new(TestBackend::new(150, 34)).unwrap();
        let mut room = Rect::default();
        terminal
            .draw(|frame| room = draw_interactive(frame, &asking).room)
            .unwrap();
        // The session's prompt at the foot of the pane, still under its old name.
        let (rows, cols) = (room.height, usize::from(room.width));
        let (above, below) = ("─".repeat(cols - 17), "─".repeat(cols));
        let mut parser = vt100::Parser::new(rows, room.width, 0);
        parser.process(
            format!(
                "❯ confere os boletos vencidos\r\n\r\n● São 12 boletos, R$ 8.430,00 no total.\
                 \x1b[{};1H{above} boleto vencido ─\r\n❯\u{a0}\r\n{below}\x1b[{};3H",
                rows - 2,
                rows - 1,
            )
            .as_bytes(),
        );
        asking.agent = Some(AgentPane {
            provider: crate::agy::Provider::Claude,
            screen: parser.screen(),
            name: "boleto vencido",
            focused: false,
        });
        picture(
            "split-unconfirmed-150x34",
            &asking,
            (150, 34),
            dir.as_deref(),
        );
        // Narrower, the words of the states give the tabs room on the top line.
        let mut narrow = fleet_view(&fleet_snap, &accounts, Some(&boleto));
        (narrow.palette, narrow.claude, narrow.keys) = (tokyo, true, own());
        picture("split-agents-128x32", &narrow, (128, 32), dir.as_deref());
        let mut help = fleet_view(&fleet_snap, &accounts, None);
        (help.palette, help.help, help.keys) = (tokyo, true, own());
        picture("help-agents-93x25", &help, (93, 25), dir.as_deref());
        // The vitals tab, and without vitals, its tab faded and the offer of it.
        let mut shown = fleet_view(&fleet_snap, &accounts, Some(&boleto));
        (shown.palette, shown.claude, shown.tab) = (tokyo, true, Tab::Vitals);
        let mut terminal = Terminal::new(TestBackend::new(150, 34)).unwrap();
        let mut room = Rect::default();
        terminal
            .draw(|frame| room = draw_interactive(frame, &shown).room)
            .unwrap();
        println!(
            "vitals-150x34: vitals' room is {} x {}",
            room.width, room.height
        );
        let mut parser = vt100::Parser::new(room.height, room.width, 0);
        if let Some(dir) = &recorded {
            let file = dir.join(format!("vitals-{}x{}", room.width, room.height));
            parser.process(&std::fs::read(file).unwrap_or_default());
        }
        shown.term = Some(AgentPane {
            provider: crate::agy::Provider::Claude,
            screen: parser.screen(),
            name: "vitals",
            focused: false,
        });
        picture("vitals-150x34", &shown, (150, 34), dir.as_deref());
        let mut offer = fleet_view(&fleet_snap, &accounts, Some(&boleto));
        (offer.palette, offer.claude) = (tokyo, true);
        (offer.vitals, offer.offer) = (false, Some(false));
        picture("vitals-offer-150x34", &offer, (150, 34), dir.as_deref());
        // A tab of yours, moved before vitals: watch showing the pods, made up as the sessions are.
        let pods = Tab::parse("pods: watch -n 5 kubectl get pods").unwrap();
        let tabs = [Tab::Fleet, pods, Tab::Vitals];
        let mut shown = fleet_view(&fleet_snap, &accounts, Some(&boleto));
        (shown.palette, shown.claude, shown.tab, shown.tabs) = (tokyo, true, pods, &tabs);
        let mut parser = vt100::Parser::new(32, 150, 0);
        parser.process(
            "Every 5.0s: kubectl get pods                                                           \
             ana-desktop: Fri Oct 16 10:42:07 2026\r\n\r\n\
             NAME                                   READY   STATUS             RESTARTS      AGE\r\n\
             portal-web-7d9f8c6b5-2xkqp             1/1     Running            0             3d2h\r\n\
             portal-web-7d9f8c6b5-9vmzt             1/1     Running            0             3d2h\r\n\
             portal-sidekiq-5c8d7f9b4-lq2wd         1/1     Running            2 (5h ago)    3d2h\r\n\
             billing-api-6b7c9d8f5-k8sxh            1/1     Running            0             19h\r\n\
             billing-worker-84f6d5c7b-tz4nq         0/1     CrashLoopBackOff   7 (2m ago)    19h\r\n\
             agenda-web-59d8b7c6f4-hw7pr            1/1     Running            0             6d\r\n\
             redis-0                                1/1     Running            0             12d\r\n\
             postgres-0                             1/1     Running            0             12d\r\n"
                .as_bytes(),
        );
        shown.term = Some(AgentPane {
            provider: crate::agy::Provider::Claude,
            screen: parser.screen(),
            name: "pods",
            focused: false,
        });
        picture("tab-150x34", &shown, (150, 34), dir.as_deref());
        // The tabs' modal: pods chosen, running behind them for 12 minutes, with what it shows;
        // vitals off. Then a new tab's command written, its name left to the program's.
        let logs = Tab::parse("logs: tail -f log/development.log").unwrap();
        let all = [
            (Tab::Fleet, true),
            (pods, true),
            (Tab::Vitals, false),
            (logs, true),
        ];
        let on = super::shown(&all);
        let menu = TabsMenu {
            at: 1,
            ..TabsMenu::default()
        };
        let mut modal = fleet_view(&fleet_snap, &accounts, Some(&boleto));
        (modal.palette, modal.claude, modal.tabs, modal.all) = (tokyo, true, &on, &all);
        (modal.tabs_menu, modal.glimpse) = (Some(&menu), Some(parser.screen()));
        modal.running = vec![(pods, NOW - 12 * 60)];
        picture("tabs-118x30", &modal, (118, 30), dir.as_deref());
        let new = TabsMenu {
            at: all.len(),
            focus: TabField::Command,
            command: crate::field::Field::new("lazygit"),
            ..TabsMenu::default()
        };
        modal.tabs_menu = Some(&new);
        picture("tabs-new-118x30", &modal, (118, 30), dir.as_deref());
        // ttyd, the beta: off in the tabs' modal until turned on there; then its tab, off and on,
        // with the page Tailscale publishes.
        let all = [(Tab::Fleet, true), (Tab::Vitals, true), (Tab::Ttyd, false)];
        let on = super::shown(&all);
        let menu = TabsMenu {
            at: 2,
            ..TabsMenu::default()
        };
        let mut modal = fleet_view(&fleet_snap, &accounts, Some(&boleto));
        (modal.palette, modal.claude, modal.tabs, modal.all) = (tokyo, true, &on, &all);
        modal.tabs_menu = Some(&menu);
        picture("tabs-ttyd-118x30", &modal, (118, 30), dir.as_deref());
        let tabs = [Tab::Fleet, Tab::Vitals, Tab::Ttyd];
        let off = crate::ttyd::State {
            installed: true,
            ..Default::default()
        };
        let on = crate::ttyd::State {
            on: true,
            address: Some("https://ana-desktop.tail1a2b3c.ts.net:8443".into()),
            ..off.clone()
        };
        let alone = crate::ttyd::State {
            on: true,
            ..off.clone()
        };
        let old = crate::ttyd::State {
            old: true,
            ..on.clone()
        };
        let publish = crate::ttyd::State {
            publish: Some(
                "sudo tailscale serve --bg --tls-terminated-tcp=8443 \
                 unix:/run/user/1000/deck-ttyd/ttyd.sock"
                    .into(),
            ),
            ..alone.clone()
        };
        for (name, state) in [
            ("ttyd-publish-118x30", &publish),
            ("ttyd-118x30", &off),
            ("ttyd-on-118x30", &on),
            ("ttyd-alone-118x30", &alone),
            ("ttyd-old-118x30", &old),
        ] {
            let mut shown = fleet_view(&fleet_snap, &accounts, Some(&boleto));
            (shown.palette, shown.claude, shown.tab, shown.tabs) = (tokyo, true, Tab::Ttyd, &tabs);
            shown.ttyd = Some(state);
            picture(name, &shown, (118, 30), dir.as_deref());
        }

        // Ctrl+P on a session, with deck's own keys: the commands, most without a key, and Tab,
        // which gives the one chosen the key pressed next, as the footer then asks.
        let mut app = crate::App::new(crate::saved::Saved { dir: None }, Some(theme));
        app.truecolor = true;
        // vitals installed, as in the other pictures.
        app.vitals = Some(PathBuf::from("vitals"));
        app.accounts = accounts.clone();
        app.set(fleet().1);
        app.picked = Some(boleto.clone());
        let key = |code| ratatui::crossterm::event::KeyEvent::new(code, KeyModifiers::NONE);
        app.press(ratatui::crossterm::event::KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL,
        ));
        picture(
            "keys-commands-118x30",
            &app.view(),
            (118, 30),
            dir.as_deref(),
        );
        for c in "renomear".chars() {
            app.press(key(KeyCode::Char(c)));
        }
        app.press(key(KeyCode::Tab));
        picture(
            "keys-binding-118x30",
            &app.view(),
            (118, 30),
            dir.as_deref(),
        );
        // Ctrl+D, deck's own commands, the same in every tab.
        app.press(key(KeyCode::Esc));
        app.press(key(KeyCode::Esc));
        app.press(ratatui::crossterm::event::KeyEvent::new(
            KeyCode::Char('d'),
            KeyModifiers::CONTROL,
        ));
        picture(
            "deck-commands-118x30",
            &app.view(),
            (118, 30),
            dir.as_deref(),
        );
    }

    /// Prints a screen and, with a folder, saves it there in SVG.
    fn picture(name: &str, view: &View, size: (u16, u16), dir: Option<&std::path::Path>) {
        let buffer = render(view, size);
        println!("{name}\n{}", cerne::snapshot::text(&buffer));
        if let Some(dir) = dir {
            let path = dir.join(format!("{name}.svg"));
            std::fs::write(path, cerne::snapshot::svg(&buffer)).unwrap();
        }
    }
}
