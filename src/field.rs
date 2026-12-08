//! Text being written, edited as Claude Code's prompt edits it: the cursor anywhere in it, the
//! arrows by character and, with Alt or Ctrl, by word; Ctrl+A and Ctrl+E (or Home and End) to the
//! line's start and end; Backspace, Alt+Backspace or Ctrl+W, Ctrl+U and Ctrl+K to take a character,
//! a word, or the line before or after the cursor.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Style;
use ratatui::text::Span;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub text: String,
    /// Where the cursor is, in bytes, always at a character's start.
    pub cursor: usize,
}

impl Field {
    /// `text`, the cursor at its end.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            cursor: text.len(),
        }
    }

    /// What the key does to the text, and whether it was one of the field's keys. With `lines`,
    /// Enter writes a new line and ↑ ↓ go between them.
    pub fn key(&mut self, key: KeyEvent, lines: bool) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('a') if ctrl => self.cursor = self.line_start(),
            KeyCode::Char('e') if ctrl => self.cursor = self.line_end(),
            KeyCode::Char('b') if ctrl => self.cursor = self.before(),
            KeyCode::Char('f') if ctrl => self.cursor = self.after(),
            KeyCode::Char('w') if ctrl => self.take(self.word_left(), self.cursor),
            KeyCode::Char('u') if ctrl => self.take(self.line_start(), self.cursor),
            KeyCode::Char('k') if ctrl => self.take(self.cursor, self.line_end()),
            KeyCode::Char('d') if ctrl => self.take(self.cursor, self.after()),
            KeyCode::Char('b') if alt => self.cursor = self.word_left(),
            KeyCode::Char('f') if alt => self.cursor = self.word_right(),
            KeyCode::Char('d') if alt => self.take(self.cursor, self.word_right()),
            KeyCode::Char(_) if ctrl || alt => return false,
            KeyCode::Char(c) => self.insert(c),
            KeyCode::Backspace if ctrl || alt => self.take(self.word_left(), self.cursor),
            KeyCode::Backspace => self.take(self.before(), self.cursor),
            KeyCode::Delete => self.take(self.cursor, self.after()),
            KeyCode::Left if ctrl || alt => self.cursor = self.word_left(),
            KeyCode::Right if ctrl || alt => self.cursor = self.word_right(),
            KeyCode::Left => self.cursor = self.before(),
            KeyCode::Right => self.cursor = self.after(),
            KeyCode::Home => self.cursor = self.line_start(),
            KeyCode::End => self.cursor = self.line_end(),
            KeyCode::Up if lines => self.cursor = self.line_beside(false),
            KeyCode::Down if lines => self.cursor = self.line_beside(true),
            KeyCode::Enter if lines => self.insert('\n'),
            _ => return false,
        }
        true
    }

    pub fn insert(&mut self, c: char) {
        self.text.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    /// The text's spans, the cursor's character (a space at the end) in `cursor`.
    pub fn spans(&self, style: Style, cursor: Style) -> Vec<Span<'static>> {
        let (before, rest) = self.text.split_at(self.cursor);
        let mut chars = rest.chars();
        let at = chars.next().filter(|c| *c != '\n');
        let after = if at.is_some() { chars.as_str() } else { rest };
        vec![
            Span::styled(before.to_string(), style),
            Span::styled(at.unwrap_or(' ').to_string(), cursor),
            Span::styled(after.to_string(), style),
        ]
    }

    fn take(&mut self, from: usize, to: usize) {
        self.text.replace_range(from..to, "");
        self.cursor = from;
    }

    fn before(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(at, _)| at)
    }

    fn after(&self) -> usize {
        self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }

    /// The start of the word before the cursor, past the spaces before it.
    fn word_left(&self) -> usize {
        let mut at = self.cursor;
        let chars: Vec<(usize, char)> = self.text[..self.cursor].char_indices().collect();
        let mut chars = chars.into_iter().rev().peekable();
        while let Some(&(i, c)) = chars.peek() {
            if c.is_alphanumeric() {
                break;
            }
            at = i;
            chars.next();
        }
        while let Some(&(i, c)) = chars.peek() {
            if !c.is_alphanumeric() {
                break;
            }
            at = i;
            chars.next();
        }
        at
    }

    /// The end of the word after the cursor, past the spaces before it.
    fn word_right(&self) -> usize {
        let mut at = self.cursor;
        let mut chars = self.text[self.cursor..].chars().peekable();
        while let Some(&c) = chars.peek().filter(|c| !c.is_alphanumeric()) {
            at += c.len_utf8();
            chars.next();
        }
        while let Some(&c) = chars.peek().filter(|c| c.is_alphanumeric()) {
            at += c.len_utf8();
            chars.next();
        }
        at
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor].rfind('\n').map_or(0, |at| at + 1)
    }

    fn line_end(&self) -> usize {
        self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |at| self.cursor + at)
    }

    /// The same column of the line under the cursor's (`down`) or over it, as far as it goes.
    fn line_beside(&self, down: bool) -> usize {
        let start = self.line_start();
        let column = self.text[start..self.cursor].chars().count();
        let (from, to) = if down {
            let end = self.line_end();
            if end == self.text.len() {
                return end;
            }
            let from = end + 1;
            let to = self.text[from..]
                .find('\n')
                .map_or(self.text.len(), |at| from + at);
            (from, to)
        } else {
            if start == 0 {
                return 0;
            }
            let to = start - 1;
            let from = self.text[..to].rfind('\n').map_or(0, |at| at + 1);
            (from, to)
        };
        self.text[from..to]
            .char_indices()
            .nth(column)
            .map_or(to, |(at, _)| from + at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn typed(field: &mut Field, text: &str) {
        for c in text.chars() {
            field.key(key(KeyCode::Char(c), KeyModifiers::NONE), false);
        }
    }

    #[test]
    fn edits_as_claude_codes_prompt() {
        let none = KeyModifiers::NONE;
        let mut field = Field::default();
        typed(&mut field, "corrige o boleto vencido");
        // Alt+Backspace and Ctrl+W take the word before the cursor.
        field.key(key(KeyCode::Backspace, KeyModifiers::ALT), false);
        assert_eq!(field.text, "corrige o boleto ");
        field.key(key(KeyCode::Char('w'), KeyModifiers::CONTROL), false);
        assert_eq!((field.text.as_str(), field.cursor), ("corrige o ", 10));
        // The cursor goes anywhere, and what is typed goes there.
        field.key(key(KeyCode::Left, KeyModifiers::ALT), false);
        field.key(key(KeyCode::Left, KeyModifiers::ALT), false);
        typed(&mut field, "só ");
        assert_eq!(field.text, "só corrige o ");
        field.key(key(KeyCode::Char('e'), KeyModifiers::CONTROL), false);
        typed(&mut field, "título");
        field.key(key(KeyCode::Home, none), false);
        field.key(key(KeyCode::Right, KeyModifiers::ALT), false);
        field.key(key(KeyCode::Char('k'), KeyModifiers::CONTROL), false);
        assert_eq!(field.text, "só");
        field.key(key(KeyCode::Char('u'), KeyModifiers::CONTROL), false);
        assert_eq!((field.text.as_str(), field.cursor), ("", 0));
        // Without lines, Enter is not the field's.
        assert!(!field.key(key(KeyCode::Enter, none), false));
    }

    #[test]
    fn goes_between_lines_where_there_are() {
        let none = KeyModifiers::NONE;
        let mut field = Field::new("título\ndescrição longa");
        field.key(key(KeyCode::Up, none), true);
        assert_eq!(&field.text[field.line_start()..field.cursor], "título");
        field.key(key(KeyCode::Char('a'), KeyModifiers::CONTROL), true);
        field.key(key(KeyCode::Down, none), true);
        typed(&mut field, "a ");
        assert_eq!(field.text, "título\na descrição longa");
        field.key(key(KeyCode::End, none), true);
        field.key(key(KeyCode::Enter, none), true);
        typed(&mut field, "fim");
        assert_eq!(field.text, "título\na descrição longa\nfim");
        // The cursor shows on its character, or after the text.
        let spans = field.spans(Style::new(), Style::new());
        assert_eq!(spans[1].content, " ");
        field.key(key(KeyCode::Home, none), true);
        assert_eq!(field.spans(Style::new(), Style::new())[1].content, "f");
    }
}
