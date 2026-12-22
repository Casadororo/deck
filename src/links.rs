//! Browser links or terminal hyperlinks, chosen independently on each machine.
use std::io::{self, Write};

use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::{
    cursor::MoveTo,
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{Clear, ClearType},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Browser,
    Terminal,
}
impl Mode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "browser" => Some(Self::Browser),
            "terminal" => Some(Self::Terminal),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Browser => "browser",
            Self::Terminal => "terminal",
        }
    }
}

/// Whether it is a web link, fit to hand to a browser or a terminal.
pub fn web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(char::is_control)
}

fn hyperlink(url: &str) -> Result<String, String> {
    if !web(url) {
        return Err("link inválido para abrir no terminal".into());
    }
    Ok(format!(
        "\x1b]8;;{url}\x1b\\Abrir no navegador local\x1b]8;;\x1b\\"
    ))
}

/// One URL at a time, without ellipses; OSC 8 keeps the target whole at any width.
/// Mouse reporting is disabled so the terminal can handle Ctrl+click itself.
pub fn show<B: Backend>(terminal: &mut Terminal<B>, links: &[String]) -> Result<(), String>
where
    B::Error: std::fmt::Display,
{
    let encoded: Vec<_> = links
        .iter()
        .map(|url| hyperlink(url))
        .collect::<Result<_, _>>()?;
    if links.is_empty() {
        return Ok(());
    }
    let mut out = io::stdout();
    execute!(out, DisableMouseCapture).map_err(|e| e.to_string())?;
    let result = (|| -> io::Result<()> {
        let mut selected = 0;
        loop {
            let size = terminal
                .size()
                .map_err(|e| io::Error::other(e.to_string()))?;
            execute!(out, Clear(ClearType::All), MoveTo(0, 0))?;
            writeln!(out, "Links — {}/{}\r", selected + 1, links.len())?;
            writeln!(out, "Ctrl+clique no link · ↑↓ troca · Esc volta\r")?;
            write!(out, "{}\r\n\r\n", encoded[selected])?;
            // The full URL remains available as plain text for terminal URL detection too.
            // Keep the instruction and clickable label on screen even for very long URLs.
            let max = usize::from(size.width) * usize::from(size.height.saturating_sub(5));
            if links[selected].len() <= max {
                write!(out, "{}", links[selected])?;
            }
            out.flush()?;
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => break,
                    KeyCode::Down | KeyCode::Right | KeyCode::Char('j') => {
                        selected = (selected + 1).min(links.len() - 1)
                    }
                    KeyCode::Up | KeyCode::Left | KeyCode::Char('k') => {
                        selected = selected.saturating_sub(1)
                    }
                    _ => continue,
                },
                Event::Resize(..) => {}
                _ => continue,
            }
        }
        Ok(())
    })();
    let restored = execute!(out, EnableMouseCapture)
        .map_err(|e| e.to_string())
        .and_then(|()| terminal.clear().map_err(|e| e.to_string()));
    result.map_err(|e| e.to_string()).and(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_keep_the_full_target_and_reject_terminal_commands() {
        let url = format!("https://example.org/{}", "long/".repeat(200));
        assert!(hyperlink(&url).unwrap().contains(&url));
        for bad in [
            "file:///tmp/a",
            "https://example.org/\x1b]52;c;x\x07",
            "https://x/\n",
        ] {
            assert!(hyperlink(bad).is_err());
        }
        assert_eq!(Mode::default(), Mode::Browser);
        assert_eq!(Mode::parse("terminal"), Some(Mode::Terminal));
        assert_eq!(Mode::parse("bad"), None);
    }
}
