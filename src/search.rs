//! The commands Ctrl+P lists for the selection, and Ctrl+D for deck, narrowed as you type.

use cerne::text::fold;
use ratatui::crossterm::event::KeyEvent;

/// Something Ctrl+P lists for the selection, or Ctrl+D for deck: what it does, the key that does
/// the same, and the key it presses.
#[derive(Clone, Debug)]
pub struct Command {
    pub label: String,
    /// Its key, as the screen shows it; empty when it has none.
    pub hint: String,
    pub run: Run,
}

/// What a command does: one of deck's own keys, or an action, whatever key it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Run {
    Key(KeyEvent),
    Action(crate::keys::Action),
}

/// The commands Ctrl+P lists, or Ctrl+D, narrowed as you type.
pub struct Commands {
    /// Ctrl+D's, deck's own, rather than Ctrl+P's, the tab's.
    pub deck: bool,
    pub query: String,
    pub list: Vec<Command>,
    pub matches: Vec<usize>,
    pub selected: usize,
    /// Tab asked for a key for the command selected: the next one pressed becomes its key.
    pub binding: bool,
}

impl Commands {
    pub fn new(list: Vec<Command>, deck: bool) -> Self {
        let mut commands = Self {
            deck,
            query: String::new(),
            matches: Vec::new(),
            selected: 0,
            binding: false,
            list,
        };
        commands.filter();
        commands
    }

    /// The commands whose words, or whose key, hold the query, regardless of case and accents.
    pub fn filter(&mut self) {
        let wanted = fold(&self.query);
        self.matches = (0..self.list.len())
            .filter(|&index| {
                let command = &self.list[index];
                fold(&command.label).contains(&wanted) || fold(&command.hint) == wanted
            })
            .collect();
        self.selected = 0;
    }

    /// The command selected.
    pub fn current(&self) -> Option<&Command> {
        self.list.get(*self.matches.get(self.selected)?)
    }
}
