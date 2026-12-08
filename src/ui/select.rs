//! The select of deck's forms, the same wherever one is: a choice whose options open in a list
//! under it, as a dropdown. Closed, ←→ step through the options, and Space, or a letter typed,
//! opens the list; open, what is typed narrows it by what the options say, ↑↓ PgUp PgDn Home End
//! go through it, Enter keeps the one lit, Tab keeps it too and goes on to the next choice, and
//! Esc lets what was typed go, then closes it as it was.

use cerne::text::fold;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use super::{Spot, fit_left, spans_width};
use crate::theme::Palette;

/// The options the list shows at most at once.
pub const ROWS: usize = 8;

/// An option: what it says and, muted beside it, what tells it apart.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: String,
    pub detail: String,
}

/// A select's list, open: what is typed, and the option lit, by its place among all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Open {
    pub typed: String,
    pub lit: usize,
}

/// What a key did to a select.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    /// Not the select's: its form's, as ↑↓ or Enter on one closed.
    Pass,
    /// The select's, the choice as it was.
    Took,
    /// This option chosen, by ←→ or Enter.
    Chose(usize),
    /// This option chosen by Tab, or Shift+Tab, which also go on to another choice.
    Next(usize),
}

impl Open {
    pub fn new(lit: usize) -> Self {
        Self {
            typed: String::new(),
            lit,
        }
    }

    /// The options that say what is typed, in their label or their detail, by their place.
    pub fn matches(&self, items: &[Item]) -> Vec<usize> {
        let wanted = fold(&self.typed);
        (0..items.len())
            .filter(|&at| {
                fold(&items[at].label).contains(&wanted)
                    || fold(&items[at].detail).contains(&wanted)
            })
            .collect()
    }

    /// The first match lit, when the one lit no longer matches.
    pub fn relit(&mut self, items: &[Item]) {
        let matches = self.matches(items);
        if !matches.contains(&self.lit)
            && let Some(&first) = matches.first()
        {
            self.lit = first;
        }
    }

    /// The match `step` matches away from the one lit, stopping at the ends.
    fn step(&mut self, items: &[Item], step: isize) {
        let matches = self.matches(items);
        let Some(last) = matches.len().checked_sub(1) else {
            return;
        };
        let at = matches.iter().position(|&at| at == self.lit).unwrap_or(0);
        let next = (at as isize).saturating_add(step).clamp(0, last as isize);
        self.lit = matches[next as usize];
    }

    /// The one to keep: the one lit, or the first match when it matches no more.
    fn kept(&self, items: &[Item]) -> Option<usize> {
        let matches = self.matches(items);
        if matches.contains(&self.lit) {
            Some(self.lit)
        } else {
            matches.first().copied()
        }
    }
}

/// What `key` does to a select of `items` whose choice is `chosen`, its list `open` or not.
pub fn key(open: &mut Option<Open>, chosen: usize, items: &[Item], key: KeyEvent) -> Did {
    let words = key
        .modifiers
        .intersects(KeyModifiers::ALT | KeyModifiers::CONTROL);
    let Some(list) = open.as_mut() else {
        return match key.code {
            KeyCode::Left | KeyCode::Right if !items.is_empty() => {
                let len = items.len();
                Did::Chose(if key.code == KeyCode::Right {
                    (chosen + 1) % len
                } else {
                    (chosen + len - 1) % len
                })
            }
            KeyCode::Char(' ') => {
                *open = Some(Open::new(chosen));
                Did::Took
            }
            KeyCode::Char(c) if !words => {
                let mut list = Open::new(chosen);
                list.typed.push(c);
                list.relit(items);
                *open = Some(list);
                Did::Took
            }
            _ => Did::Pass,
        };
    };
    match key.code {
        KeyCode::Esc if !list.typed.is_empty() => list.typed.clear(),
        KeyCode::Esc => *open = None,
        KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab => {
            let kept = list.kept(items);
            // Enter with nothing matching keeps the list, to type something else.
            if kept.is_none() && key.code == KeyCode::Enter {
                return Did::Took;
            }
            *open = None;
            return match (kept, key.code) {
                (Some(at), KeyCode::Enter) => Did::Chose(at),
                (Some(at), _) => Did::Next(at),
                (None, _) => Did::Pass,
            };
        }
        KeyCode::Up => list.step(items, -1),
        KeyCode::Down => list.step(items, 1),
        KeyCode::PageUp => list.step(items, -(ROWS as isize)),
        KeyCode::PageDown => list.step(items, ROWS as isize),
        KeyCode::Home => list.step(items, isize::MIN),
        KeyCode::End => list.step(items, isize::MAX),
        KeyCode::Backspace if words => list.typed.clear(),
        KeyCode::Backspace => {
            list.typed.pop();
        }
        KeyCode::Char(c) if !words => {
            list.typed.push(c);
            list.relit(items);
        }
        // The list keeps the keys while it is open.
        _ => {}
    }
    Did::Took
}

/// A choice the arrows step, as its line shows it: between them while it is lit, spaces in their
/// place otherwise, to keep its place.
pub fn stepped(text: &str, lit: bool, p: &Palette) -> Vec<Span<'static>> {
    let (left, right) = if lit { ("‹ ", " ›") } else { ("  ", "  ") };
    let arrows = Style::new().fg(p.accent).bold();
    vec![
        Span::styled(left, arrows),
        Span::styled(text.to_string(), Style::new().fg(p.fg).bold()),
        Span::styled(right, arrows),
    ]
}

/// A select's value on its choice's line: as `stepped`, and ▾, which says it opens, right after
/// it.
pub fn value(text: &str, lit: bool, p: &Palette) -> Vec<Span<'static>> {
    let mut spans = stepped(text, lit, p);
    if lit {
        spans.push(Span::styled(" ▾", Style::new().fg(p.accent).bold()));
    } else {
        spans.insert(2, Span::styled(" ▾", p.muted()));
    }
    spans
}

/// The list of an open select, `width` wide, in a box: on its top edge what is typed and how many
/// options match; inside, the matches around the one lit, the choice it had marked ✓, and how
/// many more there are above and below; on its bottom edge its keys. Each line with the option it
/// shows, for a click to choose it.
pub fn list(
    open: &Open,
    items: &[Item],
    chosen: usize,
    width: usize,
    p: &Palette,
) -> Vec<(Line<'static>, Option<usize>)> {
    let frame = Style::new().fg(p.accent);
    let inner = width.saturating_sub(4);
    let matches = open.matches(items);
    let mut lines = Vec::new();
    // The top edge: what is typed, and how many match.
    let mut top = vec![Span::styled("╭─ ", frame)];
    if open.typed.is_empty() {
        top.push(Span::styled(
            "digite para filtrar",
            p.muted().add_modifier(Modifier::ITALIC),
        ));
    } else {
        top.extend([
            Span::styled("/ ", Style::new().fg(p.accent).bold()),
            Span::styled(open.typed.clone(), Style::new().fg(p.fg)),
            Span::styled("█", frame),
        ]);
    }
    let count = format!(" {} de {} ", matches.len(), items.len());
    let fill = width.saturating_sub(spans_width(&top) + 1 + count.width() + 2);
    top.extend([
        Span::styled(format!(" {}", "─".repeat(fill)), frame),
        Span::styled(count, p.muted()),
        Span::styled("─╮", frame),
    ]);
    lines.push((Line::from(top), None));
    // A line inside the box: its spans, padded to the edge.
    let boxed = |spans: Vec<Span<'static>>, lit: bool| {
        let pad = " ".repeat(inner.saturating_sub(spans_width(&spans)));
        let mut inside = spans;
        inside.push(Span::raw(pad));
        if lit {
            inside = inside
                .into_iter()
                .map(|span| {
                    let style = span.style.bg(p.selection);
                    span.style(style)
                })
                .collect();
        }
        let mut line = vec![Span::styled("│ ", frame)];
        line.extend(inside);
        line.push(Span::styled(" │", frame));
        Line::from(line)
    };
    let at = matches.iter().position(|&at| at == open.lit).unwrap_or(0);
    let start = (at + 1).saturating_sub(ROWS);
    let end = (start + ROWS).min(matches.len());
    let shown = &matches[start..end];
    if start > 0 {
        let more = format!("  ↑ mais {start}");
        lines.push((boxed(vec![Span::styled(more, p.muted())], false), None));
    }
    if matches.is_empty() {
        let none = format!("nenhuma opção com «{}»", open.typed);
        lines.push((boxed(vec![Span::styled(none, p.muted())], false), None));
    }
    let label_width = shown
        .iter()
        .map(|&at| items[at].label.width() + 2)
        .max()
        .unwrap_or(0)
        .min(inner * 2 / 3);
    for &at in shown {
        let item = &items[at];
        let lit = at == open.lit;
        let current = at == chosen;
        let style = if lit {
            Style::new().fg(p.accent).bold()
        } else if current {
            Style::new().fg(p.fg).bold()
        } else {
            Style::new().fg(p.fg)
        };
        let check = if current { " ✓" } else { "" };
        let label = fit_left(&item.label, label_width.saturating_sub(check.width()));
        let pad = " ".repeat(label_width.saturating_sub(label.width() + check.width()));
        let room = inner.saturating_sub(2 + label_width + 2);
        let spans = vec![
            Span::styled(if lit { "› " } else { "  " }, Style::new().fg(p.accent)),
            Span::styled(label, style),
            Span::styled(check, Style::new().fg(p.green).bold()),
            Span::raw(pad),
            Span::raw("  "),
            Span::styled(fit_left(&item.detail, room), p.muted()),
        ];
        lines.push((boxed(spans, lit), Some(at)));
    }
    if end < matches.len() {
        let more = format!("  ↓ mais {}", matches.len() - end);
        lines.push((boxed(vec![Span::styled(more, p.muted())], false), None));
    }
    // The bottom edge: the list's keys.
    let keys = fit_left(
        "↑↓ escolhe · enter mantém · esc fecha",
        width.saturating_sub(6),
    );
    let fill = width.saturating_sub(3 + keys.width() + 2);
    lines.push((
        Line::from(vec![
            Span::styled("╰─ ", frame),
            Span::styled(keys, p.muted()),
            Span::styled(format!(" {}╯", "─".repeat(fill)), frame),
        ]),
        None,
    ));
    lines
}

/// The list of an open select over the screen, as a dropdown: from `anchor`, where its value
/// begins on its choice's line, under that line, or over it where there is no room under; as wide
/// as its options ask, and moved left where the screen ends. Its options, for a click.
pub fn overlay(
    frame: &mut Frame,
    anchor: (u16, u16),
    open: &Open,
    items: &[Item],
    chosen: usize,
    p: &Palette,
) -> Vec<(Rect, Spot)> {
    let screen = frame.area();
    // The box's edges, the marks and the gap between label and detail: 10 columns.
    let wide = items
        .iter()
        .map(|item| item.label.width() + item.detail.width())
        .max()
        .unwrap_or(0)
        + 10;
    // Room for its keys on its bottom edge, at least.
    let width = u16::try_from(wide.clamp(44, 76))
        .unwrap_or(76)
        .min(screen.width);
    let lines = list(open, items, chosen, usize::from(width), p);
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .min(screen.height);
    let (x, y) = anchor;
    let x = x.min(screen.right().saturating_sub(width));
    let y = if y + 1 + height <= screen.bottom() {
        y + 1
    } else {
        y.saturating_sub(height).max(screen.y)
    };
    let area = Rect::new(x, y, width, height);
    let spots = lines
        .iter()
        .zip(y..area.bottom())
        .filter_map(|((_, at), row)| Some((Rect::new(x, row, width, 1), Spot::Choice((*at)?))))
        .collect();
    // Raised over what it covers.
    frame.render_widget(Clear, area);
    frame
        .buffer_mut()
        .set_style(area, Style::new().fg(p.fg).bg(p.raised));
    let lines: Vec<Line> = lines.into_iter().map(|(line, _)| line).collect();
    frame.render_widget(Paragraph::new(lines), area);
    spots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(labels: &[&str]) -> Vec<Item> {
        labels
            .iter()
            .map(|label| Item {
                label: (*label).into(),
                detail: format!("{}-slug", label.to_lowercase()),
            })
            .collect()
    }

    fn press(open: &mut Option<Open>, chosen: usize, items: &[Item], code: KeyCode) -> Did {
        key(open, chosen, items, KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn closed_the_arrows_step_and_space_or_a_letter_opens_it() {
        let items = options(&["Faturamento", "Financeiro", "Portal"]);
        let mut open = None;
        assert_eq!(press(&mut open, 0, &items, KeyCode::Left), Did::Chose(2));
        assert_eq!(press(&mut open, 2, &items, KeyCode::Right), Did::Chose(0));
        // ↑↓ and Enter are the form's while it is closed.
        for code in [KeyCode::Up, KeyCode::Down, KeyCode::Enter, KeyCode::Esc] {
            assert_eq!(press(&mut open, 0, &items, code), Did::Pass);
        }
        assert_eq!(press(&mut open, 1, &items, KeyCode::Char(' ')), Did::Took);
        assert_eq!(open, Some(Open::new(1)));
        // A letter opens it narrowed, the first match lit when the choice does not match.
        let mut open = None;
        press(&mut open, 0, &items, KeyCode::Char('p'));
        assert_eq!(open.as_ref().unwrap().lit, 2);
    }

    #[test]
    fn open_it_narrows_goes_through_keeps_and_closes_as_it_was() {
        let items = options(&["Faturamento", "Financeiro", "Financiamento", "Portal"]);
        let mut open = Some(Open::new(0));
        for c in "finan".chars() {
            press(&mut open, 0, &items, KeyCode::Char(c));
        }
        let list = open.as_ref().unwrap();
        assert_eq!((list.matches(&items), list.lit), (vec![1, 2], 1));
        // ↓ goes on and stops at the last; ↑ back.
        press(&mut open, 0, &items, KeyCode::Down);
        press(&mut open, 0, &items, KeyCode::Down);
        assert_eq!(open.as_ref().unwrap().lit, 2);
        // Esc lets the typed go first, keeping the one lit; then closes it, choosing nothing.
        press(&mut open, 0, &items, KeyCode::Esc);
        assert_eq!(
            open,
            Some(Open {
                typed: String::new(),
                lit: 2
            })
        );
        assert_eq!(press(&mut open, 0, &items, KeyCode::Esc), Did::Took);
        assert_eq!(open, None);
        // Enter keeps the one lit; Tab too, and goes on.
        let mut open = Some(Open::new(3));
        assert_eq!(press(&mut open, 0, &items, KeyCode::Enter), Did::Chose(3));
        assert_eq!(open, None);
        let mut open = Some(Open::new(1));
        assert_eq!(press(&mut open, 0, &items, KeyCode::Tab), Did::Next(1));
        // Nothing matching: Enter keeps the list open, to type something else.
        let mut open = Some(Open {
            typed: "zzz".into(),
            lit: 0,
        });
        assert_eq!(press(&mut open, 0, &items, KeyCode::Enter), Did::Took);
        assert!(open.is_some());
        // The detail matches too, accents aside.
        let list = Open {
            typed: "portal-sl".into(),
            lit: 0,
        };
        assert_eq!(list.matches(&items), vec![3]);
        let accented = options(&["Integrações"]);
        let list = Open {
            typed: "integracoes".into(),
            lit: 0,
        };
        assert_eq!(list.matches(&accented), vec![0]);
    }

    #[test]
    fn the_list_says_what_is_typed_how_many_match_and_what_is_beyond() {
        let names: Vec<String> = (1..=12).map(|n| format!("Board {n:02}")).collect();
        let items = options(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let palette = crate::theme::palette(&crate::theme::THEMES[0], true);
        let open = Open {
            typed: "board".into(),
            lit: 10,
        };
        let lines = list(&open, &items, 3, 60, &palette);
        let text: Vec<String> = lines
            .iter()
            .map(|(line, _)| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect();
        assert!(
            text[0].contains("/ board█") && text[0].contains("12 de 12"),
            "{text:?}"
        );
        assert!(text[1].contains("↑ mais 3"), "{text:?}");
        assert!(
            text.iter().any(|line| line.contains("› Board 11")),
            "{text:?}"
        );
        assert!(
            text.iter().any(|line| line.contains("↓ mais 1")),
            "{text:?}"
        );
        assert!(text.last().unwrap().contains("esc fecha"), "{text:?}");
        // Every line as wide as the box, and the options' lines with the option they show.
        assert!(
            lines.iter().all(|(line, _)| spans_width(&line.spans) == 60),
            "{text:?}"
        );
        let shown: Vec<usize> = lines.iter().filter_map(|(_, at)| *at).collect();
        assert_eq!(shown, (3..=10).collect::<Vec<_>>());
    }
}
