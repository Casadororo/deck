//! deck in the browser of another computer, through ttyd (beta). A service of the user's systemd
//! runs `ttyd`, which listens on a Unix socket only the user reaches and opens a deck of its own
//! for each page that connects; Tailscale, when the machine has it, publishes that page to the
//! tailnet.
//! The ttyd tab only turns the service on and off: it outlives the deck that turned it on, and
//! comes back with the computer.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The service, in the user's systemd.
const SERVICE: &str = "deck-ttyd.service";
/// The folder of ttyd's socket, which systemd makes in the user's runtime folder, for the user
/// alone (`RuntimeDirectory=`).
const FOLDER: &str = "deck-ttyd";
const SOCKET: &str = "ttyd.sock";
/// What Tailscale publishes for an older deck, whose ttyd listened on this port with no password.
const OLD: &str = "http://127.0.0.1:7681";
/// The port Tailscale publishes ttyd on: its own, as the first one may serve something else.
const PUBLISHED: u16 = 8443;
/// How the socket's page is published: TCP with TLS ended by Tailscale, not `--https`, which
/// sends a socket `Host: localhost`, and ttyd's --check-origin would refuse its own page.
const PAGE: &str = "--tls-terminated-tcp=8443";
/// Set in the deck that ttyd opens, whose ttyd tab hides: it would turn off its own page.
const INSIDE: &str = "DECK_TTYD";
/// What the deck ttyd opens takes from the one that turned it on: the service starts with
/// systemd's short PATH, where `claude` and `gh` are not.
const KEPT: [&str; 5] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "CLAUDE_CONFIG_DIR",
    "XDG_CONFIG_HOME",
];

/// What the tab shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// ttyd is on the PATH: without it, the tab says how to install it.
    pub installed: bool,
    /// The service runs.
    pub on: bool,
    /// The service that runs is an older deck's, on a port with no password.
    pub old: bool,
    /// The page on the user's Tailscale, once it publishes ttyd.
    pub address: Option<String>,
    /// The command that publishes it, while the service runs and Tailscale does not: deck
    /// never runs sudo, and Tailscale may ask for it to publish a socket.
    pub publish: Option<String>,
}

/// Whether this deck is the one ttyd opened, in a browser.
pub fn inside() -> bool {
    std::env::var_os(INSIDE).is_some()
}

/// The service as it is now.
pub fn read() -> State {
    let on = run("systemctl", &["--user", "is-active", "--quiet", SERVICE]).is_ok();
    let socket = socket();
    let old = on && !socket.exists();
    // An older deck's page leads nowhere once its service is gone.
    let address = run("tailscale", &["serve", "status", "--json"])
        .ok()
        .and_then(|json| published(&json, &socket))
        .filter(|(flag, _)| old || flag == PAGE)
        .map(|(_, address)| address);
    let missing = on && !old && address.is_none() && find("tailscale").is_some();
    State {
        installed: find("ttyd").is_some(),
        on,
        old,
        address,
        publish: missing.then(|| publish_command(&socket)),
    }
}

/// The service written in deck's folder `dir`, turned on and kept on with the computer, running
/// `deck`; then published on Tailscale, if the machine has it. What went wrong, if anything did.
pub fn turn_on(deck: &Path, dir: &Path) -> Result<(), String> {
    let ttyd = find("ttyd").ok_or(
        "o ttyd não está instalado: no Ubuntu, sudo apt install ttyd; ou baixe-o de \
         github.com/tsl0922/ttyd/releases para uma pasta do PATH",
    )?;
    let kept: Vec<(&str, String)> = KEPT
        .iter()
        .filter_map(|key| Some((*key, std::env::var(key).ok()?)))
        .collect();
    let file = dir.join(SERVICE);
    crate::saved::create_dir(dir)
        .and_then(|()| std::fs::write(&file, unit(&ttyd, deck, &kept)))
        .map_err(|error| format!("o serviço do ttyd não foi gravado: {error}"))?;
    // systemd links the file where it keeps the user's services, wherever that is; a reload
    // first, for a file it already links and deck just rewrote.
    run("systemctl", &["--user", "daemon-reload"])?;
    run("systemctl", &["--user", "enable", &file.to_string_lossy()])?;
    // Restart, not start: a service already running, as an older deck's, takes the new file.
    run("systemctl", &["--user", "restart", SERVICE])?;
    // ponytail: ttyd gives up within a moment when it cannot listen, so a look after 300 ms;
    // a wait for the socket if it ever takes longer.
    std::thread::sleep(std::time::Duration::from_millis(300));
    if run("systemctl", &["--user", "is-active", "--quiet", SERVICE]).is_err() {
        let _ = run("systemctl", &["--user", "disable", "--now", SERVICE]);
        return Err(format!(
            "o ttyd não subiu: journalctl --user -u {SERVICE} diz por quê"
        ));
    }
    if find("tailscale").is_some() {
        publish(&socket(), |args| run("tailscale", args)).map_err(|error| {
            format!("ttyd ligado; para publicar a página, veja o comando na aba ({error})")
        })?;
    }
    Ok(())
}

/// The service off, and no longer on with the computer; and its page off Tailscale.
pub fn turn_off() -> Result<(), String> {
    run("systemctl", &["--user", "disable", "--now", SERVICE])?;
    if find("tailscale").is_none() {
        return Ok(());
    }
    unpublish(&socket(), |args| run("tailscale", args))
        .map_err(|next| format!("o ttyd desligou, mas a página pode seguir publicada: {next}"))
}

/// The socket's page on Tailscale, unless it is there: taking it off to put it back would leave
/// none when Tailscale refuses. An older deck's goes either way, as its port is gone, and
/// Tailscale does not turn a web port into a TCP one.
fn publish(
    socket: &Path,
    tailscale: impl Fn(&[&str]) -> Result<String, String>,
) -> Result<(), String> {
    let status = tailscale(&["serve", "status", "--json"])?;
    match published(&status, socket) {
        Some((flag, _)) if flag == PAGE => return Ok(()),
        Some((flag, _)) => off(&flag, &tailscale)?,
        None => {}
    }
    let to = format!("unix:{}", socket.display());
    tailscale(&["serve", "--bg", PAGE, &to]).map(drop)
}

/// What the user runs when Tailscale refuses deck the socket's page.
fn publish_command(socket: &Path) -> String {
    format!("sudo tailscale serve --bg {PAGE} unix:{}", socket.display())
}

/// Our page off Tailscale, if it is there, with `tailscale` running each command.
fn unpublish(
    socket: &Path,
    tailscale: impl Fn(&[&str]) -> Result<String, String>,
) -> Result<(), String> {
    let status = tailscale(&["serve", "status", "--json"])
        .map_err(|error| format!("confira com tailscale serve status ({error})"))?;
    match published(&status, socket) {
        Some((flag, _)) => off(&flag, &tailscale),
        None => Ok(()),
    }
}

/// The page of `flag` off, or the command that takes it off: Tailscale may ask for root.
fn off(flag: &str, tailscale: impl Fn(&[&str]) -> Result<String, String>) -> Result<(), String> {
    tailscale(&["serve", flag, "off"])
        .map(drop)
        .map_err(|error| format!("rode sudo tailscale serve {flag} off ({error})"))
}

/// Where ttyd listens: the unit's `%t` is the user's runtime folder.
fn socket() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    Path::new(&runtime).join(FOLDER).join(SOCKET)
}

/// The service: ttyd on a socket in a folder of the user's alone, writable, that lets in only
/// pages of its own address, running deck in 24-bit color with the environment `kept`.
fn unit(ttyd: &Path, deck: &Path, kept: &[(&str, String)]) -> String {
    let environment: String = [(INSIDE, "1".to_string()), ("COLORTERM", "truecolor".into())]
        .iter()
        .chain(kept)
        .map(|(key, value)| format!("Environment={}\n", quoted(&format!("{key}={value}"))))
        .collect();
    let ttyd = quoted(&ttyd.to_string_lossy());
    let rest = [
        "--writable",
        "--check-origin",
        "--client-option",
        "titleFixed=deck",
        &deck.to_string_lossy(),
    ]
    .map(quoted)
    .join(" ");
    // The socket's word is not through quoted(): its `%t` is for systemd to read.
    format!(
        "[Unit]\nDescription=deck no navegador, pelo ttyd\n\n[Service]\n{environment}\
         RuntimeDirectory={FOLDER}\nRuntimeDirectoryMode=0700\n\
         ExecStart={ttyd} \"--interface\" \"%t/{FOLDER}/{SOCKET}\" {rest}\n\
         Restart=on-failure\n\n[Install]\nWantedBy=default.target\n"
    )
}

/// A word of a unit file between quotes, as systemd reads it back: no `%` specifier and no `$`
/// variable in it.
fn quoted(word: &str) -> String {
    let escaped = word
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    format!("\"{escaped}\"")
}

/// Our page on Tailscale, the socket's or an older deck's, in what `tailscale serve status --json`
/// says: the flag that takes it off, and its address.
fn published(json: &str, socket: &Path) -> Option<(String, String)> {
    let status: serde_json::Value = serde_json::from_str(json).ok()?;
    let port = &status["TCP"][PUBLISHED.to_string()];
    if port["TCPForward"] == format!("unix:{}", socket.display()) {
        let host = port["TerminateTLS"].as_str()?;
        return Some((PAGE.into(), format!("https://{host}:{PUBLISHED}")));
    }
    status["Web"].as_object()?.iter().find_map(|(host, web)| {
        let ours = host.ends_with(&format!(":{PUBLISHED}")) && web["Handlers"]["/"]["Proxy"] == OLD;
        ours.then(|| (format!("--https={PUBLISHED}"), format!("https://{host}")))
    })
}

/// The program on the PATH, the one a terminal would run.
fn find(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|path| path.is_file())
}

/// What the command printed, or what it said went wrong.
fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{program} não rodou: {error}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.lines().find(|line| !line.trim().is_empty());
    Err(format!(
        "{program} {}: {}",
        args.join(" "),
        said.unwrap_or("falhou").trim()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_runs_deck_in_ttyd_on_a_socket_of_the_users_alone_with_the_environment_kept() {
        let kept = [("PATH", "/home/a b/.local/bin:/usr/bin".to_string())];
        let unit = unit(
            Path::new("/usr/bin/ttyd"),
            Path::new("/opt/100%/deck"),
            &kept,
        );
        assert!(unit.contains("Environment=\"DECK_TTYD=1\"\n"));
        assert!(unit.contains("Environment=\"COLORTERM=truecolor\"\n"));
        assert!(unit.contains("Environment=\"PATH=/home/a b/.local/bin:/usr/bin\"\n"));
        assert!(unit.contains("RuntimeDirectory=deck-ttyd\nRuntimeDirectoryMode=0700\n"));
        assert!(unit.contains(
            "ExecStart=\"/usr/bin/ttyd\" \"--interface\" \"%t/deck-ttyd/ttyd.sock\" \
             \"--writable\" \"--check-origin\" \"--client-option\" \"titleFixed=deck\" \
             \"/opt/100%%/deck\"\n"
        ));
        assert!(unit.contains("WantedBy=default.target"));
        assert_eq!(quoted(r#"a"b\c$d"#), r#""a\"b\\c$$d""#);
    }

    /// What `serve status --json` says of the socket's page, beside another of the user's.
    const SOCKETED: &str = r#"{"TCP": {
        "443": {"HTTPS": true},
        "8443": {"TCPForward": "unix:/run/user/1000/deck-ttyd/ttyd.sock",
                 "TerminateTLS": "pc.tail1.ts.net"}
    }}"#;
    /// And of an older deck's page, on ttyd's port.
    const PORTED: &str = r#"{"Web": {
        "pc.tail1.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:8787"}}},
        "pc.tail1.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:7681"}}}
    }}"#;

    #[test]
    fn our_page_on_tailscale_is_the_sockets_or_an_older_decks_and_no_other() {
        let socket = Path::new("/run/user/1000/deck-ttyd/ttyd.sock");
        let found = |json| published(json, socket);
        let page =
            |flag: &str| Some((flag.to_string(), "https://pc.tail1.ts.net:8443".to_string()));
        assert_eq!(found(SOCKETED), page("--tls-terminated-tcp=8443"));
        assert_eq!(found(PORTED), page("--https=8443"));
        let elsewhere = r#"{"TCP": {"8443": {"TCPForward": "unix:/tmp/other.sock",
            "TerminateTLS": "pc.tail1.ts.net"}},
            "Web": {"pc.tail1.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}}}}"#;
        assert_eq!(found(elsewhere), None);
        assert_eq!(found("{}"), None);
        assert_eq!(found(""), None);
    }

    const PATH_OF_SOCKET: &str = "/run/user/1000/deck-ttyd/ttyd.sock";

    /// `act` with a Tailscale that says `status` and refuses the command `refused`; and what it
    /// was asked to run.
    fn with_tailscale(
        act: impl Fn(&Path, &dyn Fn(&[&str]) -> Result<String, String>) -> Result<(), String>,
        status: Result<&str, &str>,
        refused: &str,
    ) -> (Result<(), String>, Vec<String>) {
        let commands = std::cell::RefCell::new(Vec::new());
        let done = act(Path::new(PATH_OF_SOCKET), &|args| {
            let command = args.join(" ");
            commands.borrow_mut().push(command.clone());
            if command == "serve status --json" {
                status.map(String::from).map_err(String::from)
            } else if command == refused {
                Err("must be root".into())
            } else {
                Ok(String::new())
            }
        });
        (done, commands.into_inner())
    }

    const STATUS: &str = "serve status --json";
    const ON: &str = "serve --bg --tls-terminated-tcp=8443 unix:/run/user/1000/deck-ttyd/ttyd.sock";
    const OFF: &str = "serve --tls-terminated-tcp=8443 off";
    const OLD_OFF: &str = "serve --https=8443 off";

    #[test]
    fn taking_the_page_off_says_what_to_run_when_tailscale_does_not_answer_or_refuses() {
        let ran = |status, refused| {
            with_tailscale(
                |socket, tailscale| unpublish(socket, tailscale),
                status,
                refused,
            )
        };
        let ok = |commands: &[&str]| (Ok(()), commands.iter().map(|c| c.to_string()).collect());
        assert_eq!(ran(Ok(SOCKETED), ""), ok(&[STATUS, OFF]));
        assert_eq!(ran(Ok(PORTED), ""), ok(&[STATUS, OLD_OFF]));
        assert_eq!(ran(Ok("{}"), ""), ok(&[STATUS]));
        let said = ran(Err("no daemon"), "").0.unwrap_err();
        assert!(
            said.contains("tailscale serve status (no daemon)"),
            "{said}"
        );
        let said = ran(Ok(SOCKETED), OFF).0.unwrap_err();
        assert!(
            said.contains("sudo tailscale serve --tls-terminated-tcp=8443 off"),
            "{said}"
        );
    }

    #[test]
    fn publishing_leaves_a_page_already_there_and_takes_an_older_decks_off_even_if_refused() {
        let ran = |status, refused| {
            with_tailscale(
                |socket, tailscale| publish(socket, tailscale),
                status,
                refused,
            )
        };
        let ok = |commands: &[&str]| (Ok(()), commands.iter().map(|c| c.to_string()).collect());
        assert_eq!(ran(Ok(SOCKETED), ON), ok(&[STATUS]));
        assert_eq!(ran(Ok("{}"), ""), ok(&[STATUS, ON]));
        assert_eq!(ran(Ok(PORTED), ""), ok(&[STATUS, OLD_OFF, ON]));
        let refused = ran(Ok(PORTED), ON);
        assert_eq!(refused.0, Err("must be root".into()));
        assert_eq!(refused.1, [STATUS, OLD_OFF, ON]);
        assert_eq!(
            publish_command(Path::new(PATH_OF_SOCKET)),
            format!("sudo tailscale {ON}")
        );
    }
}
