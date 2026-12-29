//! ttyd as a scheduled task of the user's, on a port of this computer alone, as Tailscale does not
//! publish a Unix socket on Windows. ttyd answers there only what carries the header Tailscale
//! gives the requests of a tailnet's person: a site open in a browser here cannot send it on a
//! terminal's connection. A program on this computer can, as it can open the page itself.

use std::ffi::OsString;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use super::{OPTIONS, PORT, Page, run};

/// The task, in Windows' Task Scheduler.
const TASK: &str = "deck-ttyd";
/// Who Tailscale says is asking: it takes this header off what comes from outside.
const HEADER: [&str; 2] = ["--auth-header", "Tailscale-User-Login"];
/// Where ttyd listens, as in `PORT`.
const LISTEN: ([u8; 4], u16) = ([127, 0, 0, 1], 7681);

/// What comes before a command that Tailscale may refuse to the user: Windows has no sudo.
pub const ROOT: &str = "";
/// What the tab says of getting ttyd, of its service with no Tailscale, of a page Tailscale
/// refuses, and of when the service comes back.
pub const INSTALL: &str = "Rode winget install tsl0922.ttyd, feche o deck e abra-o num terminal \
                           novo, que já acha o ttyd.";
pub const ALONE: &str = "o ttyd só atende o que vem por ele";
pub const REFUSED: &str = "Ele pode pedir um administrador: rode o comando abaixo uma vez, num \
                           terminal de administrador";
pub const BACK: &str = "volta quando você entra no Windows";

/// The port's page.
pub fn page() -> Page {
    Page {
        flag: "--https=8443",
        to: PORT.into(),
    }
}

/// Whether the task's ttyd runs. The task itself does not say: its state comes in the language of
/// Windows, and it may end and leave ttyd running.
pub fn on() -> bool {
    running(|_| ()) > 0
}

/// No older deck turned ttyd on in Windows.
pub fn old() -> bool {
    false
}

/// The task and its script written in deck's folder `dir`, turned on and kept on with the user's
/// session of Windows.
pub fn start(
    ttyd: &Path,
    deck: &Path,
    dir: &Path,
    environment: &[(&str, String)],
) -> Result<(), String> {
    let listen = SocketAddr::from(LISTEN);
    if TcpListener::bind(listen).is_err() {
        return Err(format!(
            "o ttyd não ligou: outro programa já usa a porta {}",
            listen.port()
        ));
    }
    let home = crate::agy::home_dir().ok_or("sem a sua pasta, o ttyd não liga")?;
    let user = run("whoami", &["/user", "/fo", "csv", "/nh"])?;
    let user = sid(&user).ok_or("o Windows não disse quem é o usuário")?;
    let [file, log, xml] = ["cmd", "log", "xml"].map(|end| dir.join(format!("{TASK}.{end}")));
    // schtasks reads UTF-8 as the system's code page, and UTF-16 as it is.
    let utf16: Vec<u8> = format!("\u{feff}{}", task(user, dir))
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    crate::saved::create_dir(dir)
        .and_then(|()| std::fs::write(&file, script(ttyd, deck, &home, &log, environment)))
        .and_then(|()| std::fs::write(&xml, utf16))
        .map_err(|error| format!("a tarefa do ttyd não foi gravada: {error}"))?;
    let xml_path = xml.to_string_lossy();
    let created = run(
        "schtasks",
        &["/create", "/tn", TASK, "/xml", &xml_path, "/f"],
    );
    let _ = std::fs::remove_file(&xml);
    created?;
    run("schtasks", &["/run", "/tn", TASK])?;
    let answers = || {
        std::thread::sleep(Duration::from_millis(200));
        TcpStream::connect_timeout(&listen, Duration::from_millis(200)).is_ok()
    };
    if !(0..12).any(|_| answers()) {
        let _ = stop();
        return Err(format!(
            "o ttyd não subiu: ele só roda com você logado no Windows; se está, veja {}",
            log.display()
        ));
    }
    Ok(())
}

/// The task gone, and its ttyd closed. Ending the task would leave ttyd running; closing ttyd ends
/// the task, and the decks of its pages.
pub fn stop() -> Result<(), String> {
    if run("schtasks", &["/query", "/tn", TASK]).is_ok() {
        run("schtasks", &["/delete", "/tn", TASK, "/f"])?;
    }
    // Only ttyd, not all it started: a Claude Code session opened in a page goes on.
    running(|process| {
        process.kill();
    });
    let closed = || {
        std::thread::sleep(Duration::from_millis(100));
        !on()
    };
    if !(0..20).any(|_| closed()) {
        return Err(
            "o Windows não fechou o ttyd: feche o ttyd.exe no Gerenciador de Tarefas".into(),
        );
    }
    Ok(())
}

/// How many processes are the task's ttyd, each one given to `act`.
fn running(act: impl Fn(&sysinfo::Process)) -> usize {
    crate::agents::processes()
        .processes()
        .values()
        .filter(|process| ours(process.cmd()))
        .map(act)
        .count()
}

/// Whether the command is ttyd's as the task runs it, not one the user runs by hand.
fn ours(command: &[OsString]) -> bool {
    let program = command.first().map(Path::new);
    program
        .and_then(Path::file_stem)
        .is_some_and(|name| name.eq_ignore_ascii_case("ttyd"))
        && command.windows(2).any(|pair| pair == HEADER)
}

/// The user's identifier in what `whoami /user` says: `"computer\user","S-1-5-…"`.
fn sid(said: &str) -> Option<&str> {
    said.split('"').find(|word| word.starts_with("S-1-"))
}

/// The script the task runs: ttyd on the port, writable, that lets in only what comes through
/// Tailscale and from pages of its own address, running deck with the `environment`. What goes
/// wrong is in `log`, written again each time.
/// ttyd 1.7.7 opens no page when deck's path has an accent, or is long, nor on Windows 11 without
/// `--cwd`: so it is given neither path, only `deck`'s name, found first on the PATH, and the
/// folder the script is in, the user's `home`.
fn script(
    ttyd: &Path,
    deck: &Path,
    home: &Path,
    log: &Path,
    environment: &[(&str, String)],
) -> String {
    let set: String = environment
        .iter()
        .map(|(key, value)| format!("set {}\r\n", quoted(&format!("{key}={value}"))))
        .collect();
    let folder = deck.parent().unwrap_or(Path::new("")).to_string_lossy();
    let folder = folder.replace('%', "%%");
    let name = deck.file_name().unwrap_or_default().to_string_lossy();
    let [ttyd, home, log] = [ttyd, home, log].map(|path| quoted(&path.to_string_lossy()));
    let port = LISTEN.1.to_string();
    let words: Vec<String> = ["--interface", "127.0.0.1", "--port", &port, "--debug", "3"]
        .into_iter()
        .chain(["--cwd", "."])
        .chain(HEADER)
        .chain(OPTIONS)
        .chain([&*name])
        .map(quoted)
        .collect();
    let words = words.join(" ");
    // UTF-8, for the names with accents.
    format!(
        "@echo off\r\nchcp 65001 >nul\r\n{set}set \"PATH={folder};%PATH%\"\r\n\
         cd /d {home}\r\n{ttyd} {words} >{log} 2>&1\r\n"
    )
}

/// A word of the script between quotes, as cmd reads it back: no `%` variable in it. No path has
/// a quote, and in PATH they only wrap a folder.
fn quoted(word: &str) -> String {
    format!("\"{}\"", word.replace('"', "").replace('%', "%%"))
}

/// The task: the script in deck's folder `dir`, with no window, when the `user` signs in, for as
/// long as it runs, on battery too. The folder goes apart from the command, as conhost takes the
/// quotes off a path on its way to cmd. The descriptor lets the user's deck turn it off also when one run as
/// administrator, as over SSH, turned it on.
fn task(user: &str, dir: &Path) -> String {
    let dir = dir.to_string_lossy().replace('&', "&amp;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>deck no navegador, pelo ttyd</Description>
    <SecurityDescriptor>D:P(A;;FA;;;BA)(A;;FA;;;SY)(A;;FA;;;{user})</SecurityDescriptor>
  </RegistrationInfo>
  <Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals>
    <Principal id="user"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType></Principal>
  </Principals>
  <Settings>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="user">
    <Exec>
      <Command>conhost.exe</Command>
      <Arguments>--headless cmd.exe /d /c .\{TASK}.cmd</Arguments>
      <WorkingDirectory>{dir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_runs_deck_in_ttyd_for_tailscale_alone_with_the_environment() {
        let environment = [
            ("DECK_TTYD", "1".to_string()),
            ("PATH", r#"C:\100%;"C:\a b""#.to_string()),
        ];
        let script = script(
            Path::new(r"C:\ttyd.exe"),
            Path::new(r"C:\ção & b\deck.exe"),
            Path::new(r"C:\Users\Ana"),
            Path::new(r"C:\deck\deck-ttyd.log"),
            &environment,
        );
        assert!(script.contains("\r\nset \"DECK_TTYD=1\"\r\nset \"PATH=C:\\100%%;C:\\a b\"\r\n"));
        assert!(
            script.contains("\r\nset \"PATH=C:\\ção & b;%PATH%\"\r\ncd /d \"C:\\Users\\Ana\"\r\n")
        );
        assert!(script.contains("\"--interface\" \"127.0.0.1\" \"--port\" \"7681\""));
        assert!(script.contains("\"--auth-header\" \"Tailscale-User-Login\""));
        assert!(script.ends_with(
            "\"--check-origin\" \"--client-option\" \"titleFixed=deck\" \"deck.exe\" \
             >\"C:\\deck\\deck-ttyd.log\" 2>&1\r\n"
        ));
        assert!(PORT.ends_with(&format!("127.0.0.1:{}", LISTEN.1)));
    }

    #[test]
    fn the_task_is_the_users_and_runs_the_script_with_no_window() {
        let said = "\"pc\\ana\",\"S-1-5-21-1-2-3-1001\"\r\n";
        let user = sid(said).unwrap();
        assert_eq!(user, "S-1-5-21-1-2-3-1001");
        assert_eq!(sid("ERROR"), None);
        let task = task(user, Path::new(r"C:\a & b\deck"));
        assert!(task.contains("(A;;FA;;;S-1-5-21-1-2-3-1001)"));
        assert!(task.contains("<LogonTrigger><UserId>S-1-5-21-1-2-3-1001</UserId>"));
        assert!(task.contains(r"--headless cmd.exe /d /c .\deck-ttyd.cmd</Arguments>"));
        assert!(task.contains(r"<WorkingDirectory>C:\a &amp; b\deck</WorkingDirectory>"));
    }

    #[test]
    fn only_the_tasks_ttyd_is_ours() {
        let ours = |command: &[&str]| {
            let command: Vec<OsString> = command.iter().map(OsString::from).collect();
            super::ours(&command)
        };
        let [flag, header] = HEADER;
        assert!(ours(&[
            r"C:\a\ttyd.exe",
            "--port",
            "7681",
            flag,
            header,
            "deck"
        ]));
        assert!(!ours(&["ttyd", "--port", "7681", "deck"]), "by hand");
        assert!(!ours(&["cmd.exe", "/c", flag, header]));
        assert!(!ours(&[]));
    }
}
