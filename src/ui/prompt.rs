//! A prompt written in a box where the footer was, as Claude Code's prompt is written: Enter sends
//! it, Alt+Enter or Shift+Enter breaks the line and ↑↓ go between its lines, what is pasted keeps
//! its lines, and it wraps between words where the box ends. Ctrl+S puts it away, for the box to
//! open with it again; Esc lets it go. What it is sent to, and what is chosen with it, is the tab's:
//! it draws them around the box and does what the keys say.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use super::{pad, truncate_line};
use crate::field::Field;
use crate::theme::Palette;

/// How many lines of the prompt the box shows at once.
const ROWS: usize = 6;

/// What a key did to the prompt; what follows is the tab's.
#[derive(Debug, PartialEq)]
pub enum Did {
    Send,
    /// Ctrl+S: the box closes, the prompt kept for it to open with again.
    Keep,
    /// Esc: the box closes, the prompt let go.
    Drop,
    /// Written, or the cursor moved.
    Wrote,
    /// Not one of the prompt's keys.
    Nothing,
}

pub fn key(prompt: &mut Field, key: KeyEvent) -> Did {
    match key.code {
        KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => Did::Keep,
        KeyCode::Esc => Did::Drop,
        KeyCode::Enter
            if key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) =>
        {
            prompt.insert('\n');
            Did::Wrote
        }
        KeyCode::Enter => Did::Send,
        _ if prompt.key(key, true) => Did::Wrote,
        _ => Did::Nothing,
    }
}

/// What is pasted, at the cursor, its lines kept.
pub fn paste(prompt: &mut Field, text: &str) {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for c in text.chars().filter(|c| !c.is_control() || *c == '\n') {
        prompt.insert(c);
    }
}

/// The box, `width` wide: each line written, the first after `> `, wrapped where the box ends as
/// Claude Code's prompt wraps, between words when it can; at most ROWS of them, the cursor's
/// among them, and the cursor shown while the prompt has the keys. Empty, it shows `placeholder`;
/// its top edge says `title`, when it has one, and its bottom edge its keys, Enter's as `send`.
pub(super) fn lines(
    prompt: &Field,
    focused: bool,
    placeholder: &str,
    send: &str,
    title: Option<&str>,
    width: usize,
    p: &Palette,
) -> Vec<Line<'static>> {
    let frame = Style::new()
        .fg(if focused { p.accent } else { p.fg })
        .add_modifier(Modifier::DIM);
    let inner = width.saturating_sub(4);
    let cursor = Style::new().fg(p.bg).bg(p.accent);
    let accent = Style::new().fg(p.accent).bold();
    let room = inner.saturating_sub(3);
    let mut rows: Vec<Line<'static>> = Vec::new();
    let mut at = 0;
    let mut cursor_row = 0;
    for line in prompt.text.split('\n') {
        let pieces = wrap(line, room);
        let last = pieces.len() - 1;
        for (piece, (from, to)) in pieces.into_iter().enumerate() {
            let cursor_at = prompt.cursor.checked_sub(at + from);
            let here = cursor_at.is_some_and(|c| at + from + c <= at + to)
                && (prompt.cursor < at + to || piece == last);
            let lead = if rows.is_empty() { "> " } else { "  " };
            let mut spans = vec![Span::styled(lead, accent)];
            let text = line[from..to].to_string();
            if here && focused {
                let field = Field {
                    text,
                    cursor: prompt.cursor - at - from,
                };
                spans.extend(field.spans(Style::new(), cursor));
            } else {
                spans.push(Span::raw(text));
            }
            if here {
                cursor_row = rows.len();
            }
            if prompt.text.is_empty() {
                spans.push(Span::styled(placeholder.to_string(), p.muted()));
            }
            let mut shown = Line::from(spans);
            truncate_line(&mut shown, inner);
            rows.push(shown);
        }
        at += line.len() + 1;
    }
    let first = (cursor_row + 1).saturating_sub(ROWS);
    let top = match title {
        Some(title) => {
            let title = format!(" {title} ");
            let rest = width.saturating_sub(3 + title.width());
            let mut top = Line::from(vec![
                Span::styled("╭─", frame),
                Span::styled(title, accent),
                Span::styled(format!("{}╮", "─".repeat(rest)), frame),
            ]);
            truncate_line(&mut top, width);
            top
        }
        None => Line::styled(format!("╭{}╮", "─".repeat(width.saturating_sub(2))), frame),
    };
    let mut lines = vec![top];
    lines.extend(rows.into_iter().skip(first).take(ROWS).map(|row| {
        let mut line = vec![Span::styled("│ ", frame)];
        line.extend(pad(row.spans, inner));
        line.push(Span::styled(" │", frame));
        Line::from(line)
    }));
    // The box's own keys in its bottom edge, the same in every tab; the tab's go under it.
    let keys = format!(" enter {send} · ctrl+s guarda · esc cancela ");
    let rest = width.saturating_sub(3 + keys.width());
    let mut bottom = Line::from(vec![
        Span::styled("╰─", frame),
        Span::styled(keys, p.muted()),
        Span::styled(format!("{}╯", "─".repeat(rest)), frame),
    ]);
    truncate_line(&mut bottom, width);
    lines.push(bottom);
    lines
}

/// Where `line` breaks to fit `room` columns, as byte ranges: after the last space that fits, or
/// where the room ends when a word is longer than it. An empty line is one empty range.
pub(super) fn wrap(line: &str, room: usize) -> Vec<(usize, usize)> {
    let room = room.max(1);
    let mut pieces = Vec::new();
    let mut start = 0;
    loop {
        let (mut used, mut end, mut space) = (0, start, None);
        for (at, c) in line[start..].char_indices() {
            let width = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
            if used + width > room {
                break;
            }
            used += width;
            end = start + at + c.len_utf8();
            if c == ' ' {
                space = Some(end);
            }
        }
        if end == line.len() {
            pieces.push((start, end));
            return pieces;
        }
        // A character wider than the room still takes a row of its own.
        if end == start {
            end += line[start..].chars().next().map_or(1, char::len_utf8);
        }
        let cut = space.filter(|&cut| cut > start).unwrap_or(end);
        pieces.push((start, cut));
        start = cut;
    }
}
