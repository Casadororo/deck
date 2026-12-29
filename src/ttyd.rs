//! deck in the browser of another computer, through ttyd (beta). A service of the user's runs
//! `ttyd`, which opens a deck of its own for each page that connects; Tailscale, when the machine
//! has it, publishes that page to the tailnet. The service is the system's: systemd's, on a Unix
//! socket only the user reaches (`systemd.rs`), or a scheduled task of Windows, on a port that
//! answers only what comes through Tailscale (`windows.rs`).
//! The ttyd tab only turns the service on and off: it outlives the deck that turned it on, and
//! comes back with the computer.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(not(windows))]
mod systemd;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use systemd as service;
#[cfg(windows)]
use windows as service;

pub use service::{ALONE, BACK, INSTALL, REFUSED};

/// Where ttyd listens on Windows, and where it did for an older deck on Linux, with no password.
const PORT: &str = "http://127.0.0.1:7681";
/// The port Tailscale publishes ttyd on: its own, as the first one may serve something else.
const PUBLISHED: u16 = 8443;
/// Set in the deck that ttyd opens, whose ttyd tab hides: it would turn off its own page.
const INSIDE: &str = "DECK_TTYD";
/// What the deck ttyd opens takes from the one that turned it on: the service starts with the
/// system's PATH, where `claude` and `gh` may not be.
const KEPT: [&str; 5] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "CLAUDE_CONFIG_DIR",
    "XDG_CONFIG_HOME",
];
/// How ttyd runs deck, wherever it listens: typing in it, and only from its own page.
const OPTIONS: [&str; 4] = [
    "--writable",
    "--check-origin",
    "--client-option",
    "titleFixed=deck",
];

/// A page of Tailscale's: the flag that serves it, and what it leads to.
struct Page {
    flag: &'static str,
    to: String,
}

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
    let on = service::on();
    let old = on && service::old();
    let page = service::page();
    // An older deck's page leads nowhere once its service is gone.
    let address = run("tailscale", &["serve", "status", "--json"])
        .ok()
        .and_then(|json| published(&json, &page))
        .filter(|(flag, _)| old || flag == page.flag)
        .map(|(_, address)| address);
    let missing = on && !old && address.is_none() && find("tailscale").is_some();
    State {
        installed: find("ttyd").is_some(),
        on,
        old,
        address,
        publish: missing.then(|| publish_command(&page)),
    }
}

/// The service written in deck's folder `dir`, turned on and kept on with the computer, running
/// `deck`; then published on Tailscale, if the machine has it. What went wrong, if anything did.
pub fn turn_on(deck: &Path, dir: &Path) -> Result<(), String> {
    let ttyd = find("ttyd").ok_or_else(|| format!("o ttyd não está instalado. {INSTALL}"))?;
    let set = [(INSIDE, "1".to_string()), ("COLORTERM", "truecolor".into())];
    let kept = KEPT
        .iter()
        .filter_map(|key| Some((*key, std::env::var(key).ok()?)));
    let environment: Vec<(&str, String)> = set.into_iter().chain(kept).collect();
    service::start(&ttyd, deck, dir, &environment)?;
    if find("tailscale").is_some() {
        publish(&service::page(), |args| run("tailscale", args)).map_err(|error| {
            format!("ttyd ligado; para publicar a página, veja o comando na aba ({error})")
        })?;
    }
    Ok(())
}

/// The service off, and no longer on with the computer; and its page off Tailscale.
pub fn turn_off() -> Result<(), String> {
    service::stop()?;
    if find("tailscale").is_none() {
        return Ok(());
    }
    unpublish(&service::page(), |args| run("tailscale", args))
        .map_err(|next| format!("o ttyd desligou, mas a página pode seguir publicada: {next}"))
}

/// The page on Tailscale, unless it is there: taking it off to put it back would leave none when
/// Tailscale refuses. An older deck's goes either way, as its port is gone, and Tailscale does not
/// turn a web port into a TCP one. Another program's stays: Tailscale would write over it.
fn publish(
    page: &Page,
    tailscale: impl Fn(&[&str]) -> Result<String, String>,
) -> Result<(), String> {
    let status = tailscale(&["serve", "status", "--json"])?;
    match published(&status, page) {
        Some((flag, _)) if flag == page.flag => return Ok(()),
        Some((flag, _)) => off(&flag, &tailscale)?,
        None if taken(&status) => {
            return Err(format!(
                "a porta {PUBLISHED} do Tailscale já serve outra página"
            ));
        }
        None => {}
    }
    tailscale(&["serve", "--bg", page.flag, &page.to]).map(drop)
}

/// What the user runs when Tailscale refuses deck the page.
fn publish_command(page: &Page) -> String {
    format!(
        "{}tailscale serve --bg {} {}",
        service::ROOT,
        page.flag,
        page.to
    )
}

/// Our page off Tailscale, if it is there, with `tailscale` running each command.
fn unpublish(
    page: &Page,
    tailscale: impl Fn(&[&str]) -> Result<String, String>,
) -> Result<(), String> {
    let status = tailscale(&["serve", "status", "--json"])
        .map_err(|error| format!("confira com tailscale serve status ({error})"))?;
    match published(&status, page) {
        Some((flag, _)) => off(&flag, &tailscale),
        None => Ok(()),
    }
}

/// The page of `flag` off, or the command that takes it off: Tailscale may ask for root.
fn off(flag: &str, tailscale: impl Fn(&[&str]) -> Result<String, String>) -> Result<(), String> {
    tailscale(&["serve", flag, "off"])
        .map(drop)
        .map_err(|error| {
            let root = service::ROOT;
            format!("rode {root}tailscale serve {flag} off ({error})")
        })
}

/// Our page on Tailscale, or an older deck's, in what `tailscale serve status --json` says: the
/// flag that takes it off, and its address.
fn published(json: &str, page: &Page) -> Option<(String, String)> {
    let status: serde_json::Value = serde_json::from_str(json).ok()?;
    let port = &status["TCP"][PUBLISHED.to_string()];
    if port["TCPForward"] == page.to {
        let host = port["TerminateTLS"].as_str()?;
        return Some((page.flag.into(), format!("https://{host}:{PUBLISHED}")));
    }
    status["Web"].as_object()?.iter().find_map(|(host, web)| {
        let ours =
            host.ends_with(&format!(":{PUBLISHED}")) && web["Handlers"]["/"]["Proxy"] == PORT;
        ours.then(|| (format!("--https={PUBLISHED}"), format!("https://{host}")))
    })
}

/// Whether Tailscale serves something on our port.
fn taken(json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(json)
        .is_ok_and(|status| !status["TCP"][PUBLISHED.to_string()].is_null())
}

/// The program on the PATH, the one a terminal would run.
fn find(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(format!("{program}{}", std::env::consts::EXE_SUFFIX)))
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

    /// What `serve status --json` says of the socket's page, beside another of the user's.
    const SOCKETED: &str = r#"{"TCP": {
        "443": {"HTTPS": true},
        "8443": {"TCPForward": "unix:/run/user/1000/deck-ttyd/ttyd.sock",
                 "TerminateTLS": "pc.tail1.ts.net"}
    }}"#;
    /// And of the page on ttyd's port: Windows', or an older deck's.
    const PORTED: &str = r#"{"Web": {
        "pc.tail1.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:8787"}}},
        "pc.tail1.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:7681"}}}
    }}"#;

    /// Something else on our port.
    const ELSEWHERE: &str = r#"{"TCP": {"8443": {"TCPForward": "unix:/tmp/other.sock",
        "TerminateTLS": "pc.tail1.ts.net"}},
        "Web": {"pc.tail1.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}}}}"#;

    /// The page of systemd's service, and the one of Windows' task.
    fn pages() -> [Page; 2] {
        let page = |flag, to: &str| Page {
            flag,
            to: to.into(),
        };
        [
            page(
                "--tls-terminated-tcp=8443",
                "unix:/run/user/1000/deck-ttyd/ttyd.sock",
            ),
            page("--https=8443", PORT),
        ]
    }

    #[test]
    fn our_page_on_tailscale_is_the_services_or_an_older_decks_and_no_other() {
        let [socket, port] = pages();
        let page =
            |flag: &str| Some((flag.to_string(), "https://pc.tail1.ts.net:8443".to_string()));
        assert_eq!(
            published(SOCKETED, &socket),
            page("--tls-terminated-tcp=8443")
        );
        assert_eq!(published(PORTED, &socket), page("--https=8443"));
        assert_eq!(published(PORTED, &port), page("--https=8443"));
        assert_eq!(published(SOCKETED, &port), None);
        for page in [&socket, &port] {
            for other in [ELSEWHERE, "{}", ""] {
                assert_eq!(published(other, page), None);
            }
        }
    }

    /// `act` on `page` with a Tailscale that says `status` and refuses the command `refused`; and
    /// what it was asked to run.
    fn with_tailscale(
        act: impl Fn(&Page, &dyn Fn(&[&str]) -> Result<String, String>) -> Result<(), String>,
        page: &Page,
        status: Result<&str, &str>,
        refused: &str,
    ) -> (Result<(), String>, Vec<String>) {
        let commands = std::cell::RefCell::new(Vec::new());
        let done = act(page, &|args| {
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
    const PORT_ON: &str = "serve --bg --https=8443 http://127.0.0.1:7681";
    const PORT_OFF: &str = "serve --https=8443 off";

    #[test]
    fn taking_the_page_off_says_what_to_run_when_tailscale_does_not_answer_or_refuses() {
        let [socket, port] = pages();
        let act = |page: &Page, tailscale: &dyn Fn(&[&str]) -> _| unpublish(page, tailscale);
        let ran = |status, refused| with_tailscale(act, &socket, status, refused);
        let ok = |commands: &[&str]| (Ok(()), commands.iter().map(|c| c.to_string()).collect());
        assert_eq!(ran(Ok(SOCKETED), ""), ok(&[STATUS, OFF]));
        assert_eq!(ran(Ok(PORTED), ""), ok(&[STATUS, PORT_OFF]));
        assert_eq!(ran(Ok("{}"), ""), ok(&[STATUS]));
        assert_eq!(
            with_tailscale(act, &port, Ok(PORTED), ""),
            ok(&[STATUS, PORT_OFF])
        );
        let said = ran(Err("no daemon"), "").0.unwrap_err();
        assert!(
            said.contains("tailscale serve status (no daemon)"),
            "{said}"
        );
        let said = ran(Ok(SOCKETED), OFF).0.unwrap_err();
        assert!(
            said.contains(&format!("rode {}tailscale {OFF}", service::ROOT)),
            "{said}"
        );
    }

    #[test]
    fn publishing_leaves_a_page_already_there_and_takes_an_older_decks_off_even_if_refused() {
        let [socket, port] = pages();
        let act = |page: &Page, tailscale: &dyn Fn(&[&str]) -> _| publish(page, tailscale);
        let ran = |status, refused| with_tailscale(act, &socket, status, refused);
        let ok = |commands: &[&str]| (Ok(()), commands.iter().map(|c| c.to_string()).collect());
        assert_eq!(ran(Ok(SOCKETED), ON), ok(&[STATUS]));
        assert_eq!(ran(Ok("{}"), ""), ok(&[STATUS, ON]));
        assert_eq!(ran(Ok(PORTED), ""), ok(&[STATUS, PORT_OFF, ON]));
        let refused = ran(Ok(PORTED), ON);
        assert_eq!(refused.0, Err("must be root".into()));
        assert_eq!(refused.1, [STATUS, PORT_OFF, ON]);
        let ran = |status| with_tailscale(act, &port, Ok(status), "");
        assert_eq!(ran("{}"), ok(&[STATUS, PORT_ON]));
        assert_eq!(ran(PORTED), ok(&[STATUS]));
        for page in [&socket, &port] {
            let other = with_tailscale(act, page, Ok(ELSEWHERE), "");
            assert!(other.0.unwrap_err().contains("outra página"));
            assert_eq!(other.1, [STATUS], "another program's page stays");
        }
        for (page, on) in [(&socket, ON), (&port, PORT_ON)] {
            assert_eq!(
                publish_command(page),
                format!("{}tailscale {on}", service::ROOT)
            );
        }
    }
}
