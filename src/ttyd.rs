//! deck in the browser of another computer, through ttyd (beta). A service of the user's systemd
//! runs `ttyd`, which listens on this computer only and opens a deck of its own for each page that
//! connects; Tailscale, when the machine has it, publishes that page to the user's own devices.
//! The ttyd tab only turns the service on and off: it outlives the deck that turned it on, and
//! comes back with the computer.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The service, in the user's systemd.
const SERVICE: &str = "deck-ttyd.service";
/// Where ttyd listens, on this computer only.
const PORT: u16 = 7681;
/// The port Tailscale publishes ttyd on: its own, as the first one may serve something else.
const PUBLISHED: u16 = 8443;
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
    /// The page on the user's Tailscale, once it publishes ttyd.
    pub address: Option<String>,
}

/// Whether this deck is the one ttyd opened, in a browser.
pub fn inside() -> bool {
    std::env::var_os(INSIDE).is_some()
}

/// The service as it is now.
pub fn read() -> State {
    State {
        installed: find("ttyd").is_some(),
        on: run("systemctl", &["--user", "is-active", "--quiet", SERVICE]).is_ok(),
        address: run("tailscale", &["serve", "status", "--json"])
            .ok()
            .and_then(|json| address(&json)),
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
    run(
        "systemctl",
        &["--user", "enable", "--now", &file.to_string_lossy()],
    )?;
    // ponytail: ttyd gives up within a moment when its port is taken, so a look after 300 ms;
    // a wait for the port if it ever takes longer.
    std::thread::sleep(std::time::Duration::from_millis(300));
    if run("systemctl", &["--user", "is-active", "--quiet", SERVICE]).is_err() {
        let _ = run("systemctl", &["--user", "disable", "--now", SERVICE]);
        return Err(format!(
            "o ttyd não subiu, talvez outro programa use a porta {PORT}: \
             journalctl --user -u {SERVICE} diz por quê"
        ));
    }
    if find("tailscale").is_some() {
        let to = format!("http://127.0.0.1:{PORT}");
        run(
            "tailscale",
            &["serve", "--bg", &format!("--https={PUBLISHED}"), &to],
        )
        .map_err(|error| format!("o ttyd ligou, mas o Tailscale não o publicou: {error}"))?;
    }
    Ok(())
}

/// The service off, and no longer on with the computer; and its page off Tailscale.
pub fn turn_off() -> Result<(), String> {
    run("systemctl", &["--user", "disable", "--now", SERVICE])?;
    if address(&run("tailscale", &["serve", "status", "--json"]).unwrap_or_default()).is_some() {
        run(
            "tailscale",
            &["serve", &format!("--https={PUBLISHED}"), "off"],
        )?;
    }
    Ok(())
}

/// The service: ttyd on this computer only, writable, that lets in only pages of its own
/// address, running deck in 24-bit color with the environment `kept`.
fn unit(ttyd: &Path, deck: &Path, kept: &[(&str, String)]) -> String {
    let environment: String = [(INSIDE, "1".to_string()), ("COLORTERM", "truecolor".into())]
        .iter()
        .chain(kept)
        .map(|(key, value)| format!("Environment={}\n", quoted(&format!("{key}={value}"))))
        .collect();
    let port = PORT.to_string();
    let start: Vec<String> = [
        &ttyd.to_string_lossy(),
        "--interface",
        "lo",
        "--port",
        &port,
        "--writable",
        "--check-origin",
        "--client-option",
        "titleFixed=deck",
        &deck.to_string_lossy(),
    ]
    .iter()
    .map(|word| quoted(word))
    .collect();
    format!(
        "[Unit]\nDescription=deck no navegador, pelo ttyd\n\n[Service]\n{environment}\
         ExecStart={}\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
        start.join(" ")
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

/// The page ttyd is published at, in what `tailscale serve status --json` says.
fn address(json: &str) -> Option<String> {
    let status: serde_json::Value = serde_json::from_str(json).ok()?;
    let to = format!("http://127.0.0.1:{PORT}");
    status["Web"].as_object()?.iter().find_map(|(host, web)| {
        let ours = host.ends_with(&format!(":{PUBLISHED}")) && web["Handlers"]["/"]["Proxy"] == to;
        ours.then(|| format!("https://{host}"))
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
    fn the_service_runs_deck_in_ttyd_on_this_computer_only_with_the_environment_kept() {
        let kept = [("PATH", "/home/a b/.local/bin:/usr/bin".to_string())];
        let unit = unit(
            Path::new("/usr/bin/ttyd"),
            Path::new("/opt/100%/deck"),
            &kept,
        );
        assert!(unit.contains("Environment=\"DECK_TTYD=1\"\n"));
        assert!(unit.contains("Environment=\"COLORTERM=truecolor\"\n"));
        assert!(unit.contains("Environment=\"PATH=/home/a b/.local/bin:/usr/bin\"\n"));
        assert!(unit.contains(
            "ExecStart=\"/usr/bin/ttyd\" \"--interface\" \"lo\" \"--port\" \"7681\" \
             \"--writable\" \"--check-origin\" \"--client-option\" \"titleFixed=deck\" \
             \"/opt/100%%/deck\"\n"
        ));
        assert!(unit.contains("WantedBy=default.target"));
        assert_eq!(quoted(r#"a"b\c$d"#), r#""a\"b\\c$$d""#);
    }

    #[test]
    fn the_address_is_the_page_tailscale_publishes_ttyd_at_and_no_other() {
        let json = r#"{"Web": {
            "pc.tail1.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:8787"}}},
            "pc.tail1.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:7681"}}}
        }}"#;
        assert_eq!(
            address(json).as_deref(),
            Some("https://pc.tail1.ts.net:8443")
        );
        let elsewhere = r#"{"Web": {
            "pc.tail1.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}}
        }}"#;
        assert_eq!(address(elsewhere), None);
        assert_eq!(address("{}"), None);
        assert_eq!(address(""), None);
    }
}
