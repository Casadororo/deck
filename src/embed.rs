//! An agent's real Claude Code inside deck, like a page in an iframe: `claude attach` runs in a
//! pseudo-terminal of its own, a terminal emulator keeps its screen, and deck draws that screen
//! in a pane. The keys go to it as a terminal would send them; the session keeps running when
//! the pane closes, as it does when `claude attach` exits anywhere.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::agy::Provider;

/// Lines kept above the screen, for the mouse wheel to scroll back to.
const SCROLLBACK: usize = 2000;
/// Maximum time to buffer bytes inside a DEC Mode 2026 synchronized update before forcing a flush.
const SYNC_MAX_WAIT: Duration = Duration::from_millis(50);
/// Maximum buffered bytes inside a DEC Mode 2026 synchronized update before forcing a flush.
const SYNC_MAX_BYTES: usize = 256 * 1024;
const SYNC_BEGIN: &[u8] = b"\x1b[?2026h";
const SYNC_END: &[u8] = b"\x1b[?2026l";

pub struct Embed {
    /// Which agent CLI runs in this terminal pane.
    pub provider: Provider,
    /// Account directory (`~/.claude*` or `~/.gemini/antigravity-cli*`) this pane belongs to.
    pub dir: PathBuf,
    /// The agent's session: what `claude attach` or `agy --conversation` took.
    pub id: String,
    pub name: String,
    /// The keys go to the agent; without focus they go to deck, and the pane only shows.
    pub focused: bool,
    /// Whether the user interacted with (or explicitly opened) this pane: used so deck keeps live
    /// `agy` conversations alive in the background when switching to another conversation.
    pub touched: bool,
    /// On Windows ConPTY, `claude` and `agy` both support bracketed paste even before `?2004h` is
    /// observed or if ConPTY filters the mode toggle, so multiline pastes never submit on Enter.
    assume_bracketed_paste: bool,
    parser: vt100::Parser<Replies>,
    /// Buffers DEC Mode 2026 synchronized frames from the child so `vt100` never exposes a
    /// half-drawn screen or mid-redraw cursor position.
    sync: SyncBuffer,
    output: Receiver<Vec<u8>>,
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    /// `claude attach`, until the pane closes and a thread of its own ends and reaps it.
    child: Option<Box<dyn Child + Send + Sync>>,
    /// Why the agent's terminal closed, once it did.
    pub ended: Option<String>,
    /// When the program started, in seconds since the epoch.
    pub since: u64,
    /// Since when the terminal is a column narrower than the pane, to claim the pane's size back
    /// (`claim`); the next `resize` after `CLAIM` gives the column back.
    claimed: Option<Instant>,
}

/// How long the terminal stays a column narrower when the pane claims its size: time for the
/// program to read the new size and tell its session.
const CLAIM: Duration = Duration::from_millis(200);

#[derive(Default)]
struct SyncBuffer {
    buf: Vec<u8>,
    since: Option<Instant>,
}

impl SyncBuffer {
    /// Feeds `chunk` through the DEC 2026 filter, passing complete chunks or synchronized frames
    /// to `parser`. Returns true when `parser` processed new bytes.
    fn push(&mut self, chunk: &[u8], now: Instant, parser: &mut vt100::Parser<Replies>) -> bool {
        if self.since.is_none() && find_bytes(chunk, SYNC_BEGIN).is_none() {
            parser.process(chunk);
            return !chunk.is_empty();
        }
        let mut processed = false;
        self.buf.extend_from_slice(chunk);
        loop {
            if self.since.is_none() {
                if let Some(at) = find_bytes(&self.buf, SYNC_BEGIN) {
                    if at > 0 {
                        parser.process(&self.buf[..at]);
                        processed = true;
                    }
                    self.buf.drain(..at + SYNC_BEGIN.len());
                    self.since = Some(now);
                } else {
                    if !self.buf.is_empty() {
                        parser.process(&self.buf);
                        self.buf.clear();
                        processed = true;
                    }
                    break;
                }
            }
            if let Some(end) = find_bytes(&self.buf, SYNC_END) {
                if end > 0 {
                    parser.process(&self.buf[..end]);
                    processed = true;
                }
                self.buf.drain(..end + SYNC_END.len());
                self.since = None;
            } else {
                break;
            }
        }
        processed |= self.flush_if_stale(now, parser);
        processed
    }

    /// Flushes a synchronized frame if the child did not close it within `SYNC_MAX_WAIT` or
    /// `SYNC_MAX_BYTES`, so a non-compliant child can never freeze the pane.
    fn flush_if_stale(&mut self, now: Instant, parser: &mut vt100::Parser<Replies>) -> bool {
        let stale = self
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= SYNC_MAX_WAIT)
            || self.buf.len() >= SYNC_MAX_BYTES;
        if stale && !self.buf.is_empty() {
            parser.process(&self.buf);
            self.buf.clear();
            self.since = None;
            true
        } else {
            false
        }
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// What the emulator answers back to the program: the questions a terminal must answer, or the
/// program waits for an answer that never comes. And whether it asked to hear when the pane gains
/// and loses the keys (`CSI ? 1004 h`), which the emulator does not keep.
#[derive(Default)]
struct Replies {
    out: Vec<u8>,
    focus_events: bool,
}

impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        _second: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        match (first, c, params.first().and_then(|param| param.first())) {
            // Primary device attributes: a VT220 with ANSI colors, as tmux says.
            (None, 'c', None | Some(0)) => self.out.extend_from_slice(b"\x1b[?62;22c"),
            // Secondary device attributes.
            (Some(b'>'), 'c', _) => self.out.extend_from_slice(b"\x1b[>1;10;0c"),
            // Device status, and where the cursor is.
            (None, 'n', Some(5)) => self.out.extend_from_slice(b"\x1b[0n"),
            (None, 'n', Some(6)) => {
                let (row, col) = screen.cursor_position();
                self.out
                    .extend_from_slice(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
            }
            (Some(b'?'), 'h' | 'l', _) if params.contains(&[1004].as_slice()) => {
                self.focus_events = c == 'h';
            }
            _ => {}
        }
    }
}

impl Embed {
    /// `claude <args>` in a terminal of `rows` x `cols`, in the Claude Code account of
    /// `claude_dir`: `claude attach <id>` for an agent, `claude agents` for an account.
    pub fn claude(
        args: &[&str],
        id: &str,
        name: &str,
        claude_dir: &Path,
        default_dir: bool,
        (rows, cols): (u16, u16),
    ) -> io::Result<Self> {
        let mut command = CommandBuilder::new("claude");
        command.args(args);
        // ~/.claude is the default; setting it explicitly would also move where ~/.claude.json
        // is read.
        if default_dir {
            command.env_remove("CLAUDE_CONFIG_DIR");
        } else {
            command.env("CLAUDE_CONFIG_DIR", claude_dir);
        }
        let mut embed = Self::spawn(command, id, name, (rows, cols))?;
        embed.dir = claude_dir.to_path_buf();
        embed.assume_bracketed_paste = cfg!(windows);
        Ok(embed)
    }

    /// `agy [--server] <args>` in a terminal of `rows` x `cols`, in the Antigravity directory
    /// `agy_dir` (and in `cwd` when given): `agy --server --conversation <id>` for a session,
    /// `agy --server agentview` for an account. Uses the detached shared `agy server` daemon when
    /// available so active turns survive closing or restarting deck.
    pub fn agy(
        args: &[&str],
        id: &str,
        name: &str,
        agy_dir: &Path,
        cwd: Option<&Path>,
        (rows, cols): (u16, u16),
    ) -> io::Result<Self> {
        let mut command = CommandBuilder::new("agy");
        if !args.contains(&"--server")
            && !args.contains(&"--no-server")
            && crate::agy::ensure_server("agy", agy_dir)
        {
            command.arg("--server");
        }
        command.args(args);
        crate::agy::apply_pty_env(&mut command, agy_dir);
        let mut embed = Self::spawn_in(command, id, name, cwd, (rows, cols))?;
        embed.provider = Provider::Agy;
        embed.dir = agy_dir.to_path_buf();
        embed.assume_bracketed_paste = cfg!(windows);
        Ok(embed)
    }

    /// Whether this pane hosts an individual `agy --conversation <id>` (as opposed to Claude
    /// Code's thin `claude attach` viewer or `agy agentview`).
    pub fn is_agy_conversation(&self) -> bool {
        self.provider == Provider::Agy && !self.id.starts_with("agents ")
    }

    pub fn spawn(
        command: CommandBuilder,
        id: &str,
        name: &str,
        size: (u16, u16),
    ) -> io::Result<Self> {
        Self::spawn_in(command, id, name, None, size)
    }

    fn spawn_in(
        mut command: CommandBuilder,
        id: &str,
        name: &str,
        cwd: Option<&Path>,
        (rows, cols): (u16, u16),
    ) -> io::Result<Self> {
        let (rows, cols) = (rows.max(2), cols.max(10));
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        if let Some(dir) = cwd.filter(|dir| dir.is_dir()) {
            command.cwd(dir);
        } else if let Ok(dir) = std::env::current_dir() {
            command.cwd(dir);
        }
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)?;
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        // The child has its own end; holding this one would keep the terminal open after it exits.
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        let (send, output) = channel();
        std::thread::Builder::new()
            .name("deck-agent".into())
            .spawn(move || {
                let mut chunk = [0u8; 16 * 1024];
                while let Ok(read @ 1..) = reader.read(&mut chunk) {
                    if send.send(chunk[..read].to_vec()).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            provider: Provider::Claude,
            dir: PathBuf::new(),
            id: id.to_string(),
            name: name.to_string(),
            focused: true,
            touched: false,
            assume_bracketed_paste: false,
            parser: vt100::Parser::new_with_callbacks(rows, cols, SCROLLBACK, Replies::default()),
            sync: SyncBuffer::default(),
            output,
            writer,
            master: pair.master,
            child: Some(child),
            ended: None,
            since: crate::scan::now(),
            claimed: None,
        })
    }

    /// Takes in what the program wrote since the last call and answers what it asked. True when
    /// the screen changed.
    pub fn pump(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        loop {
            match self.output.try_recv() {
                Ok(bytes) => {
                    changed |= self.sync.push(&bytes, now, &mut self.parser);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !self.sync.buf.is_empty() {
                        self.parser.process(&self.sync.buf);
                        self.sync.buf.clear();
                        self.sync.since = None;
                        changed = true;
                    }
                    if self.ended.is_none() {
                        let status = self.child.as_mut().map(|child| child.try_wait());
                        self.ended = Some(match status {
                            Some(Ok(Some(status))) if status.success() => "saiu".into(),
                            Some(Ok(Some(status))) => format!("saiu com {status}"),
                            _ => "o terminal fechou".into(),
                        });
                    }
                    break;
                }
            }
        }
        changed |= self.sync.flush_if_stale(now, &mut self.parser);
        let replies = std::mem::take(&mut self.parser.callbacks_mut().out);
        if !replies.is_empty() {
            self.write(&replies);
        }
        changed
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    /// The terminal follows the pane's size, and gets back the column a claim took.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let (rows, cols) = (rows.max(2), cols.max(10));
        let settled = self.claimed.is_some_and(|since| since.elapsed() >= CLAIM);
        if settled {
            self.claimed = None;
        } else if self.parser.screen().size() == (rows, cols) {
            return;
        }
        self.parser.screen_mut().set_size(rows, cols);
        let _ = self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
    }

    /// The pane's size, claimed back for its session: two decks attached to one session share
    /// its single screen, which takes the size of the last one that changed. A terminal set to
    /// the size it has tells the program nothing, so it goes a column narrower first, and
    /// `resize` gives the column back a moment later.
    fn claim(&mut self) {
        let (rows, cols) = self.parser.screen().size();
        let _ = self.master.resize(PtySize {
            rows,
            cols: cols - 1,
            pixel_width: 0,
            pixel_height: 0,
        });
        self.claimed = Some(Instant::now());
    }

    pub fn key(&mut self, key: KeyEvent) {
        let screen = self.parser.screen();
        let bytes = encode(key, screen.application_cursor());
        if !bytes.is_empty() {
            self.touched = true;
            // Typing goes back to the bottom, as in a terminal.
            self.parser.screen_mut().set_scrollback(0);
            self.write(&bytes);
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.touched = true;
        self.parser.screen_mut().set_scrollback(0);
        let bracketed = self.parser.screen().bracketed_paste() || self.assume_bracketed_paste;
        let bytes = format_paste(text, bracketed);
        self.write(&bytes);
    }

    /// The keys go to the agent, or back to deck; the program hears it when it asked to. Entering
    /// claims the pane's size, which a deck on another computer may have changed.
    pub fn focus(&mut self, on: bool) {
        if self.focused != on && self.parser.callbacks().focus_events {
            self.write(if on { b"\x1b[I" } else { b"\x1b[O" });
        }
        if on && !self.focused {
            self.claim();
        }
        self.focused = on;
    }

    /// A mouse event at `col`, `row` of the agent's screen. Claude Code asks for the mouse, and
    /// gets it as a terminal sends it; for a program that does not, the wheel goes back through
    /// the lines that left the top.
    pub fn mouse(&mut self, kind: MouseEventKind, modifiers: KeyModifiers, col: u16, row: u16) {
        let screen = self.parser.screen();
        let (mode, encoding) = (
            screen.mouse_protocol_mode(),
            screen.mouse_protocol_encoding(),
        );
        if mode != vt100::MouseProtocolMode::None {
            let bytes = encode_mouse(kind, modifiers, (col, row), mode, encoding);
            if !bytes.is_empty() {
                self.write(&bytes);
            }
            return;
        }
        let lines: isize = match kind {
            MouseEventKind::ScrollUp => 3,
            MouseEventKind::ScrollDown => -3,
            _ => return,
        };
        let screen = self.parser.screen_mut();
        let back = screen.scrollback().saturating_add_signed(lines);
        screen.set_scrollback(back);
    }

    fn write(&mut self, bytes: &[u8]) {
        if self
            .writer
            .write_all(bytes)
            .and_then(|()| self.writer.flush())
            .is_err()
            && self.ended.is_none()
        {
            self.ended = Some("o terminal fechou".into());
        }
    }
}

impl Drop for Embed {
    /// Only `claude attach` ends: the session goes on in the background.
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        // portable-pty sends SIGHUP and waits up to 200 ms before a SIGKILL: off the drawing.
        // Waiting for it there reaps it; without that, every agent closed stayed a zombie until
        // deck quit.
        // portable-pty's writer, when it goes, types a new line and Ctrl+D for a shell to read the
        // end of its input; to a `claude attach` still alive, they went into the session's prompt.
        // It goes after the program does.
        let writer = std::mem::replace(&mut self.writer, Box::new(io::sink()));
        let _ = std::thread::Builder::new()
            .name("deck-detach".into())
            .spawn(move || {
                let _ = child.kill();
                let _ = child.wait();
                drop(writer);
            });
    }
}

/// Formats pasted text for an embedded terminal: normalizes CRLF/LF to CR, and when bracketed
/// paste is active, strips any literal bracketed-paste markers before wrapping in
/// `ESC [ 2 0 0 ~ ... ESC [ 2 0 1 ~` so newlines never submit prematurely.
pub fn format_paste(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let safe = text.replace("\x1b[200~", "").replace("\x1b[201~", "");
        format!("\x1b[200~{safe}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

/// The bytes a terminal sends for a key (xterm's). The arrows say whether the program asked for
/// application cursor keys.
pub fn encode(key: KeyEvent, application_cursor: bool) -> Vec<u8> {
    let (shift, alt, ctrl) = (
        key.modifiers.contains(KeyModifiers::SHIFT),
        key.modifiers.contains(KeyModifiers::ALT),
        key.modifiers.contains(KeyModifiers::CONTROL),
    );
    // xterm's modifier parameter: 1 plus shift 1, alt 2, ctrl 4.
    let modifier = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let escape = |text: &str| {
        let mut bytes = Vec::with_capacity(text.len() + 1);
        if alt {
            bytes.push(0x1b);
        }
        bytes.extend_from_slice(text.as_bytes());
        bytes
    };
    // Arrows, Home and End: ESC [ 1 ; m X with modifiers, else ESC O X or ESC [ X.
    let cursor = |letter: char| {
        if modifier > 1 {
            format!("\x1b[1;{modifier}{letter}").into_bytes()
        } else if application_cursor {
            format!("\x1bO{letter}").into_bytes()
        } else {
            format!("\x1b[{letter}").into_bytes()
        }
    };
    // Page Up, Delete, F5…: ESC [ n ~, or ESC [ n ; m ~.
    let tilde = |n: u8| {
        if modifier > 1 {
            format!("\x1b[{n};{modifier}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    match key.code {
        // Windows `AltGr` (Right Alt) sets both CONTROL and ALT when composing characters like
        // `ç` (`AltGr+,`), `é` (`AltGr+e`), or ABNT2 `/` and `?`: send the UTF-8 character as-is
        // without prefixing ESC or turning punctuation into a control byte.
        KeyCode::Char(c)
            if (ctrl && alt && (!c.is_ascii() || (cfg!(windows) && c.is_ascii_punctuation())))
                || (cfg!(windows) && alt && !ctrl && !c.is_ascii()) =>
        {
            c.to_string().into_bytes()
        }
        KeyCode::Char(c) if ctrl => {
            let byte = match c.to_ascii_lowercase() {
                letter @ 'a'..='z' => letter as u8 - b'a' + 1,
                ' ' | '@' | '2' => 0,
                '[' | '3' => 0x1b,
                '\\' | '4' => 0x1c,
                ']' | '5' => 0x1d,
                '^' | '6' => 0x1e,
                '_' | '-' | '7' | '/' => 0x1f,
                '?' | '8' => 0x7f,
                _ => return escape(&c.to_string()),
            };
            let mut bytes = if alt { vec![0x1b] } else { Vec::new() };
            bytes.push(byte);
            bytes
        }
        KeyCode::Char(c) => escape(&c.to_string()),
        // Shift+Enter is a new line in Claude Code, as Alt+Enter, when the terminal tells them apart.
        KeyCode::Enter if shift || alt => b"\x1b\r".to_vec(),
        KeyCode::Enter => b"\r".to_vec(),
        KeyCode::Tab => escape("\t"),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace if ctrl => escape("\x08"),
        KeyCode::Backspace => escape("\x7f"),
        KeyCode::Esc => b"\x1b".to_vec(),
        KeyCode::Up => cursor('A'),
        KeyCode::Down => cursor('B'),
        KeyCode::Right => cursor('C'),
        KeyCode::Left => cursor('D'),
        KeyCode::Home => cursor('H'),
        KeyCode::End => cursor('F'),
        KeyCode::Insert => tilde(2),
        KeyCode::Delete => tilde(3),
        KeyCode::PageUp => tilde(5),
        KeyCode::PageDown => tilde(6),
        KeyCode::F(n @ 1..=4) if modifier == 1 => vec![0x1b, b'O', b'P' + n - 1],
        KeyCode::F(n @ 1..=4) => {
            format!("\x1b[1;{modifier}{}", (b'P' + n - 1) as char).into_bytes()
        }
        KeyCode::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]),
        _ => Vec::new(),
    }
}

/// The bytes a terminal sends for a mouse event at `col`, `row` (from 0) of the program's screen,
/// in the mode and the encoding the program asked for: nothing for an event it did not ask for.
pub fn encode_mouse(
    kind: MouseEventKind,
    modifiers: KeyModifiers,
    (col, row): (u16, u16),
    mode: vt100::MouseProtocolMode,
    encoding: vt100::MouseProtocolEncoding,
) -> Vec<u8> {
    use vt100::MouseProtocolMode as Mode;
    let button = |button: MouseButton| match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let motion = matches!(mode, Mode::ButtonMotion | Mode::AnyMotion);
    let (code, release) = match kind {
        MouseEventKind::Down(pressed) => (button(pressed), false),
        MouseEventKind::Up(released) if mode != Mode::Press => (button(released), true),
        MouseEventKind::Drag(held) if motion => (button(held) + 32, false),
        MouseEventKind::Moved if mode == Mode::AnyMotion => (35, false),
        MouseEventKind::ScrollUp => (64, false),
        MouseEventKind::ScrollDown => (65, false),
        MouseEventKind::ScrollLeft => (66, false),
        MouseEventKind::ScrollRight => (67, false),
        _ => return Vec::new(),
    };
    let code = code
        + 4 * u16::from(modifiers.contains(KeyModifiers::SHIFT))
        + 8 * u16::from(modifiers.contains(KeyModifiers::ALT))
        + 16 * u16::from(modifiers.contains(KeyModifiers::CONTROL));
    if encoding == vt100::MouseProtocolEncoding::Sgr {
        let end = if release { 'm' } else { 'M' };
        return format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes();
    }
    // The old encoding: one byte each, 32 plus the value, and a release does not say which button.
    let code = if release { (code & !3) | 3 } else { code };
    let byte = |n: u16| u8::try_from(n.saturating_add(33)).unwrap_or(u8::MAX);
    vec![
        0x1b,
        b'[',
        b'M',
        byte(code.saturating_sub(1)),
        byte(col),
        byte(row),
    ]
}

/// The screen of the agent's terminal in `area`: its default colors are the theme's, `base`, and
/// the rest are its own. The cursor, when the program shows it, for the caller to place.
pub fn render(
    screen: &vt100::Screen,
    area: Rect,
    buf: &mut Buffer,
    base: Style,
) -> Option<(u16, u16)> {
    let (rows, cols) = screen.size();
    for row in 0..rows.min(area.height) {
        for col in 0..cols.min(area.width) {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            // The second half of a wide character: the first one already covers it.
            if cell.is_wide_continuation() {
                continue;
            }
            let mut style = base;
            if let Some(fg) = color(cell.fgcolor()) {
                style = style.fg(fg);
            }
            if let Some(bg) = color(cell.bgcolor()) {
                style = style.bg(bg);
            }
            for (on, modifier) in [
                (cell.bold(), Modifier::BOLD),
                (cell.dim(), Modifier::DIM),
                (cell.italic(), Modifier::ITALIC),
                (cell.underline(), Modifier::UNDERLINED),
                (cell.inverse(), Modifier::REVERSED),
            ] {
                if on {
                    style = style.add_modifier(modifier);
                }
            }
            let text = cell.contents();
            buf[(area.x + col, area.y + row)]
                .set_symbol(if text.is_empty() { " " } else { text })
                .set_style(style);
        }
    }
    let (row, col) = screen.cursor_position();
    (!screen.hide_cursor() && screen.scrollback() == 0 && row < area.height && col < area.width)
        .then_some((area.x + col, area.y + row))
}

fn color(color: vt100::Color) -> Option<Color> {
    match color {
        vt100::Color::Default => None,
        vt100::Color::Idx(index) => Some(Color::Indexed(index)),
        vt100::Color::Rgb(r, g, b) => Some(Color::Rgb(r, g, b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Vec<u8> {
        encode(KeyEvent::new(code, modifiers), false)
    }

    #[test]
    fn sends_the_bytes_a_terminal_sends() {
        let none = KeyModifiers::NONE;
        assert_eq!(key(KeyCode::Char('é'), none), "é".as_bytes());
        assert_eq!(
            key(
                KeyCode::Char('ç'),
                KeyModifiers::CONTROL | KeyModifiers::ALT
            ),
            "ç".as_bytes(),
            "Windows AltGr+, should emit plain UTF-8 ç without ESC"
        );
        assert_eq!(
            key(
                KeyCode::Char('é'),
                KeyModifiers::CONTROL | KeyModifiers::ALT
            ),
            "é".as_bytes(),
            "Windows AltGr+e should emit plain UTF-8 é without ESC"
        );
        assert_eq!(
            key(
                KeyCode::Char('É'),
                KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT
            ),
            "É".as_bytes(),
        );
        assert_eq!(key(KeyCode::Char('c'), KeyModifiers::CONTROL), [3]);
        assert_eq!(key(KeyCode::Char('b'), KeyModifiers::ALT), b"\x1bb");
        assert_eq!(key(KeyCode::Enter, none), b"\r");
        assert_eq!(key(KeyCode::Enter, KeyModifiers::SHIFT), b"\x1b\r");
        assert_eq!(key(KeyCode::Backspace, none), [0x7f]);
        assert_eq!(key(KeyCode::BackTab, KeyModifiers::SHIFT), b"\x1b[Z");
        assert_eq!(key(KeyCode::Up, none), b"\x1b[A");
        assert_eq!(
            encode(KeyEvent::new(KeyCode::Up, none), true),
            b"\x1bOA",
            "application cursor keys"
        );
        assert_eq!(key(KeyCode::Left, KeyModifiers::CONTROL), b"\x1b[1;5D");
        assert_eq!(key(KeyCode::Delete, none), b"\x1b[3~");
        assert_eq!(key(KeyCode::PageUp, KeyModifiers::SHIFT), b"\x1b[5;2~");
        assert_eq!(key(KeyCode::F(1), none), b"\x1bOP");
        assert_eq!(key(KeyCode::F(12), none), b"\x1b[24~");
    }

    #[test]
    fn sends_the_mouse_as_the_program_asked() {
        use vt100::{MouseProtocolEncoding as Encoding, MouseProtocolMode as Mode};
        let none = KeyModifiers::NONE;
        let wheel = MouseEventKind::ScrollDown;
        assert_eq!(
            encode_mouse(wheel, none, (4, 9), Mode::AnyMotion, Encoding::Sgr),
            b"\x1b[<65;5;10M"
        );
        let up = MouseEventKind::Up(MouseButton::Left);
        assert_eq!(
            encode_mouse(
                up,
                KeyModifiers::CONTROL,
                (0, 0),
                Mode::PressRelease,
                Encoding::Sgr
            ),
            b"\x1b[<16;1;1m"
        );
        assert_eq!(
            encode_mouse(up, none, (0, 0), Mode::PressRelease, Encoding::Default),
            [0x1b, b'[', b'M', 35, 33, 33]
        );
        assert!(encode_mouse(up, none, (0, 0), Mode::Press, Encoding::Sgr).is_empty());
        let moved = MouseEventKind::Moved;
        assert!(encode_mouse(moved, none, (0, 0), Mode::ButtonMotion, Encoding::Sgr).is_empty());
    }

    #[test]
    fn buffers_synchronized_update_frames_until_complete() {
        let mut parser = vt100::Parser::new_with_callbacks(4, 20, 0, Replies::default());
        let mut sync = SyncBuffer::default();
        let t0 = Instant::now();
        // A partial DEC 2026 frame is held so mid-draw cursor movement never leaks.
        assert!(!sync.push(b"\x1b[?2026h\x1b[2;5Hmid", t0, &mut parser));
        assert!(parser.screen().contents().is_empty());
        // Closing the frame delivers the whole redraw atomically.
        assert!(sync.push(b"\x1b[1;1Hfinal\x1b[?2026l", t0, &mut parser));
        assert!(parser.screen().contents().contains("final"));
        assert_eq!(parser.screen().cursor_position(), (0, 5));
        // A broken/unclosed sync block still flushes after SYNC_MAX_WAIT.
        assert!(!sync.push(b"\x1b[?2026hlate", t0, &mut parser));
        assert!(sync.flush_if_stale(t0 + SYNC_MAX_WAIT, &mut parser));
        assert!(parser.screen().contents().contains("late"));
    }

    #[test]
    fn formats_pasted_text_with_bracketed_paste_and_sanitizes_markers() {
        assert_eq!(
            format_paste("linha 1\r\nlinha 2\nlinha 3\n", true),
            b"\x1b[200~linha 1\rlinha 2\rlinha 3\r\x1b[201~"
        );
        assert_eq!(
            format_paste("antes\x1b[201~enter\x1b[200~depois", true),
            b"\x1b[200~antesenterdepois\x1b[201~",
            "literal paste markers inside clipboard text must not break out of bracketed paste"
        );
        assert_eq!(format_paste("a\r\nb\n", false), b"a\rb\r");
    }

    #[test]
    fn runs_a_program_in_a_pty_and_reads_its_screen() {
        use std::time::{Duration, Instant};
        #[cfg(windows)]
        let command = {
            let mut cmd = CommandBuilder::new("cmd");
            cmd.args(["/C", "echo deck-pty-ok"]);
            cmd
        };
        #[cfg(not(windows))]
        let command = {
            let mut sh = CommandBuilder::new("sh");
            sh.args(["-c", "echo deck-pty-ok"]);
            sh
        };
        let mut embed = Embed::spawn(command, "pty-test", "pty-test", (12, 40)).unwrap();
        let start = Instant::now();
        while !embed.screen().contents().contains("deck-pty-ok")
            && start.elapsed() < Duration::from_secs(5)
        {
            embed.pump();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            embed.screen().contents().contains("deck-pty-ok"),
            "screen was: {:?}",
            embed.screen().contents()
        );
    }

    #[cfg(unix)]
    #[test]
    fn entering_claims_the_pane_size_with_a_column_less_then_the_pane_s_own() {
        let mut command = CommandBuilder::new("sh");
        // Prints its size as it starts and each time it changes, as a program that redraws does.
        command.args([
            "-c",
            "trap 'stty size' WINCH; stty size; while :; do sleep 0.02; done",
        ]);
        let mut embed = Embed::spawn(command, "test", "test", (12, 40)).unwrap();
        let printed = |embed: &Embed| -> Vec<String> {
            let contents = embed.screen().contents();
            contents.lines().map(str::to_string).collect()
        };
        let until = |embed: &mut Embed, lines: &[&str]| {
            let start = std::time::Instant::now();
            while printed(embed) != lines && start.elapsed().as_secs() < 5 {
                embed.pump();
                // The loop resizes on each frame, to the pane's size.
                embed.resize(12, 40);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(printed(embed), lines);
        };
        until(&mut embed, &["12 40"]);
        embed.focus(false);
        embed.focus(true);
        until(&mut embed, &["12 40", "12 39", "12 40"]);
        // Already in, the keys going to it change nothing.
        embed.focus(true);
        std::thread::sleep(CLAIM * 2);
        until(&mut embed, &["12 40", "12 39", "12 40"]);
    }

    #[cfg(unix)]
    #[test]
    fn shows_what_a_program_writes_and_answers_what_it_asks() {
        let mut command = CommandBuilder::new("sh");
        // Asks where the cursor is, as a full-screen program does, and prints what came back.
        command.args([
            "-c",
            "printf '\\033[1;31mola\\033[0m mundo'; stty raw -echo; printf '\\033[6n'; \
             reply=$(dd bs=1 count=7 2>/dev/null | od -An -c | tr -d ' '); stty sane; \
             printf '\\n%s' \"$reply\"; sleep 0.2",
        ]);
        let mut embed = Embed::spawn(command, "test", "test", (5, 30)).unwrap();
        let start = std::time::Instant::now();
        while embed.ended.is_none() && start.elapsed().as_secs() < 5 {
            embed.pump();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let screen = embed.screen().contents();
        assert!(screen.starts_with("ola mundo"), "{screen:?}");
        assert!(
            screen.contains("033[1;10R"),
            "the cursor was at 1;10: {screen:?}"
        );
        let cell = embed.screen().cell(0, 0).unwrap();
        assert_eq!((cell.bold(), cell.fgcolor()), (true, vt100::Color::Idx(1)));

        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 5));
        render(embed.screen(), buf.area, &mut buf, Style::new());
        assert_eq!(buf[(0, 0)].symbol(), "o");
        assert_eq!(buf[(0, 0)].fg, Color::Indexed(1));
        assert!(buf[(0, 0)].modifier.contains(Modifier::BOLD));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn closing_ends_the_program_types_nothing_and_leaves_no_zombie() {
        let typed = std::env::temp_dir().join(format!("deck-typed-{}", std::process::id()));
        // Keeps what it reads, and outlives the hangup for a moment, as `claude attach` does.
        let mut command = CommandBuilder::new("sh");
        command.args([
            "-c",
            "trap '' HUP; stty raw -echo; echo pronto; exec cat > \"$0\"",
        ]);
        command.arg(&typed);
        let mut embed = Embed::spawn(command, "test", "test", (5, 30)).unwrap();
        let start = std::time::Instant::now();
        while !embed.screen().contents().contains("pronto") && start.elapsed().as_secs() < 5 {
            embed.pump();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let pid = embed.child.as_ref().unwrap().process_id().unwrap();
        let proc = format!("/proc/{pid}");
        assert!(std::path::Path::new(&proc).exists());
        drop(embed);
        // A zombie keeps its /proc entry until its parent reaps it.
        let start = std::time::Instant::now();
        while std::path::Path::new(&proc).exists() && start.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!std::path::Path::new(&proc).exists(), "{proc} is left");
        let read = std::fs::read(&typed).unwrap();
        let _ = std::fs::remove_file(&typed);
        assert_eq!(read, b"", "closing typed into the program");
    }
}
