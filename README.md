# deck

**[casadororo.github.io/deck](https://casadororo.github.io/deck/)**

Every Claude Code and Antigravity (`agy` / Gemini) session of every account on your machine, in one
terminal panel. See at a glance who is working, who stopped waiting for you and how much of each
account's limits is left, and jump into any session (`claude attach` or `agy --conversation`)
without leaving the terminal.

![deck in a 140 x 36 terminal: on top, one card per Claude Code account with its 5-hour and weekly usage; below, the filters and every session grouped by account and repository, each with what it asks or does, its model, effort, tokens and pull requests](docs/agents.png)

> The interface is in Portuguese (pt-BR) for now.

## Why

With several Claude Code sessions running at once, across more than one account, it gets hard to
know where to look. deck keeps answering three questions:

- **Who is waiting for you?** A session that asked something, or a pull request that got a review,
  shows in a notice in the corner, and the top line counts them.
- **What is moving?** Every background session (`claude --bg`) of every account, as one
  `claude agents` for all of them: what it is doing, its model, its tokens and its pull requests,
  colored by whose turn it is (CI running, failing, approved, merged).
- **How much is left?** Each account's 5-hour and weekly usage, with a sparkline of how it got
  there, and which account has the most room for the next session.

It fits anything from a tmux pane to a full monitor, even a phone's terminal held upright, and comes
with 50 color themes.

## What it does

deck is made of tabs; each tab's number opens it.

### 1 · Agents

All background sessions of every Claude Code config dir (`~/.claude`, `~/.claude-2`, …, or
`$CLAUDE_CONFIG_DIR`) and every Antigravity (`agy` / Gemini) data dir (`~/.gemini/antigravity-cli`,
`~/.gemini/antigravity-cli-*`, or `$ANTIGRAVITY_APP_DATA_DIR`) on the machine. From here you can:

- start a new session in the account with the most room, choosing the folder, model (Claude or
  Gemini) and effort;
- open a session inside deck (`claude attach` or `agy --conversation <id>`) with `Enter`, or the
  account overview (`claude agents` / `agy agentview`) on an account header, and come back with
  `Ctrl+Z`; on a wide terminal, `c` keeps it beside the list, following the selection;
- rename a session, resume one that stopped at its limit, kill/archive one with `Ctrl+X` twice and
  bring it back with `X` (renaming and resuming type into Claude Code only at its empty prompt,
  never into a permission request or another menu);
- open the pull requests a session worked on (`p`), or list them with their CI and review state
  from GitHub (`P`);
- filter to the sessions waiting for you, by account (including `agy`) or by period, and organize
  them in your own groups and sections;
- keep the sessions the leme app opens out of the way: they are hidden until you press `L`.

![Claude Code and Antigravity (agy / Gemini) accounts side by side in a 140 x 36 terminal, each with its 5-hour and weekly quota, sessions, Gemini models (neon 4, carbon 4), tokens and pull requests](docs/agents-agy.png)

![Starting a new agy / Gemini session: choosing an agy account switches the model picker to Gemini models (gemini-4-neon, gemini-4-carbon, gemini-4-hydrogen, gemini-helium, orchestrators)](docs/new-session-agy.png)

![The Claude Code of the session chosen, beside the list](docs/split-agents.png)

### 2 · Vitals

[vitals](https://github.com/victorlcampos/vitals) inside deck: CPU, memory, disks and the Claude
Code limits. Without it installed, the tab offers to install its 0.2.0, pinned to that commit.

### ttyd (beta)

deck in the browser of another computer, without SSH: `Enter` turns on a systemd user service that
runs [ttyd](https://github.com/tsl0922/ttyd) on a Unix socket, with no network port, and Tailscale
publishes it on your tailnet (if Tailscale refuses, the tab shows the `sudo` command to run once).
The page asks for no password and is your terminal: whoever your
tailnet's access rules let in reaches it, which in a shared tailnet is not only you, and so does
anyone with an account on this computer. Off until you turn the tab on in `Ctrl+D` › Tabs.

On Windows, `Enter` turns on a scheduled task of yours instead, with no window and no administrator.
There ttyd listens on `127.0.0.1:7681`, and answers only what comes through Tailscale.

### Your own tabs

Any terminal command can be a tab: `htop`, `lazygit`, `watch kubectl get pods`. The `+` on the top
line opens the tabs modal, where you create, turn on and off, and reorder every tab, deck's too.

## Install

On Linux x86_64:

```sh
mkdir -p ~/.local/bin
curl -fL https://github.com/Casadororo/deck/releases/latest/download/deck-x86_64-linux -o ~/.local/bin/deck && chmod +x ~/.local/bin/deck
```

It runs on any Linux with glibc 2.34 or newer (Ubuntu 22.04+, Debian 12+), needs `~/.local/bin` on
your PATH and, from then on, updates itself.

On Windows x86_64, in PowerShell, with `%USERPROFILE%\.local\bin` on your PATH:

```powershell
$bin = "$HOME\.local\bin"; mkdir -Force $bin | Out-Null
curl.exe -fL https://github.com/Casadororo/deck/releases/latest/download/deck-x86_64-windows.exe -o "$bin\deck.exe"
```

Anywhere else, build it with Rust 1.88 or newer:

```sh
cargo install --git https://github.com/Casadororo/deck --locked
```

## Use

```sh
deck              # open the panel
deck update       # update now
deck keys         # every command and its keys
deck --help       # all the options
```

Three keys lead to everything, and `?` shows the rest:

| Key | |
| --- | --- |
| `Ctrl+K` | Search sessions by name or pull request |
| `Ctrl+P` | The commands for what is selected, each with its key |
| `Ctrl+D` | deck's own commands: tabs, theme, settings |

Day to day: `1` `2` switch tabs, `Enter` enters a session and `Ctrl+Z` comes back, `c` puts Claude
Code beside the list, `Space` starts a new session, `Ctrl+X` twice kills one and `q` quits. Any key
can be changed: `Tab` on a command in `Ctrl+P`, `deck keys`, or `~/.config/deck/keybindings.json`,
in Claude Code's own keybindings format.

Symbols: ◆ waiting for you · ⠸ working · ● idle · ◷ shell running · ✗ ended.

## What deck reads and writes

- **Reads** the sessions, jobs and transcripts of the Claude Code config dirs and the
  conversations, annotations, history and transcripts of the Antigravity (`agy`) data dirs on this
  machine (plus live `agy` daemon state via local `ConversationService` RPC).
- **Asks** each Claude account's usage from the same endpoint Claude Code's `/usage` uses, with
  that account's own login, and each `agy` account's login and Gemini quota via `agy login
  --status` and `agy usage --json`, only while the agents tab is open. deck never writes the login
  (an expired Claude login is renewed by that account's own `claude auth status`, which sends no
  message) and passes the token to `curl` on standard input, never on the command line.
- **Asks GitHub**, through your `gh`, for the state of the pull requests your sessions opened.
- **Acts** on a session only through `claude` (`claude --bg`, `claude attach`, `claude rm`) or
  `agy` (`agy -p`, `agy --conversation`, `agy agentview`, `UpdateConversation` RPC /
  `agy conversations clean`), when you ask.
- **Writes** its settings and state in `~/.config/deck/`, a folder only you can open on Unix; the
  ttyd tab writes its systemd user service there too, and systemd links it; on Windows, a script
  and its log, and Task Scheduler keeps the task that runs it. Outside that folder,
  deck itself writes only:
  - an `agy` conversation's `annotations/<id>.pbtxt`, when you rename it, or bring it back with
    `X`, and no `agy` server answers;
  - its own executable, when `deck update` or the open deck installs a new version (downloaded
    or built in a temporary folder beside it);
  - the file you name with `--svg`.

  The programs it runs for you (`claude`, `agy`, `tailscale`, `ttyd`, and `cargo`, which installs
  vitals and builds an update) write their own files: the socket of `ttyd` goes in a folder that
  systemd makes in `/run/user/<uid>/`.

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Screenshots, releases and every key in detail are in the [manual](docs/manual.md) (in Portuguese).

## License

deck is fair source, under the [Functional Source License 1.1, MIT Future License](LICENSE)
(FSL-1.1-MIT): use it, change it and run it at work, for free; just don't sell it or offer a
competing product with it. Each version becomes MIT two years after its release. Versions up to
0.3.7 came out under MIT and stay MIT.
