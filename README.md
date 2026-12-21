# Halyard

A native desktop client for [T3 Code](https://github.com/pingdotgg/t3code) servers, drawn with
[Rune](https://github.com/anomalyco/opencode-rune). The app runs on your machine; your agents, code
and terminals stay on the server.

**Unofficial.** Halyard is not made, endorsed or supported by T3 Tools, Inc. It speaks T3 Code's
protocol and follows its workflows, with its own name, look and code.

![A thread in Halyard, with the diff beside it](docs/dark.png)

## Install

macOS and Linux:

```sh
curl -fsSL https://github.com/smrdotgg/halyard/releases/latest/download/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://github.com/smrdotgg/halyard/releases/latest/download/install.ps1 | iex
```

Both check the download, install for your user only, and open the app. Run the same command to
update.

The builds are not signed with an Apple or Microsoft developer certificate. The commands above
install without a warning; a build downloaded in a browser has to be allowed by hand.

## Connect

Halyard asks where your server is. Either works:

- **An SSH host**, typed as you would after `ssh`: `you@server`, or a name from your SSH config.
  Halyard signs in with your own `ssh`, finds the running T3 Code server and tunnels to it. No port
  has to be open. It cannot answer a password prompt, so the host needs a key, and you need to have
  connected to it once before.
- **A pairing link**, from `t3 pair` on the server, when your machine can reach the server directly.

Sign-ins are kept in one file only you can read: `~/Library/Application Support/Halyard` on macOS,
`~/.config/halyard` on Linux, `%APPDATA%\Halyard` on Windows.

## What it does

- Threads: start, search, pin, settle, snooze, fork, rename, archive, delete; live status for each
- The conversation: Markdown, code, tables, diagrams, tool calls, plans, steps, changed files
- Approvals and questions from the agent, answered in place
- Steer or queue while an agent works, and edit or remove what is queued
- Models, effort, plan mode and access per thread; files by picker, drop or paste; `@` files, `/`
  commands and `$` skills
- Diffs of the working tree, the thread or one turn; going back to an earlier turn
- Files, branches, worktrees, commit, push, pull and pull requests
- A terminal in the thread's folder
- Several servers, light and dark, notifications while the window is away

T3 Code's own app does more. Halyard does not have its browser preview, pull request reviews, usage
charts, scheduled tasks, issue trackers, side-by-side threads, project scripts, voice, or its pages for
setting up agents. Use T3 Code itself for those; both can be connected at once.

## Keys

`Ctrl` on Linux and Windows, `⌘` on macOS.

| Key | Does |
| --- | --- |
| `K` | Find a thread or command |
| `N` | New thread |
| `1` to `9` | Open a thread by its place |
| `Shift+[` and `Shift+]` | Previous and next thread |
| `F` | Search threads |
| `D`, `E` | Diff, files |
| `J` | Terminal |
| `,` | Settings |

## Build

Rust is pinned in `rust-toolchain.toml`.

```sh
cargo run -p halyard
cargo test
cargo run -p halyard -- --scene changes --snap out.png --theme dark   # a picture of a made-up thread
```

`crates/halyard-core` holds the protocol, connection and state, without any UI. `crates/halyard` is
the app. Tests that need a server run only when pointed at one; see the comments in
`crates/halyard-core/tests/live.rs` and `crates/halyard/src/ui_tests.rs`, and use one that holds
nothing you care about. `scripts/fake-acp.mjs` is the scripted agent they talk to.

## License

MIT. See [LICENSE](LICENSE). Each build includes the licences of everything in it.
