//! ttyd as a service of the user's systemd, on a Unix socket only the user reaches.

use std::path::{Path, PathBuf};

use super::{OPTIONS, Page, run};

/// The service, in the user's systemd.
const SERVICE: &str = "deck-ttyd.service";
/// The folder of ttyd's socket, which systemd makes in the user's runtime folder, for the user
/// alone (`RuntimeDirectory=`).
const FOLDER: &str = "deck-ttyd";
const SOCKET: &str = "ttyd.sock";

/// What comes before a command that Tailscale may refuse to the user.
pub const ROOT: &str = "sudo ";
/// What the tab says of getting ttyd, of its service with no Tailscale, of a page Tailscale
/// refuses, and of when the service comes back.
pub const INSTALL: &str = "No Ubuntu, sudo apt install ttyd; ou baixe-o de \
                           github.com/tsl0922/ttyd/releases para uma pasta do PATH.";
pub const ALONE: &str = "o ttyd escuta só num socket que só o seu usuário alcança";
pub const REFUSED: &str = "Publicar um socket pode pedir root: rode o comando abaixo uma vez, \
                           noutro terminal";
pub const BACK: &str = "volta com o computador";

/// The socket's page: TCP with TLS ended by Tailscale, not `--https`, which sends a socket
/// `Host: localhost`, and ttyd's --check-origin would refuse its own page.
pub fn page() -> Page {
    Page {
        flag: "--tls-terminated-tcp=8443",
        to: format!("unix:{}", socket().display()),
    }
}

/// Whether the service runs.
pub fn on() -> bool {
    run("systemctl", &["--user", "is-active", "--quiet", SERVICE]).is_ok()
}

/// Whether the service that runs is an older deck's, on a port with no password.
pub fn old() -> bool {
    !socket().exists()
}

/// The service written in deck's folder `dir`, turned on and kept on with the computer.
pub fn start(
    ttyd: &Path,
    deck: &Path,
    dir: &Path,
    environment: &[(&str, String)],
) -> Result<(), String> {
    let file = dir.join(SERVICE);
    crate::saved::create_dir(dir)
        .and_then(|()| std::fs::write(&file, unit(ttyd, deck, environment)))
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
    if !on() {
        let _ = stop();
        return Err(format!(
            "o ttyd não subiu: journalctl --user -u {SERVICE} diz por quê"
        ));
    }
    Ok(())
}

/// The service off, and no longer on with the computer.
pub fn stop() -> Result<(), String> {
    run("systemctl", &["--user", "disable", "--now", SERVICE]).map(drop)
}

/// Where ttyd listens: the unit's `%t` is the user's runtime folder.
fn socket() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    Path::new(&runtime).join(FOLDER).join(SOCKET)
}

/// The service: ttyd on a socket in a folder of the user's alone, writable, that lets in only
/// pages of its own address, running deck in 24-bit color with the `environment`.
fn unit(ttyd: &Path, deck: &Path, environment: &[(&str, String)]) -> String {
    let environment: String = environment
        .iter()
        .map(|(key, value)| format!("Environment={}\n", quoted(&format!("{key}={value}"))))
        .collect();
    let ttyd = quoted(&ttyd.to_string_lossy());
    let deck = deck.to_string_lossy();
    let rest: Vec<String> = OPTIONS.into_iter().chain([&*deck]).map(quoted).collect();
    let rest = rest.join(" ");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_runs_deck_in_ttyd_on_a_socket_of_the_users_alone_with_the_environment() {
        let environment = [
            ("DECK_TTYD", "1".to_string()),
            ("PATH", "/home/a b/.local/bin:/usr/bin".to_string()),
        ];
        let unit = unit(
            Path::new("/usr/bin/ttyd"),
            Path::new("/opt/100%/deck"),
            &environment,
        );
        assert!(unit.contains("Environment=\"DECK_TTYD=1\"\n"));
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
}
