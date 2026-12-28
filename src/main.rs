//! deck: every Claude Code and Antigravity (`agy` / Gemini) session of every account on this
//! computer, in the terminal. Who waits for you, who works and on which pull requests, how much of
//! each account's limits went, and each session's own CLI, opened inside deck.

mod agents;
mod agy;
mod embed;
mod field;
mod fleet;
mod keys;
mod links;
mod moves;
mod saved;
mod scan;
mod search;
mod theme;
mod ttyd;
mod ui;
mod update;

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::{Backend, ClearType, CrosstermBackend, TestBackend, WindowSize};
use ratatui::buffer::Cell;
use ratatui::crossterm::cursor::{Hide, Show};
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::terminal::{EndSynchronizedUpdate, EnterAlternateScreen, enable_raw_mode};
use ratatui::layout::{Position, Rect, Size};

use saved::Saved;
use scan::{Scanner, Snapshot};
use theme::{Picker, THEMES};
use ui::fleet::{Notice, Pick};

const RESCAN: Duration = Duration::from_secs(2);
/// How long the stop key, pressed once, waits for the second press.
const ARM: Duration = Duration::from_secs(3);

/// The stop key pressed once: the agent it asked about, how it goes, and when.
struct Armed {
    id: String,
    name: String,
    target: agents::Stop,
    /// What the killed list keeps of it, for X to bring it back: none for Codex.
    dead: Option<saved::Dead>,
    at: Instant,
}
/// How long the selection rests on an agent before the wide screen opens its Claude Code beside
/// the list: moving through the list starts no `claude attach` for each line it passes.
const FOLLOW: Duration = Duration::from_millis(300);

const HELP: &str = "\
deck: as sessões do Claude Code e do agy (Gemini) de todas as contas desta máquina

Uso: deck [--claude-dir <pasta>]... [--agy-dir <pasta>]... [--theme <nome>] [--list-themes]
            [--print | --svg <arquivo>]
     deck update [--check] [--quiet]
     deck keys [<tecla> <ação|null> [aba]]
     deck --version

  --claude-dir <pasta>  lê só esta pasta do Claude Code (repetível); sem nenhuma opção de
                        pasta, lê $CLAUDE_CONFIG_DIR, ~/.claude, ~/.claude-* e o agy
                        (o Ctrl+D tira o agy)
  --agy-dir <pasta>     lê esta pasta do Antigravity CLI / Gemini (repetível; sinônimo:
                        --gemini-dir); sem ela, lê $ANTIGRAVITY_APP_DATA_DIR e
                        ~/.gemini/antigravity-cli*
  --theme <nome>        tema de cores, como tokyo-night, dracula ou gruvbox; fica salvo
  --links <modo>        browser abre nesta máquina (padrão); terminal mostra links para
                        Ctrl+clique no terminal local. Fica salvo por máquina.
  --list-themes         lista os temas e sai
  --print               imprime uma tela e sai (tamanho de $COLUMNS x $LINES)
  --svg <arquivo>       como --print, mas grava a tela em SVG, com as cores do tema
  update                baixa a versão mais nova do deck, com o curl, e a instala por cima
                        deste; sem release para esta máquina, a compila com o cargo
  update --check        só diz se há uma versão mais nova; o deck aberto também confere,
                        de hora em hora, e se atualiza sozinho (o Ctrl+D desliga)
  update --quiet        o mesmo que ele roda: sem perguntar nada e, se compilar, na
                        prioridade mais baixa
  keys                  lista os comandos e as teclas deles; com <tecla> <ação>, define uma
  -V, --version         mostra a versão deste deck

Teclas: ↑↓/jk mover · Enter abre dentro do deck o Claude Code da sessão (o claude attach
dela: as teclas vão para ele até Ctrl+Z ou Ctrl+], que voltam ao deck com ele aberto; Tab volta
a ele, Esc o fecha e a sessão segue rodando; de 120 x 30 para cima, ele acompanha a seleção, sem
as teclas, quando ela para numa sessão) · Esc volta um passo · Ctrl+P os comandos da seleção ·
Ctrl+K buscar sessões · 1 2 3 as abas · c o Claude Code ao lado ou a lista sozinha · Ctrl+X duas
vezes mata a sessão e a tira do claude agents, e X mostra as mortas e traz uma de volta · ? as
teclas · q sair.
Os outros comandos têm a tecla deles: os da seleção (renomear, grupos, filtros…) o Ctrl+P mostra,
e os do deck (abas, tema, configurações…) o Ctrl+D. Tab num deles, e a tecla seguinte passa a ser
dele, na aba em que você está; as do deck todo (app:) valem em todas.

Comandos: deck keys lista cada um com a tecla que tem em cada aba e a que vem no deck; deck keys
<tecla> <ação> [aba] define, como deck keys shift+l agents:limits, e deck keys <tecla> null [aba]
desliga. Elas ficam em ~/.config/deck/keybindings.json, no formato do ~/.claude/keybindings.json
do Claude Code, que um agente também edita: os contextos são as abas (Global vale em todas,
Agents e Vitals só na sua), e a mesma tecla pode fazer uma coisa em cada aba. Os decks abertos o
releem a cada 2 s.

Abas: 1 agents, 2 vitals. A aba agents mostra as contas do Claude Code que o deck lê, quem está
logado, o plano e quanto foi do limite de 5 horas e da semana, e as sessões de todas elas, as
que esperam você primeiro. Enter abre a sessão aqui, na conta dela, e numa conta, o claude
agents dela; Ctrl+X duas vezes mata a sessão e a tira do claude agents; pelo Ctrl+P, ou pela
tecla que você der, renomeá-la ou abrir o PR dela. O uso vem do mesmo endereço que o
/usage do Claude Code pergunta, com o login de cada conta, só enquanto a aba está aberta: o
deck nunca grava o login (um vencido, o claude auth status da conta renova) e o passa ao curl
pela entrada padrão. A aba vitals roda dentro do deck o vitals do PATH, que segue medindo
atrás das outras abas: Enter e Tab lhe passam as teclas, e Ctrl+Z as devolve. Sem ele, o 2
pergunta se você quer instalá-lo, e o y roda
cargo install --locked --git https://github.com/victorlcampos/vitals --rev 83daf18f4092e33fcc21c836c485b51c781438eb.

Suas abas: o + depois das abas, ou Abas no Ctrl+D, abre o modal das abas, com as teclas ou o
mouse: cria uma aba com um comando do terminal, que roda nela como o vitals (htop, ou pods: watch
kubectl get pods, que dá o nome pods à aba), liga e desliga cada uma, as do deck também, muda a
ordem de todas, edita e tira as suas. Uma aba desligada some da linha de cima e não roda nem gasta
nada. Tudo fica em ~/.config/deck/tabs, uma aba por linha, um - antes das desligadas, que você
também edita.

Atualizar: cada merge na main publica uma versão, com uma tag vX.Y.Z e, minutos depois, uma
release com o deck pronto para Linux e Windows x86_64. Neles, a versão mais nova é a da última
release, que o deck update baixa com o curl e confere pelo SHA-256 dela. Em outro sistema, sem
o curl, ou quando o deck da release não roda aqui (glibc anterior à 2.34), a mais nova é a tag
mais alta, que o deck update compila com o git e o cargo desta máquina (cargo install --git --tag
--locked). O deck novo só entra no lugar deste depois de dizer a versão nova; se algo falhar,
este fica como está. $DECK_REPO troca o repositório e compila dele (o padrão é
https://github.com/Casadororo/deck.git).

O tema (ou --theme), a aba, o painel de detalhes (escondido até você mostrá-lo), o Claude Code ao
lado da lista (escondido até o c) e as teclas ficam salvos em ~/.config/deck/, ou em
$XDG_CONFIG_HOME/deck/; --print e --svg não gravam nada.";

/// Rows that Page Up and Page Down move in the theme list.
const PAGE: usize = 10;

/// A new name for an agent, or a session, being written on its own line.
struct RenameDraft {
    provider: agy::Provider,
    id: String,
    dir: PathBuf,
    old: String,
    name: field::Field,
}

/// The pull requests of the selection in a menu, P: what they are of, and the one chosen.
struct PrsMenu {
    /// `do card #101`, `da sessão relatório`, `da coluna DOING`.
    of: String,
    links: Vec<String>,
    selected: usize,
}

/// The agents Ctrl+X killed, X, the last first, and the one chosen.
struct KilledMenu {
    dead: Vec<saved::Dead>,
    selected: usize,
}

struct App {
    /// The tab shown: the fleet of Claude Code accounts, vitals, or one of yours.
    tab: ui::Tab,
    /// The Claude Code accounts deck reads, as the fleet last read them, and its line chosen.
    accounts: Vec<fleet::Account>,
    picked: Option<Pick>,
    /// The agents tab's lines as the last repick saw them: where a line that left was.
    picks: Vec<Pick>,
    /// Reads the accounts while the fleet shows; none in a test or a picture of the screen.
    reader: Option<fleet::Reader>,
    /// Asks GitHub the states of the pull requests still open; none in a test or a picture of
    /// the screen, which show Claude Code's cache.
    watch: Option<moves::Watch>,
    /// Asks GitHub what the PRs menu says of each pull request; none in a test or a picture of
    /// the screen, where the menu says it reads.
    infos: Option<moves::Asked<String, moves::Info>>,
    prs_menu: Option<PrsMenu>,
    /// The agents tab's filters, order, columns and what is open over its list.
    agents: ui::fleet::Agents,
    /// What deck tells in a corner until you open it, dismiss it, or it stops being true: a
    /// session that started waiting for you, a pull request reviewed. The newest last.
    notices: Vec<Notice>,
    /// The sessions that waited for you at the last reading: none before the first, so that deck
    /// opening shows no notice.
    waited: Option<std::collections::HashSet<String>>,
    /// The terminal's bell, due for a notice.
    bell: bool,
    /// How a session of the agents tab starts or comes back: `claude`, or what a test runs.
    run: fn(agents::Session) -> Result<String, String>,
    settings: Option<usize>,
    starting: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    stopping: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// The stop key pressed once, waiting for the second.
    armed: Option<Armed>,
    /// The agent being killed, for the killed list once `claude rm` says it went.
    dying: Option<saved::Dead>,
    killed: Option<KilledMenu>,
    /// The session of the killed list coming back, which leaves it once it came.
    recovering: Option<String>,
    snap: Snapshot,
    message: Option<String>,
    tick: usize,
    /// Index into `THEMES`.
    theme: usize,
    truecolor: bool,
    picker: Option<Picker>,
    /// The details panel of the selection, hidden until `d` shows it.
    details: bool,
    /// The commands of the selection, while Ctrl+P lists them.
    commands: Option<search::Commands>,
    /// Where the theme, the tab, the details panel and the agents' order are kept between runs.
    saved: Saved,
    /// The agent's Claude Code or `agy` opened with Enter, live inside deck.
    embed: Option<embed::Embed>,
    /// Live `agy --conversation` panes parked in the background so switching to another
    /// conversation or pressing `Esc` never kills an active `agy` process/turn.
    agy_embeds: HashMap<(PathBuf, String), embed::Embed>,
    /// The `vitals` on the PATH as deck opened, or the one installed since: its tab runs it.
    vitals: Option<PathBuf>,
    /// Every tab, as `tabs` in deck's folder lists them, and whether it is on; the ones on, in the
    /// order the top line shows them; and what the file said when deck last read or wrote it. A
    /// tab off costs nothing: its terminal closes, and the agents' readings stop.
    all: Vec<(ui::Tab, bool)>,
    tabs: Vec<ui::Tab>,
    tabs_read: String,
    /// The terminal of each terminal tab, vitals and yours, from the first time the tab shows; it
    /// keeps running behind the other tabs, as vitals measures for its graphs, until deck quits
    /// or the tab goes.
    terms: HashMap<ui::Tab, embed::Embed>,
    /// The tabs' modal, while open.
    tabs_menu: Option<ui::TabsMenu>,
    /// The modal that offers to install vitals, while open.
    offer: bool,
    /// What `cargo install` answers, while it installs vitals.
    installing: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    /// ttyd's service, read each time its tab shows and after Enter turns it on or off.
    ttyd: Option<ttyd::State>,
    /// What deck says once it updated itself, while it looks for a newer version.
    updating: Option<std::sync::mpsc::Receiver<String>>,
    /// Where an agent's Claude Code shows, as the last frame laid it out: the size it opens in.
    room: Rect,
    /// Whether the last frame was the wide one, whose agent pane follows the selection.
    split: bool,
    /// The agent under the selection that the wide screen's pane follows, and since when: its
    /// Claude Code opens once the selection rests there. No time once it opened, or Esc closed it,
    /// until the selection moves on.
    follow: (Option<String>, Option<Instant>),
    /// How a Claude Code starts in deck, with its arguments, its id and name and its account:
    /// `claude attach <id>`, an account's `claude agents`, or what a test runs.
    attach: Start,
    /// `c`, saved: the agent's Claude Code in the bar beside the list; off, the list alone at any
    /// size, as in a narrow tmux pane.
    claude: bool,
    /// Every key, over the screen, until the next key.
    help: bool,
    /// The keys of the commands: deck's, and the ones set in keybindings.json over them, read
    /// again with the disk.
    keys: keys::Keys,
    /// A new name for an agent, or a session, being written.
    rename: Option<RenameDraft>,
}

/// How an agent CLI starts in deck: `claude <args>` or `agy <args>`, its id and name, the
/// account folder, optional working directory, and the size of its terminal.
type Start = fn(
    agy::Provider,
    &[&str],
    &str,
    &str,
    &Path,
    Option<&Path>,
    (u16, u16),
) -> io::Result<embed::Embed>;

/// What is left for the loop to do after a key has changed the app.
#[derive(Debug, PartialEq)]
enum Next {
    Draw,
    Quit,
    /// Read the disk now instead of waiting.
    Rescan,
    /// These links in the browser: pull requests.
    Open(Vec<String>),
    Stop(agents::Stop),
    /// vitals, built by this machine's cargo.
    Install,
}

impl App {
    /// The app as deck opens: in the saved theme, tab, details panel and Claude Code beside the
    /// list, unless the command line chose the theme.
    fn new(saved: Saved, theme: Option<usize>) -> Self {
        let claude = saved.claude();
        let tabs_read = saved.read("tabs").unwrap_or_default();
        let all = ui::parse_tabs(&tabs_read);
        let tabs = shown(&all, ttyd::inside());
        Self {
            tab: saved.tab(&tabs),
            all,
            tabs,
            tabs_read,
            terms: HashMap::new(),
            tabs_menu: None,
            accounts: Vec::new(),
            picked: None,
            picks: Vec::new(),
            reader: None,
            watch: None,
            infos: None,
            prs_menu: None,
            agents: ui::fleet::Agents {
                order: saved.order(),
                columns: saved.columns(),
                quiet: saved.quiet(),
                hide_leme: saved.hide_leme(),
                limits: saved.limits(),
                recent: saved.recent(),
                together: saved.together(),
                groups: saved.groups(),
                sections: saved.sections(),
                closed: saved.closed(),
                ..ui::fleet::Agents::default()
            },
            notices: Vec::new(),
            waited: None,
            bell: false,
            run: |session| session.run(),
            armed: None,
            rename: None,
            starting: None,
            stopping: None,
            dying: None,
            killed: None,
            recovering: None,
            snap: Snapshot::default(),
            message: None,
            tick: 0,
            theme: theme.or_else(|| saved.theme()).unwrap_or(0),
            truecolor: theme::truecolor_from_env(),
            picker: None,
            details: saved.details(),
            commands: None,
            keys: keys::Keys::read(&saved),
            saved,
            embed: None,
            agy_embeds: HashMap::new(),
            vitals: None,
            offer: false,
            installing: None,
            ttyd: None,
            updating: None,
            room: Rect::new(0, 0, 80, 24),
            split: false,
            follow: (None, None),
            attach: |provider, args, id, name, dir, cwd, size| match provider {
                agy::Provider::Claude => {
                    embed::Embed::claude(args, id, name, dir, is_default_dir(dir), size)
                }
                agy::Provider::Agy => embed::Embed::agy(args, id, name, dir, cwd, size),
            },
            claude,
            help: false,
            settings: None,
        }
    }

    fn view(&self) -> ui::View<'_> {
        ui::View {
            renaming: self.rename.as_ref().map(|draft| ui::Renaming {
                id: &draft.id,
                dir: &draft.dir,
                name: &draft.name,
            }),
            tab: self.tab,
            accounts: &self.accounts,
            picked: self.picked.as_ref(),
            agents: &self.agents,
            notices: &self.notices,
            snap: &self.snap,
            message: self.message.as_deref(),
            tick: self.tick,
            palette: theme::palette(&THEMES[self.theme], self.truecolor),
            truecolor: self.truecolor,
            picker: self.picker.as_ref(),
            details: self.details,
            commands: self.commands.as_ref(),
            menu: self.settings.map(|selected| {
                let active = self.saved.links();
                ui::Menu {
                    title: "Configurações · abertura de links".into(),
                    items: [
                        (links::Mode::Browser, "Navegador nesta máquina (padrão)"),
                        (
                            links::Mode::Terminal,
                            "Link no terminal · Ctrl+clique abre na sua máquina local",
                        ),
                    ]
                    .into_iter()
                    .map(|(mode, label)| {
                        format!("{} {label}", if mode == active { "✓" } else { "○" })
                    })
                    .collect(),
                    selected,
                    help: self
                        .message
                        .clone()
                        .unwrap_or_else(|| "↑↓ escolher · Enter aplica e salva · Esc volta".into()),
                }
            }),
            question: self
                .commands
                .as_ref()
                .filter(|commands| commands.binding)
                .and_then(|commands| {
                    let search::Run::Action(action) = commands.current()?.run else {
                        return None;
                    };
                    Some(ui::Question::new(
                        "Aperte a tecla para «",
                        action.said(),
                        "» · Backspace a deixa sem tecla · Esc cancela",
                    ))
                })
                .or_else(|| {
                    let draft = self.rename.as_ref()?;
                    Some(ui::Question::new(
                        "Renomeando «",
                        &draft.old,
                        "» · Enter renomeia · Esc cancela",
                    ))
                })
                .or_else(|| {
                    let naming = self.agents.naming.as_ref()?;
                    let list = if naming.top {
                        &self.agents.groups
                    } else {
                        &self.agents.sections
                    };
                    Some(ui::Question::new(
                        "Nomeando «",
                        &list.get(naming.at)?.0,
                        "» · Enter dá o nome · Esc o mantém",
                    ))
                })
                .or_else(|| {
                    let armed = self.armed.as_ref()?;
                    let key = self.keys.label(keys::Action::Stop, self.tab);
                    let key = key.unwrap_or_else(|| "Ctrl+X".into());
                    Some(ui::Question::new(
                        &format!("{key} de novo para matar «"),
                        &armed.name,
                        "» e tirá-lo da lista",
                    ))
                }),
            // The agent's Claude Code is not on a terminal tab.
            agent: self
                .embed
                .as_ref()
                .filter(|_| !self.tab.terminal())
                .map(|embed| ui::AgentPane {
                    provider: embed.provider,
                    screen: embed.screen(),
                    name: &embed.name,
                    focused: embed.focused,
                }),
            vitals: self.vitals.is_some(),
            tabs: &self.tabs,
            tabs_menu: self.tabs_menu.as_ref(),
            killed: self.killed.as_ref().map(|menu| ui::Killed {
                dead: &menu.dead,
                selected: menu.selected,
            }),
            prs: self.prs_menu.as_ref().map(|menu| ui::Prs {
                of: &menu.of,
                links: &menu.links,
                known: self.infos.as_ref().map(|infos| &infos.known),
                selected: menu.selected,
            }),
            all: &self.all,
            running: self
                .terms
                .iter()
                .map(|(tab, pane)| (*tab, pane.since))
                .collect(),
            glimpse: self
                .tabs_menu
                .as_ref()
                .and_then(|menu| self.all.get(menu.at))
                .and_then(|(tab, _)| self.terms.get(tab))
                .map(embed::Embed::screen),
            term: self.terms.get(&self.tab).map(|pane| ui::AgentPane {
                provider: pane.provider,
                screen: pane.screen(),
                name: &pane.name,
                focused: pane.focused,
            }),
            offer: self.offer.then_some(self.installing.is_some()),
            ttyd: self.ttyd.as_ref(),
            claude: self.claude,
            help: self.help,
            keys: &self.keys,
        }
    }

    /// The theme list, as in vitals: moving tries each theme, Enter keeps and saves it, Esc goes
    /// back to the one before, typing filters.
    fn picker_key(&mut self, key: KeyEvent) {
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => {
                self.theme = picker.original;
                self.picker = None;
                return;
            }
            KeyCode::Enter if picker.current().is_some() => {
                self.picker = None;
                self.message = self.saved.save_theme(self.theme).err();
                return;
            }
            _ => {
                if list_key(
                    key,
                    &mut picker.query,
                    &mut picker.selected,
                    picker.matches.len(),
                ) {
                    picker.filter();
                }
            }
        }
        if let Some(theme) = picker.current() {
            self.theme = theme;
        }
    }

    /// The keys of the commands Ctrl+P lists, or Ctrl+D: Enter presses the one selected, and Tab
    /// asks for a key for it, in its line.
    fn commands_key(&mut self, key: KeyEvent) -> Next {
        let Some(commands) = self.commands.as_mut() else {
            return Next::Draw;
        };
        // The key after Tab becomes the command's, kept in keybindings.json: in this tab, unless
        // the command is deck's own. The list stays, with the command's key as it is now.
        if std::mem::take(&mut commands.binding) {
            if let Some(search::Run::Action(action)) = commands.current().map(|command| command.run)
            {
                let home = action.home(Some(self.tab));
                let said = match key.code {
                    KeyCode::Esc => Ok(format!("«{}» continua como estava", action.said())),
                    KeyCode::Backspace => keys::unbind(&self.saved, action, self.tab),
                    _ => keys::bind(&self.saved, keys::Stroke::of(key), Some(action), home),
                };
                self.message = Some(said.unwrap_or_else(|error| error));
                self.keys = keys::Keys::read(&self.saved);
                self.refresh_commands();
            }
            return Next::Draw;
        }
        // The other list's key, out of what is typed, opens it in this one's place; this one's
        // closes it.
        let typed =
            matches!(key.code, KeyCode::Char(_)) && !key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(action @ (keys::Action::Commands | keys::Action::DeckCommands)) =
            self.keys.action(key, self.tab).filter(|_| !typed)
        {
            let deck = action == keys::Action::DeckCommands;
            self.commands = (deck != commands.deck)
                .then(|| search::Commands::new(self.command_list(deck), deck));
            return Next::Draw;
        }
        match key.code {
            KeyCode::Esc => self.commands = None,
            KeyCode::Enter => {
                if let Some(run) = commands.current().map(|command| command.run) {
                    self.commands = None;
                    return match run {
                        search::Run::Key(key) => self.press(key),
                        search::Run::Action(action) => self.act(action),
                    };
                }
            }
            // Tab: the next key pressed becomes the command's.
            KeyCode::Tab => match commands.current().map(|command| command.run) {
                Some(search::Run::Action(_)) => commands.binding = true,
                Some(search::Run::Key(_)) => {
                    self.message = Some("essa tecla é do próprio deck".into())
                }
                None => {}
            },
            _ => {
                if list_key(
                    key,
                    &mut commands.query,
                    &mut commands.selected,
                    commands.matches.len(),
                ) {
                    commands.filter();
                }
            }
        }
        Next::Draw
    }

    /// The commands again, with each one's key as it is now, keeping what is typed and the one
    /// selected.
    fn refresh_commands(&mut self) {
        let Some(old) = self.commands.take() else {
            return;
        };
        let mut fresh = search::Commands::new(self.command_list(old.deck), old.deck);
        fresh.query = old.query;
        fresh.filter();
        fresh.selected = old.selected.min(fresh.matches.len().saturating_sub(1));
        self.commands = Some(fresh);
    }

    /// Each command with its key in the tab, if it has one: for Ctrl+P, what the open tab can do
    /// where its selection is; for Ctrl+D (`deck`), deck's own, the same in every tab.
    fn command_list(&self, deck: bool) -> Vec<search::Command> {
        if deck {
            let mut list = self.first_commands();
            list.extend(self.last_commands());
            return list;
        }
        match self.tab {
            ui::Tab::Fleet => self.fleet_commands(),
            tab => self.term_commands(tab),
        }
    }

    /// A terminal tab's command: entering it; ttyd's, turning it on or off.
    fn term_commands(&self, tab: ui::Tab) -> Vec<search::Command> {
        let enter = search::Run::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let said = match tab {
            ui::Tab::Ttyd if self.ttyd.as_ref().is_some_and(|state| state.on) => {
                "Desligar o ttyd".into()
            }
            ui::Tab::Ttyd => "Ligar o ttyd: o deck no navegador de outro computador".into(),
            _ => format!("Entrar no {}", tab.name()),
        };
        vec![self.command(said, enter)]
    }

    /// ttyd's service turned off if it runs, on if not, with deck as it runs now; then read again.
    fn switch_ttyd(&mut self) {
        let done = if self.ttyd.as_ref().is_some_and(|state| state.on) {
            ttyd::turn_off()
        } else {
            let dir = self.saved.dir.clone();
            let dir = dir.ok_or("sem HOME, o deck não tem pasta para o serviço".to_string());
            std::env::current_exe()
                .map_err(|error| format!("o deck não achou o próprio programa: {error}"))
                .and_then(|deck| ttyd::turn_on(&deck, &dir?))
        };
        let state = ttyd::read();
        self.message = Some(match done {
            Err(error) => error,
            Ok(()) if state.on => match &state.address {
                Some(address) => format!("ttyd ligado: abra {address} no outro computador"),
                None => "ttyd ligado, sem endereço: falta o Tailscale publicar a página".into(),
            },
            Ok(()) => "ttyd desligado".into(),
        });
        self.ttyd = Some(state);
    }

    /// A command for Ctrl+P or Ctrl+D: what it says, what it does, and its key in the tab, if it
    /// has one.
    fn command(&self, label: String, run: search::Run) -> search::Command {
        let hint = match run {
            search::Run::Action(action) => self.keys.label(action, self.tab).unwrap_or_default(),
            search::Run::Key(key) => keys::Stroke::of(key).label(),
        };
        search::Command { label, hint, run }
    }

    /// The fleet's commands: open the account's `claude agents`, or the session, and what deck
    /// does with a session as with any agent.
    fn fleet_commands(&self) -> Vec<search::Command> {
        use keys::Action as A;
        use search::Run;
        let mut list = Vec::new();
        let mut add = |label: String, run| list.push(self.command(label, run));
        let enter = Run::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let agent = self.target();
        let picked = self
            .picked
            .as_ref()
            .and_then(|pick| ui::fleet::find(&self.accounts, &self.snap.sessions, pick));
        match picked {
            Some((account, None)) => {
                let label = match account.provider {
                    agy::Provider::Claude => {
                        format!("Abrir o claude agents da conta {}", account.label)
                    }
                    agy::Provider::Agy => {
                        format!("Abrir o agy agentview ({})", account.label)
                    }
                };
                add(label, enter);
            }
            Some((account, Some(session))) if session.background => {
                let acct = match account.provider {
                    agy::Provider::Claude => format!("conta {}", account.label),
                    agy::Provider::Agy => account.label.clone(),
                };
                add(format!("Abrir a sessão {} ({acct})", session.name), enter);
            }
            _ => {}
        }
        // On a group's line, or a section's: folding it, its name, and its level.
        if let Some(&Pick::Group(top, at)) = self.picked.as_ref() {
            let list = if top {
                &self.agents.groups
            } else {
                &self.agents.sections
            };
            if let Some((name, ids)) = list.get(at) {
                let what = if top { "o grupo" } else { "a seção" };
                let fold = if ui::fleet::folded(&self.agents, ids) {
                    "Abrir"
                } else {
                    "Recolher"
                };
                add(format!("{fold} {what} «{name}»"), enter);
                add(format!("Renomear {what} «{name}»"), Run::Action(A::Rename));
                add(format!("Subir {what} «{name}»"), Run::Action(A::MoveUp));
                add(format!("Descer {what} «{name}»"), Run::Action(A::MoveDown));
                if top {
                    add(
                        format!("Devolver o grupo «{name}» aos repositórios, como seção"),
                        Run::Action(A::Demote),
                    );
                } else {
                    add(
                        format!("Promover a seção «{name}» a grupo, no alto da lista"),
                        Run::Action(A::Promote),
                    );
                }
            }
        }
        match self.notices.last() {
            Some(Notice::Waiting { name, .. }) => add(
                format!("Abrir a sessão {name}, que espera você"),
                Run::Action(A::Notice),
            ),
            Some(Notice::Reviewed { title, .. }) => add(
                format!("Abrir o PR «{title}», que recebeu revisão"),
                Run::Action(A::Notice),
            ),
            None => {}
        }
        add("Criar uma sessão nova".into(), Run::Action(A::New));
        let agents = &self.agents;
        let waiting = if agents.waiting {
            "Filtrar: todas as sessões, não só as que esperam você"
        } else {
            "Filtrar: só as sessões que esperam você"
        };
        add(waiting.into(), Run::Action(A::FilterWaiting));
        let quiet = if agents.quiet { "mostrar" } else { "esconder" };
        add(
            format!("Filtrar: {quiet} as sessões ociosas e paradas"),
            Run::Action(A::FilterQuiet),
        );
        if self.snap.sessions.iter().any(scan::Agent::of_leme) {
            let leme = if agents.hide_leme {
                "mostrar"
            } else {
                "esconder"
            };
            add(
                format!("Filtrar: {leme} as sessões do leme"),
                Run::Action(A::FilterLeme),
            );
        }
        add(
            agents.recent.next().said().into(),
            Run::Action(A::FilterRecent),
        );
        let together = if agents.together {
            "Agrupar as sessões por conta e pasta"
        } else {
            "Agrupar as sessões só por pasta, com as contas juntas"
        };
        add(together.into(), Run::Action(A::Together));
        add(agents.limits.next().said().into(), Run::Action(A::Limits));
        let at = agents
            .account
            .as_ref()
            .and_then(|dir| self.accounts.iter().position(|account| account.dir == *dir));
        let account = match self.accounts.get(at.map_or(0, |at| at + 1)) {
            Some(account) => format!(
                "Filtrar por conta: só as sessões da conta {}",
                account.label
            ),
            None => "Filtrar por conta: as sessões de todas as contas".into(),
        };
        add(account, Run::Action(A::FilterAccount));
        add(
            "Editar as colunas das sessões: quais e em que ordem".into(),
            Run::Action(A::Columns),
        );
        if let Some(agent) = agent {
            match agent.limited {
                Some(at) if at > scan::now() => {
                    let scheduled = agents.resumes.iter().any(|(id, _)| *id == agent.id);
                    let said = if scheduled {
                        format!("Cancelar a retomada da sessão {}", agent.name)
                    } else {
                        format!(
                            "Retomar a sessão {} quando o limite zerar, às {}",
                            agent.name,
                            ui::fleet::clock(at)
                        )
                    };
                    add(said, Run::Action(A::Resume));
                }
                Some(_) => add(
                    format!("Retomar a sessão {} agora, com “continue”", agent.name),
                    Run::Action(A::Resume),
                ),
                None if agent.activity == scan::Activity::Gone && agent.background => add(
                    format!("Reabrir a sessão {}", agent.name),
                    Run::Action(A::Resume),
                ),
                None => {}
            }
            if !agent.prs.is_empty() {
                let label = match agent.prs.len() {
                    1 => format!("Abrir o PR da sessão {}", agent.name),
                    n => format!("Abrir os {n} PRs da sessão {}", agent.name),
                };
                add(label, Run::Action(A::Pr));
                add(
                    "Ver os PRs da sessão: estado, checks e revisão".into(),
                    Run::Action(A::Prs),
                );
            }
            if agent.killable() {
                add(
                    format!("Matar a sessão {}", agent.name),
                    Run::Action(A::Stop),
                );
            }
            if agent.background {
                add(
                    format!("Renomear a sessão {}", agent.name),
                    Run::Action(A::Rename),
                );
            }
            let group = match ui::fleet::group_of(agents, &agent.id) {
                Some(group) => format!("Trocar a sessão {} do grupo «{group}»", agent.name),
                None => format!("Pôr a sessão {} num grupo, novo ou seu", agent.name),
            };
            add(group, Run::Action(A::Group));
            let section =
                ui::fleet::section_of(agents, &agent.id).map(|at| agents.sections[at].0.clone());
            match (ui::fleet::group_of(agents, &agent.id), section) {
                (Some(group), _) => {
                    let name = &agent.name;
                    add(
                        format!("Tirar a sessão {name} do grupo «{group}»"),
                        Run::Action(A::Outdent),
                    );
                    add(
                        format!("Devolver o grupo «{group}» aos repositórios, como seção"),
                        Run::Action(A::Demote),
                    );
                }
                (None, Some(section)) => {
                    let name = &agent.name;
                    add(
                        format!("Tirar a sessão {name} da seção «{section}»"),
                        Run::Action(A::Outdent),
                    );
                    add(
                        format!("Criar uma seção só com a sessão {name}"),
                        Run::Action(A::Section),
                    );
                    add(
                        format!("Promover a seção «{section}» a grupo, no alto da lista"),
                        Run::Action(A::Promote),
                    );
                }
                (None, None) => {
                    add(
                        format!(
                            "Pôr a sessão {} na seção ao lado dela, ou numa nova",
                            agent.name
                        ),
                        Run::Action(A::Indent),
                    );
                    add(
                        format!("Criar uma seção com a sessão {}", agent.name),
                        Run::Action(A::Section),
                    );
                }
            }
        }
        add(
            "Trazer de volta uma sessão morta pelo Ctrl+X".into(),
            Run::Action(A::Recover),
        );
        list
    }

    /// Deck's first commands: the settings, and the Claude Code open in deck.
    fn first_commands(&self) -> Vec<search::Command> {
        use search::Run;
        let mut list = Vec::new();
        let mut add = |label: String, run| list.push(self.command(label, run));
        let plain = |code| Run::Key(KeyEvent::new(code, KeyModifiers::NONE));
        add(
            "Configurações: onde abrir os links".into(),
            Run::Action(keys::Action::Settings),
        );
        if let Some(embed) = self.embed.as_ref().filter(|_| !self.tab.terminal()) {
            add(
                format!("Voltar ao agente {} aberto", embed.name),
                plain(KeyCode::Tab),
            );
            add(
                format!("Fechar o agente {} aberto (ele segue rodando)", embed.name),
                plain(KeyCode::Esc),
            );
        }
        list
    }

    /// Deck's other commands, the ones the tab has: the other tabs, the search, and the screen.
    fn last_commands(&self) -> Vec<search::Command> {
        use keys::Action as A;
        use search::Run;
        let mut list = Vec::new();
        let mut add = |label: String, run| list.push(self.command(label, run));
        for &tab in self.tabs.iter().filter(|tab| **tab != self.tab) {
            // A tenth tab on has no key: a click on the top line reaches it.
            if let Some(key) = ui::number(&self.tabs, tab) {
                add(
                    format!("Ir para a aba {}", tab.name()),
                    Run::Key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
                );
            }
        }
        add(
            "Abas: criar, ligar e desligar, editar e ordenar".into(),
            Run::Action(A::Tabs),
        );
        let version = if self.claude {
            "Esconder o Claude Code ao lado da lista"
        } else {
            "Mostrar o Claude Code ao lado da lista"
        };
        let details = if self.details { "Esconder" } else { "Mostrar" };
        let screen = [
            ("Buscar sessões pelo nome ou pela PR".to_string(), A::Search),
            (version.to_string(), A::Claude),
            (format!("{details} o painel de detalhes"), A::Details),
            (
                if self.saved.auto_update() {
                    "Não atualizar o deck sozinho: só com deck update".into()
                } else {
                    "Atualizar o deck sozinho, de hora em hora".into()
                },
                A::AutoUpdate,
            ),
            (
                if self.saved.agy() {
                    "Tirar o agy (Gemini) do deck: só as contas do Claude Code".into()
                } else {
                    "Mostrar o agy (Gemini) no deck".into()
                },
                A::Agy,
            ),
            ("Trocar o tema de cores".into(), A::Theme),
            ("Atualizar as sessões agora".to_string(), A::Refresh),
            ("Ver as teclas (ajuda)".into(), A::Help),
            ("Sair do deck".into(), A::Exit),
        ];
        for (label, action) in screen {
            if action.on(self.tab) {
                add(label, Run::Action(action));
            }
        }
        list
    }

    /// The keys, read again with the disk: one an agent, `deck keys` or another deck set works at
    /// once. What deck cannot use in the file is said once, as it changes.
    fn reread_keys(&mut self) {
        let keys = keys::Keys::read(&self.saved);
        if keys.problems != self.keys.problems
            && let Some(problem) = keys.problems.first()
        {
            self.message = Some(format!("teclas: {problem}"));
        }
        self.keys = keys;
    }

    /// Shows or hides the details panel, in every view; the choice is saved for the next time
    /// deck opens.
    fn toggle_details(&mut self) {
        self.details = !self.details;
        self.message = self.saved.save_details(self.details).err();
    }

    /// Shows or hides the agent's Claude Code beside the list, from 120 x 30 up; the choice is
    /// saved for the next time deck opens. Hidden, deck is the list alone at any size.
    fn toggle_claude(&mut self) {
        self.claude = !self.claude;
        // Hidden, the agent open beside the list closes, the session goes on: no `claude attach`
        // stays open for a pane that does not show. Shown again, it follows the selection anew.
        if !self.claude {
            self.park_embed(false);
        }
        self.follow = (None, None);
        self.message = Some(match self.saved.save_claude(self.claude) {
            Err(error) => error,
            Ok(()) if !self.claude => "a lista sozinha em qualquer tamanho".into(),
            Ok(()) => "o Claude Code ao lado da lista, de 120 x 30 para cima".into(),
        });
    }

    /// Turns deck updating itself on or off, saved: every deck open reads it before each look.
    fn toggle_auto_update(&mut self) {
        let on = !self.saved.auto_update();
        self.message = Some(match self.saved.save_auto_update(on) {
            Err(error) => error,
            Ok(()) if !on => "o deck não se atualiza mais sozinho: deck update o atualiza".into(),
            Ok(()) if update::release() => "o deck se atualiza sozinho, de hora em hora".into(),
            Ok(()) => {
                "ligado para o deck do deck update; este, compilado de um clone, fica como está"
                    .into()
            }
        });
    }

    /// Takes `agy` out of deck or brings it back, saved: deck finds its folders as it opens.
    // ponytail: from the next deck on; the scan's thread and the usage's would have to take new
    // folders for it to work at once.
    fn toggle_agy(&mut self) {
        let on = !self.saved.agy();
        self.message = Some(match self.saved.save_agy(on) {
            Err(error) => error,
            Ok(()) if on => "o agy volta ao deck: reabra o deck para ver".into(),
            Ok(()) => "o agy sai do deck: reabra o deck para valer".into(),
        });
    }

    /// What the last scan found, with what GitHub said of its pull requests since.
    fn set(&mut self, mut snap: Snapshot) {
        let reviewed = (self.watch.as_mut())
            .map(|watch| watch.update(&mut snap))
            .unwrap_or_default();
        self.snap = snap;
        self.repick();
        self.notice_waiting();
        self.notice_reviewed(reviewed);
    }

    fn step(&mut self, delta: isize) {
        if self.tab == ui::Tab::Fleet {
            let picks = ui::fleet::picks(
                &self.accounts,
                &self.snap.sessions,
                &self.agents,
                self.snap.now,
            );
            self.picked = stepped(&picks, self.picked.as_ref(), delta);
        }
    }

    /// Shows `tab`, saved for the next time deck opens; the fleet's accounts are read while it
    /// shows, and a terminal tab's command starts the first time its tab does. Without vitals, its
    /// tab offers to install it instead.
    fn show_tab(&mut self, tab: ui::Tab) {
        if !self.on(tab) {
            self.message = Some(format!(
                "a aba {} está desligada: ligue-a em Abas, no Ctrl+D",
                tab.name()
            ));
            return;
        }
        if tab == ui::Tab::Vitals && self.vitals.is_none() {
            self.offer = true;
            return;
        }
        if let Some(reader) = &self.reader {
            reader.watch(tab == ui::Tab::Fleet);
        }
        if tab != self.tab {
            self.tab = tab;
            self.message = self.saved.save_tab(tab).err();
        }
        if tab == ui::Tab::Ttyd {
            self.ttyd = Some(ttyd::read());
        }
        if tab.terminal() && !self.terms.contains_key(&tab) {
            self.message = self.open_term(tab).or(self.message.take());
        }
    }

    /// The terminal tab's command in a terminal of its own, where the last frame left room,
    /// without the keys: Enter and Tab give them to it. vitals runs from where it is installed,
    /// and a tab of yours through `sh -c`, in the folder deck opened in.
    fn open_term(&mut self, tab: ui::Tab) -> Option<String> {
        let command = match tab {
            ui::Tab::Vitals => portable_pty::CommandBuilder::new(self.vitals.as_ref()?),
            ui::Tab::Term { command, .. } => {
                #[cfg(windows)]
                let shell = {
                    let mut cmd = portable_pty::CommandBuilder::new("cmd");
                    cmd.args(["/C", command]);
                    cmd
                };
                #[cfg(not(windows))]
                let shell = {
                    let mut sh = portable_pty::CommandBuilder::new("sh");
                    sh.args(["-c", command]);
                    sh
                };
                shell
            }
            _ => return None,
        };
        let size = (self.room.height, self.room.width);
        match embed::Embed::spawn(command, tab.name(), tab.name(), size) {
            Ok(mut pane) => {
                pane.focus(false);
                self.terms.insert(tab, pane);
                None
            }
            Err(error) => Some(format!("{}: {error}", tab.name())),
        }
    }

    /// The tabs' modal on the line of the tab shown.
    fn open_tabs(&mut self) {
        let at = self.all.iter().position(|(tab, _)| *tab == self.tab);
        self.tabs_menu = Some(ui::TabsMenu {
            at: at.unwrap_or(0),
            ..ui::TabsMenu::default()
        });
    }

    /// The tabs' modal on a new tab, its command being written.
    fn new_tab(&mut self) {
        self.tabs_menu = Some(ui::TabsMenu {
            at: self.all.len(),
            focus: ui::TabField::Command,
            ..ui::TabsMenu::default()
        });
    }

    /// The tabs' modal's keys. In the list: ↑↓ choose, Shift moves the tab, the space turns it on
    /// or off, Enter writes one of yours, `n` a new one, `x` takes one of yours out once `y` says
    /// so, `p` stops one running behind, Esc closes. In a field: Tab goes to the other, Enter
    /// saves, Esc goes back to the list.
    fn tabs_key(&mut self, key: KeyEvent) {
        use ui::{TabDo as D, TabField as F};
        let Some(menu) = self.tabs_menu.as_mut() else {
            return;
        };
        if menu.removing {
            let yes = matches!(key.code, KeyCode::Char('y' | 'Y'));
            return self.tab_do(if yes { D::Yes } else { D::No });
        }
        if menu.focus != F::List {
            match key.code {
                KeyCode::Esc => return self.tab_do(D::Cancel),
                KeyCode::Enter => return self.tab_do(D::Save),
                KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                    menu.focus = match menu.focus {
                        F::Name => F::Command,
                        _ => F::Name,
                    };
                }
                _ => {
                    let field = match menu.focus {
                        F::Name => &mut menu.name,
                        _ => &mut menu.command,
                    };
                    field.key(key, false);
                    menu.error = None;
                }
            }
            return;
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let what = match key.code {
            KeyCode::Esc => D::Close,
            KeyCode::Up if shift => D::Up,
            KeyCode::Down if shift => D::Down,
            KeyCode::Char('K') => D::Up,
            KeyCode::Char('J') => D::Down,
            KeyCode::Char(' ') => {
                let on = self.all.get(menu.at).is_some_and(|(_, on)| *on);
                D::Turn(!on)
            }
            KeyCode::Enter | KeyCode::Tab | KeyCode::Char('e') => D::Edit,
            KeyCode::Char('n' | '+') => D::New,
            KeyCode::Char('x') | KeyCode::Delete => D::Remove,
            KeyCode::Char('p') => D::Stop,
            KeyCode::Up | KeyCode::Char('k') => {
                menu.at = menu.at.saturating_sub(1);
                menu.error = None;
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                menu.at = (menu.at + 1).min(self.all.len());
                menu.error = None;
                return;
            }
            _ => return,
        };
        self.tab_do(what);
    }

    /// What a button of the tabs' modal does, or the key that does the same.
    fn tab_do(&mut self, what: ui::TabDo) {
        use ui::{TabDo as D, TabField as F};
        let Some(mut menu) = self.tabs_menu.take() else {
            return;
        };
        let last = self.all.len();
        menu.at = menu.at.min(last);
        menu.error = None;
        let chosen = self.all.get(menu.at).copied();
        let yours = matches!(chosen, Some((ui::Tab::Term { .. }, _)));
        let own = |tab: ui::Tab| {
            format!(
                "a aba {} é do deck: ela liga, desliga e muda de lugar",
                tab.name()
            )
        };
        match what {
            D::Close => return,
            D::Turn(on) => match chosen {
                Some((tab, _)) if !on && self.tabs == [tab] => {
                    menu.error = Some("uma aba fica ligada: ligue outra antes".into());
                }
                Some(_) => {
                    let mut all = self.all.clone();
                    all[menu.at].1 = on;
                    self.set_tabs(all);
                }
                None => {}
            },
            D::Up | D::Down if chosen.is_some() => {
                let to = if what == D::Down {
                    menu.at + 1
                } else {
                    menu.at.wrapping_sub(1)
                };
                if to < last {
                    let mut all = self.all.clone();
                    all.swap(menu.at, to);
                    self.set_tabs(all);
                    menu.at = to;
                }
            }
            D::Up | D::Down => {}
            D::Edit if chosen.is_none() => {
                (menu.name, menu.command) = Default::default();
                menu.focus = F::Command;
            }
            D::Edit => match chosen {
                Some((ui::Tab::Term { name, command }, _)) => {
                    menu.name = field::Field::new(name);
                    menu.command = field::Field::new(command);
                    menu.focus = F::Command;
                }
                Some((tab, _)) => menu.error = Some(own(tab)),
                None => {}
            },
            D::New => {
                menu.at = last;
                (menu.name, menu.command) = Default::default();
                menu.focus = F::Command;
            }
            D::Cancel => menu.focus = F::List,
            D::Save => match self.save_tab(menu.at, &menu.name.text, &menu.command.text) {
                Err(error) => menu.error = Some(error),
                // A new tab shows at once, out of the modal.
                Ok(()) if chosen.is_none() => return,
                Ok(()) => menu.focus = F::List,
            },
            D::Remove if yours => menu.removing = true,
            D::Remove => {
                if let Some((tab, _)) = chosen {
                    menu.error = Some(own(tab));
                }
            }
            D::Yes => {
                menu.removing = false;
                let mut all = self.all.clone();
                all.remove(menu.at);
                self.set_tabs(all);
            }
            D::No => menu.removing = false,
            D::Stop => {
                if let Some((tab, _)) = chosen
                    && self.terms.remove(&tab).is_some()
                {
                    self.message = Some(format!(
                        "{} parada: roda de novo quando você vai à aba",
                        tab.name()
                    ));
                }
            }
        }
        self.tabs_menu = Some(menu);
    }

    /// The tab of the name and the command written, at the tab of `at`, or a new tab past the
    /// last: kept when it has a command, and a name of one word that no other tab has; without a
    /// name, the program's. The new tab shows, on; the one written again runs again, shown if it
    /// was.
    fn save_tab(&mut self, at: usize, name: &str, command: &str) -> Result<(), String> {
        let (name, command) = (name.trim(), command.trim());
        if command.is_empty() {
            return Err("escreva o comando que a aba roda".into());
        }
        if name.contains(char::is_whitespace) || name.contains(':') {
            return Err("o nome é uma palavra só, sem dois-pontos".into());
        }
        let line = if name.is_empty() {
            command.to_string()
        } else {
            format!("{name}: {command}")
        };
        let tab = ui::Tab::parse(&line).ok_or("escreva o comando que a aba roda")?;
        let old = self.all.get(at).map(|(tab, _)| *tab);
        if self
            .all
            .iter()
            .any(|(other, _)| Some(*other) != old && other.name() == tab.name())
        {
            return Err(format!(
                "já há uma aba {}: dê outro nome a esta",
                tab.name()
            ));
        }
        let mut all = self.all.clone();
        match old {
            None => {
                all.push((tab, true));
                self.set_tabs(all);
                self.show_tab(tab);
            }
            Some(old) => {
                all[at].0 = tab;
                let shown = self.tab == old;
                self.set_tabs(all);
                if shown {
                    self.show_tab(tab);
                }
            }
        }
        Ok(())
    }

    /// The tabs in a new order, one more or one less, or one turned on or off, kept for the next
    /// time deck opens and for the other decks open; the terminal of a tab that left, or is off,
    /// closes.
    fn set_tabs(&mut self, all: Vec<(ui::Tab, bool)>) {
        self.message = self.saved.save_tabs(&all).err();
        self.tabs_read = self.saved.read("tabs").unwrap_or_default();
        self.all = all;
        self.keep_tabs();
    }

    /// The tabs, read again with the disk: one another deck added, moved, took out or turned on or
    /// off changes here too.
    fn reread_tabs(&mut self) {
        let text = self.saved.read("tabs").unwrap_or_default();
        if text != self.tabs_read {
            self.all = ui::parse_tabs(&text);
            self.tabs_read = text;
            self.keep_tabs();
        }
    }

    /// The tabs on from all of them; only their terminals stay. Out of a tab that left or is off,
    /// to the first tab on; the readings of a tab of deck's follow it.
    fn keep_tabs(&mut self) {
        self.tabs = shown(&self.all, ttyd::inside());
        let tabs = &self.tabs;
        self.terms.retain(|tab, _| tabs.contains(tab));
        if let Some(menu) = self.tabs_menu.as_mut() {
            menu.at = menu.at.min(self.all.len());
        }
        if !self.tabs.contains(&self.tab)
            && let Some(first) = self.tabs.first().copied()
        {
            self.show_tab(first);
        }
    }

    /// Whether the tab is on.
    fn on(&self, tab: ui::Tab) -> bool {
        self.tabs.contains(&tab)
    }

    /// vitals, once `cargo install` answered: its tab lights up, and shows when the modal still
    /// waits for it; or the footer says why it was not installed.
    fn installed(&mut self, answer: Result<PathBuf, String>) {
        self.installing = None;
        let waiting = std::mem::take(&mut self.offer);
        match answer {
            Ok(path) => {
                self.vitals = Some(path);
                if waiting {
                    self.show_tab(ui::Tab::Vitals);
                } else {
                    let key = ui::number(&self.tabs, ui::Tab::Vitals).unwrap_or('3');
                    self.message = Some(format!("vitals instalado: {key} mostra a aba dele"));
                }
            }
            Err(error) => self.message = Some(error),
        }
    }

    /// The terminal of the tab shown: a terminal tab's own, the agent's Claude Code in the others.
    fn pane(&mut self) -> Option<&mut embed::Embed> {
        if self.tab.terminal() {
            self.terms.get_mut(&self.tab)
        } else {
            self.embed.as_mut()
        }
    }

    /// The agents tab's line chosen stays chosen while it is there; one that leaves, as an agent
    /// killed does, hands it to the session after it, or else the one before, over the accounts'
    /// lines; with none chosen, the first session that waits for you, the first session, or the
    /// first account.
    fn repick(&mut self) {
        let picks = ui::fleet::picks(
            &self.accounts,
            &self.snap.sessions,
            &self.agents,
            self.snap.now,
        );
        if self
            .picked
            .as_ref()
            .is_none_or(|pick| !picks.contains(pick))
        {
            let waiting = |pick: &&Pick| {
                ui::fleet::find(&self.accounts, &self.snap.sessions, pick)
                    .and_then(|(_, session)| session)
                    .is_some_and(|session| ui::fleet::state(session) == scan::Activity::Waiting)
            };
            let sessions: Vec<Pick> = (picks.iter())
                .filter(|pick| matches!(pick, Pick::Session(..)))
                .cloned()
                .collect();
            self.picked = (self.picked.as_ref())
                .and_then(|gone| next_to(gone, &self.picks, &sessions))
                .or_else(|| picks.iter().find(waiting).cloned())
                .or_else(|| sessions.first().cloned())
                .or_else(|| picks.first().cloned());
        }
        self.picks = picks;
    }

    /// The selection's agent, in its real Claude Code, inside deck: `claude attach` in a terminal
    /// of its own, where the last frame left room for it. The one already open takes the keys
    /// again; another one takes its place.
    fn open_agent(&mut self) -> Option<String> {
        match self.picked.clone().filter(|_| self.tab == ui::Tab::Fleet) {
            Some(Pick::Account(dir)) => return self.open_agents(&dir),
            Some(Pick::Group(top, at)) => return self.fold(top, at),
            _ => {}
        }
        let Some(agent) = self.target().cloned() else {
            return Some("nenhum agente para abrir aqui".into());
        };
        if !agent.background {
            return Some(format!(
                "{} é uma sessão interativa: ela está no terminal onde foi aberta",
                agent.name
            ));
        }
        if let Some(embed) = self.embed.as_mut().filter(|embed| embed.id == agent.id) {
            embed.focus(true);
            embed.touched = true;
            return None;
        }
        let err = self.attach_agent(&agent);
        if let Some(embed) = self.embed.as_mut() {
            embed.touched = true;
        }
        err
    }

    /// An account's `claude agents` or `agy agentview`, its own list of sessions, inside deck.
    fn open_agents(&mut self, dir: &Path) -> Option<String> {
        let account = self.accounts.iter().find(|account| account.dir == dir)?;
        let id = format!("agents {}", dir.display());
        if let Some(embed) = self.embed.as_mut().filter(|embed| embed.id == id) {
            embed.focus(true);
            return None;
        }
        let provider = account.provider;
        let (args, name): (&[&str], String) = match provider {
            agy::Provider::Claude => (
                &["agents"],
                format!("claude agents · conta {}", account.label),
            ),
            agy::Provider::Agy => (&["agentview"], format!("agy agentview · {}", account.label)),
        };
        self.start(provider, args, &id, &name, dir, None)
    }

    /// Parks the open `agy --conversation` pane in `self.agy_embeds` instead of dropping/killing
    /// it when switching conversations or leaving the pane; drops Claude `attach`, `agy
    /// agentview`, ended panes, or untouched idle `follow()` previews. Returns `true` if parked.
    fn park_embed(&mut self, keep_untouched: bool) -> bool {
        let Some(mut embed) = self.embed.take() else {
            return false;
        };
        if embed.is_agy_conversation() && embed.ended.is_none() {
            let active = self.snap.sessions.iter().any(|s| {
                s.claude_dir == embed.dir
                    && s.id == embed.id
                    && matches!(
                        ui::fleet::state(s),
                        scan::Activity::Working | scan::Activity::Waiting | scan::Activity::Shell
                    )
            });
            if keep_untouched || embed.touched || active {
                embed.focus(false);
                self.agy_embeds
                    .insert((embed.dir.clone(), embed.id.clone()), embed);
                return true;
            }
        }
        false
    }

    /// Terminates any live open or parked `agy` pane for `(dir, id)`, e.g. when archiving/stopping
    /// the conversation with `Ctrl+X`.
    fn close_agy_embed(&mut self, dir: &Path, id: &str) {
        self.agy_embeds.remove(&(dir.to_path_buf(), id.to_string()));
        if self
            .embed
            .as_ref()
            .is_some_and(|embed| embed.dir == dir && embed.id == id)
        {
            self.embed = None;
        }
    }

    /// The agent's `claude attach` or `agy --conversation`, with the keys, where the last frame
    /// left room for it.
    fn attach_agent(&mut self, agent: &scan::Agent) -> Option<String> {
        match agent.provider {
            agy::Provider::Claude => self.start(
                agy::Provider::Claude,
                &["attach", &agent.id],
                &agent.id,
                &agent.name,
                &agent.claude_dir,
                None,
            ),
            agy::Provider::Agy => {
                // Park any previous live agy conversation before restoring or spawning this one.
                self.park_embed(false);
                let key = (agent.claude_dir.clone(), agent.id.clone());
                if let Some(mut parked) = self.agy_embeds.remove(&key) {
                    parked.pump();
                    if parked.ended.is_none() {
                        parked.name = agent.name.clone();
                        parked.resize(self.room.height, self.room.width);
                        parked.focus(true);
                        self.embed = Some(parked);
                        return None;
                    }
                }
                self.start(
                    agy::Provider::Agy,
                    &["--conversation", &agent.session],
                    &agent.id,
                    &agent.name,
                    &agent.claude_dir,
                    Some(&agent.cwd),
                )
            }
        }
    }

    /// `claude <args>` or `agy <args>` in the account of `dir`, in a terminal of its own where
    /// the last frame left room for it. Live `agy` conversations are parked instead of killed.
    fn start(
        &mut self,
        provider: agy::Provider,
        args: &[&str],
        id: &str,
        name: &str,
        dir: &Path,
        cwd: Option<&Path>,
    ) -> Option<String> {
        self.park_embed(false);
        let size = (self.room.height, self.room.width);
        match (self.attach)(provider, args, id, name, dir, cwd, size) {
            Ok(mut embed) => {
                if embed.dir.as_os_str().is_empty() {
                    embed.dir = dir.to_path_buf();
                }
                self.embed = Some(embed);
                None
            }
            Err(error) => {
                let cli = match provider {
                    agy::Provider::Claude => "claude",
                    agy::Provider::Agy => "agy",
                };
                Some(format!("{cli} {}: {error}", args.join(" ")))
            }
        }
    }

    /// On the wide screen, the agent's pane follows the selection: once it rests on an agent deck
    /// can open, that agent's Claude Code opens there, without the keys, which Enter and Tab give
    /// it. Another agent's leaves as soon as the selection does, and the pane says what is
    /// selected. True when the pane changed.
    fn follow(&mut self, now: Instant) -> bool {
        if !self.claude
            || !self.split
            || self.tab.terminal()
            || self.embed.as_ref().is_some_and(|embed| embed.focused)
        {
            return false;
        }
        let want = (self.target().cloned())
            .filter(|agent| agent.background && agent.activity != scan::Activity::Gone);
        let id = want.as_ref().map(|agent| agent.id.clone());
        if id != self.follow.0 {
            self.follow = (id.clone(), Some(now));
            let other = self
                .embed
                .as_ref()
                .is_some_and(|embed| Some(&embed.id) != id.as_ref());
            if other {
                self.park_embed(false);
            }
            return other;
        }
        let rested = self.follow.1.is_some_and(|since| now - since >= FOLLOW);
        let Some(agent) = want.filter(|_| rested && self.embed.is_none()) else {
            return false;
        };
        // Once: an agent that cannot open says why, and is not tried again until the selection
        // comes back to it.
        self.follow.1 = None;
        if let Some(error) = self.attach_agent(&agent) {
            self.message = Some(error);
        }
        if let Some(embed) = self.embed.as_mut() {
            embed.focus(false);
        }
        true
    }

    /// Whether pasting text makes sense right now (focused embedded terminal or an open text input
    /// field). Used on Windows so navigation keys never wait for paste-burst coalescing.
    fn accepts_paste(&mut self) -> bool {
        self.pane().is_some_and(|embed| embed.focused)
            || (self.tab == ui::Tab::Fleet && self.agents.draft.is_some())
            || self.agents.naming.is_some()
            || (self.tab == ui::Tab::Fleet && self.agents.grouping.is_some())
            || self.rename.is_some()
            || (self.agents.typing && self.tab == ui::Tab::Fleet)
            || self.picker.is_some()
    }

    /// Text pasted: the agent's, while it has the keys; the new session's prompt, or typed into a
    /// select of its box, or into the search, when one is open; nowhere else, where each letter
    /// would be a key.
    fn paste(&mut self, text: &str) {
        if let Some(embed) = self.pane().filter(|embed| embed.focused) {
            embed.paste(text);
        } else if let Some(draft) = self
            .agents
            .draft
            .as_mut()
            .filter(|draft| self.tab == ui::Tab::Fleet && draft.field == 0)
        {
            ui::prompt::paste(&mut draft.prompt, text);
        } else if self.tab == ui::Tab::Fleet && self.agents.draft.is_some() {
            // On a select, typed as its keys.
            for c in text.chars().filter(|c| !c.is_control()) {
                self.draft_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            }
        } else if let Some(naming) = self.agents.naming.as_mut() {
            for c in text.chars().filter(|c| !c.is_control()) {
                naming.name.insert(c);
            }
        } else if self.tab == ui::Tab::Fleet && self.agents.grouping.is_some() {
            for c in text.chars().filter(|c| !c.is_control()) {
                self.grouping_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            }
        } else if let Some(draft) = self.rename.as_mut() {
            for c in text.chars().filter(|c| !c.is_control()) {
                draft.name.insert(c);
            }
        } else if self.agents.typing && self.tab == ui::Tab::Fleet {
            self.agents
                .query
                .extend(text.chars().filter(|c| !c.is_control()));
            self.repick();
        } else if self.picker.is_some() {
            for c in text.chars().filter(|c| !c.is_control()) {
                self.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            }
        }
    }

    /// Takes in what the agent and the terminal tabs wrote; when a terminal closed, its pane goes
    /// and the footer says why. True when the screen changed.
    fn pump(&mut self) -> bool {
        let mut changed = false;
        // What GitHub says of the PRs of the menu shows as it comes.
        if let Some(infos) = &mut self.infos {
            changed |= infos.take() && self.prs_menu.is_some();
        }
        // The terminal tabs behind another tab too, or what they write piles up.
        let mut ended = Vec::new();
        for (tab, pane) in &mut self.terms {
            changed |= pane.pump() && *tab == self.tab;
            if let Some(why) = pane.ended.take() {
                ended.push(*tab);
                self.message = Some(format!("{}: {why} · ⏎ o abre de novo", tab.name()));
                changed = true;
            }
        }
        for tab in ended {
            self.terms.remove(&tab);
        }
        // Keep parked `agy` conversations drained so their ConPTY/PTY output pipe never fills up
        // and stalls a running turn in the background.
        let mut parked_ended = Vec::new();
        for (key, pane) in &mut self.agy_embeds {
            pane.pump();
            if pane.ended.is_some() {
                parked_ended.push(key.clone());
            }
        }
        for key in parked_ended {
            self.agy_embeds.remove(&key);
        }
        let Some(embed) = self.embed.as_mut() else {
            return changed;
        };
        let changed = embed.pump() || changed;
        if let Some(why) = embed.ended.take() {
            let what = match embed.provider {
                agy::Provider::Claude => "claude attach",
                agy::Provider::Agy => "agy",
            };
            self.message = Some(format!("{what} de {} {why}", embed.name));
            self.embed = None;
            return true;
        }
        changed
    }

    /// The session chosen in the agents tab.
    fn target(&self) -> Option<&scan::Agent> {
        self.picked
            .as_ref()
            .filter(|_| self.tab == ui::Tab::Fleet)
            .and_then(|pick| ui::fleet::find(&self.accounts, &self.snap.sessions, pick))
            .and_then(|(_, session)| session)
    }

    /// The folder the selection is in: its session's or, on the line of a group or a section, the
    /// first of its sessions'. A new session starts there.
    fn chosen_folder(&self) -> Option<PathBuf> {
        if let Some(session) = self.target() {
            return Some(session.cwd.clone());
        }
        let Some(&Pick::Group(top, at)) =
            self.picked.as_ref().filter(|_| self.tab == ui::Tab::Fleet)
        else {
            return None;
        };
        let kept = if top {
            &self.agents.groups
        } else {
            &self.agents.sections
        };
        let (_, ids) = kept.get(at)?;
        ids.iter()
            .find_map(|id| self.snap.sessions.iter().find(|session| &session.id == id))
            .map(|session| session.cwd.clone())
    }

    /// A new name for the selection's agent, or session, written over the name it has on its
    /// line, as `claude agents` renames.
    fn ask_rename(&mut self) -> Option<String> {
        let Some(agent) = self.target() else {
            return Some("nenhum agente local nesta seleção".into());
        };
        if !agent.background {
            return Some(format!(
                "{} roda num terminal: renomeie lá, com /rename",
                agent.name
            ));
        }
        self.rename = Some(RenameDraft {
            provider: agent.provider,
            id: agent.id.clone(),
            dir: agent.claude_dir.clone(),
            old: agent.name.clone(),
            name: field::Field::new(&agent.name),
        });
        None
    }

    /// The new name written, as Claude Code's prompt edits; Enter gives it with Claude Code's
    /// `/rename`: in the session's pane, when it is open beside the list, or else in a `claude
    /// attach` of its own.
    fn rename_key(&mut self, key: KeyEvent) -> Next {
        let Some(draft) = self.rename.as_mut() else {
            return Next::Draw;
        };
        match key.code {
            KeyCode::Esc => self.rename = None,
            KeyCode::Enter => {
                let name = draft.name.text.trim().to_string();
                if name.is_empty() {
                    self.message = Some("o nome não pode ficar vazio".into());
                    return Next::Draw;
                }
                let Some(draft) = self.rename.take() else {
                    return Next::Draw;
                };
                if name == draft.old {
                    return Next::Draw;
                }
                let said = format!("«{}» agora se chama «{name}»", draft.old);
                match (
                    draft.provider,
                    self.embed.as_mut().filter(|embed| embed.id == draft.id),
                ) {
                    (agy::Provider::Claude, Some(embed)) => {
                        let typed = agents::type_rename(embed, &name);
                        self.message = Some(typed.map_or_else(|why| why, |()| said));
                    }
                    _ => {
                        let rename = agents::Session::Rename {
                            provider: draft.provider,
                            id: draft.id,
                            dir: draft.dir,
                            name,
                        };
                        self.message =
                            self.run_session(rename, format!("renomeando «{}»…", draft.old));
                    }
                }
            }
            _ => {
                self.message = None;
                draft.name.key(key, false);
            }
        }
        Next::Draw
    }

    /// As in `claude agents`: the stop key once asks, in the footer, and again within ARM kills the
    /// agent it asked about, and a background session leaves the list with `claude rm`, its
    /// worktree too, even when it has exited; another agent chosen between the two is asked
    /// about anew.
    fn stop_agent(&mut self) -> Next {
        if self.stopping.is_some() {
            self.message = Some("aguarde o pedido de parada em andamento".into());
            return Next::Draw;
        }
        let Some(agent) = self.target().cloned() else {
            self.message = Some("nenhum agente local nesta seleção".into());
            return Next::Draw;
        };
        let target = if agent.background {
            match agent.provider {
                agy::Provider::Claude => agents::Stop::Remove {
                    id: agent.id.clone(),
                    dir: agent.claude_dir.clone(),
                },
                agy::Provider::Agy => agents::Stop::AgyArchive {
                    session: agent.session.clone(),
                    dir: agent.claude_dir.clone(),
                },
            }
        } else if agent.activity == scan::Activity::Gone {
            self.message = Some("esse agente já encerrou".into());
            return Next::Draw;
        } else if let Some(process) = &agent.process {
            agents::Stop::Process(process.clone())
        } else {
            self.message = Some(
                "não foi possível identificar com segurança o processo local desse agente".into(),
            );
            return Next::Draw;
        };
        if let Some(armed) = self.armed.take()
            && (armed.id.as_str(), armed.name.as_str()) == (agent.id.as_str(), agent.name.as_str())
            && armed.at.elapsed() < ARM
        {
            if matches!(armed.target, agents::Stop::AgyArchive { .. }) {
                self.close_agy_embed(&agent.claude_dir, &agent.id);
            }
            self.dying = armed.dead;
            return Next::Stop(armed.target);
        }
        let dead = (!agent.session.is_empty()).then(|| saved::Dead {
            provider: agent.provider,
            at: 0,
            name: agent.name.clone(),
            session: agent.session.clone(),
            dir: agent.claude_dir.clone(),
            cwd: agent.cwd.clone(),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
        });
        self.armed = Some(Armed {
            id: agent.id,
            name: agent.name,
            target,
            dead,
            at: Instant::now(),
        });
        Next::Draw
    }

    /// The stop's answer: the agent killed goes to the killed list, which X shows, and whose
    /// Enter brings it back.
    fn stopped(&mut self, answer: Result<String, String>) {
        self.stopping = None;
        let dying = self.dying.take();
        self.message = Some(match (answer, dying) {
            (Ok(said), Some(dead))
                if dead.provider == agy::Provider::Claude || !said.contains("removida do agy") =>
            {
                let dead = saved::Dead {
                    at: scan::now(),
                    ..dead
                };
                match (
                    self.saved.bury(&dead),
                    self.keys.label(keys::Action::Recover, self.tab),
                ) {
                    (Err(error), _) => format!("{said}; {error}"),
                    (Ok(()), Some(key)) => format!("{said} · {key} o traz de volta"),
                    (Ok(()), None) => said,
                }
            }
            (Ok(said), _) => said,
            (Err(error), _) => error,
        });
    }

    /// X: the agents Ctrl+X killed, the last first, but the ones already back and the `agy`
    /// conversations deleted since, which nothing brings back.
    fn open_killed(&mut self) -> Option<String> {
        let back: std::collections::HashSet<&str> = self
            .snap
            .sessions
            .iter()
            .map(|agent| agent.session.as_str())
            .collect();
        let dead: Vec<saved::Dead> = self
            .saved
            .killed()
            .into_iter()
            .filter(|dead| !back.contains(dead.session.as_str()))
            .filter(|dead| {
                dead.provider != agy::Provider::Agy || agy::saved(&dead.dir, &dead.session)
            })
            .collect();
        if dead.is_empty() {
            let key = self.keys.label(keys::Action::Stop, self.tab);
            return Some(format!(
                "nenhum agente morto pelo {} para trazer de volta",
                key.as_deref().unwrap_or("Ctrl+X")
            ));
        }
        self.killed = Some(KilledMenu { dead, selected: 0 });
        None
    }

    /// The killed list's Enter: the agent chosen comes back with its conversation, and leaves
    /// the list once it came.
    fn recover(&mut self) -> Next {
        if self.starting.is_some() {
            self.message = Some("aguarde: uma sessão está começando".into());
            return Next::Draw;
        }
        let Some(menu) = self.killed.take() else {
            return Next::Draw;
        };
        let dead = menu.dead[menu.selected].clone();
        let session = agents::Session::Recover {
            provider: dead.provider,
            session: dead.session.clone(),
            dir: dead.dir,
            cwd: dead.cwd,
            model: dead.model,
            effort: dead.effort,
        };
        self.message = self.run_session(session, format!("trazendo «{}» de volta…", dead.name));
        self.recovering = self.starting.is_some().then_some(dead.session);
        Next::Draw
    }

    /// The killed list's keys: the arrows choose, Enter brings back, Esc closes.
    fn killed_key(&mut self, key: KeyEvent) -> Next {
        let Some(menu) = self.killed.as_mut() else {
            return Next::Draw;
        };
        let last = menu.dead.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => self.killed = None,
            KeyCode::Up | KeyCode::Char('k') => menu.selected = menu.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => menu.selected = (menu.selected + 1).min(last),
            KeyCode::Enter => return self.recover(),
            _ => {}
        }
        Next::Draw
    }

    /// Whether something over the screen takes the keys: a panel, a question or an entry.
    fn covered(&self) -> bool {
        self.help
            || self.picker.is_some()
            || self.offer
            || self.agents.menu.is_some()
            || self.agents.grouping.is_some()
            || self.agents.naming.is_some()
            || self.agents.draft.is_some()
            || self.rename.is_some()
            || self.tabs_menu.is_some()
            || self.prs_menu.is_some()
            || self.killed.is_some()
    }

    /// The key a footer's cap says: deck's own, or a command's.
    fn key_named(&self, label: &str) -> Option<KeyEvent> {
        let code = match label {
            "⏎" | "Enter" => KeyCode::Enter,
            "Tab" => KeyCode::Tab,
            "Esc" => KeyCode::Esc,
            "Ctrl+Z" => return Some(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL)),
            _ => return self.keys.labeled(label).map(keys::Stroke::event),
        };
        Some(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// The mouse on the agent's Claude Code goes to it, and a click there gives it the keys; a
    /// click anywhere else gives them back to deck. A click on a tab shows it, on a key of the
    /// footer presses it, on a line of the list chooses it, and on the line already chosen opens
    /// it, as Enter does; in Ctrl+P, the same with its commands, and a click out of it closes it.
    /// On a count of the table, a click selects it without opening its cards. The wheel moves the
    /// selection.
    fn mouse(&mut self, mouse: MouseEvent, drawn: &ui::Drawn) -> Next {
        if self.settings.is_some() {
            return Next::Draw;
        }
        let at = (mouse.column, mouse.row).into();
        let click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        // Over a modal, the click is the modal's, not the terminal's under it.
        let over = self.covered() || self.commands.is_some();
        if let Some(embed) = self.pane() {
            if drawn.agent && drawn.room.contains(at) && !over {
                if click && !embed.focused {
                    embed.focus(true);
                } else {
                    let (col, row) = (mouse.column - drawn.room.x, mouse.row - drawn.room.y);
                    embed.mouse(mouse.kind, mouse.modifiers, col, row);
                }
                return Next::Draw;
            }
            if click {
                embed.focus(false);
            }
        }
        let spot = drawn
            .spots
            .iter()
            .rev()
            .find(|(area, _)| area.contains(at))
            .map(|(_, spot)| spot.clone());
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        // An option of the groups' list: the session goes in it.
        if click
            && let Some(ui::Spot::Choice(at)) = spot
            && self.tab == ui::Tab::Fleet
            && let Some((id, open)) = self.agents.grouping.take()
        {
            self.message = self.put_in_group(&id, at, &open.typed);
            return Next::Draw;
        }
        // An option of the select open, in the new session's box: chosen.
        if click
            && let Some(ui::Spot::Choice(at)) = spot
            && let Some(draft) = self.agents.draft.as_mut()
        {
            let field = draft.field;
            ui::fleet::choose(draft, field, at);
            draft.open = None;
            return Next::Draw;
        }
        match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta = if mouse.kind == MouseEventKind::ScrollDown {
                    1
                } else {
                    -1
                };
                if let Some(menu) = self.prs_menu.as_mut() {
                    let last = menu.links.len().saturating_sub(1);
                    menu.selected = menu.selected.saturating_add_signed(delta).min(last);
                } else if let Some(menu) = self.killed.as_mut() {
                    let last = menu.dead.len().saturating_sub(1);
                    menu.selected = menu.selected.saturating_add_signed(delta).min(last);
                } else if let Some(commands) = self.commands.as_mut() {
                    let last = commands.matches.len().saturating_sub(1);
                    commands.selected = commands.selected.saturating_add_signed(delta).min(last);
                } else if let Some(menu) = self
                    .tabs_menu
                    .as_mut()
                    .filter(|menu| menu.focus == ui::TabField::List && !menu.removing)
                {
                    menu.at = menu.at.saturating_add_signed(delta).min(self.all.len());
                } else if !self.covered() {
                    self.step(delta);
                }
                return Next::Draw;
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return Next::Draw,
        }
        // A click closes the help, as a key does.
        if std::mem::take(&mut self.help) {
            return Next::Draw;
        }
        // The killed list: a line chooses, the one chosen comes back, as with its button, and a
        // click out of it closes it.
        if let Some(menu) = self.killed.as_mut() {
            match spot {
                Some(ui::Spot::Dead(Some(at))) if menu.selected == at => return self.recover(),
                Some(ui::Spot::Dead(Some(at))) => menu.selected = at,
                Some(ui::Spot::DeadKey(code)) => {
                    return self.press(KeyEvent::new(code, KeyModifiers::NONE));
                }
                Some(ui::Spot::Dead(None)) => {}
                _ => self.killed = None,
            }
            return Next::Draw;
        }
        // The PRs modal: a line opens its PR, a button does what its key does, a click out of it
        // closes it.
        if let Some(menu) = self.prs_menu.as_mut() {
            match spot {
                Some(ui::Spot::PrLine(at)) => {
                    menu.selected = at;
                    return Next::Open(vec![menu.links[at].clone()]);
                }
                Some(ui::Spot::PrKey(code)) => {
                    return self.press(KeyEvent::new(code, KeyModifiers::NONE));
                }
                Some(ui::Spot::Prs) => {}
                _ => self.prs_menu = None,
            }
            return Next::Draw;
        }
        if let Some(commands) = self.commands.as_mut() {
            match spot {
                Some(ui::Spot::Command(position))
                    if commands.selected == position && !commands.binding =>
                {
                    return self.commands_key(enter);
                }
                Some(ui::Spot::Command(position)) => {
                    commands.selected = position;
                    commands.binding = false;
                }
                Some(ui::Spot::Key(label)) => {
                    if let Some(key) = self.key_named(&label) {
                        return self.press(key);
                    }
                }
                _ => self.commands = None,
            }
            return Next::Draw;
        }
        if let Some(menu) = self.tabs_menu.as_mut() {
            let writing = menu.focus != ui::TabField::List;
            let busy = writing || menu.removing;
            match spot {
                Some(ui::Spot::TabDo(what)) => self.tab_do(what),
                // A field: the keys go to it, the tab's words in it when it was the list's.
                Some(ui::Spot::TabField(which)) if !menu.removing => {
                    if !writing {
                        self.tab_do(ui::TabDo::Edit);
                    }
                    if let Some(menu) = self.tabs_menu.as_mut()
                        && menu.focus != ui::TabField::List
                    {
                        menu.focus = which;
                    }
                }
                // A click on the new tab's line writes it; on a tab's, chooses it, and on the one
                // chosen, writes one of yours, as Enter does.
                Some(ui::Spot::TabLine(at)) if !busy && at == self.all.len() => {
                    self.tab_do(ui::TabDo::New)
                }
                Some(ui::Spot::TabLine(at)) if !busy && at == menu.at => {
                    self.tab_do(ui::TabDo::Edit)
                }
                Some(ui::Spot::TabLine(at)) if !busy => (menu.at, menu.error) = (at, None),
                Some(_) => {}
                // Outside it, a click closes it, unless it is writing or asking.
                None if !busy => self.tabs_menu = None,
                None => {}
            }
            return Next::Draw;
        }
        if self.covered() {
            return Next::Draw;
        }
        match spot {
            Some(
                ui::Spot::Prs
                | ui::Spot::PrLine(_)
                | ui::Spot::PrKey(_)
                | ui::Spot::Dead(_)
                | ui::Spot::DeadKey(_),
            ) => {}
            Some(ui::Spot::Tab(tab)) => self.show_tab(tab),
            Some(ui::Spot::NewTab) => self.new_tab(),
            Some(ui::Spot::Key(label)) => {
                if let Some(key) = self.key_named(&label) {
                    return self.press(key);
                }
            }
            Some(ui::Spot::Pick(pick)) if self.picked.as_ref() == Some(&pick) => {
                return self.press(enter);
            }
            Some(ui::Spot::Pick(pick)) => {
                self.picked = Some(pick);
                self.message = None;
            }
            Some(ui::Spot::Action(action)) => return self.act(action),
            Some(ui::Spot::Account(dir)) => {
                self.agents.account = dir;
                self.repick();
            }
            Some(ui::Spot::Period(recent)) => {
                self.agents.recent = recent;
                self.message = self.saved.save_recent(recent).err();
                self.repick();
            }
            Some(
                ui::Spot::Command(_)
                | ui::Spot::Choice(_)
                | ui::Spot::TabLine(_)
                | ui::Spot::TabField(_)
                | ui::Spot::TabDo(_),
            )
            | None => {}
        }
        Next::Draw
    }

    /// What a key does to the app; what needs the terminal or the disk is left for the loop.
    fn press(&mut self, key: KeyEvent) -> Next {
        let key = normalize_key(key);
        // While the agent has the keys, or a terminal tab, they are all its own, Ctrl+C and Esc
        // included; only Ctrl+Z, which leaves a `claude attach` anywhere, and Ctrl+], come back
        // to deck.
        if let Some(embed) = self.pane().filter(|embed| embed.focused) {
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
            // Ctrl+] arrives as Ctrl+5 where the terminal sends its old byte.
            if ctrl && matches!(key.code, KeyCode::Char('z' | 'Z' | ']' | '5')) {
                embed.focus(false);
                self.message = None;
            } else {
                embed.key(key);
            }
            return Next::Draw;
        }
        // The help goes with any key.
        if std::mem::take(&mut self.help) {
            return Next::Draw;
        }
        self.message = None;
        // The stop key pressed once waits for itself: any other key lets it go.
        if self.keys.action(key, self.tab) != Some(keys::Action::Stop) {
            self.armed = None;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Next::Quit;
        }
        if let Some(selected) = self.settings {
            match key.code {
                KeyCode::Esc => self.settings = None,
                KeyCode::Up | KeyCode::Char('k') => self.settings = Some(0),
                KeyCode::Down | KeyCode::Char('j') => self.settings = Some(1),
                KeyCode::Enter => {
                    let mode = if selected == 0 {
                        links::Mode::Browser
                    } else {
                        links::Mode::Terminal
                    };
                    self.message = Some(match self.saved.save_links(mode) {
                        Ok(()) => "Salvo nesta máquina · Esc volta".into(),
                        Err(error) => error,
                    });
                }
                _ => {}
            }
            return Next::Draw;
        }
        if self.killed.is_some() {
            return self.killed_key(key);
        }
        if let Some(menu) = self.prs_menu.as_mut() {
            let last = menu.links.len().saturating_sub(1);
            match key.code {
                KeyCode::Esc => self.prs_menu = None,
                KeyCode::Up | KeyCode::Char('k') => menu.selected = menu.selected.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => menu.selected = (menu.selected + 1).min(last),
                KeyCode::Enter => return Next::Open(vec![menu.links[menu.selected].clone()]),
                KeyCode::Char('t') => return Next::Open(menu.links.clone()),
                // GitHub again now: the checks that just ran.
                KeyCode::Char('r') => {
                    if let Some(infos) = &self.infos {
                        infos.again(menu.links.clone());
                    }
                }
                _ => {}
            }
            return Next::Draw;
        }
        // y installs vitals; any other key closes the modal, and an install under way goes on.
        if self.offer {
            if matches!(key.code, KeyCode::Char('y' | 'Y')) && self.installing.is_none() {
                return Next::Install;
            }
            self.offer = false;
            return Next::Draw;
        }
        if self.tabs_menu.is_some() {
            self.tabs_key(key);
            return Next::Draw;
        }
        if self.rename.is_some() {
            return self.rename_key(key);
        }
        if self.commands.is_some() {
            return self.commands_key(key);
        }
        if self.picker.is_some() {
            self.picker_key(key);
            return Next::Draw;
        }
        // What the agents tab has open over its list takes the keys: the new session, the
        // columns menu, the search being typed.
        if self.tab == ui::Tab::Fleet {
            if self.agents.draft.is_some() {
                self.draft_key(key);
                return Next::Draw;
            }
            if self.agents.menu.is_some() {
                self.menu_key(key);
                return Next::Draw;
            }
            if self.agents.grouping.is_some() {
                self.grouping_key(key);
                return Next::Draw;
            }
            if self.agents.naming.is_some() {
                self.naming_key(key);
                return Next::Draw;
            }
            if self.agents.typing {
                self.query_key(key);
                return Next::Draw;
            }
        }
        // The newest notice goes with Esc, before Esc's other steps.
        if key.code == KeyCode::Esc && self.notices.pop().is_some() {
            return Next::Draw;
        }
        // A command's key in the tab first: one set in keybindings.json may take a letter that
        // also moves.
        if let Some(action) = self.keys.action(key, self.tab) {
            return self.act(action);
        }
        match key.code {
            // Each tab's number shows it.
            KeyCode::Char(c @ '1'..='9') if key.modifiers.is_empty() => {
                if let Some(tab) = ui::numbered(&self.tabs, c) {
                    self.show_tab(tab);
                }
            }
            _ if self.tab.terminal() => return self.term_key(key),
            KeyCode::Tab if self.embed.is_some() => {
                if let Some(embed) = self.embed.as_mut() {
                    embed.focus(true);
                }
            }
            // Esc steps back, and the agent opened last is the first step.
            // On the wide screen, it stays closed until the selection moves on.
            KeyCode::Esc if self.embed.is_some() => {
                self.follow.1 = None;
                let name = self
                    .embed
                    .as_ref()
                    .map(|embed| embed.name.clone())
                    .unwrap_or_default();
                let parked = self.park_embed(true);
                self.message = Some(if parked {
                    format!("{name} em segundo plano; a conversa segue rodando")
                } else {
                    format!("{name} fechado; a sessão segue rodando")
                });
            }
            _ => return self.fleet_key(key),
        }
        Next::Draw
    }

    /// What a command does, pressed by its key or chosen in Ctrl+P.
    fn act(&mut self, action: keys::Action) -> Next {
        use keys::Action as A;
        match action {
            A::New => self.message = self.new_session(),
            A::MoveUp | A::MoveDown => self.message = self.order_session(action == A::MoveUp),
            A::Search if self.on(ui::Tab::Fleet) => {
                self.show_tab(ui::Tab::Fleet);
                self.agents.typing = true;
            }
            A::Search => {
                self.message = Some("a busca é das sessões, e a aba agents está desligada".into())
            }
            A::FilterWaiting => {
                self.agents.waiting = !self.agents.waiting;
                self.repick();
            }
            A::FilterQuiet => {
                self.agents.quiet = !self.agents.quiet;
                self.message = self.saved.save_quiet(self.agents.quiet).err();
                self.repick();
            }
            // With none there is no chip to say what the key did.
            A::FilterLeme if !self.snap.sessions.iter().any(scan::Agent::of_leme) => {
                self.message = Some("nenhuma sessão do leme para mostrar ou esconder".into());
            }
            A::FilterLeme => {
                self.agents.hide_leme = !self.agents.hide_leme;
                self.message = self.saved.save_hide_leme(self.agents.hide_leme).err();
                self.repick();
                // A notice of a session now hidden leaves.
                self.notice_waiting();
                self.notice_reviewed(Vec::new());
            }
            A::Together => {
                self.agents.together = !self.agents.together;
                self.message = self.saved.save_together(self.agents.together).err();
                self.repick();
            }
            A::FilterRecent => {
                self.agents.recent = self.agents.recent.next();
                self.message = self.saved.save_recent(self.agents.recent).err();
                self.repick();
            }
            A::Limits => {
                self.agents.limits = self.agents.limits.next();
                self.message = self.saved.save_limits(self.agents.limits).err();
            }
            A::FilterAccount => {
                let at =
                    self.agents.account.as_ref().and_then(|dir| {
                        self.accounts.iter().position(|account| account.dir == *dir)
                    });
                let next = at.map_or(0, |at| at + 1);
                self.agents.account = self.accounts.get(next).map(|account| account.dir.clone());
                self.repick();
            }
            A::Columns => self.agents.menu = Some(0),
            A::Resume => self.message = self.resume(),
            A::Group => self.message = self.ask_group(),
            A::Indent => self.message = self.indent(),
            A::Outdent => self.message = self.outdent(),
            A::Section => self.message = self.new_section(),
            A::Promote => self.message = self.promote(),
            A::Demote => self.message = self.demote(),
            A::Notice => return self.open_notice(),
            A::Commands | A::DeckCommands => {
                let deck = action == A::DeckCommands;
                self.commands = Some(search::Commands::new(self.command_list(deck), deck));
            }
            A::Help => self.help = true,
            A::Exit => return Next::Quit,
            A::Refresh => return Next::Rescan,
            A::Settings => {
                self.settings = Some(usize::from(self.saved.links() == links::Mode::Terminal))
            }
            A::Theme => self.picker = Some(Picker::new(self.theme)),
            A::Details => self.toggle_details(),
            A::Claude => self.toggle_claude(),
            // The PRs of the session in a menu.
            A::Prs => {
                let session = self.target();
                let name = session.map(|session| session.name.clone());
                let mut links = session.map(|session| session.prs.clone());
                match links.as_mut().filter(|links| !links.is_empty()) {
                    None => self.message = Some("nenhum PR conhecido desta sessão".into()),
                    Some(links) => {
                        ui::oldest_first(links);
                        if let Some(infos) = &self.infos {
                            infos.ask(links.clone());
                        }
                        self.prs_menu = Some(PrsMenu {
                            of: format!("da sessão {}", name.unwrap_or_default()),
                            links: std::mem::take(links),
                            selected: 0,
                        });
                    }
                }
            }
            // Every PR of the session.
            A::Pr => {
                let links = self.target().map(|session| session.prs.clone());
                match links.filter(|links| !links.is_empty()) {
                    Some(links) => return Next::Open(links),
                    None => self.message = Some("nenhum PR conhecido desta sessão".into()),
                }
            }
            A::Stop => return self.stop_agent(),
            A::Recover => self.message = self.open_killed(),
            A::Rename if matches!(self.picked, Some(Pick::Group(..))) => {
                self.message = self.ask_name()
            }
            A::Rename => self.message = self.ask_rename(),
            A::Tabs => self.open_tabs(),
            A::AutoUpdate => self.toggle_auto_update(),
            A::Agy => self.toggle_agy(),
        }
        Next::Draw
    }

    /// The fleet's own keys: moving through its accounts and sessions, Enter opening the one
    /// chosen in deck, in its own account, and Esc out. Its commands are in the keymap.
    fn fleet_key(&mut self, key: KeyEvent) -> Next {
        match key.code {
            // Esc steps back: the search, then the account, and only then out.
            KeyCode::Esc if !self.agents.query.is_empty() => {
                self.agents.query.clear();
                self.repick();
            }
            KeyCode::Esc if self.agents.account.is_some() => {
                self.agents.account = None;
                self.repick();
            }
            KeyCode::Esc => return Next::Quit,
            KeyCode::Up | KeyCode::Char('k') => self.step(-1),
            KeyCode::Down | KeyCode::Char('j') => self.step(1),
            KeyCode::PageUp => self.step(-10),
            KeyCode::PageDown => self.step(10),
            KeyCode::Home | KeyCode::Char('g') => self.step(isize::MIN),
            KeyCode::End | KeyCode::Char('G') => self.step(isize::MAX),
            KeyCode::Enter => self.message = self.open_agent(),
            _ => {}
        }
        Next::Draw
    }

    /// A session of the agents tab that started waiting for you since the last reading joins the
    /// notices, and the terminal's bell rings; none when deck opens. One stopped at its limit waits
    /// for the limit, not for you. One that stopped waiting leaves them.
    fn notice_waiting(&mut self) {
        // The notice is the agents tab's: off, nothing waits for you there, and turned on again it
        // starts from what waits then.
        if !self.on(ui::Tab::Fleet) {
            self.waited = None;
            self.notices
                .retain(|notice| !matches!(notice, Notice::Waiting { .. }));
            return;
        }
        let waiting: Vec<&scan::Agent> = ui::fleet::sessions(&self.accounts, &self.snap.sessions)
            .into_iter()
            .filter(|session| {
                ui::fleet::state(session) == scan::Activity::Waiting && session.limited.is_none()
            })
            .collect();
        let tucked = |session: &scan::Agent| ui::fleet::tucked(session, &self.agents);
        self.notices.retain(|notice| match notice {
            Notice::Waiting { id, .. } => {
                (waiting.iter()).any(|session| &session.id == id && !tucked(session))
            }
            Notice::Reviewed { .. } => true,
        });
        if let Some(before) = &self.waited {
            for new in waiting
                .iter()
                .filter(|session| !before.contains(&session.id) && !tucked(session))
            {
                let account = self
                    .accounts
                    .iter()
                    .find(|account| account.dir == new.claude_dir);
                self.notices.push(Notice::Waiting {
                    dir: new.claude_dir.clone(),
                    id: new.id.clone(),
                    name: new.name.clone(),
                    account: account.map_or_else(String::new, |account| account.label.clone()),
                    question: new.needs.clone().unwrap_or_default(),
                });
                self.bell = true;
            }
        }
        self.waited = Some(waiting.iter().map(|session| session.id.clone()).collect());
    }

    /// A pull request GitHub just said reviewed for its author to answer joins the notices, and
    /// the terminal's bell rings. One answered, asked to review again, merged or closed leaves them.
    /// One only hidden leme sessions worked on tells nothing: leme does, in its app.
    fn notice_reviewed(&mut self, reviewed: Vec<(String, moves::Info)>) {
        let prs = &self.snap.prs;
        let tucked = |link: &str| {
            let mut theirs = (self.snap.sessions.iter())
                .filter(|s| s.prs.iter().any(|pr| pr.trim_end_matches('/') == link))
                .peekable();
            theirs.peek().is_some() && theirs.all(|s| ui::fleet::tucked(s, &self.agents))
        };
        self.notices.retain(|notice| match notice {
            Notice::Reviewed { link, .. } => {
                prs.get(link).is_some_and(|state| state == "REVIEWED") && !tucked(link)
            }
            Notice::Waiting { .. } => true,
        });
        for (link, info) in reviewed {
            if tucked(&link) {
                continue;
            }
            self.notices.push(Notice::Reviewed {
                link,
                title: info.title,
                by: info.to_answer,
                changes: info.review.as_deref() == Some("CHANGES_REQUESTED"),
            });
            self.bell = true;
        }
    }

    /// The newest notice, opened: its session in deck from any tab, even where the filters hid
    /// it; its pull request in the browser.
    fn open_notice(&mut self) -> Next {
        let (dir, id) = match self.notices.pop() {
            Some(Notice::Waiting { dir, id, .. }) => (dir, id),
            Some(Notice::Reviewed { link, .. }) => return Next::Open(vec![link]),
            None => {
                self.message = Some("nenhum aviso para abrir".into());
                return Next::Draw;
            }
        };
        self.show_tab(ui::Tab::Fleet);
        let pick = Pick::Session(dir, id);
        let picks = ui::fleet::picks(
            &self.accounts,
            &self.snap.sessions,
            &self.agents,
            self.snap.now,
        );
        if !picks.contains(&pick) {
            (self.agents.waiting, self.agents.account) = (false, None);
            self.agents.query.clear();
        }
        self.picked = Some(pick);
        self.message = self.open_agent();
        Next::Draw
    }

    /// A new session, as claude agents starts one: what it is for, written where the footer was,
    /// in the folder of the session chosen and the account with the most room, unless you choose
    /// others. One put away with Ctrl+S comes back as it was.
    fn new_session(&mut self) -> Option<String> {
        if self.accounts.is_empty() {
            return Some("nenhuma conta do Claude Code nem do agy para a sessão".into());
        }
        if let Some(kept) = self.agents.kept.take() {
            self.agents.draft = Some(kept);
            return None;
        }
        let folders = self.folders(self.chosen_folder().into_iter().collect());
        // The account of the last one, while it is still one of deck's; else auto.
        let account = self.saved.account().and_then(|label| {
            self.accounts
                .iter()
                .position(|account| account.label == label)
        });
        let auto = ui::fleet::roomiest(&self.accounts, &self.snap.sessions, self.snap.now);
        let provider = account
            .or(auto)
            .and_then(|at| self.accounts.get(at))
            .map_or(agy::Provider::Claude, |a| a.provider);
        let (model, effort) = match provider {
            agy::Provider::Claude => self.saved.choice(),
            agy::Provider::Agy => self.saved.agy_choice(),
        };
        self.agents.draft = Some(ui::fleet::Draft {
            folders,
            account,
            model,
            effort,
            ..ui::fleet::Draft::default()
        });
        None
    }

    /// The folders a session can start in: the repositories of `first` and then of the sessions
    /// open, where deck runs, and their neighbors, the other repositories in the folders that
    /// hold them.
    fn folders(&self, first: Vec<PathBuf>) -> Vec<PathBuf> {
        let open = self.snap.sessions.iter().map(|session| session.cwd.clone());
        let mut folders: Vec<PathBuf> = Vec::new();
        for cwd in first.into_iter().chain(open) {
            let folder = PathBuf::from(ui::fleet::repository(&cwd).1);
            if folder.is_dir() && !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        if let Ok(here) = std::env::current_dir()
            && !folders.contains(&here)
        {
            folders.push(here);
        }
        let mut parents: Vec<PathBuf> = folders
            .iter()
            .filter_map(|folder| folder.parent().map(Path::to_path_buf))
            .collect();
        parents.dedup();
        let mut near: Vec<PathBuf> = parents
            .iter()
            .flat_map(|parent| std::fs::read_dir(parent).into_iter().flatten().flatten())
            .map(|entry| entry.path())
            .filter(|path| path.join(".git").exists() && !folders.contains(path))
            .collect();
        near.sort();
        near.dedup();
        folders.extend(near);
        folders
    }

    /// The keys of the new session: a select lit takes its own, as ui::select says; typing writes
    /// the prompt, as ui::prompt says, Tab goes through the choices, as ↑↓ do on a select, and,
    /// with no list open, Enter starts it, Ctrl+S puts it away and Esc lets it go.
    fn draft_key(&mut self, key: KeyEvent) {
        use ui::select::Did;
        let auto = ui::fleet::roomiest(&self.accounts, &self.snap.sessions, self.snap.now);
        let Some(draft) = self.agents.draft.as_mut() else {
            return;
        };
        let before = (draft.model, draft.effort);
        let account = draft.account;
        let before_provider = ui::fleet::draft_provider(draft, &self.accounts, auto);
        let did = select_key(draft, key, &self.accounts, auto);
        let fields = ui::fleet::Draft::FIELDS;
        let step = |field: usize, ahead: bool| cycle(field, fields, ahead);
        let select = draft.field > 0;
        match (did, key.code) {
            (Did::Next(_), code) => draft.field = step(draft.field, code == KeyCode::Tab),
            (Did::Pass, code @ (KeyCode::Tab | KeyCode::BackTab)) => {
                draft.field = step(draft.field, code == KeyCode::Tab);
            }
            // On a select closed, ↑↓ go through the choices too; Enter starts it, and Esc lets it
            // go, as on the prompt.
            (Did::Pass, code @ (KeyCode::Up | KeyCode::Down)) if select => {
                draft.field = step(draft.field, code == KeyCode::Down);
            }
            (Did::Pass, _) => match ui::prompt::key(&mut draft.prompt, key) {
                ui::prompt::Did::Send => self.message = self.start_session(),
                // Not while it is being sent: its answer closes the box.
                ui::prompt::Did::Keep if !draft.starting => {
                    self.agents.kept = self.agents.draft.take();
                    self.message = Some("pedido guardado: espaço o abre de novo".into());
                }
                ui::prompt::Did::Drop => self.agents.draft = None,
                ui::prompt::Did::Wrote => draft.field = 0,
                _ => {}
            },
            _ => {}
        }
        // Switching between a Claude Code account and an `agy` account loads that provider's saved
        // model and effort so the index always matches the provider's model list.
        if let Some(draft) = self.agents.draft.as_mut() {
            let now_provider = ui::fleet::draft_provider(draft, &self.accounts, auto);
            if now_provider != before_provider {
                let (model, effort) = match now_provider {
                    agy::Provider::Claude => self.saved.choice(),
                    agy::Provider::Agy => self.saved.agy_choice(),
                };
                draft.model = model;
                draft.effort = effort;
            } else if (draft.model, draft.effort) != before {
                self.message = match now_provider {
                    agy::Provider::Claude => self.saved.save_choice(draft.model, draft.effort),
                    agy::Provider::Agy => self.saved.save_agy_choice(draft.model, draft.effort),
                }
                .err();
            }
        }
        if let Some(draft) = self.agents.draft.as_ref()
            && draft.account != account
        {
            let label = draft.account.and_then(|at| self.accounts.get(at));
            let label = label.map(|account| account.label.as_str());
            self.message = self.saved.save_account(label).err();
        }
    }

    /// The new session, started in the background in the account and folder chosen.
    fn start_session(&mut self) -> Option<String> {
        if self.starting.is_some() {
            return Some("aguarde: uma sessão está começando".into());
        }
        let draft = self.agents.draft.as_ref()?;
        if draft.prompt.text.trim().is_empty() {
            return Some("escreva o que a sessão vai fazer".into());
        }
        let auto = ui::fleet::roomiest(&self.accounts, &self.snap.sessions, self.snap.now);
        let Some(account) = draft.account.or(auto).and_then(|at| self.accounts.get(at)) else {
            return Some("escolha a conta da sessão".into());
        };
        let cwd = draft
            .folders
            .get(draft.folder)
            .cloned()
            .or_else(|| std::env::current_dir().ok())?;
        let models = ui::fleet::models_for(account.provider);
        let model = models.get(draft.model).copied().unwrap_or(models[0]);
        let session = agents::Session::New {
            provider: account.provider,
            dir: account.dir.clone(),
            cwd,
            model: model.into(),
            effort: (draft.effort > 0).then(|| ui::fleet::EFFORTS[draft.effort].into()),
            prompt: draft.prompt.text.trim().into(),
        };
        let said = match account.provider {
            agy::Provider::Claude => format!("começando a sessão na conta {}…", account.label),
            agy::Provider::Agy => format!("começando a sessão no {}…", account.label),
        };
        let said = self.run_session(session, said);
        if let Some(draft) = self.agents.draft.as_mut() {
            draft.starting = self.starting.is_some();
        }
        said
    }

    /// What Claude Code answered to a session started, said in the footer. The new session's box
    /// goes once it began; one refused, as in a folder not trusted yet, keeps what was written.
    fn started(&mut self, answer: Result<String, String>) {
        self.starting = None;
        let answer = match (self.recovering.take(), answer) {
            (Some(session), Ok(said)) => match self.saved.unbury(&session) {
                Ok(()) => Ok(said),
                Err(error) => Ok(format!("{said}; {error}")),
            },
            (_, answer) => answer,
        };
        let written = &mut self.agents.draft;
        if let Some(draft) = written.as_mut().filter(|draft| draft.starting) {
            draft.starting = false;
            if answer.is_ok() {
                *written = None;
            }
        }
        self.message = Some(answer.unwrap_or_else(|error| error));
    }

    /// `R` on a session stopped: it comes back. One stopped at its account's limit continues now
    /// when the limit already turned, or is scheduled for when it turns, while deck is open; `R`
    /// again lets the schedule go.
    fn resume(&mut self) -> Option<String> {
        let Some(session) = self.target().cloned() else {
            return Some("R retoma uma sessão parada: escolha a linha dela".into());
        };
        match session.limited {
            Some(at) if at > scan::now() => {
                if let Some(scheduled) = self
                    .agents
                    .resumes
                    .iter()
                    .position(|(id, _)| *id == session.id)
                {
                    self.agents.resumes.remove(scheduled);
                    return Some(format!("{} não retoma mais sozinha", session.name));
                }
                self.agents.resumes.push((session.id.clone(), at));
                Some(format!(
                    "{} retoma às {}, quando o limite zerar, com “continue”, se o deck estiver aberto",
                    session.name,
                    ui::fleet::clock(at)
                ))
            }
            Some(_) => {
                let said = format!("retomando {} com “continue”…", session.name);
                self.run_session(continued(&session), said)
            }
            None if session.activity == scan::Activity::Gone && session.background => {
                let said = format!("trazendo {} de volta…", session.name);
                let respawn = match session.provider {
                    agy::Provider::Claude => agents::Session::Respawn {
                        id: session.id.clone(),
                        dir: session.claude_dir.clone(),
                    },
                    agy::Provider::Agy => agents::Session::AgyContinue {
                        session: session.session.clone(),
                        dir: session.claude_dir.clone(),
                        cwd: session.cwd.clone(),
                    },
                };
                self.run_session(respawn, said)
            }
            None => Some(format!("{} não está parada", session.name)),
        }
    }

    /// The resumes scheduled whose limit turned, a minute ago: one continues, the next one at the
    /// next reading.
    fn due(&mut self) {
        let now = scan::now();
        if self.starting.is_some() {
            return;
        }
        let Some(at) = self
            .agents
            .resumes
            .iter()
            .position(|(_, at)| at + 60 <= now)
        else {
            return;
        };
        let (id, _) = self.agents.resumes.remove(at);
        let Some(session) = self.snap.sessions.iter().find(|session| session.id == id) else {
            self.message = Some(format!("{id} saiu da lista: não retomei"));
            return;
        };
        // Since scheduled, it may have gone on, or stopped to ask you something.
        if session.limited.is_none() {
            self.message = Some(format!(
                "{} não está mais parada no limite: não retomei",
                session.name
            ));
            return;
        }
        let session = session.clone();
        let said = format!("o limite zerou: retomando {} com “continue”…", session.name);
        self.message = self.run_session(continued(&session), said);
    }

    /// A session started or brought back on a thread of its own: the footer says so, and then
    /// what Claude Code said, and the disk is read again.
    fn run_session(&mut self, session: agents::Session, said: String) -> Option<String> {
        if self.starting.is_some() {
            return Some("aguarde: uma sessão está começando".into());
        }
        let (send, receive) = std::sync::mpsc::channel();
        let run = self.run;
        match std::thread::Builder::new()
            .name("deck-session".into())
            .spawn(move || {
                let _ = send.send(run(session));
            }) {
            Ok(_) => {
                self.starting = Some(receive);
                Some(said)
            }
            Err(error) => Some(format!("não comecei a sessão: {error}")),
        }
    }

    /// The columns menu: the arrows choose, the space shows or hides, Shift and the arrows move
    /// the column, and every change is kept.
    fn menu_key(&mut self, key: KeyEvent) {
        let Some(at) = self.agents.menu else {
            return;
        };
        let last = self.agents.columns.len().saturating_sub(1);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let columns = &mut self.agents.columns;
        // The age keeps to the end of the line, and of the list.
        let pinned = |columns: &[(ui::fleet::Column, bool)], at: usize| {
            columns[at].0 == ui::fleet::Column::Age
        };
        let changed = match key.code {
            KeyCode::Up | KeyCode::Down if shift && pinned(columns, at) => false,
            KeyCode::Down if shift && at < last && pinned(columns, at + 1) => false,
            KeyCode::Up if shift && at > 0 => {
                columns.swap(at, at - 1);
                self.agents.menu = Some(at - 1);
                true
            }
            KeyCode::Down if shift && at < last => {
                columns.swap(at, at + 1);
                self.agents.menu = Some(at + 1);
                true
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.agents.menu = Some(at.saturating_sub(1));
                false
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.agents.menu = Some((at + 1).min(last));
                false
            }
            KeyCode::Char(' ')
                if !matches!(
                    columns[at].0,
                    ui::fleet::Column::Name | ui::fleet::Column::Edge
                ) =>
            {
                columns[at].1 = !columns[at].1;
                true
            }
            KeyCode::Esc | KeyCode::Enter => {
                self.agents.menu = None;
                false
            }
            _ => false,
        };
        if changed {
            self.message = self.saved.save_columns(&self.agents.columns).err();
        }
    }

    /// The search of the agents tab, typed: the list narrows to the names with what is typed,
    /// Enter keeps it, Esc lets it go, and the arrows still move.
    fn query_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.agents.query.clear();
                self.agents.typing = false;
            }
            KeyCode::Enter => self.agents.typing = false,
            // A word at a time, as in Claude Code's prompt.
            KeyCode::Backspace
                if key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                let mut field = field::Field::new(&self.agents.query);
                field.key(key, false);
                self.agents.query = field.text;
            }
            KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let mut field = field::Field::new(&self.agents.query);
                field.key(key, false);
                self.agents.query = field.text;
            }
            KeyCode::Backspace => {
                self.agents.query.pop();
            }
            KeyCode::Up => self.step(-1),
            KeyCode::Down => self.step(1),
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.agents.query.push(c)
            }
            _ => {}
        }
        self.repick();
    }

    /// `Shift+↑` or `Shift+↓` on a session: it trades places with the one above or below, inside
    /// its repository, and the order is kept, as in claude agents.
    fn order_session(&mut self, up: bool) -> Option<String> {
        let id = match self.picked.clone() {
            Some(Pick::Session(_, id)) => id,
            Some(Pick::Group(false, at)) => return self.order_section(at, up),
            Some(Pick::Group(true, at)) => return self.order_group(at, up),
            _ => return Some("ordenar vale numa sessão, numa seção ou num grupo".into()),
        };
        if ui::fleet::group_of(&self.agents, &id).is_none() {
            return self.order_in_repository(&id, up);
        }
        let mut group = ui::fleet::group(
            &self.accounts,
            &self.snap.sessions,
            &self.agents,
            &id,
            self.snap.now,
        );
        let at = group.iter().position(|other| *other == id)?;
        let to = if up {
            at.checked_sub(1)?
        } else {
            Some(at + 1).filter(|to| *to < group.len())?
        };
        group.swap(at, to);
        // Only the sessions still there: the file never grows with the ones gone.
        let sessions = &self.snap.sessions;
        self.agents.order.retain(|other| {
            !group.contains(other) && sessions.iter().any(|session| session.id == *other)
        });
        self.agents.order.extend(group);
        self.saved.save_order(&self.agents.order).err()
    }

    /// The groups' list over the list, for the session chosen: a group of yours, none, or a new one
    /// by the name typed.
    fn ask_group(&mut self) -> Option<String> {
        let Some(Pick::Session(_, id)) = self.picked.clone() else {
            return Some("agrupar vale numa sessão: escolha a linha dela".into());
        };
        let (_, chosen) = ui::fleet::group_items(&self.agents, &self.snap.sessions, &id, "");
        self.agents.grouping = Some((id, ui::select::Open::new(chosen)));
        Some("escolha o grupo, ou digite o nome de um novo".into())
    }

    /// A key on the groups' list, as on a select's: typed, it narrows the groups and names a new
    /// one; Enter, or Tab, puts the session in the one lit; Esc lets what was typed go, then
    /// closes it.
    fn grouping_key(&mut self, key: KeyEvent) {
        let Some((id, open)) = self.agents.grouping.take() else {
            return;
        };
        let typed = open.typed.clone();
        let items = |agents: &ui::fleet::Agents, typed: &str| {
            ui::fleet::group_items(agents, &self.snap.sessions, &id, typed)
        };
        let (options, chosen) = items(&self.agents, &typed);
        let mut open = Some(open);
        match ui::select::key(&mut open, chosen, &options, key) {
            ui::select::Did::Chose(at) | ui::select::Did::Next(at) => {
                self.message = self.put_in_group(&id, at, &typed);
            }
            _ => {
                // What was typed may have named a new group: the one lit, when nothing else is.
                if let Some(mut open) = open {
                    open.relit(&items(&self.agents, &open.typed).0);
                    self.agents.grouping = Some((id, open));
                }
            }
        }
    }

    /// The session of `id` put in the option `at` of the groups' list, `typed` on it: a group of
    /// yours, none, or a new one by that name, made last. Only the sessions still there are kept,
    /// and a group left with none goes.
    fn put_in_group(&mut self, id: &str, at: usize, typed: &str) -> Option<String> {
        let name = self.session_name(id);
        let groups = &mut self.agents.groups;
        let to = match at {
            at if at < groups.len() => Some(groups[at].0.clone()),
            at if at == groups.len() => None,
            _ => Some(typed.trim().to_string()),
        };
        for (_, ids) in groups.iter_mut() {
            ids.retain(|other| other != id);
        }
        if let Some(to) = &to {
            match groups.iter_mut().find(|(group, _)| group == to) {
                Some((_, ids)) => ids.push(id.to_string()),
                None => groups.push((to.clone(), vec![id.to_string()])),
            }
            // Over the accounts, out of its repository's section.
            for (_, ids) in &mut self.agents.sections {
                ids.retain(|other| other != id);
            }
        }
        self.agents.closed.retain(|other| other != id);
        let saved = self.keep_groups();
        self.repick();
        Some(saved.unwrap_or_else(|| match to {
            Some(group) => format!("«{name}» no grupo «{group}»"),
            None => format!("«{name}» fora dos grupos"),
        }))
    }

    /// The session chosen, by its id, or why `what` needs one.
    fn chosen_session(&self, what: &str) -> Result<String, String> {
        match &self.picked {
            Some(Pick::Session(_, id)) => Ok(id.clone()),
            _ => Err(format!("{what} vale numa sessão: escolha a linha dela")),
        }
    }

    fn session_name(&self, id: &str) -> String {
        (self.snap.sessions.iter())
            .find(|session| session.id == id)
            .map(|session| session.name.clone())
            .unwrap_or_default()
    }

    /// The parts of the repository of the session `id`, by their sessions' ids, and the sessions
    /// the list shows.
    fn parts_of(&self, id: &str) -> (ui::fleet::Parts, Vec<Pick>) {
        let parts = ui::fleet::block(&self.accounts, &self.snap.sessions, &self.agents, id)
            .into_iter()
            .map(|(section, members)| (section, members.iter().map(|s| s.id.clone()).collect()))
            .collect();
        (parts, self.shown_picks())
    }

    /// The lines the list shows, by what they are.
    fn shown_picks(&self) -> Vec<Pick> {
        ui::fleet::picks(
            &self.accounts,
            &self.snap.sessions,
            &self.agents,
            self.snap.now,
        )
    }

    /// A repository's sessions kept in the order of its parts, each section's together, as the
    /// list shows them: the next change starts from there. Only the sessions still there.
    fn settle(&mut self, parts: &ui::fleet::Parts) -> Option<String> {
        let ids: Vec<String> = parts.iter().flat_map(|(_, ids)| ids.clone()).collect();
        let sessions = &self.snap.sessions;
        self.agents.order.retain(|other| {
            !ids.contains(other) && sessions.iter().any(|session| session.id == *other)
        });
        self.agents.order.extend(ids);
        self.saved.save_order(&self.agents.order).err()
    }

    /// Your groups and sections kept as they are now: only the sessions still there, and none
    /// left with no session.
    fn keep_groups(&mut self) -> Option<String> {
        let sessions = &self.snap.sessions;
        for list in [&mut self.agents.groups, &mut self.agents.sections] {
            for (_, ids) in list.iter_mut() {
                ids.retain(|id| sessions.iter().any(|session| session.id == *id));
            }
            list.retain(|(_, ids)| !ids.is_empty());
        }
        let agents = &mut self.agents;
        let grouped = |id: &String| {
            (agents.groups.iter().chain(&agents.sections)).any(|(_, ids)| ids.contains(id))
        };
        let closed: Vec<String> = agents
            .closed
            .iter()
            .filter(|id| grouped(id))
            .cloned()
            .collect();
        agents.closed = closed;
        let groups = self.saved.save_groups(&self.agents.groups);
        let sections = self.saved.save_sections(&self.agents.sections);
        let closed = self.saved.save_closed(&self.agents.closed);
        groups.and(sections).and(closed).err()
    }

    /// Shift+↑↓ in a repository: the session trades places with the line shown above or below
    /// it, a section's whole moving as one; inside its section, with its neighbor there.
    fn order_in_repository(&mut self, id: &str, up: bool) -> Option<String> {
        let (mut parts, shown) = self.parts_of(id);
        let at = parts
            .iter()
            .position(|(_, ids)| ids.iter().any(|x| x == id))?;
        if parts[at].0.is_some() {
            let ids = &mut parts[at].1;
            let j = ids.iter().position(|x| x == id)?;
            let shows = |t: &usize| ui::fleet::shows(&shown, &ids[*t]);
            let to = if up {
                (0..j).rev().find(shows)?
            } else {
                (j + 1..ids.len()).find(shows)?
            };
            ids.swap(j, to);
        } else {
            let to = ui::fleet::beside(&parts, at, up, &shown)?;
            parts.swap(at, to);
        }
        self.settle(&parts)
    }

    /// Shift+↑↓ on a section's line: the whole section trades places with the line shown above or
    /// below it in its repository, a session alone or another section.
    fn order_section(&mut self, at: usize, up: bool) -> Option<String> {
        // Its repository, by one of its sessions still there.
        let sessions = &self.snap.sessions;
        let id = (self.agents.sections.get(at)?.1.iter())
            .find(|id| sessions.iter().any(|session| session.id == **id))?
            .clone();
        let (mut parts, shown) = self.parts_of(&id);
        let here = parts.iter().position(|(section, _)| *section == Some(at))?;
        let to = ui::fleet::beside(&parts, here, up, &shown)?;
        parts.swap(here, to);
        self.settle(&parts)
    }

    /// Shift+↑↓ on a group's line: it trades places with the group shown above or below it, and
    /// their order is kept.
    fn order_group(&mut self, at: usize, up: bool) -> Option<String> {
        let shown: Vec<usize> = (self.shown_picks().into_iter())
            .filter_map(|pick| match pick {
                Pick::Group(true, at) => Some(at),
                _ => None,
            })
            .collect();
        let here = shown.iter().position(|&other| other == at)?;
        let to = *shown.get(if up { here.checked_sub(1)? } else { here + 1 })?;
        self.agents.groups.swap(at, to);
        self.picked = Some(Pick::Group(true, to));
        self.saved.save_groups(&self.agents.groups).err()
    }

    /// Shift+→: the session goes into the section right above it in its repository, or else
    /// right below, among the lines shown; with none beside it, a section of its own starts there.
    fn indent(&mut self) -> Option<String> {
        let id = match self.chosen_session("pôr numa seção") {
            Ok(id) => id,
            Err(why) => return Some(why),
        };
        if let Some(group) = ui::fleet::group_of(&self.agents, &id) {
            return Some(format!(
                "a sessão está no grupo «{group}», no alto da lista: tire-a dele antes"
            ));
        }
        if let Some(k) = ui::fleet::section_of(&self.agents, &id) {
            return Some(format!(
                "a sessão já está na seção «{}»",
                self.agents.sections[k].0
            ));
        }
        let (mut parts, shown) = self.parts_of(&id);
        let at = parts.iter().position(|(_, ids)| ids.contains(&id))?;
        let above = ui::fleet::beside(&parts, at, true, &shown);
        let below = ui::fleet::beside(&parts, at, false, &shown);
        let k = if let Some(t) = above.filter(|&t| parts[t].0.is_some()) {
            parts.remove(at);
            parts[t].1.push(id.clone());
            parts[t].0
        } else if let Some(t) = below.filter(|&t| parts[t].0.is_some()) {
            parts.remove(at);
            parts[t - 1].1.insert(0, id.clone());
            parts[t - 1].0
        } else {
            return self.new_section();
        }?;
        self.agents.sections[k].1.push(id.clone());
        // Open, for the session to show in it.
        let members = self.agents.sections[k].1.clone();
        self.agents.closed.retain(|other| !members.contains(other));
        let said = format!(
            "«{}» na seção «{}»",
            self.session_name(&id),
            self.agents.sections[k].0
        );
        let error = self.settle(&parts).or(self.keep_groups());
        Some(error.unwrap_or(said))
    }

    /// A section of the session's own, where it is in its repository, out of the one it was in;
    /// its name is asked at once.
    fn new_section(&mut self) -> Option<String> {
        let id = match self.chosen_session("criar uma seção") {
            Ok(id) => id,
            Err(why) => return Some(why),
        };
        if let Some(group) = ui::fleet::group_of(&self.agents, &id) {
            return Some(format!(
                "a sessão está no grupo «{group}», no alto da lista: tire-a dele antes"
            ));
        }
        let (mut parts, _) = self.parts_of(&id);
        ui::fleet::take_out(&mut parts, &id)?;
        for (_, ids) in &mut self.agents.sections {
            ids.retain(|other| *other != id);
        }
        self.agents.closed.retain(|other| *other != id);
        self.agents
            .sections
            .push((ui::fleet::NEW_SECTION.into(), vec![id.clone()]));
        let error = self.settle(&parts).or(self.keep_groups());
        let at = ui::fleet::section_of(&self.agents, &id)?;
        self.agents.naming = Some(ui::fleet::Naming {
            top: false,
            at,
            name: field::Field::new(""),
        });
        error
    }

    /// Shift+←: the session out of its section, among its repository's sessions, right before
    /// the section when it was its first, and else right after; or out of its group.
    fn outdent(&mut self) -> Option<String> {
        let id = match self.chosen_session("tirar da seção") {
            Ok(id) => id,
            Err(why) => return Some(why),
        };
        if ui::fleet::group_of(&self.agents, &id).is_some() {
            let none = self.agents.groups.len();
            return self.put_in_group(&id, none, "");
        }
        let Some(k) = ui::fleet::section_of(&self.agents, &id) else {
            return Some("a sessão não está numa seção nem num grupo".into());
        };
        let said = format!(
            "«{}» fora da seção «{}»",
            self.session_name(&id),
            self.agents.sections[k].0
        );
        let (mut parts, _) = self.parts_of(&id);
        ui::fleet::take_out(&mut parts, &id)?;
        self.agents.sections[k].1.retain(|other| *other != id);
        self.agents.closed.retain(|other| *other != id);
        let error = self.settle(&parts).or(self.keep_groups());
        Some(error.unwrap_or(said))
    }

    /// The group, or the section, of the selection: its line, or a session in it.
    fn chosen_named(&self) -> Option<(bool, usize)> {
        match self.picked.as_ref()? {
            Pick::Group(top, at) => Some((*top, *at)),
            Pick::Session(_, id) => {
                let group = (self.agents.groups.iter()).position(|(_, ids)| ids.contains(id));
                (group.map(|at| (true, at)))
                    .or_else(|| ui::fleet::section_of(&self.agents, id).map(|at| (false, at)))
            }
            Pick::Account(_) => None,
        }
    }

    /// Another name for the group, or the section, of the selection, written over its line.
    fn ask_name(&mut self) -> Option<String> {
        let Some((top, at)) = self.chosen_named() else {
            return Some("a sessão não está numa seção nem num grupo".into());
        };
        let list = if top {
            &self.agents.groups
        } else {
            &self.agents.sections
        };
        let name = field::Field::new(&list.get(at)?.0);
        self.agents.naming = Some(ui::fleet::Naming { top, at, name });
        None
    }

    /// Enter on a group's line, or a section's: folded, its sessions out of sight, and the line
    /// says how many and how many wait for you; again, open.
    fn fold(&mut self, top: bool, at: usize) -> Option<String> {
        let list = if top {
            &self.agents.groups
        } else {
            &self.agents.sections
        };
        let ids = list.get(at)?.1.clone();
        if ui::fleet::folded(&self.agents, &ids) {
            self.agents.closed.retain(|id| !ids.contains(id));
        } else {
            self.agents.closed.extend(ids);
        }
        self.repick();
        self.saved.save_closed(&self.agents.closed).err()
    }

    /// The name being written, as a field: Enter gives it, and Esc, or Enter with none, keeps
    /// the one it had.
    fn naming_key(&mut self, key: KeyEvent) {
        let Some(naming) = self.agents.naming.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.agents.naming = None,
            KeyCode::Enter => {
                let Some(naming) = self.agents.naming.take() else {
                    return;
                };
                let name = naming.name.text.trim().to_string();
                let (list, what) = if naming.top {
                    (&mut self.agents.groups, "grupo")
                } else {
                    (&mut self.agents.sections, "seção")
                };
                let Some((old, _)) = list.get_mut(naming.at) else {
                    return;
                };
                if !name.is_empty() {
                    *old = name;
                }
                let said = format!("{what} «{old}»");
                self.message = Some(self.keep_groups().unwrap_or(said));
            }
            _ => {
                naming.name.key(key, false);
            }
        }
    }

    /// Ctrl+↑: the section of the selection becomes a group, over the accounts, with its
    /// sessions of every repository; one of the same name takes them in.
    fn promote(&mut self) -> Option<String> {
        let (top, at) = match self.chosen_named() {
            Some((false, at)) if at < self.agents.sections.len() => (false, at),
            Some((true, at)) => {
                let group = &self.agents.groups.get(at)?.0;
                return Some(format!("«{group}» já é um grupo, no alto da lista"));
            }
            _ => return Some("promover vale numa seção, ou numa sessão dela".into()),
        };
        let (name, ids) = self.agents.sections.remove(at);
        let group = match (self.agents.groups.iter()).position(|(group, _)| *group == name) {
            Some(group) => {
                self.agents.groups[group].1.extend(ids);
                group
            }
            None => {
                self.agents.groups.push((name.clone(), ids));
                self.agents.groups.len() - 1
            }
        };
        // The selection on the section's line goes to the group's.
        if self.picked == Some(Pick::Group(top, at)) {
            self.picked = Some(Pick::Group(true, group));
        }
        let error = self.keep_groups();
        self.repick();
        Some(error.unwrap_or_else(|| format!("«{name}» agora é um grupo, no alto da lista")))
    }

    /// Ctrl+↓: the group of the selection back in the repositories, a section in each of its
    /// sessions'.
    fn demote(&mut self) -> Option<String> {
        let at = match self.chosen_named() {
            Some((true, at)) if at < self.agents.groups.len() => at,
            _ => return Some("devolver vale num grupo, ou numa sessão dele".into()),
        };
        let (name, ids) = self.agents.groups.remove(at);
        self.agents.sections.push((name.clone(), ids));
        if self.picked == Some(Pick::Group(true, at)) {
            self.picked = Some(Pick::Group(false, self.agents.sections.len() - 1));
        }
        let error = self.keep_groups();
        self.repick();
        Some(error.unwrap_or_else(|| format!("«{name}» voltou aos repositórios, como seção")))
    }

    /// A terminal tab's own keys while deck has them: Enter and Tab give them to its command,
    /// opened again if it quit, and Esc goes out, as in the agents. Its commands are in the keymap.
    fn term_key(&mut self, key: KeyEvent) -> Next {
        match key.code {
            KeyCode::Esc => return Next::Quit,
            KeyCode::Enter if self.tab == ui::Tab::Ttyd => self.switch_ttyd(),
            KeyCode::Enter | KeyCode::Tab => {
                if !self.terms.contains_key(&self.tab) {
                    self.message = self.open_term(self.tab);
                }
                if let Some(pane) = self.terms.get_mut(&self.tab) {
                    pane.focus(true);
                }
            }
            _ => {}
        }
        Next::Draw
    }
}

/// A session stopped at its limit, continued under its own id.
fn continued(session: &scan::Agent) -> agents::Session {
    match session.provider {
        agy::Provider::Claude => agents::Session::Continue {
            id: session.id.clone(),
            dir: session.claude_dir.clone(),
        },
        agy::Provider::Agy => agents::Session::AgyContinue {
            session: session.session.clone(),
            dir: session.claude_dir.clone(),
            cwd: session.cwd.clone(),
        },
    }
}

/// What a key does to the select lit in the new session's box, as ui::select says; the option it
/// chose goes in the draft.
fn select_key(
    draft: &mut ui::fleet::Draft,
    key: KeyEvent,
    accounts: &[fleet::Account],
    auto: Option<usize>,
) -> ui::select::Did {
    let field = draft.field;
    if !ui::fleet::is_select(field) {
        return ui::select::Did::Pass;
    }
    let items = ui::fleet::items(draft, field, accounts, auto);
    let chosen = ui::fleet::chosen(draft, field);
    let did = ui::select::key(&mut draft.open, chosen, &items, key);
    if let ui::select::Did::Chose(at) | ui::select::Did::Next(at) = did {
        ui::fleet::choose(draft, field, at);
    }
    did
}

/// The next of `len`, or the one before, going round.
fn cycle(at: usize, len: usize, ahead: bool) -> usize {
    if ahead {
        (at + 1) % len
    } else {
        (at + len - 1) % len
    }
}

/// vitals 0.2.0, by its commit: a tag can be moved, and the tip of the branch is whatever was
/// pushed last.
const VITALS_REV: &str = "83daf18f4092e33fcc21c836c485b51c781438eb";

/// What `cargo` is given to install vitals: its repository, built by this machine's cargo.
const VITALS_INSTALL: [&str; 6] = [
    "install",
    "--locked",
    "--git",
    "https://github.com/victorlcampos/vitals",
    "--rev",
    VITALS_REV,
];

/// The tabs on that this deck shows: the one ttyd opened, `inside` a browser, has no ttyd tab, as
/// it would turn off its own page.
fn shown(all: &[(ui::Tab, bool)], inside: bool) -> Vec<ui::Tab> {
    let mut tabs = ui::shown(all);
    tabs.retain(|tab| !inside || *tab != ui::Tab::Ttyd);
    tabs
}

/// The `vitals` on the PATH, the one a terminal would run.
fn find_vitals() -> Option<PathBuf> {
    let bin = format!("vitals{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(&bin))
        .find(|path| path.is_file())
}

/// vitals installed by `cargo install`: where it is, once it is on the PATH, or why not, in
/// cargo's first error.
fn install_vitals() -> Result<PathBuf, String> {
    let output = Command::new("cargo")
        .args(VITALS_INSTALL)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            format!(
                "cargo install não rodou ({error}): o vitals se instala com o Rust, de rustup.rs"
            )
        })?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let error = said
            .lines()
            .find(|line| line.starts_with("error"))
            .or_else(|| said.lines().rev().find(|line| !line.trim().is_empty()))
            .unwrap_or_default();
        return Err(format!(
            "cargo install não instalou o vitals: {}",
            error.trim()
        ));
    }
    find_vitals().ok_or_else(|| {
        "o cargo instalou o vitals fora do PATH: ponha nele a pasta bin do cargo".into()
    })
}

/// The line `delta` lines from `at` in `lines`, kept inside them: the first one without `at`.
fn stepped<T: Clone + PartialEq>(lines: &[T], at: Option<&T>, delta: isize) -> Option<T> {
    let from = at
        .and_then(|at| lines.iter().position(|line| line == at))
        .unwrap_or(0);
    let to = from
        .saturating_add_signed(delta)
        .min(lines.len().saturating_sub(1));
    lines.get(to).cloned()
}

fn main() -> io::Result<()> {
    let mut claude_explicit = Vec::new();
    let mut agy_explicit = Vec::new();
    let mut print = false;
    let mut svg = None;
    let mut chosen = None;
    let mut link_mode = None;
    let mut args = std::env::args().skip(1).peekable();
    if args.next_if(|arg| arg == "update").is_some() {
        return update(args);
    }
    if args.next_if(|arg| arg == "keys").is_some() {
        return set_keys(args.collect());
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--claude-dir" => match args.next() {
                Some(dir) => claude_explicit.push(PathBuf::from(dir)),
                None => return usage("--claude-dir precisa de uma pasta"),
            },
            "--agy-dir" | "--gemini-dir" => match args.next() {
                Some(dir) => agy_explicit.push(PathBuf::from(dir)),
                None => return usage("--agy-dir precisa de uma pasta"),
            },
            "--print" => print = true,
            "--svg" => match args.next() {
                Some(path) => (print, svg) = (true, Some(PathBuf::from(path))),
                None => return usage("--svg precisa de um arquivo"),
            },
            "--links" => match args.next().as_deref().and_then(links::Mode::parse) {
                Some(mode) => link_mode = Some(mode),
                None => return usage("--links precisa de browser ou terminal"),
            },
            // The list alone is c now, inside deck, and saved: nothing to pass each time.
            "--mini" => return usage("o --mini virou o c, dentro do deck, que fica salvo"),
            "--theme" => match args.next().map(|name| (theme::find(&name), name)) {
                Some((Some(index), _)) => chosen = Some(index),
                Some((None, name)) => {
                    return usage(&format!("tema desconhecido: {name} (veja --list-themes)"));
                }
                None => return usage("--theme precisa de um nome"),
            },
            "--list-themes" => {
                THEMES.iter().for_each(|theme| println!("{}", theme.name));
                return Ok(());
            }
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("{}", update::VERSION);
                return Ok(());
            }
            other => return usage(&format!("opção desconhecida: {other}")),
        }
    }

    let saved = Saved { dir: saved::dir() };
    let sources: Vec<(PathBuf, agy::Provider)> =
        if claude_explicit.is_empty() && agy_explicit.is_empty() {
            claude_dirs()
                .into_iter()
                .map(|dir| (dir, agy::Provider::Claude))
                .chain(
                    // Off, only an `--agy-dir` brings it.
                    saved
                        .agy()
                        .then(agy::dirs)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|dir| (dir, agy::Provider::Agy)),
                )
                .collect()
        } else {
            claude_explicit
                .into_iter()
                .map(|dir| (dir, agy::Provider::Claude))
                .chain(
                    agy_explicit
                        .into_iter()
                        .map(|dir| (dir, agy::Provider::Agy)),
                )
                .collect()
        };
    let mut app = App::new(saved, chosen);
    app.accounts = fleet::Account::of_sources(&sources);
    app.agents.together = app
        .saved
        .together_saved()
        .unwrap_or_else(|| ui::fleet::mixed_providers(&app.accounts));
    let mut scanner = Scanner::with_sources(sources);
    if let Some(mode) = link_mode.filter(|_| !print) {
        app.saved.save_links(mode).map_err(io::Error::other)?;
    }
    // As in vitals, a theme given on the command line is saved as if picked in the app; a
    // picture of the screen is a look, not a change, and saves nothing.
    if let Some(index) = chosen.filter(|_| !print)
        && let Err(error) = app.saved.save_theme(index)
    {
        app.message = Some(error);
    }
    // A picture of the screen waits for the whole scan. deck opens on the sessions alone, and
    // reads their transcripts, most of a second the first time, on the scan's thread at once.
    if app.on(ui::Tab::Fleet) {
        app.set(if print {
            scanner.scan()
        } else {
            scanner.glance()
        });
    }
    app.vitals = find_vitals();
    if app.tab == ui::Tab::Vitals && app.vitals.is_none() {
        app.tab = app
            .tabs
            .iter()
            .copied()
            .find(|tab| *tab != ui::Tab::Vitals)
            .unwrap_or_default();
    }
    if print {
        // The fleet asks each account's usage only when its tab is the one to show.
        if app.tab == ui::Tab::Fleet {
            app.accounts = fleet::read_once(std::mem::take(&mut app.accounts));
        }
        return print_screen(&app, svg.as_deref());
    }
    let usage = app.saved.dir.as_ref().map(|dir| dir.join("usage"));
    let reader = fleet::Reader::spawn(app.accounts.clone(), usage);
    reader.watch(app.tab == ui::Tab::Fleet);
    app.reader = Some(reader);
    app.watch = Some(moves::Watch::spawn(moves::github_info));
    scanner.heads = Some(moves::Heads::spawn(moves::github_heads));
    app.infos = Some(moves::Asked::spawn("deck-info", |link: &String| {
        moves::github_info(link)
    }));
    if app.tab == ui::Tab::Ttyd {
        app.ttyd = Some(ttyd::read());
    }
    if app.tab.terminal() {
        app.message = app.open_term(app.tab);
    }
    if let Some(dir) = app.saved.dir.clone().filter(|_| update::release()) {
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        let (send, receive) = std::sync::mpsc::channel();
        if std::thread::Builder::new()
            .name("deck-update".into())
            .spawn(move || update::auto(&dir, &|| saved.auto_update(), &send))
            .is_ok()
        {
            app.updating = Some(receive);
        }
    }
    let mut terminal = init_terminal()?;
    let result = run(&mut terminal, scanner, &mut app);
    restore_terminal();
    result
}

/// Strips `CONTROL | ALT` from characters composed with Windows `AltGr` (Right Alt), such as `ç`,
/// `é`, `É`, and ABNT2 punctuation (`/` / `?`), so every text field, filter, and embedded terminal
/// receives the character plainly instead of discarding it or prefixing it with ESC.
fn normalize_key(mut key: KeyEvent) -> KeyEvent {
    if let KeyCode::Char(c) = key.code {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let altgr = (ctrl && alt && (!c.is_ascii() || (cfg!(windows) && c.is_ascii_punctuation())))
            || (cfg!(windows) && alt && !ctrl && !c.is_ascii());
        if altgr {
            key.modifiers
                .remove(KeyModifiers::CONTROL | KeyModifiers::ALT);
        }
    }
    key
}

/// How long to wait after the first pasteable key on Windows to detect whether another key from a
/// clipboard paste is already queued (far below human typing >= 50 ms and key repeat >= 30 ms).
const PASTE_FIRST_GAP: Duration = Duration::from_millis(5);
/// How long to keep draining subsequent chunks once a Windows paste burst is underway.
const PASTE_CONT_GAP: Duration = Duration::from_millis(15);
/// How long to wait for the closing `ESC [ 2 0 1 ~` inside an explicit bracketed paste sequence.
const PASTE_BRACKET_GAP: Duration = Duration::from_millis(50);
const PASTE_OPEN: [char; 5] = ['[', '2', '0', '0', '~'];
const PASTE_CLOSE: [char; 5] = ['[', '2', '0', '1', '~'];

/// Extracts the pasted character and whether it came from CR/Enter, or `None` for non-pasteable
/// navigation / shortcut keys.
fn paste_char(key: KeyEvent) -> Option<(char, bool)> {
    let key = normalize_key(key);
    let mods = key.modifiers;
    // A pasted LF: the Windows console turns the byte into the key that types it, Ctrl+Enter.
    if key.code == KeyCode::Enter && mods == KeyModifiers::CONTROL {
        return Some(('\n', false));
    }
    if mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::ALT) {
        return None;
    }
    match key.code {
        KeyCode::Enter if !mods.contains(KeyModifiers::SHIFT) => Some(('\n', true)),
        KeyCode::Char('\r') => Some(('\n', true)),
        KeyCode::Char('\n') => Some(('\n', false)),
        KeyCode::Tab => Some(('\t', false)),
        KeyCode::Char(c) if !c.is_control() => Some((c, false)),
        _ => None,
    }
}

/// Coalesces Windows console paste bursts into `Event::Paste(String)`.
///
/// On Windows, `crossterm` reads Win32 `INPUT_RECORD`s via `ReadConsoleInputW` without
/// `ENABLE_VIRTUAL_TERMINAL_INPUT`, so it never emits `Event::Paste`. Pasting in Windows Terminal
/// or ConHost delivers clipboard text either as a rapid burst of `KeyEvent`s (where every newline
/// arrives as `KeyCode::Enter`, or as `Ctrl+Enter` from a terminal that pastes LF, as Alacritty
/// does, and would otherwise submit immediately) or as literal
/// `ESC [ 2 0 0 ~ ... ESC [ 2 0 1 ~` key events, and delivers non-ASCII Unicode characters via
/// synthetic `VK_MENU` `KeyEventKind::Release` events without a preceding `Press`.
#[derive(Default)]
struct InputCoalescer {
    pending: VecDeque<Event>,
    pressed_chars: HashSet<char>,
}

impl InputCoalescer {
    fn pop_pending(&mut self) -> Option<Event> {
        self.pending.pop_front()
    }

    fn record_press(&mut self, code: KeyCode) {
        if let KeyCode::Char(c) = code {
            if self.pressed_chars.len() > 64 {
                self.pressed_chars.clear();
            }
            self.pressed_chars.insert(c);
            for lower in c.to_lowercase() {
                self.pressed_chars.insert(lower);
            }
        }
    }

    fn take_pressed_release(&mut self, code: KeyCode) -> bool {
        let KeyCode::Char(c) = code else {
            return matches!(code, KeyCode::Enter | KeyCode::Tab);
        };
        let mut removed = self.pressed_chars.remove(&c);
        for lower in c.to_lowercase() {
            removed |= self.pressed_chars.remove(&lower);
        }
        removed
    }

    /// Processes a freshly read event on Windows, returning either the event itself (with synthetic
    /// `VK_MENU` Unicode releases promoted to `Press`) or a coalesced `Event::Paste(String)`. Any
    /// trailing non-paste event is queued into `self.pending` so nothing is ever lost.
    fn coalesce<F>(
        &mut self,
        first: Event,
        accepts_paste: bool,
        mut poll_read: F,
    ) -> io::Result<Event>
    where
        F: FnMut(Duration) -> io::Result<Option<Event>>,
    {
        match first {
            Event::FocusGained | Event::FocusLost => {
                self.pressed_chars.clear();
                return Ok(first);
            }
            Event::Key(_) => {}
            other => return Ok(other),
        }
        let Event::Key(raw_key) = first else {
            unreachable!()
        };
        let norm = normalize_key(raw_key);
        let (first_event, first_was_synthetic) = match raw_key.kind {
            KeyEventKind::Release => {
                if self.take_pressed_release(norm.code) {
                    return Ok(Event::Key(raw_key));
                }
                if let KeyCode::Char(c) = norm.code
                    && !c.is_ascii()
                {
                    let promoted = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
                    (Event::Key(promoted), true)
                } else {
                    return Ok(Event::Key(raw_key));
                }
            }
            KeyEventKind::Press => {
                self.record_press(norm.code);
                (Event::Key(raw_key), false)
            }
            KeyEventKind::Repeat => return Ok(Event::Key(raw_key)),
        };

        if !accepts_paste {
            return Ok(first_event);
        }

        // Literal `ESC [ 2 0 0 ~ ... ESC [ 2 0 1 ~` delivered as raw Win32 key events.
        if !first_was_synthetic && norm.code == KeyCode::Esc && norm.modifiers.is_empty() {
            return self.coalesce_literal_bracketed(first_event, &mut poll_read);
        }

        let Event::Key(first_key) = first_event else {
            unreachable!()
        };
        let Some((first_ch, first_is_cr)) = paste_char(first_key) else {
            return Ok(first_event);
        };

        let mut text = String::new();
        text.push(first_ch);
        let mut prev_was_cr = first_is_cr;
        let mut count = 1usize;
        let mut saw_release_between_keys = first_was_synthetic;
        let mut saw_release_since_last_press = first_was_synthetic;
        let mut second_raw: Option<Event> = None;
        let first_deadline = Instant::now() + PASTE_FIRST_GAP;

        loop {
            let wait = if count < 2 {
                let Some(left) = first_deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                left
            } else {
                PASTE_CONT_GAP
            };
            let Some(ev) = poll_read(wait)? else {
                break;
            };
            match ev {
                Event::Key(k) if k.kind == KeyEventKind::Release => {
                    let nk = normalize_key(k);
                    if self.take_pressed_release(nk.code) {
                        saw_release_since_last_press = true;
                    } else if let KeyCode::Char(c) = nk.code
                        && !c.is_ascii()
                    {
                        saw_release_between_keys = true;
                        saw_release_since_last_press = true;
                        text.push(c);
                        prev_was_cr = false;
                        count += 1;
                    }
                }
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    let nk = normalize_key(k);
                    if let Some((ch, is_cr)) = paste_char(nk) {
                        self.record_press(nk.code);
                        if saw_release_since_last_press {
                            saw_release_between_keys = true;
                        }
                        saw_release_since_last_press = false;
                        if count == 1 {
                            second_raw = Some(Event::Key(k));
                        }
                        if ch == '\n' && !is_cr && prev_was_cr {
                            prev_was_cr = false;
                        } else {
                            text.push(ch);
                            prev_was_cr = is_cr;
                        }
                        count += 1;
                    } else {
                        self.pending.push_back(Event::Key(k));
                        break;
                    }
                }
                Event::Key(_) => {}
                other => {
                    self.pending.push_back(other);
                    break;
                }
            }
        }

        // Distinguish clipboard pastes from a human rolling two fingers on two keys (e.g. `y` +
        // `Enter` where both Presses arrive before any Release).
        if count >= 3 || (count == 2 && saw_release_between_keys) {
            Ok(Event::Paste(text))
        } else {
            if let Some(second) = second_raw {
                self.pending.push_front(second);
            }
            Ok(first_event)
        }
    }

    fn coalesce_literal_bracketed<F>(
        &mut self,
        esc_event: Event,
        poll_read: &mut F,
    ) -> io::Result<Event>
    where
        F: FnMut(Duration) -> io::Result<Option<Event>>,
    {
        let mut buffered: Vec<Event> = Vec::new();
        let mut matched = 0usize;
        while matched < PASTE_OPEN.len() {
            let Some(ev) = poll_read(PASTE_FIRST_GAP)? else {
                self.pending.extend(buffered);
                return Ok(esc_event);
            };
            match ev {
                Event::Key(k) if k.kind == KeyEventKind::Release => {
                    let _ = self.take_pressed_release(normalize_key(k).code);
                }
                Event::Key(k)
                    if k.kind == KeyEventKind::Press
                        && normalize_key(k).code == KeyCode::Char(PASTE_OPEN[matched]) =>
                {
                    self.record_press(normalize_key(k).code);
                    buffered.push(Event::Key(k));
                    matched += 1;
                }
                other => {
                    buffered.push(other);
                    self.pending.extend(buffered);
                    return Ok(esc_event);
                }
            }
        }

        let mut text = String::new();
        let mut prev_was_cr = false;
        let mut in_close: Option<usize> = None;
        while let Some(ev) = poll_read(PASTE_BRACKET_GAP)? {
            match ev {
                Event::Key(k) if k.kind == KeyEventKind::Release => {
                    let nk = normalize_key(k);
                    if !self.take_pressed_release(nk.code)
                        && let KeyCode::Char(c) = nk.code
                        && !c.is_ascii()
                    {
                        in_close = None;
                        text.push(c);
                        prev_was_cr = false;
                    }
                }
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    let nk = normalize_key(k);
                    if nk.code == KeyCode::Esc && nk.modifiers.is_empty() {
                        in_close = Some(0);
                        continue;
                    }
                    if let Some(pos) = in_close {
                        if nk.code == KeyCode::Char(PASTE_CLOSE[pos]) {
                            self.record_press(nk.code);
                            if pos + 1 == PASTE_CLOSE.len() {
                                break;
                            }
                            in_close = Some(pos + 1);
                            continue;
                        }
                        for &c in &PASTE_CLOSE[..pos] {
                            text.push(c);
                        }
                        in_close = None;
                    }
                    if let Some((ch, is_cr)) = paste_char(nk) {
                        self.record_press(nk.code);
                        if ch == '\n' && !is_cr && prev_was_cr {
                            prev_was_cr = false;
                        } else {
                            text.push(ch);
                            prev_was_cr = is_cr;
                        }
                    } else {
                        self.pending.push_back(Event::Key(k));
                        break;
                    }
                }
                Event::Key(_) => {}
                other => {
                    self.pending.push_back(other);
                    break;
                }
            }
        }
        Ok(Event::Paste(text))
    }
}

/// Terminal backed by `SyncBackend` so every frame is emitted atomically inside DEC Mode 2026
/// synchronized output with the hardware cursor hidden before cell diffs and positioned *before*
/// being shown — eliminating cursor flicker over animated spinners (`1 trabalhando`, embedded
/// `claude` / `agy` panes) and while typing.
type Screen = Terminal<SyncBackend<io::Stdout>>;

/// Shared in-memory byte buffer fed to `CrosstermBackend` so `Backend::draw` / `clear_region`
/// never flush mid-frame to the OS terminal pipe.
#[derive(Clone, Default)]
struct FrameBuf(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl Write for FrameBuf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct SyncBackend<W: Write> {
    inner: CrosstermBackend<FrameBuf>,
    buf: FrameBuf,
    out: W,
    in_frame: bool,
    want_show: bool,
    want_pos: Option<Position>,
    was_shown: bool,
    last_pos: Option<Position>,
}

impl<W: Write> SyncBackend<W> {
    fn new(out: W) -> Self {
        let buf = FrameBuf(std::rc::Rc::new(std::cell::RefCell::new(
            Vec::with_capacity(64 * 1024),
        )));
        Self {
            inner: CrosstermBackend::new(buf.clone()),
            buf,
            out,
            in_frame: false,
            want_show: false,
            want_pos: None,
            was_shown: true,
            last_pos: None,
        }
    }

    fn begin_frame(&mut self) {
        if !self.in_frame {
            let mut buf = self.buf.0.borrow_mut();
            // DEC Mode 2026 (Synchronized Output) + Hide Cursor before any cell diff or clear.
            buf.extend_from_slice(b"\x1b[?2026h\x1b[?25l");
            self.in_frame = true;
        }
    }
}

impl<W: Write> Backend for SyncBackend<W> {
    type Error = io::Error;

    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let mut iter = content.peekable();
        if iter.peek().is_none() {
            return Ok(());
        }
        self.begin_frame();
        self.inner.draw(iter)
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        self.want_show = false;
        self.want_pos = None;
        Ok(())
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        self.want_show = true;
        Ok(())
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        self.want_pos = Some(position.into());
        Ok(())
    }

    fn clear(&mut self) -> io::Result<()> {
        self.clear_region(ClearType::All)
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        self.begin_frame();
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> io::Result<Size> {
        self.inner.size()
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        let cursor_changed =
            self.want_show != self.was_shown || (self.want_show && self.want_pos != self.last_pos);
        if !self.in_frame && !cursor_changed {
            return Ok(());
        }
        self.begin_frame();
        {
            let mut buf = self.buf.0.borrow_mut();
            if self.want_show {
                // Always position the cursor *before* showing it so it never flashes at the last
                // updated cell (like `1 trabalhando` or a spinner inside Claude / `agy`).
                if let Some(pos) = self.want_pos {
                    write!(buf, "\x1b[{};{}H", pos.y + 1, pos.x + 1)?;
                }
                buf.extend_from_slice(b"\x1b[?25h");
            }
            buf.extend_from_slice(b"\x1b[?2026l");
            self.out.write_all(&buf)?;
            buf.clear();
        }
        self.out.flush()?;
        self.in_frame = false;
        self.was_shown = self.want_show;
        self.last_pos = self.want_pos;
        Ok(())
    }
}

fn init_terminal() -> io::Result<Screen> {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        prev_hook(info);
    }));
    enable_raw_mode()?;
    ratatui::crossterm::execute!(io::stdout(), EnterAlternateScreen, Hide)?;
    Terminal::new(SyncBackend::new(io::stdout()))
}

fn restore_terminal() {
    let _ = ratatui::crossterm::execute!(io::stdout(), EndSynchronizedUpdate, Show);
    ratatui::restore();
}

/// `deck update`: deck's newest version, downloaded from its release or built from its
/// repository, in place of this deck; with `--check`, only whether there is one; with `--quiet`,
/// asking nothing, as the deck open runs it.
fn update(args: impl Iterator<Item = String>) -> io::Result<()> {
    let (mut check, mut quiet) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--check" => check = true,
            "--quiet" => quiet = true,
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            other => return usage(&format!("opção desconhecida para deck update: {other}")),
        }
    }
    let repo = update::repo(std::env::var_os("DECK_REPO"));
    if let Err(error) = update::run(&repo, check, quiet) {
        eprintln!("deck: {error}");
        std::process::exit(1)
    }
    Ok(())
}

/// The mouse, and pastes as a whole, for the agent's Claude Code; the terminal's own handling
/// comes back on exit, including error paths.
struct MouseCapture;

impl MouseCapture {
    fn enable() -> io::Result<Self> {
        ratatui::crossterm::execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
        Ok(Self)
    }
}

impl Drop for MouseCapture {
    fn drop(&mut self) {
        let _ =
            ratatui::crossterm::execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    }
}

fn run(terminal: &mut Screen, mut scanner: Scanner, app: &mut App) -> io::Result<()> {
    let _mouse = MouseCapture::enable()?;
    // The disk and the processes read on a thread of their own: a scan takes tens of
    // milliseconds, which the keys and the agent's terminal would otherwise wait at every RESCAN.
    // With the agents tab off, it reads nothing.
    let (ask, asked) = std::sync::mpsc::channel::<()>();
    let (send, scans) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("deck-scan".into())
        .spawn(move || {
            for () in asked {
                if send.send(scanner.scan()).is_err() {
                    break;
                }
            }
        })?;
    let mut scanning = false;
    // The first scan goes at once: deck opened on a glance at the sessions.
    let mut scanned = Instant::now() - RESCAN;
    let started = Instant::now();
    let mut drawn = ui::Drawn::default();
    let mut draw = true;
    let mut input = InputCoalescer::default();
    loop {
        // A frame when something changed: a key, the mouse, what the agent wrote, or the
        // spinner's turn, which also brings what the disk said since the last one.
        draw |= app.pump();
        if std::mem::take(&mut app.bell) {
            let _ = io::stdout().write_all(b"\x07");
            let _ = io::stdout().flush();
        }
        if let Some(accounts) = app.reader.as_ref().and_then(fleet::Reader::latest) {
            app.accounts = accounts;
            app.repick();
            draw = true;
        }
        draw |= app.follow(Instant::now());
        let tick = (started.elapsed().as_millis() / 150) as usize;
        draw |= tick != app.tick;
        app.tick = tick;
        if std::mem::take(&mut draw) {
            terminal.draw(|frame| drawn = ui::draw_interactive(frame, &app.view()))?;
            app.room = drawn.room;
            app.split = drawn.split;
            if let Some(pane) = app.pane() {
                pane.resize(drawn.room.height, drawn.room.width);
            }
        }
        // An agent's terminal changes many times a second, shown at a terminal's 60 frames; a key
        // wakes the loop at once anyway.
        let wait = if app.pane().is_some() || !app.agy_embeds.is_empty() {
            16
        } else {
            150
        };
        let next_event = if let Some(ev) = input.pop_pending() {
            Some(ev)
        } else if event::poll(Duration::from_millis(wait))? {
            let raw = event::read()?;
            let ev = if cfg!(windows) {
                input.coalesce(raw, app.accepts_paste(), |timeout| {
                    if event::poll(timeout)? {
                        Ok(Some(event::read()?))
                    } else {
                        Ok(None)
                    }
                })?
            } else {
                raw
            };
            Some(ev)
        } else {
            None
        };
        if let Some(ev) = next_event {
            draw = true;
            let next = match ev {
                Event::Key(key) if key.kind == KeyEventKind::Press => app.press(key),
                Event::Mouse(mouse) => app.mouse(mouse, &drawn),
                Event::Paste(text) => {
                    app.paste(&text);
                    Next::Draw
                }
                _ => Next::Draw,
            };
            match next {
                Next::Draw => {}
                Next::Quit => return Ok(()),
                Next::Rescan => scanned = Instant::now() - RESCAN,
                Next::Open(urls) => {
                    if app.saved.links() == links::Mode::Terminal {
                        app.message = links::show(terminal, &urls).err();
                    } else {
                        app.message = Some(open_all(&urls));
                    }
                }
                Next::Stop(target) => {
                    let (send, receive) = std::sync::mpsc::channel();
                    match std::thread::Builder::new()
                        .name("deck-stop".into())
                        .spawn(move || {
                            let _ = send.send(target.run());
                        }) {
                        Ok(_) => {
                            app.stopping = Some(receive);
                            app.message = Some("pedindo que o agente pare…".into());
                        }
                        Err(error) => app.message = Some(format!("não iniciei a parada: {error}")),
                    }
                }
                Next::Install => {
                    let (send, receive) = std::sync::mpsc::channel();
                    match std::thread::Builder::new()
                        .name("deck-vitals".into())
                        .spawn(move || {
                            let _ = send.send(install_vitals());
                        }) {
                        Ok(_) => app.installing = Some(receive),
                        Err(error) => {
                            app.offer = false;
                            app.message = Some(format!("não iniciei a instalação: {error}"));
                        }
                    }
                }
            }
        }
        if let Some(answer) = app
            .installing
            .as_ref()
            .and_then(|pending| pending.try_recv().ok())
        {
            app.installed(answer);
        }
        if let Some(said) = app
            .updating
            .as_ref()
            .and_then(|pending| pending.try_recv().ok())
        {
            app.updating = None;
            app.message = Some(said);
        }
        if let Some(answer) = app
            .starting
            .as_ref()
            .and_then(|pending| pending.try_recv().ok())
        {
            app.started(answer);
            scanned = Instant::now() - RESCAN;
        }
        if let Some(answer) = app
            .stopping
            .as_ref()
            .and_then(|pending| pending.try_recv().ok())
        {
            app.stopped(answer);
            scanned = Instant::now() - RESCAN;
        }
        match scans.try_recv() {
            Ok(snap) => {
                app.set(snap);
                scanning = false;
                draw = true;
            }
            // The scan panicked, and the panic already gave the terminal back: deck ends too.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(io::Error::other("a leitura do disco parou"));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        // One scan at a time: one asked for meanwhile goes as soon as it ends.
        if !scanning && scanned.elapsed() >= RESCAN {
            app.due();
            app.reread_keys();
            app.reread_tabs();
            scanning = app.on(ui::Tab::Fleet) && ask.send(()).is_ok();
            scanned = Instant::now();
        }
    }
}

/// Where the selection goes when `gone` leaves the lines, as a card archived or an agent killed
/// does: to the first line after it, in `before`, that is still in `after`, or else to the last
/// one before it.
fn next_to<T: Clone + PartialEq>(gone: &T, before: &[T], after: &[T]) -> Option<T> {
    let at = before.iter().position(|key| key == gone)?;
    before[at + 1..]
        .iter()
        .chain(before[..at].iter().rev())
        .find(|key| after.contains(key))
        .cloned()
}

/// What the theme list and the commands share: the arrows move, typing filters. True when
/// what is typed changed.
fn list_key(key: KeyEvent, query: &mut String, selected: &mut usize, len: usize) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let last = len.saturating_sub(1);
    match key.code {
        KeyCode::Up => *selected = selected.saturating_sub(1),
        KeyCode::Down => *selected = (*selected + 1).min(last),
        KeyCode::PageUp => *selected = selected.saturating_sub(PAGE),
        KeyCode::PageDown => *selected = (*selected + PAGE).min(last),
        KeyCode::Home => *selected = 0,
        KeyCode::End => *selected = last,
        // A word at a time, as in Claude Code's prompt.
        KeyCode::Backspace if ctrl || key.modifiers.contains(KeyModifiers::ALT) => {
            let mut field = field::Field::new(query);
            field.key(key, false);
            *query = field.text;
            return true;
        }
        KeyCode::Char('w') if ctrl => {
            let mut field = field::Field::new(query);
            field.key(key, false);
            *query = field.text;
            return true;
        }
        KeyCode::Backspace => {
            query.pop();
            return true;
        }
        KeyCode::Char('u') if ctrl => {
            query.clear();
            return true;
        }
        KeyCode::Char(ch) if !ctrl => {
            query.push(ch);
            return true;
        }
        _ => {}
    }
    false
}

/// Opens the links in the browser, and says so: the link, or how many pull requests.
fn open_all(links: &[String]) -> String {
    if let Some(error) = links.iter().find_map(|link| launch(link).err()) {
        return error;
    }
    match links {
        [link] => format!("abrindo {link}"),
        _ => format!("abrindo {} PRs", links.len()),
    }
}

/// Opens a link in the browser, without waiting for it.
fn launch(url: &str) -> Result<(), String> {
    // Not every link comes from pull_requests(), a push's comes from gh, and each opener takes a
    // file or a program as well as a link.
    if !links::web(url) {
        return Err("link inválido para abrir no navegador".into());
    }
    // No shell: cmd would read a link's `&` or `|` as its own.
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("navegador: {error}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// $CLAUDE_CONFIG_DIR, ~/.claude and every ~/.claude-* that has sessions: one per Claude account.
fn claude_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Some(home) = agy::home_dir() {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&home)
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        found.retain(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            (name == ".claude" || name.starts_with(".claude-"))
                && (path.join("sessions").is_dir() || path.join("jobs").is_dir())
        });
        found.sort();
        dirs.extend(found);
    }
    let mut unique: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        let real = agy::clean_path(dir.canonicalize().unwrap_or(dir));
        if !unique.contains(&real) {
            unique.push(real);
        }
    }
    unique
}

fn is_default_dir(dir: &Path) -> bool {
    agy::home_dir().is_some_and(|home| {
        let default = home.join(".claude");
        default == dir
            || dir
                .canonicalize()
                .ok()
                .zip(default.canonicalize().ok())
                .is_some_and(|(a, b)| a == b)
    })
}

fn print_screen(app: &App, svg: Option<&Path>) -> io::Result<()> {
    let size = |name: &str, default: u16| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(default)
    };
    let (width, height) = (size("COLUMNS", 140), size("LINES", 40));
    let mut terminal =
        Terminal::new(TestBackend::new(width, height)).expect("the test backend never fails");
    terminal
        .draw(|frame| ui::draw(frame, &app.view()))
        .expect("the test backend never fails");
    if let Some(path) = svg {
        return std::fs::write(path, cerne::snapshot::svg(terminal.backend().buffer()));
    }
    let screen = cerne::snapshot::text(terminal.backend().buffer());
    // `deck --print | head` closes the pipe early; that is the reader's choice, not an error.
    match io::stdout().write_all(screen.as_bytes()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// `deck keys`: every command with its keys in each tab; `deck keys <tecla> <ação> [aba]` sets one, in the tab named (`global`, `agents`, `vitals`) or else where the action belongs, and
/// `null` in place of the action leaves the key doing nothing there.
fn set_keys(args: Vec<String>) -> io::Result<()> {
    let saved = Saved { dir: saved::dir() };
    let set = match args.as_slice() {
        [] => {
            print!("{}", keys::list(&saved));
            return Ok(());
        }
        [key, action, tab @ ..] if tab.len() <= 1 => keys::Stroke::parse(key).and_then(|stroke| {
            let action = match action.as_str() {
                "null" => None,
                name => Some(keys::Action::find(name).ok_or_else(|| {
                    format!("«{name}» não é ação do deck: deck keys lista todas")
                })?),
            };
            let context = match tab.first().map(|name| name.to_lowercase()) {
                None => action.and_then(|action| action.home(None)),
                Some(name) if name == "global" => None,
                Some(name) => Some(
                    ui::Tab::named(&name)
                        .ok_or_else(|| format!("«{name}» não é aba: global, agents ou vitals"))?,
                ),
            };
            keys::bind(&saved, stroke, action, context)
        }),
        _ => {
            Err("deck keys pede uma tecla e uma ação (ou null), e a aba, se quiser; ou nada".into())
        }
    };
    match set {
        Ok(said) => println!("{said}"),
        Err(error) => {
            eprintln!("deck: {error}");
            std::process::exit(2);
        }
    }
    Ok(())
}

fn usage(error: &str) -> io::Result<()> {
    eprintln!("deck: {error}\n\n{HELP}");
    std::process::exit(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::tests::scratch;
    use crate::scan::Activity;

    #[test]
    fn the_browser_gets_web_links_alone() {
        // A file that isn't there, so nothing opens if the check is gone.
        assert!(launch("no-such-file").is_err());
    }

    /// deck as it opens with its files in `dir`.
    fn open(dir: &Path) -> App {
        let saved = Saved {
            dir: Some(dir.to_owned()),
        };
        App::new(saved, None)
    }

    #[test]
    fn ctrl_d_takes_agy_out_of_deck_and_brings_it_back() {
        let dir = scratch("toggle-agy");
        for (said, on, answer) in [
            ("Tirar o agy", false, "o agy sai do deck"),
            ("Mostrar o agy", true, "o agy volta ao deck"),
        ] {
            let mut app = open(&dir);
            app.press(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
            for c in said.chars() {
                press(&mut app, KeyCode::Char(c));
            }
            assert!(screen(&app, (118, 30)).contains(said));
            press(&mut app, KeyCode::Enter);
            assert_eq!(app.saved.agy(), on);
            assert!(app.message.unwrap().starts_with(answer));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_apply_and_persist_link_mode_without_triggering_card_actions() {
        let dir = scratch("settings-links");
        let mut app = open(&dir);
        assert_eq!(app.saved.links(), links::Mode::Browser);
        press(&mut app, KeyCode::Char(','));
        assert_eq!(app.settings, Some(0));
        for size in [(118, 30), (60, 30), (35, 50)] {
            let shown = screen(&app, size);
            assert!(
                shown.contains("Configurações") && shown.contains("Enter aplica"),
                "{shown}"
            );
        }
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.saved.links(), links::Mode::Terminal);
        press(&mut app, KeyCode::Esc);
        assert!(app.settings.is_none());
        let mut reopened = open(&dir);
        press(&mut reopened, KeyCode::Char(','));
        assert_eq!(reopened.settings, Some(1));
        press(&mut reopened, KeyCode::Up);
        press(&mut reopened, KeyCode::Enter);
        assert_eq!(reopened.saved.links(), links::Mode::Browser);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_keys_are_the_agents_while_it_has_them_and_ctrl_z_gives_them_back() {
        // ponytail: on GitHub's hosted runners the bytes written to the pty never reach `od`
        // (its screen stays at "pronto"), though they do on a desktop and on self-hosted runners;
        // skipped there until someone finds why.
        if std::env::var_os("GITHUB_ACTIONS").is_some() {
            return;
        }
        let dir = scratch("agent-keys");
        let mut app = open(&dir);
        app.set(Snapshot::default());
        // A program in a terminal of its own, as `claude attach` is: here, one that shows the bytes
        // it gets, Ctrl+C included.
        let mut echo = portable_pty::CommandBuilder::new("sh");
        echo.args(["-c", "stty raw -echo; echo pronto; exec od -An -c -w1"]);
        app.embed = Some(embed::Embed::spawn(echo, "job", "boleto teste", (20, 40)).unwrap());
        let seen = |app: &App| app.embed.as_ref().unwrap().screen().contents();
        let wait = |app: &mut App, text: &str| {
            let start = Instant::now();
            while !seen(app).contains(text) && start.elapsed() < Duration::from_secs(5) {
                app.pump();
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wait(&mut app, "pronto");
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        // q, Esc and Ctrl+C go to the agent: deck neither quits nor closes it.
        assert_eq!(press(&mut app, KeyCode::Char('q')), Next::Draw);
        assert_eq!(press(&mut app, KeyCode::Esc), Next::Draw);
        assert_eq!(app.press(ctrl('c')), Next::Draw);
        wait(&mut app, "003");
        let shown = seen(&app);
        assert!(
            ["q", "033", "003"].iter().all(|byte| shown.contains(byte)),
            "{shown}"
        );
        // Ctrl+Z gives the keys back to deck, Tab to the agent again, and so does a second open.
        app.press(ctrl('z'));
        assert!(!app.embed.as_ref().unwrap().focused);
        press(&mut app, KeyCode::Tab);
        assert!(app.embed.as_ref().unwrap().focused);
        app.press(ctrl(']'));
        assert!(!app.embed.as_ref().unwrap().focused);
        // ? shows every key, and the next key only closes it.
        press(&mut app, KeyCode::Char('?'));
        assert!(app.view().help);
        assert_eq!(press(&mut app, KeyCode::Char('q')), Next::Draw);
        assert!(!app.help);
        // Esc closes the agent first, as the first step back, and only then is deck's.
        assert_eq!(press(&mut app, KeyCode::Esc), Next::Draw);
        assert!(app.embed.is_none());
        assert_eq!(
            app.message.as_deref(),
            Some("boleto teste fechado; a sessão segue rodando")
        );
        assert_eq!(press(&mut app, KeyCode::Esc), Next::Quit);
    }

    fn press(app: &mut App, code: KeyCode) -> Next {
        app.press(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn typing(app: &mut App, text: &str) {
        for ch in text.chars() {
            press(app, KeyCode::Char(ch));
        }
    }

    /// The screen of `app` at a size, in text.
    /// `text` with every run of spaces as one: a key on its cap reads `a arquivar`.
    fn words(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn screen(app: &App, (width, height): (u16, u16)) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui::draw(frame, &app.view())).unwrap();
        cerne::snapshot::text(terminal.backend().buffer())
    }

    /// Two accounts with a session each, the second's waiting for you.
    fn fleet(app: &mut App) {
        let dirs = ["/home/ana/.claude", "/home/ana/.claude-2"].map(PathBuf::from);
        app.accounts = fleet::Account::of(&dirs);
        let mut waiting = scan::Agent::made_up("a1", "agendamento", Activity::Waiting);
        waiting.claude_dir = dirs[1].clone();
        let idle = scan::Agent::made_up("b2", "relatório", Activity::Idle);
        app.set(Snapshot {
            sessions: vec![idle, waiting],
            ..Snapshot::default()
        });
    }

    #[test]
    fn in_the_agents_a_click_chooses_a_session_an_account_and_a_filter() {
        let dir = scratch("agents-mouse");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        let click = |app: &mut App, wanted: &ui::Spot| {
            let mut terminal = Terminal::new(TestBackend::new(140, 36)).unwrap();
            let mut drawn = ui::Drawn::default();
            terminal
                .draw(|frame| drawn = ui::draw_interactive(frame, &app.view()))
                .unwrap();
            let (area, _) = drawn
                .spots
                .iter()
                .find(|(_, spot)| spot == wanted)
                .unwrap_or_else(|| panic!("{wanted:?} not on the screen: {:?}", drawn.spots));
            let at = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: area.x + area.width / 2,
                row: area.y + area.height / 2,
                modifiers: KeyModifiers::NONE,
            };
            app.mouse(at, &drawn)
        };
        let (one, two) = (app.accounts[0].dir.clone(), app.accounts[1].dir.clone());
        // A session's line chooses it.
        let idle = ui::fleet::Pick::Session(one.clone(), "b2".into());
        click(&mut app, &ui::Spot::Pick(idle.clone()));
        assert_eq!(app.picked.as_ref(), Some(&idle));
        // An account's card chooses the account.
        let first = ui::fleet::Pick::Account(one.clone());
        click(&mut app, &ui::Spot::Pick(first.clone()));
        assert_eq!(app.picked.as_ref(), Some(&first));
        // The filters' chips do what they say.
        click(&mut app, &ui::Spot::Action(keys::Action::FilterWaiting));
        assert!(app.agents.waiting);
        click(&mut app, &ui::Spot::Action(keys::Action::FilterWaiting));
        assert!(!app.agents.waiting);
        click(&mut app, &ui::Spot::Account(Some(two.clone())));
        assert_eq!(app.agents.account.as_ref(), Some(&two));
        click(&mut app, &ui::Spot::Account(None));
        assert!(app.agents.account.is_none());
        click(&mut app, &ui::Spot::Action(keys::Action::Search));
        assert!(app.agents.typing);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn p_in_the_agents_opens_every_pr_the_session_worked_on_and_capital_p_lists_them() {
        let dir = scratch("agents-prs");
        let mut app = open(&dir);
        fleet(&mut app);
        let prs: Vec<String> = [1, 2]
            .map(|n| format!("https://github.com/acme/app/pull/{n}"))
            .to_vec();
        app.snap.sessions[0].prs = prs.clone();
        press(&mut app, KeyCode::Char('1'));
        app.picked = Some(ui::fleet::Pick::Session(
            app.accounts[0].dir.clone(),
            "b2".into(),
        ));
        assert_eq!(press(&mut app, KeyCode::Char('p')), Next::Open(prs.clone()));
        // P lists them, with what GitHub says of each as it comes.
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        app.infos = Some(moves::Asked::spawn("test-info", move |link: &String| {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(moves::Info {
                title: format!("Nota {}", &link[link.len() - 1..]),
                state: "OPEN".into(),
                checks: (12, 1, 0),
                review: Some("REVIEW_REQUIRED".into()),
                additions: 326,
                deletions: 146,
                head: "fix/nota".into(),
                base: "main".into(),
                author: "ana".into(),
                failing: vec!["test".into()],
                ..moves::Info::default()
            })
        }));
        assert_eq!(press(&mut app, KeyCode::Char('P')), Next::Draw);
        assert!(screen(&app, (118, 30)).contains("PRs da sessão relatório"));
        let answered = |app: &mut App, asks: usize| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while asked.load(Ordering::SeqCst) < asks || app.infos.as_ref().unwrap().known.len() < 2
            {
                assert!(Instant::now() < deadline, "GitHub never answered");
                std::thread::sleep(Duration::from_millis(10));
                app.pump();
            }
        };
        answered(&mut app, 2);
        // A line a PR, its CI failing said in GitHub's words, and the one chosen whole under them.
        let shown = screen(&app, (118, 30));
        for said in [
            "✗ CI failing",
            "app#2",
            "Nota 2",
            "✓12 ✗1",
            "revisão pendente",
            "@ana",
        ] {
            assert!(shown.contains(said), "{said:?} missing in\n{shown}");
        }
        assert!(
            shown.contains("fix/nota → main · ✗ test falhou · @ana"),
            "{shown}"
        );
        // r asks GitHub again at once, without the 5 minutes between.
        press(&mut app, KeyCode::Char('r'));
        answered(&mut app, 4);
        // A click on a line opens its PR, one out of the modal closes it.
        let click = |app: &mut App, spot: Option<ui::Spot>| {
            let mut terminal = Terminal::new(TestBackend::new(118, 30)).unwrap();
            let mut drawn = ui::Drawn::default();
            terminal
                .draw(|frame| drawn = ui::draw_interactive(frame, &app.view()))
                .unwrap();
            let (column, row) = match spot {
                Some(spot) => {
                    let (area, _) = (drawn.spots.iter())
                        .find(|(_, at)| *at == spot)
                        .unwrap_or_else(|| panic!("{spot:?} not on the screen"));
                    (area.x + area.width / 2, area.y)
                }
                None => (0, 29),
            };
            let at = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            };
            app.mouse(at, &drawn)
        };
        assert_eq!(
            click(&mut app, Some(ui::Spot::PrLine(1))),
            Next::Open(vec![prs[1].clone()])
        );
        click(&mut app, None);
        assert!(app.prs_menu.is_none());
        press(&mut app, KeyCode::Char('P'));
        press(&mut app, KeyCode::Down);
        assert_eq!(
            press(&mut app, KeyCode::Enter),
            Next::Open(vec![prs[1].clone()])
        );
        assert_eq!(press(&mut app, KeyCode::Char('t')), Next::Open(prs));
        press(&mut app, KeyCode::Esc);
        assert!(app.prs_menu.is_none());
        app.picked = Some(ui::fleet::Pick::Session(
            app.accounts[1].dir.clone(),
            "a1".into(),
        ));
        assert_eq!(press(&mut app, KeyCode::Char('p')), Next::Draw);
        assert_eq!(
            app.message.as_deref(),
            Some("nenhum PR conhecido desta sessão")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_r_renames_a_session_on_its_own_line_as_claude_agents_does() {
        let dir = scratch("rename");
        let mut app = open(&dir);
        app.run = |session| Ok(format!("{session:?}"));
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        app.picked = Some(ui::fleet::Pick::Session(
            app.accounts[0].dir.clone(),
            "b2".into(),
        ));
        app.press(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        let draft = app.rename.as_ref().expect("the name being written");
        assert_eq!(
            (draft.old.as_str(), draft.name.text.as_str()),
            ("relatório", "relatório")
        );
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("Renomeando «relatório» · Enter renomeia · Esc cancela"),
            "{shown}"
        );
        // Alt+Backspace takes the word, and what is typed goes where the cursor is, on the
        // session's own line, no box over the list.
        app.press(KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT));
        typing(&mut app, "relatório mensal");
        press(&mut app, KeyCode::Home);
        typing(&mut app, "o ");
        assert_eq!(app.rename.as_ref().unwrap().name.text, "o relatório mensal");
        let shown = screen(&app, (118, 30));
        assert!(
            shown
                .lines()
                .any(|line| line.contains("o relatório mensal")),
            "{shown}"
        );
        assert!(!shown.contains("Nome novo"), "{shown}");
        press(&mut app, KeyCode::Enter);
        assert!(app.rename.is_none());
        assert_eq!(app.message.as_deref(), Some("renomeando «relatório»…"));
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(
            said.starts_with("Rename")
                && said.contains("o relatório mensal")
                && said.contains("b2"),
            "{said}"
        );
        // Space, in the agents, starts a new session.
        press(&mut app, KeyCode::Char(' '));
        assert!(app.agents.draft.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn renaming_the_session_open_beside_the_list_types_only_into_its_prompt() {
        use crate::agents::tests::{PERMISSION, PROMPT, showing, taking, typed_into};
        let dir = scratch("rename-pane");
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        app.picked = Some(ui::fleet::Pick::Session(
            app.accounts[0].dir.clone(),
            "b2".into(),
        ));
        let program = dir.join("claude");
        let typed = dir.join("typed");
        let refused = "não digitei nada em relatório: a tela dela não mostra o prompt vazio";
        let unconfirmed = "digitei em relatório, mas não consegui confirmar: confira a sessão";
        let line = "/rename relatório 2";
        for (screen, then, said, wanted) in [
            (PERMISSION, None, refused, ""),
            (
                PROMPT,
                Some("\x1b[4;1H──── relatório 2 ─\x1b[5;3H"),
                "«relatório» agora se chama «relatório 2»",
                "/rename relatório 2\r",
            ),
            // The pane stays open, but deck does not say it worked without having seen it.
            (PROMPT, Some(""), unconfirmed, "/rename relatório 2\r"),
        ] {
            match then {
                Some(then) => taking(&program, screen, &typed, line, then),
                None => showing(&program, screen, &typed),
            }
            app.picked = Some(ui::fleet::Pick::Session(
                app.accounts[0].dir.clone(),
                "b2".into(),
            ));
            let command = portable_pty::CommandBuilder::new(&program);
            let mut embed = embed::Embed::spawn(command, "b2", "relatório", (30, 100)).unwrap();
            embed.focused = false;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !embed.screen().contents().contains('❯') {
                assert!(std::time::Instant::now() < deadline, "nothing drawn");
                embed.pump();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            app.embed = Some(embed);
            app.press(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
            typing(&mut app, " 2");
            press(&mut app, KeyCode::Enter);
            assert_eq!(app.message.as_deref(), Some(said));
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert_eq!(typed_into(&typed, wanted), wanted);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_number_shows_its_tab_and_deck_opens_in_the_last_one() {
        let dir = scratch("tabs");
        let mut app = open(&dir);
        fleet(&mut app);
        assert_eq!(app.tab, ui::Tab::Fleet, "nothing saved: the agents");
        let shown = screen(&app, (118, 20));
        let top = shown.lines().next().unwrap();
        assert!(top.contains(" 1 agents   2 vitals "), "{shown}");
        assert!(
            shown.contains("conta 1") && shown.contains("agendamento"),
            "{shown}"
        );
        // A number without a tab changes nothing.
        press(&mut app, KeyCode::Char('9'));
        assert_eq!(app.tab, ui::Tab::Fleet);
        // The search is the sessions'.
        app.press(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(app.agents.typing);
        press(&mut app, KeyCode::Esc);
        assert_eq!(open(&dir).tab, ui::Tab::Fleet);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_ttyd_tab_is_off_until_turned_on_and_never_in_the_deck_ttyd_opened() {
        let all = ui::parse_tabs("");
        assert!(!shown(&all, false).contains(&ui::Tab::Ttyd), "off at first");
        let all = ui::parse_tabs("agents\nvitals\nttyd\n");
        assert_eq!(
            shown(&all, false),
            [ui::Tab::Fleet, ui::Tab::Vitals, ui::Tab::Ttyd]
        );
        assert_eq!(shown(&all, true), [ui::Tab::Fleet, ui::Tab::Vitals]);
    }

    #[test]
    fn vitals_is_installed_from_one_commit_the_one_help_and_the_manual_show() {
        assert!(VITALS_INSTALL.ends_with(&["--rev", VITALS_REV]));
        let command = format!("cargo {}", VITALS_INSTALL.join(" "));
        assert!(HELP.contains(&command));
        assert!(include_str!("../docs/manual.md").contains(&command));
    }

    /// Its vitals is a script of sh.
    #[test]
    #[cfg(unix)]
    fn the_vitals_tab_runs_vitals_and_without_it_offers_to_install_it() {
        let dir = scratch("vitals");
        let mut app = open(&dir);
        fleet(&mut app);
        // Without vitals, 2 offers it over the tab shown; any key but y closes the offer.
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.tab, ui::Tab::Fleet);
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("O vitals não está instalado. Instalar?"),
            "{shown}"
        );
        assert!(
            shown.contains("CPU") && shown.contains("Claude 5h"),
            "{shown}"
        );
        assert_eq!(press(&mut app, KeyCode::Char('n')), Next::Draw);
        assert!(!app.offer);
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(press(&mut app, KeyCode::Char('y')), Next::Install);
        // The loop runs cargo install; meanwhile the offer says so.
        let (send, receive) = std::sync::mpsc::channel();
        app.installing = Some(receive);
        assert!(screen(&app, (118, 30)).contains("Instalando com cargo install"));
        // A program that shows the bytes it gets, in place of vitals.
        let vitals = dir.join("vitals");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &vitals,
            "#!/bin/sh\nstty raw -echo; echo vitals de teste; exec od -An -c -w1\n",
        )
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&vitals, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        send.send(Ok(vitals)).unwrap();
        let answer = app.installing.as_ref().unwrap().recv().unwrap();
        app.installed(answer);
        // Installed while the offer waited: its tab shows, with vitals in it, without the keys.
        assert_eq!(app.tab, ui::Tab::Vitals);
        let seen = |app: &App| app.terms[&ui::Tab::Vitals].screen().contents();
        let wait = |app: &mut App, text: &str| {
            let start = Instant::now();
            while !seen(app).contains(text) && start.elapsed() < Duration::from_secs(5) {
                app.pump();
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wait(&mut app, "vitals de teste");
        assert!(screen(&app, (118, 30)).contains("vitals de teste"));
        assert!(!app.terms[&ui::Tab::Vitals].focused);
        // Enter gives it the keys, q included; Ctrl+Z gives them back.
        press(&mut app, KeyCode::Enter);
        assert_eq!(press(&mut app, KeyCode::Char('q')), Next::Draw);
        wait(&mut app, "q");
        assert!(screen(&app, (118, 30)).contains("as teclas vão para o vitals"));
        app.press(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL));
        assert!(!app.terms[&ui::Tab::Vitals].focused);
        // The other tabs show with their numbers, and vitals keeps running behind them.
        press(&mut app, KeyCode::Char('1'));
        assert_eq!(app.tab, ui::Tab::Fleet);
        assert!(app.terms.contains_key(&ui::Tab::Vitals));
        assert_eq!(open(&dir).tab, ui::Tab::Fleet);
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(open(&dir).tab, ui::Tab::Vitals, "saved");
        // An install that fails says why, and changes nothing.
        let mut app = open(&dir);
        (app.tab, app.offer) = (ui::Tab::Fleet, true);
        app.installed(Err("cargo install não instalou o vitals: error: x".into()));
        assert!(!app.offer && app.vitals.is_none() && app.tab == ui::Tab::Fleet);
        assert!(app.message.as_deref().unwrap().contains("error: x"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn enter_in_the_fleet_opens_the_session_or_the_accounts_claude_agents_in_its_own_account() {
        let dir = scratch("fleet-enter");
        let mut app = open(&dir);
        // A program in a terminal of its own that says what deck ran, and in which account.
        app.attach = |provider, args, id, name, dir, _cwd, size| {
            let cli = match provider {
                agy::Provider::Claude => "claude",
                agy::Provider::Agy => "agy",
            };
            let said = format!("{cli} {} em {}", args.join(" "), dir.display());
            #[cfg(windows)]
            let command = {
                let mut cmd = portable_pty::CommandBuilder::new("cmd");
                cmd.args(["/C", &format!("echo {said} & more")]);
                cmd
            };
            #[cfg(not(windows))]
            let command = {
                let mut cmd = portable_pty::CommandBuilder::new("sh");
                cmd.args(["-c", &format!("echo {said}; exec cat")]);
                cmd
            };
            embed::Embed::spawn(command, id, name, size)
        };
        let wait = |app: &mut App, text: &str| {
            let start = Instant::now();
            let seen = |app: &App| app.embed.as_ref().map(|embed| embed.screen().contents());
            while !seen(app).is_some_and(|seen| seen.contains(text))
                && start.elapsed() < Duration::from_secs(5)
            {
                app.pump();
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(seen(app).unwrap_or_default().contains(text), "{text}");
        };
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        // The session that waits for you is chosen first, and Enter opens it in its account.
        let second = PathBuf::from("/home/ana/.claude-2");
        assert_eq!(app.picked, Some(Pick::Session(second.clone(), "a1".into())));
        press(&mut app, KeyCode::Enter);
        wait(&mut app, "claude attach a1 em /home/ana/.claude-2");
        // Back to deck, up to its account: Enter opens its claude agents, and Ctrl+P says so;
        // going to another tab is deck's, in Ctrl+D.
        app.press(ctrl('z'));
        press(&mut app, KeyCode::Up);
        assert_eq!(app.picked, Some(Pick::Account(second)));
        let labels = |deck| -> Vec<String> {
            let list = app.command_list(deck).into_iter();
            list.map(|run| run.label).collect()
        };
        let (tab, deck) = (labels(false), labels(true));
        assert!(
            tab.contains(&"Abrir o claude agents da conta 2".to_string()),
            "{tab:?}"
        );
        assert!(
            !tab.contains(&"Ir para a aba vitals".to_string()),
            "{tab:?}"
        );
        assert!(
            deck.contains(&"Ir para a aba vitals".to_string()),
            "{deck:?}"
        );
        assert!(
            !deck.contains(&"Criar uma sessão nova".to_string()),
            "{deck:?}"
        );
        press(&mut app, KeyCode::Enter);
        wait(&mut app, "claude agents em /home/ana/.claude-2");
        assert_eq!(app.embed.as_ref().unwrap().name, "claude agents · conta 2");
        // Esc closes it, and then leaves deck: the fleet is as far back as it goes.
        app.press(ctrl('z'));
        assert_eq!(press(&mut app, KeyCode::Esc), Next::Draw);
        assert!(app.embed.is_none());
        assert_eq!(press(&mut app, KeyCode::Esc), Next::Quit);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The sessions of `fleet`, as a new reading of the disk.
    fn read_again(app: &mut App, sessions: Vec<scan::Agent>) {
        app.set(Snapshot {
            sessions,
            ..Snapshot::default()
        });
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn a_new_session_starts_where_there_is_most_room_with_the_model_and_folder_chosen() {
        let dir = scratch("new-session");
        let mut app = open(&dir);
        app.run = |session| Ok(format!("{session:?}"));
        fleet(&mut app);
        for (account, used) in app.accounts.iter_mut().zip([90.0, 20.0]) {
            let window = fleet::Window {
                used,
                resets_at: None,
            };
            account.usage = Some(fleet::Usage {
                session: Some(window),
                week: None,
                as_of: 0,
            });
        }
        press(&mut app, KeyCode::Char('1'));
        app.act(keys::Action::New);
        assert!(app.agents.draft.is_some());
        // Nothing written: nothing starts.
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.message.as_deref(),
            Some("escreva o que a sessão vai fazer")
        );
        // Every key writes, q too.
        typing(&mut app, "Faz o filtro q");
        // The folder first, a select: Space opens its list over the box, what is typed narrows
        // it, and Enter keeps the one lit.
        let folders = ["billing", "portal", "agents"]
            .map(|name| PathBuf::from(format!("/home/ana/code/{name}")));
        app.agents.draft.as_mut().unwrap().folders = folders.to_vec();
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Char(' '));
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("digite para filtrar")
                && shown.contains("3 de 3")
                && shown.contains("/home/ana/code/agents"),
            "{shown}"
        );
        typing(&mut app, "port");
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("/ port█")
                && shown.contains("1 de 3")
                && !shown.contains("/home/ana/code/agents"),
            "{shown}"
        );
        press(&mut app, KeyCode::Enter);
        let draft = app.agents.draft.as_ref().unwrap();
        assert_eq!(
            (draft.folder, draft.field, draft.open.is_none()),
            (1, ui::fleet::Draft::FOLDER, true)
        );
        // Tab goes on to the account, the model and the effort, and → changes them: auto, 1, 2.
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Right);
        assert_eq!(
            app.agents.draft.as_ref().unwrap().prompt.text,
            "Faz o filtro q"
        );
        press(&mut app, KeyCode::Enter);
        // The box stays, saying it starts, until Claude Code answers; Enter again waits.
        assert!(app.agents.draft.as_ref().unwrap().starting);
        assert!(screen(&app, (118, 30)).contains("começando a sessão na conta 2…"));
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.message.as_deref(),
            Some("aguarde: uma sessão está começando")
        );
        let answer = app.starting.as_ref().unwrap().recv().unwrap();
        let said = answer.clone().unwrap();
        app.started(answer);
        assert!(app.agents.draft.is_none() && app.starting.is_none());
        assert!(said.starts_with("New"), "{said}");
        for part in [
            "/home/ana/.claude-2",
            "\"/home/ana/code/portal\"",
            "\"sonnet\"",
            "Some(\"low\")",
            "\"Faz o filtro q\"",
        ] {
            assert!(said.contains(part), "{part} in {said}");
        }
        // The next one starts with the model, the effort and the account of this one, also in a
        // deck opened again.
        app.act(keys::Action::New);
        let draft = app.agents.draft.as_ref().unwrap();
        assert_eq!((draft.model, draft.effort, draft.account), (1, 1, Some(1)));
        assert_eq!(app.saved.choice(), (1, 1));
        assert_eq!(app.saved.account().as_deref(), Some("2"));
        // Esc lets a new session go, without starting it.
        typing(&mut app, "outra");
        press(&mut app, KeyCode::Esc);
        assert!(app.agents.draft.is_none() && app.starting.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_session_from_a_group_or_a_section_line_starts_in_its_sessions_folder() {
        let dir = scratch("new-from-group");
        let mut app = open(&dir);
        fleet(&mut app);
        let (billing, portal) = (dir.join("billing"), dir.join("portal"));
        for folder in [&billing, &portal] {
            std::fs::create_dir_all(folder).unwrap();
        }
        // The first session open is billing's; the group's and the section's is portal's.
        let mut sessions = app.snap.sessions.clone();
        sessions[0].cwd = billing.clone();
        sessions[1].cwd = portal.clone();
        read_again(&mut app, sessions);
        press(&mut app, KeyCode::Char('1'));
        app.agents.groups.push(("Agenda".into(), vec!["a1".into()]));
        app.picked = Some(Pick::Group(true, 0));
        app.act(keys::Action::New);
        let first = app.agents.draft.as_ref().unwrap().folders.first().cloned();
        assert_eq!(first, Some(portal.clone()), "the group's folder");
        press(&mut app, KeyCode::Esc);
        app.agents.groups.clear();
        app.agents
            .sections
            .push(("Telas".into(), vec!["a1".into()]));
        app.picked = Some(Pick::Group(false, 0));
        app.act(keys::Action::New);
        let first = app.agents.draft.as_ref().unwrap().folders.first().cloned();
        assert_eq!(first, Some(portal), "the section's folder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_session_claude_code_refuses_keeps_what_was_written_and_says_why() {
        let dir = scratch("new-refused");
        let mut app = open(&dir);
        app.run = |_| Err("o Claude Code não confia nesta pasta ainda".into());
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        app.act(keys::Action::New);
        typing(&mut app, "Faz o filtro");
        app.agents.draft.as_mut().unwrap().account = Some(0);
        press(&mut app, KeyCode::Enter);
        let answer = app.starting.as_ref().unwrap().recv().unwrap();
        app.started(answer);
        let draft = app.agents.draft.as_ref().unwrap();
        assert_eq!(
            (draft.prompt.text.as_str(), draft.starting),
            ("Faz o filtro", false)
        );
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("│ > Faz o filtro") && shown.contains("não confia nesta pasta"),
            "{shown}"
        );
        // Enter sends it again.
        press(&mut app, KeyCode::Enter);
        assert!(app.starting.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alt_enter_breaks_a_new_sessions_line_and_enter_starts_it_whole() {
        let dir = scratch("new-lines");
        let mut app = open(&dir);
        app.run = |session| Ok(format!("{session:?}"));
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        app.act(keys::Action::New);
        typing(&mut app, "linha 1");
        app.press(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
        typing(&mut app, "linha 2");
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("│ > linha 1") && shown.contains("│   linha 2"),
            "{shown}"
        );
        // ↑ goes to the line over it, and what is typed goes there.
        press(&mut app, KeyCode::Up);
        typing(&mut app, "!");
        assert_eq!(
            app.agents.draft.as_ref().unwrap().prompt.text,
            "linha 1!\nlinha 2"
        );
        app.agents.draft.as_mut().unwrap().account = Some(0);
        press(&mut app, KeyCode::Enter);
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(said.contains("linha 1!\\nlinha 2"), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_s_puts_a_new_session_away_and_the_box_opens_with_it_again() {
        let dir = scratch("new-kept");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        app.act(keys::Action::New);
        typing(&mut app, "linha 1");
        app.press(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
        typing(&mut app, "linha 2");
        app.agents.draft.as_mut().unwrap().account = Some(0);
        app.press(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(app.agents.draft.is_none() && app.starting.is_none());
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("pedido guardado") && !shown.contains("│ > linha 1"),
            "{shown}"
        );
        // It comes back as it was, the account chosen too; Esc lets it go for good.
        app.act(keys::Action::New);
        let draft = app.agents.draft.as_ref().unwrap();
        assert_eq!(
            (draft.prompt.text.as_str(), draft.account),
            ("linha 1\nlinha 2", Some(0))
        );
        press(&mut app, KeyCode::Esc);
        app.act(keys::Action::New);
        assert_eq!(app.agents.draft.as_ref().unwrap().prompt.text, "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn g_puts_every_accounts_sessions_together_and_deck_keeps_it() {
        let dir = scratch("together");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        press(&mut app, KeyCode::Char('g'));
        assert!(app.agents.together);
        // Without the accounts' lines, only sessions to choose.
        let picks = ui::fleet::picks(&app.accounts, &app.snap.sessions, &app.agents, app.snap.now);
        assert!(
            picks.iter().all(|pick| matches!(pick, Pick::Session(..))),
            "{picks:?}"
        );
        assert!(open(&dir).agents.together, "kept");
        press(&mut app, KeyCode::Char('g'));
        assert!(!app.agents.together);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn h_goes_through_today_this_week_and_any_time_and_deck_keeps_it() {
        let dir = scratch("recent");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        press(&mut app, KeyCode::Char('h'));
        assert_eq!(app.agents.recent, ui::fleet::Recent::Day);
        press(&mut app, KeyCode::Char('h'));
        assert_eq!(app.agents.recent, ui::fleet::Recent::Week);
        assert_eq!(open(&dir).agents.recent, ui::fleet::Recent::Week, "kept");
        press(&mut app, KeyCode::Char('h'));
        assert_eq!(app.agents.recent, ui::fleet::Recent::All);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn l_puts_the_accounts_limits_in_cards_on_their_lines_or_nowhere_and_deck_keeps_it() {
        let dir = scratch("limits");
        let mut app = open(&dir);
        fleet(&mut app);
        for account in app.accounts.iter_mut() {
            account.usage = Some(fleet::Usage {
                session: Some(fleet::Window {
                    used: 42.0,
                    resets_at: None,
                }),
                week: None,
                as_of: 0,
            });
        }
        press(&mut app, KeyCode::Char('1'));
        // The minimal deck, where the cards fit side by side.
        let size = (118, 30);
        // Cards over the list, as deck comes.
        let shown = screen(&app, size);
        assert!(shown.contains("╭ conta 1"), "{shown}");
        // On each account's line.
        press(&mut app, KeyCode::Char('l'));
        let shown = screen(&app, size);
        let line = shown
            .lines()
            .find(|line| line.contains(" 1  /home/ana/.claude"))
            .unwrap_or_else(|| panic!("{shown}"));
        assert!(
            !shown.contains("╭ conta 1") && line.contains("42%"),
            "{shown}"
        );
        // Nowhere.
        press(&mut app, KeyCode::Char('l'));
        let shown = screen(&app, size);
        assert!(
            !shown.contains("╭ conta 1") && !shown.contains("42%"),
            "{shown}"
        );
        assert_eq!(app.agents.limits, ui::fleet::Limits::Hidden);
        assert_eq!(open(&dir).agents.limits, ui::fleet::Limits::Hidden, "kept");
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.agents.limits, ui::fleet::Limits::Cards);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_agent_that_leaves_the_agents_hands_the_selection_to_the_line_after_it() {
        let dir = scratch("agents-left");
        let mut app = open(&dir);
        fleet(&mut app);
        let mut sessions = app.snap.sessions.clone();
        sessions.insert(1, scan::Agent::made_up("c3", "terceira", Activity::Idle));
        read_again(&mut app, sessions.clone());
        press(&mut app, KeyCode::Char('1'));
        let (first, second) = (app.accounts[0].dir.clone(), app.accounts[1].dir.clone());
        app.picked = Some(Pick::Session(first.clone(), "b2".into()));
        // b2 killed: c3, the line under it, and not a1, the one waiting for you.
        sessions.remove(0);
        read_again(&mut app, sessions.clone());
        assert_eq!(app.picked, Some(Pick::Session(first.clone(), "c3".into())));
        // The last line killed: the one above it.
        app.picked = Some(Pick::Session(second, "a1".into()));
        sessions.pop();
        read_again(&mut app, sessions);
        assert_eq!(app.picked, Some(Pick::Session(first, "c3".into())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shift_and_an_arrow_move_a_session_inside_its_repository_and_deck_keeps_the_order() {
        let dir = scratch("order");
        let mut app = open(&dir);
        fleet(&mut app);
        let mut sessions = app.snap.sessions.clone();
        sessions.insert(1, scan::Agent::made_up("c3", "terceira", Activity::Idle));
        read_again(&mut app, sessions.clone());
        press(&mut app, KeyCode::Char('1'));
        let first = PathBuf::from("/home/ana/.claude");
        app.picked = Some(Pick::Session(first.clone(), "b2".into()));
        let shift = |code| KeyEvent::new(code, KeyModifiers::SHIFT);
        let order = |app: &App| -> Vec<String> {
            ui::fleet::picks(&app.accounts, &app.snap.sessions, &app.agents, app.snap.now)
                .into_iter()
                .filter_map(|pick| match pick {
                    Pick::Session(_, id) => Some(id),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(order(&app), ["b2", "c3", "a1"]);
        // One that starts waiting for you stays where it was: only you move them.
        let mut asking = sessions.clone();
        asking[1].activity = Activity::Waiting;
        read_again(&mut app, asking);
        assert_eq!(order(&app), ["b2", "c3", "a1"]);
        app.press(shift(KeyCode::Down));
        assert_eq!(order(&app), ["c3", "b2", "a1"]);
        // At the end of its repository it stops: never into another account.
        app.press(shift(KeyCode::Down));
        assert_eq!(order(&app), ["c3", "b2", "a1"]);
        assert_eq!(app.saved.order(), ["c3", "b2"]);
        let mut again = open(&dir);
        fleet(&mut again);
        read_again(&mut again, sessions.clone());
        assert_eq!(order(&again), ["c3", "b2", "a1"], "the order, kept");
        // A new session goes last, after the ones you ordered.
        let mut new = scan::Agent::made_up("d4", "nova", Activity::Waiting);
        new.started = 10;
        sessions.insert(0, new);
        read_again(&mut again, sessions);
        assert_eq!(order(&again), ["c3", "b2", "d4", "a1"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hidden_leme_session_rings_no_bell_and_l_shows_it_from_then_on() {
        let dir = scratch("leme");
        let mut app = open(&dir);
        fleet(&mut app);
        assert!(app.agents.hide_leme, "hidden as deck comes");
        let mut sessions = app.snap.sessions.clone();
        sessions.push(scan::Agent::made_up(
            "1e",
            "leme · Conferir a nota",
            Activity::Working,
        ));
        read_again(&mut app, sessions.clone());
        sessions.last_mut().unwrap().activity = Activity::Waiting;
        read_again(&mut app, sessions.clone());
        assert!(app.notices.is_empty() && !app.bell);
        // Shown: it was waiting already, so nothing rings for it, and it stays shown when deck
        // opens again.
        press(&mut app, KeyCode::Char('1'));
        press(&mut app, KeyCode::Char('L'));
        assert!(!app.agents.hide_leme);
        read_again(&mut app, sessions.clone());
        assert!(app.notices.is_empty() && !app.bell);
        assert!(!open(&dir).agents.hide_leme);
        // Shown, it rings as any other; hidden again, its notice goes.
        sessions.last_mut().unwrap().activity = Activity::Working;
        read_again(&mut app, sessions.clone());
        sessions.last_mut().unwrap().activity = Activity::Waiting;
        read_again(&mut app, sessions);
        assert!(app.bell && app.notices.len() == 1);
        press(&mut app, KeyCode::Char('L'));
        assert!(app.notices.is_empty());
        assert!(open(&dir).agents.hide_leme);
        // Nor does a review of a PR only hidden ones worked on; with one of yours on it, it does.
        let link = "https://github.com/acme/portal/pull/7".to_string();
        let info = moves::Info {
            state: "OPEN".into(),
            review: Some("CHANGES_REQUESTED".into()),
            to_answer: vec!["bruno-dev".into()],
            ..moves::Info::default()
        };
        app.snap.prs.insert(link.clone(), "REVIEWED".into());
        app.snap.sessions.last_mut().unwrap().prs = vec![link.clone()];
        app.bell = false;
        app.notice_reviewed(vec![(link.clone(), info.clone())]);
        assert!(app.notices.is_empty() && !app.bell);
        app.snap.sessions[0].prs = vec![link.clone()];
        app.notice_reviewed(vec![(link, info)]);
        assert!(app.bell && app.notices.len() == 1);
        // It goes if the one of yours leaves.
        app.snap.sessions[0].prs.clear();
        app.notice_reviewed(Vec::new());
        assert!(app.notices.is_empty());
        // With no leme session, L has nothing to turn.
        app.snap.sessions.pop();
        press(&mut app, KeyCode::Char('L'));
        assert!(app.agents.hide_leme && app.message.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_that_starts_waiting_shows_in_a_corner_until_esc_or_answered_and_ctrl_o_opens_it() {
        let dir = scratch("notice");
        let mut app = open(&dir);
        app.attach = |_, _, id, name, _, _, size| {
            #[cfg(windows)]
            let command = {
                let mut cmd = portable_pty::CommandBuilder::new("cmd");
                cmd.args(["/C", "more"]);
                cmd
            };
            #[cfg(not(windows))]
            let command = {
                let mut cmd = portable_pty::CommandBuilder::new("sh");
                cmd.args(["-c", "exec cat"]);
                cmd
            };
            embed::Embed::spawn(command, id, name, size)
        };
        fleet(&mut app);
        assert!(
            app.notices.is_empty() && !app.bell,
            "deck opening shows none"
        );
        let mut sessions = app.snap.sessions.clone();
        sessions[0].activity = Activity::Waiting;
        sessions[0].needs = Some("Posso apagar?".into());
        read_again(&mut app, sessions.clone());
        assert!(matches!(&app.notices[..], [Notice::Waiting { id, .. }] if id == "b2"));
        assert!(app.bell);
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("◆ espera você") && shown.contains("Posso apagar?"),
            "{shown}"
        );
        // Another starts waiting: the newest shows, the other one behind it, and none goes with
        // the time. The newest answered, it goes, and the one before shows again.
        let mut two = sessions.clone();
        let mut new = scan::Agent::made_up("c3", "nova", Activity::Waiting);
        new.needs = Some("Rodo a migration?".into());
        two.push(new);
        read_again(&mut app, two);
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("Rodo a migration?") && shown.contains("Esc dispensa · mais 1 aviso"),
            "{shown}"
        );
        read_again(&mut app, sessions.clone());
        assert!(matches!(&app.notices[..], [Notice::Waiting { id, .. }] if id == "b2"));
        // Esc lets it go, and only it: deck stays.
        assert_eq!(press(&mut app, KeyCode::Esc), Next::Draw);
        assert!(app.notices.is_empty());
        // Again, and Ctrl+O opens it in the agents tab.
        let mut idle = sessions.clone();
        (idle[0].activity, idle[0].needs) = (Activity::Idle, None);
        read_again(&mut app, idle);
        read_again(&mut app, sessions);
        assert!(!app.notices.is_empty());
        app.press(ctrl('o'));
        assert_eq!(app.tab, ui::Tab::Fleet);
        assert_eq!(
            app.picked,
            Some(Pick::Session("/home/ana/.claude".into(), "b2".into()))
        );
        assert_eq!(app.embed.as_ref().unwrap().id, "b2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pull_request_reviewed_shows_in_yellow_until_it_is_no_longer_and_ctrl_o_opens_it() {
        let dir = scratch("reviewed");
        let mut app = open(&dir);
        let link = "https://github.com/acme/portal/pull/4186".to_string();
        let info = moves::Info {
            title: "Paginação na lista de faturas do BI".into(),
            state: "OPEN".into(),
            review: Some("CHANGES_REQUESTED".into()),
            to_answer: vec!["bruno-dev".into()],
            ..moves::Info::default()
        };
        app.snap.prs.insert(link.clone(), "REVIEWED".into());
        app.notice_reviewed(vec![(link.clone(), info.clone())]);
        assert!(app.bell);
        let shown = screen(&app, (118, 30));
        assert!(
            shown.contains("↩ revisão no PR")
                && shown.contains("Paginação na lista de faturas do BI · portal#4186")
                && shown.contains("mudanças pedidas por bruno-dev"),
            "{shown}"
        );
        // Ctrl+O opens it in the browser, and it goes.
        assert_eq!(app.press(ctrl('o')), Next::Open(vec![link.clone()]));
        assert!(app.notices.is_empty());
        // Again, and asked to review again before you looked: it goes by itself.
        app.notice_reviewed(vec![(link.clone(), info)]);
        app.snap.prs.insert(link, "OPEN".into());
        app.notice_reviewed(Vec::new());
        assert!(app.notices.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn r_schedules_a_session_stopped_at_its_limit_and_continues_it_once_the_limit_turned() {
        let dir = scratch("resume");
        let mut app = open(&dir);
        app.run = |session| Ok(format!("{session:?}"));
        fleet(&mut app);
        let mut sessions = app.snap.sessions.clone();
        sessions[1].limited = Some(scan::now() + 3600);
        read_again(&mut app, sessions.clone());
        press(&mut app, KeyCode::Char('1'));
        app.picked = Some(Pick::Session("/home/ana/.claude-2".into(), "a1".into()));
        app.act(keys::Action::Resume);
        assert_eq!(app.agents.resumes.len(), 1);
        assert!(
            app.message.as_deref().unwrap().contains("retoma às"),
            "{:?}",
            app.message
        );
        app.act(keys::Action::Resume);
        assert!(app.agents.resumes.is_empty(), "R again lets it go");
        // Scheduled, and the limit turned a minute ago: the session itself continues.
        app.act(keys::Action::Resume);
        app.agents.resumes[0].1 = scan::now() - 120;
        app.due();
        assert!(app.agents.resumes.is_empty());
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(
            said.starts_with("Continue") && said.contains("id: \"a1\""),
            "{said}"
        );
        // Scheduled, and since then it went on, or asks you something: nothing is typed.
        sessions[1].limited = Some(scan::now() + 3600);
        read_again(&mut app, sessions.clone());
        app.act(keys::Action::Resume);
        app.agents.resumes[0].1 = scan::now() - 120;
        sessions[1].limited = None;
        read_again(&mut app, sessions.clone());
        app.due();
        assert!(app.agents.resumes.is_empty() && app.starting.is_none());
        let said = app.message.clone().unwrap();
        assert!(
            said.ends_with("não está mais parada no limite: não retomei"),
            "{said}"
        );
        // Or it left the list.
        app.agents.resumes.push(("gone".into(), scan::now() - 120));
        app.due();
        assert!(app.starting.is_none());
        assert_eq!(
            app.message.as_deref(),
            Some("gone saiu da lista: não retomei")
        );
        // The limit already turned: R continues it now.
        sessions[1].limited = Some(scan::now() - 10);
        read_again(&mut app, sessions.clone());
        app.act(keys::Action::Resume);
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(said.starts_with("Continue"), "{said}");
        // Stopped, not at a limit: it comes back with respawn; working, R says why not.
        sessions[0].activity = Activity::Gone;
        read_again(&mut app, sessions);
        app.picked = Some(Pick::Session("/home/ana/.claude".into(), "b2".into()));
        app.act(keys::Action::Resume);
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(said.starts_with("Respawn"), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m_puts_a_session_in_a_group_over_the_accounts_a_new_one_or_yours_and_takes_it_out() {
        let dir = scratch("agents-groups");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        let dirs: Vec<PathBuf> = app.accounts.iter().map(|a| a.dir.clone()).collect();
        let session = |id: &str, n: usize| Pick::Session(dirs[n].clone(), id.into());
        let account = |n: usize| Pick::Account(dirs[n].clone());
        let picks = |app: &App| {
            ui::fleet::picks(&app.accounts, &app.snap.sessions, &app.agents, app.snap.now)
        };
        let group = |app: &App| app.agents.groups.clone();
        // An account's line has nothing to group.
        app.picked = Some(account(0));
        press(&mut app, KeyCode::Char('m'));
        assert!(app.agents.grouping.is_none());
        assert_eq!(
            app.message.as_deref(),
            Some("agrupar vale numa sessão: escolha a linha dela")
        );
        // The one of account 2 in a new group, by the name typed: the group goes over the
        // accounts, and the selection with the session.
        app.picked = Some(session("a1", 1));
        press(&mut app, KeyCode::Char('m'));
        typing(&mut app, "Release 4.2");
        assert!(screen(&app, (100, 30)).contains("novo grupo «Release 4.2»"));
        press(&mut app, KeyCode::Enter);
        assert!(app.agents.grouping.is_none());
        assert_eq!(group(&app), [("Release 4.2".into(), vec!["a1".into()])]);
        assert_eq!(
            picks(&app),
            [
                Pick::Group(true, 0),
                session("a1", 1),
                account(0),
                session("b2", 0),
                account(1)
            ]
        );
        assert_eq!(app.picked, Some(session("a1", 1)));
        assert_eq!(open(&dir).agents.groups, group(&app), "kept");
        // The one of account 1 in the same group, by part of its name; the group says each one's
        // account.
        app.picked = Some(session("b2", 0));
        press(&mut app, KeyCode::Char('m'));
        typing(&mut app, "rel");
        press(&mut app, KeyCode::Enter);
        assert_eq!(group(&app)[0].1, ["a1", "b2"]);
        assert_eq!(
            app.message.as_deref(),
            Some("«relatório» no grupo «Release 4.2»")
        );
        let shown = screen(&app, (100, 30));
        assert!(shown.contains("▾ Release 4.2"), "{shown}");
        // Shift+↑↓ moves a session inside its group.
        let before = picks(&app)[1..].to_vec();
        let moved = if before[0] == session("b2", 0) {
            KeyCode::Down
        } else {
            KeyCode::Up
        };
        app.press(KeyEvent::new(moved, KeyModifiers::SHIFT));
        assert_eq!(picks(&app)[1..3], [before[1].clone(), before[0].clone()]);
        // Esc lets what was typed go, then closes the list with no change.
        press(&mut app, KeyCode::Char('m'));
        typing(&mut app, "x");
        press(&mut app, KeyCode::Esc);
        assert_eq!(
            app.agents
                .grouping
                .as_ref()
                .map(|(_, open)| open.typed.as_str()),
            Some("")
        );
        press(&mut app, KeyCode::Esc);
        assert!(app.agents.grouping.is_none());
        assert_eq!(group(&app)[0].1, ["a1", "b2"]);
        // No group: back to its account; and the last one out takes the group with it.
        press(&mut app, KeyCode::Char('m'));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert_eq!(group(&app)[0].1, ["a1"]);
        assert_eq!(app.message.as_deref(), Some("«relatório» fora dos grupos"));
        app.picked = Some(session("a1", 1));
        press(&mut app, KeyCode::Char('m'));
        typing(&mut app, "sem");
        press(&mut app, KeyCode::Enter);
        assert!(group(&app).is_empty());
        assert_eq!(
            picks(&app),
            [account(0), session("b2", 0), account(1), session("a1", 1)]
        );
        assert!(open(&dir).agents.groups.is_empty(), "kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_arrows_put_a_repository_s_sessions_in_sections_that_take_a_name_and_become_groups() {
        let dir = scratch("agents-sections");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        let account = app.accounts[0].dir.clone();
        let sessions: Vec<scan::Agent> = (1..=4)
            .map(|n| {
                let mut session =
                    scan::Agent::made_up(&format!("s{n}"), &format!("sessão {n}"), Activity::Idle);
                session.claude_dir = account.clone();
                session.cwd = PathBuf::from("/home/ana/code/portal");
                session.started = 1000 + n;
                session
            })
            .collect();
        read_again(&mut app, sessions);
        let ids = |app: &App| -> Vec<String> {
            ui::fleet::picks(&app.accounts, &app.snap.sessions, &app.agents, app.snap.now)
                .into_iter()
                .filter_map(|pick| match pick {
                    Pick::Session(_, id) => Some(id),
                    _ => None,
                })
                .collect()
        };
        let sections = |app: &App| -> Vec<(String, Vec<String>)> {
            let mut kept = app.agents.sections.clone();
            for (_, ids) in &mut kept {
                ids.sort();
            }
            kept
        };
        let pick = |app: &mut App, id: &str| {
            app.picked = Some(Pick::Session(account.clone(), id.into()));
        };
        let key = |app: &mut App, code, modifiers| app.press(KeyEvent::new(code, modifiers));
        let (shift, ctrl) = (KeyModifiers::SHIFT, KeyModifiers::CONTROL);
        assert_eq!(ids(&app), ["s1", "s2", "s3", "s4"]);
        // With no section beside it, Shift+→ starts one where the session is, and asks its name.
        pick(&mut app, "s2");
        key(&mut app, KeyCode::Right, shift);
        assert!(app.agents.naming.is_some());
        typing(&mut app, "Agenda");
        assert!(screen(&app, (100, 30)).contains("▾ Agenda"));
        press(&mut app, KeyCode::Enter);
        assert_eq!(sections(&app), [("Agenda".into(), vec!["s2".into()])]);
        assert_eq!(ids(&app), ["s1", "s2", "s3", "s4"], "in its place");
        // Ctrl+→ too: the one under it joins it, and the one over it as well.
        pick(&mut app, "s3");
        key(&mut app, KeyCode::Right, ctrl);
        pick(&mut app, "s1");
        key(&mut app, KeyCode::Right, shift);
        assert_eq!(
            sections(&app),
            [("Agenda".into(), vec!["s1".into(), "s2".into(), "s3".into()])]
        );
        assert_eq!(ids(&app), ["s1", "s2", "s3", "s4"]);
        assert!(
            app.agents.naming.is_none(),
            "a section's name is asked once"
        );
        // Shift+↑↓ inside the section, and a section moves as one around a session alone.
        key(&mut app, KeyCode::Down, shift);
        assert_eq!(ids(&app), ["s2", "s1", "s3", "s4"]);
        pick(&mut app, "s4");
        key(&mut app, KeyCode::Up, shift);
        assert_eq!(ids(&app), ["s4", "s2", "s1", "s3"]);
        // Shift+← takes it out: the last one after the section, the first before it.
        pick(&mut app, "s3");
        key(&mut app, KeyCode::Left, shift);
        pick(&mut app, "s2");
        key(&mut app, KeyCode::Left, ctrl);
        assert_eq!(ids(&app), ["s4", "s2", "s1", "s3"]);
        assert_eq!(sections(&app), [("Agenda".into(), vec!["s1".into()])]);
        // n starts a section beside another, and Esc keeps the name it comes with.
        press(&mut app, KeyCode::Char('n'));
        press(&mut app, KeyCode::Esc);
        assert_eq!(
            app.agents.sections[1],
            ("nova seção".into(), vec!["s2".into()])
        );
        // The section's line takes the selection: Ctrl+R names it, there.
        app.step(-1);
        assert_eq!(app.picked, Some(Pick::Group(false, 1)));
        key(&mut app, KeyCode::Char('r'), ctrl);
        for _ in 0.."nova seção".chars().count() {
            press(&mut app, KeyCode::Backspace);
        }
        typing(&mut app, "Revisões");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.agents.sections[1].0, "Revisões");
        // Enter folds it: its sessions out of the list, and the line says how many; again, open.
        press(&mut app, KeyCode::Enter);
        assert_eq!(ids(&app), ["s4", "s1", "s3"]);
        assert!(words(&screen(&app, (100, 30))).contains("▸ Revisões 1 sessão"));
        assert_eq!(open(&dir).agents.closed, ["s2"], "kept");
        press(&mut app, KeyCode::Enter);
        assert_eq!(ids(&app), ["s4", "s2", "s1", "s3"]);
        assert!(app.agents.closed.is_empty());
        // Ctrl+↑ makes a section a group, over the accounts, and Ctrl+↓ brings it back.
        pick(&mut app, "s1");
        key(&mut app, KeyCode::Up, ctrl);
        assert_eq!(app.agents.groups, [("Agenda".into(), vec!["s1".into()])]);
        assert_eq!(ids(&app)[0], "s1", "over the accounts");
        key(&mut app, KeyCode::Down, ctrl);
        assert!(app.agents.groups.is_empty());
        assert_eq!(ids(&app), ["s4", "s2", "s1", "s3"]);
        let kept = open(&dir);
        assert_eq!(kept.agents.sections, app.agents.sections, "kept");
        assert_eq!(
            kept.agents.sections,
            [
                ("Revisões".to_string(), vec!["s2".to_string()]),
                ("Agenda".into(), vec!["s1".into()])
            ]
        );
        // The last one out takes its section with it.
        key(&mut app, KeyCode::Left, shift);
        assert_eq!(sections(&app), [("Revisões".into(), vec!["s2".into()])]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shift_and_the_arrows_move_a_whole_section_in_its_repository_and_a_group_among_the_groups() {
        let dir = scratch("agents-move-sections");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        let account = app.accounts[0].dir.clone();
        let sessions: Vec<scan::Agent> = (1..=6)
            .map(|n| {
                let mut session =
                    scan::Agent::made_up(&format!("s{n}"), &format!("sessão {n}"), Activity::Idle);
                session.claude_dir = account.clone();
                session.cwd = PathBuf::from("/home/ana/code/portal");
                session.started = 1000 + n;
                session
            })
            .collect();
        read_again(&mut app, sessions);
        let lines = |app: &App| -> Vec<String> {
            (app.shown_picks().into_iter())
                .filter_map(|pick| match pick {
                    Pick::Session(_, id) => Some(id),
                    Pick::Group(true, at) => Some(format!("[{}]", app.agents.groups[at].0)),
                    Pick::Group(false, at) => Some(format!("<{}>", app.agents.sections[at].0)),
                    Pick::Account(_) => None,
                })
                .collect()
        };
        let shift = |app: &mut App, code| app.press(KeyEvent::new(code, KeyModifiers::SHIFT));
        // s2 and s3 in a section, its line chosen.
        app.agents.sections = vec![("A".into(), vec!["s2".into(), "s3".into()])];
        app.picked = Some(Pick::Group(false, 0));
        assert_eq!(lines(&app), ["s1", "<A>", "s2", "s3", "s4", "s5", "s6"]);
        // The whole section goes over the session above it, and under the one below, twice.
        shift(&mut app, KeyCode::Up);
        assert_eq!(lines(&app), ["<A>", "s2", "s3", "s1", "s4", "s5", "s6"]);
        shift(&mut app, KeyCode::Up);
        assert_eq!(lines(&app)[0], "<A>", "at the top it stays");
        for _ in 0..2 {
            shift(&mut app, KeyCode::Down);
        }
        assert_eq!(lines(&app), ["s1", "s4", "<A>", "s2", "s3", "s5", "s6"]);
        assert_eq!(
            app.picked,
            Some(Pick::Group(false, 0)),
            "the selection goes with it"
        );
        assert_eq!(open(&dir).agents.order[..5], ["s1", "s4", "s2", "s3", "s5"]);
        // Folded, it moves as its line, and a session goes over it as over any line.
        press(&mut app, KeyCode::Enter);
        assert_eq!(lines(&app), ["s1", "s4", "<A>", "s5", "s6"]);
        shift(&mut app, KeyCode::Down);
        assert_eq!(lines(&app), ["s1", "s4", "s5", "<A>", "s6"]);
        app.picked = Some(Pick::Session(account.clone(), "s6".into()));
        shift(&mut app, KeyCode::Up);
        assert_eq!(lines(&app), ["s1", "s4", "s5", "s6", "<A>"]);
        // Another section beside it: the two trade places.
        app.agents.sections.push(("B".into(), vec!["s5".into()]));
        app.picked = Some(Pick::Group(false, 1));
        shift(&mut app, KeyCode::Down);
        assert_eq!(lines(&app), ["s1", "s4", "s6", "<B>", "s5", "<A>"]);
        // The groups over the accounts trade places by their lines, and their order is kept.
        app.agents.groups = vec![
            ("G1".into(), vec!["s1".into()]),
            ("G2".into(), vec!["s4".into()]),
        ];
        app.picked = Some(Pick::Group(true, 0));
        shift(&mut app, KeyCode::Down);
        assert_eq!(lines(&app)[..4], ["[G2]", "s4", "[G1]", "s1"]);
        assert_eq!(app.picked, Some(Pick::Group(true, 1)));
        let kept = open(&dir).agents.groups;
        assert_eq!(
            (kept[0].0.as_str(), kept[1].0.as_str()),
            ("G2", "G1"),
            "kept"
        );
        shift(&mut app, KeyCode::Down);
        assert_eq!(lines(&app)[..2], ["[G2]", "s4"], "at the end it stays");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_saves_nothing() {
        // All --print and --svg do: open, draw once and leave.
        let dir = scratch("look");
        let _ = open(&dir);
        assert!(!dir.exists(), "it writes nothing");
    }

    #[test]
    fn keeps_the_theme_picked() {
        let dir = scratch("theme");
        let mut app = open(&dir);
        press(&mut app, KeyCode::Char('t'));
        for ch in "dracula".chars() {
            press(&mut app, KeyCode::Char(ch));
        }
        press(&mut app, KeyCode::Enter);
        let app = open(&dir);
        assert_eq!(THEMES[app.theme].name, "Dracula");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_sessions_support_new_session_attach_rename_archive_and_recover() {
        let dir = scratch("agy-app");
        let mut app = open(&dir);
        app.run = |session| Ok(format!("{session:?}"));
        app.attach = |provider, args, id, name, dir, _cwd, size| {
            let cli = match provider {
                agy::Provider::Claude => "claude",
                agy::Provider::Agy => "agy",
            };
            let said = format!("{cli} {} em {}", args.join(" "), dir.display());
            #[cfg(windows)]
            let command = {
                let mut cmd = portable_pty::CommandBuilder::new("cmd");
                cmd.args(["/C", &format!("echo {said} & more")]);
                cmd
            };
            #[cfg(not(windows))]
            let command = {
                let mut cmd = portable_pty::CommandBuilder::new("sh");
                cmd.args(["-c", &format!("echo {said}; exec cat")]);
                cmd
            };
            let mut embed = embed::Embed::spawn(command, id, name, size)?;
            embed.provider = provider;
            Ok(embed)
        };
        let claude_dir = PathBuf::from("/home/ana/.claude");
        let agy_dir = dir.join("antigravity-cli");
        app.accounts = fleet::Account::of_sources(&[
            (claude_dir.clone(), agy::Provider::Claude),
            (agy_dir.clone(), agy::Provider::Agy),
        ]);
        let mut agy_session = scan::Agent::made_up(
            "3ab36954-4270-49ef-9908-d22b05c74c87",
            "Deck Agy",
            Activity::Working,
        );
        agy_session.provider = agy::Provider::Agy;
        agy_session.claude_dir = agy_dir.clone();
        agy_session.cwd = PathBuf::from("/home/ana/code/deck");
        agy_session.session = agy_session.id.clone();
        app.set(Snapshot {
            sessions: vec![agy_session.clone()],
            ..Snapshot::default()
        });
        press(&mut app, KeyCode::Char('1'));

        // Space -> switch account to agy -> model list switches to Gemini models.
        app.act(keys::Action::New);
        let draft = app.agents.draft.as_mut().unwrap();
        draft.folders = vec![PathBuf::from("/home/ana/code/deck")];
        typing(&mut app, "Integrar Gemini");
        press(&mut app, KeyCode::Tab); // folder
        press(&mut app, KeyCode::Tab); // account: auto -> 1 -> agy
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Right);
        assert_eq!(app.agents.draft.as_ref().unwrap().account, Some(1));
        press(&mut app, KeyCode::Tab); // model: gemini-4-neon -> gemini-4-carbon
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Tab); // effort: padrão -> low
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Enter);
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(
            said.starts_with("New")
                && said.contains("provider: Agy")
                && said.contains("\"gemini-4-carbon\"")
                && said.contains("Some(\"low\")")
                && said.contains("\"Integrar Gemini\""),
            "{said}"
        );
        app.agents.draft = None;

        // Enter on the agy session attaches with `agy --conversation <uuid>`.
        app.picked = Some(Pick::Session(agy_dir.clone(), agy_session.id.clone()));
        press(&mut app, KeyCode::Enter);
        let wait = |app: &mut App, text: &str| {
            let start = Instant::now();
            let seen = |app: &App| app.embed.as_ref().map(|embed| embed.screen().contents());
            while !seen(app).is_some_and(|seen| seen.contains(text))
                && start.elapsed() < Duration::from_secs(5)
            {
                app.pump();
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                seen(app).unwrap_or_default().contains(text),
                "expected {text:?} in {:?}",
                seen(app)
            );
        };
        wait(
            &mut app,
            "agy --conversation 3ab36954-4270-49ef-9908-d22b05c74c87",
        );
        assert_eq!(app.embed.as_ref().unwrap().provider, agy::Provider::Agy);
        app.press(ctrl('z'));
        press(&mut app, KeyCode::Esc);

        // Enter on the agy account opens `agy agentview`.
        app.picked = Some(Pick::Account(agy_dir.clone()));
        press(&mut app, KeyCode::Enter);
        wait(&mut app, "agy agentview");
        app.press(ctrl('z'));
        press(&mut app, KeyCode::Esc);

        // Ctrl+R renames the agy session via Session::Rename { provider: Agy }.
        app.picked = Some(Pick::Session(agy_dir.clone(), agy_session.id.clone()));
        app.press(ctrl('r'));
        typing(&mut app, " v2");
        press(&mut app, KeyCode::Enter);
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(
            said.starts_with("Rename")
                && said.contains("provider: Agy")
                && said.contains("Deck Agy v2"),
            "{said}"
        );

        // Ctrl+X twice archives the agy session and buries it; X recovers it.
        assert_eq!(app.press(ctrl('x')), Next::Draw);
        let next = app.press(ctrl('x'));
        assert!(matches!(
            next,
            Next::Stop(agents::Stop::AgyArchive { ref session, .. }) if session == &agy_session.id
        ));
        app.stopped(Ok("conversa 3ab36954 arquivada no agy".into()));
        // Remove from live snapshot so X shows it as recoverable, while `agy` keeps its file.
        app.set(Snapshot::default());
        press(&mut app, KeyCode::Char('X'));
        assert!(
            app.killed.is_none(),
            "deleted from agy: nothing to bring back"
        );
        let conversations = agy_dir.join("conversations");
        std::fs::create_dir_all(&conversations).unwrap();
        std::fs::write(conversations.join(format!("{}.db", agy_session.id)), b"").unwrap();
        press(&mut app, KeyCode::Char('X'));
        assert!(app.killed.is_some());
        press(&mut app, KeyCode::Enter);
        let said = app.starting.take().unwrap().recv().unwrap().unwrap();
        assert!(
            said.starts_with("Recover")
                && said.contains("provider: Agy")
                && said.contains(&agy_session.id),
            "{said}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_agy_conversations_parks_the_previous_one_instead_of_killing_it() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SPAWNS: AtomicUsize = AtomicUsize::new(0);
        SPAWNS.store(0, Ordering::SeqCst);

        let dir = scratch("agy-park");
        let agy_dir = dir.join("antigravity-cli");
        std::fs::create_dir_all(&agy_dir).unwrap();
        let mut app = open(&dir);
        app.accounts = fleet::Account::of_sources(&[(agy_dir.clone(), agy::Provider::Agy)]);
        let mut a = scan::Agent::made_up(
            "aaaaaaaa-1111-2222-3333-444444444444",
            "Conversa A",
            Activity::Working,
        );
        a.provider = agy::Provider::Agy;
        a.claude_dir = agy_dir.clone();
        a.cwd = dir.clone();
        let mut b = scan::Agent::made_up(
            "bbbbbbbb-1111-2222-3333-444444444444",
            "Conversa B",
            Activity::Working,
        );
        b.provider = agy::Provider::Agy;
        b.claude_dir = agy_dir.clone();
        b.cwd = dir.clone();
        app.set(Snapshot {
            sessions: vec![a.clone(), b.clone()],
            ..Snapshot::default()
        });
        app.attach = |provider, _args, id, name, dir, _cwd, size| {
            SPAWNS.fetch_add(1, Ordering::SeqCst);
            #[cfg(windows)]
            let cmd = {
                let mut c = portable_pty::CommandBuilder::new("cmd");
                c.args(["/C", &format!("echo live-{id} & ping -n 30 127.0.0.1 >nul")]);
                c
            };
            #[cfg(not(windows))]
            let cmd = {
                let mut c = portable_pty::CommandBuilder::new("sh");
                c.args(["-c", &format!("echo live-{id}; sleep 30")]);
                c
            };
            let mut embed = embed::Embed::spawn(cmd, id, name, size)?;
            embed.provider = provider;
            embed.dir = dir.to_path_buf();
            Ok(embed)
        };

        press(&mut app, KeyCode::Char('1'));
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);

        // Open A via Enter.
        app.picked = Some(Pick::Session(agy_dir.clone(), a.id.clone()));
        press(&mut app, KeyCode::Enter);
        assert_eq!(SPAWNS.load(Ordering::SeqCst), 1);
        assert_eq!(app.embed.as_ref().unwrap().id, a.id);

        // Leave A (Ctrl+Z) and open B (Enter): A must be parked alive, NOT killed.
        app.press(ctrl('z'));
        app.picked = Some(Pick::Session(agy_dir.clone(), b.id.clone()));
        press(&mut app, KeyCode::Enter);
        assert_eq!(SPAWNS.load(Ordering::SeqCst), 2);
        assert_eq!(app.embed.as_ref().unwrap().id, b.id);
        assert!(
            app.agy_embeds
                .contains_key(&(agy_dir.clone(), a.id.clone())),
            "conversation A should stay parked alive"
        );

        // Switch back to A: reuses the exact same live Embed (SPAWNS stays 2) and parks B.
        app.press(ctrl('z'));
        app.picked = Some(Pick::Session(agy_dir.clone(), a.id.clone()));
        press(&mut app, KeyCode::Enter);
        assert_eq!(SPAWNS.load(Ordering::SeqCst), 2, "must reuse parked A");
        assert_eq!(app.embed.as_ref().unwrap().id, a.id);
        assert!(
            app.agy_embeds
                .contains_key(&(agy_dir.clone(), b.id.clone())),
            "conversation B should now be parked alive"
        );

        // Esc parks A in background instead of killing it.
        app.press(ctrl('z'));
        press(&mut app, KeyCode::Esc);
        assert!(app.embed.is_none());
        assert!(
            app.agy_embeds
                .contains_key(&(agy_dir.clone(), a.id.clone()))
        );
        assert!(
            app.message
                .as_deref()
                .is_some_and(|m| m.contains("segundo plano")),
            "{:?}",
            app.message
        );

        // Ctrl+X twice on A stops/archives it and removes its parked embed.
        assert_eq!(app.press(ctrl('x')), Next::Draw);
        let next = app.press(ctrl('x'));
        assert!(matches!(next, Next::Stop(agents::Stop::AgyArchive { .. })));
        assert!(!app.agy_embeds.contains_key(&(agy_dir.clone(), a.id)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_backend_wraps_synchronized_update_hides_cursor_before_diff_and_moves_before_show() {
        let mut terminal = Terminal::with_options(
            SyncBackend::new(Vec::<u8>::new()),
            ratatui::TerminalOptions {
                viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, 20, 4)),
            },
        )
        .unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget(
                    ratatui::text::Line::from("1 trabalhando"),
                    Rect::new(0, 0, 20, 1),
                );
                frame.set_cursor_position((5, 2));
            })
            .unwrap();
        let seq = String::from_utf8(std::mem::take(&mut terminal.backend_mut().out)).unwrap();
        let begin = seq.find("\x1b[?2026h").expect("BeginSynchronizedUpdate");
        let hide = seq.find("\x1b[?25l").expect("Hide before draw");
        let move_cursor = seq.find("\x1b[3;6H").expect("MoveTo(5, 2)");
        let show = seq.find("\x1b[?25h").expect("Show after MoveTo");
        let end = seq.find("\x1b[?2026l").expect("EndSynchronizedUpdate");
        assert!(
            begin < hide && hide < move_cursor && move_cursor < show && show < end,
            "unexpected frame order: {seq:?}"
        );
        if let Some(text) = seq.find("1 trabalhando") {
            assert!(
                hide < text && text < move_cursor,
                "diff outside hide/move: {seq:?}"
            );
        }

        // Without cursor requested, Show is never emitted.
        terminal
            .draw(|frame| {
                frame.render_widget(
                    ratatui::text::Line::from("2 trabalhando"),
                    Rect::new(0, 0, 20, 1),
                );
            })
            .unwrap();
        let seq2 = String::from_utf8(std::mem::take(&mut terminal.backend_mut().out)).unwrap();
        assert!(seq2.starts_with("\x1b[?2026h\x1b[?25l"), "{seq2:?}");
        assert!(!seq2.contains("\x1b[?25h"), "unexpected Show: {seq2:?}");
        assert!(seq2.ends_with("\x1b[?2026l"), "{seq2:?}");

        // Identical frame with unchanged cursor emits zero bytes (no needless redraw/blink reset).
        terminal
            .draw(|frame| {
                frame.render_widget(
                    ratatui::text::Line::from("2 trabalhando"),
                    Rect::new(0, 0, 20, 1),
                );
            })
            .unwrap();
        assert!(terminal.backend().out.is_empty());
    }

    #[test]
    fn altgr_composed_characters_work_in_deck_fields_and_preserve_real_shortcuts() {
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        let dir = scratch("altgr-input");
        let mut app = open(&dir);
        fleet(&mut app);
        press(&mut app, KeyCode::Char('1'));
        // Open new-session prompt and type accented characters using Windows AltGr modifiers.
        press(&mut app, KeyCode::Char(' '));
        app.press(KeyEvent::new(KeyCode::Char('é'), altgr));
        app.press(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        app.press(KeyEvent::new(KeyCode::Char('ç'), altgr));
        app.press(KeyEvent::new(
            KeyCode::Char('É'),
            altgr | KeyModifiers::SHIFT,
        ));
        assert_eq!(
            app.agents.draft.as_ref().unwrap().prompt.text,
            "é çÉ",
            "AltGr composed characters must insert into deck's text fields"
        );
        // Real Ctrl+A / Alt+B shortcuts still keep their modifiers intact.
        let ctrl_a = normalize_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert_eq!(ctrl_a.modifiers, KeyModifiers::CONTROL);
        let alt_b = normalize_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT));
        assert_eq!(alt_b.modifiers, KeyModifiers::ALT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_paste_coalescer_merges_multiline_bursts_brackets_and_unicode_releases() {
        let press_ev =
            |code, mods| Event::Key(KeyEvent::new_with_kind(code, mods, KeyEventKind::Press));
        let release_ev =
            |code, mods| Event::Key(KeyEvent::new_with_kind(code, mods, KeyEventKind::Release));
        let none = KeyModifiers::NONE;
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;

        // 1. Single keypress stays an ordinary Event::Key.
        let mut c = InputCoalescer::default();
        let ev = c
            .coalesce(press_ev(KeyCode::Char('a'), none), true, |_| Ok(None))
            .unwrap();
        assert_eq!(ev, press_ev(KeyCode::Char('a'), none));

        // 2. Multiline Windows Terminal paste (Press+Release pairs with Enter, AltGr chars, and a
        //    synthetic VK_MENU Release for `á`) coalesces into a single Event::Paste without losing
        //    a trailing non-paste event.
        let mut queue = VecDeque::from([
            release_ev(KeyCode::Char('o'), none),
            press_ev(KeyCode::Char('i'), none),
            release_ev(KeyCode::Char('i'), none),
            press_ev(KeyCode::Enter, none),
            release_ev(KeyCode::Enter, none),
            press_ev(KeyCode::Char('\n'), none),
            release_ev(KeyCode::Char('\n'), none),
            press_ev(KeyCode::Char('ç'), altgr),
            release_ev(KeyCode::Char('ç'), altgr),
            release_ev(KeyCode::Char('á'), none), // VK_MENU synthetic Unicode char
            press_ev(KeyCode::Enter, none),
            release_ev(KeyCode::Enter, none),
            Event::Resize(120, 40),
        ]);
        let ev = c
            .coalesce(press_ev(KeyCode::Char('o'), none), true, |_| {
                Ok(queue.pop_front())
            })
            .unwrap();
        assert_eq!(ev, Event::Paste("oi\nçá\n".into()));
        assert_eq!(c.pop_pending(), Some(Event::Resize(120, 40)));

        // 3. Literal `ESC [ 2 0 0 ~ ... ESC [ 2 0 1 ~` key sequence strips markers into Event::Paste.
        let mut lit = VecDeque::from([
            press_ev(KeyCode::Char('['), none),
            press_ev(KeyCode::Char('2'), none),
            press_ev(KeyCode::Char('0'), none),
            press_ev(KeyCode::Char('0'), none),
            press_ev(KeyCode::Char('~'), none),
            press_ev(KeyCode::Char('x'), none),
            press_ev(KeyCode::Enter, none),
            press_ev(KeyCode::Char('y'), none),
            press_ev(KeyCode::Esc, none),
            press_ev(KeyCode::Char('['), none),
            press_ev(KeyCode::Char('2'), none),
            press_ev(KeyCode::Char('0'), none),
            press_ev(KeyCode::Char('1'), none),
            press_ev(KeyCode::Char('~'), none),
        ]);
        let ev = c
            .coalesce(press_ev(KeyCode::Esc, none), true, |_| Ok(lit.pop_front()))
            .unwrap();
        assert_eq!(ev, Event::Paste("x\ny".into()));

        // 4. Two-key human roll (`y` + `Enter` pressed before any Release) stays two Key events so
        //    fast typing + Enter still submits!
        let mut roll = VecDeque::from([press_ev(KeyCode::Enter, none)]);
        let ev = c
            .coalesce(press_ev(KeyCode::Char('y'), none), true, |_| {
                Ok(roll.pop_front())
            })
            .unwrap();
        assert_eq!(ev, press_ev(KeyCode::Char('y'), none));
        assert_eq!(c.pop_pending(), Some(press_ev(KeyCode::Enter, none)));

        // 5. Pasting a single accented char via VK_MENU Release promotes cleanly to Press.
        let ev = c
            .coalesce(release_ev(KeyCode::Char('é'), none), true, |_| Ok(None))
            .unwrap();
        assert_eq!(ev, press_ev(KeyCode::Char('é'), none));
    }

    /// The keys the Windows console makes of the bytes Alacritty pastes, as recorded: LF is
    /// `Ctrl+Enter`, and CRLF is `Enter` and then `Ctrl+Enter`.
    #[test]
    fn windows_paste_with_lf_or_crlf_stays_one_paste() {
        let press = |code, mods| Event::Key(KeyEvent::new(code, mods));
        let none = KeyModifiers::NONE;
        let ctrl = KeyModifiers::CONTROL;
        let keys = |text: &str| -> VecDeque<Event> {
            text.chars()
                .map(|c| match c {
                    '\r' => press(KeyCode::Enter, none),
                    '\n' => press(KeyCode::Enter, ctrl),
                    c => press(KeyCode::Char(c), none),
                })
                .collect()
        };
        for (pasted, text) in [
            ("um\ndois\n\ntres\n", "um\ndois\n\ntres\n"),
            ("um\r\ndois\r\n\r\ntres", "um\ndois\n\ntres"),
            ("\num\ndois", "\num\ndois"),
        ] {
            let mut c = InputCoalescer::default();
            let mut queue = keys(pasted);
            let first = queue.pop_front().unwrap();
            let ev = c.coalesce(first, true, |_| Ok(queue.pop_front())).unwrap();
            assert_eq!(ev, Event::Paste(text.into()), "{pasted:?}");
            assert_eq!(c.pop_pending(), None, "{pasted:?}");
        }

        // Ctrl+Enter typed, alone, is still the key.
        let mut c = InputCoalescer::default();
        let typed = press(KeyCode::Enter, ctrl);
        let ev = c.coalesce(typed.clone(), true, |_| Ok(None)).unwrap();
        assert_eq!(ev, typed);
    }
}
