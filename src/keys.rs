//! The keys of deck's commands. deck comes with a key for most of them: Ctrl+P lists the open
//! tab's commands, Ctrl+D deck's own, Ctrl+K searches, `?` shows the keys, `q` quits, `c` hides or
//! shows Claude Code beside the list, and each command of a tab has its letter.
//! Its user changes any of them, or takes it away, in `keybindings.json`, in the format of Claude
//! Code's `~/.claude/keybindings.json`, written by hand, by an agent, by `deck keys`, or with Tab
//! in Ctrl+P or Ctrl+D. The decks open read the file again with the disk.
//!
//! Claude Code's contexts are deck's tabs: a key of `Global` works in every tab, and one of
//! `Agents` or `Vitals` only in that tab, over the global one. An action does something only in
//! the tabs it belongs to.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Map, Value, json};

use crate::saved::Saved;
use crate::ui::Tab;

pub const FILE: &str = "keybindings.json";
const DOCS: &str = "https://github.com/Casadororo/deck/blob/main/docs/manual.md#teclas";
const GLOBAL: &str = "Global";

/// Where a key works: in every tab (`None`, Claude Code's `Global`) or in one.
pub type Context = Option<Tab>;

/// The context's name in the file: `Global`, or the tab's name with a capital, `Agents`.
pub fn context_name(context: Context) -> String {
    let Some(tab) = context else {
        return GLOBAL.into();
    };
    let mut name = tab.name().chars();
    name.next()
        .map(|first| first.to_uppercase().chain(name).collect())
        .unwrap_or_default()
}

fn context_named(name: &str) -> Option<Context> {
    std::iter::once(None)
        .chain(Tab::ALL.map(Some))
        .find(|context| context_name(*context) == name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Commands,
    DeckCommands,
    Search,
    Help,
    Exit,
    Refresh,
    Settings,
    Theme,
    Details,
    Claude,
    Pr,
    Prs,
    MoveUp,
    MoveDown,
    New,
    Stop,
    Recover,
    Rename,
    FilterWaiting,
    FilterQuiet,
    FilterLeme,
    FilterAccount,
    FilterRecent,
    Together,
    Limits,
    Columns,
    Resume,
    Group,
    Indent,
    Outdent,
    Section,
    Promote,
    Demote,
    Notice,
    Tabs,
    AutoUpdate,
    Agy,
}

/// Each action: its name in the file, what it does, and the keys deck comes with, all `Global`.
#[rustfmt::skip]
pub const ACTIONS: &[(Action, &str, &str, &[&str])] = &[
    (Action::Commands, "app:commands", "abrir os comandos da aba aberta, e dar teclas a eles", &["ctrl+p"]),
    (Action::DeckCommands, "app:deckCommands", "abrir os comandos do deck: abas, painéis, tema, configurações; e dar teclas a eles", &["ctrl+d"]),
    (Action::Search, "app:search", "buscar sessões", &["ctrl+k"]),
    (Action::Help, "app:help", "ver as teclas (ajuda)", &["?"]),
    (Action::Exit, "app:exit", "sair do deck", &["q"]),
    (Action::Refresh, "app:refresh", "atualizar as sessões agora", &[]),
    (Action::Settings, "app:settings", "configurações: onde abrir os links", &[]),
    (Action::Theme, "app:theme", "trocar o tema de cores", &[]),
    (Action::Details, "app:toggleDetails", "mostrar ou esconder o painel de detalhes", &[]),
    (Action::Claude, "app:toggleClaude", "o Claude Code ao lado da lista, ou a lista sozinha", &[]),
    (Action::Pr, "agent:openPr", "abrir os PRs da sessão", &[]),
    (Action::Prs, "agent:prs", "ver os PRs da sessão num menu: o estado, os checks e a revisão de cada um", &[]),
    (Action::MoveUp, "agent:moveUp", "subir a sessão no repositório; a seção, com as sessões dela, e o grupo também", &["shift+up"]),
    (Action::MoveDown, "agent:moveDown", "descer a sessão no repositório; a seção, com as sessões dela, e o grupo também", &["shift+down"]),
    (Action::New, "app:new", "criar uma sessão", &[]),
    (Action::Stop, "agent:stop", "matar a sessão e tirá-la do claude agents, com o worktree", &[]),
    (Action::Recover, "agent:recover", "ver as sessões mortas pelo Ctrl+X e recuperar uma, com a conversa", &[]),
    (Action::Rename, "agent:rename", "renomear a sessão na própria linha; na linha de uma seção ou de um grupo, ele", &[]),
    (Action::FilterWaiting, "agents:filterWaiting", "filtrar: só as sessões que esperam você", &[]),
    (Action::FilterQuiet, "agents:filterQuiet", "filtrar: esconder as sessões ociosas e paradas", &[]),
    (Action::FilterLeme, "agents:filterLeme", "filtrar: esconder as sessões do leme", &[]),
    (Action::FilterAccount, "agents:filterAccount", "filtrar por conta: as sessões de uma conta, uma de cada vez", &[]),
    (Action::FilterRecent, "agents:filterRecent", "filtrar por período: as sessões de hoje (24 h), da semana (7 dias) ou todas", &[]),
    (Action::Together, "agents:accounts", "agrupar as sessões por conta e pasta, ou só por pasta", &[]),
    (Action::Limits, "agents:limits", "limites das contas: em cartões, na linha de cada conta ou escondidos", &[]),
    (Action::Columns, "agents:columns", "editar as colunas das sessões: quais e em que ordem", &[]),
    (Action::Resume, "agents:resume", "retomar a sessão parada, ou agendá-la para quando o limite zerar", &[]),
    (Action::Group, "agents:group", "pôr a sessão num grupo, no alto da lista: um seu, um novo pelo nome digitado, ou nenhum", &[]),
    (Action::Indent, "agents:indent", "pôr a sessão na seção do repositório logo acima ou logo abaixo dela; sem seção ao lado, criar uma", &[]),
    (Action::Outdent, "agents:outdent", "tirar a sessão da seção, ou do grupo, de volta ao repositório", &[]),
    (Action::Section, "agents:section", "criar uma seção com a sessão, onde ela está no repositório", &[]),
    (Action::Promote, "agents:promote", "promover a seção a grupo, no alto da lista, com as sessões de qualquer conta e repositório", &[]),
    (Action::Demote, "agents:demote", "devolver o grupo aos repositórios, como seção", &[]),
    (Action::Notice, "app:openNotice", "abrir o aviso do canto: a sessão que espera você, ou o PR revisado", &["ctrl+o"]),
    (Action::Tabs, "app:tabs", "as abas: criar uma com um comando do terminal, ligar e desligar, editar, ordenar e tirar", &[]),
    (Action::AutoUpdate, "app:toggleAutoUpdate", "o deck se atualizar sozinho, de hora em hora, ou só com deck update", &[]),
    (Action::Agy, "app:toggleAgy", "o agy (Gemini) no deck: as contas e as sessões dele, ou só as do Claude Code", &[]),
];

/// The other keys deck comes with, each where it works, besides the global ones of `ACTIONS`.
#[rustfmt::skip]
pub const DEFAULTS: &[(Context, &str, Action)] = &[
    (None, "/", Action::Search),
    (None, "r", Action::Refresh),
    (None, ",", Action::Settings),
    (None, "t", Action::Theme),
    (None, "d", Action::Details),
    (None, "c", Action::Claude),
    (Some(Tab::Fleet), "p", Action::Pr),
    (Some(Tab::Fleet), "P", Action::Prs),
    (Some(Tab::Fleet), "ctrl+x", Action::Stop),
    (Some(Tab::Fleet), "X", Action::Recover),
    (Some(Tab::Fleet), "ctrl+r", Action::Rename),
    (Some(Tab::Fleet), "l", Action::Limits),
    (Some(Tab::Fleet), "L", Action::FilterLeme),
    (Some(Tab::Fleet), "h", Action::FilterRecent),
    (Some(Tab::Fleet), "g", Action::Together),
    (Some(Tab::Fleet), "m", Action::Group),
    (Some(Tab::Fleet), "shift+right", Action::Indent),
    (Some(Tab::Fleet), "ctrl+right", Action::Indent),
    (Some(Tab::Fleet), "shift+left", Action::Outdent),
    (Some(Tab::Fleet), "ctrl+left", Action::Outdent),
    (Some(Tab::Fleet), "n", Action::Section),
    (Some(Tab::Fleet), "ctrl+up", Action::Promote),
    (Some(Tab::Fleet), "ctrl+down", Action::Demote),
    (Some(Tab::Fleet), "space", Action::New),
];

/// deck's own keys in each tab, which no command takes, besides the tabs' numbers.
pub fn fixed(tab: Tab) -> &'static [(&'static str, &'static str)] {
    match tab {
        Tab::Fleet => &[
            ("↑↓ jk", "mover; g e G vão ao início e ao fim"),
            (
                "⏎",
                "abre a sessão, na conta dela; numa conta, o claude agents ou agy agentview",
            ),
            (
                "Esc",
                "fecha a sessão, o aviso, a busca, a conta; sem eles, sai",
            ),
            ("Tab", "volta à sessão aberta"),
            ("Ctrl+Z", "dentro da sessão: volta ao deck"),
            ("Ctrl+C", "sair"),
        ],
        Tab::Vitals => &[
            ("⏎  Tab", "entra no vitals: as teclas vão para ele"),
            (
                "Ctrl+Z",
                "dentro do vitals: volta ao deck, e ele segue medindo",
            ),
            ("Ctrl+C", "sair"),
        ],
        Tab::Ttyd => &[
            ("⏎", "liga ou desliga o ttyd, o deck no navegador"),
            ("Ctrl+C", "sair"),
        ],
        Tab::Term { .. } => &[
            ("⏎  Tab", "entra na aba: as teclas vão para o comando dela"),
            (
                "Ctrl+Z",
                "dentro dela: volta ao deck, e o comando segue rodando",
            ),
            ("Ctrl+C", "sair"),
        ],
    }
}

/// The tabs' numbers, which show them: `1 2`, and their names.
pub fn tabs(tabs: &[Tab]) -> (String, String) {
    let keys: Vec<String> = tabs
        .iter()
        .filter_map(|tab| crate::ui::number(tabs, *tab))
        .map(String::from)
        .collect();
    let names: Vec<&str> = tabs.iter().map(|tab| tab.name()).collect();
    (keys.join(" "), format!("as abas: {}", names.join(" · ")))
}

/// deck's own keys, the same in every tab, which no command may take; the tabs' numbers too.
const RESERVED: &[&str] = &[
    "up", "down", "left", "right", "enter", "escape", "tab", "ctrl+c",
];

impl Action {
    pub fn name(self) -> &'static str {
        Self::entry(self).1
    }

    pub fn said(self) -> &'static str {
        Self::entry(self).2
    }

    fn entry(
        action: Self,
    ) -> &'static (Action, &'static str, &'static str, &'static [&'static str]) {
        ACTIONS
            .iter()
            .find(|entry| entry.0 == action)
            .expect("every action is listed")
    }

    pub fn find(name: &str) -> Option<Self> {
        ACTIONS
            .iter()
            .find(|entry| entry.1 == name)
            .map(|entry| entry.0)
    }

    /// Whether the action does something in `tab`: the agents' only in the agents; deck's own in
    /// every tab.
    pub fn on(self, tab: Tab) -> bool {
        use Action::*;
        match self {
            New | FilterWaiting | FilterQuiet | FilterLeme | FilterAccount | FilterRecent
            | Together | Limits | Columns | Resume | Group | Indent | Outdent | Section
            | Promote | Demote | Stop | MoveUp | MoveDown | Pr | Prs | Recover | Rename
            | Details | Claude => tab == Tab::Fleet,
            _ => true,
        }
    }

    /// Where a key set for the action goes, set from `tab`: deck's own (`app:`) are `Global`; the
    /// selection's, in the tab it was set from, since a tab's selection is its own. Without a tab,
    /// as `deck keys` sets them, the only tab they work in, or `Global`.
    pub fn home(self, tab: Option<Tab>) -> Context {
        if self.name().starts_with("app:") {
            return None;
        }
        let only: Vec<Tab> = Tab::ALL.into_iter().filter(|tab| self.on(*tab)).collect();
        // A tab of yours is no context: its keys are the global ones.
        let tab = tab.filter(|tab| Tab::ALL.contains(tab));
        tab.or(match only.as_slice() {
            [tab] => Some(*tab),
            _ => None,
        })
    }
}

/// A key as deck tells keys apart. A letter with Shift is its capital and the other way round,
/// and a character that is not a letter already holds its Shift: `?` is `?`, never `shift+/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    code: KeyCode,
    mods: KeyModifiers,
}

impl Stroke {
    /// The key as the terminal sends it: a letter with Shift in capital.
    pub fn event(self) -> KeyEvent {
        let code = match self.code {
            KeyCode::Char(c) if self.mods.contains(KeyModifiers::SHIFT) && c.is_alphabetic() => {
                KeyCode::Char(c.to_uppercase().next().unwrap_or(c))
            }
            code => code,
        };
        KeyEvent::new(code, self.mods)
    }

    pub fn of(key: KeyEvent) -> Self {
        let mut mods =
            key.modifiers & (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT);
        let code = match key.code {
            KeyCode::Char(c) if c.is_alphabetic() => {
                if c.is_uppercase() {
                    mods |= KeyModifiers::SHIFT;
                }
                KeyCode::Char(c.to_lowercase().next().unwrap_or(c))
            }
            KeyCode::Char(c) => {
                mods -= KeyModifiers::SHIFT;
                KeyCode::Char(c)
            }
            KeyCode::BackTab => {
                mods |= KeyModifiers::SHIFT;
                KeyCode::Tab
            }
            code => code,
        };
        Self { code, mods }
    }

    /// As Claude Code writes them: `shift+d` or `D`, `ctrl+k`, `alt+enter`, `shift+up`, `f5`.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.trim().contains(' ') && text.trim() != "space" {
            return Err(format!(
                "«{text}»: o deck não tem sequência de teclas, só uma"
            ));
        }
        let mut mods = KeyModifiers::NONE;
        let mut rest = text.trim();
        // `+` alone, or last, is the key.
        while let Some((head, tail)) = rest.split_once('+').filter(|(_, tail)| !tail.is_empty()) {
            mods |= match head.to_lowercase().as_str() {
                "ctrl" | "control" => KeyModifiers::CONTROL,
                "alt" | "opt" | "option" | "meta" => KeyModifiers::ALT,
                "shift" => KeyModifiers::SHIFT,
                _ => return Err(format!("«{head}» não é ctrl, alt nem shift, em «{text}»")),
            };
            rest = tail;
        }
        let lower = rest.to_lowercase();
        let code = match lower.as_str() {
            "enter" | "return" => KeyCode::Enter,
            "esc" | "escape" => KeyCode::Esc,
            "tab" => KeyCode::Tab,
            "space" => KeyCode::Char(' '),
            "backspace" => KeyCode::Backspace,
            "delete" => KeyCode::Delete,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" => KeyCode::PageUp,
            "pagedown" => KeyCode::PageDown,
            f if f.len() > 1 && f.starts_with('f') => match f[1..].parse() {
                Ok(n @ 1..=12) => KeyCode::F(n),
                _ => return Err(format!("«{rest}» não é uma tecla")),
            },
            _ => {
                let mut chars = rest.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => KeyCode::Char(c),
                    _ => return Err(format!("«{rest}» não é uma tecla")),
                }
            }
        };
        Ok(Self::of(KeyEvent::new(code, mods)))
    }

    /// How the file writes it: `shift+d`, `ctrl+k`, `?`.
    pub fn name(self) -> String {
        let mut name = String::new();
        for (mod_, word) in [
            (KeyModifiers::CONTROL, "ctrl+"),
            (KeyModifiers::ALT, "alt+"),
            (KeyModifiers::SHIFT, "shift+"),
        ] {
            if self.mods.contains(mod_) {
                name.push_str(word);
            }
        }
        name.push_str(&match self.code {
            KeyCode::Char(' ') => "space".into(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::F(n) => format!("f{n}"),
            KeyCode::Esc => "escape".into(),
            KeyCode::PageUp => "pageup".into(),
            KeyCode::PageDown => "pagedown".into(),
            code => format!("{code:?}").to_lowercase(),
        });
        name
    }

    /// How the screen shows it: `D`, `Ctrl+K`, `Shift+↑`, `?`.
    pub fn label(self) -> String {
        let letter = matches!(self.code, KeyCode::Char(c) if c.is_alphabetic());
        let mut label = String::new();
        for (mod_, word) in [
            (KeyModifiers::CONTROL, "Ctrl+"),
            (KeyModifiers::ALT, "Alt+"),
            (KeyModifiers::SHIFT, "Shift+"),
        ] {
            // A capital already says Shift, unless Ctrl or Alt come before it.
            let capital = mod_ == KeyModifiers::SHIFT && letter && self.mods == KeyModifiers::SHIFT;
            if self.mods.contains(mod_) && !capital {
                label.push_str(word);
            }
        }
        label.push_str(&match self.code {
            KeyCode::Char(' ') => "Space".into(),
            KeyCode::Char(c) if letter && !self.mods.is_empty() => c.to_uppercase().to_string(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Up => "↑".into(),
            KeyCode::Down => "↓".into(),
            KeyCode::Left => "←".into(),
            KeyCode::Right => "→".into(),
            KeyCode::Enter => "⏎".into(),
            KeyCode::PageUp => "PgUp".into(),
            KeyCode::PageDown => "PgDn".into(),
            KeyCode::F(n) => format!("F{n}"),
            code => format!("{code:?}"),
        });
        label
    }

    /// deck's own keys, which no command may take: moving, Enter, Esc, Tab, Ctrl+C and the tabs'
    /// numbers, 1 to 9, as many tabs as there are.
    pub fn reserved(self) -> bool {
        let number = matches!(self.code, KeyCode::Char('1'..='9')) && self.mods.is_empty();
        number || RESERVED.iter().any(|name| Stroke::parse(name) == Ok(self))
    }
}

/// The keys in use: deck's, then the file's over them.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// Each key, where it works and what it does there, at most once per context: deck's first,
    /// then the file's. No action, in a tab, takes a `Global` key away from it.
    bound: Vec<(Context, Stroke, Option<Action>)>,
    /// What deck could not use in the file, said in the footer and by `deck keys`.
    pub problems: Vec<String>,
}

impl Default for Keys {
    fn default() -> Self {
        let global = ACTIONS
            .iter()
            .flat_map(|&(action, _, _, keys)| keys.iter().map(move |&key| (None, key, action)));
        let bound = global
            .chain(DEFAULTS.iter().copied())
            .map(|(context, key, action)| {
                let stroke = Stroke::parse(key).expect("deck's keys parse");
                (context, stroke, Some(action))
            })
            .collect();
        Self {
            bound,
            problems: Vec::new(),
        }
    }
}

impl Keys {
    pub fn read(saved: &Saved) -> Self {
        Self::parse(saved.read(FILE).as_deref().unwrap_or("{}"))
    }

    /// The file's keys over deck's: a key in it does what it says there, and `null` nothing. As in
    /// Claude Code, a key set for an action adds to the ones it had.
    pub fn parse(text: &str) -> Self {
        let mut keys = Self::default();
        let file: Value = match serde_json::from_str(text) {
            Ok(file) => file,
            Err(error) => {
                keys.problems.push(format!("{FILE} não é JSON: {error}"));
                return keys;
            }
        };
        let Some(groups) = file.get("bindings").and_then(Value::as_array) else {
            if file.get("bindings").is_some() {
                keys.problems
                    .push(format!("{FILE}: \"bindings\" precisa ser uma lista"));
            }
            return keys;
        };
        for group in groups {
            let name = group
                .get("context")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let Some(context) = context_named(name) else {
                let names: Vec<String> = std::iter::once(None)
                    .chain(Tab::ALL.map(Some))
                    .map(context_name)
                    .collect();
                keys.problems.push(format!(
                    "{FILE}: o deck tem os contextos {}, não \"{name}\"",
                    names.join(", ")
                ));
                continue;
            };
            let bindings = group.get("bindings").and_then(Value::as_object);
            for (key, value) in bindings.into_iter().flatten() {
                match keys.binding(context, key, value) {
                    Ok((stroke, action)) => keys.set(context, stroke, action),
                    Err(problem) => keys.problems.push(problem),
                }
            }
        }
        keys
    }

    /// One line of a context of the file: the key and its action, or why deck cannot use it.
    fn binding(
        &self,
        context: Context,
        key: &str,
        value: &Value,
    ) -> Result<(Stroke, Option<Action>), String> {
        let stroke = Stroke::parse(key)?;
        if stroke.reserved() {
            return Err(format!("{key} é do próprio deck"));
        }
        let action =
            match value {
                Value::Null => None,
                Value::String(name) => Some(Action::find(name).ok_or_else(|| {
                    format!("{key}: «{name}» não é ação do deck (deck keys lista)")
                })?),
                _ => return Err(format!("{key}: a ação é um nome entre aspas, ou null")),
            };
        if let (Some(action), Some(tab)) = (action, context)
            && !action.on(tab)
        {
            return Err(format!(
                "{key}: «{}» não existe na aba {}",
                action.name(),
                tab.name()
            ));
        }
        Ok((stroke, action))
    }

    /// The key in the context does the action from now on; `None` takes it away: from every tab
    /// in `Global`, from the tab in a tab's context.
    fn set(&mut self, context: Context, stroke: Stroke, action: Option<Action>) {
        self.bound
            .retain(|&(at, bound, _)| (at, bound) != (context, stroke));
        if action.is_some() || context.is_some() {
            self.bound.push((context, stroke, action));
        }
    }

    /// What the key does in the tab: its context's, or else `Global`'s, when the action is one of
    /// the tab's.
    fn resolve(&self, stroke: Stroke, tab: Tab) -> Option<Action> {
        let at = |context: Context| {
            self.bound
                .iter()
                .find(|&&(at, bound, _)| (at, bound) == (context, stroke))
        };
        let (_, _, action) = at(Some(tab)).or_else(|| at(None))?;
        action.filter(|action| action.on(tab))
    }

    pub fn action(&self, key: KeyEvent, tab: Tab) -> Option<Action> {
        self.resolve(Stroke::of(key), tab)
    }

    /// The keys that do the action in the tab, deck's before the file's.
    pub fn strokes(&self, action: Action, tab: Tab) -> Vec<Stroke> {
        let mut strokes: Vec<Stroke> = Vec::new();
        for &(_, stroke, _) in &self.bound {
            if self.resolve(stroke, tab) == Some(action) && !strokes.contains(&stroke) {
                strokes.push(stroke);
            }
        }
        strokes
    }

    /// The key of the action in the tab as the screen shows it, the user's own before deck's;
    /// none when it has no key there.
    pub fn label(&self, action: Action, tab: Tab) -> Option<String> {
        let strokes = self.strokes(action, tab);
        let comes = comes(action, tab);
        let own = strokes.iter().find(|stroke| !comes.contains(stroke));
        own.or(strokes.first()).map(|stroke| stroke.label())
    }

    /// The key the screen says as `label`, of any command.
    pub fn labeled(&self, label: &str) -> Option<Stroke> {
        self.bound
            .iter()
            .map(|&(_, stroke, _)| stroke)
            .find(|stroke| stroke.label() == label)
    }
}

/// The key set for the action in the context of the file, or taken from any with `None`: kept as
/// the file was, with this one key changed. What deck says, or why it could not.
pub fn bind(
    saved: &Saved,
    stroke: Stroke,
    action: Option<Action>,
    context: Context,
) -> Result<String, String> {
    if stroke.reserved() {
        return Err(format!("{} é do próprio deck", stroke.label()));
    }
    if let (Some(action), Some(tab)) = (action, context)
        && !action.on(tab)
    {
        return Err(format!(
            "«{}» não existe na aba {}",
            action.said(),
            tab.name()
        ));
    }
    let before = Keys::read(saved);
    let was = before
        .bound
        .iter()
        .find(|&&(at, bound, _)| (at, bound) == (context, stroke))
        .and_then(|&(_, _, action)| action);
    let mut file = file(saved)?;
    let value = action.map_or(Value::Null, |action| Value::String(action.name().into()));
    group(&mut file, context).insert(stroke.name(), value);
    write(saved, &file)?;
    let at = context.map_or_else(String::new, |tab| format!(" na aba {}", tab.name()));
    Ok(match (action, was) {
        (Some(action), Some(was)) if was != action => format!(
            "{}{at} agora é «{}», não mais «{}»",
            stroke.label(),
            action.said(),
            was.said()
        ),
        (Some(action), _) => format!("{}{at} agora é «{}»", stroke.label(), action.said()),
        (None, _) => format!("{}{at} não faz mais nada", stroke.label()),
    })
}

/// The action without any key in the tab, or, deck's own, in any: the keys the file gave it leave
/// it, and the ones of `Global` are taken from the tab with `null` in its context.
pub fn unbind(saved: &Saved, action: Action, tab: Tab) -> Result<String, String> {
    let keys = Keys::read(saved);
    let strokes = keys.strokes(action, tab);
    if strokes.is_empty() {
        return Ok(format!("«{}» já não tinha tecla", action.said()));
    }
    let home = action.home(Some(tab));
    let mut file = file(saved)?;
    let defaults = Keys::default();
    for stroke in strokes {
        let name = |key: &String| Stroke::parse(key).ok() == Some(stroke);
        let set_here = keys.bound.contains(&(Some(tab), stroke, Some(action)));
        if home.is_none() {
            group(&mut file, None).retain(|key, _| !name(key));
            if defaults.resolve(stroke, tab) == Some(action) {
                group(&mut file, None).insert(stroke.name(), Value::Null);
            }
        }
        if home.is_some() || set_here {
            let here = group(&mut file, Some(tab));
            here.retain(|key, _| !name(key));
            here.insert(stroke.name(), Value::Null);
        }
    }
    write(saved, &file)?;
    let at = home.map_or_else(String::new, |tab| format!(" na aba {}", tab.name()));
    Ok(format!("«{}» ficou sem tecla{at}", action.said()))
}

fn file(saved: &Saved) -> Result<Value, String> {
    match saved.read(FILE) {
        None => Ok(json!({ "$docs": DOCS, "bindings": [] })),
        Some(text) => match serde_json::from_str::<Value>(&text) {
            Ok(file) if file.is_object() => Ok(file),
            _ => Err(format!("{FILE} não é JSON válido: conserte-o antes")),
        },
    }
}

/// The keys of the context in the file, made when it has none.
fn group(file: &mut Value, context: Context) -> &mut Map<String, Value> {
    let name = context_name(context);
    let file = file.as_object_mut().expect("the file is an object");
    if !file.get("bindings").is_some_and(Value::is_array) {
        file.insert("bindings".into(), json!([]));
    }
    let groups = file["bindings"].as_array_mut().expect("bindings is a list");
    let at = match groups.iter().position(|group| group["context"] == name) {
        Some(at) => at,
        None => {
            groups.push(json!({ "context": name, "bindings": {} }));
            groups.len() - 1
        }
    };
    if !groups[at]["bindings"].is_object() {
        groups[at]["bindings"] = json!({});
    }
    groups[at]["bindings"]
        .as_object_mut()
        .expect("its bindings are an object")
}

fn write(saved: &Saved, file: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(file).map_err(|error| error.to_string())?;
    saved.write(FILE, &text, "as teclas")
}

/// The keys deck comes with for the action in the tab.
fn comes(action: Action, tab: Tab) -> Vec<Stroke> {
    let global = Action::entry(action)
        .3
        .iter()
        .map(|&key| (None, key, action));
    global
        .chain(DEFAULTS.iter().copied())
        .filter(|&(at, _, of)| of == action && (at.is_none() || at == Some(tab)))
        .filter_map(|(_, key, _)| Stroke::parse(key).ok())
        .collect()
}

/// Where the keys go in `deck keys`: one way for every tab, or each tab's.
fn said_per_tab(action: Action, keys: impl Fn(Tab) -> Vec<String>) -> String {
    let tabs: Vec<(Tab, Vec<String>)> = Tab::ALL
        .into_iter()
        .filter(|tab| action.on(*tab))
        .map(|tab| (tab, keys(tab)))
        .collect();
    let all_same = tabs.windows(2).all(|pair| pair[0].1 == pair[1].1);
    let join = |keys: &[String]| {
        if keys.is_empty() {
            "-".to_string()
        } else {
            keys.join(", ")
        }
    };
    if all_same || tabs.len() == 1 {
        return tabs
            .first()
            .map_or_else(|| "-".into(), |(_, keys)| join(keys));
    }
    tabs.iter()
        .map(|(tab, keys)| format!("{}: {}", tab.name(), join(keys)))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// `deck keys`: every action with its keys in each tab, for whoever sets them, an agent included.
pub fn list(saved: &Saved) -> String {
    let keys = Keys::read(saved);
    let path = saved.dir.as_ref().map_or_else(
        || FILE.to_string(),
        |dir| dir.join(FILE).display().to_string(),
    );
    let contexts: Vec<String> = std::iter::once(None)
        .chain(Tab::ALL.map(Some))
        .map(context_name)
        .collect();
    let mut text = format!(
        "Teclas do deck, em {path}, no formato do ~/.claude/keybindings.json do Claude Code. Os \
         contextos são as abas: {}; uma tecla de Global vale em todas, e a de uma aba, só nela.\n\n",
        contexts.join(", ")
    );
    text.push_str(&format!(
        "  {:<20} {:<24} {:<20} o que faz\n",
        "ação", "tecla", "padrão"
    ));
    for &(action, name, said, _) in ACTIONS {
        let now = said_per_tab(action, |tab| {
            let strokes = keys.strokes(action, tab);
            strokes.into_iter().map(Stroke::name).collect()
        });
        let before = said_per_tab(action, |tab| {
            comes(action, tab).into_iter().map(Stroke::name).collect()
        });
        text.push_str(&format!("  {name:<20} {now:<24} {before:<20} {said}\n"));
    }
    for tab in Tab::ALL {
        let mut fixed: Vec<String> = fixed(tab)
            .iter()
            .map(|(key, said)| format!("{key} {said}"))
            .collect();
        let (numbers, said) = tabs(&crate::ui::shown(&saved.tabs()));
        fixed.push(format!("{numbers} {said}"));
        text.push_str(&format!("\nFixas em {}: {}", tab.name(), fixed.join(" · ")));
    }
    text.push_str(&format!(
        "\n\n«padrão» é a tecla com que o deck vem. Definir: deck keys \
         <tecla> <ação> [aba], como deck keys shift+l agents:limits; as ações app: vão para Global, e \
         as outras, para a aba onde existem, ou a que você disser. Tirar: deck keys <tecla> null \
         [aba]. Ou edite o arquivo:\n\n{}\n\nNo deck, Ctrl+P lista os comandos da aba, Ctrl+D os do \
         deck, e Tab define a tecla do escolhido. Os decks abertos releem o arquivo em até 2 s.\n",
        serde_json::to_string_pretty(&json!({
            "bindings": [
                { "context": GLOBAL, "bindings": { "t": "app:theme", "q": null } },
                { "context": context_name(Some(Tab::Fleet)), "bindings": { "x": "agent:stop" } },
            ]
        }))
        .unwrap_or_default()
    ));
    for problem in &keys.problems {
        text.push_str(&format!("\nproblema: {problem}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::tests::scratch;

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn press(keys: &Keys, text: &str, tab: Tab) -> Option<Action> {
        let stroke = Stroke::parse(text).unwrap();
        keys.action(key(stroke.code, stroke.mods), tab)
    }

    #[test]
    fn reads_keys_as_claude_code_writes_them() {
        let shift_d = Stroke::parse("shift+d").unwrap();
        assert_eq!(Stroke::parse("D"), Ok(shift_d));
        assert_eq!(
            Stroke::of(key(KeyCode::Char('D'), KeyModifiers::SHIFT)),
            shift_d
        );
        assert_eq!(
            Stroke::of(key(KeyCode::Char('D'), KeyModifiers::NONE)),
            shift_d
        );
        assert_ne!(Stroke::parse("d"), Ok(shift_d));
        assert_eq!(
            Stroke::of(key(KeyCode::Char('?'), KeyModifiers::SHIFT)),
            Stroke::parse("?").unwrap()
        );
        assert_eq!(
            Stroke::of(key(KeyCode::Up, KeyModifiers::SHIFT)),
            Stroke::parse("shift+up").unwrap()
        );
        assert_eq!(Stroke::parse("Control+k"), Stroke::parse("ctrl+k"));
        assert_eq!(Stroke::parse("ctrl+K"), Stroke::parse("ctrl+shift+k"));
        for (text, name, label) in [
            ("shift+d", "shift+d", "D"),
            ("ctrl+k", "ctrl+k", "Ctrl+K"),
            ("ctrl+shift+p", "ctrl+shift+p", "Ctrl+Shift+P"),
            ("shift+up", "shift+up", "Shift+↑"),
            ("alt+enter", "alt+enter", "Alt+⏎"),
            ("?", "?", "?"),
            ("+", "+", "+"),
            ("f5", "f5", "F5"),
            ("space", "space", "Space"),
        ] {
            let stroke = Stroke::parse(text).unwrap();
            assert_eq!(
                (stroke.name(), stroke.label()),
                (name.into(), label.into()),
                "{text}"
            );
            assert_eq!(
                Stroke::parse(&stroke.name()),
                Ok(stroke),
                "{text} round trip"
            );
        }
        assert!(Stroke::parse("ctl+k").is_err());
        assert!(Stroke::parse("ctrl+k ctrl+s").is_err());
        assert!(Stroke::parse("enter").unwrap().reserved());
        assert!(Stroke::parse("2").unwrap().reserved(), "a tab's number");
        assert!(
            Stroke::parse("9").unwrap().reserved(),
            "a tab of yours may have it"
        );
        assert!(!Stroke::parse("0").unwrap().reserved(), "no tab has it");
        assert!(!Stroke::parse("shift+enter").unwrap().reserved());
    }

    #[test]
    fn comes_with_its_keys_and_takes_the_file_over_them() {
        let keys = Keys::default();
        assert_eq!(press(&keys, "ctrl+p", Tab::Fleet), Some(Action::Commands));
        assert_eq!(
            press(&keys, "ctrl+d", Tab::Vitals),
            Some(Action::DeckCommands)
        );
        assert_eq!(
            press(&keys, "shift+up", Tab::Fleet),
            Some(Action::MoveUp),
            "a session, in its repository"
        );
        assert_eq!(press(&keys, "ctrl+o", Tab::Fleet), Some(Action::Notice));

        let file = json!({"bindings": [
            {"context": "Global", "bindings": {
                "T": "app:theme", "q": null, "?": "app:theme", "x": "nada:disso",
                "enter": "agent:stop", "ctl+x": "agent:stop",
            }},
            {"context": "Agents", "bindings": {"x": "agent:stop", "?": null}},
            {"context": "Vitals", "bindings": {"a": "agent:stop"}},
            {"context": "Chat", "bindings": {"y": "agent:stop"}},
        ]});
        let keys = Keys::parse(&file.to_string());
        assert_eq!(press(&keys, "shift+t", Tab::Fleet), Some(Action::Theme));
        assert_eq!(
            press(&keys, "q", Tab::Fleet),
            None,
            "null takes deck's key away"
        );
        assert_eq!(press(&keys, "?", Tab::Vitals), Some(Action::Theme));
        assert_eq!(
            press(&keys, "?", Tab::Fleet),
            None,
            "a tab's null over Global"
        );
        assert_eq!(press(&keys, "x", Tab::Fleet), Some(Action::Stop));
        assert_eq!(
            keys.label(Action::Stop, Tab::Vitals),
            None,
            "not a vitals' action"
        );
        assert_eq!(keys.label(Action::Help, Tab::Fleet), None);
        // nada:disso, enter, ctl+x, agent:stop in Vitals, and the context Chat.
        assert_eq!(keys.problems.len(), 5, "{:?}", keys.problems);
        assert!(Keys::parse("{nope").problems[0].contains("não é JSON"));
        assert_eq!(
            press(&Keys::parse("{nope"), "q", Tab::Fleet),
            Some(Action::Exit)
        );
    }

    #[test]
    fn deck_comes_with_each_key_where_it_works() {
        let keys = Keys::default();
        assert!(keys.problems.is_empty(), "{:?}", keys.problems);
        assert_eq!(press(&keys, "x", Tab::Fleet), None);
        assert_eq!(press(&keys, "t", Tab::Fleet), Some(Action::Theme));
        assert_eq!(press(&keys, "c", Tab::Fleet), Some(Action::Claude));
        assert_eq!(press(&keys, "space", Tab::Fleet), Some(Action::New));
        assert_eq!(press(&keys, "ctrl+r", Tab::Fleet), Some(Action::Rename));
        // Ctrl+X kills the session, and X brings back the ones it killed; neither in vitals.
        assert_eq!(press(&keys, "ctrl+x", Tab::Fleet), Some(Action::Stop));
        assert_eq!(
            keys.label(Action::Stop, Tab::Fleet).as_deref(),
            Some("Ctrl+X")
        );
        assert_eq!(press(&keys, "X", Tab::Fleet), Some(Action::Recover));
        assert_eq!(press(&keys, "ctrl+x", Tab::Vitals), None);
        assert_eq!(press(&keys, "a", Tab::Fleet), None);
        // Of deck's keys, the screen says the first; one of the user's comes before them.
        assert_eq!(
            keys.label(Action::Search, Tab::Fleet).as_deref(),
            Some("Ctrl+K")
        );
        let mine =
            Keys::parse(r#"{"bindings":[{"context":"Global","bindings":{"f":"app:search"}}]}"#);
        assert_eq!(mine.label(Action::Search, Tab::Fleet).as_deref(), Some("f"));
    }

    #[test]
    fn sets_and_takes_keys_in_each_tab_keeping_the_rest_of_the_file() {
        let dir = scratch("keys");
        let saved = Saved {
            dir: Some(dir.clone()),
        };
        let x = Stroke::parse("x").unwrap();
        let home = |action: Action, tab| action.home(tab);
        assert_eq!(home(Action::Theme, Some(Tab::Fleet)), None);
        assert_eq!(home(Action::Stop, None), Some(Tab::Fleet));
        assert_eq!(home(Action::Stop, Some(Tab::Fleet)), Some(Tab::Fleet));

        let said = bind(&saved, x, Some(Action::Stop), Some(Tab::Fleet)).unwrap();
        assert_eq!(
            said,
            "x na aba agents agora é «matar a sessão e tirá-la do claude agents, com o worktree»"
        );
        assert!(bind(&saved, x, Some(Action::Stop), Some(Tab::Vitals)).is_err());
        let mut file: Value = serde_json::from_str(&saved.read(FILE).unwrap()).unwrap();
        assert_eq!(
            file["bindings"],
            json!([{"context": "Agents", "bindings": {"x": "agent:stop"}}])
        );
        // What the user wrote stays: another field of theirs.
        file["mine"] = json!(1);
        saved.write(FILE, &file.to_string(), "teste").unwrap();
        let t = Stroke::parse("t").unwrap();
        bind(&saved, t, Some(Action::Theme), None).unwrap();
        let keys = Keys::read(&saved);
        assert_eq!(keys.strokes(Action::Theme, Tab::Fleet), [t]);
        assert!(keys.strokes(Action::Stop, Tab::Fleet).contains(&x));

        // Without a key in a tab, the Global one leaves that tab alone.
        unbind(&saved, Action::Theme, Tab::Fleet).unwrap();
        unbind(&saved, Action::Commands, Tab::Fleet).unwrap();
        unbind(&saved, Action::Stop, Tab::Fleet).unwrap();
        let keys = Keys::read(&saved);
        assert!(keys.strokes(Action::Theme, Tab::Fleet).is_empty());
        assert!(keys.strokes(Action::Stop, Tab::Fleet).is_empty());
        assert_eq!(keys.label(Action::Commands, Tab::Fleet), None);
        let file: Value = serde_json::from_str(&saved.read(FILE).unwrap()).unwrap();
        assert_eq!(file["mine"], 1);
        assert!(
            bind(
                &saved,
                Stroke::parse("enter").unwrap(),
                Some(Action::Stop),
                None
            )
            .is_err()
        );
        saved.write(FILE, "{nope", "teste").unwrap();
        assert!(
            bind(&saved, x, Some(Action::Stop), None).is_err(),
            "a broken file is not overwritten"
        );
        assert_eq!(saved.read(FILE).unwrap(), "{nope");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_action_has_one_name_and_a_tab() {
        for (at, entry) in ACTIONS.iter().enumerate() {
            assert_eq!(Action::find(entry.1), Some(entry.0));
            assert!(
                ACTIONS[at + 1..]
                    .iter()
                    .all(|other| other.0 != entry.0 && other.1 != entry.1)
            );
            assert!(
                Tab::ALL.into_iter().any(|tab| entry.0.on(tab)),
                "{}",
                entry.1
            );
        }
        for tab in Tab::ALL {
            assert_eq!(context_named(&context_name(Some(tab))), Some(Some(tab)));
        }
    }
}
